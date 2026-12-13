-- ======================================================================================
-- 0016 — CAIXA: sangria/suprimento, débito ≠ crédito, taxas por parcela e fechamento
--
--   transactions.kind      o que o lançamento É (para o faturamento não contar sangria e
--                          suprimento como venda/despesa):
--                          sale | expense | withdrawal (sangria) | deposit (suprimento) | adjustment
--   transactions.fee_amount / installments  taxa da maquininha e parcelas (crédito)
--   transactions.created_by quem lançou
--   payment_method          cash | pix | debit | card (= crédito; nome antigo mantido)
--
--   cash_flows              quem abriu/fechou, esperado × contado por forma, diferença
--   profiles.card_fees      taxas da maquininha: {"debit": 1.99, "credit": {"1": 4.99, ..., "12": 15}}
--   close_cash_flow()       fecha o caixa calculando o esperado no banco; diferença de
--                           R$ 5 ou mais (em qualquer forma) exige justificativa
-- ======================================================================================

-- 1. LANÇAMENTOS -----------------------------------------------------------------------
ALTER TABLE public.transactions ADD COLUMN IF NOT EXISTS kind text;
ALTER TABLE public.transactions ADD COLUMN IF NOT EXISTS fee_amount numeric(12,2) NOT NULL DEFAULT 0;
ALTER TABLE public.transactions ADD COLUMN IF NOT EXISTS installments integer;
ALTER TABLE public.transactions ADD COLUMN IF NOT EXISTS created_by uuid REFERENCES auth.users(id) ON DELETE SET NULL DEFAULT auth.uid();

UPDATE public.transactions
SET kind = CASE
  WHEN category = 'Ajuste de Caixa' OR description ILIKE 'Ajuste de Abertura%' THEN 'adjustment'
  WHEN type = 'income' THEN 'sale'
  ELSE 'expense'
END
WHERE kind IS NULL;

-- Lançamentos antigos/sem kind: deduz do tipo
CREATE OR REPLACE FUNCTION public.transactions_default_kind()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
BEGIN
  IF NEW.kind IS NULL THEN
    NEW.kind := CASE
      WHEN NEW.category = 'Ajuste de Caixa' THEN 'adjustment'
      WHEN NEW.type = 'income' THEN 'sale'
      ELSE 'expense'
    END;
  END IF;
  RETURN NEW;
END;
$$;
DROP TRIGGER IF EXISTS trg_transactions_default_kind ON public.transactions;
CREATE TRIGGER trg_transactions_default_kind
  BEFORE INSERT ON public.transactions
  FOR EACH ROW EXECUTE FUNCTION public.transactions_default_kind();

-- Débito nunca foi aceito pelo banco (a entrega da OS oferecia e falhava ao gravar)
ALTER TABLE public.transactions DROP CONSTRAINT IF EXISTS transactions_payment_method_check;
ALTER TABLE public.transactions ADD CONSTRAINT transactions_payment_method_check
  CHECK (payment_method IN ('pix', 'cash', 'card', 'credit', 'debit'));

ALTER TABLE public.transactions DROP CONSTRAINT IF EXISTS transactions_kind_check;
ALTER TABLE public.transactions ADD CONSTRAINT transactions_kind_check
  CHECK (kind IN ('sale', 'expense', 'withdrawal', 'deposit', 'adjustment'));

-- 2. CAIXA -----------------------------------------------------------------------------
ALTER TABLE public.cash_flows ADD COLUMN IF NOT EXISTS opened_by uuid REFERENCES auth.users(id) ON DELETE SET NULL DEFAULT auth.uid();
ALTER TABLE public.cash_flows ADD COLUMN IF NOT EXISTS closed_by uuid REFERENCES auth.users(id) ON DELETE SET NULL;
ALTER TABLE public.cash_flows ADD COLUMN IF NOT EXISTS closed_at timestamptz;
ALTER TABLE public.cash_flows ADD COLUMN IF NOT EXISTS counted_debit numeric(12,2);
ALTER TABLE public.cash_flows ADD COLUMN IF NOT EXISTS expected_cash numeric(12,2);
ALTER TABLE public.cash_flows ADD COLUMN IF NOT EXISTS expected_pix numeric(12,2);
ALTER TABLE public.cash_flows ADD COLUMN IF NOT EXISTS expected_debit numeric(12,2);
ALTER TABLE public.cash_flows ADD COLUMN IF NOT EXISTS expected_card numeric(12,2);
ALTER TABLE public.cash_flows ADD COLUMN IF NOT EXISTS diff_total numeric(12,2);

-- 3. TAXAS DA MAQUININHA ---------------------------------------------------------------
ALTER TABLE public.profiles ADD COLUMN IF NOT EXISTS card_fees jsonb;
UPDATE public.profiles
SET card_fees = jsonb_build_object(
  'debit', 1.99,
  'credit', jsonb_build_object('1', coalesce(default_card_fee, 4.99))
)
WHERE card_fees IS NULL;

