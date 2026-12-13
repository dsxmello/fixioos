-- ======================================================================================
-- 0015 — Fecha leituras públicas que expunham dados de todas as lojas
--
--   service_templates  "Service Templates: public read" (USING true) deixava qualquer pessoa,
--                      mesmo sem login, ler o catálogo de TODAS as lojas, inclusive custo,
--                      mão de obra e margem. O app só lê o catálogo da própria loja (logado).
--   showcase_items     "Showcase: public read" (USING true) expunha também itens pausados.
--                      A loja pública continua lendo os ativos pela política
--                      "Public items are viewable by everyone" (status = 'active').
--   profiles           "profiles_select_public" (USING true) deixava qualquer usuário logado
--                      ler o perfil de todas as lojas (CNPJ, telefone, taxas). Páginas
--                      públicas usam RPCs SECURITY DEFINER (get_public_store, get_os_by_token…).
-- ======================================================================================

DROP POLICY IF EXISTS "Service Templates: public read" ON public.service_templates;
DROP POLICY IF EXISTS "Showcase: public read" ON public.showcase_items;
DROP POLICY IF EXISTS "profiles_select_public" ON public.profiles;

NOTIFY pgrst, 'reload schema';
