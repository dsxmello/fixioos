-- ====================================================================================
-- FIXIO OS - MIGRATION 0011: BLOQUEIO DE ASSINATURA VENCIDA NO BANCO
-- Migration: 0011_subscription_enforcement.sql
-- Rodar DEPOIS da 0010.
-- ------------------------------------------------------------------------------------
-- Lojista com assinatura vencida (já passada a carência de 3 dias) não consegue mais
-- GRAVAR nas tabelas de negócio. A LEITURA continua liberada: ele vê os próprios dados
-- e consegue pagar para reativar.
--
-- Por que trigger e não política RLS: funções SECURITY DEFINER chamadas pelo lojista
-- (ex.: apply_os_status_transition) ignoram a RLS, mas os triggers sempre disparam.
-- O trigger olha a identidade do JWT da requisição (auth.role/auth.uid), então:
--   - lojista logado gravando os próprios dados  -> checa a assinatura
--   - cliente pelo link público (anon)           -> liberado (aprovar orçamento, assinar)
--   - service_role (webhook, cron) e SQL Editor  -> liberado
--
-- Continuam liberadas para o lojista vencido: profiles, stores (configurações) e
-- push_subscriptions, além da cobrança (feita pela service_role).
-- ====================================================================================

-- Acesso do lojista. Sem linha em subscriptions = liberado (nunca travar por falta
-- de dado; todo usuário recebe a linha no cadastro pela 0009).
CREATE OR REPLACE FUNCTION public.tenant_has_access(p_user_id uuid)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT coalesce(
    (SELECT public.subscription_has_access(s) FROM public.subscriptions s WHERE s.user_id = p_user_id),
    true
  );
$$;
REVOKE ALL ON FUNCTION public.tenant_has_access(uuid) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.tenant_has_access(uuid) TO authenticated, service_role;

CREATE OR REPLACE FUNCTION public.enforce_active_subscription()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
  v_owner uuid;
  v_uid uuid := auth.uid();
BEGIN
  IF coalesce(auth.role(), '') <> 'authenticated' OR v_uid IS NULL THEN
    RETURN coalesce(NEW, OLD);
  END IF;

  v_owner := CASE WHEN TG_OP = 'DELETE' THEN OLD.user_id ELSE NEW.user_id END;

  -- Só barra o lojista mexendo nos próprios dados
  IF v_owner = v_uid AND NOT public.tenant_has_access(v_uid) THEN
    RAISE EXCEPTION 'ASSINATURA_VENCIDA'
      USING ERRCODE = 'P0001',
            DETAIL = 'Sua assinatura do FixioOS venceu. Renove em /assinatura para voltar a salvar.',
            HINT = 'subscription_expired';
  END IF;

  RETURN coalesce(NEW, OLD);
END;
$$;

-- Aplica em todas as tabelas de negócio que existirem e tiverem user_id
DO $$
DECLARE
  t text;
  tables text[] := ARRAY[
    'service_orders', 'service_order_items', 'service_order_history',
    'transactions', 'cash_flows', 'fixed_expenses',
    'products', 'suppliers', 'service_templates', 'showcase_items',
    'contracts', 'calendar_events', 'activities', 'reminders', 'leads'
  ];
BEGIN
  FOREACH t IN ARRAY tables LOOP
    IF EXISTS (
      SELECT 1 FROM information_schema.columns
      WHERE table_schema = 'public' AND table_name = t AND column_name = 'user_id'
    ) THEN
      EXECUTE format('DROP TRIGGER IF EXISTS trg_enforce_subscription ON public.%I', t);
      EXECUTE format(
        'CREATE TRIGGER trg_enforce_subscription BEFORE INSERT OR UPDATE OR DELETE ON public.%I
           FOR EACH ROW EXECUTE FUNCTION public.enforce_active_subscription()', t);
      RAISE NOTICE 'Bloqueio de assinatura ativado em %', t;
    ELSE
      RAISE NOTICE 'Tabela % não existe ou não tem user_id — ignorada', t;
    END IF;
  END LOOP;
END $$;

NOTIFY pgrst, 'reload schema';
