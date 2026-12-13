-- ======================================================================================
-- 0022 — CAIXA FECHADO: recalcular a conferência quando uma movimentação muda
--
-- Ao corrigir a forma de pagamento (ou apagar/editar um lançamento) de um caixa já fechado,
-- o esperado por forma e a quebra/sobra gravados no fechamento ficam desatualizados.
-- Esta função refaz a conta a partir dos lançamentos:
--   • esperado por forma (sem contar o próprio ajuste de quebra/sobra)
--   • recria o ajuste "Ajuste de Caixa" com a diferença atual da gaveta
--   • grava expected_* e diff_total no caixa
-- Caixa sem final_amount (fechamento antigo) só tem o esperado recalculado.
-- ======================================================================================

CREATE OR REPLACE FUNCTION public.recalculate_closed_cash_flow(p_flow_id uuid)
RETURNS public.cash_flows
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_tenant uuid := public.current_tenant_id();
  v_flow public.cash_flows;
  v_cash numeric; v_pix numeric; v_debit numeric; v_card numeric;
  v_adj numeric;
  v_adj_date timestamptz;
BEGIN
  IF NOT public.has_permission('cash_close') THEN
    RAISE EXCEPTION 'Você não tem permissão para alterar o caixa.' USING ERRCODE = '42501';
  END IF;

  SELECT * INTO v_flow FROM public.cash_flows
  WHERE id = p_flow_id AND user_id = v_tenant AND status = 'CLOSED'
  FOR UPDATE;
  IF v_flow.id IS NULL THEN
    RAISE EXCEPTION 'Caixa fechado não encontrado.' USING ERRCODE = 'P0002';
  END IF;

  -- Esperado por forma, sem o ajuste de quebra/sobra
  SELECT
    coalesce(sum(CASE WHEN m = 'cash'  THEN signed END), 0),
    coalesce(sum(CASE WHEN m = 'pix'   THEN signed END), 0),
    coalesce(sum(CASE WHEN m = 'debit' THEN signed END), 0),
    coalesce(sum(CASE WHEN m = 'card'  THEN signed END), 0)
  INTO v_cash, v_pix, v_debit, v_card
  FROM (
    SELECT
      CASE WHEN type = 'income' THEN amount ELSE -amount END AS signed,
      CASE lower(coalesce(payment_method, ''))
        WHEN 'cash' THEN 'cash' WHEN 'dinheiro' THEN 'cash'
        WHEN 'pix' THEN 'pix'
        WHEN 'debit' THEN 'debit'
        WHEN 'card' THEN 'card' WHEN 'credit' THEN 'card'
        ELSE 'other'
      END AS m
    FROM public.transactions
    WHERE cash_flow_id = p_flow_id
      AND kind IS DISTINCT FROM 'adjustment'
  ) t;

  v_cash := coalesce(v_flow.initial_amount, 0) + v_cash;

  -- Quebra/sobra: recria o ajuste com a diferença atual entre a gaveta contada e o esperado
  IF v_flow.final_amount IS NOT NULL THEN
    v_adj := round(v_flow.final_amount - v_cash, 2);

    SELECT min(date) INTO v_adj_date FROM public.transactions
    WHERE cash_flow_id = p_flow_id AND user_id = v_tenant
      AND kind = 'adjustment' AND category = 'Ajuste de Caixa'
      AND description NOT ILIKE 'Ajuste de Abertura%';

    DELETE FROM public.transactions
    WHERE cash_flow_id = p_flow_id AND user_id = v_tenant
      AND kind = 'adjustment' AND category = 'Ajuste de Caixa'
      AND description NOT ILIKE 'Ajuste de Abertura%';

    IF abs(v_adj) >= 0.01 THEN
      INSERT INTO public.transactions (user_id, cash_flow_id, type, kind, amount, description, category, payment_method, date, net_profit)
      VALUES (
        v_tenant, p_flow_id,
        CASE WHEN v_adj < 0 THEN 'expense' ELSE 'income' END,
        'adjustment', abs(v_adj),
        coalesce(nullif(trim(v_flow.closing_observation), ''), CASE WHEN v_adj < 0 THEN 'Quebra de Caixa' ELSE 'Sobra de Caixa' END),
        'Ajuste de Caixa', 'cash', coalesce(v_adj_date, now()), 0
      );
    END IF;
  END IF;

  UPDATE public.cash_flows SET
    expected_cash = v_cash,
    expected_pix = v_pix,
    expected_debit = v_debit,
    expected_card = v_card,
    diff_total = round(
      (coalesce(final_amount, 0) - v_cash)
      + (coalesce(counted_pix, 0) - v_pix)
      + (coalesce(counted_debit, 0) - v_debit)
      + (coalesce(counted_card, 0) - v_card), 2)
  WHERE id = p_flow_id
  RETURNING * INTO v_flow;

  RETURN v_flow;
END;
$$;

REVOKE ALL ON FUNCTION public.recalculate_closed_cash_flow(uuid) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.recalculate_closed_cash_flow(uuid) TO authenticated;

NOTIFY pgrst, 'reload schema';
