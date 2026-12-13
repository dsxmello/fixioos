-- ====================================================================================
-- FIXIO OS - MIGRATION 0007: ISOLAMENTO ENTRE LOJISTAS (SaaS)
-- Migration: 0007_saas_hardening.sql
-- ------------------------------------------------------------------------------------
-- Problemas corrigidos:
--   1. contracts: "public select by token" era USING (true) -> qualquer visitante com a
--      anon key lia TODOS os contratos de TODAS as lojas (CPF, RG, endereço, assinatura).
--   2. contracts: "public update by token" permitia alterar qualquer contrato pendente
--      de qualquer loja, e o app aceitava o `id` no lugar do token.
--   3. service_order_items / service_order_history: leitura pública USING (true).
--      O rastreio público já usa get_os_by_token (SECURITY DEFINER), então a leitura
--      direta fica restrita ao dono.
--
-- O fluxo público de contratos passa a usar RPCs SECURITY DEFINER que exigem o token.
-- ====================================================================================

-- 1. CONTRATOS ---------------------------------------------------------------------
DROP POLICY IF EXISTS "Contracts: public select by token" ON public.contracts;
DROP POLICY IF EXISTS "Contracts: public update by token" ON public.contracts;

CREATE INDEX IF NOT EXISTS idx_contracts_user_created
  ON public.contracts (user_id, created_at DESC);

-- Leitura pública por token
CREATE OR REPLACE FUNCTION public.get_contract_by_token(p_token text)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT to_jsonb(c)
  FROM public.contracts c
  WHERE p_token IS NOT NULL
    AND length(p_token) >= 10
    AND c.public_token = p_token
  LIMIT 1;
$$;

-- Assinatura do comprador por token
CREATE OR REPLACE FUNCTION public.sign_contract_by_token(p_token text, p_signature jsonb)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_row public.contracts;
BEGIN
  IF p_token IS NULL OR length(p_token) < 10 THEN
    RAISE EXCEPTION 'Token inválido' USING ERRCODE = '22023';
  END IF;

  UPDATE public.contracts c
  SET buyer_signature = p_signature || jsonb_build_object('signed', true, 'signed_at', now()),
      status = 'signed',
      updated_at = now()
  WHERE c.public_token = p_token
    AND coalesce((c.buyer_signature->>'signed')::boolean, false) = false
  RETURNING * INTO v_row;

  IF v_row.id IS NULL THEN
    RAISE EXCEPTION 'Contrato não encontrado ou já assinado' USING ERRCODE = 'P0002';
  END IF;

  RETURN to_jsonb(v_row);
END;
$$;

-- Envio do formulário do cliente por token (somente colunas buyer_* liberadas)
CREATE OR REPLACE FUNCTION public.submit_contract_form_by_token(p_token text, p_payload jsonb)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_id uuid;
  v_filtered jsonb;
  v_set text;
  v_row public.contracts;
BEGIN
  IF p_token IS NULL OR length(p_token) < 10 THEN
    RAISE EXCEPTION 'Token inválido' USING ERRCODE = '22023';
  END IF;

  SELECT c.id INTO v_id
  FROM public.contracts c
  WHERE c.public_token = p_token
    AND coalesce((c.buyer_signature->>'signed')::boolean, false) = false;

  IF v_id IS NULL THEN
    RAISE EXCEPTION 'Contrato não encontrado ou já assinado' USING ERRCODE = 'P0002';
  END IF;

  -- Mantém apenas chaves buyer_* que existem de fato como coluna
  SELECT coalesce(jsonb_object_agg(k, v), '{}'::jsonb) INTO v_filtered
  FROM jsonb_each(coalesce(p_payload, '{}'::jsonb)) AS e(k, v)
  WHERE k LIKE 'buyer\_%'
    AND k <> 'buyer_signature'
    AND EXISTS (
      SELECT 1 FROM information_schema.columns col
      WHERE col.table_schema = 'public' AND col.table_name = 'contracts' AND col.column_name = k
    );

  SELECT string_agg(format('%I = (jsonb_populate_record(NULL::public.contracts, $1)).%I', k, k), ', ')
  INTO v_set
  FROM jsonb_object_keys(v_filtered) AS k;

  IF v_set IS NOT NULL THEN
    EXECUTE format('UPDATE public.contracts SET %s WHERE id = $2', v_set) USING v_filtered, v_id;
  END IF;

  UPDATE public.contracts
  SET client_form_submitted = true,
      client_form_submitted_at = now(),
      status = 'pending_signature',
      updated_at = now()
  WHERE id = v_id
  RETURNING * INTO v_row;

  RETURN to_jsonb(v_row);
END;
$$;

REVOKE ALL ON FUNCTION public.get_contract_by_token(text) FROM public;
REVOKE ALL ON FUNCTION public.sign_contract_by_token(text, jsonb) FROM public;
REVOKE ALL ON FUNCTION public.submit_contract_form_by_token(text, jsonb) FROM public;
GRANT EXECUTE ON FUNCTION public.get_contract_by_token(text) TO anon, authenticated;
GRANT EXECUTE ON FUNCTION public.sign_contract_by_token(text, jsonb) TO anon, authenticated;
GRANT EXECUTE ON FUNCTION public.submit_contract_form_by_token(text, jsonb) TO anon, authenticated;

-- 2. ITENS E HISTÓRICO DE OS -------------------------------------------------------
DROP POLICY IF EXISTS "OS Items: public read" ON public.service_order_items;
DROP POLICY IF EXISTS "OS Items: owner select" ON public.service_order_items;
CREATE POLICY "OS Items: owner select" ON public.service_order_items
  FOR SELECT TO authenticated USING ((SELECT auth.uid()) = user_id);

DROP POLICY IF EXISTS "OS History: public read" ON public.service_order_history;
DROP POLICY IF EXISTS "OS History: owner select" ON public.service_order_history;
CREATE POLICY "OS History: owner select" ON public.service_order_history
  FOR SELECT TO authenticated USING ((SELECT auth.uid()) = user_id);

NOTIFY pgrst, 'reload schema';
