-- Habilita a extensão para UUIDs
CREATE EXTENSION IF NOT EXISTS "uuid-ossp";

-- 1. TABELA DE PERFIS (PROFILES)
CREATE TABLE IF NOT EXISTS profiles (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  store_name TEXT,
  phone TEXT,
  store_slug TEXT UNIQUE,
  theme_preference TEXT CHECK (theme_preference IN ('light', 'dark')) DEFAULT 'light',
  primary_color TEXT DEFAULT '#65558F',
  secondary_color TEXT DEFAULT '#000000',
  setup_completed BOOLEAN DEFAULT FALSE,
  role TEXT DEFAULT 'USER',
  
  -- Store Details
  business_type TEXT,
  about_text TEXT,
  address TEXT,
  cnpj TEXT,
  cep TEXT,
  city TEXT,
  state TEXT,
  email TEXT,
  whatsapp TEXT,
  
  -- Technician
  technician_name TEXT,
  technician_description TEXT,
  technician_photo_url TEXT,
  logo_url TEXT,
  show_logo_on_storefront BOOLEAN DEFAULT TRUE,
  show_technician_on_storefront BOOLEAN DEFAULT TRUE,
  
  -- Service Types and Fees
  service_in_store BOOLEAN DEFAULT TRUE,
  service_on_site BOOLEAN DEFAULT FALSE,
  service_on_site_fee NUMERIC DEFAULT 0,
  service_pickup BOOLEAN DEFAULT FALSE,
  service_pickup_fee NUMERIC DEFAULT 0,
  
  -- Financial & Warranty
  max_installments INTEGER DEFAULT 12,
  default_warranty_days TEXT DEFAULT '90 Dias',
  warranty_days INTEGER DEFAULT 90,
  warranty_terms_text TEXT,
  default_freebie_description TEXT,
  default_margin NUMERIC DEFAULT 30,
  default_labor NUMERIC DEFAULT 0,
  default_card_fee NUMERIC DEFAULT 4.99,
  
  -- Personalization
  brand_icons JSONB DEFAULT '{}'::jsonb,
  hero_image_url TEXT,
  gallery JSONB DEFAULT '[]'::jsonb,
  opening_hours TEXT,
  instagram TEXT,
  google_reviews_url TEXT,
  
  -- Subscription Info
  subscription_status TEXT DEFAULT 'none',
  subscription_id TEXT,
  stripe_customer_id TEXT,
  subscription_end_date TIMESTAMPTZ,
  storefront_views INTEGER DEFAULT 0,
  
  created_at TIMESTAMPTZ DEFAULT NOW(),
  updated_at TIMESTAMPTZ DEFAULT NOW(),
  UNIQUE(user_id)
);

-- 2. TABELA DE FORNECEDORES (SUPPLIERS)
CREATE TABLE IF NOT EXISTS suppliers (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  name TEXT NOT NULL,
  contact_name TEXT,
  phone TEXT,
  website TEXT,
  category TEXT,
  type TEXT DEFAULT 'SUPPLIER',
  created_at TIMESTAMPTZ DEFAULT NOW()
);

-- 3. TABELA DE PRODUTOS (PRODUCTS)
CREATE TABLE IF NOT EXISTS products (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  name TEXT NOT NULL,
  category TEXT,
  group_name TEXT,
  barcode TEXT,
  price_cost NUMERIC DEFAULT 0,
  price_sell NUMERIC DEFAULT 0,
  stock_quantity INTEGER DEFAULT 0,
  min_stock INTEGER DEFAULT 0,
  icon TEXT,
  photos JSONB DEFAULT '[]'::jsonb,
  usePhotoInsteadOfIcon BOOLEAN DEFAULT FALSE,
  for_sale_pdv BOOLEAN DEFAULT TRUE,
  destination TEXT DEFAULT 'sale',
  created_at TIMESTAMPTZ DEFAULT NOW()
);

-- Migração Idempotente para Produtos
ALTER TABLE products ADD COLUMN IF NOT EXISTS group_name TEXT;
ALTER TABLE products ADD COLUMN IF NOT EXISTS barcode TEXT;
ALTER TABLE products ADD COLUMN IF NOT EXISTS photos JSONB DEFAULT '[]'::jsonb;
ALTER TABLE products ADD COLUMN IF NOT EXISTS "usePhotoInsteadOfIcon" BOOLEAN DEFAULT FALSE;
ALTER TABLE products ADD COLUMN IF NOT EXISTS for_sale_pdv BOOLEAN DEFAULT TRUE;
ALTER TABLE products ADD COLUMN IF NOT EXISTS destination TEXT DEFAULT 'sale';
CREATE INDEX IF NOT EXISTS idx_products_user_group ON products(user_id, group_name);

-- 4. TABELA DE MODELOS E SERVIÇOS (SERVICE_TEMPLATES)
CREATE TABLE IF NOT EXISTS service_templates (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  line_name TEXT,
  device_name TEXT NOT NULL,
  device_icon TEXT,
  service_name TEXT NOT NULL,
  price NUMERIC DEFAULT 0,
  cash_price NUMERIC,
  description TEXT,
  supplier_id UUID REFERENCES suppliers(id) ON DELETE SET NULL,
  variations JSONB DEFAULT '[]',
  has_freebie BOOLEAN DEFAULT FALSE,
  freebie_description TEXT,
  service_icon TEXT DEFAULT 'build',
  repair_time TEXT,
  location_type TEXT DEFAULT 'shop',
  show_terms_warning BOOLEAN DEFAULT FALSE,
  discount_percent NUMERIC DEFAULT 0,
  created_at TIMESTAMPTZ DEFAULT NOW()
);

-- 5. TABELA DE ORDENS DE SERVIÇO (SERVICE_ORDERS)
CREATE TABLE IF NOT EXISTS service_orders (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  client_name TEXT NOT NULL,
  client_phone TEXT NOT NULL,
  client_document TEXT,
  device_model TEXT NOT NULL,
  device_icon TEXT,
  device_imei TEXT,
  device_color TEXT,
  serial_number TEXT,
  defect_reported TEXT NOT NULL,
  technical_report TEXT,
  accessories TEXT,
  unlock_pattern TEXT,
  unlock_type TEXT CHECK (unlock_type IN ('pattern', 'pin', 'none')) DEFAULT 'none',
  checklist JSONB DEFAULT '{}',
  status TEXT NOT NULL,
  total_parts NUMERIC DEFAULT 0,
  total_labor NUMERIC DEFAULT 0,
  total_price NUMERIC DEFAULT 0,
  public_token TEXT UNIQUE,
  approved_by_client BOOLEAN DEFAULT FALSE,
  os_number INTEGER, -- Será gerado via trigger/função
  warranty TEXT,
  technician TEXT,
  estimated_time TEXT,
  public_notes TEXT,
  photos JSONB DEFAULT '[]'::jsonb,
  created_at TIMESTAMPTZ DEFAULT NOW(),
  updated_at TIMESTAMPTZ DEFAULT NOW()
);

