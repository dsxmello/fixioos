//! Regras de recebimento e caixa (port de utils/payments.ts, cardFees.ts, cashback.ts
//! e da função SQL cash_flow_method_total). Puras e testadas: o servidor recalcula tudo,
//! o cliente usa as mesmas funções só para mostrar valores.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Formas aceitas pelo banco (transactions_payment_method_check), com rótulo.
pub const METHODS: [(&str, &str); 4] = [("pix", "Pix"), ("cash", "Dinheiro"), ("debit", "Débito"), ("card", "Crédito")];
pub const MAX_INSTALLMENTS: u32 = 12;

pub fn round2(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

pub fn method_label(m: &str) -> &str {
    METHODS.iter().find(|(k, _)| *k == m).map(|(_, l)| *l).unwrap_or(m)
}

/// Taxas da maquininha (%): débito e crédito por número de parcelas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CardFees {
    pub debit: f64,
    pub credit: BTreeMap<u32, f64>,
}

impl Default for CardFees {
    fn default() -> Self {
        Self { debit: 1.99, credit: BTreeMap::from([(1, 4.99)]) }
    }
}

impl CardFees {
    /// Lê profiles.card_fees tolerando formato antigo/vazio (normalizeCardFees do TS).
    #[cfg(feature = "server")]
    pub fn from_json(raw: &serde_json::Value, legacy_credit_fee: Option<f64>) -> Self {
        let num = |v: &serde_json::Value| -> Option<f64> {
            let n = match v {
                serde_json::Value::String(s) => s.replace(',', ".").parse().ok()?,
                v => v.as_f64()?,
            };
            (n.is_finite() && n >= 0.0).then_some(n)
        };
        let mut credit = BTreeMap::new();
        if let Some(obj) = raw.get("credit").and_then(|c| c.as_object()) {
            for (k, v) in obj {
                if let (Ok(n), Some(fee)) = (k.parse::<u32>(), num(v)) {
                    if (1..=MAX_INSTALLMENTS).contains(&n) {
                        credit.insert(n, fee);
                    }
                }
            }
        }
        credit.entry(1).or_insert(legacy_credit_fee.filter(|f| f.is_finite() && *f >= 0.0).unwrap_or(4.99));
        let debit = raw.get("debit").and_then(num).unwrap_or(1.99);
        Self { debit, credit }
    }

    /// Taxa da forma; parcela sem taxa própria usa a maior configurada abaixo dela.
    pub fn percent(&self, method: &str, installments: u32) -> f64 {
        match method {
            "debit" => self.debit,
            "card" => {
                let n = installments.clamp(1, MAX_INSTALLMENTS);
                self.credit.range(..=n).next_back().map(|(_, f)| *f).unwrap_or(0.0)
            }
            _ => 0.0,
        }
    }
}

/// Uma forma de pagamento cobrindo `base` do valor a receber.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaymentLine {
    pub method: String,
    pub base: f64,
    pub installments: u32,
    /// Cliente paga a taxa da maquininha.
    pub pass_fee: bool,
}

