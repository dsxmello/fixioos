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

/// Carregando: blocos no formato do conteúdo (skeleton), como no TS.
#[component]
pub fn Loading(#[props(default)] compact: bool) -> Element {
    rsx! {
        div { class: "loading-sk", role: "status", aria_busy: "true",
            span { class: "visually-hidden", "Carregando…" }
            // Dentro de um card ou formulário: um bloco baixo só
            if !compact { div { class: "card skeleton", aria_hidden: "true" } }
            div { class: "card skeleton short", aria_hidden: "true" }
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
    let t = s.trim().trim_start_matches("R$").trim();
    // "1.200,50" (pt-BR): o ponto é milhar quando há vírgula
    let t = if t.contains(',') { t.replace('.', "").replace(',', ".") } else { t.to_string() };
    t.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0)
}

#[cfg(test)]
#[test]
fn dinheiro_br() {
    assert_eq!(parse_money("1.200,50"), 1200.5);
    assert_eq!(parse_money("R$ 69,90"), 69.9);
    assert_eq!(parse_money("12.5"), 12.5);
    assert_eq!(parse_money("abc"), 0.0);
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

/// Agora no horário local, "YYYY-MM-DD HH:MM" (comparável como texto com local_dt).
pub fn now_local() -> String {
    let secs = js_now_secs() as i64;
    let m = secs.rem_euclid(86_400) / 60;
    format!("{} {:02}:{:02}", iso_date(secs.div_euclid(86_400)), m / 60, m % 60)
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

/// Mensagem de erro para a tela: tira o envelope técnico do Dioxus
/// ("error running server function: ... (details: None)").
pub fn clean_err(e: &impl std::fmt::Display) -> String {
    let s = e.to_string();
    let s = s.strip_prefix("error running server function: ").unwrap_or(&s);
    match s.rfind(" (details:") {
        Some(i) => s[..i].to_string(),
        None => s.to_string(),
    }
}

#[cfg(test)]
mod err_tests {
    #[test]
    fn limpa() {
        assert_eq!(super::clean_err(&"error running server function: Servidor sem SUPABASE_URL (details: None)"), "Servidor sem SUPABASE_URL");
        assert_eq!(super::clean_err(&"Falhou"), "Falhou");
    }
}

/// ("Boa Tarde!", "domingo, 13 de dezembro") no horário local.
pub fn greeting() -> (&'static str, String) {
    greeting_at(js_now_secs())
}

pub fn greeting_at(local_secs: u64) -> (&'static str, String) {
    const WD: [&str; 7] = ["quinta-feira", "sexta-feira", "sábado", "domingo", "segunda-feira", "terça-feira", "quarta-feira"];
    const MO: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
    let days = (local_secs / 86_400) as i64;
    let (_, m, d) = civil_from_days(days);
    let h = (local_secs / 3600) % 24;
    let hello = if h < 12 { "Bom Dia!" } else if h < 18 { "Boa Tarde!" } else { "Boa Noite!" };
    let wd = WD[days.rem_euclid(7) as usize]; // 1970-01-01 foi quinta
    (hello, format!("{wd}, {d} de {}", MO[(m as usize).saturating_sub(1).min(11)]))
}

#[cfg(test)]
mod greet_tests {
    #[test]
    fn saudacao() {
        // 2026-12-13 14:20 (domingo)
        let secs = super::days_from_civil("2026-12-13").unwrap() as u64 * 86_400 + 14 * 3600 + 20 * 60;
        assert_eq!(super::greeting_at(secs), ("Boa Tarde!", "domingo, 13 de dezembro".into()));
        let seg = super::days_from_civil("2026-12-14").unwrap() as u64 * 86_400 + 9 * 3600;
        assert_eq!(super::greeting_at(seg), ("Bom Dia!", "segunda-feira, 14 de dezembro".into()));
    }
}

/// Timestamp do banco ("2026-12-13T14:20:00.123+00:00" ou "...Z") -> dia local "AAAA-MM-DD" no fuso dado.
pub fn local_day(ts: &str, tz: &str) -> Option<String> {
    local_dt(ts, tz).map(|(d, _)| d)
}

/// Data ("YYYY-MM-DD") e hora ("HH:MM") locais de um timestamp do banco.
pub fn local_dt(ts: &str, tz: &str) -> Option<(String, String)> {
    let days = days_from_civil(ts.get(..10)?)?;
    let hm = |s: &str| -> Option<i64> { Some(s.get(0..2)?.parse::<i64>().ok()? * 60 + s.get(3..5)?.parse::<i64>().ok()?) };
    let mins = hm(ts.get(11..16)?)?;
    let rest = &ts[16..];
    // Fuso do registro: depois dos segundos/frações; sem fuso = UTC
    let off = match rest.rfind(['+', '-']) {
        Some(i) => { let o = hm(&rest[i + 1..])?; if &rest[i..i + 1] == "-" { -o } else { o } }
        None => 0,
    };
    let tzm = { let o = hm(tz.get(1..)?)?; if tz.starts_with('-') { -o } else { o } };
    let local = days * 1440 + mins - off + tzm;
    let m = local.rem_euclid(1440);
    Some((iso_date(local.div_euclid(1440)), format!("{:02}:{:02}", m / 60, m % 60)))
}

#[cfg(test)]
mod local_day_tests {
    #[test]
    fn fuso() {
        assert_eq!(super::local_day("2026-12-14T01:30:00+00:00", "-03:00").as_deref(), Some("2026-12-13"));
        assert_eq!(super::local_dt("2026-12-14T01:30:00+00:00", "-03:00").map(|d| d.1).as_deref(), Some("22:30"));
        assert_eq!(super::local_day("2026-12-14T01:30:00.123Z", "-03:00").as_deref(), Some("2026-12-13"));
        assert_eq!(super::local_day("2026-12-13T22:00:00-03:00", "-03:00").as_deref(), Some("2026-12-13"));
        assert_eq!(super::local_day("lixo", "-03:00"), None);
    }
}

/// SVG do QR Code (gerado aqui; o texto vira só geometria, sem HTML do usuário).
pub fn qr_svg(value: &str, size: u32) -> String {
    use qrcode::{render::svg, QrCode};
    QrCode::new(value.as_bytes())
        .map(|c| c.render::<svg::Color>().min_dimensions(size, size).quiet_zone(true).dark_color(svg::Color("#000")).light_color(svg::Color("#fff")).build())
        .unwrap_or_default()
}

/// QR Code como imagem (qrcode.react do TS).
#[component]
pub fn Qr(value: String, #[props(default = 160)] size: u32, #[props(default)] label: String) -> Element {
    let svg = qr_svg(&value, size);
    rsx! { div { class: "qr", role: "img", aria_label: if label.is_empty() { "QR Code" } else { "{label}" }, dangerous_inner_html: "{svg}" } }
}

#[cfg(test)]
mod qr_tests {
    #[test]
    fn gera_svg() {
        let s = super::qr_svg("https://exemplo.test/store/loja-exemplo", 120);
        assert!(s.contains("<svg") && s.contains("</svg>"));
        assert!(!s.contains("exemplo.test")); // o link não aparece como texto no SVG
    }
}

#[cfg(all(test, feature = "server"))]
mod loading_tests {
    use super::*;
    #[test]
    fn skeleton_normal_e_compacto() {
        let count = |compact: bool| {
            let mut dom = VirtualDom::new_with_props(Loading, LoadingProps { compact });
            dom.rebuild_in_place();
            let html = dioxus::ssr::render(&dom);
            assert!(html.contains("Carregando…") && html.contains("role=\"status\""));
            html.matches("card skeleton").count()
        };
        assert_eq!((count(false), count(true)), (2, 1));
    }
}

/// Tom do diálogo de confirmação (ícone e cor do botão), como o ConfirmDialog do TS.
#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Danger,
    Warning,
}

#[derive(Clone)]
struct Ask {
    title: String,
    text: String,
    label: String,
    tone: Tone,
    on_ok: std::rc::Rc<std::cell::RefCell<dyn FnMut()>>,
}

/// Pede confirmação no diálogo padrão do app (nunca o `confirm()` do navegador).
#[derive(Clone, Copy)]
pub struct Confirm(Signal<Option<Ask>>);

impl Confirm {
    pub fn ask(mut self, title: impl Into<String>, text: impl Into<String>, label: impl Into<String>, tone: Tone, on_ok: impl FnMut() + 'static) {
        self.0.set(Some(Ask { title: title.into(), text: text.into(), label: label.into(), tone, on_ok: std::rc::Rc::new(std::cell::RefCell::new(on_ok)) }));
    }

    /// Exclusão: tom vermelho e botão "Excluir".
    pub fn delete(self, title: impl Into<String>, text: impl Into<String>, on_ok: impl FnMut() + 'static) {
        self.ask(title, text, "Excluir", Tone::Danger, on_ok);
    }
}

pub fn use_confirm() -> Confirm {
    use_context::<Confirm>()
}

/// Mostra o diálogo pedido por `use_confirm()`. Fica uma vez em volta do app.
#[component]
pub fn ConfirmHost(children: Element) -> Element {
    let mut state = use_context_provider(|| Confirm(Signal::new(None))).0;
    let ask = state.read().clone();
    rsx! {
        {children}
        if let Some(a) = ask {
            {
                let (icon, tone) = match a.tone { Tone::Danger => ("delete", "danger"), Tone::Warning => ("warning", "warning") };
                let danger = a.tone == Tone::Danger;
                rsx! {
                    div { class: "modal-scrim", onclick: move |_| state.set(None) }
                    div { class: "card sheet confirm", role: "alertdialog", aria_modal: "true", aria_label: "{a.title}",
                        span { class: "confirm-icon {tone}", aria_hidden: "true", span { class: "icon", "{icon}" } }
                        h2 { "{a.title}" }
                        if !a.text.is_empty() { p { class: "muted small", "{a.text}" } }
                        div { class: "confirm-actions",
                            // Ação destrutiva: o foco começa no Cancelar
                            button { r#type: "button", class: "confirm-cancel", autofocus: danger, onclick: move |_| state.set(None), "Cancelar" }
                            button { r#type: "button", class: "confirm-ok {tone}", autofocus: !danger,
                                onclick: move |_| { state.set(None); (a.on_ok.borrow_mut())(); }, "{a.label}" }
                        }
                    }
                }
            }
        }
    }
}

/// Abas do Catálogo (Serviços | Películas), como no TS.
#[component]
pub fn CatalogTabs(films: bool) -> Element {
    rsx! {
        nav { class: "chips", aria_label: "Catálogo",
            Link { class: if films { "chip" } else { "chip active" }, to: crate::Route::Services {}, "Serviços" }
            Link { class: if films { "chip active" } else { "chip" }, to: crate::Route::Films {}, "Películas" }
        }
    }
}

/// Tela de link público inválido (acompanhamento, contrato, fotos).
#[component]
pub fn InvalidLink(text: String) -> Element {
    rsx! {
        section { class: "card empty-state invalid-link",
            span { class: "icon tile big", aria_hidden: "true", "error" }
            h1 { "Link inválido" }
            p { "{text}" }
        }
    }
}
