-- ====================================================================================
-- FIXIO OS - Migration: 0004_os_status_transition.sql
-- Transição atômica de status da OS: status + service_order_history + itens
-- recebidos na MESMA transação. Usada por services/osTransitions.ts (applyTransition).
-- Idempotente: pode rodar quantas vezes quiser.
-- ====================================================================================

-- 1. Colunas usadas pelo fluxo de OS (no-op se já existirem)
ALTER TABLE public.service_orders ADD COLUMN IF NOT EXISTS client_id UUID;
ALTER TABLE public.service_orders ADD COLUMN IF NOT EXISTS client_address TEXT;
ALTER TABLE public.service_orders ADD COLUMN IF NOT EXISTS applied_cashback NUMERIC DEFAULT 0;

ALTER TABLE public.service_order_items ADD COLUMN IF NOT EXISTS cost NUMERIC DEFAULT 0;
ALTER TABLE public.service_order_items ADD COLUMN IF NOT EXISTS labor NUMERIC DEFAULT 0;
ALTER TABLE public.service_order_items ADD COLUMN IF NOT EXISTS margin NUMERIC DEFAULT 0;
ALTER TABLE public.service_order_items ADD COLUMN IF NOT EXISTS on_order BOOLEAN DEFAULT FALSE;
ALTER TABLE public.service_order_items ADD COLUMN IF NOT EXISTS procurement_status TEXT;

ALTER TABLE public.service_orders ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.service_order_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.service_order_history ENABLE ROW LEVEL SECURITY;

-- 2. RPC atômica (remove versão anterior antes de recriar)
DROP FUNCTION IF EXISTS public.apply_os_status_transition(UUID, TEXT, JSONB, JSONB, TEXT, TEXT, TEXT);

CREATE FUNCTION public.apply_os_status_transition(
  p_os_id UUID,
  p_new_status TEXT,
  p_updates JSONB DEFAULT '{}'::jsonb,   -- campos da OS p/ salvar junto (só colunas da whitelist)
  p_items JSONB DEFAULT NULL,           -- itens novos (formato do form); NULL = não altera
  p_history_status TEXT DEFAULT NULL,   -- título do histórico
  p_history_description TEXT DEFAULT NULL,
  p_history_type TEXT DEFAULT 'status'
)
RETURNS VOID
LANGUAGE plpgsql
SECURITY INVOKER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_user_id UUID := auth.uid();
  v_current TEXT;
  v_mark_items BOOLEAN := p_new_status IN ('Concluído', 'Entregue');
  v_allowed TEXT[] := ARRAY[
    'client_id','client_name','client_phone','client_document','client_address',
    'device_model','device_icon','device_imei','device_color','serial_number',
    'defect_reported','technical_report','accessories','unlock_pattern','unlock_type',
    'checklist','total_parts','total_labor','total_price','applied_cashback',
    'public_token','approved_by_client','warranty','technician','estimated_time',
    'public_notes','photos'
  ];
  v_key TEXT;
  v_set TEXT := '';
BEGIN
  IF p_new_status NOT IN ('Pendente','Em Análise','Orçado','Aguardando Peça',
                          'Concluído','Entregue','Pago','Reprovado') THEN
    RAISE EXCEPTION 'Status de OS inválido: %', p_new_status;
  END IF;

  -- Bloqueia a linha da OS do dono (só o dono transiciona, via RLS)
  SELECT status INTO v_current
  FROM public.service_orders
  WHERE id = p_os_id AND user_id = v_user_id
  FOR UPDATE;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'OS não encontrada ou sem permissão.';
  END IF;
  IF v_current = p_new_status THEN
    RAISE EXCEPTION 'A OS já está neste status.';
  END IF;

  -- Monta o UPDATE só com as colunas permitidas (whitelist) presentes em p_updates
  IF p_updates IS NOT NULL THEN
    FOR v_key IN SELECT jsonb_object_keys(p_updates) LOOP
      IF v_key = ANY(v_allowed) AND jsonb_typeof(p_updates->v_key) <> 'null' THEN
        v_set := v_set || format('%I = %L, ', v_key, p_updates->v_key);
      END IF;
    END LOOP;
  END IF;

  EXECUTE format(
    'UPDATE public.service_orders SET status = $1, %s updated_at = NOW() WHERE id = $2 AND user_id = $3',
    v_set
  ) USING p_new_status, p_os_id, v_user_id;

  -- Histórico na MESMA transação
  IF p_history_status IS NOT NULL THEN
    INSERT INTO public.service_order_history (os_id, user_id, status, type, description)
    VALUES (p_os_id, v_user_id, p_history_status, p_history_type, p_history_description);
  END IF;

  -- Itens: substitui quando enviados; Concluído/Entregue marca tudo como recebido
  IF p_items IS NOT NULL THEN
    DELETE FROM public.service_order_items WHERE os_id = p_os_id AND user_id = v_user_id;

    INSERT INTO public.service_order_items
      (os_id, user_id, product_id, name, quantity, unit_price, cost, labor, margin, on_order, procurement_status)
    SELECT p_os_id, v_user_id,
           NULLIF(r.product_id, '')::uuid,
           r.name,
           COALESCE(r.quantity, 1),
           COALESCE(r.unit_price, 0),
           COALESCE(r.cost, 0),
           COALESCE(r.labor, 0),
           COALESCE(r.margin, 0),
           CASE WHEN v_mark_items THEN FALSE ELSE COALESCE(r.on_order, FALSE) END,
           CASE WHEN v_mark_items THEN 'Recebido' ELSE r.procurement_status END
    FROM jsonb_to_recordset(p_items) AS r(
      product_id TEXT, name TEXT, quantity INTEGER, unit_price NUMERIC,
      cost NUMERIC, labor NUMERIC, margin NUMERIC,
      on_order BOOLEAN, procurement_status TEXT
    );
  ELSEIF v_mark_items THEN
    UPDATE public.service_order_items
    SET on_order = FALSE, procurement_status = 'Recebido'
    WHERE os_id = p_os_id AND user_id = v_user_id;
  END IF;
END;
$$;

-- 3. Permissões: só usuários autenticados (dono via RLS)
REVOKE EXECUTE ON FUNCTION public.apply_os_status_transition(UUID, TEXT, JSONB, JSONB, TEXT, TEXT, TEXT) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION public.apply_os_status_transition(UUID, TEXT, JSONB, JSONB, TEXT, TEXT, TEXT) TO authenticated;

-- Recarrega o cache do schema no PostgREST
NOTIFY pgrst, 'reload schema';
