-- ====================================================================================
-- FIXIO OS - MIGRATION 0010: PAINEL ADMIN, PRIVACIDADE DO PROFILES E LOG DE ERROS
-- Migration: 0010_admin_profiles_errors.sql
-- Rodar DEPOIS da 0009.
-- ------------------------------------------------------------------------------------
-- 1. profiles: deixa de ser legível por qualquer visitante (antes: USING (true), com
--    margem padrão, taxa de cartão, CNPJ e role de todas as lojas). As páginas públicas
--    (rastreio, formulário de contrato) já usam get_public_store_by_owner, que agora
--    também esconde os campos internos.
-- 2. Painel admin da plataforma (/admin): RPCs SECURITY DEFINER que só respondem para
--    quem tem profiles.role = 'ADMIN'. Para se tornar admin, rode no SQL Editor:
--      UPDATE public.profiles SET role = 'ADMIN'
--      WHERE user_id = (SELECT id FROM auth.users WHERE email = 'seu@email.com');
-- 3. app_errors: erros do app dos lojistas, visíveis no painel admin.
-- ====================================================================================

-- Garante a versão corrigida do trigger da 0009 (SQL Editor pode alterar role)
CREATE OR REPLACE FUNCTION public.protect_profile_privileged_columns()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
BEGIN
  IF current_user IN ('anon', 'authenticated') THEN
    NEW.role := OLD.role;
    NEW.subscription_status := OLD.subscription_status;
    NEW.subscription_id := OLD.subscription_id;
    NEW.subscription_end_date := OLD.subscription_end_date;
  END IF;
  RETURN NEW;
END;
$$;

-- 1. PROFILES ----------------------------------------------------------------------
DROP POLICY IF EXISTS "profiles_select" ON public.profiles;
DROP POLICY IF EXISTS "Profiles: public read" ON public.profiles;
DROP POLICY IF EXISTS "profiles_select_own" ON public.profiles;
CREATE POLICY "profiles_select_own" ON public.profiles
  FOR SELECT TO authenticated
  USING ((SELECT auth.uid()) = user_id OR (SELECT auth.uid()) = id);

REVOKE SELECT ON TABLE public.profiles FROM anon;

-- Dados públicos da loja: remove campos internos (margens, taxas, role, assinatura)
CREATE OR REPLACE FUNCTION public.get_public_store_by_owner(p_user_id uuid)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT to_jsonb(p)
    - 'role' - 'subscription_id' - 'stripe_customer_id' - 'subscription_status'
    - 'subscription_end_date' - 'default_margin' - 'default_labor' - 'default_card_fee'
    - 'setup_completed' - 'storefront_views'
  FROM public.profiles p
  WHERE p.user_id = p_user_id
  LIMIT 1;
$$;
GRANT EXECUTE ON FUNCTION public.get_public_store_by_owner(uuid) TO anon, authenticated, service_role;

-- 2. ADMIN -------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.is_platform_admin()
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT EXISTS (
    SELECT 1 FROM public.profiles
    WHERE user_id = (SELECT auth.uid()) AND role = 'ADMIN'
  );
$$;
REVOKE ALL ON FUNCTION public.is_platform_admin() FROM public, anon;
GRANT EXECUTE ON FUNCTION public.is_platform_admin() TO authenticated;

