-- ======================================================================================
-- 0012 — EQUIPE: funcionários com login próprio e um login para várias lojas
--
-- Modelo:
--   * "Loja" (tenant) = o user_id do dono. Os dados continuam com user_id = dono,
--     então nada é movido.
--   * store_members liga um login (user_id) a uma loja (tenant_id), com papel
--     'owner' (acesso total) ou 'member' (permissões marcadas pelo dono).
--   * profiles.active_tenant_id guarda qual loja o login está usando agora.
--   * current_tenant_id() devolve essa loja; as políticas passam a comparar
--     user_id com ela em vez de auth.uid().
--   * Limite: até 3 funcionários ativos por loja.
-- ======================================================================================

-- 1. MEMBROS ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.store_members (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
  user_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
  role text NOT NULL DEFAULT 'member' CHECK (role IN ('owner', 'member')),
  display_name text,
  email text,
  permissions jsonb NOT NULL DEFAULT '{}'::jsonb,
  active boolean NOT NULL DEFAULT true,
  created_by uuid REFERENCES auth.users(id) ON DELETE SET NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, user_id)
);
CREATE INDEX IF NOT EXISTS idx_store_members_user ON public.store_members(user_id) WHERE active;
ALTER TABLE public.store_members ENABLE ROW LEVEL SECURITY;

ALTER TABLE public.profiles ADD COLUMN IF NOT EXISTS active_tenant_id uuid;

-- Todo login que não foi criado como funcionário é dono da própria loja
INSERT INTO public.store_members (tenant_id, user_id, role, email)
SELECT u.id, u.id, 'owner', u.email
FROM auth.users u
WHERE coalesce(u.raw_app_meta_data->>'invited_tenant', '') = ''
ON CONFLICT (tenant_id, user_id) DO NOTHING;

-- 2. LOJA ATUAL E PERMISSÕES -----------------------------------------------------------
CREATE OR REPLACE FUNCTION public.current_tenant_id()
RETURNS uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT m.tenant_id
  FROM public.store_members m
  WHERE m.user_id = (SELECT auth.uid()) AND m.active
  ORDER BY
    (m.tenant_id = (SELECT p.active_tenant_id FROM public.profiles p WHERE p.user_id = (SELECT auth.uid()) LIMIT 1)) DESC NULLS LAST,
    (m.tenant_id = m.user_id) DESC,
    m.created_at
  LIMIT 1;
$$;
REVOKE ALL ON FUNCTION public.current_tenant_id() FROM public, anon;
GRANT EXECUTE ON FUNCTION public.current_tenant_id() TO authenticated, service_role;

CREATE OR REPLACE FUNCTION public.has_permission(p_permission text)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT coalesce((
    SELECT CASE WHEN m.role = 'owner' THEN true
                ELSE coalesce((m.permissions->>p_permission)::boolean, false) END
    FROM public.store_members m
    WHERE m.user_id = (SELECT auth.uid())
      AND m.tenant_id = public.current_tenant_id()
      AND m.active
  ), false);
$$;
REVOKE ALL ON FUNCTION public.has_permission(text) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.has_permission(text) TO authenticated;

CREATE OR REPLACE FUNCTION public.is_tenant_owner()
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT EXISTS (
    SELECT 1 FROM public.store_members m
    WHERE m.user_id = (SELECT auth.uid())
      AND m.tenant_id = public.current_tenant_id()
      AND m.role = 'owner' AND m.active
  );
$$;
REVOKE ALL ON FUNCTION public.is_tenant_owner() FROM public, anon;
GRANT EXECUTE ON FUNCTION public.is_tenant_owner() TO authenticated;

-- Limite de funcionários ativos por loja
CREATE OR REPLACE FUNCTION public.store_members_enforce_limit()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
BEGIN
  IF NEW.role = 'member' AND NEW.active
     AND (TG_OP = 'INSERT' OR NOT OLD.active OR OLD.role <> 'member')
     AND (SELECT count(*) FROM public.store_members m
          WHERE m.tenant_id = NEW.tenant_id AND m.role = 'member' AND m.active AND m.id <> NEW.id) >= 3 THEN
    RAISE EXCEPTION 'LIMITE_EQUIPE' USING ERRCODE = 'P0001',
      DETAIL = 'Seu plano inclui até 3 funcionários por loja.';
  END IF;
  NEW.updated_at := now();
  RETURN NEW;
END;
$$;
DROP TRIGGER IF EXISTS trg_store_members_limit ON public.store_members;
CREATE TRIGGER trg_store_members_limit
  BEFORE INSERT OR UPDATE ON public.store_members
  FOR EACH ROW EXECUTE FUNCTION public.store_members_enforce_limit();

