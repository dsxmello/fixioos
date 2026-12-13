-- ======================================================================================
-- 0014 — Encomenda criada direto no orçamento (sem item na OS)
--
-- Até aqui toda encomenda nascia de um item marcado como encomenda na OS, e a lista
-- escondia a encomenda "a pedir" cujo item saiu da OS. A peça informada no orçamento não
-- vira item (o valor do orçamento é o que o cliente paga, não a soma das peças), então
-- essa regra passa a valer só para encomendas que vieram de item (from_item).
-- Peças "a pedir" de orçamento reprovado também saem da lista.
-- ======================================================================================

ALTER TABLE public.part_orders ADD COLUMN IF NOT EXISTS from_item boolean NOT NULL DEFAULT false;

-- Encomendas existentes ligadas a OS vieram de itens
UPDATE public.part_orders SET from_item = true WHERE os_id IS NOT NULL AND NOT from_item;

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
    INSERT INTO public.part_orders (user_id, os_id, description, quantity, unit_cost, status, ordered_at, from_item)
    VALUES (
      NEW.user_id, NEW.os_id, trim(NEW.name), greatest(coalesce(NEW.quantity, 1), 1),
      greatest(coalesce(NEW.cost, 0), 0),
      CASE NEW.procurement_status WHEN 'Comprado' THEN 'ordered' ELSE 'requested' END,
      CASE NEW.procurement_status WHEN 'Comprado' THEN now() END,
      true
    );
  END IF;
  RETURN NEW;
END;
$$;

DROP VIEW IF EXISTS public.part_orders_list;
CREATE VIEW public.part_orders_list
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
  (
    p.os_id IS NULL OR p.status <> 'requested' OR (
      coalesce(o.status, '') <> 'Reprovado'
      AND (NOT p.from_item OR EXISTS (
        SELECT 1 FROM public.service_order_items i
        WHERE i.os_id = p.os_id AND lower(trim(i.name)) = lower(trim(p.description)) AND i.on_order
      ))
    )
  ) AS is_relevant
FROM public.part_orders p
LEFT JOIN public.service_orders o ON o.id = p.os_id
LEFT JOIN public.suppliers s ON s.id = p.supplier_id;

GRANT SELECT ON public.part_orders_list TO authenticated;

NOTIFY pgrst, 'reload schema';