-- Lista de lojistas com assinatura e sinais de uso
CREATE OR REPLACE FUNCTION public.admin_list_tenants()
RETURNS TABLE (
  user_id uuid,
  email text,
  store_name text,
  store_slug text,
  signed_up_at timestamptz,
  last_sign_in_at timestamptz,
  status text,
  trial_ends_at timestamptz,
  current_period_end timestamptz,
  payment_method text,
  os_last_30d bigint,
  showcase_items bigint,
  last_os_at timestamptz,
  errors_last_7d bigint
)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
#variable_conflict use_column
BEGIN
  IF NOT public.is_platform_admin() THEN
    RAISE EXCEPTION 'Acesso negado' USING ERRCODE = '42501';
  END IF;

  RETURN QUERY
  SELECT
    u.id,
    u.email::text,
    coalesce(s.name, p.store_name),
    s.slug,
    u.created_at,
    u.last_sign_in_at,
    sub.status,
    sub.trial_ends_at,
    sub.current_period_end,
    sub.payment_method,
    (SELECT count(*) FROM public.service_orders o
      WHERE o.user_id = u.id AND o.created_at > now() - interval '30 days'),
    (SELECT count(*) FROM public.showcase_items i WHERE i.user_id = u.id),
    (SELECT max(o.created_at) FROM public.service_orders o WHERE o.user_id = u.id),
    (SELECT count(*) FROM public.app_errors e
      WHERE e.user_id = u.id AND e.created_at > now() - interval '7 days')
  FROM auth.users u
  LEFT JOIN public.stores s ON s.owner_id = u.id
  LEFT JOIN public.profiles p ON p.user_id = u.id
  LEFT JOIN public.subscriptions sub ON sub.user_id = u.id
  ORDER BY u.created_at DESC;
END;
$$;

-- Alterar assinatura manualmente (cortesia, estender teste, liberar dias)
CREATE OR REPLACE FUNCTION public.admin_update_subscription(
  p_user_id uuid,
  p_status text DEFAULT NULL,
  p_add_days int DEFAULT NULL
)
RETURNS public.subscriptions
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_sub public.subscriptions;
BEGIN
  IF NOT public.is_platform_admin() THEN
    RAISE EXCEPTION 'Acesso negado' USING ERRCODE = '42501';
  END IF;
  IF p_add_days IS NOT NULL AND (p_add_days < 1 OR p_add_days > 366) THEN
    RAISE EXCEPTION 'Dias inválidos';
  END IF;

  INSERT INTO public.subscriptions (user_id) VALUES (p_user_id)
  ON CONFLICT (user_id) DO NOTHING;

  SELECT * INTO v_sub FROM public.subscriptions WHERE user_id = p_user_id FOR UPDATE;

  IF p_status IS NOT NULL THEN
    v_sub.status := p_status;  -- o CHECK da tabela valida o valor
  END IF;

  IF p_add_days IS NOT NULL THEN
    IF v_sub.status = 'trialing' THEN
      v_sub.trial_ends_at := greatest(coalesce(v_sub.trial_ends_at, now()), now()) + make_interval(days => p_add_days);
    ELSE
      v_sub.current_period_end := greatest(coalesce(v_sub.current_period_end, now()), now()) + make_interval(days => p_add_days);
    END IF;
  END IF;

  UPDATE public.subscriptions
  SET status = v_sub.status,
      trial_ends_at = v_sub.trial_ends_at,
      current_period_end = v_sub.current_period_end
  WHERE user_id = p_user_id
  RETURNING * INTO v_sub;

  INSERT INTO public.billing_events (user_id, mp_resource, mp_id, mp_status, payload)
  VALUES (p_user_id, 'admin', gen_random_uuid()::text, v_sub.status,
          jsonb_build_object('by', (SELECT auth.uid()), 'status', p_status, 'add_days', p_add_days));

  RETURN v_sub;
END;
$$;

-- Pagamentos recentes (receita) para o painel
CREATE OR REPLACE FUNCTION public.admin_recent_payments(p_days int DEFAULT 30)
RETURNS TABLE (created_at timestamptz, email text, mp_resource text, mp_status text, amount numeric)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
#variable_conflict use_column
BEGIN
  IF NOT public.is_platform_admin() THEN
    RAISE EXCEPTION 'Acesso negado' USING ERRCODE = '42501';
  END IF;
  RETURN QUERY
  SELECT e.created_at, u.email::text, e.mp_resource, e.mp_status, e.amount
  FROM public.billing_events e
  LEFT JOIN auth.users u ON u.id = e.user_id
  WHERE e.created_at > now() - make_interval(days => p_days)
  ORDER BY e.created_at DESC
  LIMIT 300;
