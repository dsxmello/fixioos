-- ====================================================================================
-- FIXIO OS - MIGRATION CONSOLIDADA DE RLS E SEGURANÇA
-- Migration: 0001_rls_consolidado.sql
-- Consolidação: FIX_PROFILES_RLS.sql, FIX_RLS_PERMISSIONS_ALL.sql,
--               FIX_SUPABASE_RLS_SUPPLIERS.sql, supabase_migration_rls_42501_fix.sql,
--               FIX_SUPABASE_LINTER_WARNINGS.sql
--
-- Características:
-- 1. Totalmente idempotente (IF EXISTS / IF NOT EXISTS)
-- 2. Uma política por operação por tabela (SELECT, INSERT, UPDATE, DELETE)
-- 3. Utiliza (SELECT auth.uid()) = user_id para evitar reavaliação por linha (otimização de performance e linter)
-- ====================================================================================

-- ------------------------------------------------------------------------------------
-- 1. ESTRUTURA E COLUNAS NECESSÁRIAS
-- ------------------------------------------------------------------------------------
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS user_id UUID;
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS store_name TEXT;
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS store_slug TEXT;
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS phone TEXT;
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS address TEXT;
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS cnpj TEXT;
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS technician_name TEXT;
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS logo_url TEXT;
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS cashback_percent NUMERIC DEFAULT 5;
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS welcome_cashback_bonus NUMERIC DEFAULT 15.00;
ALTER TABLE IF EXISTS public.profiles ADD COLUMN IF NOT EXISTS updated_at TIMESTAMPTZ DEFAULT NOW();

ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS user_id UUID;
ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS document TEXT;
ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS rg TEXT;
ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS address TEXT;
ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS email TEXT;
ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS phone TEXT;
ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS category TEXT;
ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS type TEXT DEFAULT 'SUPPLIER';
ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS contact_name TEXT;
ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS website TEXT;
ALTER TABLE IF EXISTS public.suppliers ADD COLUMN IF NOT EXISTS cashback_balance NUMERIC DEFAULT 0;

ALTER TABLE IF EXISTS public.products ADD COLUMN IF NOT EXISTS user_id UUID;
ALTER TABLE IF EXISTS public.products ADD COLUMN IF NOT EXISTS name TEXT;
ALTER TABLE IF EXISTS public.products ADD COLUMN IF NOT EXISTS category TEXT;
ALTER TABLE IF EXISTS public.products ADD COLUMN IF NOT EXISTS price_cost NUMERIC DEFAULT 0;
ALTER TABLE IF EXISTS public.products ADD COLUMN IF NOT EXISTS price_sell NUMERIC DEFAULT 0;
ALTER TABLE IF EXISTS public.products ADD COLUMN IF NOT EXISTS stock_quantity INTEGER DEFAULT 0;
ALTER TABLE IF EXISTS public.products ADD COLUMN IF NOT EXISTS min_stock INTEGER DEFAULT 0;
ALTER TABLE IF EXISTS public.products ADD COLUMN IF NOT EXISTS icon TEXT;

ALTER TABLE IF EXISTS public.cash_flows ADD COLUMN IF NOT EXISTS user_id UUID;
ALTER TABLE IF EXISTS public.cash_flows ADD COLUMN IF NOT EXISTS date TIMESTAMPTZ DEFAULT NOW();
ALTER TABLE IF EXISTS public.cash_flows ADD COLUMN IF NOT EXISTS status TEXT DEFAULT 'OPEN';
ALTER TABLE IF EXISTS public.cash_flows ADD COLUMN IF NOT EXISTS initial_amount NUMERIC DEFAULT 0;
ALTER TABLE IF EXISTS public.cash_flows ADD COLUMN IF NOT EXISTS final_amount NUMERIC;
ALTER TABLE IF EXISTS public.cash_flows ADD COLUMN IF NOT EXISTS closing_observation TEXT;
ALTER TABLE IF EXISTS public.cash_flows ADD COLUMN IF NOT EXISTS counted_pix NUMERIC;
ALTER TABLE IF EXISTS public.cash_flows ADD COLUMN IF NOT EXISTS counted_card NUMERIC;