impl PaymentLine {
    /// Crédito repassa a taxa por padrão, débito não (newPaymentLine do TS).
    pub fn new(method: &str, base: f64) -> Self {
        Self { method: method.into(), base: round2(base), installments: 1, pass_fee: method == "card" }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub line: PaymentLine,
    /// O que o cliente paga nesta forma.
    pub charged: f64,
    /// Taxa descontada pela maquininha.
    pub fee: f64,
}

pub fn resolve(line: &PaymentLine, fees: &CardFees) -> Resolved {
    let pct = fees.percent(&line.method, line.installments);
    let charged = if line.pass_fee && pct > 0.0 { round2(line.base * (1.0 + pct / 100.0)) } else { round2(line.base) };
    Resolved { line: line.clone(), charged, fee: round2(charged * pct / 100.0) }
}

pub fn remaining(total: f64, lines: &[PaymentLine]) -> f64 {
    round2(total - lines.iter().map(|l| if l.base.is_finite() { l.base } else { 0.0 }).sum::<f64>())
}

/// Pagamento completo e válido: soma = total, partes positivas, formas e parcelas válidas.
pub fn is_complete(total: f64, lines: &[PaymentLine]) -> bool {
    !lines.is_empty()
        && lines.len() <= 10
        && lines.iter().all(|l| {
            l.base > 0.0
                && l.base.is_finite()
                && METHODS.iter().any(|(m, _)| *m == l.method)
                && (1..=MAX_INSTALLMENTS).contains(&l.installments)
        })
        && remaining(total, lines).abs() < 0.01
}

/// Lucro de cada parte: fatia proporcional do lucro + taxa paga pelo cliente − taxa da maquininha.
pub fn split_profit(total_profit: f64, total: f64, resolved: &[Resolved]) -> Vec<f64> {
    resolved
        .iter()
        .map(|p| {
            let share = if total > 0.0 { total_profit * p.line.base / total } else { 0.0 };
            round2(share + (p.charged - p.line.base) - p.fee)
        })
        .collect()
}

/// Lucro de cada lançamento já pago quando a OS é editada: (recebido líquido − custo das peças)
/// dividido pelo valor de cada lançamento. Dá o mesmo total que `split_profit` na entrega.
/// Entrada: (valor, taxa da maquininha) de cada lançamento.
pub fn resync_profits(paid: &[(f64, f64)], items_cost: f64) -> Vec<f64> {
    let gross: f64 = paid.iter().map(|(a, _)| a).sum();
    let net: f64 = paid.iter().map(|(a, f)| a - f).sum();
    let profit = (net - items_cost).max(0.0);
    paid.iter().map(|(a, _)| if gross > 0.0 { round2(profit * a / gross) } else { 0.0 }).collect()
}

pub fn earned_cashback(amount: f64, percent: f64) -> f64 {
    if amount > 0.0 { round2(amount * percent / 100.0) } else { 0.0 }
}

/// Lançamento do caixa.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CashTx {
    pub id: String,
    #[serde(rename = "type")]
    pub kind_type: String,
    #[serde(default)]
    pub kind: Option<String>,
    pub amount: f64,
    pub description: Option<String>,
    pub payment_method: Option<String>,
    pub date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenCash {
    pub id: String,
    pub date: String,
    pub initial_amount: Option<f64>,
    #[serde(default)]
    pub transactions: Vec<CashTx>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CashState {
    pub open: Option<OpenCash>,
    /// Valor contado no último fechamento (sugestão de abertura).
    pub last_closed_amount: Option<f64>,
}

/// Esperado por forma [dinheiro, pix, débito, crédito], igual a cash_flow_method_total no banco.
pub fn expected(flow: &OpenCash) -> [f64; 4] {
    let mut out = [flow.initial_amount.unwrap_or(0.0), 0.0, 0.0, 0.0];
    for t in &flow.transactions {
        let idx = match t.payment_method.as_deref().map(str::to_lowercase).as_deref() {
            Some("cash" | "dinheiro") => 0,
            Some("pix") => 1,
            Some("debit") => 2,
            Some("card" | "credit") => 3,
            _ => continue,
        };
        out[idx] += if t.kind_type == "income" { t.amount } else { -t.amount };
    }
    out.map(round2)
}

/// Despesas do turno por forma: [dinheiro, pix, cartão]. Sem forma conta como dinheiro (regra do TS).
pub fn shift_expenses(flow: &OpenCash) -> [f64; 3] {
    let mut out = [0.0; 3];
    for t in flow.transactions.iter().filter(|t| t.kind_type == "expense") {
        let i = match t.payment_method.as_deref().map(str::to_lowercase).as_deref() {
            Some("pix") => 1,
            Some("card" | "credit" | "debit") => 2,
            _ => 0,
        };
        out[i] += t.amount;
    }
    out.map(round2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn despesas_do_turno() {
        let tx = |k: &str, m: Option<&str>, a: f64| CashTx { id: String::new(), kind_type: k.into(), kind: None, amount: a, description: None, payment_method: m.map(String::from), date: None };
        let flow = OpenCash { transactions: vec![tx("expense", Some("pix"), 10.0), tx("expense", None, 5.0), tx("expense", Some("debit"), 2.5), tx("income", Some("pix"), 99.0)], id: String::new(), date: String::new(), initial_amount: None };
        assert_eq!(shift_expenses(&flow), [5.0, 10.0, 2.5]);
    }

    fn fees() -> CardFees {
        CardFees { debit: 2.0, credit: BTreeMap::from([(1, 5.0), (6, 10.0)]) }
    }

    #[test]
    fn taxa_por_parcela() {
        let f = fees();
        assert_eq!(f.percent("debit", 1), 2.0);
        assert_eq!(f.percent("card", 3), 5.0); // sem taxa própria: usa a de 1x
        assert_eq!(f.percent("card", 12), 10.0);
        assert_eq!(f.percent("pix", 1), 0.0);
    }

    #[test]
    fn repasse_e_lucro() {
        let f = fees();
        let a = resolve(&PaymentLine::new("pix", 100.0), &f);
        let b = resolve(&PaymentLine::new("card", 100.0), &f); // repassa 5%
        assert_eq!((a.charged, a.fee), (100.0, 0.0));
        assert_eq!((b.charged, b.fee), (105.0, 5.25));
        // lucro 80 em 200: 40 + 40 + (5 - 5,25)
        assert_eq!(split_profit(80.0, 200.0, &[a, b]), vec![40.0, 39.75]);
    }

    #[test]
    fn pagamento_completo() {
        let l = vec![PaymentLine::new("pix", 60.0), PaymentLine::new("cash", 40.0)];
        assert!(is_complete(100.0, &l));
        assert!(!is_complete(100.01 + 0.01, &l));
        assert!(!is_complete(100.0, &[PaymentLine::new("boleto", 100.0)]));
        assert!(!is_complete(0.0, &[]));
    }

    #[test]
    fn esperado_no_caixa() {
        let tx = |t: &str, a: f64, m: &str| CashTx {
            id: String::new(), kind_type: t.into(), kind: None, amount: a, description: None, payment_method: Some(m.into()), date: None,
        };
        let flow = OpenCash {
            id: String::new(), date: String::new(), initial_amount: Some(50.0),
            transactions: vec![tx("income", 100.0, "cash"), tx("expense", 30.0, "cash"), tx("income", 20.0, "credit")],
        };
        assert_eq!(expected(&flow), [120.0, 0.0, 0.0, 20.0]);
    }

    #[test]
    fn lucro_reprocessado() {
        // 105 no crédito (taxa 5,25) + 100 no pix, peças 120: líquido 199,75 − 120 = 79,75
        let p = resync_profits(&[(105.0, 5.25), (100.0, 0.0)], 120.0);
        assert_eq!(p, vec![40.85, 38.9]);
        assert_eq!(resync_profits(&[(50.0, 0.0)], 80.0), vec![0.0]);
        assert!(resync_profits(&[], 10.0).is_empty());
    }

    #[test]
    fn cashback() {
        assert_eq!(earned_cashback(199.99, 5.0), 10.0);
        assert_eq!(earned_cashback(0.0, 5.0), 0.0);
    }

    #[cfg(feature = "server")]
    #[test]
    fn le_taxas_do_banco() {
        let f = CardFees::from_json(&serde_json::json!({"debit": "1,5", "credit": {"3": 8, "13": 1, "x": 2}}), Some(4.0));
        assert_eq!(f.debit, 1.5);
        assert_eq!(f.credit, BTreeMap::from([(1, 4.0), (3, 8.0)]));
        assert_eq!(CardFees::from_json(&serde_json::Value::Null, None), CardFees::default());
    }
}
