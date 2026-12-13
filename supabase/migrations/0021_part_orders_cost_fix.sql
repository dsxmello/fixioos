-- ======================================================================================
-- 0021 — Custo da peça: o valor digitado na OS passa a valer
--
-- Bug: os itens da OS são apagados e recriados a cada salvamento. No INSERT, o gatilho
-- service_order_items_sync_from_part copiava o custo ANTIGO da encomenda por cima do
-- custo novo do item. Resultado: a pessoa mudava o preço da peça na OS, salvava, e o
-- valor voltava para o anterior.
--
-- Agora:
--   • item → encomenda: o custo do item (quando informado) atualiza a encomenda ainda não
--     paga. A encomenda só preenche o custo do item quando ele vem vazio.
--   • encomenda → item: continua igual (editar o custo em /encomendas atualiza a OS).
-- ======================================================================================

-- Item marcado como encomenda: herda status da encomenda; o custo só é herdado se o
-- item não trouxe o seu.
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
    IF coalesce(NEW.cost, 0) <= 0 AND p.unit_cost > 0 THEN
      NEW.cost := p.unit_cost;
    END IF;
  ELSIF NEW.procurement_status IS NULL THEN
    NEW.procurement_status := 'Aguardando Compra';
  END IF;
  RETURN NEW;
END;
$$;

-- Depois de gravar o item: cria a encomenda (como antes) ou leva o custo/quantidade do
-- item para a encomenda existente que ainda não foi paga.
CREATE OR REPLACE FUNCTION public.service_order_items_create_part()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
  p public.part_orders;
BEGIN
  -- OS concluída/entregue marca as peças como recebidas: a encomenda acompanha
  IF NEW.procurement_status = 'Recebido' AND NEW.os_id IS NOT NULL THEN
    UPDATE public.part_orders SET status = 'received'
    WHERE user_id = NEW.user_id AND os_id = NEW.os_id
      AND lower(trim(description)) = lower(trim(NEW.name))
      AND status IN ('requested', 'ordered');
    RETURN NEW;
  END IF;

  IF NOT coalesce(NEW.on_order, false) OR NEW.os_id IS NULL THEN
    RETURN NEW;
  END IF;

  p := public.find_part_order(NEW.user_id, NEW.os_id, NEW.name);

  IF p.id IS NULL THEN
    INSERT INTO public.part_orders (user_id, os_id, description, quantity, unit_cost, status, ordered_at, from_item)
    VALUES (
      NEW.user_id, NEW.os_id, trim(NEW.name), greatest(coalesce(NEW.quantity, 1), 1),
      greatest(coalesce(NEW.cost, 0), 0),
      CASE NEW.procurement_status WHEN 'Comprado' THEN 'ordered' ELSE 'requested' END,
      CASE NEW.procurement_status WHEN 'Comprado' THEN now() END,
      true
    );
  ELSIF p.payment_id IS NULL AND (
    (coalesce(NEW.cost, 0) > 0 AND NEW.cost IS DISTINCT FROM p.unit_cost)
    OR greatest(coalesce(NEW.quantity, 1), 1) IS DISTINCT FROM p.quantity
  ) THEN
    -- part_orders_sync_to_items devolve o mesmo valor ao item: os valores já batem,
    -- então não há laço.
    UPDATE public.part_orders
    SET unit_cost = CASE WHEN coalesce(NEW.cost, 0) > 0 THEN NEW.cost ELSE unit_cost END,
        quantity = greatest(coalesce(NEW.quantity, 1), 1)
    WHERE id = p.id;
  END IF;
  RETURN NEW;
END;
$$;

-- Agora também reage a mudança de custo/quantidade do item
DROP TRIGGER IF EXISTS trg_items_create_part ON public.service_order_items;
CREATE TRIGGER trg_items_create_part
  AFTER INSERT OR UPDATE OF on_order, procurement_status, cost, quantity ON public.service_order_items
  FOR EACH ROW EXECUTE FUNCTION public.service_order_items_create_part();

NOTIFY pgrst, 'reload schema';
