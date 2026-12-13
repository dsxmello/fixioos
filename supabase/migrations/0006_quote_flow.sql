-- ====================================================================================
-- 0006 — Fluxo de Orçamentos (página /orcamentos)
--
-- Um orçamento é uma OS com status 'Orçado' criada pelo formulário rápido.
-- O cliente aprova/reprova pelo MESMO link de compartilhamento (/tracking/:token).
-- Ao aprovar, a OS é "gerada" usando o MESMO id e o MESMO public_token — ou seja,
-- o link do orçamento passa a mostrar a OS automaticamente.
--
-- Mudança desta migration: ao aprovar, o status inicial da OS gerada passa a ser
-- 'Pendente' (OS criada, aguardando a assistência completar os dados e iniciar)
-- em vez de 'Aguardando Peça' (que pressupunha peça já encomendada).
-- ====================================================================================

CREATE OR REPLACE FUNCTION approve_os(p_token TEXT, p_approved BOOLEAN)
RETURNS VOID AS $$
DECLARE
  v_os_id UUID;
  v_user_id UUID;
  v_os_number INTEGER;
  v_client_name TEXT;
BEGIN
  SELECT id, user_id, os_number, client_name
  INTO v_os_id, v_user_id, v_os_number, v_client_name
  FROM service_orders
  WHERE public_token = p_token;

  IF v_os_id IS NULL THEN
    RAISE EXCEPTION 'OS não encontrada';
  END IF;

  UPDATE service_orders
  SET
    approved_by_client = p_approved,
    status = CASE WHEN p_approved THEN 'Pendente' ELSE 'Reprovado' END,
    updated_at = NOW()
  WHERE id = v_os_id;

  INSERT INTO service_order_history (os_id, user_id, status, description)
  VALUES (
    v_os_id,
    v_user_id,
    CASE WHEN p_approved THEN 'Aprovado pelo Cliente' ELSE 'Reprovado pelo Cliente' END,
    CASE
      WHEN p_approved THEN 'O cliente aprovou o orçamento via link. A OS foi gerada e está pronta para execução.'
      ELSE 'O cliente reprovou o orçamento.'
    END
  );

  INSERT INTO activities (user_id, type, title, description, read, date)
  VALUES (
    v_user_id,
    'OS_STATUS',
    CASE WHEN p_approved THEN 'Orçamento aprovado pelo cliente' ELSE 'Orçamento reprovado pelo cliente' END,
    'OS #' || COALESCE(v_os_number::text, v_os_id::text) || ' — ' || COALESCE(v_client_name, 'Cliente'),
    FALSE,
    NOW()
  );
END;
$$ SET search_path = public, pg_temp LANGUAGE plpgsql SECURITY DEFINER;

GRANT EXECUTE ON FUNCTION approve_os(TEXT, BOOLEAN) TO anon, authenticated;
