use serde::{Deserialize, Serialize};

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

/// Exigem o fluxo de pagamento (caixa, cashback), que ainda não foi portado.
pub const PAYMENT_STATUSES: [&str; 2] = ["Entregue", "Pago"];

/// Linha da listagem de OS.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsSummary {
    pub id: String,
    pub os_number: Option<i64>,
    pub client_name: String,
    pub device_model: String,
    pub status: String,
    pub total_price: f64,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OsItem {
    pub name: String,
    pub quantity: i32,
    pub unit_price: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsHistory {
    pub status: String,
    pub description: Option<String>,
    pub created_at: String,
}

/// OS completa (tela de detalhe).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OsDetail {
    pub id: String,
    pub os_number: Option<i64>,
    pub status: String,
    pub client_name: String,
    pub client_phone: Option<String>,
    pub device_model: String,
    pub device_imei: Option<String>,
    pub device_color: Option<String>,
    pub defect_reported: Option<String>,
    pub technical_report: Option<String>,
    pub accessories: Option<String>,
    pub total_price: f64,
    pub created_at: String,
    #[serde(default)]
    pub items: Vec<OsItem>,
    #[serde(default)]
    pub history: Vec<OsHistory>,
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
}

impl NewOs {
    pub fn items_total(&self) -> f64 {
        self.items.iter().map(|i| i.unit_price * i.quantity as f64).sum()
    }

    pub fn total_price(&self) -> f64 {
        if self.items.is_empty() { self.manual_price } else { self.items_total() }
    }

    /// Validação no servidor (fronteira de confiança): nunca confiar no cliente.
    pub fn validate(&self) -> Result<(), String> {
        let req = |v: &str, campo: &str, max: usize| {
            let v = v.trim();
            if v.is_empty() {
                Err(format!("Preencha {campo}."))
            } else if v.chars().count() > max {
                Err(format!("{campo} muito longo."))
            } else {
                Ok(())
            }
        };
        let opt = |v: &str, campo: &str, max: usize| {
            if v.chars().count() > max { Err(format!("{campo} muito longo.")) } else { Ok(()) }
        };
        req(&self.client_name, "o nome do cliente", 200)?;
        req(&self.device_model, "o modelo do aparelho", 200)?;
        req(&self.defect_reported, "o defeito relatado", 2000)?;
        opt(&self.client_phone, "Telefone", 40)?;
        opt(&self.device_imei, "IMEI", 40)?;
        opt(&self.device_color, "Cor", 60)?;
        opt(&self.accessories, "Acessórios", 500)?;
        if self.items.len() > 100 {
            return Err("Itens demais.".into());
        }
        for i in &self.items {
            req(&i.name, "o nome do item", 200)?;
            if !(1..=10_000).contains(&i.quantity) {
                return Err("Quantidade inválida.".into());
            }
            if !money_ok(i.unit_price) {
                return Err("Preço inválido.".into());
            }
        }
        if !money_ok(self.manual_price) {
            return Err("Valor inválido.".into());
        }
        Ok(())
    }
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
        os.items.push(OsItem { name: "Tela".into(), quantity: 2, unit_price: 100.0 });
        assert_eq!(os.total_price(), 200.0);
        os.items[0].unit_price = f64::NAN;
        assert!(os.validate().is_err());
        os.items[0].unit_price = 1.0;
        os.client_name = "  ".into();
        assert!(os.validate().is_err());
    }
}