ALTER TABLE IF EXISTS public.transactions ADD COLUMN IF NOT EXISTS user_id UUID;
ALTER TABLE IF EXISTS public.transactions ADD COLUMN IF NOT EXISTS cash_flow_id UUID;
ALTER TABLE IF EXISTS public.transactions ADD COLUMN IF NOT EXISTS type TEXT;
ALTER TABLE IF EXISTS public.transactions ADD COLUMN IF NOT EXISTS amount NUMERIC DEFAULT 0;
ALTER TABLE IF EXISTS public.transactions ADD COLUMN IF NOT EXISTS description TEXT;
ALTER TABLE IF EXISTS public.transactions ADD COLUMN IF NOT EXISTS category TEXT;
ALTER TABLE IF EXISTS public.transactions ADD COLUMN IF NOT EXISTS payment_method TEXT;
ALTER TABLE IF EXISTS public.transactions ADD COLUMN IF NOT EXISTS date TIMESTAMPTZ DEFAULT NOW();

-- ------------------------------------------------------------------------------------
-- 2. HABILITAR ROW LEVEL SECURITY (RLS)
-- ------------------------------------------------------------------------------------
ALTER TABLE IF EXISTS public.profiles ENABLE ROW LEVEL SECURITY;
ALTER TABLE IF EXISTS public.suppliers ENABLE ROW LEVEL SECURITY;
ALTER TABLE IF EXISTS public.products ENABLE ROW LEVEL SECURITY;
ALTER TABLE IF EXISTS public.cash_flows ENABLE ROW LEVEL SECURITY;
ALTER TABLE IF EXISTS public.transactions ENABLE ROW LEVEL SECURITY;

-- ------------------------------------------------------------------------------------
-- 3. POLÍTICAS: PROFILES
-- ------------------------------------------------------------------------------------
DROP POLICY IF EXISTS "Profiles: owner only" ON public.profiles;
DROP POLICY IF EXISTS "Profiles: owner select" ON public.profiles;
DROP POLICY IF EXISTS "Profiles: owner insert" ON public.profiles;
DROP POLICY IF EXISTS "Profiles: owner update" ON public.profiles;
DROP POLICY IF EXISTS "Profiles: owner delete" ON public.profiles;
DROP POLICY IF EXISTS "Profiles: public read" ON public.profiles;
DROP POLICY IF EXISTS "profiles_select_public" ON public.profiles;
DROP POLICY IF EXISTS "profiles_insert_own" ON public.profiles;
DROP POLICY IF EXISTS "profiles_update_own" ON public.profiles;
DROP POLICY IF EXISTS "profiles_delete_own" ON public.profiles;
DROP POLICY IF EXISTS "profiles_manage_own" ON public.profiles;
DROP POLICY IF EXISTS "profiles_authenticated_all" ON public.profiles;
DROP POLICY IF EXISTS "profiles_public_storefront_read" ON public.profiles;
DROP POLICY IF EXISTS "profiles_select" ON public.profiles;
DROP POLICY IF EXISTS "profiles_insert" ON public.profiles;
DROP POLICY IF EXISTS "profiles_update" ON public.profiles;
DROP POLICY IF EXISTS "profiles_delete" ON public.profiles;

-- Leitura pública (essencial para vitrine da landing page e rastreamento de OS por clientes)
CREATE POLICY "profiles_select" 
ON public.profiles 
FOR SELECT 
USING (true);

-- Inserção pelo dono autenticado
CREATE POLICY "profiles_insert" 
ON public.profiles 
FOR INSERT 
TO authenticated 
WITH CHECK ((SELECT auth.uid()) = user_id);

-- Atualização pelo dono autenticado (suporta user_id ou id da conta)
CREATE POLICY "profiles_update" 
ON public.profiles 
FOR UPDATE 
TO authenticated 
USING ((SELECT auth.uid()) = user_id OR (SELECT auth.uid()) = id) 
WITH CHECK ((SELECT auth.uid()) = user_id OR (SELECT auth.uid()) = id);

