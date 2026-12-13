use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Status da OS, com os mesmos textos gravados no banco (enum OSStatus do app TS).
pub const STATUSES: [&str; 8] = [
    "Pendente",
    "Em Análise",
    "Orçado",
    "Aguardando Peça",
    "Concluído",
    "Entregue",
    "Pago",
    "Reprovado",
];

/// Abas da lista de OS (como no app TypeScript): id, rótulo e status de cada etapa.
pub const STAGES: [(&str, &str, &[&str]); 4] = [
    ("ABERTAS", "Abertas", &["Pendente", "Em Análise", "Orçado"]),
    ("PECA", "Aguardando peça", &["Aguardando Peça"]),
    ("PRONTAS", "Prontas", &["Concluído"]),
    ("FINALIZADAS", "Finalizadas", &["Entregue", "Pago", "Reprovado"]),
];

/// Ícone do aparelho pelo modelo.
pub fn device_icon(model: &str) -> &'static str {
    let m = model.to_lowercase();
    if m.contains("iphone") || m.contains("apple") { "phone_iphone" }
    else if m.contains("ipad") || m.contains("tablet") || m.contains("tab") { "tablet_android" }
    else if m.contains("watch") { "watch" }
    else if m.contains("macbook") || m.contains("laptop") { "laptop_mac" }
    else { "smartphone" }
}

/// Exigem o fluxo de pagamento (caixa, cashback), que ainda não foi portado.
pub const PAYMENT_STATUSES: [&str; 2] = ["Entregue", "Pago"];

/// Linha da listagem de OS.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OsSummary {
    pub id: String,
    pub os_number: Option<i64>,
    pub client_name: String,
    pub device_model: String,
    pub status: String,
    pub total_price: f64,
    pub created_at: String,
    #[serde(default)]
    pub photos: Option<Vec<String>>,
    #[serde(default)]
    pub approved_by_client: Option<bool>,
    #[serde(default)]
    pub service_order_items: Vec<ItemFlag>,
    #[serde(default)]
    pub technician: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ItemFlag {
    pub on_order: Option<bool>,
    pub procurement_status: Option<String>,
}

impl OsSummary {
    /// Peça de encomenda ainda não recebida (mesma regra do card do TS).
    pub fn pending_parts(&self) -> bool {
        self.service_order_items.iter().any(|i| i.on_order == Some(true) || i.procurement_status.as_deref().is_some_and(|s| s != "Recebido"))
    }
}

/// Item da OS. Os campos opcionais vêm do banco e voltam intactos ao salvar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OsItem {
    pub name: String,
    pub quantity: i32,
    pub unit_price: f64,
    #[serde(default)]
    pub product_id: Option<String>,
    #[serde(default)]
    pub cost: Option<f64>,
    #[serde(default)]
    pub labor: Option<f64>,
    #[serde(default)]
    pub margin: Option<f64>,
    #[serde(default)]
    pub on_order: Option<bool>,
    #[serde(default)]
    pub procurement_status: Option<String>,
}

pub const PROCUREMENT: [&str; 3] = ["Aguardando Compra", "Comprado", "Recebido"];

/// Itens do checklist de entrada (chave no banco, rótulo).
pub const CHECKLIST: [(&str, &str); 6] = [
    ("display", "Tela / Display"),
    ("battery", "Bateria"),
    ("buttons", "Botões"),
    ("audio", "Áudio / Microfone"),
    ("camera", "Câmeras"),
    ("charging", "Conector Carga"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsHistory {
    pub status: String,
    pub description: Option<String>,
    pub created_at: String,
}

/// Campos editáveis da OS (whitelist da RPC apply_os_status_transition).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OsFields {
    pub client_name: String,
    pub client_phone: Option<String>,
    pub client_document: Option<String>,
    pub client_address: Option<String>,
    pub device_model: String,
    pub device_imei: Option<String>,
    pub device_color: Option<String>,
    pub serial_number: Option<String>,
    pub accessories: Option<String>,
    pub defect_reported: Option<String>,
    pub technical_report: Option<String>,
    pub unlock_type: Option<String>,
    pub unlock_pattern: Option<String>,
    #[serde(default)]
    pub checklist: Option<BTreeMap<String, Option<bool>>>,
    pub warranty: Option<String>,
    pub technician: Option<String>,
    pub estimated_time: Option<String>,
    pub public_notes: Option<String>,
    #[serde(default)]
    pub photos: Option<Vec<String>>,
    pub total_price: f64,
    #[serde(default)]
    pub items: Vec<OsItem>,
}

/// OS completa (tela de detalhe e edição).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OsDetail {
    pub id: String,
    pub os_number: Option<i64>,
    pub status: String,
    pub approved_by_client: Option<bool>,
    pub created_at: String,
    #[serde(default)]
    pub public_token: Option<String>,
    #[serde(flatten)]
    pub fields: OsFields,
    #[serde(default)]
    pub history: Vec<OsHistory>,
}

pub fn items_total(items: &[OsItem]) -> f64 {
    items.iter().map(|i| i.unit_price * i.quantity as f64).sum()
}