END;
$$;

-- 3. LOG DE ERROS DO APP -----------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.app_errors (
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  user_id uuid REFERENCES auth.users(id) ON DELETE CASCADE,
  message text NOT NULL,
  stack text,
  url text,
  user_agent text,
  release text,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_app_errors_created ON public.app_errors (created_at DESC);
CREATE INDEX IF NOT EXISTS idx_app_errors_user ON public.app_errors (user_id, created_at DESC);

ALTER TABLE public.app_errors ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON public.app_errors FROM anon, authenticated;
GRANT ALL ON public.app_errors TO service_role;

-- Gravação só pela RPC: corta o tamanho e limita a 30 erros/hora por lojista
CREATE OR REPLACE FUNCTION public.log_app_error(
  p_message text, p_stack text DEFAULT NULL, p_url text DEFAULT NULL,
  p_user_agent text DEFAULT NULL, p_release text DEFAULT NULL
)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_uid uuid := (SELECT auth.uid());
BEGIN
  IF v_uid IS NULL OR coalesce(p_message, '') = '' THEN RETURN; END IF;
  IF (SELECT count(*) FROM public.app_errors
      WHERE user_id = v_uid AND created_at > now() - interval '1 hour') >= 30 THEN
    RETURN;
  END IF;
  INSERT INTO public.app_errors (user_id, message, stack, url, user_agent, release)
  VALUES (v_uid, left(p_message, 1000), left(p_stack, 4000), left(p_url, 500),
          left(p_user_agent, 300), left(p_release, 50));
END;
$$;
REVOKE ALL ON FUNCTION public.log_app_error(text, text, text, text, text) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.log_app_error(text, text, text, text, text) TO authenticated;

CREATE OR REPLACE FUNCTION public.admin_recent_errors(p_limit int DEFAULT 100)
RETURNS TABLE (id bigint, created_at timestamptz, email text, message text, stack text, url text, user_agent text, release text)
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
#variable_conflict use_column
BEGIN
  IF NOT public.is_platform_admin() THEN
    RAISE EXCEPTION 'Acesso negado' USING ERRCODE = '42501';
  END IF;
  RETURN QUERY
  SELECT e.id, e.created_at, u.email::text, e.message, e.stack, e.url, e.user_agent, e.release
  FROM public.app_errors e
  LEFT JOIN auth.users u ON u.id = e.user_id
  ORDER BY e.created_at DESC
  LIMIT least(greatest(p_limit, 1), 500);
END;
$$;

-- Retenção: apaga erros com mais de 30 dias (chamada pelo cron diário)
CREATE OR REPLACE FUNCTION public.purge_old_app_errors()
RETURNS void
LANGUAGE sql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  DELETE FROM public.app_errors WHERE created_at < now() - interval '30 days';
$$;
REVOKE ALL ON FUNCTION public.purge_old_app_errors() FROM public, anon, authenticated;

REVOKE ALL ON FUNCTION public.admin_list_tenants() FROM public, anon;
REVOKE ALL ON FUNCTION public.admin_update_subscription(uuid, text, int) FROM public, anon;
REVOKE ALL ON FUNCTION public.admin_recent_payments(int) FROM public, anon;
REVOKE ALL ON FUNCTION public.admin_recent_errors(int) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.admin_list_tenants() TO authenticated;
GRANT EXECUTE ON FUNCTION public.admin_update_subscription(uuid, text, int) TO authenticated;
GRANT EXECUTE ON FUNCTION public.admin_recent_payments(int) TO authenticated;
GRANT EXECUTE ON FUNCTION public.admin_recent_errors(int) TO authenticated;

NOTIFY pgrst, 'reload schema';
