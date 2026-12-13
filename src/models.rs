use serde::{Deserialize, Serialize};

/// Subconjunto de `service_orders` usado na listagem (mesmas colunas do app TS).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServiceOrder {
    pub id: String,
    pub os_number: Option<i64>,
    pub client_name: String,
    pub device_model: String,
    pub status: String,
    pub total_price: f64,
    pub created_at: String,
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

#[cfg(test)]
mod tests {
    use super::brl;

    #[test]
    fn formata_brl() {
        assert_eq!(brl(0.0), "R$ 0,00");
        assert_eq!(brl(1234.5), "R$ 1.234,50");
        assert_eq!(brl(1_000_000.0), "R$ 1.000.000,00");
        assert_eq!(brl(-12.345), "-R$ 12,35");
    }
}