impl OsFields {
    /// Com itens o total é a soma deles; sem itens vale o valor digitado (regra do form TS).
    pub fn computed_total(&self) -> f64 {
        // Regra do TS: soma dos itens quando houver; peça a encomendar (preço 0) mantém o valor digitado
        let items = items_total(&self.items);
        if items > 0.0 { items } else { self.total_price }
    }

    /// Validação no servidor (fronteira de confiança).
    pub fn validate(&self) -> Result<(), String> {
        let o = |v: &Option<String>| v.as_deref().unwrap_or("").to_string();
        req_text(&self.client_name, "o nome do cliente", 200)?;
        req_text(&self.device_model, "o modelo do aparelho", 200)?;
        for (v, campo, max) in [
            (o(&self.client_phone), "Telefone", 40),
            (o(&self.client_document), "Documento", 30),
            (o(&self.client_address), "Endereço", 300),
            (o(&self.device_imei), "IMEI", 40),
            (o(&self.device_color), "Cor", 60),
            (o(&self.serial_number), "Nº de série", 60),
            (o(&self.accessories), "Acessórios", 500),
            (o(&self.defect_reported), "Defeito", 2000),
            (o(&self.technical_report), "Laudo", 5000),
            (o(&self.warranty), "Garantia", 200),
            (o(&self.technician), "Técnico", 100),
            (o(&self.estimated_time), "Prazo", 100),
            (o(&self.public_notes), "Observações", 2000),
        ] {
            opt_text(&v, campo, max)?;
        }
        let pattern = o(&self.unlock_pattern);
        match self.unlock_type.as_deref().unwrap_or("none") {
            "none" => {}
            "pin" => opt_text(&pattern, "Senha", 30)?,
            "pattern" if valid_pattern(&pattern) => {}
            "pattern" => return Err("Padrão de desbloqueio inválido.".into()),
            _ => return Err("Tipo de senha inválido.".into()),
        }
        if let Some(c) = &self.checklist {
            if c.len() > 20 || c.keys().any(|k| k.len() > 40) {
                return Err("Checklist inválido.".into());
            }
        }
        if self.photos.as_ref().is_some_and(|p| p.len() > 20) {
            return Err("Fotos demais.".into());
        }
        validate_items(&self.items)?;
        if !money_ok(self.total_price) {
            return Err("Valor inválido.".into());
        }
        Ok(())
    }
}

/// "0,4,8": pontos 0..8 da grade 3x3, sem repetir.
pub fn valid_pattern(p: &str) -> bool {
    if p.is_empty() {
        return true;
    }
    let pts: Vec<_> = p.split(',').map(|x| x.parse::<u8>()).collect();
    pts.len() <= 9
        && pts.iter().all(|x| matches!(x, Ok(0..=8)))
        && pts.iter().enumerate().all(|(i, x)| !pts[..i].contains(x))
}

/// Dados do formulário de nova OS.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NewOs {
    pub client_name: String,
    pub client_phone: String,
    pub device_model: String,
    pub device_imei: String,
    pub device_color: String,
    pub defect_reported: String,
    pub accessories: String,
    pub items: Vec<OsItem>,
    /// Usado só quando não há itens (mesma regra do form TS).
    pub manual_price: f64,
    /// Orçamento rápido: nasce como "Orçado", aguardando aprovação do cliente.
    #[serde(default)]
    pub as_quote: bool,
    /// Prazo, garantia e mensagem do link (orçamento rápido do TS).
    #[serde(default)]
    pub estimated_time: String,
    #[serde(default)]
    pub warranty: String,
    #[serde(default)]
    pub public_notes: String,
    #[serde(default)]
    pub client_document: String,
    #[serde(default)]
    pub client_address: String,
}

impl NewOs {
    pub fn items_total(&self) -> f64 {
        items_total(&self.items)
    }

    pub fn total_price(&self) -> f64 {
        let items = self.items_total();
        if items > 0.0 { items } else { self.manual_price }
    }

    /// Validação no servidor (fronteira de confiança): nunca confiar no cliente.
    pub fn validate(&self) -> Result<(), String> {
        req_text(&self.client_name, "o nome do cliente", 200)?;
        req_text(&self.device_model, "o modelo do aparelho", 200)?;
        req_text(&self.defect_reported, "o defeito relatado", 2000)?;
        opt_text(&self.client_phone, "Telefone", 40)?;
        opt_text(&self.device_imei, "IMEI", 40)?;
        opt_text(&self.device_color, "Cor", 60)?;
        opt_text(&self.accessories, "Acessórios", 500)?;
        opt_text(&self.client_document, "CPF/RG", 30)?;
        opt_text(&self.client_address, "Endereço", 300)?;
        opt_text(&self.estimated_time, "Prazo", 100)?;
        opt_text(&self.warranty, "Garantia", 100)?;
        opt_text(&self.public_notes, "Mensagem", 2000)?;
        validate_items(&self.items)?;
        if !money_ok(self.manual_price) {
            return Err("Valor inválido.".into());
        }
        Ok(())
    }
}

fn req_text(v: &str, campo: &str, max: usize) -> Result<(), String> {
    if v.trim().is_empty() {
        return Err(format!("Preencha {campo}."));
    }
    opt_text(v, campo, max)
}

