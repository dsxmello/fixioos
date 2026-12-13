-- ====================================================================================
-- FIXIO OS - Migration: 0005_reminders.sql
-- Sistema unificado de avisos (reminders): regras automáticas calculadas NO BANCO
-- (função agendada a cada 30 min), lembretes manuais, resolução automática quando a
-- condição deixa de ser verdadeira e limpeza de retenção (30 dias).
--
-- Idempotente: pode rodar quantas vezes quiser.
-- ====================================================================================

-- ------------------------------------------------------------------------------------
-- 1. TABELA reminders
-- ------------------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.reminders (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
  kind text NOT NULL,              -- 'manual' | 'os_stalled' | 'os_ready_not_picked' | 'part_late' |
                                   -- 'quote_no_reply' | 'cash_open_yesterday' | 'warranty_ending' | 'custom'
  severity text NOT NULL DEFAULT 'info' CHECK (severity IN ('info','warning','urgent')),
  title text NOT NULL,
  body text,
  os_id uuid REFERENCES public.service_orders(id) ON DELETE CASCADE,
  due_at timestamptz NOT NULL,
  status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','done','snoozed','dismissed')),
  snoozed_until timestamptz,
  dedupe_key text,                 -- evita criar o mesmo aviso automático duas vezes
  pushed_at timestamptz,           -- marca quando o push foi enviado (dispatch servidor)
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (user_id, dedupe_key)
);

CREATE INDEX IF NOT EXISTS idx_reminders_user_status_due ON public.reminders(user_id, status, due_at);
CREATE INDEX IF NOT EXISTS idx_reminders_os_id ON public.reminders(os_id);

ALTER TABLE public.reminders ENABLE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS "Reminders: owner select" ON public.reminders;
DROP POLICY IF EXISTS "Reminders: owner insert" ON public.reminders;
DROP POLICY IF EXISTS "Reminders: owner update" ON public.reminders;
DROP POLICY IF EXISTS "Reminders: owner delete" ON public.reminders;

CREATE POLICY "Reminders: owner select" ON public.reminders FOR SELECT TO authenticated USING ((SELECT auth.uid()) = user_id);
CREATE POLICY "Reminders: owner insert" ON public.reminders FOR INSERT TO authenticated WITH CHECK ((SELECT auth.uid()) = user_id);
CREATE POLICY "Reminders: owner update" ON public.reminders FOR UPDATE TO authenticated USING ((SELECT auth.uid()) = user_id) WITH CHECK ((SELECT auth.uid()) = user_id);
CREATE POLICY "Reminders: owner delete" ON public.reminders FOR DELETE TO authenticated USING ((SELECT auth.uid()) = user_id);

-- ------------------------------------------------------------------------------------
-- 2. CONFIGURAÇÃO POR USUÁRIO (stores.config.alerts) — limites configuráveis
-- ------------------------------------------------------------------------------------
-- Lê um limite numérico de stores.config->'alerts'->p_key; fallback p_default.
CREATE OR REPLACE FUNCTION public.reminders_cfg(p_user uuid, p_key text, p_default numeric)
RETURNS numeric
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT COALESCE(
    NULLIF(
      (SELECT (config->'alerts'->>p_key)
       FROM public.stores
       WHERE owner_id = p_user
       ORDER BY created_at DESC
       LIMIT 1),
      '')::numeric,
    p_default
  );
$$;

