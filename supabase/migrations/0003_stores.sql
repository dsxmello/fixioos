-- ====================================================================================
-- FIXIO OS - MIGRATION 0003: MULTI-ASSISTÊNCIA & STORES
-- Migration: 0003_stores.sql
-- ====================================================================================

-- 1. Criação da tabela de lojas (stores)
CREATE TABLE IF NOT EXISTS public.stores (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE UNIQUE,
  slug text NOT NULL UNIQUE CHECK (slug ~ '^[a-z0-9-]{3,40}$'),
  name text NOT NULL,
  config jsonb NOT NULL DEFAULT '{}'::jsonb,
  is_public boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now()
);

-- Índices para busca rápida
CREATE INDEX IF NOT EXISTS idx_stores_owner_id ON public.stores(owner_id);
CREATE INDEX IF NOT EXISTS idx_stores_slug ON public.stores(lower(slug));

-- 2. Habilitação do Row Level Security (RLS)
ALTER TABLE public.stores ENABLE ROW LEVEL SECURITY;

-- 3. Políticas de RLS: Dono gerencia a própria loja
DROP POLICY IF EXISTS "stores_select_own" ON public.stores;
DROP POLICY IF EXISTS "stores_insert_own" ON public.stores;
DROP POLICY IF EXISTS "stores_update_own" ON public.stores;
DROP POLICY IF EXISTS "stores_delete_own" ON public.stores;
DROP POLICY IF EXISTS "stores_manage_own" ON public.stores;
DROP POLICY IF EXISTS "Stores: public read" ON public.stores;

CREATE POLICY "stores_select_own" 
ON public.stores 
FOR SELECT 
TO authenticated 
USING ((SELECT auth.uid()) = owner_id);

CREATE POLICY "stores_insert_own" 
ON public.stores 
FOR INSERT 
TO authenticated 
WITH CHECK ((SELECT auth.uid()) = owner_id);

CREATE POLICY "stores_update_own" 
ON public.stores 
FOR UPDATE 
TO authenticated 
USING ((SELECT auth.uid()) = owner_id) 
WITH CHECK ((SELECT auth.uid()) = owner_id);

CREATE POLICY "stores_delete_own" 
ON public.stores 
FOR DELETE 
TO authenticated 
USING ((SELECT auth.uid()) = owner_id);

-- Concessão de permissões na tabela
GRANT ALL ON TABLE public.stores TO authenticated, service_role;
REVOKE ALL ON TABLE public.stores FROM anon;

-- 4. Função RPC com SECURITY DEFINER para consulta pública de loja por slug
--    Retorna SOMENTE dados públicos sanitizados (name, slug, config público)
--
--    IMPORTANTE: a migration 0000 criou uma versão legada de get_public_store(text)
--    que retornava JSONB a partir de `profiles`. O PostgreSQL não permite trocar o
--    tipo de retorno via CREATE OR REPLACE, então a versão antiga é removida antes.
--    Nenhum consumidor do app usa a versão legada (a leitura por owner continua
--    disponível em get_public_store_by_owner).
DROP FUNCTION IF EXISTS public.get_public_store(text);

CREATE OR REPLACE FUNCTION public.get_public_store(p_slug text)
RETURNS TABLE (
  id uuid,
  name text,
  slug text,
  config jsonb,
  created_at timestamptz
)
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
    s.config,
    s.created_at
  FROM public.stores s
  WHERE lower(s.slug) = lower(trim(p_slug))
    AND s.is_public = true
  LIMIT 1;
END;
$$;

GRANT EXECUTE ON FUNCTION public.get_public_store(text) TO anon, authenticated, service_role;

-- 5. Backfill de usuários existentes para criar sua loja com slug e seed inicial
DO $$
DECLARE
  r RECORD;
  base_slug text;
  final_slug text;
  counter int;
  initial_config jsonb;