fn opt_text(v: &str, campo: &str, max: usize) -> Result<(), String> {
    if v.trim().chars().count() > max { Err(format!("{campo} muito longo.")) } else { Ok(()) }
}

fn validate_items(items: &[OsItem]) -> Result<(), String> {
    if items.len() > 100 {
        return Err("Itens demais.".into());
    }
    for i in items {
        req_text(&i.name, "o nome do item", 200)?;
        if !(1..=10_000).contains(&i.quantity) {
            return Err("Quantidade inválida.".into());
        }
        let extras = [i.cost, i.labor, i.margin].into_iter().flatten();
        if !money_ok(i.unit_price) || extras.into_iter().any(|v| !money_ok(v)) {
            return Err("Preço inválido.".into());
        }
        if i.procurement_status.as_deref().is_some_and(|p| !PROCUREMENT.contains(&p)) {
            return Err("Situação de compra inválida.".into());
        }
        if i.product_id.as_deref().is_some_and(|p| p.len() != 36 || !p.chars().all(|c| c.is_ascii_hexdigit() || c == '-')) {
            return Err("Produto inválido.".into());
        }
    }
    Ok(())
}

fn money_ok(v: f64) -> bool {
    v.is_finite() && (0.0..=10_000_000.0).contains(&v)
}

/// Formata em reais: 1234.5 -> "R$ 1.234,50".
pub fn brl(value: f64) -> String {
    let cents = (value.abs() * 100.0).round() as u64;
    let int = (cents / 100).to_string();
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(c);
    }
    let sign = if value < 0.0 && cents > 0 { "-" } else { "" };
    format!("{sign}R$ {grouped},{:02}", cents % 100)
}

/// "2026-12-13T10:39:29.25+00:00" -> "13/12/2026".
pub fn date_br(iso: &str) -> String {
    match (iso.get(0..4), iso.get(5..7), iso.get(8..10)) {
        (Some(y), Some(m), Some(d)) => format!("{d}/{m}/{y}"),
        _ => iso.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formata_brl() {
        assert_eq!(brl(0.0), "R$ 0,00");
        assert_eq!(brl(1234.5), "R$ 1.234,50");
        assert_eq!(brl(1_000_000.0), "R$ 1.000.000,00");
        assert_eq!(brl(-12.345), "-R$ 12,35");
    }

    #[test]
    fn formata_data() {
        assert_eq!(date_br("2026-12-13T10:39:29+00:00"), "13/12/2026");
        assert_eq!(date_br("x"), "x");
    }

    #[test]
    fn total_e_validacao() {
        let mut os = NewOs {
            client_name: "Ana".into(),
            device_model: "Moto G".into(),
            defect_reported: "Tela".into(),
            manual_price: 50.0,
            ..Default::default()
        };
        assert!(os.validate().is_ok());
        assert_eq!(os.total_price(), 50.0);
        os.items.push(OsItem { name: "Tela".into(), quantity: 2, unit_price: 100.0, ..Default::default() });
        assert_eq!(os.total_price(), 200.0);
        // Peça a encomendar: só custo, o valor do cliente continua o digitado
        os.items[0].unit_price = 0.0;
        os.items[0].cost = Some(80.0);
        assert_eq!(os.total_price(), 50.0);
        os.items[0].unit_price = f64::NAN;
        assert!(os.validate().is_err());
        os.items[0].unit_price = 1.0;
        os.client_name = "  ".into();
        assert!(os.validate().is_err());
    }

    #[test]
    fn padrao_e_edicao() {
        assert!(valid_pattern("0,4,8"));
        assert!(valid_pattern(""));
        assert!(!valid_pattern("0,0"));
        assert!(!valid_pattern("9"));
        let mut f = OsFields { client_name: "Ana".into(), device_model: "iPhone".into(), ..Default::default() };
        assert!(f.validate().is_ok());
        f.unlock_type = Some("pattern".into());
        f.unlock_pattern = Some("1,2,x".into());
        assert!(f.validate().is_err());
        f.unlock_pattern = Some("1,2,3".into());
        f.items.push(OsItem { name: "Bateria".into(), quantity: 1, unit_price: 80.0, procurement_status: Some("Outro".into()), ..Default::default() });
        assert!(f.validate().is_err());
        f.items[0].procurement_status = Some("Comprado".into());
        assert!(f.validate().is_ok());
        assert_eq!(f.computed_total(), 80.0);
    }
}

#[cfg(test)]
mod flag_tests {
    use super::*;
    #[test]
    fn peca_pendente() {
        let f = |o: Option<bool>, s: Option<&str>| ItemFlag { on_order: o, procurement_status: s.map(String::from) };
        let os = |items| OsSummary { service_order_items: items, ..Default::default() };
        assert!(!os(vec![]).pending_parts());
        assert!(!os(vec![f(Some(false), Some("Recebido")), f(None, None)]).pending_parts());
        assert!(os(vec![f(Some(true), None)]).pending_parts());
        assert!(os(vec![f(None, Some("Pedido"))]).pending_parts());
    }
}
