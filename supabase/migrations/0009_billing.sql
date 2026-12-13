-- ====================================================================================
-- FIXIO OS - MIGRATION 0009: ASSINATURAS (MERCADO PAGO)
-- Migration: 0009_billing.sql
-- ------------------------------------------------------------------------------------
-- A assinatura vive em `subscriptions`, que o lojista só pode LER. Toda escrita vem das
-- Netlify Functions `billing` e `mpWebhook` usando a service_role, depois de consultar
-- o pagamento na API do Mercado Pago. (Em `profiles` o dono pode alterar qualquer
-- coluna, então guardar o status lá permitiria "se auto-ativar" pelo console.)
--
-- Formas de pagamento:
--   - Cartão: assinatura recorrente (preapproval) — renova sozinha todo mês.
--   - Pix: pagamento avulso que libera +30 dias (Mercado Pago não tem Pix recorrente).
--
-- Status:
--   trialing  -> período de teste (trial_ends_at)
--   active    -> pago até current_period_end
--   past_due  -> cartão recusado; acesso continua até o fim da carência
--   canceled  -> cancelada; acesso continua até current_period_end
--   courtesy  -> acesso gratuito permanente (sua loja, parceiros)
-- ====================================================================================

CREATE TABLE IF NOT EXISTS public.subscriptions (
  user_id uuid PRIMARY KEY REFERENCES auth.users(id) ON DELETE CASCADE,
  status text NOT NULL DEFAULT 'trialing'
    CHECK (status IN ('trialing', 'active', 'past_due', 'canceled', 'courtesy')),
  plan text NOT NULL DEFAULT 'pro',
  trial_ends_at timestamptz,
  current_period_end timestamptz,
  payment_method text CHECK (payment_method IN ('card', 'pix')),
  mp_preapproval_id text UNIQUE,
  mp_payer_email text,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

-- Log idempotente de eventos do Mercado Pago (o webhook pode chegar repetido)
CREATE TABLE IF NOT EXISTS public.billing_events (
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  user_id uuid REFERENCES auth.users(id) ON DELETE SET NULL,
  mp_resource text NOT NULL,      -- 'payment' | 'preapproval' | 'authorized_payment'
  mp_id text NOT NULL,
  mp_status text,
  amount numeric,
  payload jsonb,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (mp_resource, mp_id, mp_status)
);

CREATE INDEX IF NOT EXISTS idx_billing_events_user ON public.billing_events (user_id, created_at DESC);

ALTER TABLE public.subscriptions ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.billing_events ENABLE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS "subscriptions_select_own" ON public.subscriptions;
CREATE POLICY "subscriptions_select_own" ON public.subscriptions
  FOR SELECT TO authenticated USING ((SELECT auth.uid()) = user_id);

DROP POLICY IF EXISTS "billing_events_select_own" ON public.billing_events;
CREATE POLICY "billing_events_select_own" ON public.billing_events
  FOR SELECT TO authenticated USING ((SELECT auth.uid()) = user_id);

REVOKE ALL ON public.subscriptions FROM anon, authenticated;
REVOKE ALL ON public.billing_events FROM anon, authenticated;
GRANT SELECT ON public.subscriptions TO authenticated;
GRANT SELECT ON public.billing_events TO authenticated;
GRANT ALL ON public.subscriptions TO service_role;
GRANT ALL ON public.billing_events TO service_role;

DROP TRIGGER IF EXISTS update_subscriptions_updated_at ON public.subscriptions;
CREATE TRIGGER update_subscriptions_updated_at BEFORE UPDATE ON public.subscriptions
  FOR EACH ROW EXECUTE PROCEDURE public.update_updated_at_column();

-- Acesso liberado? (carência de 3 dias após o vencimento)
CREATE OR REPLACE FUNCTION public.subscription_has_access(s public.subscriptions)
RETURNS boolean
LANGUAGE sql
STABLE
SET search_path = public, pg_temp
AS $$
  SELECT CASE
    WHEN s.status = 'courtesy' THEN true
    WHEN s.status = 'trialing' THEN coalesce(s.trial_ends_at > now(), false)
    ELSE coalesce(s.current_period_end + interval '3 days' > now(), false)
  END;
$$;

-- Teste grátis de 7 dias para cada novo cadastro
CREATE OR REPLACE FUNCTION public.handle_new_user_subscription()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
  INSERT INTO public.subscriptions (user_id, status, trial_ends_at)
  VALUES (NEW.id, 'trialing', now() + interval '7 days')
  ON CONFLICT (user_id) DO NOTHING;
  RETURN NEW;
END;
$$;
REVOKE EXECUTE ON FUNCTION public.handle_new_user_subscription() FROM public, anon, authenticated;

DROP TRIGGER IF EXISTS on_auth_user_created_subscription ON auth.users;
CREATE TRIGGER on_auth_user_created_subscription
  AFTER INSERT ON auth.users
  FOR EACH ROW EXECUTE PROCEDURE public.handle_new_user_subscription();

-- Lojistas que já existem ganham 14 dias de teste a partir de hoje.
-- Para dar acesso permanente à SUA loja, rode depois:
--   UPDATE public.subscriptions SET status = 'courtesy'
--   WHERE user_id = (SELECT id FROM auth.users WHERE email = 'seu@email.com');
INSERT INTO public.subscriptions (user_id, status, trial_ends_at)
SELECT u.id, 'trialing', now() + interval '14 days'
FROM auth.users u
ON CONFLICT (user_id) DO NOTHING;

-- Impede o lojista de mudar o próprio `role` ou campos de assinatura legados em profiles
CREATE OR REPLACE FUNCTION public.protect_profile_privileged_columns()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
BEGIN
  -- Só bloqueia chamadas da API (anon/authenticated). SQL Editor e service_role passam.
  IF current_user IN ('anon', 'authenticated') THEN
    NEW.role := OLD.role;
    NEW.subscription_status := OLD.subscription_status;
    NEW.subscription_id := OLD.subscription_id;
    NEW.subscription_end_date := OLD.subscription_end_date;
  END IF;
  RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trg_protect_profile_privileged ON public.profiles;
CREATE TRIGGER trg_protect_profile_privileged
  BEFORE UPDATE ON public.profiles
  FOR EACH ROW EXECUTE PROCEDURE public.protect_profile_privileged_columns();

NOTIFY pgrst, 'reload schema';