-- Deleção pelo dono autenticado
CREATE POLICY "profiles_delete" 
ON public.profiles 
FOR DELETE 
TO authenticated 
USING ((SELECT auth.uid()) = user_id OR (SELECT auth.uid()) = id);


-- ------------------------------------------------------------------------------------
-- 4. POLÍTICAS: SUPPLIERS (CLIENTES & FORNECEDORES)
-- ------------------------------------------------------------------------------------
DROP POLICY IF EXISTS "Suppliers: owner only" ON public.suppliers;
DROP POLICY IF EXISTS "Suppliers: owner select" ON public.suppliers;
DROP POLICY IF EXISTS "Suppliers: owner insert" ON public.suppliers;
DROP POLICY IF EXISTS "Suppliers: owner update" ON public.suppliers;
DROP POLICY IF EXISTS "Suppliers: owner delete" ON public.suppliers;
DROP POLICY IF EXISTS "Users can view their own suppliers" ON public.suppliers;
DROP POLICY IF EXISTS "Users can insert their own suppliers" ON public.suppliers;
DROP POLICY IF EXISTS "Users can update their own suppliers" ON public.suppliers;
DROP POLICY IF EXISTS "Users can delete their own suppliers" ON public.suppliers;
DROP POLICY IF EXISTS "suppliers_manage_own" ON public.suppliers;
DROP POLICY IF EXISTS "suppliers_authenticated_all" ON public.suppliers;
DROP POLICY IF EXISTS "suppliers_select" ON public.suppliers;
DROP POLICY IF EXISTS "suppliers_insert" ON public.suppliers;
DROP POLICY IF EXISTS "suppliers_update" ON public.suppliers;
DROP POLICY IF EXISTS "suppliers_delete" ON public.suppliers;

CREATE POLICY "suppliers_select" 
ON public.suppliers 
FOR SELECT 
TO authenticated 
USING ((SELECT auth.uid()) = user_id);

CREATE POLICY "suppliers_insert" 
ON public.suppliers 
FOR INSERT 
TO authenticated 
WITH CHECK ((SELECT auth.uid()) = user_id);

CREATE POLICY "suppliers_update" 
ON public.suppliers 
FOR UPDATE 
TO authenticated 
USING ((SELECT auth.uid()) = user_id) 
WITH CHECK ((SELECT auth.uid()) = user_id);

CREATE POLICY "suppliers_delete" 
ON public.suppliers 
FOR DELETE 
TO authenticated 
USING ((SELECT auth.uid()) = user_id);


-- ------------------------------------------------------------------------------------
-- 5. POLÍTICAS: PRODUCTS (ESTOQUE & PEÇAS)
-- ------------------------------------------------------------------------------------
DROP POLICY IF EXISTS "Products: owner only" ON public.products;
DROP POLICY IF EXISTS "Products: owner select" ON public.products;
DROP POLICY IF EXISTS "Products: owner insert" ON public.products;
DROP POLICY IF EXISTS "Products: owner update" ON public.products;
DROP POLICY IF EXISTS "Products: owner delete" ON public.products;
DROP POLICY IF EXISTS "products_manage_own" ON public.products;
DROP POLICY IF EXISTS "products_authenticated_all" ON public.products;
DROP POLICY IF EXISTS "products_select" ON public.products;
DROP POLICY IF EXISTS "products_insert" ON public.products;
DROP POLICY IF EXISTS "products_update" ON public.products;
DROP POLICY IF EXISTS "products_delete" ON public.products;

CREATE POLICY "products_select" 
ON public.products 
FOR SELECT 
TO authenticated 
USING ((SELECT auth.uid()) = user_id);

CREATE POLICY "products_insert" 
ON public.products 
FOR INSERT 
TO authenticated 
WITH CHECK ((SELECT auth.uid()) = user_id);

CREATE POLICY "products_update" 
ON public.products 
FOR UPDATE 
TO authenticated 
USING ((SELECT auth.uid()) = user_id) 
WITH CHECK ((SELECT auth.uid()) = user_id);

CREATE POLICY "products_delete" 
ON public.products 
FOR DELETE 
TO authenticated 
USING ((SELECT auth.uid()) = user_id);