-- ------------------------------------------------------------------------------------
-- 3. RESOLUÇÃO AUTOMÁTICA (aviso "some sozinho" quando a condição deixa de valer)
--    Deleta avisos automáticos PENDENTES/SNOOZED cuja condição não é mais verdadeira
--    (deletar permite que a regra re-dispare se a condição voltar; avisos concluídos/
--    dispensados pelo usuário permanecem como bloqueio silencioso do dedupe).
-- ------------------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.resolve_stale_reminders(p_os_id uuid DEFAULT NULL)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
  -- os_stalled: OS não está mais em Pendente/Em Análise
  DELETE FROM public.reminders r
  WHERE r.kind = 'os_stalled' AND r.status IN ('pending','snoozed')
    AND (p_os_id IS NULL OR r.os_id = p_os_id)
    AND NOT EXISTS (
      SELECT 1 FROM public.service_orders o
      WHERE o.id = r.os_id AND o.status IN ('Pendente','Em Análise')
    );

  -- os_ready_not_picked: OS não está mais Concluída (foi entregue/reprovada/reaberta)
  DELETE FROM public.reminders r
  WHERE r.kind = 'os_ready_not_picked' AND r.status IN ('pending','snoozed')
    AND (p_os_id IS NULL OR r.os_id = p_os_id)
    AND NOT EXISTS (
      SELECT 1 FROM public.service_orders o
      WHERE o.id = r.os_id AND o.status = 'Concluído'
    );

  -- part_late: saiu de Aguardando Peça ou não há mais item "Comprado" pendente de recebimento
  DELETE FROM public.reminders r
  WHERE r.kind = 'part_late' AND r.status IN ('pending','snoozed')
    AND (p_os_id IS NULL OR r.os_id = p_os_id)
    AND NOT EXISTS (
      SELECT 1 FROM public.service_orders o
      JOIN public.service_order_items i ON i.os_id = o.id
      WHERE o.id = r.os_id
        AND o.status = 'Aguardando Peça'
        AND i.procurement_status = 'Comprado'
    );

  -- quote_no_reply: saiu de Orçado ou foi aprovada
  DELETE FROM public.reminders r
  WHERE r.kind = 'quote_no_reply' AND r.status IN ('pending','snoozed')
    AND (p_os_id IS NULL OR r.os_id = p_os_id)
    AND NOT EXISTS (
      SELECT 1 FROM public.service_orders o
      WHERE o.id = r.os_id AND o.status = 'Orçado' AND COALESCE(o.approved_by_client, false) = false
    );

  -- warranty_ending: OS não está mais Entregue/Pago
  DELETE FROM public.reminders r
  WHERE r.kind = 'warranty_ending' AND r.status IN ('pending','snoozed')
    AND (p_os_id IS NULL OR r.os_id = p_os_id)
    AND NOT EXISTS (
      SELECT 1 FROM public.service_orders o
      WHERE o.id = r.os_id AND o.status IN ('Entregue','Pago')
    );

  -- cash_open_yesterday: caixa foi fechado
  DELETE FROM public.reminders r
  WHERE r.kind = 'cash_open_yesterday' AND r.status IN ('pending','snoozed')
    AND NOT EXISTS (
      SELECT 1 FROM public.cash_flows f
      WHERE f.id::text = split_part(coalesce(r.dedupe_key, ''), ':', 2)
        AND f.status = 'OPEN'
    );
END;
$$;

-- Chamado pelo osTransitions (Fase 3) a cada mudança de status: resolve na hora
-- os avisos daquela OS que deixaram de fazer sentido. Escopo: dono autenticado.
CREATE OR REPLACE FUNCTION public.resolve_reminders_for_os(p_os_id uuid, p_new_status text)
RETURNS void
LANGUAGE plpgsql
SECURITY INVOKER
SET search_path = public, pg_temp
AS $$
BEGIN
  -- Escopo de segurança: só resolve avisos do próprio usuário
  DELETE FROM public.reminders
  WHERE os_id = p_os_id
    AND user_id = auth.uid()
    AND status IN ('pending','snoozed')
    AND dedupe_key IS NOT NULL
    AND (
      -- Status final/entregue: nenhuma regra automática da OS sobrevive (exceto garantia)
      (p_new_status IN ('Entregue','Pago') AND kind IN ('os_stalled','os_ready_not_picked','part_late','quote_no_reply')) OR
      -- Concluída: pronta, mas ainda não entregue (os_ready continua vivo)
      (p_new_status = 'Concluído' AND kind IN ('os_stalled','part_late','quote_no_reply')) OR
      -- Voltou ao trabalho ativo
      (p_new_status IN ('Pendente','Em Análise') AND kind IN ('os_ready_not_picked','part_late','quote_no_reply')) OR
      -- Aguardando peça / orçada / reprovada
      (p_new_status = 'Aguardando Peça' AND kind IN ('os_stalled','os_ready_not_picked','quote_no_reply')) OR
      (p_new_status = 'Orçado' AND kind IN ('os_stalled','os_ready_not_picked','part_late')) OR
      (p_new_status = 'Reprovado' AND kind IN ('os_stalled','os_ready_not_picked','part_late','quote_no_reply'))
    );
