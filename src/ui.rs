//! Componentes de formulário compartilhados.
use dioxus::prelude::*;

#[component]
pub fn Field(
    label: String,
    value: String,
    on_input: EventHandler<String>,
    #[props(default = "text".to_string())] kind: String,
    #[props(default)] required: bool,
    #[props(default)] placeholder: String,
) -> Element {
    rsx! {
        label { "{label}"
            input { r#type: "{kind}", required, placeholder, value, oninput: move |e| on_input.call(e.value()) }
        }
    }
}

#[component]
pub fn Area(label: String, value: String, on_input: EventHandler<String>, #[props(default = 3)] rows: i64) -> Element {
    rsx! {
        label { "{label}"
            textarea { rows, value, oninput: move |e| on_input.call(e.value()) }
        }
    }
}

/// Campo de valor em reais (aceita vírgula).
#[component]
pub fn Money(label: String, value: f64, on_input: EventHandler<f64>) -> Element {
    rsx! {
        label { "{label}"
            input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal", value: "{value}",
                oninput: move |e| on_input.call(parse_money(&e.value())) }
        }
    }
}

#[component]
pub fn Number(label: String, value: i64, on_input: EventHandler<i64>) -> Element {
    rsx! {
        label { "{label}"
            input { r#type: "number", min: 0, step: "1", inputmode: "numeric", value: "{value}",
                oninput: move |e| on_input.call(e.value().parse().unwrap_or(0)) }
        }
    }
}

#[component]
pub fn ErrorMsg(error: Option<String>) -> Element {
    rsx! {
        if let Some(msg) = error { p { class: "error", role: "alert", "{msg}" } }
    }
}

/// Aceita "12,50" e "12.50"; inválido ou negativo vira 0.
pub fn parse_money(s: &str) -> f64 {
    s.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0)
}

/// Texto opcional para input.
pub fn s(v: &Option<String>) -> String {
    v.clone().unwrap_or_default()
}

/// Hoje em "AAAA-MM-DD" (para inputs de data), sem depender de fuso do servidor.
pub fn today_iso() -> String {
    let secs = js_now_secs();
    let days = (secs / 86_400) as i64;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn js_now_secs() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        (js_sys::Date::now() / 1000.0 - js_sys::Date::new_0().get_timezone_offset() * 60.0) as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    }
}

/// Dias desde 1970-01-01 -> (ano, mês, dia). Algoritmo de Howard Hinnant.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datas() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_435), (2025, 12, 13));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }

    #[test]
    fn dinheiro() {
        assert_eq!(parse_money("12,5"), 12.5);
        assert_eq!(parse_money("-3"), 0.0);
        assert_eq!(parse_money("x"), 0.0);
    }
}
