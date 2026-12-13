-- FixioOS Índices Compostos para Otimização
-- Copia cada comando para o SQL Editor do Supabase e roda

CREATE INDEX IF NOT EXISTS idx_service_orders_user_created
  ON service_orders (user_id, created_at DESC)
  WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_service_orders_user_status
  ON service_orders (user_id, status, created_at DESC)
  WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_service_orders_public_token
  ON service_orders (public_token)
  WHERE public_token IS NOT NULL AND deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_service_orders_os_number
  ON service_orders (user_id, os_number)
  WHERE os_number IS NOT NULL AND deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_activities_user_read
  ON activities (user_id, read)
  WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_activities_user_date
  ON activities (user_id, created_at DESC)
  WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_activities_user_type
  ON activities (user_id, type, created_at DESC)
  WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_service_order_items_os
  ON service_order_items (os_id, user_id, created_at)
  WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_service_order_history_os
  ON service_order_history (os_id, user_id, created_at DESC)
  WHERE deleted_at IS NULL;
