-- ======================================================================================
-- 0018 — Preço de custo dos itens da vitrine
--
--   showcase_items tem leitura pública (itens ativos), então o custo NÃO pode ficar lá:
--   qualquer pessoa leria a margem da loja. Fica numa tabela só da loja, e o PDV usa o
--   custo para gravar o lucro (net_profit) da venda.
-- ======================================================================================

CREATE TABLE IF NOT EXISTS public.showcase_item_costs (
  item_id uuid PRIMARY KEY REFERENCES public.showcase_items(id) ON DELETE CASCADE,
  user_id uuid NOT NULL DEFAULT public.current_tenant_id() REFERENCES auth.users(id) ON DELETE CASCADE,
  price_cost numeric(12,2) NOT NULL DEFAULT 0 CHECK (price_cost >= 0),
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_showcase_item_costs_user ON public.showcase_item_costs (user_id);

ALTER TABLE public.showcase_item_costs ENABLE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS tenant_access ON public.showcase_item_costs;
CREATE POLICY tenant_access ON public.showcase_item_costs FOR ALL TO authenticated
  USING (user_id = (SELECT public.current_tenant_id()))
  WITH CHECK (user_id = (SELECT public.current_tenant_id()));

REVOKE ALL ON public.showcase_item_costs FROM anon;
GRANT SELECT, INSERT, UPDATE, DELETE ON public.showcase_item_costs TO authenticated;

NOTIFY pgrst, 'reload schema';