-- Membros veem a equipe da loja atual e as próprias participações. Escrita só via RPC/servidor.
DROP POLICY IF EXISTS "store_members_select" ON public.store_members;
CREATE POLICY "store_members_select" ON public.store_members
  FOR SELECT TO authenticated
  USING (tenant_id = (SELECT public.current_tenant_id()) OR user_id = (SELECT auth.uid()));

-- 3. NOVOS LOGINS ----------------------------------------------------------------------
-- Funcionário (app_metadata.invited_tenant, só o servidor define) não ganha loja nem assinatura própria
CREATE OR REPLACE FUNCTION public.handle_new_user_subscription()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
  IF coalesce(NEW.raw_app_meta_data->>'invited_tenant', '') <> '' THEN
    RETURN NEW;
  END IF;
  INSERT INTO public.subscriptions (user_id, status, trial_ends_at)
  VALUES (NEW.id, 'trialing', now() + interval '7 days')
  ON CONFLICT (user_id) DO NOTHING;
  INSERT INTO public.store_members (tenant_id, user_id, role, email)
  VALUES (NEW.id, NEW.id, 'owner', NEW.email)
  ON CONFLICT (tenant_id, user_id) DO NOTHING;
  RETURN NEW;
END;
$$;
REVOKE EXECUTE ON FUNCTION public.handle_new_user_subscription() FROM public, anon, authenticated;

-- 4. POLÍTICAS: auth.uid() = user_id  →  user_id = loja atual ----------------------------
DO $$
DECLARE
  t text;
  pol record;
  tenant_tables text[] := ARRAY[
    'activities', 'calendar_events', 'cash_flows', 'contracts', 'fixed_expenses', 'products',
    'push_subscriptions', 'reminders', 'repair_guides', 'service_order_history',
    'service_order_items', 'service_orders', 'service_templates', 'showcase_items',
    'suppliers', 'transactions'
  ];
