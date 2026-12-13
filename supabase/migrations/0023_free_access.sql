-- ======================================================================================
-- 0023 — FixioOS gratuito: nenhuma loja é bloqueada por assinatura
--
--   A 0011 barra gravações (ASSINATURA_VENCIDA) quando o teste de 7 dias acaba. Sem
--   cobrança, todo lojista tem acesso. Os gatilhos da 0011 ficam no lugar, sem efeito.
--   Para voltar a cobrar: rode de novo a definição de tenant_has_access da 0011.
-- ======================================================================================

CREATE OR REPLACE FUNCTION public.tenant_has_access(p_user_id uuid)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT true;
$$;
REVOKE ALL ON FUNCTION public.tenant_has_access(uuid) FROM public, anon;
GRANT EXECUTE ON FUNCTION public.tenant_has_access(uuid) TO authenticated, service_role;

NOTIFY pgrst, 'reload schema';