BEGIN
  -- Configuração seed padrão de exemplo (único local permitido para preservar dados de lojas existentes)
  initial_config := '{
    "storeName": "Minha Assistência Técnica",
    "tagline": "A gente conserta!",
    "address": "Rua Exemplo, 123",
    "referencePoint": "Próximo ao centro",
    "neighborhoods": "Centro",
    "cityState": "São Paulo - SP",
    "fullAddress": "Rua Exemplo, 123 - Centro, São Paulo - SP",
    "phone": "(11) 99999-9999",
    "whatsapp": "5511999999999",
    "email": "contato@exemplo.com",
    "googleMapsUrl": "",
    "googleMapsEmbedUrl": "",
    "googleReviewsUrl": "",
    "instagram": "",
    "instagramHandle": "",
    "openingHours": "Segunda a Sexta: 09:00 às 18:00 | Sábado: 09:00 às 14:00",
    "warrantyText": "90 dias de garantia por escrito em peças e serviços",
    "offersDelivery": true,
    "photos": [
      "https://images.unsplash.com/photo-1581092160607-ee22621dd758?q=80&w=800&auto=format&fit=crop",
      "https://images.unsplash.com/photo-1597733336794-12d05021d510?q=80&w=800&auto=format&fit=crop",
      "https://images.unsplash.com/photo-1511707171634-5f897ff02aa9?q=80&w=800&auto=format&fit=crop"
    ],
    "faqs": [
      {
        "question": "Quais produtos e serviços a assistência atende?",
        "answer": "Consertamos celulares (iPhone e Android), notebooks, PCs, impressoras e realizamos xerox. Também vendemos acessórios, películas e seminovos revisados."
      },
      {
        "question": "O orçamento tem algum custo?",
        "answer": "Não! O orçamento é 100% gratuito e sem compromisso. Você só paga se aprovar o conserto."
      },
      {
        "question": "Qual o prazo de garantia dos serviços?",
        "answer": "Oferecemos 90 dias de garantia por escrito em todas as peças trocadas e serviços realizados."
      },
      {
        "question": "Preciso agendar para levar meu aparelho?",
        "answer": "Não é necessário agendar. Basta vir à nossa loja física em horário comercial."
      },
      {
        "question": "Quais são as formas de pagamento aceitas?",
        "answer": "Aceitamos PIX, dinheiro, cartões de débito e cartões de crédito com opções de parcelamento."
      }
    ],
    "testimonials": [
      {
        "id": "1",
        "name": "Carlos Eduardo S.",
        "stars": 5,
        "text": "Atendimento nota 10! Troquei a tela do meu celular em menos de 1 hora. Preço justo e garantia por escrito.",
        "date": "Há 1 semana"
      },
      {
        "id": "2",
        "name": "Mariana Souza",
        "stars": 5,
        "text": "Fica num lugar super fácil de achar. Arrumaram o conector de carga do meu celular no mesmo dia!",
        "date": "Há 2 semanas"
      },
      {
        "id": "3",
        "name": "Roberto Lima",
        "stars": 5,
        "text": "Comprei um aparelho seminovo com garantia. Aparelho impecável, bateria excelente e preço muito bom.",
        "date": "Há 1 mês"
      }
    ],
    "differentials": [
      {
        "id": 1,
        "title": "Conserto Rastreado",
        "text": "Acompanhe o status do seu conserto em tempo real pelo link exclusivo da sua Ordem de Serviço.",
        "icon": "track_changes"
      },
      {
        "id": 2,
        "title": "Cashback em Serviços",
        "text": "Ganhe bônus de cashback a cada serviço ou compra para utilizar no seu próximo atendimento.",
        "icon": "savings"
      },
      {
        "id": 3,
        "title": "Fácil Acesso",
        "text": "Loja física equipada e bem localizada para receber você com rapidez e conforto.",
        "icon": "storefront"
      },
      {
        "id": 4,
        "title": "Garantia por Escrito",
        "text": "90 dias de garantia por escrito em peças e mão de obra com total transparência.",
        "icon": "verified_user"
      }
    ],
    "services": [
      {
        "id": "celulares",
        "title": "Celulares (iPhone e Android)",
        "description": "Troca de tela, bateria, conector de carga, reparo em placa, câmeras e desoxidação.",
        "icon": "smartphone",
        "defaultMessage": "Olá! Gostaria de um orçamento para conserto de celular."
      },
      {
        "id": "notebooks-pcs",
        "title": "Notebooks e PCs",
        "description": "Formatação, limpeza, troca de tela, SSD, teclado, bateria e reparos na placa mãe.",
        "icon": "laptop_mac",
        "defaultMessage": "Olá! Preciso de orçamento para manutenção em notebook/PC."
      },
      {
        "id": "impressoras-xerox",
        "title": "Impressoras e Xerox",
        "description": "Manutenção de impressoras, desentupimento de cabeçote, recarga e cópias xerox no local.",
        "icon": "print",
        "defaultMessage": "Olá! Gostaria de informações sobre manutenção de impressora / serviço de xerox."
      },
      {
        "id": "acessorios",
        "title": "Acessórios e Películas",
        "description": "Fones de ouvido, carregadores rápidos, cabos reforçados, capinhas de proteção e aplicação de películas.",
        "icon": "headphones",
        "defaultMessage": "Olá! Gostaria de saber sobre acessórios (capinhas, películas, carregadores, fones)."
      }
    ]
  }'::jsonb;

  -- Para cada usuário no profiles sem loja correspondente
  FOR r IN 
    SELECT p.user_id, p.store_name, p.store_slug 
    FROM public.profiles p
    LEFT JOIN public.stores s ON s.owner_id = p.user_id
    WHERE s.id IS NULL AND p.user_id IS NOT NULL
  LOOP
    -- Determina o slug base
    base_slug := lower(regexp_replace(
      coalesce(nullif(trim(r.store_slug), ''), nullif(trim(r.store_name), ''), ''),
      '[^a-z0-9]+', '-', 'g'
    ));
    base_slug := trim(both '-' from base_slug);
    IF length(base_slug) < 3 THEN
      base_slug := 'assistencia-' || substr(r.user_id::text, 1, 6);
    END IF;
    IF length(base_slug) > 35 THEN
      base_slug := substr(base_slug, 1, 35);
    END IF;

    final_slug := base_slug;
    counter := 1;
    WHILE EXISTS (SELECT 1 FROM public.stores WHERE slug = final_slug) LOOP
      counter := counter + 1;
      final_slug := base_slug || '-' || counter;
    END LOOP;

    INSERT INTO public.stores (owner_id, slug, name, config, is_public)
    VALUES (
      r.user_id,
      final_slug,
      coalesce(nullif(trim(r.store_name), ''), 'Minha Assistência'),
      -- Seed inicial com o conteúdo herdado do antigo siteConfig.
      -- ownerUserId é necessário para a vitrine pública (showcase_items.user_id).
      jsonb_set(initial_config, '{ownerUserId}', to_jsonb(r.user_id::text)),
      true
    )
    ON CONFLICT (owner_id) DO NOTHING;
  END LOOP;
END $$;

-- 6. Correção de dados: garante ownerUserId dentro do config (necessário para a
--    vitrine pública da loja, que consulta showcase_items.user_id). Idempotente.
UPDATE public.stores s
SET config = jsonb_set(s.config, '{ownerUserId}', to_jsonb(s.owner_id::text))
WHERE NOT (s.config ? 'ownerUserId');

NOTIFY pgrst, 'reload schema';
