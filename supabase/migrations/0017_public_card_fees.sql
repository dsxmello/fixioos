-- ======================================================================================
-- 0017 — Loja pública recebe as taxas da maquininha (para mostrar "Nx de R$ …" com a
-- taxa de cada parcela). Só profiles.card_fees é acrescentado ao config público.
-- ======================================================================================

CREATE OR REPLACE FUNCTION public.get_public_store(p_slug text)
RETURNS TABLE(id uuid, name text, slug text, config jsonb, created_at timestamptz)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
  RETURN QUERY
  SELECT
    s.id,
    s.name,
    s.slug,
    coalesce(s.config, '{}'::jsonb)
      || CASE WHEN p.card_fees IS NOT NULL THEN jsonb_build_object('cardFees', p.card_fees) ELSE '{}'::jsonb END,
    s.created_at
  FROM public.stores s
  LEFT JOIN public.profiles p ON p.user_id = s.owner_id
  WHERE lower(s.slug) = lower(trim(p_slug))
    AND s.is_public = true
  LIMIT 1;
END;
$$;

NOTIFY pgrst, 'reload schema';
