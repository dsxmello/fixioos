-- ======================================================================================
-- 0013 — ENCOMENDAS DE PEÇAS E CONTAS A PAGAR POR FORNECEDOR
--
-- Fluxo da loja: o cliente chega → a peça é pedida ao fornecedor → o serviço é feito →
-- o fornecedor é pago depois (às vezes várias peças de uma vez) ou na hora.
--
--   part_orders        uma peça encomendada: a pedir → pedida (a caminho) → recebida
--                      (ou cancelada). Fica ligada à OS e ao fornecedor.
--   supplier_payments  um pagamento ao fornecedor, que pode quitar várias peças. Gera um
--                      único lançamento de saída no caixa ("Compra de Peças").
--
-- Os itens da OS (service_order_items) são apagados e recriados a cada salvamento, então
-- a encomenda NÃO aponta para o id do item: é casada por OS + nome da peça, e gatilhos
-- mantêm procurement_status/cost dos itens em sincronia com a encomenda.
-- ======================================================================================

-- 1. TABELAS ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.supplier_payments (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
  supplier_id uuid REFERENCES public.suppliers(id) ON DELETE SET NULL,
  amount numeric(12,2) NOT NULL CHECK (amount > 0),
  payment_method text NOT NULL DEFAULT 'pix',
  transaction_id uuid REFERENCES public.transactions(id) ON DELETE SET NULL,
  note text,
  paid_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES auth.users(id) ON DELETE SET NULL DEFAULT auth.uid(),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.part_orders (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
  os_id uuid REFERENCES public.service_orders(id) ON DELETE SET NULL,
  supplier_id uuid REFERENCES public.suppliers(id) ON DELETE SET NULL,
  description text NOT NULL CHECK (length(trim(description)) > 0),
  quantity integer NOT NULL DEFAULT 1 CHECK (quantity > 0),
  unit_cost numeric(12,2) NOT NULL DEFAULT 0 CHECK (unit_cost >= 0),
  status text NOT NULL DEFAULT 'requested' CHECK (status IN ('requested', 'ordered', 'received', 'canceled')),
  payment_id uuid REFERENCES public.supplier_payments(id) ON DELETE SET NULL,
  ordered_at timestamptz,
  received_at timestamptz,
  created_by uuid REFERENCES auth.users(id) ON DELETE SET NULL DEFAULT auth.uid(),
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_part_orders_user_status ON public.part_orders(user_id, status);
CREATE INDEX IF NOT EXISTS idx_part_orders_os ON public.part_orders(os_id, lower(trim(description)));
CREATE INDEX IF NOT EXISTS idx_part_orders_unpaid ON public.part_orders(user_id, supplier_id) WHERE payment_id IS NULL;
CREATE INDEX IF NOT EXISTS idx_supplier_payments_user ON public.supplier_payments(user_id, paid_at DESC);

ALTER TABLE public.part_orders ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.supplier_payments ENABLE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS tenant_access ON public.part_orders;
CREATE POLICY tenant_access ON public.part_orders FOR ALL TO authenticated
  USING (user_id = (SELECT public.current_tenant_id()))
  WITH CHECK (user_id = (SELECT public.current_tenant_id()));

-- Pagamentos: leitura pela loja; criação só pela RPC pay_supplier (que confere a permissão)
DROP POLICY IF EXISTS tenant_read ON public.supplier_payments;
CREATE POLICY tenant_read ON public.supplier_payments FOR SELECT TO authenticated
  USING (user_id = (SELECT public.current_tenant_id()));

-- Assinatura vencida bloqueia gravação, como nas outras tabelas da loja
DROP TRIGGER IF EXISTS trg_enforce_subscription ON public.part_orders;
CREATE TRIGGER trg_enforce_subscription BEFORE INSERT OR UPDATE OR DELETE ON public.part_orders
  FOR EACH ROW EXECUTE FUNCTION public.enforce_active_subscription();
DROP TRIGGER IF EXISTS trg_enforce_subscription ON public.supplier_payments;
CREATE TRIGGER trg_enforce_subscription BEFORE INSERT OR UPDATE OR DELETE ON public.supplier_payments
  FOR EACH ROW EXECUTE FUNCTION public.enforce_active_subscription();

-- 2. SINCRONIA COM OS ITENS DA OS ------------------------------------------------------
CREATE OR REPLACE FUNCTION public.part_status_to_procurement(p_status text)
RETURNS text
LANGUAGE sql
IMMUTABLE
AS $$
  SELECT CASE p_status
    WHEN 'ordered' THEN 'Comprado'
    WHEN 'received' THEN 'Recebido'
    ELSE 'Aguardando Compra'
  END;
$$;

-- Encomenda ativa (não cancelada) da peça nesta OS
CREATE OR REPLACE FUNCTION public.find_part_order(p_user uuid, p_os uuid, p_name text)
RETURNS public.part_orders
LANGUAGE sql
STABLE
SET search_path = public, pg_temp
AS $$
  SELECT * FROM public.part_orders
  WHERE user_id = p_user AND os_id = p_os
    AND lower(trim(description)) = lower(trim(p_name))
    AND status <> 'canceled'
  ORDER BY created_at DESC
  LIMIT 1;
$$;

-- Item marcado como encomenda: herda status/custo da encomenda existente (o item é
-- recriado a cada salvamento da OS e não pode "voltar" para Aguardando Compra)
CREATE OR REPLACE FUNCTION public.service_order_items_sync_from_part()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
  p public.part_orders;
BEGIN
  IF NOT coalesce(NEW.on_order, false) OR NEW.os_id IS NULL THEN
    RETURN NEW;
  END IF;
  p := public.find_part_order(NEW.user_id, NEW.os_id, NEW.name);
  IF p.id IS NOT NULL THEN
    NEW.procurement_status := public.part_status_to_procurement(p.status);
    IF p.status = 'received' THEN
      NEW.on_order := false;
    END IF;
    IF p.unit_cost > 0 THEN
      NEW.cost := p.unit_cost;
    END IF;
  ELSIF NEW.procurement_status IS NULL THEN
    NEW.procurement_status := 'Aguardando Compra';
  END IF;
  RETURN NEW;
END;
$$;
DROP TRIGGER IF EXISTS trg_items_sync_from_part ON public.service_order_items;
CREATE TRIGGER trg_items_sync_from_part
  BEFORE INSERT OR UPDATE OF on_order, name, procurement_status ON public.service_order_items
  FOR EACH ROW EXECUTE FUNCTION public.service_order_items_sync_from_part();

-- Item novo marcado como encomenda: cria a encomenda "a pedir" (uma por peça da OS)
CREATE OR REPLACE FUNCTION public.service_order_items_create_part()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
BEGIN
  -- OS concluída/entregue marca as peças como recebidas: a encomenda acompanha
  IF NEW.procurement_status = 'Recebido' AND NEW.os_id IS NOT NULL THEN
    UPDATE public.part_orders SET status = 'received'
    WHERE user_id = NEW.user_id AND os_id = NEW.os_id
      AND lower(trim(description)) = lower(trim(NEW.name))
      AND status IN ('requested', 'ordered');
    RETURN NEW;
  END IF;

  IF coalesce(NEW.on_order, false) AND NEW.os_id IS NOT NULL
     AND (public.find_part_order(NEW.user_id, NEW.os_id, NEW.name)).id IS NULL THEN
    INSERT INTO public.part_orders (user_id, os_id, description, quantity, unit_cost, status, ordered_at)
    VALUES (
      NEW.user_id, NEW.os_id, trim(NEW.name), greatest(coalesce(NEW.quantity, 1), 1),
      greatest(coalesce(NEW.cost, 0), 0),
      CASE NEW.procurement_status WHEN 'Comprado' THEN 'ordered' ELSE 'requested' END,
      CASE NEW.procurement_status WHEN 'Comprado' THEN now() END
    );
  END IF;
  RETURN NEW;
END;
$$;
DROP TRIGGER IF EXISTS trg_items_create_part ON public.service_order_items;
CREATE TRIGGER trg_items_create_part
  AFTER INSERT OR UPDATE OF on_order, procurement_status ON public.service_order_items
  FOR EACH ROW EXECUTE FUNCTION public.service_order_items_create_part();

-- Encomenda mudou: espelha nos itens da OS e tira a OS de "Aguardando Peça" quando
-- todas as peças chegaram
CREATE OR REPLACE FUNCTION public.part_orders_touch()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
BEGIN
  NEW.updated_at := now();
  IF NEW.status = 'ordered' AND NEW.ordered_at IS NULL THEN NEW.ordered_at := now(); END IF;
  IF NEW.status = 'received' AND NEW.received_at IS NULL THEN NEW.received_at := now(); END IF;
  RETURN NEW;
END;
$$;
DROP TRIGGER IF EXISTS trg_part_orders_touch ON public.part_orders;
CREATE TRIGGER trg_part_orders_touch
  BEFORE INSERT OR UPDATE ON public.part_orders
  FOR EACH ROW EXECUTE FUNCTION public.part_orders_touch();

-- Roda DEPOIS de gravar: o gatilho dos itens relê a encomenda e já vê o status novo
CREATE OR REPLACE FUNCTION public.part_orders_sync_to_items()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
  v_os_status text;
BEGIN
  IF NEW.os_id IS NULL THEN
    RETURN NEW;
  END IF;

  IF NEW.status = 'canceled' THEN
    -- peça cancelada deixa de ser encomenda na OS
    UPDATE public.service_order_items
    SET on_order = false, procurement_status = NULL
    WHERE os_id = NEW.os_id AND user_id = NEW.user_id
      AND lower(trim(name)) = lower(trim(NEW.description)) AND on_order;
  ELSIF NEW.status IS DISTINCT FROM OLD.status OR NEW.unit_cost IS DISTINCT FROM OLD.unit_cost THEN
    UPDATE public.service_order_items
    SET procurement_status = public.part_status_to_procurement(NEW.status),
        on_order = (NEW.status <> 'received'),
        cost = CASE WHEN NEW.unit_cost > 0 THEN NEW.unit_cost ELSE cost END
    WHERE os_id = NEW.os_id AND user_id = NEW.user_id
      AND lower(trim(name)) = lower(trim(NEW.description))
      AND (on_order OR procurement_status IS NOT NULL);
  END IF;

  IF NEW.status IN ('received', 'canceled') AND OLD.status NOT IN ('received', 'canceled') THEN
    SELECT status INTO v_os_status FROM public.service_orders WHERE id = NEW.os_id;
    IF v_os_status = 'Aguardando Peça' AND NOT EXISTS (
      SELECT 1 FROM public.part_orders
      WHERE os_id = NEW.os_id AND id <> NEW.id AND status IN ('requested', 'ordered')
    ) THEN
      UPDATE public.service_orders SET status = 'Em Análise', updated_at = now() WHERE id = NEW.os_id;
      INSERT INTO public.service_order_history (os_id, user_id, status, type, description)
      VALUES (NEW.os_id, NEW.user_id, 'Em Análise', 'status', 'Peças recebidas — OS voltou para a bancada.');
    END IF;
  END IF;
  RETURN NEW;
END;
$$;
DROP TRIGGER IF EXISTS trg_part_orders_sync ON public.part_orders;
CREATE TRIGGER trg_part_orders_sync
  AFTER UPDATE ON public.part_orders
  FOR EACH ROW EXECUTE FUNCTION public.part_orders_sync_to_items();

-- OS excluída: o que ainda não foi pedido é cancelado (o já pedido continua como dívida)
CREATE OR REPLACE FUNCTION public.service_orders_cancel_parts()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
BEGIN
  UPDATE public.part_orders SET status = 'canceled'
  WHERE os_id = OLD.id AND status = 'requested';
  RETURN OLD;
END;
$$;
DROP TRIGGER IF EXISTS trg_service_orders_cancel_parts ON public.service_orders;
CREATE TRIGGER trg_service_orders_cancel_parts
  BEFORE DELETE ON public.service_orders
  FOR EACH ROW EXECUTE FUNCTION public.service_orders_cancel_parts();

-- Peças já marcadas como encomenda antes desta migração
INSERT INTO public.part_orders (user_id, os_id, description, quantity, unit_cost, status, ordered_at)
SELECT DISTINCT ON (i.os_id, lower(trim(i.name)))
  i.user_id, i.os_id, trim(i.name), greatest(coalesce(i.quantity, 1), 1), greatest(coalesce(i.cost, 0), 0),
  CASE i.procurement_status WHEN 'Comprado' THEN 'ordered' ELSE 'requested' END,
  CASE i.procurement_status WHEN 'Comprado' THEN now() END
FROM public.service_order_items i
WHERE i.on_order AND i.os_id IS NOT NULL AND coalesce(i.procurement_status, '') <> 'Recebido'
  AND NOT EXISTS (
    SELECT 1 FROM public.part_orders p
    WHERE p.os_id = i.os_id AND lower(trim(p.description)) = lower(trim(i.name))
  );

-- 3. LISTA (com OS, fornecedor e se a peça ainda está na OS) ---------------------------
CREATE OR REPLACE VIEW public.part_orders_list
WITH (security_invoker = true) AS
SELECT
  p.*,
  (p.quantity * p.unit_cost)::numeric(12,2) AS total_cost,
  o.os_number,
  o.client_name,
  o.device_model,
  o.status AS os_status,
  s.name AS supplier_name,
  s.phone AS supplier_phone,
  -- encomenda "a pedir" cuja peça foi tirada da OS não aparece mais na lista
  (p.os_id IS NULL OR p.status <> 'requested' OR EXISTS (
    SELECT 1 FROM public.service_order_items i
    WHERE i.os_id = p.os_id AND lower(trim(i.name)) = lower(trim(p.description)) AND i.on_order
  )) AS is_relevant
FROM public.part_orders p
LEFT JOIN public.service_orders o ON o.id = p.os_id
LEFT JOIN public.suppliers s ON s.id = p.supplier_id;

GRANT SELECT ON public.part_orders_list TO authenticated;

-- 4. PAGAMENTO AO FORNECEDOR -----------------------------------------------------------
-- Quita as encomendas escolhidas (mesmo fornecedor, ainda não pagas) num pagamento só e
-- lança a saída no caixa aberto.
CREATE OR REPLACE FUNCTION public.pay_supplier(
  p_order_ids uuid[],
  p_payment_method text DEFAULT 'pix',
  p_note text DEFAULT NULL
)
RETURNS public.supplier_payments
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_tenant uuid := public.current_tenant_id();
  v_supplier uuid;
  v_suppliers int;
  v_count int;
  v_amount numeric(12,2);
  v_flow uuid;
  v_supplier_name text;
  v_tx uuid;
  v_payment public.supplier_payments;
BEGIN
  IF v_tenant IS NULL THEN
    RAISE EXCEPTION 'Sessão sem loja ativa.' USING ERRCODE = '42501';
  END IF;
  IF NOT public.has_permission('suppliers_pay') THEN
    RAISE EXCEPTION 'Você não tem permissão para pagar fornecedores.' USING ERRCODE = '42501';
  END IF;
  IF p_payment_method NOT IN ('pix', 'cash', 'card', 'debit') THEN
    RAISE EXCEPTION 'Forma de pagamento inválida.' USING ERRCODE = '22023';
  END IF;

  SELECT count(*), count(DISTINCT supplier_id), min(supplier_id::text)::uuid, sum(quantity * unit_cost)
  INTO v_count, v_suppliers, v_supplier, v_amount
  FROM public.part_orders
  WHERE id = ANY(p_order_ids) AND user_id = v_tenant
    AND payment_id IS NULL AND status <> 'canceled';

  IF v_count = 0 OR v_count <> coalesce(array_length(p_order_ids, 1), 0) THEN
    RAISE EXCEPTION 'Alguma peça não está disponível para pagamento (já paga ou cancelada).' USING ERRCODE = 'P0002';
  END IF;
  IF v_suppliers > 1 OR EXISTS (
    SELECT 1 FROM public.part_orders WHERE id = ANY(p_order_ids) AND supplier_id IS NULL
  ) THEN
    RAISE EXCEPTION 'Escolha peças de um único fornecedor.' USING ERRCODE = '22023';
  END IF;
  IF coalesce(v_amount, 0) <= 0 THEN
    RAISE EXCEPTION 'Informe o custo das peças antes de pagar.' USING ERRCODE = '22023';
  END IF;

  SELECT id INTO v_flow FROM public.cash_flows
  WHERE user_id = v_tenant AND status = 'OPEN'
  ORDER BY date DESC NULLS LAST LIMIT 1;
  IF v_flow IS NULL THEN
    RAISE EXCEPTION 'CAIXA_FECHADO' USING ERRCODE = 'P0001',
      DETAIL = 'Abra o caixa para registrar o pagamento ao fornecedor.';
  END IF;

  SELECT name INTO v_supplier_name FROM public.suppliers WHERE id = v_supplier;

  INSERT INTO public.transactions (user_id, cash_flow_id, type, amount, description, category, payment_method, date, net_profit)
  VALUES (
    v_tenant, v_flow, 'expense', v_amount,
    format('Pagamento %s — %s peça(s)', coalesce(v_supplier_name, 'fornecedor'), v_count),
    'Compra de Peças', p_payment_method, now(), -v_amount
  )
  RETURNING id INTO v_tx;

  INSERT INTO public.supplier_payments (user_id, supplier_id, amount, payment_method, transaction_id, note)
  VALUES (v_tenant, v_supplier, v_amount, p_payment_method, v_tx, nullif(trim(p_note), ''))
  RETURNING * INTO v_payment;

  UPDATE public.part_orders SET payment_id = v_payment.id WHERE id = ANY(p_order_ids);

  RETURN v_payment;
END;
$$;
REVOKE ALL ON FUNCTION public.pay_supplier(uuid[], text, text) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.pay_supplier(uuid[], text, text) TO authenticated;

NOTIFY pgrst, 'reload schema';
