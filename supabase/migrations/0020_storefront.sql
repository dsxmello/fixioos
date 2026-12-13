-- ======================================================================================
-- 0020 — LOJA PÚBLICA: serviços do catálogo e pedidos do site
--
--   service_templates.public_price_mode  como o serviço aparece no site:
--                          'from'    → "a partir de R$ X" (menor preço do serviço)
--                          'consult' → "sob consulta"
--                          'hidden'  → não aparece
--                          NULL      → segue o padrão da loja (stores.config.publicPriceMode)
--   get_public_services()  serviços da loja SEM custo, mão de obra, margem nem fornecedor
--                          (service_templates não tem leitura pública desde a 0015)
--   site_requests          pedidos feitos no site; ficam com a loja certa e aparecem em
--                          Orçamentos. A tabela `leads` usada antes nunca foi criada por
--                          migração e o insert não dizia de qual loja era o pedido.
--   submit_store_request() única forma de o visitante criar um pedido (com limite)
--   get_sitemap_model_entries()  uma página por modelo no sitemap
-- ======================================================================================

-- 1. PREÇO PÚBLICO POR SERVIÇO ---------------------------------------------------------
ALTER TABLE public.service_templates ADD COLUMN IF NOT EXISTS public_price_mode text;
ALTER TABLE public.service_templates DROP CONSTRAINT IF EXISTS service_templates_public_price_mode_check;
ALTER TABLE public.service_templates ADD CONSTRAINT service_templates_public_price_mode_check
  CHECK (public_price_mode IS NULL OR public_price_mode IN ('from', 'consult', 'hidden'));

-- Loja publicada com serviços ligados (padrão: ligados)
CREATE OR REPLACE FUNCTION public.store_shows_services(p_config jsonb)
RETURNS boolean
LANGUAGE sql
IMMUTABLE
AS $$
  SELECT coalesce((p_config->'storefront'->>'services')::boolean, true);
$$;

CREATE OR REPLACE FUNCTION public.get_public_services(p_slug text)
RETURNS TABLE (
  line_name text,
  device_name text,
  service_name text,
  description text,
  repair_time text,
  price_from numeric,
  price_mode text
)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  WITH store AS (
    SELECT s.owner_id, s.config
    FROM public.stores s
    WHERE lower(s.slug) = lower(trim(p_slug))
      AND s.is_public = true
      AND public.store_shows_services(s.config)
    LIMIT 1
  ),
  rows AS (
    SELECT
      coalesce(nullif(trim(t.line_name), ''), split_part(t.device_name, ' ', 1)) AS line_name,
      t.device_name,
      t.service_name,
      t.description,
      t.repair_time,
      coalesce(t.public_price_mode, store.config->>'publicPriceMode', 'from') AS mode,
      -- menor preço positivo entre o preço, o preço à vista e as variações
      (SELECT min(p) FROM (
         SELECT t.price AS p
         UNION ALL SELECT t.cash_price
         UNION ALL SELECT (v->>'price')::numeric FROM jsonb_array_elements(coalesce(t.variations, '[]'::jsonb)) v WHERE v->>'price' ~ '^[0-9]+(\.[0-9]+)?$'
         UNION ALL SELECT (v->>'cash_price')::numeric FROM jsonb_array_elements(coalesce(t.variations, '[]'::jsonb)) v WHERE v->>'cash_price' ~ '^[0-9]+(\.[0-9]+)?$'
       ) prices WHERE p > 0) AS min_price
    FROM public.service_templates t, store
    WHERE t.user_id = store.owner_id
      AND t.service_name <> '_MODEL_Placeholder_'
      AND t.device_name NOT LIKE '\_LINE\_Placeholder\_%'
  )
  SELECT
    line_name,
    device_name,
    service_name,
    description,
    repair_time,
    CASE WHEN mode = 'from' THEN min_price END,
    CASE WHEN mode = 'from' AND min_price IS NOT NULL THEN 'from' ELSE 'consult' END
  FROM rows
  WHERE mode <> 'hidden'
  ORDER BY line_name, device_name, service_name
  LIMIT 5000;
$$;