END;
$$;

-- ------------------------------------------------------------------------------------
-- 4. REGRAS AUTOMÁTICAS — generate_reminders() (roda no banco, a cada 30 min)
-- ------------------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.generate_reminders()
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_created integer := 0;
  v_before integer;
BEGIN
  -- 1) Some sozinho: resolve avisos cuja condição deixou de ser verdadeira
  PERFORM public.resolve_stale_reminders(NULL);

  -- 2) os_stalled: OS em Pendente/Em Análise há mais de X dias (padrão 3) -> warning
  SELECT count(*) INTO v_before FROM public.reminders WHERE kind = 'os_stalled';
  INSERT INTO public.reminders (user_id, kind, severity, title, body, os_id, due_at, dedupe_key)
  SELECT
    o.user_id,
    'os_stalled',
    'warning',
    'OS parada em "' || o.status || '"',
    'OS #' || COALESCE(o.os_number::text, right(o.id::text, 4)) || ' de ' || o.client_name ||
      ' (' || o.device_model || ') está sem movimento desde ' || to_char(o.created_at, 'DD/MM'),
    o.id,
    o.created_at + (public.reminders_cfg(o.user_id, 'os_stalled_days', 3) * interval '1 day'),
    'os_stalled:' || o.id
  FROM public.service_orders o
  WHERE o.status IN ('Pendente','Em Análise')
    AND o.created_at + (public.reminders_cfg(o.user_id, 'os_stalled_days', 3) * interval '1 day') < now()
  ON CONFLICT (user_id, dedupe_key) DO NOTHING;
  v_created := v_created + (SELECT count(*) FROM public.reminders WHERE kind = 'os_stalled') - v_before;

  -- 3) os_ready_not_picked: Concluída e não entregue há mais de X dias (padrão 2) -> urgent
  SELECT count(*) INTO v_before FROM public.reminders WHERE kind = 'os_ready_not_picked';
  INSERT INTO public.reminders (user_id, kind, severity, title, body, os_id, due_at, dedupe_key)
  SELECT
    o.user_id,
    'os_ready_not_picked',
    'urgent',
    'Aparelho pronto para retirada',
    'OS #' || COALESCE(o.os_number::text, right(o.id::text, 4)) || ' de ' || o.client_name ||
      ' (' || o.device_model || ') está pronta há dias e o cliente não ve buscar.',
    o.id,
    o.updated_at + (public.reminders_cfg(o.user_id, 'os_ready_days', 2) * interval '1 day'),
    'os_ready:' || o.id
  FROM public.service_orders o
  WHERE o.status = 'Concluído'
    AND o.updated_at + (public.reminders_cfg(o.user_id, 'os_ready_days', 2) * interval '1 day') < now()
  ON CONFLICT (user_id, dedupe_key) DO NOTHING;
  v_created := v_created + (SELECT count(*) FROM public.reminders WHERE kind = 'os_ready_not_picked') - v_before;

  -- 4) part_late: Aguardando Peça com item "Comprado" sem recebimento após X dias -> warning
  SELECT count(*) INTO v_before FROM public.reminders WHERE kind = 'part_late';
  INSERT INTO public.reminders (user_id, kind, severity, title, body, os_id, due_at, dedupe_key)
  SELECT DISTINCT ON (o.id)
    o.user_id,
    'part_late',
    'warning',
    'Peça comprada não chegou',
    'A OS #' || COALESCE(o.os_number::text, right(o.id::text, 4)) || ' (' || o.device_model ||
      ') segue em Aguardando Peça com item comprado que não foi recebido.',
    o.id,
    o.updated_at + (public.reminders_cfg(o.user_id, 'part_late_days', 2) * interval '1 day'),
    'part_late:' || o.id
  FROM public.service_orders o
  JOIN public.service_order_items i ON i.os_id = o.id
  WHERE o.status = 'Aguardando Peça'
    AND i.procurement_status = 'Comprado'
    AND o.updated_at + (public.reminders_cfg(o.user_id, 'part_late_days', 2) * interval '1 day') < now()
  ON CONFLICT (user_id, dedupe_key) DO NOTHING;
  v_created := v_created + (SELECT count(*) FROM public.reminders WHERE kind = 'part_late') - v_before;

  -- 5) quote_no_reply: Orçada sem resposta do cliente há X dias (padrão 2) -> info
  SELECT count(*) INTO v_before FROM public.reminders WHERE kind = 'quote_no_reply';
  INSERT INTO public.reminders (user_id, kind, severity, title, body, os_id, due_at, dedupe_key)
  SELECT
    o.user_id,
    'quote_no_reply',
    'info',
    'Orçamento sem resposta',
    'A OS #' || COALESCE(o.os_number::text, right(o.id::text, 4)) || ' de ' || o.client_name ||
      ' está orçada (R$ ' || COALESCE(o.total_price, 0)::text || ') e o cliente não respondeu.',
    o.id,
    o.updated_at + (public.reminders_cfg(o.user_id, 'quote_no_reply_days', 2) * interval '1 day'),
    'quote:' || o.id
  FROM public.service_orders o
  WHERE o.status = 'Orçado'
    AND COALESCE(o.approved_by_client, false) = false
    AND o.updated_at + (public.reminders_cfg(o.user_id, 'quote_no_reply_days', 2) * interval '1 day') < now()
  ON CONFLICT (user_id, dedupe_key) DO NOTHING;
  v_created := v_created + (SELECT count(*) FROM public.reminders WHERE kind = 'quote_no_reply') - v_before;

  -- 6) cash_open_yesterday: caixa de ontem (ou antes) ainda aberto -> urgent
  SELECT count(*) INTO v_before FROM public.reminders WHERE kind = 'cash_open_yesterday';
  INSERT INTO public.reminders (user_id, kind, severity, title, body, due_at, dedupe_key)
  SELECT
    f.user_id,
    'cash_open_yesterday',
    'urgent',
    'Caixa de ontem ainda aberto',
    'O caixa aberto em ' || to_char(f.date, 'DD/MM HH24:mi') || ' não foi fechado. Feche para manter o financeiro em dia.',
    f.date + interval '1 day',
    'cash_open:' || f.id
  FROM public.cash_flows f
  WHERE f.status = 'OPEN'
    AND f.date < now()::date
  ON CONFLICT (user_id, dedupe_key) DO NOTHING;
  v_created := v_created + (SELECT count(*) FROM public.reminders WHERE kind = 'cash_open_yesterday') - v_before;

  -- 7) warranty_ending: garantia vence nos próximos 7 dias (oferecer película/limpeza) -> info
  SELECT count(*) INTO v_before FROM public.reminders WHERE kind = 'warranty_ending';
  INSERT INTO public.reminders (user_id, kind, severity, title, body, os_id, due_at, dedupe_key)
  SELECT
    o.user_id,
    'warranty_ending',
    'info',
    'Garantia vencendo esta semana',
    'A garantia da OS #' || COALESCE(o.os_number::text, right(o.id::text, 4)) || ' de ' || o.client_name ||
      ' (' || o.device_model || ') vence em ' || to_char(o.updated_at + (public.reminders_cfg(o.user_id, 'warranty_days_default', 90) * interval '1 day'), 'DD/MM') ||
      '. Bom momento para ofertar película ou limpeza.',
    o.id,
    now(),
    'warranty:' || o.id
  FROM public.service_orders o
  WHERE o.status IN ('Entregue','Pago')
    AND (o.updated_at + (public.reminders_cfg(o.user_id, 'warranty_days_default', 90) * interval '1 day'))
        BETWEEN now() AND now() + (public.reminders_cfg(o.user_id, 'warranty_window_days', 7) * interval '1 day')
  ON CONFLICT (user_id, dedupe_key) DO NOTHING;
  v_created := v_created + (SELECT count(*) FROM public.reminders WHERE kind = 'warranty_ending') - v_before;

  RETURN v_created;
