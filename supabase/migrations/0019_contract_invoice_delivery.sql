-- ======================================================================================
-- 0019 — CONTRATOS: nota fiscal e entrega
--
--   Na intermediação o aparelho ainda não existe quando o contrato é assinado: IMEI e
--   número de série só chegam com a nota fiscal. O contrato passa a registrar
--   assinatura → pagamento → nota fiscal (IMEI/série/NF) → entrega.
--
--   device_condition: o formulário oferece 'seminovo_garantido', que o CHECK original
--   recusava (salvar um contrato de seminovo falhava).
-- ======================================================================================

ALTER TABLE public.contracts ADD COLUMN IF NOT EXISTS invoice_number text;
ALTER TABLE public.contracts ADD COLUMN IF NOT EXISTS invoice_date date;
ALTER TABLE public.contracts ADD COLUMN IF NOT EXISTS invoice_key text;
ALTER TABLE public.contracts ADD COLUMN IF NOT EXISTS invoice_url text;
ALTER TABLE public.contracts ADD COLUMN IF NOT EXISTS delivered_at timestamptz;
ALTER TABLE public.contracts ADD COLUMN IF NOT EXISTS delivered_to text;
ALTER TABLE public.contracts ADD COLUMN IF NOT EXISTS delivery_notes text;

ALTER TABLE public.contracts DROP CONSTRAINT IF EXISTS contracts_device_condition_check;
ALTER TABLE public.contracts ADD CONSTRAINT contracts_device_condition_check
  CHECK (device_condition IN ('novo_lacrado', 'seminovo_garantido', 'seminovo_grade_a', 'seminovo_grade_b', 'usado'));

NOTIFY pgrst, 'reload schema';
