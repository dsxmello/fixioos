-- ====================================================================================
-- FIXIO OS - MIGRATION 0008: VITRINE INDEXÁVEL NO GOOGLE
-- Migration: 0008_showcase_seo.sql
-- ------------------------------------------------------------------------------------
-- Cada produto da vitrine ganha uma URL própria e estável:
--   /store/<slug-da-loja>/p/<slug-do-produto>
-- A Netlify Function `seo` usa as RPCs abaixo para entregar ao Google HTML já com
-- título, descrição, preço e JSON-LD (schema.org/Product), e para gerar o sitemap.xml.
-- ====================================================================================

ALTER TABLE public.showcase_items ADD COLUMN IF NOT EXISTS slug text;
ALTER TABLE public.showcase_items ADD COLUMN IF NOT EXISTS updated_at timestamptz NOT NULL DEFAULT now();

-- Slug a partir de texto livre ("Unlock Tool - 12 meses" -> "unlock-tool-12-meses")
CREATE OR REPLACE FUNCTION public.slugify(p_text text)
RETURNS text
LANGUAGE sql
IMMUTABLE
SET search_path = public, pg_temp
AS $$
  SELECT nullif(
    trim(both '-' from
      regexp_replace(
        lower(translate(coalesce(p_text, ''),
          'áàâãäåéèêëíìîïóòôõöúùûüçñÁÀÂÃÄÅÉÈÊËÍÌÎÏÓÒÔÕÖÚÙÛÜÇÑ',
          'aaaaaaeeeeiiiiooooouuuucnaaaaaaeeeeiiiiooooouuuucn')),
        '[^a-z0-9]+', '-', 'g')
    ), '');
$$;

-- Gera slug único por loja apenas quando ausente: a URL não muda se o título for editado
-- (trocar a URL de um produto já indexado faria ele perder posição no Google).
CREATE OR REPLACE FUNCTION public.showcase_items_set_slug()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $$
DECLARE
  v_base text;
  v_slug text;
  v_n int := 1;
BEGIN
  NEW.updated_at := now();

  IF NEW.slug IS NOT NULL AND NEW.slug <> '' THEN
    NEW.slug := public.slugify(NEW.slug);
  END IF;

  IF NEW.slug IS NULL OR NEW.slug = '' THEN
    v_base := left(coalesce(public.slugify(NEW.title), 'produto'), 70);
    v_slug := v_base;
    WHILE EXISTS (
      SELECT 1 FROM public.showcase_items s
      WHERE s.user_id = NEW.user_id AND s.slug = v_slug AND s.id <> NEW.id
    ) LOOP
      v_n := v_n + 1;
      v_slug := v_base || '-' || v_n;
    END LOOP;
    NEW.slug := v_slug;
  END IF;

  RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trg_showcase_items_slug ON public.showcase_items;
CREATE TRIGGER trg_showcase_items_slug
  BEFORE INSERT OR UPDATE ON public.showcase_items
  FOR EACH ROW EXECUTE FUNCTION public.showcase_items_set_slug();

-- Backfill linha a linha (o trigger gera os slugs). Um UPDATE único não enxergaria os
-- slugs gerados para as linhas anteriores do mesmo comando e poderia duplicar.
DO $$
DECLARE r RECORD;
BEGIN
  FOR r IN SELECT id FROM public.showcase_items WHERE slug IS NULL ORDER BY created_at LOOP
    UPDATE public.showcase_items SET slug = NULL WHERE id = r.id;
  END LOOP;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS uq_showcase_items_user_slug
  ON public.showcase_items (user_id, slug);

CREATE INDEX IF NOT EXISTS idx_showcase_items_user_status_created
  ON public.showcase_items (user_id, status, created_at DESC);

-- Produto público + dados da loja em uma única chamada (usado pela function de SEO)
CREATE OR REPLACE FUNCTION public.get_public_product(p_store_slug text, p_product_slug text)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT jsonb_build_object(
    'store', jsonb_build_object('name', s.name, 'slug', s.slug, 'config', s.config),
    'product', to_jsonb(i) - 'user_id'
  )
  FROM public.stores s
  JOIN public.showcase_items i ON i.user_id = s.owner_id
  WHERE lower(s.slug) = lower(trim(p_store_slug))
    AND s.is_public = true
    AND i.slug = lower(trim(p_product_slug))
    AND coalesce(i.status, 'active') IN ('active', 'sold')
  LIMIT 1;
$$;

-- Entradas do sitemap.xml: lojas públicas e seus produtos ativos
CREATE OR REPLACE FUNCTION public.get_sitemap_entries()
RETURNS TABLE (store_slug text, product_slug text, updated_at timestamptz)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT s.slug, NULL::text, s.created_at
  FROM public.stores s
  WHERE s.is_public = true
  UNION ALL
  SELECT s.slug, i.slug, i.updated_at
  FROM public.stores s
  JOIN public.showcase_items i ON i.user_id = s.owner_id
  WHERE s.is_public = true
    AND coalesce(i.status, 'active') = 'active'
    AND i.slug IS NOT NULL
  LIMIT 45000;
$$;

REVOKE ALL ON FUNCTION public.get_public_product(text, text) FROM public;
REVOKE ALL ON FUNCTION public.get_sitemap_entries() FROM public;
GRANT EXECUTE ON FUNCTION public.get_public_product(text, text) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION public.get_sitemap_entries() TO anon, authenticated, service_role;

NOTIFY pgrst, 'reload schema';