END;
$$;

-- ------------------------------------------------------------------------------------
-- 5. DISPATCH DE PUSH (servidor) — fila de avisos acionáveis ainda não enviados
-- ------------------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.get_reminders_for_push()
RETURNS TABLE (id uuid, user_id uuid, kind text, severity text, title text, body text, os_id uuid, due_at timestamptz)
LANGUAGE sql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  SELECT id, user_id, kind, severity, title, body, os_id, due_at
  FROM public.reminders
  WHERE status = 'pending'
    AND pushed_at IS NULL
    AND due_at <= now()
    AND (severity = 'urgent' OR kind IN ('manual','custom'))
  ORDER BY due_at ASC
  LIMIT 200;
$$;

CREATE OR REPLACE FUNCTION public.mark_reminders_pushed(p_ids uuid[])
RETURNS void
LANGUAGE sql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  UPDATE public.reminders
  SET pushed_at = now(), updated_at = now()
  WHERE id = ANY (p_ids);
$$;

-- ------------------------------------------------------------------------------------
-- 6. RETENÇÃO — job diário: apaga avisos concluídos/dispensados > 30 dias
--    e activities lidas > 30 dias
-- ------------------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION public.purge_old_reminders()
RETURNS void
LANGUAGE sql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
  DELETE FROM public.reminders
  WHERE status IN ('done','dismissed')
    AND updated_at < now() - interval '30 days';

  DELETE FROM public.activities
  WHERE read = true
    AND date < now() - interval '30 days';
