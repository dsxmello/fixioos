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

/// Fuso do usuário como "-03:00" (navegador); no desktop/servidor assume horário de Brasília.
/// shortcut: desktop sem leitura do fuso do sistema; trocar se houver lojas fora de -03:00.
pub fn tz_offset() -> String {
    #[cfg(target_arch = "wasm32")]
    let min = -(js_sys::Date::new_0().get_timezone_offset() as i64);
    #[cfg(not(target_arch = "wasm32"))]
    let min = -180i64;
    format!("{}{:02}:{:02}", if min < 0 { '-' } else { '+' }, min.abs() / 60, min.abs() % 60)
}

/// "AAAA-MM-DD" -> dias desde 1970-01-01.
pub fn days_from_civil(date: &str) -> Option<i64> {
    let mut p = date.splitn(3, '-').map(|x| x.parse::<i64>());
    let (y, m, d) = (p.next()?.ok()?, p.next()?.ok()?, p.next()?.ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

pub fn iso_date(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Intervalo [início do dia `from`, início do dia seguinte a `to`) no fuso dado, para filtros de data.
pub fn day_range(from: &str, to: &str, tz: &str) -> Option<(String, String)> {
    let valid_tz = tz.len() == 6 && matches!(&tz[..1], "+" | "-") && tz[1..3].parse::<u8>().is_ok() && &tz[3..4] == ":";
    let (a, b) = (days_from_civil(from)?, days_from_civil(to)?);
    (valid_tz && a <= b && b - a <= 3700).then(|| (format!("{}T00:00:00{tz}", iso_date(a)), format!("{}T00:00:00{tz}", iso_date(b + 1))))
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
    fn intervalos() {
        assert_eq!(days_from_civil("2025-12-13"), Some(20_435));
        assert_eq!(days_from_civil("2025-13-01"), None);
        assert_eq!(
            day_range("2025-12-31", "2025-12-31", "-03:00"),
            Some(("2025-12-31T00:00:00-03:00".into(), "2026-01-01T00:00:00-03:00".into()))
        );
        assert_eq!(day_range("2025-12-31", "2025-12-30", "-03:00"), None);
        assert_eq!(day_range("2025-12-01", "2025-12-02", "x"), None);
    }

    #[test]
    fn dinheiro() {
        assert_eq!(parse_money("12,5"), 12.5);
        assert_eq!(parse_money("-3"), 0.0);
        assert_eq!(parse_money("x"), 0.0);
    }
}

/// Instante atual + `secs`, em ISO-8601 UTC (para gravar no banco).
pub fn utc_iso_in(secs: i64) -> String {
    let t = js_now_utc_secs() as i64 + secs;
    let (y, m, d) = civil_from_days(t.div_euclid(86_400));
    let s = t.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s % 3600 / 60, s % 60)
}

fn js_now_utc_secs() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        (js_sys::Date::now() / 1000.0) as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    }
}

/// "AAAA-MM-DDTHH:MM" (input datetime-local) + fuso -> timestamp aceito pelo banco.
pub fn local_to_ts(local: &str, tz: &str) -> Option<String> {
    let (date, time) = local.split_once('T')?;
    let (h, m) = time.get(..5)?.split_once(':')?;
    let ok = days_from_civil(date).is_some()
        && h.parse::<u8>().is_ok_and(|h| h < 24)
        && m.parse::<u8>().is_ok_and(|m| m < 60)
        && day_range(date, date, tz).is_some();
    ok.then(|| format!("{date}T{h}:{m}:00{tz}"))
}

/// "2025-12-13T15:30:00+00:00" -> "13/12 15:30" (hora como gravada).
pub fn short_dt(ts: &str) -> String {
    match (ts.get(5..7), ts.get(8..10), ts.get(11..16)) {
        (Some(m), Some(d), Some(t)) => format!("{d}/{m} {t}"),
        _ => ts.to_string(),
    }
}

/// Timestamp ISO-8601 ("2025-12-13T15:30:00.123+00:00" ou "...Z") -> segundos Unix.
pub fn iso_to_epoch(ts: &str) -> Option<i64> {
    let days = days_from_civil(ts.get(..10)?)?;
    let t = ts.get(11..)?;
    let (h, m, s) = (t.get(..2)?.parse::<i64>().ok()?, t.get(3..5)?.parse::<i64>().ok()?, t.get(6..8)?.parse::<i64>().ok()?);
    // fuso: o que vier depois dos segundos/frações
    let rest = t[8..].trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let off = match rest {
        "" | "Z" => 0,
        o => {
            let sign = if o.starts_with('-') { -1 } else { 1 };
            let (oh, om) = (o.get(1..3)?.parse::<i64>().ok()?, o.get(4..6).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0));
            sign * (oh * 3600 + om * 60)
        }
    };
    Some(days * 86_400 + h * 3600 + m * 60 + s - off)
}

/// Segundos Unix -> ISO-8601 UTC.
pub fn epoch_to_iso(t: i64) -> String {
    let (y, m, d) = civil_from_days(t.div_euclid(86_400));
    let s = t.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s % 3600 / 60, s % 60)
}

pub fn now_epoch() -> i64 {
    iso_to_epoch(&utc_iso_in(0)).unwrap_or(0)
}

#[cfg(test)]
mod time_tests {
    use super::*;

    #[test]
    fn iso() {
        assert_eq!(iso_to_epoch("1970-01-02T00:00:00Z"), Some(86_400));
        assert_eq!(iso_to_epoch("1970-01-01T00:00:00.123456-03:00"), Some(10_800));
        assert_eq!(iso_to_epoch("2026-12-13T12:00:00+00:00").map(epoch_to_iso).as_deref(), Some("2026-12-13T12:00:00Z"));
    }
}