-- ------------------------------------------------------------------------------------
-- 6. POLÍTICAS: CASH_FLOWS (FLUXO DE CAIXA)
-- ------------------------------------------------------------------------------------
DROP POLICY IF EXISTS "Cash Flows: owner only" ON public.cash_flows;
DROP POLICY IF EXISTS "Cash Flows: owner select" ON public.cash_flows;
DROP POLICY IF EXISTS "Cash Flows: owner insert" ON public.cash_flows;
DROP POLICY IF EXISTS "Cash Flows: owner update" ON public.cash_flows;
DROP POLICY IF EXISTS "Cash Flows: owner delete" ON public.cash_flows;
DROP POLICY IF EXISTS "cash_flows_manage_own" ON public.cash_flows;
DROP POLICY IF EXISTS "cash_flows_authenticated_all" ON public.cash_flows;
DROP POLICY IF EXISTS "cash_flows_select" ON public.cash_flows;
DROP POLICY IF EXISTS "cash_flows_insert" ON public.cash_flows;
DROP POLICY IF EXISTS "cash_flows_update" ON public.cash_flows;
DROP POLICY IF EXISTS "cash_flows_delete" ON public.cash_flows;

CREATE POLICY "cash_flows_select" 
ON public.cash_flows 
FOR SELECT 
TO authenticated 
USING ((SELECT auth.uid()) = user_id);

CREATE POLICY "cash_flows_insert" 
ON public.cash_flows 
FOR INSERT 
TO authenticated 
WITH CHECK ((SELECT auth.uid()) = user_id);

CREATE POLICY "cash_flows_update" 
ON public.cash_flows 
FOR UPDATE 
TO authenticated 
USING ((SELECT auth.uid()) = user_id) 
WITH CHECK ((SELECT auth.uid()) = user_id);

CREATE POLICY "cash_flows_delete" 
ON public.cash_flows 
FOR DELETE 
TO authenticated 
USING ((SELECT auth.uid()) = user_id);


-- ------------------------------------------------------------------------------------
-- 7. POLÍTICAS: TRANSACTIONS (TRANSAÇÕES)
-- ------------------------------------------------------------------------------------
DROP POLICY IF EXISTS "Transactions: owner only" ON public.transactions;
DROP POLICY IF EXISTS "Transactions: owner select" ON public.transactions;
DROP POLICY IF EXISTS "Transactions: owner insert" ON public.transactions;
DROP POLICY IF EXISTS "Transactions: owner update" ON public.transactions;
DROP POLICY IF EXISTS "Transactions: owner delete" ON public.transactions;
DROP POLICY IF EXISTS "transactions_manage_own" ON public.transactions;
DROP POLICY IF EXISTS "transactions_authenticated_all" ON public.transactions;
DROP POLICY IF EXISTS "transactions_select" ON public.transactions;
DROP POLICY IF EXISTS "transactions_insert" ON public.transactions;
DROP POLICY IF EXISTS "transactions_update" ON public.transactions;
DROP POLICY IF EXISTS "transactions_delete" ON public.transactions;

CREATE POLICY "transactions_select" 
ON public.transactions 
FOR SELECT 
TO authenticated 
USING ((SELECT auth.uid()) = user_id);

CREATE POLICY "transactions_insert" 
ON public.transactions 
FOR INSERT 
TO authenticated 
WITH CHECK ((SELECT auth.uid()) = user_id);

CREATE POLICY "transactions_update" 
ON public.transactions 
FOR UPDATE 
TO authenticated 
USING ((SELECT auth.uid()) = user_id) 
WITH CHECK ((SELECT auth.uid()) = user_id);

CREATE POLICY "transactions_delete" 
ON public.transactions 
FOR DELETE 
TO authenticated 
USING ((SELECT auth.uid()) = user_id);


-- ------------------------------------------------------------------------------------
-- 8. POLÍTICA DE CONTRATOS (ASSINATURA PÚBLICA SEGURA POR TOKEN)
-- ------------------------------------------------------------------------------------
DROP POLICY IF EXISTS "Contracts: public update by token" ON public.contracts;

DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_tables WHERE schemaname = 'public' AND tablename = 'contracts') THEN
    CREATE POLICY "Contracts: public update by token" 
    ON public.contracts 
    FOR UPDATE 
    USING (
      public_token IS NOT NULL 
      AND length(public_token) >= 10
      AND (status = 'Aguardando Assinatura' OR status = 'Pendente')
    )
    WITH CHECK (
      public_token IS NOT NULL 
      AND length(public_token) >= 10
    );
  END IF;
END $$;


-- ------------------------------------------------------------------------------------
-- 9. SEGURANÇA DO STORAGE (BUCKET 'PFP')
-- ------------------------------------------------------------------------------------
DROP POLICY IF EXISTS "Public Access" ON storage.objects;
DROP POLICY IF EXISTS "PFP Public View" ON storage.objects;

DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_tables WHERE schemaname = 'storage' AND tablename = 'objects') THEN
    CREATE POLICY "PFP Public View" 
    ON storage.objects 
    FOR SELECT 
    TO public 
    USING (bucket_id = 'PFP' AND (storage.foldername(name))[1] IS NOT NULL);
  END IF;
END $$;


-- ------------------------------------------------------------------------------------
-- 10. CORREÇÃO DE SEARCH_PATH NAS FUNÇÕES PÚBLICAS (LINTER & SEGURANÇA)
-- ------------------------------------------------------------------------------------
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'update_updated_at_column') THEN
    ALTER FUNCTION public.update_updated_at_column() SET search_path = public, pg_temp;
  END IF;

  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'handle_updated_at') THEN
    ALTER FUNCTION public.handle_updated_at() SET search_path = public, pg_temp;
  END IF;

  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'handle_new_user') THEN
    ALTER FUNCTION public.handle_new_user() SET search_path = public, pg_temp;
    REVOKE EXECUTE ON FUNCTION public.handle_new_user() FROM public, anon, authenticated;
  END IF;

  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'generate_os_number') THEN
    ALTER FUNCTION public.generate_os_number() SET search_path = public, pg_temp;
  END IF;

  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'increment_storefront_views') THEN
    ALTER FUNCTION public.increment_storefront_views(text) SET search_path = public, pg_temp;
  END IF;

  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'get_os_by_token') THEN
    ALTER FUNCTION public.get_os_by_token(text) SET search_path = public, pg_temp;
  END IF;

  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'approve_os') THEN
    ALTER FUNCTION public.approve_os(text, boolean) SET search_path = public, pg_temp;
  END IF;

  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'add_os_photo_by_token') THEN
    ALTER FUNCTION public.add_os_photo_by_token(text, text) SET search_path = public, pg_temp;
  END IF;

  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'update_os_photos_by_token') THEN
    ALTER FUNCTION public.update_os_photos_by_token(text, jsonb) SET search_path = public, pg_temp;
  END IF;

  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'replace_os_photos_by_token') THEN
    ALTER FUNCTION public.replace_os_photos_by_token(text, jsonb) SET search_path = public, pg_temp;
  END IF;

  IF EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'get_push_subscriptions_by_token') THEN
    ALTER FUNCTION public.get_push_subscriptions_by_token(text) SET search_path = public, pg_temp;
  END IF;
END $$;


-- ------------------------------------------------------------------------------------
-- 11. CONCESSÃO DE PERMISSÕES (GRANTS)
-- ------------------------------------------------------------------------------------
GRANT USAGE ON SCHEMA public TO anon, authenticated, service_role;

GRANT ALL ON TABLE public.profiles TO authenticated, service_role;
GRANT ALL ON TABLE public.suppliers TO authenticated, service_role;
GRANT ALL ON TABLE public.products TO authenticated, service_role;
GRANT ALL ON TABLE public.cash_flows TO authenticated, service_role;
GRANT ALL ON TABLE public.transactions TO authenticated, service_role;

GRANT SELECT ON TABLE public.profiles TO anon;

-- Recarrega cache do schema no PostgREST
NOTIFY pgrst, 'reload schema';