-- 5.1. ITENS DA ORDEM DE SERVIÇO
CREATE TABLE IF NOT EXISTS service_order_items (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  os_id UUID REFERENCES service_orders(id) ON DELETE CASCADE,
  product_id UUID REFERENCES products(id),
  name TEXT,
  quantity INTEGER NOT NULL,
  unit_price NUMERIC NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_os_items_user_os ON service_order_items(user_id, os_id);
ALTER TABLE service_order_items ENABLE ROW LEVEL SECURITY;

-- 5.2. HISTÓRICO DA ORDEM DE SERVIÇO
CREATE TABLE IF NOT EXISTS service_order_history (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  os_id UUID REFERENCES service_orders(id) ON DELETE CASCADE,
  status TEXT NOT NULL,
  type TEXT DEFAULT 'info',
  description TEXT,
  created_at TIMESTAMPTZ DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS idx_os_history_user_os ON service_order_history(user_id, os_id);
ALTER TABLE service_order_history ENABLE ROW LEVEL SECURITY;

-- 6. TABELA DE CAIXA (CASH_FLOWS)
CREATE TABLE IF NOT EXISTS cash_flows (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  date TIMESTAMPTZ DEFAULT NOW(),
  status TEXT CHECK (status IN ('OPEN', 'CLOSED')) DEFAULT 'OPEN',
  initial_amount NUMERIC DEFAULT 0,
  final_amount NUMERIC,
  closing_observation TEXT,
  counted_pix NUMERIC,
  counted_card NUMERIC,
  created_at TIMESTAMPTZ DEFAULT NOW()
);

-- 7. TABELA DE TRANSAÇÕES (TRANSACTIONS)
CREATE TABLE IF NOT EXISTS transactions (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  cash_flow_id UUID REFERENCES cash_flows(id) ON DELETE CASCADE,
  type TEXT CHECK (type IN ('income', 'expense')) NOT NULL,
  amount NUMERIC NOT NULL,
  net_profit NUMERIC, -- Lucro Líquido da Transação (Faturamento Líquido)
  description TEXT,
  category TEXT,
  payment_method TEXT CHECK (payment_method IN ('pix', 'cash', 'card', 'credit', 'debit')),
  date TIMESTAMPTZ DEFAULT NOW(),
  created_at TIMESTAMPTZ DEFAULT NOW()
);

-- 8. TABELA DE VITRINE (SHOWCASE_ITEMS)
CREATE TABLE IF NOT EXISTS showcase_items (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  title TEXT NOT NULL,
  description TEXT,
  price NUMERIC DEFAULT 0,
  images JSONB DEFAULT '[]'::jsonb,
  status TEXT CHECK (status IN ('active', 'inactive', 'sold')) DEFAULT 'active',
  category TEXT,
  warranty TEXT,
  condition TEXT,
  created_at TIMESTAMPTZ DEFAULT NOW()
);
ALTER TABLE showcase_items ADD COLUMN IF NOT EXISTS warranty TEXT;
ALTER TABLE showcase_items ADD COLUMN IF NOT EXISTS condition TEXT;

-- 9. TABELA DE ATIVIDADES (ACTIVITIES)
CREATE TABLE IF NOT EXISTS activities (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  type TEXT NOT NULL,
  title TEXT NOT NULL,
  description TEXT,
  read BOOLEAN DEFAULT FALSE,
  metadata JSONB DEFAULT '{}',
  date TIMESTAMPTZ DEFAULT NOW(),
  created_at TIMESTAMPTZ DEFAULT NOW()
);

-- 9. TABELA DE EVENTOS DO CALENDÁRIO (CALENDAR_EVENTS)
CREATE TABLE IF NOT EXISTS calendar_events (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  title TEXT NOT NULL,
  description TEXT,
  date TIMESTAMPTZ NOT NULL,
  type TEXT CHECK (type IN ('pickup', 'parts', 'other')) DEFAULT 'other',
  os_id UUID REFERENCES service_orders(id) ON DELETE SET NULL,
  color TEXT,
  created_at TIMESTAMPTZ DEFAULT NOW()
);

-- ==========================================
-- CONFIGURAÇÃO DE SEGURANÇA (RLS)
-- ==========================================

-- Habilita RLS em todas as tabelas
ALTER TABLE profiles ENABLE ROW LEVEL SECURITY;
ALTER TABLE suppliers ENABLE ROW LEVEL SECURITY;
ALTER TABLE products ENABLE ROW LEVEL SECURITY;
ALTER TABLE service_templates ENABLE ROW LEVEL SECURITY;
ALTER TABLE service_orders ENABLE ROW LEVEL SECURITY;
ALTER TABLE cash_flows ENABLE ROW LEVEL SECURITY;
ALTER TABLE transactions ENABLE ROW LEVEL SECURITY;
ALTER TABLE activities ENABLE ROW LEVEL SECURITY;
ALTER TABLE calendar_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE showcase_items ENABLE ROW LEVEL SECURITY;

-- Políticas de acesso explicitamente granulares para evitar o conflito INSERT/UPDATE RETURNING do PostgreSQL/Supabase
-- 1. PROFILES
DROP POLICY IF EXISTS "Profiles: owner only" ON profiles;
DROP POLICY IF EXISTS "Profiles: owner select" ON profiles;
DROP POLICY IF EXISTS "Profiles: owner insert" ON profiles;
DROP POLICY IF EXISTS "Profiles: owner update" ON profiles;
DROP POLICY IF EXISTS "Profiles: owner delete" ON profiles;
DROP POLICY IF EXISTS "Profiles: public read" ON profiles;

CREATE POLICY "Profiles: public read" ON profiles FOR SELECT USING (true);
CREATE POLICY "Profiles: owner insert" ON profiles FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Profiles: owner update" ON profiles FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Profiles: owner delete" ON profiles FOR DELETE USING (auth.uid() = user_id);

-- 2. SUPPLIERS
DROP POLICY IF EXISTS "Suppliers: owner only" ON suppliers;
DROP POLICY IF EXISTS "Suppliers: owner select" ON suppliers;
DROP POLICY IF EXISTS "Suppliers: owner insert" ON suppliers;
DROP POLICY IF EXISTS "Suppliers: owner update" ON suppliers;
DROP POLICY IF EXISTS "Suppliers: owner delete" ON suppliers;

CREATE POLICY "Suppliers: owner select" ON suppliers FOR SELECT USING (auth.uid() = user_id);
CREATE POLICY "Suppliers: owner insert" ON suppliers FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Suppliers: owner update" ON suppliers FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Suppliers: owner delete" ON suppliers FOR DELETE USING (auth.uid() = user_id);

-- 3. PRODUCTS
DROP POLICY IF EXISTS "Products: owner only" ON products;
DROP POLICY IF EXISTS "Products: owner select" ON products;
DROP POLICY IF EXISTS "Products: owner insert" ON products;
DROP POLICY IF EXISTS "Products: owner update" ON products;
DROP POLICY IF EXISTS "Products: owner delete" ON products;

CREATE POLICY "Products: owner select" ON products FOR SELECT USING (auth.uid() = user_id);
CREATE POLICY "Products: owner insert" ON products FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Products: owner update" ON products FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Products: owner delete" ON products FOR DELETE USING (auth.uid() = user_id);

-- 4. SERVICE TEMPLATES
DROP POLICY IF EXISTS "Service Templates: owner only" ON service_templates;
DROP POLICY IF EXISTS "Service Templates: owner select" ON service_templates;
DROP POLICY IF EXISTS "Service Templates: owner insert" ON service_templates;
DROP POLICY IF EXISTS "Service Templates: owner update" ON service_templates;
DROP POLICY IF EXISTS "Service Templates: owner delete" ON service_templates;
DROP POLICY IF EXISTS "Service Templates: public read" ON service_templates;

CREATE POLICY "Service Templates: public read" ON service_templates FOR SELECT USING (true);
CREATE POLICY "Service Templates: owner insert" ON service_templates FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Service Templates: owner update" ON service_templates FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Service Templates: owner delete" ON service_templates FOR DELETE USING (auth.uid() = user_id);

-- 5. SHOWCASE ITEMS
DROP POLICY IF EXISTS "Showcase: owner only" ON showcase_items;
DROP POLICY IF EXISTS "Showcase: owner select" ON showcase_items;
DROP POLICY IF EXISTS "Showcase: owner insert" ON showcase_items;
DROP POLICY IF EXISTS "Showcase: owner update" ON showcase_items;
DROP POLICY IF EXISTS "Showcase: owner delete" ON showcase_items;
DROP POLICY IF EXISTS "Showcase: public read" ON showcase_items;

CREATE POLICY "Showcase: public read" ON showcase_items FOR SELECT USING (true);
CREATE POLICY "Showcase: owner insert" ON showcase_items FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Showcase: owner update" ON showcase_items FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Showcase: owner delete" ON showcase_items FOR DELETE USING (auth.uid() = user_id);

-- 6. SERVICE ORDERS
DROP POLICY IF EXISTS "Service Orders: owner only" ON service_orders;
DROP POLICY IF EXISTS "Service Orders: owner select" ON service_orders;
DROP POLICY IF EXISTS "Service Orders: owner insert" ON service_orders;
DROP POLICY IF EXISTS "Service Orders: owner update" ON service_orders;
DROP POLICY IF EXISTS "Service Orders: owner delete" ON service_orders;

CREATE POLICY "Service Orders: owner select" ON service_orders FOR SELECT USING (auth.uid() = user_id);
CREATE POLICY "Service Orders: owner insert" ON service_orders FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Service Orders: owner update" ON service_orders FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Service Orders: owner delete" ON service_orders FOR DELETE USING (auth.uid() = user_id);

-- 7. CASH FLOWS
DROP POLICY IF EXISTS "Cash Flows: owner only" ON cash_flows;
DROP POLICY IF EXISTS "Cash Flows: owner select" ON cash_flows;
DROP POLICY IF EXISTS "Cash Flows: owner insert" ON cash_flows;
DROP POLICY IF EXISTS "Cash Flows: owner update" ON cash_flows;
DROP POLICY IF EXISTS "Cash Flows: owner delete" ON cash_flows;

CREATE POLICY "Cash Flows: owner select" ON cash_flows FOR SELECT USING (auth.uid() = user_id);
CREATE POLICY "Cash Flows: owner insert" ON cash_flows FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Cash Flows: owner update" ON cash_flows FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Cash Flows: owner delete" ON cash_flows FOR DELETE USING (auth.uid() = user_id);

-- 8. TRANSACTIONS
DROP POLICY IF EXISTS "Transactions: owner only" ON transactions;
DROP POLICY IF EXISTS "Transactions: owner select" ON transactions;
DROP POLICY IF EXISTS "Transactions: owner insert" ON transactions;
DROP POLICY IF EXISTS "Transactions: owner update" ON transactions;
DROP POLICY IF EXISTS "Transactions: owner delete" ON transactions;

CREATE POLICY "Transactions: owner select" ON transactions FOR SELECT USING (auth.uid() = user_id);
CREATE POLICY "Transactions: owner insert" ON transactions FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Transactions: owner update" ON transactions FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Transactions: owner delete" ON transactions FOR DELETE USING (auth.uid() = user_id);

-- 9. ACTIVITIES
DROP POLICY IF EXISTS "Activities: owner only" ON activities;
DROP POLICY IF EXISTS "Activities: owner select" ON activities;
DROP POLICY IF EXISTS "Activities: owner insert" ON activities;
DROP POLICY IF EXISTS "Activities: owner update" ON activities;
DROP POLICY IF EXISTS "Activities: owner delete" ON activities;

CREATE POLICY "Activities: owner select" ON activities FOR SELECT USING (auth.uid() = user_id);
CREATE POLICY "Activities: owner insert" ON activities FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Activities: owner update" ON activities FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Activities: owner delete" ON activities FOR DELETE USING (auth.uid() = user_id);

-- 10. CALENDAR EVENTS
DROP POLICY IF EXISTS "Calendar Events: owner only" ON calendar_events;
DROP POLICY IF EXISTS "Calendar Events: owner select" ON calendar_events;
DROP POLICY IF EXISTS "Calendar Events: owner insert" ON calendar_events;
DROP POLICY IF EXISTS "Calendar Events: owner update" ON calendar_events;
DROP POLICY IF EXISTS "Calendar Events: owner delete" ON calendar_events;

CREATE POLICY "Calendar Events: owner select" ON calendar_events FOR SELECT USING (auth.uid() = user_id);
CREATE POLICY "Calendar Events: owner insert" ON calendar_events FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Calendar Events: owner update" ON calendar_events FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Calendar Events: owner delete" ON calendar_events FOR DELETE USING (auth.uid() = user_id);

-- 11. SERVICE ORDER ITEMS
DROP POLICY IF EXISTS "OS Items: owner only" ON service_order_items;
DROP POLICY IF EXISTS "OS Items: owner select" ON service_order_items;
DROP POLICY IF EXISTS "OS Items: owner insert" ON service_order_items;
DROP POLICY IF EXISTS "OS Items: owner update" ON service_order_items;
DROP POLICY IF EXISTS "OS Items: owner delete" ON service_order_items;
DROP POLICY IF EXISTS "OS Items: public read" ON service_order_items;

CREATE POLICY "OS Items: public read" ON service_order_items FOR SELECT USING (true);
CREATE POLICY "OS Items: owner insert" ON service_order_items FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "OS Items: owner update" ON service_order_items FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "OS Items: owner delete" ON service_order_items FOR DELETE USING (auth.uid() = user_id);

-- 12. SERVICE ORDER HISTORY
DROP POLICY IF EXISTS "OS History: owner only" ON service_order_history;
DROP POLICY IF EXISTS "OS History: owner select" ON service_order_history;
DROP POLICY IF EXISTS "OS History: owner insert" ON service_order_history;
DROP POLICY IF EXISTS "OS History: owner update" ON service_order_history;
DROP POLICY IF EXISTS "OS History: owner delete" ON service_order_history;
DROP POLICY IF EXISTS "OS History: public read" ON service_order_history;

CREATE POLICY "OS History: public read" ON service_order_history FOR SELECT USING (true);
CREATE POLICY "OS History: owner insert" ON service_order_history FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "OS History: owner update" ON service_order_history FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "OS History: owner delete" ON service_order_history FOR DELETE USING (auth.uid() = user_id);

-- Leitura pública direta removida para maior segurança. Agora o rastreamento é feito exclusivamente via RPC 'get_os_by_token'.
DROP POLICY IF EXISTS "Service Orders: public tracking" ON service_orders;

-- Índices de Desempenho e Otimização para Consultas Ultrarrápidas
CREATE INDEX IF NOT EXISTS idx_service_orders_public_token ON service_orders(public_token);
CREATE INDEX IF NOT EXISTS idx_service_orders_user_id ON service_orders(user_id);
CREATE INDEX IF NOT EXISTS idx_service_order_items_os_id ON service_order_items(os_id);
CREATE INDEX IF NOT EXISTS idx_service_order_history_os_id ON service_order_history(os_id);

-- Permite que o cliente aprove/reprove o orçamento via token público (REMOVIDO UPDATE DIRETO)
DROP POLICY IF EXISTS "Service Orders: public update via token" ON service_orders;
-- A mutação agora é exclusiva via RPC (approve_os)

-- ==========================================
-- FUNÇÕES RPC (PARA BYPASS DE RLS SE NECESSÁRIO)
-- ==========================================

-- Função para obter OS via token de forma segura (Link Público)
CREATE OR REPLACE FUNCTION get_os_by_token(p_token TEXT)
RETURNS JSONB AS $$
DECLARE
  v_os RECORD;
  v_items JSONB;
  v_history JSONB;
  v_result JSONB;
  v_client_found BOOLEAN := FALSE;
  v_cashback_pct NUMERIC := 5;
  v_cashback_earn NUMERIC := NULL;
  v_clean_os_phone TEXT;
BEGIN
  -- Busca a OS pelo token público
  SELECT * INTO v_os FROM service_orders WHERE public_token = p_token;
  
  IF v_os.id IS NULL THEN
    RETURN NULL;
  END IF;

  -- Verifica se existe cliente cadastrado em suppliers pelo client_id
  IF v_os.client_id IS NOT NULL THEN
    SELECT EXISTS (
      SELECT 1 FROM suppliers 
      WHERE id = v_os.client_id AND user_id = v_os.user_id
    ) INTO v_client_found;
  END IF;

  -- Se client_id for nulo ou não encontrado, busca pelo telefone (só dígitos) com type = 'CLIENT'
  IF NOT v_client_found AND v_os.client_phone IS NOT NULL AND v_os.client_phone <> '' THEN
    v_clean_os_phone := regexp_replace(v_os.client_phone, '\D', '', 'g');
    IF v_clean_os_phone <> '' THEN
      SELECT EXISTS (
        SELECT 1 FROM suppliers 
        WHERE user_id = v_os.user_id 
          AND (type = 'CLIENT' OR type = 'CLIENTE')
          AND regexp_replace(COALESCE(phone, ''), '\D', '', 'g') = v_clean_os_phone
      ) INTO v_client_found;
    END IF;
  END IF;

  -- Se o cliente for cadastrado e houver valor total > 0, calcula o cashback_earn
  IF v_client_found AND v_os.total_price > 0 THEN
    SELECT COALESCE(cashback_percent, 5) INTO v_cashback_pct
    FROM profiles
    WHERE user_id = v_os.user_id;

    IF v_cashback_pct IS NULL THEN
      v_cashback_pct := 5;
    END IF;

    v_cashback_earn := ROUND((v_os.total_price * v_cashback_pct) / 100.0, 2);
  ELSE
    v_cashback_earn := NULL;
  END IF;

  -- Busca e mapeia os itens relacionados com os nomes esperados pelo frontend
  SELECT COALESCE(json_agg(json_build_object(
    'id', id,
    'name', name,
    'price', unit_price, -- mapeia unit_price para price
    'quantity', quantity,
    'product_id', product_id
  )), '[]'::json) INTO v_items
  FROM service_order_items
  WHERE os_id = v_os.id;

  -- Busca e mapeia o histórico relacionado com os nomes esperados pelo frontend
  SELECT COALESCE(json_agg(json_build_object(
    'id', id,
    'date', created_at,  -- mapeia created_at para date
    'title', status,      -- mapeia status para title
    'description', description,
    'type', COALESCE(type, 'info')
  ) ORDER BY created_at DESC), '[]'::json) INTO v_history
  FROM service_order_history
  WHERE os_id = v_os.id;

  -- Constrói o objeto JSON final combinando os dados da OS com itens, histórico e cashback_earn
  v_result := to_jsonb(v_os) || jsonb_build_object(
    'items', v_items,
    'history', v_history,
    'cashback_earn', v_cashback_earn
  );

  RETURN v_result;
END;
$$ SET search_path = public LANGUAGE plpgsql SECURITY DEFINER;

GRANT EXECUTE ON FUNCTION get_os_by_token(TEXT) TO anon, authenticated;

-- Função para aprovação de OS pelo cliente (Link Público)
CREATE OR REPLACE FUNCTION approve_os(p_token TEXT, p_approved BOOLEAN)
RETURNS VOID AS $$
DECLARE
  v_os_id UUID;
  v_user_id UUID;
  v_os_number INTEGER;
  v_client_name TEXT;
BEGIN
  SELECT id, user_id, os_number, client_name 
  INTO v_os_id, v_user_id, v_os_number, v_client_name 
  FROM service_orders 
  WHERE public_token = p_token;
  
  IF v_os_id IS NULL THEN
    RAISE EXCEPTION 'OS não encontrada';
  END IF;

  UPDATE service_orders
  SET 
    approved_by_client = p_approved,
    status = CASE WHEN p_approved THEN 'Aguardando Peça' ELSE 'Reprovado' END,
    updated_at = NOW()
  WHERE id = v_os_id;
  
  INSERT INTO service_order_history (os_id, user_id, status, description)
  VALUES (
    v_os_id,
    v_user_id,
    CASE WHEN p_approved THEN 'Aprovado pelo Cliente' ELSE 'Reprovado pelo Cliente' END,
    CASE WHEN p_approved THEN 'O cliente aprovou o orçamento via link.' ELSE 'O cliente reprovou o orçamento.' END
  );

  INSERT INTO activities (user_id, type, title, description, read, date)
  VALUES (
    v_user_id,
    'OS_STATUS',
    CASE WHEN p_approved THEN 'Orçamento aprovado pelo cliente' ELSE 'Orçamento reprovado pelo cliente' END,
    'OS #' || COALESCE(v_os_number::text, v_os_id::text) || ' — ' || COALESCE(v_client_name, 'Cliente'),
    FALSE,
    NOW()
  );
END;
$$ SET search_path = public LANGUAGE plpgsql SECURITY DEFINER;

GRANT EXECUTE ON FUNCTION approve_os(TEXT, BOOLEAN) TO anon, authenticated;

-- Função para concluir OS
CREATE OR REPLACE FUNCTION concluir_os(p_os_id UUID)
RETURNS VOID AS $$
DECLARE
  v_os_number INTEGER;
  v_client_name TEXT;
BEGIN
  SELECT os_number, client_name 
  INTO v_os_number, v_client_name 
  FROM service_orders 
  WHERE id = p_os_id AND user_id = auth.uid();

  UPDATE service_orders
  SET 
    status = 'Concluído',
    updated_at = NOW()
  WHERE id = p_os_id AND user_id = auth.uid();
  
  INSERT INTO service_order_history (os_id, user_id, status, description)
  VALUES (
    p_os_id,
    auth.uid(),
    'Concluído',
    'Ordem de serviço marcada como concluída pelo técnico.'
  );

  INSERT INTO activities (user_id, type, title, description, read, date)
  VALUES (
    auth.uid(),
    'OS_STATUS',
    'OS concluída',
    'OS #' || COALESCE(v_os_number::text, p_os_id::text) || ' — ' || COALESCE(v_client_name, 'Cliente'),
    FALSE,
    NOW()
  );
END;
$$ SET search_path = public LANGUAGE plpgsql SECURITY INVOKER;

-- Função para adicionar fotos via token com limite de 3 (Link Público)
CREATE OR REPLACE FUNCTION add_os_photo_by_token(p_token TEXT, p_photo_url TEXT)
RETURNS BOOLEAN AS $$
DECLARE
  v_os_id UUID;
  v_photos JSONB;
  v_new_photos JSONB;
BEGIN
  SELECT id, COALESCE(photos, '[]'::jsonb) INTO v_os_id, v_photos 
  FROM service_orders 
  WHERE public_token = p_token;
  
  IF v_os_id IS NULL THEN
    RAISE EXCEPTION 'OS não encontrada';
  END IF;

  IF jsonb_typeof(v_photos) <> 'array' THEN
    v_photos := '[]'::jsonb;
  END IF;

  SELECT COALESCE(jsonb_agg(elem), '[]'::jsonb) INTO v_new_photos
  FROM (
    SELECT elem 
    FROM jsonb_array_elements(v_photos || jsonb_build_array(p_photo_url)) AS elem
    LIMIT 3
  ) AS sub;

  UPDATE service_orders
  SET 
    photos = v_new_photos,
    updated_at = NOW()
  WHERE id = v_os_id;

  RETURN TRUE;
END;
$$ LANGUAGE plpgsql SECURITY DEFINER;

-- Função para adicionar/mesclar fotos via token com limite de 3 (Link Público)
CREATE OR REPLACE FUNCTION update_os_photos_by_token(p_token TEXT, p_photos JSONB)
RETURNS JSONB AS $$
DECLARE
  v_os RECORD;
  v_existing_photos JSONB;
  v_merged_photos JSONB;
BEGIN
  SELECT id, photos INTO v_os FROM service_orders WHERE public_token = p_token;

  IF v_os.id IS NULL THEN
    RETURN NULL;
  END IF;

  v_existing_photos := COALESCE(v_os.photos, '[]'::jsonb);

  -- Mescla fotos existentes com as novas, sem duplicar, limitando a 3
  SELECT COALESCE(jsonb_agg(DISTINCT elem), '[]'::jsonb)
  INTO v_merged_photos
  FROM (
    SELECT jsonb_array_elements(v_existing_photos || p_photos) AS elem
    LIMIT 3
  ) sub;

  UPDATE service_orders
  SET photos = v_merged_photos, updated_at = NOW()
  WHERE id = v_os.id;

  RETURN v_merged_photos;
END;
$$ SET search_path = public LANGUAGE plpgsql SECURITY DEFINER;

GRANT EXECUTE ON FUNCTION update_os_photos_by_token(TEXT, JSONB) TO anon, authenticated;

-- Função para substituir todas as fotos via token (Link Público)
CREATE OR REPLACE FUNCTION replace_os_photos_by_token(p_token TEXT, p_photos JSONB)
RETURNS JSONB AS $$
DECLARE
  v_os RECORD;
BEGIN
  SELECT id INTO v_os FROM service_orders WHERE public_token = p_token;
  IF v_os.id IS NULL THEN
    RETURN NULL;
  END IF;

  UPDATE service_orders
  SET photos = p_photos, updated_at = NOW()
  WHERE id = v_os.id;

  RETURN p_photos;
END;
$$ SET search_path = public LANGUAGE plpgsql SECURITY DEFINER;

GRANT EXECUTE ON FUNCTION replace_os_photos_by_token(TEXT, JSONB) TO anon, authenticated;

-- ==========================================
-- ISOLAMENTO NUMÉRICO DE OS POR LOJISTA
-- ==========================================
CREATE OR REPLACE FUNCTION generate_os_number()
RETURNS TRIGGER AS $$
DECLARE
  next_num INTEGER;
BEGIN
  -- Trava a linha do usuário para evitar concorrência exata no mesmo milissegundo
  PERFORM 1 FROM profiles WHERE user_id = NEW.user_id FOR UPDATE;
  
  SELECT COALESCE(MAX(os_number), 0) + 1 INTO next_num
  FROM service_orders
  WHERE user_id = NEW.user_id;
  
  NEW.os_number = next_num;
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_generate_os_number ON service_orders;
CREATE TRIGGER trg_generate_os_number
BEFORE INSERT ON service_orders
FOR EACH ROW EXECUTE PROCEDURE generate_os_number();

-- ==========================================
-- VIEW DE RESUMO DO DASHBOARD
-- ==========================================
CREATE OR REPLACE VIEW vw_resumo_dashboard WITH (security_invoker=on) AS
SELECT 
  auth.uid() as user_id,
  (SELECT COALESCE(SUM(amount), 0) FROM transactions WHERE user_id = auth.uid() AND type = 'income') as total_revenue,
  (SELECT COUNT(*) FROM service_orders WHERE user_id = auth.uid() AND status = 'Pendente') as pending_os_count,
  (SELECT COUNT(*) FROM service_orders WHERE user_id = auth.uid() AND status = 'Em Análise') as analysis_os_count,
  (
    SELECT json_build_object(
      'id', cf.id,
      'user_id', cf.user_id,
      'date', cf.date,
      'status', cf.status,
      'initial_amount', cf.initial_amount,
      'final_amount', cf.final_amount,
      'created_at', cf.created_at,
      'transactions', COALESCE(
        (
          SELECT json_agg(row_to_json(t))
          FROM transactions t
          WHERE t.cash_flow_id = cf.id
        ),
        '[]'::json
      )
    )
    FROM cash_flows cf
    WHERE cf.user_id = auth.uid() AND cf.status = 'OPEN'
    ORDER BY cf.created_at DESC
    LIMIT 1
  ) as active_cash_flow,
  (
    SELECT json_agg(
      json_build_object(
        'day', CASE upper(trim(to_char(date, 'DY')))
          WHEN 'SUN' THEN 'DOM'
          WHEN 'MON' THEN 'SEG'
          WHEN 'TUE' THEN 'TER'
          WHEN 'WED' THEN 'QUA'
          WHEN 'THU' THEN 'QUI'
          WHEN 'FRI' THEN 'SEX'
          WHEN 'SAT' THEN 'SÁB'
          ELSE upper(trim(to_char(date, 'DY')))
        END,
        'val', amount
      )
    )
    FROM (
      SELECT date_trunc('day', date) as date, SUM(amount) as amount
      FROM transactions
      WHERE user_id = auth.uid() AND type = 'income' AND date >= NOW() - INTERVAL '7 days'
      GROUP BY date_trunc('day', date)
      ORDER BY date
    ) t
  ) as weekly_revenue,
  (
    SELECT json_agg(row_to_json(a))
    FROM (
      SELECT * FROM activities WHERE user_id = auth.uid() ORDER BY date DESC LIMIT 50
    ) a
  ) as activities;


-- ==========================================
-- TRIGGERS PARA UPDATED_AT
-- ==========================================
CREATE OR REPLACE FUNCTION update_updated_at_column()
RETURNS TRIGGER AS $$
BEGIN
    NEW.updated_at = NOW();
    RETURN NEW;
END;
$$ language 'plpgsql';

-- Função para criar o perfil automaticamente ao criar um usuário no Auth
CREATE OR REPLACE FUNCTION public.handle_new_user()
RETURNS TRIGGER AS $$
BEGIN
  INSERT INTO public.profiles (user_id, email, role)
  VALUES (NEW.id, NEW.email, 'USER');
  RETURN NEW;
END;
$$ LANGUAGE plpgsql SECURITY DEFINER;

-- Trigger para chamar a função após a inserção no auth.users
DROP TRIGGER IF EXISTS on_auth_user_created ON auth.users;
CREATE TRIGGER on_auth_user_created
  AFTER INSERT ON auth.users
  FOR EACH ROW EXECUTE PROCEDURE public.handle_new_user();

DROP TRIGGER IF EXISTS update_profiles_updated_at ON profiles;
CREATE TRIGGER update_profiles_updated_at BEFORE UPDATE ON profiles FOR EACH ROW EXECUTE PROCEDURE update_updated_at_column();

DROP TRIGGER IF EXISTS update_service_orders_updated_at ON service_orders;
CREATE TRIGGER update_service_orders_updated_at BEFORE UPDATE ON service_orders FOR EACH ROW EXECUTE PROCEDURE update_updated_at_column();

-- ==========================================
-- ÍNDICES PARA OTIMIZAÇÃO
-- ==========================================
CREATE INDEX IF NOT EXISTS idx_profiles_user_id ON profiles(user_id);
CREATE INDEX IF NOT EXISTS idx_suppliers_user_id ON suppliers(user_id);
CREATE INDEX IF NOT EXISTS idx_products_user_id ON products(user_id);
CREATE INDEX IF NOT EXISTS idx_service_orders_user_id ON service_orders(user_id);
CREATE INDEX IF NOT EXISTS idx_service_orders_token ON service_orders(public_token);
CREATE INDEX IF NOT EXISTS idx_service_orders_status ON service_orders(user_id, status);
CREATE INDEX IF NOT EXISTS idx_service_orders_created_at ON service_orders(user_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_cash_flows_user_status ON cash_flows(user_id, status);
CREATE INDEX IF NOT EXISTS idx_transactions_flow_id ON transactions(cash_flow_id);
CREATE INDEX IF NOT EXISTS idx_activities_user_unread ON activities(user_id) WHERE read = false;

-- Índice para resolver o sub-select de weekly_revenue
CREATE INDEX IF NOT EXISTS idx_transactions_dashboard ON transactions(user_id, type, date);

-- Índice para resolver o sub-select de activities
CREATE INDEX IF NOT EXISTS idx_activities_dashboard ON activities(user_id, date DESC);

-- ==========================================
-- CONFIGURAÇÃO DE STORAGE (BUCKETS E POLICIES)
-- ==========================================

-- Cria o bucket se não existir
INSERT INTO storage.buckets (id, name, public)
VALUES ('PFP', 'PFP', true)
ON CONFLICT (id) DO NOTHING;

-- Políticas para storage.objects
-- 1. Acesso público para leitura (necessário para storefront e visualização de OS)
DROP POLICY IF EXISTS "Public Access" ON storage.objects;
CREATE POLICY "Public Access"
ON storage.objects FOR SELECT
USING ( bucket_id = 'PFP' );

-- 2. Permitir upload (INSERT) - Restrito ao dono ou via pasta public
DROP POLICY IF EXISTS "PFP: Upload restrito ao dono" ON storage.objects;
CREATE POLICY "PFP: Upload restrito ao dono"
ON storage.objects FOR INSERT
TO authenticated, anon
WITH CHECK ( bucket_id = 'PFP' AND ((storage.foldername(name))[1] = auth.uid()::text OR (storage.foldername(name))[1] = 'public') );

-- 3. Permitir atualização e deleção - Restrito ao dono (UID na primeira pasta)
DROP POLICY IF EXISTS "PFP: Update restrito ao dono" ON storage.objects;
CREATE POLICY "PFP: Update restrito ao dono"
ON storage.objects FOR UPDATE
TO authenticated
USING ( bucket_id = 'PFP' AND (storage.foldername(name))[1] = auth.uid()::text );

DROP POLICY IF EXISTS "PFP: Delete restrito ao dono" ON storage.objects;
CREATE POLICY "PFP: Delete restrito ao dono"
ON storage.objects FOR DELETE
TO authenticated
USING ( bucket_id = 'PFP' AND (storage.foldername(name))[1] = auth.uid()::text );

-- ==========================================
-- FUNÇÃO RPC PARA CONTADOR DE VISUALIZAÇÕES E VITRINE PÚBLICA
-- ==========================================
-- Migração Idempotente para Perfis (Loja / Vitrine)
ALTER TABLE profiles ADD COLUMN IF NOT EXISTS hero_image_url TEXT;
ALTER TABLE profiles ADD COLUMN IF NOT EXISTS gallery JSONB DEFAULT '[]'::jsonb;
ALTER TABLE profiles ADD COLUMN IF NOT EXISTS opening_hours TEXT;
ALTER TABLE profiles ADD COLUMN IF NOT EXISTS instagram TEXT;
ALTER TABLE profiles ADD COLUMN IF NOT EXISTS google_reviews_url TEXT;

-- Função segura para incrementar visualizações do storefront de forma pública
CREATE OR REPLACE FUNCTION increment_storefront_views(slug_param TEXT)
RETURNS VOID AS $$
BEGIN
  UPDATE public.profiles
  SET storefront_views = COALESCE(storefront_views, 0) + 1
  WHERE store_slug = slug_param;
END;
$$ LANGUAGE plpgsql SECURITY DEFINER;

-- Função segura para carregar loja pública por SLUG
CREATE OR REPLACE FUNCTION get_public_store(p_slug TEXT)
RETURNS JSONB
LANGUAGE plpgsql
SECURITY DEFINER
AS $$
DECLARE
  v_result JSONB;
BEGIN
  SELECT to_jsonb(p) - 'subscription_id' - 'stripe_customer_id' - 'subscription_status'
  INTO v_result
  FROM profiles p
  WHERE p.store_slug = p_slug
  LIMIT 1;

  RETURN v_result;
END;
$$;

-- Função segura para carregar loja pública por USER_ID
CREATE OR REPLACE FUNCTION get_public_store_by_owner(p_user_id UUID)
RETURNS JSONB
LANGUAGE plpgsql
SECURITY DEFINER
AS $$
DECLARE
  v_result JSONB;
BEGIN
  SELECT to_jsonb(p) - 'subscription_id' - 'stripe_customer_id' - 'subscription_status'
  INTO v_result
  FROM profiles p
  WHERE p.user_id = p_user_id
  LIMIT 1;

  RETURN v_result;
END;
$$;

GRANT EXECUTE ON FUNCTION get_public_store(TEXT) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION get_public_store_by_owner(UUID) TO anon, authenticated, service_role;
GRANT EXECUTE ON FUNCTION increment_storefront_views(TEXT) TO anon, authenticated, service_role;

-- ==========================================
-- 10. TABELA DE CONTRATOS DA LINHA APPLE (CONTRACTS)
-- ==========================================
CREATE TABLE IF NOT EXISTS contracts (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  contract_number TEXT NOT NULL,
  title TEXT NOT NULL,
  status TEXT CHECK (status IN ('draft', 'awaiting_client_form', 'pending_signature', 'signed', 'paid', 'delivered', 'canceled')) DEFAULT 'pending_signature',
  public_token TEXT UNIQUE NOT NULL,
  created_at TIMESTAMPTZ DEFAULT NOW(),
  updated_at TIMESTAMPTZ DEFAULT NOW(),
  client_form_submitted BOOLEAN DEFAULT FALSE,
  client_form_submitted_at TIMESTAMPTZ,

  -- Intermediadora
  intermediary_name TEXT NOT NULL,
  intermediary_person_type TEXT CHECK (intermediary_person_type IN ('pf', 'pj')) DEFAULT 'pf',
  intermediary_document TEXT NOT NULL,
  intermediary_email TEXT NOT NULL,
  intermediary_phone TEXT,
  intermediary_street TEXT,
  intermediary_number TEXT,
  intermediary_complement TEXT,
  intermediary_neighborhood TEXT,
  intermediary_city TEXT,
  intermediary_state TEXT,
  intermediary_cep TEXT,

  -- Comprador
  buyer_id UUID REFERENCES suppliers(id) ON DELETE SET NULL,
  buyer_name TEXT NOT NULL,
  buyer_nationality TEXT DEFAULT 'Brasileira',
  buyer_marital_status TEXT DEFAULT 'Solteiro(a)',
  buyer_profession TEXT DEFAULT 'Autônomo(a)',
  buyer_document TEXT NOT NULL,
  buyer_rg TEXT,
  buyer_email TEXT NOT NULL,
  buyer_phone TEXT NOT NULL,
  buyer_street TEXT,
  buyer_number TEXT,
  buyer_complement TEXT,
  buyer_neighborhood TEXT,
  buyer_city TEXT,
  buyer_state TEXT,
  buyer_cep TEXT,
  buyer_instagram TEXT,
  buyer_payment_card_ownership TEXT,
  buyer_how_met_us TEXT,
  buyer_instagram_mention_authorized TEXT,
  buyer_ddd TEXT,

  -- Objeto (iPhone)
  device_model TEXT NOT NULL,
  device_storage TEXT NOT NULL,
  device_color TEXT NOT NULL,
  device_condition TEXT CHECK (device_condition IN ('novo_lacrado', 'seminovo_grade_a', 'seminovo_grade_b', 'usado')) DEFAULT 'novo_lacrado',
  device_imei TEXT,
  device_serial TEXT,
  device_notes TEXT,

  -- Valores
  total_value NUMERIC DEFAULT 0,
  value_in_words TEXT,
  payment_method TEXT DEFAULT 'pix',
  payment_method_label TEXT DEFAULT 'PIX',
  payment_details TEXT,
  pix_key TEXT,
  payment_confirmed BOOLEAN DEFAULT FALSE,
  payment_confirmed_at TIMESTAMPTZ,

  -- Prazos e Cláusulas
  delivery_deadline_days INTEGER DEFAULT 7,
  delivery_extension_days INTEGER DEFAULT 7,
  max_delivery_days INTEGER DEFAULT 14,
  cancellation_fee_percent NUMERIC DEFAULT 20,
  confidentiality_fine NUMERIC DEFAULT 5000,
  warranty_text TEXT,
  forum_city TEXT,
  contract_city TEXT,
  contract_date DATE,

  -- Assinaturas
  buyer_signature JSONB DEFAULT '{"signed": false}'::jsonb,
  intermediary_signature JSONB DEFAULT '{"signed": false}'::jsonb,
  notes TEXT
);

-- Ativar RLS em contratos
ALTER TABLE contracts ENABLE ROW LEVEL SECURITY;

-- Políticas de RLS para contratos
DROP POLICY IF EXISTS "Contracts: owner only" ON contracts;
DROP POLICY IF EXISTS "Contracts: owner select" ON contracts;
DROP POLICY IF EXISTS "Contracts: owner insert" ON contracts;
DROP POLICY IF EXISTS "Contracts: owner update" ON contracts;
DROP POLICY IF EXISTS "Contracts: owner delete" ON contracts;

CREATE POLICY "Contracts: owner select" ON contracts FOR SELECT USING (auth.uid() = user_id);
CREATE POLICY "Contracts: owner insert" ON contracts FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Contracts: owner update" ON contracts FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Contracts: owner delete" ON contracts FOR DELETE USING (auth.uid() = user_id);

-- Permitir leitura e escrita públicas via token (RPCs ou formulário)
DROP POLICY IF EXISTS "Contracts: public select by token" ON contracts;
CREATE POLICY "Contracts: public select by token" ON contracts FOR SELECT USING (true);

DROP POLICY IF EXISTS "Contracts: public update by token" ON contracts;
CREATE POLICY "Contracts: public update by token" ON contracts FOR UPDATE USING (true);

-- Trigger para updated_at em contratos
DROP TRIGGER IF EXISTS update_contracts_updated_at ON contracts;
CREATE TRIGGER update_contracts_updated_at BEFORE UPDATE ON contracts FOR EACH ROW EXECUTE PROCEDURE update_updated_at_column();

-- Índices em contratos
CREATE INDEX IF NOT EXISTS idx_contracts_user_id ON contracts(user_id);
CREATE INDEX IF NOT EXISTS idx_contracts_public_token ON contracts(public_token);

-- ==========================================
-- ALTERAÇÕES ADICIONAIS NAS TABELAS (UPGRADE)
-- ==========================================

-- 1. Perfil com colaboradores e regras de Cashback
ALTER TABLE public.profiles ADD COLUMN IF NOT EXISTS collaborators JSONB DEFAULT '[]'::jsonb;
ALTER TABLE public.profiles ADD COLUMN IF NOT EXISTS cashback_percent NUMERIC DEFAULT 5;
ALTER TABLE public.profiles ADD COLUMN IF NOT EXISTS welcome_cashback_bonus NUMERIC DEFAULT 15.00;

-- 2. Produtos com multi-fotos e sinalizador de imagem
ALTER TABLE public.products ADD COLUMN IF NOT EXISTS photos JSONB DEFAULT '[]'::jsonb;
ALTER TABLE public.products ADD COLUMN IF NOT EXISTS "usePhotoInsteadOfIcon" BOOLEAN DEFAULT FALSE;

-- 3. Catálogo/Templates com multi-fotos e sinalizador de imagem
ALTER TABLE public.service_templates ADD COLUMN IF NOT EXISTS photos JSONB DEFAULT '[]'::jsonb;
ALTER TABLE public.service_templates ADD COLUMN IF NOT EXISTS "usePhotoInsteadOfIcon" BOOLEAN DEFAULT FALSE;


-- ==========================================
-- 11. TABELA DE DESPESAS FIXAS (FIXED_EXPENSES)
-- ==========================================
CREATE TABLE IF NOT EXISTS fixed_expenses (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  user_id UUID REFERENCES auth.users(id) ON DELETE CASCADE NOT NULL,
  title TEXT NOT NULL,
  amount NUMERIC DEFAULT 0,
  category TEXT,
  due_day INTEGER DEFAULT 10,
  recurrent BOOLEAN DEFAULT TRUE,
  end_month TEXT,
  payment_method TEXT DEFAULT 'pix',
  paid_months JSONB DEFAULT '[]'::jsonb,
  created_at TIMESTAMPTZ DEFAULT NOW(),
  updated_at TIMESTAMPTZ DEFAULT NOW()
);

-- Ativar RLS em despesas fixas
ALTER TABLE fixed_expenses ENABLE ROW LEVEL SECURITY;

-- Políticas de RLS para despesas fixas (Dono tem controle total)
DROP POLICY IF EXISTS "Fixed Expenses: owner only" ON fixed_expenses;
DROP POLICY IF EXISTS "Fixed Expenses: owner select" ON fixed_expenses;
DROP POLICY IF EXISTS "Fixed Expenses: owner insert" ON fixed_expenses;
DROP POLICY IF EXISTS "Fixed Expenses: owner update" ON fixed_expenses;
DROP POLICY IF EXISTS "Fixed Expenses: owner delete" ON fixed_expenses;

CREATE POLICY "Fixed Expenses: owner select" ON fixed_expenses FOR SELECT USING (auth.uid() = user_id);
CREATE POLICY "Fixed Expenses: owner insert" ON fixed_expenses FOR INSERT WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Fixed Expenses: owner update" ON fixed_expenses FOR UPDATE USING (auth.uid() = user_id) WITH CHECK (auth.uid() = user_id);
CREATE POLICY "Fixed Expenses: owner delete" ON fixed_expenses FOR DELETE USING (auth.uid() = user_id);

-- Trigger para updated_at em despesas fixas
DROP TRIGGER IF EXISTS update_fixed_expenses_updated_at ON fixed_expenses;
CREATE TRIGGER update_fixed_expenses_updated_at BEFORE UPDATE ON fixed_expenses FOR EACH ROW EXECUTE PROCEDURE update_updated_at_column();

-- Índices em despesas fixas para maior rapidez
CREATE INDEX IF NOT EXISTS idx_fixed_expenses_user_id ON fixed_expenses(user_id);