$$;

-- ------------------------------------------------------------------------------------
-- 7. AGENDAMENTO (pg_cron, quando disponível no projeto Supabase)
--    Alternativa equivalente: netlify/functions/remindersCron.ts (schedule */30 min),
--    que chama generate_reminders via service role e faz o dispatch de push.
-- ------------------------------------------------------------------------------------
DO $$
BEGIN
  BEGIN
    CREATE EXTENSION IF NOT EXISTS pg_cron;
  EXCEPTION WHEN OTHERS THEN
    RAISE NOTICE 'pg_cron indisponível neste projeto; use a função agendada do Netlify (remindersCron.ts).';
    RETURN;
  END;

  BEGIN
    PERFORM cron.unschedule('fixio-generate-reminders');
  EXCEPTION WHEN OTHERS THEN NULL;
  END;
  PERFORM cron.schedule('fixio-generate-reminders', '*/30 * * * *', 'SELECT public.generate_reminders();');

  BEGIN
    PERFORM cron.unschedule('fixio-purge-reminders');
  EXCEPTION WHEN OTHERS THEN NULL;
  END;
  PERFORM cron.schedule('fixio-purge-reminders', '0 3 * * *', 'SELECT public.purge_old_reminders();');
END;
$$;

-- ------------------------------------------------------------------------------------
-- 8. PERMISSÕES
-- ------------------------------------------------------------------------------------
REVOKE EXECUTE ON FUNCTION public.generate_reminders() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.generate_reminders() TO service_role;

REVOKE EXECUTE ON FUNCTION public.get_reminders_for_push() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.get_reminders_for_push() TO service_role;

REVOKE EXECUTE ON FUNCTION public.mark_reminders_pushed(uuid[]) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.mark_reminders_pushed(uuid[]) TO service_role;

REVOKE EXECUTE ON FUNCTION public.purge_old_reminders() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.purge_old_reminders() TO service_role;

-- Chamada do app (osTransitions) — dono via RLS
GRANT EXECUTE ON FUNCTION public.resolve_reminders_for_os(uuid, text) TO authenticated;
GRANT EXECUTE ON FUNCTION public.reminders_cfg(uuid, text, numeric) TO service_role;

NOTIFY pgrst, 'reload schema';