-- 2. PEDIDOS DO SITE -------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.site_requests (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
  name text NOT NULL,
  phone text NOT NULL,
  device text,
  service text,
  message text,
  source text NOT NULL DEFAULT 'loja' CHECK (source IN ('loja', 'servico', 'produto')),
  ref text,
  status text NOT NULL DEFAULT 'new' CHECK (status IN ('new', 'quoted', 'dismissed')),
  os_id uuid REFERENCES public.service_orders(id) ON DELETE SET NULL,
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_site_requests_user_status_created
  ON public.site_requests (user_id, status, created_at DESC);

ALTER TABLE public.site_requests ENABLE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS tenant_access ON public.site_requests;
CREATE POLICY tenant_access ON public.site_requests FOR ALL TO authenticated
  USING (user_id = (SELECT public.current_tenant_id()))
  WITH CHECK (user_id = (SELECT public.current_tenant_id()));

REVOKE ALL ON public.site_requests FROM anon;
GRANT SELECT, UPDATE, DELETE ON public.site_requests TO authenticated;

CREATE OR REPLACE FUNCTION public.submit_store_request(
  p_slug text,
  p_name text,
  p_phone text,
  p_device text DEFAULT NULL,
  p_service text DEFAULT NULL,
  p_message text DEFAULT NULL,
  p_source text DEFAULT 'loja',
  p_ref text DEFAULT NULL
)
RETURNS uuid
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_owner uuid;
  v_phone text := regexp_replace(coalesce(p_phone, ''), '\D', '', 'g');
  v_id uuid;
BEGIN
  SELECT s.owner_id INTO v_owner
  FROM public.stores s
  WHERE lower(s.slug) = lower(trim(p_slug)) AND s.is_public = true
  LIMIT 1;

  IF v_owner IS NULL THEN
    RAISE EXCEPTION 'Loja não encontrada' USING ERRCODE = 'P0002';
  END IF;
  IF length(trim(coalesce(p_name, ''))) < 2 OR length(v_phone) < 10 OR length(v_phone) > 13 THEN
    RAISE EXCEPTION 'Informe nome e WhatsApp com DDD' USING ERRCODE = '22023';
  END IF;

  -- Anti-spam: no máximo 5 pedidos do mesmo número por loja a cada hora
  IF (SELECT count(*) FROM public.site_requests r
      WHERE r.user_id = v_owner AND r.phone = v_phone AND r.created_at > now() - interval '1 hour') >= 5 THEN
    RAISE EXCEPTION 'Muitos pedidos seguidos. Tente de novo mais tarde.' USING ERRCODE = '54000';
  END IF;

  INSERT INTO public.site_requests (user_id, name, phone, device, service, message, source, ref)
  VALUES (
    v_owner,
    left(trim(p_name), 120),
    v_phone,
    left(nullif(trim(coalesce(p_device, '')), ''), 120),
    left(nullif(trim(coalesce(p_service, '')), ''), 160),
    left(nullif(trim(coalesce(p_message, '')), ''), 1000),
    CASE WHEN p_source IN ('loja', 'servico', 'produto') THEN p_source ELSE 'loja' END,
    left(nullif(trim(coalesce(p_ref, '')), ''), 200)
  )
  RETURNING id INTO v_id;

  RETURN v_id;
END;
$$;

-- 3. SITEMAP: uma página por modelo ----------------------------------------------------
CREATE OR REPLACE FUNCTION public.get_sitemap_model_entries()
RETURNS TABLE (store_slug text, device_name text)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT DISTINCT s.slug, t.device_name
  FROM public.stores s
  JOIN public.service_templates t ON t.user_id = s.owner_id
  WHERE s.is_public = true
    AND public.store_shows_services(s.config)
    AND t.service_name <> '_MODEL_Placeholder_'
    AND t.device_name NOT LIKE '\_LINE\_Placeholder\_%'
    AND coalesce(t.public_price_mode, s.config->>'publicPriceMode', 'from') <> 'hidden'
  LIMIT 45000;
$$;

REVOKE ALL ON FUNCTION public.get_public_services(text) FROM public;
REVOKE ALL ON FUNCTION public.submit_store_request(text, text, text, text, text, text, text, text) FROM public;
REVOKE ALL ON FUNCTION public.get_sitemap_model_entries() FROM public;
GRANT EXECUTE ON FUNCTION public.get_public_services(text) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.submit_store_request(text, text, text, text, text, text, text, text) TO anon, authenticated;
GRANT EXECUTE ON FUNCTION public.get_sitemap_model_entries() TO anon, authenticated, service_role;

NOTIFY pgrst, 'reload schema';