BEGIN
  FOREACH t IN ARRAY tenant_tables LOOP
    -- remove só as políticas de dono (as de leitura pública ficam)
    FOR pol IN
      SELECT policyname FROM pg_policies
      WHERE schemaname = 'public' AND tablename = t
        AND (coalesce(qual, '') LIKE '%auth.uid()%' OR coalesce(with_check, '') LIKE '%auth.uid()%')
    LOOP
      EXECUTE format('DROP POLICY %I ON public.%I', pol.policyname, t);
    END LOOP;
    EXECUTE format('DROP POLICY IF EXISTS tenant_access ON public.%I', t);
    EXECUTE format(
      'CREATE POLICY tenant_access ON public.%I FOR ALL TO authenticated
         USING (user_id = (SELECT public.current_tenant_id()))
         WITH CHECK (user_id = (SELECT public.current_tenant_id()))', t);
  END LOOP;
END $$;

-- Assinatura e cobrança: a equipe enxerga a da loja
DROP POLICY IF EXISTS "subscriptions_select_own" ON public.subscriptions;
CREATE POLICY "subscriptions_select_own" ON public.subscriptions
  FOR SELECT TO authenticated USING (user_id = (SELECT public.current_tenant_id()));
DROP POLICY IF EXISTS "billing_events_select_own" ON public.billing_events;
CREATE POLICY "billing_events_select_own" ON public.billing_events
  FOR SELECT TO authenticated USING (user_id = (SELECT public.current_tenant_id()));

-- Perfil da loja: equipe lê; só quem pode mexer em configurações altera
DROP POLICY IF EXISTS "profiles_select_own" ON public.profiles;
CREATE POLICY "profiles_select_own" ON public.profiles
  FOR SELECT TO authenticated
  USING ((SELECT auth.uid()) = user_id OR user_id = (SELECT public.current_tenant_id()));
DROP POLICY IF EXISTS "profiles_update_own" ON public.profiles;
CREATE POLICY "profiles_update_own" ON public.profiles
  FOR UPDATE TO authenticated
  USING ((SELECT auth.uid()) = user_id
         OR (user_id = (SELECT public.current_tenant_id()) AND (SELECT public.has_permission('settings'))))
  WITH CHECK ((SELECT auth.uid()) = user_id
         OR (user_id = (SELECT public.current_tenant_id()) AND (SELECT public.has_permission('settings'))));

-- Loja pública (slug, config): mesma regra
DROP POLICY IF EXISTS "stores_select_own" ON public.stores;
CREATE POLICY "stores_select_own" ON public.stores
  FOR SELECT TO authenticated USING (owner_id = (SELECT public.current_tenant_id()));
DROP POLICY IF EXISTS "stores_update_own" ON public.stores;
CREATE POLICY "stores_update_own" ON public.stores
  FOR UPDATE TO authenticated
  USING (owner_id = (SELECT public.current_tenant_id()) AND (SELECT public.has_permission('settings')))
  WITH CHECK (owner_id = (SELECT public.current_tenant_id()) AND (SELECT public.has_permission('settings')));

-- 5. FUNÇÕES QUE USAVAM auth.uid() COMO DONO DOS DADOS ---------------------------------
DO $$
DECLARE
  f text;
  def text;
BEGIN
  FOREACH f IN ARRAY ARRAY['apply_os_status_transition', 'concluir_os', 'resolve_reminders_for_os', 'enforce_active_subscription'] LOOP
    SELECT pg_get_functiondef(p.oid) INTO def
    FROM pg_proc p WHERE p.pronamespace = 'public'::regnamespace AND p.proname = f;
    IF def IS NULL THEN
      RAISE NOTICE 'Função % não encontrada — ignorada', f;
      CONTINUE;
    END IF;
    EXECUTE replace(def, 'auth.uid()', 'public.current_tenant_id()');
  END LOOP;
END $$;

-- Admin da plataforma: funcionários não são lojistas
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
  WHERE coalesce(u.raw_app_meta_data->>'invited_tenant', '') = ''
  ORDER BY u.created_at DESC;
END;
$$;

-- 6. RPCs DA EQUIPE --------------------------------------------------------------------
-- Contexto do login: loja atual, papel, permissões e lojas disponíveis
CREATE OR REPLACE FUNCTION public.my_team_context()
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT jsonb_build_object(
    'tenant_id', public.current_tenant_id(),
    'is_platform_admin', public.is_platform_admin(),
    'role', (SELECT m.role FROM public.store_members m
             WHERE m.user_id = auth.uid() AND m.tenant_id = public.current_tenant_id()),
    'permissions', (SELECT m.permissions FROM public.store_members m
             WHERE m.user_id = auth.uid() AND m.tenant_id = public.current_tenant_id()),
    'tenants', coalesce((
      SELECT jsonb_agg(jsonb_build_object(
        'tenant_id', m.tenant_id,
        'role', m.role,
        'name', coalesce(s.name, p.store_name, 'Minha loja')
      ) ORDER BY m.created_at)
      FROM public.store_members m
      LEFT JOIN public.stores s ON s.owner_id = m.tenant_id
      LEFT JOIN public.profiles p ON p.user_id = m.tenant_id
      WHERE m.user_id = auth.uid() AND m.active
    ), '[]'::jsonb)
  );
$$;
REVOKE ALL ON FUNCTION public.my_team_context() FROM public, anon;
GRANT EXECUTE ON FUNCTION public.my_team_context() TO authenticated;

CREATE OR REPLACE FUNCTION public.switch_tenant(p_tenant_id uuid)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM public.store_members
                 WHERE user_id = auth.uid() AND tenant_id = p_tenant_id AND active) THEN
    RAISE EXCEPTION 'Você não faz parte desta loja.' USING ERRCODE = '42501';
  END IF;
  UPDATE public.profiles SET active_tenant_id = p_tenant_id WHERE user_id = auth.uid();
END;
$$;
REVOKE ALL ON FUNCTION public.switch_tenant(uuid) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.switch_tenant(uuid) TO authenticated;

-- Dono altera nome, permissões e status de um funcionário da loja atual
CREATE OR REPLACE FUNCTION public.team_update_member(
  p_user_id uuid,
  p_display_name text DEFAULT NULL,
  p_permissions jsonb DEFAULT NULL,
  p_active boolean DEFAULT NULL
)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
  IF NOT public.is_tenant_owner() THEN
    RAISE EXCEPTION 'Só o dono da loja gerencia a equipe.' USING ERRCODE = '42501';
  END IF;
  UPDATE public.store_members
  SET display_name = coalesce(p_display_name, display_name),
      permissions = coalesce(p_permissions, permissions),
      active = coalesce(p_active, active)
  WHERE tenant_id = public.current_tenant_id() AND user_id = p_user_id AND role = 'member';
  IF NOT FOUND THEN
    RAISE EXCEPTION 'Funcionário não encontrado.' USING ERRCODE = 'P0002';
  END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.team_update_member(uuid, text, jsonb, boolean) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.team_update_member(uuid, text, jsonb, boolean) TO authenticated;

CREATE OR REPLACE FUNCTION public.team_remove_member(p_user_id uuid)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
  IF NOT public.is_tenant_owner() THEN
    RAISE EXCEPTION 'Só o dono da loja gerencia a equipe.' USING ERRCODE = '42501';
  END IF;
  DELETE FROM public.store_members
  WHERE tenant_id = public.current_tenant_id() AND user_id = p_user_id AND role = 'member';
END;
$$;
REVOKE ALL ON FUNCTION public.team_remove_member(uuid) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.team_remove_member(uuid) TO authenticated;

NOTIFY pgrst, 'reload schema';