-- 4. FECHAMENTO ------------------------------------------------------------------------
-- Valor de uma forma de pagamento no caixa (entradas - saídas). Crédito = 'card'.
CREATE OR REPLACE FUNCTION public.cash_flow_method_total(p_flow uuid, p_method text)
RETURNS numeric
LANGUAGE sql
STABLE
SET search_path = public, pg_temp
AS $$
  SELECT coalesce(sum(CASE WHEN type = 'income' THEN amount ELSE -amount END), 0)
  FROM public.transactions
  WHERE cash_flow_id = p_flow
    AND CASE lower(coalesce(payment_method, ''))
          WHEN 'cash' THEN 'cash' WHEN 'dinheiro' THEN 'cash'
          WHEN 'pix' THEN 'pix'
          WHEN 'debit' THEN 'debit'
          WHEN 'card' THEN 'card' WHEN 'credit' THEN 'card'
          ELSE 'other'
        END = p_method;
$$;

CREATE OR REPLACE FUNCTION public.close_cash_flow(
  p_flow_id uuid,
  p_counted_cash numeric,
  p_counted_pix numeric,
  p_counted_debit numeric,
  p_counted_card numeric,
  p_justification text DEFAULT NULL
)
RETURNS public.cash_flows
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_tenant uuid := public.current_tenant_id();
  v_flow public.cash_flows;
  v_exp_cash numeric; v_exp_pix numeric; v_exp_debit numeric; v_exp_card numeric;
  v_diff_cash numeric; v_max_diff numeric;
BEGIN
  IF NOT public.has_permission('cash_close') THEN
    RAISE EXCEPTION 'Você não tem permissão para fechar o caixa.' USING ERRCODE = '42501';
  END IF;

  SELECT * INTO v_flow FROM public.cash_flows
  WHERE id = p_flow_id AND user_id = v_tenant AND status = 'OPEN'
  FOR UPDATE;
  IF v_flow.id IS NULL THEN
    RAISE EXCEPTION 'Caixa não encontrado ou já fechado.' USING ERRCODE = 'P0002';
  END IF;

  v_exp_cash  := coalesce(v_flow.initial_amount, 0) + public.cash_flow_method_total(p_flow_id, 'cash');
  v_exp_pix   := public.cash_flow_method_total(p_flow_id, 'pix');
  v_exp_debit := public.cash_flow_method_total(p_flow_id, 'debit');
  v_exp_card  := public.cash_flow_method_total(p_flow_id, 'card');

  v_diff_cash := round(coalesce(p_counted_cash, 0) - v_exp_cash, 2);
  v_max_diff := greatest(
    abs(v_diff_cash),
    abs(coalesce(p_counted_pix, 0) - v_exp_pix),
    abs(coalesce(p_counted_debit, 0) - v_exp_debit),
    abs(coalesce(p_counted_card, 0) - v_exp_card)
  );
  IF v_max_diff >= 5 AND length(trim(coalesce(p_justification, ''))) < 3 THEN
    RAISE EXCEPTION 'JUSTIFICATIVA_OBRIGATORIA' USING ERRCODE = 'P0001',
      DETAIL = 'Diferença de R$ 5 ou mais: explique o motivo para fechar o caixa.';
  END IF;

  -- Quebra/sobra do dinheiro vira um ajuste (não entra no faturamento)
  IF abs(v_diff_cash) >= 0.01 THEN
    INSERT INTO public.transactions (user_id, cash_flow_id, type, kind, amount, description, category, payment_method, date, net_profit)
    VALUES (
      v_tenant, p_flow_id,
      CASE WHEN v_diff_cash < 0 THEN 'expense' ELSE 'income' END,
      'adjustment', abs(v_diff_cash),
      coalesce(nullif(trim(p_justification), ''), CASE WHEN v_diff_cash < 0 THEN 'Quebra de Caixa' ELSE 'Sobra de Caixa' END),
      'Ajuste de Caixa', 'cash', now(), 0
    );
  END IF;

  UPDATE public.cash_flows SET
    status = 'CLOSED',
    final_amount = coalesce(p_counted_cash, 0),
    counted_pix = coalesce(p_counted_pix, 0),
    counted_debit = coalesce(p_counted_debit, 0),
    counted_card = coalesce(p_counted_card, 0),
    expected_cash = v_exp_cash,
    expected_pix = v_exp_pix,
    expected_debit = v_exp_debit,
    expected_card = v_exp_card,
    diff_total = round(
      (coalesce(p_counted_cash, 0) - v_exp_cash) + (coalesce(p_counted_pix, 0) - v_exp_pix)
      + (coalesce(p_counted_debit, 0) - v_exp_debit) + (coalesce(p_counted_card, 0) - v_exp_card), 2),
    closing_observation = nullif(trim(p_justification), ''),
    closed_by = auth.uid(),
    closed_at = now()
  WHERE id = p_flow_id
  RETURNING * INTO v_flow;

  RETURN v_flow;
END;
$$;
REVOKE ALL ON FUNCTION public.close_cash_flow(uuid, numeric, numeric, numeric, numeric, text) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.close_cash_flow(uuid, numeric, numeric, numeric, numeric, text) TO authenticated;

-- Pagamento ao fornecedor já é uma despesa normal (kind padrão 'expense'); nada a mudar.

NOTIFY pgrst, 'reload schema';
