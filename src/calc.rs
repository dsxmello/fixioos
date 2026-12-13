//! Calculadora de preço (SmartCalculatorModal do TS): custo + margem + mão de obra + extras,
//! arredondado ("termina em 7" por padrão) e preço no cartão com a taxa de crédito 1x.
use crate::models::brl;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

pub const ROUNDING: [(&str, &str); 6] =
    [("charm7", "Final 7"), ("charm9", "Final 9"), ("nearest5", "De 5 em 5"), ("nearest10", "De 10 em 10"), ("integer", "Inteiro"), ("none", "Exato")];

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Valor mais próximo terminado no dígito; empate fica com o maior (preserva a margem).
fn charm(v: f64, end: f64) -> f64 {
    let base = (v / 10.0).round() * 10.0;
    let mut best: Option<f64> = None;
    for c in [base - (10.0 - end), base + end].into_iter().filter(|c| *c >= 0.0) {
        if best.is_none_or(|b| (c - v).abs() <= (b - v).abs()) {
            best = Some(c);
        }
    }
    r2(best.unwrap_or(base))
}

pub fn round_price(v: f64, mode: &str) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    if v <= 0.0 {
        return r2(v);
    }
    match mode {
        "integer" => r2(v.round()),
        "nearest5" => r2((v / 5.0).round() * 5.0),
        "nearest10" => r2((v / 10.0).round() * 10.0),
        "charm7" => charm(v, 7.0),
        "charm9" => charm(v, 9.0),
        _ => r2(v),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quote {
    pub exact_pix: f64,
    pub pix: f64,
    pub card: f64,
    pub profit: f64,
    pub profit_pct: f64,
}

/// Extras são repassados ao cliente (não entram no lucro); o arredondamento entra.
pub fn quote(cost: f64, labor: f64, margin: f64, extra: f64, fee: f64, mode: &str) -> Quote {
    let exact_pix = cost + cost * margin / 100.0 + labor + extra;
    let pix = round_price(exact_pix, mode);
    let card = round_price(if fee > 0.0 { pix * (1.0 + fee / 100.0) } else { pix }, mode);
    let profit = cost * margin / 100.0 + labor + (pix - exact_pix);
    Quote { exact_pix, pix, card, profit, profit_pct: if pix > 0.0 { profit / pix * 100.0 } else { 0.0 } }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CalcDefaults {
    pub margin: f64,
    pub labor: f64,
    pub card_fee: f64,
}

#[server]
pub async fn calc_defaults() -> Result<CalcDefaults, ServerFnError> {
    use crate::api::db::Db;
    #[derive(Deserialize)]
    struct P {
        default_margin: Option<f64>,
        default_labor: Option<f64>,
        card_fees: Option<serde_json::Value>,
        default_card_fee: Option<f64>,
    }
    let db = Db::new().await?;
    let tenant = db.tenant().await?;
    let p: Vec<P> = db
        .get("profiles", &[("select", "default_margin,default_labor,card_fees,default_card_fee".into()), ("user_id", format!("eq.{tenant}"))])
        .await?;
    let p = p.into_iter().next();
    let fees = p.as_ref().map(|p| crate::pay::CardFees::from_json(p.card_fees.as_ref().unwrap_or(&serde_json::Value::Null), p.default_card_fee)).unwrap_or_default();
    Ok(CalcDefaults {
        margin: p.as_ref().and_then(|p| p.default_margin).unwrap_or(30.0),
        labor: p.as_ref().and_then(|p| p.default_labor).unwrap_or(0.0),
        card_fee: fees.percent("credit", 1),
    })
}

use crate::ui::parse_money as num;

/// Botão "Calcular preço" que abre a calculadora; on_apply recebe o preço escolhido (Pix ou cartão).
#[component]
pub fn PriceCalc(on_apply: EventHandler<f64>) -> Element {
    let mut open = use_signal(|| false);
    let defaults = use_resource(calc_defaults);
    let mut cost = use_signal(String::new);
    let mut labor = use_signal(|| None::<String>);
    let mut margin = use_signal(|| None::<String>);
    let mut extra = use_signal(String::new);
    let mut mode = use_signal(|| "charm7".to_string());
    use_future(move || async move {
        if let Ok(v) = document::eval("return localStorage.getItem('fixio_price_rounding');").await {
            if let Some(m) = v.as_str().filter(|m| ROUNDING.iter().any(|(k, _)| k == m)) {
                mode.set(m.to_string());
            }
        }
    });
    let d = match &*defaults.read() { Some(Ok(d)) => d.clone(), _ => CalcDefaults { margin: 30.0, ..Default::default() } };
    let fmt = |v: f64| if v > 0.0 { format!("{v}").replace('.', ",") } else { String::new() };
    let labor_s = labor().unwrap_or_else(|| fmt(d.labor));
    let margin_s = margin().unwrap_or_else(|| format!("{}", d.margin));
    let q = quote(num(&cost()), num(&labor_s), num(&margin_s), num(&extra()), d.card_fee, &mode());
    let has = q.pix > 0.0;

    rsx! {
        button { r#type: "button", class: "tonal", onclick: move |_| open.set(true),
            span { class: "icon", aria_hidden: "true", "calculate" } "Calcular preço" }
        if open() {
            div { class: "modal-scrim", onclick: move |_| open.set(false) }
            div { class: "card form sheet calc", role: "dialog", aria_modal: "true", aria_label: "Calculadora de preço",
                div { class: "between",
                    h2 { "Calculadora de preço" }
                    button { r#type: "button", class: "round", aria_label: "Fechar", onclick: move |_| open.set(false), span { class: "icon", aria_hidden: "true", "close" } }
                }
                div { class: "calc-grid",
                    div { class: "calc-inputs",
                        label { "Custo da peça"
                            input { inputmode: "decimal", placeholder: "0,00", value: cost, oninput: move |e| cost.set(e.value()) } }
                        div { class: "row",
                            label { "Margem na peça (%)"
                                input { inputmode: "decimal", placeholder: "30", value: margin_s, oninput: move |e| margin.set(Some(e.value())) } }
                            label { "Mão de obra (R$)"
                                input { inputmode: "decimal", value: labor_s, oninput: move |e| labor.set(Some(e.value())) } }
                        }
                        label { "Frete e extras (R$)"
                            input { inputmode: "decimal", placeholder: "opcional", value: extra, oninput: move |e| extra.set(e.value()) } }
                        div {
                            small { class: "muted", "Arredondar" }
                            div { class: "chips", role: "radiogroup", aria_label: "Arredondamento do preço",
                                for (k, l) in ROUNDING {
                                    button { r#type: "button", role: "radio", aria_checked: mode() == k, class: if mode() == k { "chip active" } else { "chip" },
                                        onclick: move |_| {
                                            mode.set(k.into());
                                            document::eval(&format!("localStorage.setItem('fixio_price_rounding', '{k}');"));
                                        }, "{l}" }
                                }
                            }
                        }
                    }
                    div { class: "calc-out",
                        div { class: "calc-price",
                            small { class: "muted", "Pix / à vista" }
                            strong { "{brl(q.pix)}" }
                            if has && (q.pix - r2(q.exact_pix)).abs() > 0.001 { small { class: "muted", "exato {brl(q.exact_pix)}" } }
                            div { class: "between calc-card",
                                small { class: "muted", "Cartão · taxa {d.card_fee}%" }
                                b { "{brl(q.card)}" }
                            }
                        }
                        div { class: "between calc-profit",
                            span { "Seu lucro" }
                            span { b { "{brl(q.profit)}" } if has { small { " {q.profit_pct:.1}% do preço" } } }
                        }
                        button { r#type: "button", class: "block", disabled: !has, onclick: move |_| { on_apply.call(q.pix); open.set(false); }, "Usar {brl(q.pix)} (Pix)" }
                        button { r#type: "button", class: "link block", disabled: !has, onclick: move |_| { on_apply.call(q.card); open.set(false); }, "Usar {brl(q.card)} (cartão)" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arredondamento() {
        assert_eq!(round_price(198.69, "charm7"), 197.0);
        assert_eq!(round_price(198.69, "charm9"), 199.0);
        assert_eq!(round_price(198.69, "nearest10"), 200.0);
        assert_eq!(round_price(198.69, "nearest5"), 200.0);
        assert_eq!(round_price(198.69, "integer"), 199.0);
        assert_eq!(round_price(198.694, "none"), 198.69);
        assert_eq!(round_price(2.0, "charm7"), 7.0); // dezena 0: −3 é descartado, sobra 7

        assert_eq!(round_price(0.0, "charm7"), 0.0);
    }

    #[test]
    fn calculo() {
        // 100 de custo, 30% de margem, 50 de mão de obra = 180 → termina em 7 = 177
        let q = quote(100.0, 50.0, 30.0, 0.0, 10.0, "charm7");
        assert_eq!((q.exact_pix, q.pix), (180.0, 177.0));
        assert_eq!(q.card, 197.0); // 194,7 → 197
        assert!((q.profit - 77.0).abs() < 1e-9); // 30 + 50 − 3 do arredondamento
        // Extras não viram lucro
        assert!((quote(100.0, 0.0, 0.0, 20.0, 0.0, "none").profit).abs() < 1e-9);
    }
}
