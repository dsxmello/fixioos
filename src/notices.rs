//! Avisos (lembretes) e agenda.
use crate::Route;
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub kind: Option<String>,
    pub severity: Option<String>,
    pub title: String,
    pub body: Option<String>,
    pub os_id: Option<String>,
    pub due_at: Option<String>,
    pub status: String,
    pub snoozed_until: Option<String>,
}

#[server]
pub async fn list_reminders() -> Result<Vec<Reminder>, ServerFnError> {
    crate::api::db::Db::new().await?
        .get("reminders", &[
            ("select", "id,kind,severity,title,body,os_id,due_at,status,snoozed_until".into()),
            ("status", "in.(pending,snoozed)".into()),
            ("order", "due_at.asc".into()),
            ("limit", "300".into()),
        ])
        .await
}

/// action: done, dismiss ou snooze (adiar 1 dia).
#[server]
pub async fn reminder_action(id: String, action: String) -> Result<(), ServerFnError> {
    use serde_json::json;
    let body = match action.as_str() {
        "done" => json!({ "status": "done" }),
        "dismiss" => json!({ "status": "dismissed" }),
        "snooze" => json!({ "status": "snoozed", "snoozed_until": utc_iso_in(86_400) }),
        _ => return Err(crate::api::sb::fail("Ação inválida.")),
    };
    crate::api::db::Db::new().await?.patch("reminders", &id, &body).await
}

#[server]
pub async fn create_reminder(title: String, body: String, due_local: String, tz: String) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    let due = local_to_ts(&due_local, &tz).ok_or_else(|| fail("Data inválida."))?;
    if title.trim().is_empty() || !text_ok(&title, 200) || !text_ok(&body, 1000) {
        return Err(fail("Preencha o título."));
    }
    let db = Db::new().await?;
    db.insert::<serde_json::Value>("reminders", &serde_json::json!({
        "user_id": db.tenant().await?, "kind": "manual", "severity": "info",
        "title": title.trim(), "body": Some(body.trim()).filter(|b| !b.is_empty()), "due_at": due,
    }))
    .await?;
    Ok(())
}

/// Aba do aviso (igual ao TypeScript): adiado que ainda não voltou some; senão Hoje, Atrasados ou Próximos.
pub fn reminder_tab(r: &Reminder, now: &str, tz: &str) -> Option<&'static str> {
    let ts = if r.status == "snoozed" { r.snoozed_until.as_deref().or(r.due_at.as_deref()) } else { r.due_at.as_deref() };
    let (d, h) = local_dt(ts?, tz)?;
    let at = format!("{d} {h}");
    let today = now.get(..10)?;
    if r.status == "snoozed" && at.as_str() > now {
        return None;
    }
    Some(if d.as_str() < today { "atrasados" } else if d.as_str() > today { "proximos" } else { "hoje" })
}

/// "dd/mm HH:MM" no horário local.
fn dm_hm(ts: Option<&str>, tz: &str) -> String {
    ts.and_then(|d| local_dt(d, tz)).map(|(d, h)| format!("{}/{} {h}", &d[8..10], &d[5..7])).unwrap_or_default()
}

#[server]
pub async fn list_activities() -> Result<Vec<crate::dashboard::Activity>, ServerFnError> {
    crate::api::db::Db::new().await?
        .get("activities", &[("select", "id,title,description,read,date".into()), ("order", "date.desc".into()), ("limit", "100".into())])
        .await
}

#[component]
pub fn Notices() -> Element {
    let mut list = use_resource(list_reminders);
    let history = use_resource(list_activities);
    let mut tab = use_signal(|| "hoje");
    let mut new = use_signal(|| None::<(String, String, String)>);
    let mut error = use_signal(|| None::<String>);
    let act = move |(id, a): (String, &'static str)| async move {
        match reminder_action(id, a.into()).await {
            Ok(()) => list.restart(),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let create = move |e: FormEvent| async move {
        e.prevent_default();
        let Some((t, b, d)) = new() else { return };
        match create_reminder(t, b, d, tz_offset()).await {
            Ok(()) => {
                new.set(None);
                list.restart();
            }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let (now, tz) = (now_local(), tz_offset());
    let items = match &*list.read() { Some(Ok(i)) => i.clone(), _ => vec![] };
    let count = |k: &str| items.iter().filter(|r| reminder_tab(r, &now, &tz) == Some(k)).count();
    let shown: Vec<Reminder> = items.iter().filter(|r| reminder_tab(r, &now, &tz) == Some(tab())).cloned().collect();
    rsx! {
        main { class: "page narrow",
            header { class: "page-head",
                div { h1 { "Avisos" } p { class: "muted sub", "Acompanhe tudo o que acontece na sua assistência." } }
                button { class: "desktop-only", onclick: move |_| new.set(Some((String::new(), String::new(), format!("{}T09:00", today_iso())))), "+ Lembrete" }
            }
            button { class: "fab", aria_label: "Novo lembrete", onclick: move |_| new.set(Some((String::new(), String::new(), format!("{}T09:00", today_iso())))),
                span { class: "icon", aria_hidden: "true", "add" } span { "Lembrete" } }
            if let Some((t, b, d)) = new() {
                div { class: "modal-scrim", onclick: move |_| new.set(None) }
                form { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Novo lembrete", onsubmit: create,
                    h2 { "Novo lembrete" }
                    Field { label: "Título *", required: true, value: t, on_input: move |v| new.write().as_mut().unwrap().0 = v }
                    Area { label: "Detalhes", value: b, on_input: move |v| new.write().as_mut().unwrap().1 = v }
                    Field { label: "Quando", kind: "datetime-local", value: d, on_input: move |v| new.write().as_mut().unwrap().2 = v }
                    div { class: "actions",
                        button { r#type: "submit", "Salvar" }
                        button { r#type: "button", class: "secondary", onclick: move |_| new.set(None), "Cancelar" }
                    }
                }
            }
            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Avisos",
                for (k, label, icon) in [("hoje", "Hoje", "today"), ("atrasados", "Atrasados", "history"), ("proximos", "Próximos", "upcoming"), ("historico", "Histórico", "receipt_long")] {
                    button { role: "tab", aria_selected: tab() == k, class: if tab() == k { "chip active" } else { "chip" }, onclick: move |_| tab.set(k),
                        span { class: "icon", aria_hidden: "true", "{icon}" } " {label}"
                        if k != "historico" && count(k) > 0 { " " span { class: "count", "{count(k)}" } } }
                }
            }
            crate::push::PushToggle {}
            ErrorMsg { error: error() }
            if tab() == "historico" {
                match &*history.read() {
                    None => rsx! { div { class: "card skeleton" } },
                    Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                    Some(Ok(acts)) if acts.is_empty() => rsx! { div { class: "empty-state card", span { class: "icon", aria_hidden: "true", "receipt_long" } p { "Nenhuma atividade registrada ainda." } } },
                    Some(Ok(acts)) => rsx! {
                        div { class: "card flush",
                            for a in acts.iter() {
                                div { key: "{a.id}", class: "todo-row",
                                    span { class: "icon tile", aria_hidden: "true", "receipt_long" }
                                    div { class: "todo-text",
                                        p { "{a.title}" }
                                        if let Some(d) = &a.description { small { class: "muted", "{d}" } }
                                    }
                                    small { class: "muted", "{dm_hm(a.date.as_deref(), &tz)}" }
                                }
                            }
                        }
                    },
                }
            } else {
                match &*list.read() {
                    None => rsx! { div { class: "os-list single", for i in 0..3 { div { key: "{i}", class: "card skeleton" } } } },
                    Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                    Some(Ok(_)) if shown.is_empty() => rsx! {
                        div { class: "empty-state card",
                            span { class: "icon", aria_hidden: "true", "notifications" }
                            p { match tab() { "hoje" => "Nenhum aviso para hoje. Sua assistência está correndo tranquila.", "atrasados" => "Nada atrasado por aqui. Bom trabalho!", _ => "Nenhum aviso futuro no radar." } }
                        }
                    },
                    Some(Ok(_)) => rsx! {
                        ul { class: "os-list single",
                            for r in shown {
                                {
                                    let sev = r.severity.clone().unwrap_or_else(|| "info".into());
                                    let icon = match sev.as_str() { "urgent" => "priority_high", "warning" => "warning", _ => "info" };
                                    let when = dm_hm(r.due_at.as_deref(), &tz);
                                    rsx! {
                                        li { key: "{r.id}", class: "card notice",
                                            span { class: "icon sev sev-{sev}", aria_hidden: "true", "{icon}" }
                                            div { class: "notice-body",
                                                div { class: "notice-title",
                                                    strong { "{r.title}" }
                                                    small { class: "muted", "{when}" }
                                                    if r.status == "snoozed" { span { class: "tag", "adiado" } }
                                                }
                                                if let Some(b) = &r.body { p { class: "muted clamp2", "{b}" } }
                                                div { class: "notice-actions",
                                                    if let Some(os) = &r.os_id { Link { class: "tonal", to: Route::OsDetail { id: os.clone() }, span { class: "icon", aria_hidden: "true", "open_in_new" } "Abrir OS" } }
                                                    button { class: "tonal", onclick: { let id = r.id.clone(); move |_| act((id.clone(), "done")) }, span { class: "icon", aria_hidden: "true", "check" } "Concluir" }
                                                    button { class: "tonal", onclick: { let id = r.id.clone(); move |_| act((id.clone(), "snooze")) }, span { class: "icon", aria_hidden: "true", "snooze" } "Adiar 1 dia" }
                                                    button { class: "tonal quiet", onclick: { let id = r.id.clone(); move |_| act((id.clone(), "dismiss")) }, span { class: "icon", aria_hidden: "true", "close" } "Dispensar" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub date: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub os_id: Option<String>,
}

/// Eventos de um mês ("AAAA-MM").
#[server]
pub async fn list_events(month: String, tz: String) -> Result<Vec<Event>, ServerFnError> {
    use crate::api::sb::fail;
    let first = format!("{month}-01");
    let start = days_from_civil(&first).ok_or_else(|| fail("Mês inválido."))?;
    let (y, m, _) = civil_from_days(start + 31);
    let next = format!("{y:04}-{m:02}-01");
    let (a, _) = day_range(&first, &first, &tz).ok_or_else(|| fail("Mês inválido."))?;
    let (b, _) = day_range(&next, &next, &tz).ok_or_else(|| fail("Mês inválido."))?;
    crate::api::db::Db::new().await?
        .get("calendar_events", &[
            ("select", "id,title,description,date,type,os_id".into()),
            ("and", format!("(date.gte.{a},date.lt.{b})")),
            ("order", "date.asc".into()),
        ])
        .await
}

#[server]
pub async fn create_event(title: String, description: String, when_local: String, tz: String, kind: String, os_id: Option<String>) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    let date = local_to_ts(&when_local, &tz).ok_or_else(|| fail("Data inválida."))?;
    if title.trim().is_empty() || !text_ok(&title, 200) || !text_ok(&description, 2000) {
        return Err(fail("Preencha o título."));
    }
    // O banco só aceita estes tipos (CHECK em calendar_events.type)
    if !matches!(kind.as_str(), "pickup" | "parts" | "other") {
        return Err(fail("Tipo inválido."));
    }
    if let Some(id) = &os_id {
        check_id(id)?;
    }
    let db = Db::new().await?;
    db.insert::<serde_json::Value>("calendar_events", &serde_json::json!({
        "user_id": db.tenant().await?, "title": title.trim(), "description": Some(description.trim()).filter(|d| !d.is_empty()),
        "date": date, "type": kind, "os_id": os_id,
    }))
    .await?;
    Ok(())
}

#[server]
pub async fn delete_event(id: String) -> Result<(), ServerFnError> {
    crate::api::db::Db::new().await?.delete("calendar_events", &id).await
}

const MONTHS: [&str; 12] = ["Janeiro", "Fevereiro", "Março", "Abril", "Maio", "Junho", "Julho", "Agosto", "Setembro", "Outubro", "Novembro", "Dezembro"];

/// Células da grade do mês, começando no domingo: None preenche antes do dia 1.
pub fn month_cells(month: &str) -> Vec<Option<String>> {
    let Some(first) = days_from_civil(&format!("{month}-01")) else { return vec![] };
    let lead = (first + 4).rem_euclid(7) as usize; // 1970-01-01 foi quinta
    let mut out = vec![None; lead];
    let mut d = first;
    while iso_date(d).starts_with(month) {
        out.push(Some(iso_date(d)));
        d += 1;
    }
    out
}

fn event_color(kind: Option<&str>) -> &'static str {
    match kind { Some("pickup") => "#10b981", Some("parts") => "#f59e0b", _ => "#6366f1" }
}

fn shift_month(month: &str, delta: i64) -> String {
    let d = days_from_civil(&format!("{month}-01")).unwrap_or(0) + if delta > 0 { 32 } else { -1 };
    let (y, m, _) = civil_from_days(d);
    format!("{y:04}-{m:02}")
}

#[component]
pub fn Agenda() -> Element {
    let mut month = use_signal(|| today_iso()[..7].to_string());
    let mut list = use_resource(move || list_events(month(), tz_offset()));
    let mut new = use_signal(|| None::<(String, String, String)>);
    let mut kind = use_signal(|| "other".to_string());
    let mut os_link = use_signal(|| None::<String>);
    let orders = use_resource(|| crate::api::list_service_orders(String::new(), String::new(), 0));
    let mut error = use_signal(|| None::<String>);
    let create = move |e: FormEvent| async move {
        e.prevent_default();
        let Some((t, d, w)) = new() else { return };
        match create_event(t, d, w, tz_offset(), kind(), os_link()).await {
            Ok(()) => {
                new.set(None);
                kind.set("other".into());
                os_link.set(None);
                list.restart();
            }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let remove = move |id: String| async move {
        match delete_event(id).await {
            Ok(()) => list.restart(),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let tz = tz_offset();
    let today = today_iso();
    let mut selected = use_signal(|| None::<String>);
    let mi = month().get(5..7).and_then(|m| m.parse::<usize>().ok()).unwrap_or(1).clamp(1, 12) - 1;
    let mut open_new = move |day: String| new.set(Some((String::new(), String::new(), format!("{day}T09:00"))));
    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "Agenda" } p { class: "muted sub", "Prazos e Compromissos" } }
                div { class: "cal-nav",
                    button { class: "secondary small", onclick: move |_| { month.set(today_iso()[..7].to_string()); selected.set(Some(today_iso())); }, "Hoje" }
                    div { class: "month-pill",
                        button { class: "round", aria_label: "Mês anterior", onclick: move |_| { let m = shift_month(&month(), -1); month.set(m); selected.set(None); },
                            span { class: "icon", aria_hidden: "true", "chevron_left" } }
                        strong { "{MONTHS[mi]} {month().get(..4).unwrap_or_default()}" }
                        button { class: "round", aria_label: "Próximo mês", onclick: move |_| { let m = shift_month(&month(), 1); month.set(m); selected.set(None); },
                            span { class: "icon", aria_hidden: "true", "chevron_right" } }
                    }
                    button { class: "desktop-only", onclick: move |_| open_new(selected().unwrap_or_else(today_iso)), "+ Compromisso" }
                }
            }
            button { class: "fab", aria_label: "Novo compromisso", onclick: move |_| open_new(selected().unwrap_or_else(today_iso)),
                span { class: "icon", aria_hidden: "true", "add" } span { "Novo" } }
            if let Some((t, d, w)) = new() {
                div { class: "modal-scrim", onclick: move |_| new.set(None) }
                form { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Novo compromisso", onsubmit: create,
                    h2 { "Novo compromisso" }
                    Field { label: "Título *", required: true, value: t, on_input: move |v| new.write().as_mut().unwrap().0 = v }
                    Field { label: "Quando", kind: "datetime-local", value: w, on_input: move |v| new.write().as_mut().unwrap().2 = v }
                    Area { label: "Descrição", value: d, on_input: move |v| new.write().as_mut().unwrap().1 = v }
                    label { "Tipo do Compromisso"
                        select { value: kind, onchange: move |e| kind.set(e.value()),
                            option { value: "pickup", "Retirada de Aparelho" }
                            option { value: "parts", "Chegada de Peça" }
                            option { value: "other", "Outro" }
                        }
                    }
                    label { "Vincular OS (Opcional)"
                        select { onchange: move |e| os_link.set(Some(e.value()).filter(|v| !v.is_empty())),
                            option { value: "", "Nenhuma" }
                            if let Some(Ok(list)) = &*orders.read() {
                                for o in list.iter().filter(|o| !matches!(o.status.as_str(), "Entregue" | "Pago" | "Reprovado")) {
                                    option { key: "{o.id}", value: "{o.id}", selected: os_link().as_deref() == Some(o.id.as_str()),
                                        "#{o.os_number.unwrap_or_default()} · {o.client_name} · {o.device_model}" }
                                }
                            }
                        }
                    }
                    div { class: "actions",
                        button { r#type: "submit", "Salvar" }
                        button { r#type: "button", class: "secondary", onclick: move |_| new.set(None), "Cancelar" }
                    }
                }
            }
            ErrorMsg { error: error() }
            {
                let items: Vec<(String, String, Event)> = match &*list.read() {
                    Some(Ok(i)) => i.iter().filter_map(|e| local_dt(&e.date, &tz).map(|(d, h)| (d, h, e.clone()))).collect(),
                    _ => vec![],
                };
                let day_list: Vec<(String, String, Event)> = items.iter().filter(|(d, _, _)| selected().is_none_or(|s| *d == s)).cloned().collect();
                rsx! {
                    div { class: "cal-layout",
                        div { class: "card flush cal",
                            div { class: "cal-head", for d in ["Dom", "Seg", "Ter", "Qua", "Qui", "Sex", "Sáb"] { span { key: "{d}", "{d}" } } }
                            div { class: "cal-grid",
                                for (i, cell) in month_cells(&month()).into_iter().enumerate() {
                                    match cell {
                                        None => rsx! { div { key: "e{i}", class: "cal-cell empty" } },
                                        Some(day) => {
                                            let evs: Vec<_> = items.iter().filter(|(d, _, _)| *d == day).map(|(_, _, e)| e.clone()).collect();
                                            let cls = format!("cal-cell{}{}", if day == today { " today" } else { "" }, if selected().as_deref() == Some(day.as_str()) { " sel" } else { "" });
                                            rsx! {
                                                button { key: "{day}", class: "{cls}", aria_label: "Dia {day.get(8..).unwrap_or_default()}, {evs.len()} compromisso(s)",
                                                    onclick: { let day = day.clone(); move |_| selected.set(Some(day.clone())) },
                                                    span { class: "cal-num", "{day.get(8..).unwrap_or_default().trim_start_matches('0')}" }
                                                    for e in evs.iter().take(3) {
                                                        span { key: "{e.id}", class: "cal-ev", style: "background:{event_color(e.kind.as_deref())}", "{e.title}" }
                                                    }
                                                    if evs.len() > 3 { span { class: "cal-more", "+{evs.len() - 3}" } }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        aside { class: "cal-side",
                            div { class: "between",
                                h2 { match selected() { Some(d) => format!("{}/{}", d.get(8..10).unwrap_or_default(), d.get(5..7).unwrap_or_default()), None => "Este mês".into() } }
                                if selected().is_some() { button { class: "link", onclick: move |_| selected.set(None), "Ver o mês" } }
                            }
                            match &*list.read() {
                                None => rsx! { div { class: "card skeleton" } },
                                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                                Some(Ok(_)) if day_list.is_empty() => rsx! {
                                    div { class: "empty-state card", span { class: "icon", aria_hidden: "true", "event_available" } p { "Nenhum compromisso." } }
                                },
                                Some(Ok(_)) => rsx! {
                                    div { class: "card flush",
                                        for (d, h, ev) in day_list {
                                            div { key: "{ev.id}", class: "todo-row",
                                                span { class: "dot", style: "background:{event_color(ev.kind.as_deref())}" }
                                                div { class: "todo-text",
                                                    p { "{ev.title}" }
                                                    small { class: "muted", "{d.get(8..10).unwrap_or_default()}/{d.get(5..7).unwrap_or_default()} às {h}"
                                                        if let Some(desc) = &ev.description { " · {desc}" } }
                                                }
                                                if let Some(os) = &ev.os_id { Link { class: "link-accent", to: Route::OsDetail { id: os.clone() }, "OS" } }
                                                button { class: "round danger", aria_label: "Excluir {ev.title}", onclick: { let id = ev.id.clone(); move |_| remove(id.clone()) },
                                                    span { class: "icon", aria_hidden: "true", "delete" } }
                                            }
                                        }
                                    }
                                },
                            }
                        }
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
    fn abas_de_avisos() {
        let r = |due: &str, status: &str, snooze: Option<&str>| Reminder { id: "1".into(), kind: None, severity: None, title: "t".into(), body: None,
            os_id: None, due_at: Some(due.into()), status: status.into(), snoozed_until: snooze.map(Into::into) };
        let now = "2026-12-13 10:00";
        assert_eq!(reminder_tab(&r("2026-12-12T12:00:00+00:00", "pending", None), now, "-03:00"), Some("atrasados"));
        assert_eq!(reminder_tab(&r("2026-12-14T02:00:00+00:00", "pending", None), now, "-03:00"), Some("hoje")); // 23h local
        assert_eq!(reminder_tab(&r("2026-12-15T12:00:00+00:00", "pending", None), now, "-03:00"), Some("proximos"));
        assert_eq!(reminder_tab(&r("2026-12-10T12:00:00+00:00", "snoozed", Some("2026-12-13T18:00:00+00:00")), now, "-03:00"), None);
        assert_eq!(reminder_tab(&r("2026-12-10T12:00:00+00:00", "snoozed", Some("2026-12-13T12:00:00+00:00")), now, "-03:00"), Some("hoje"));
    }

    #[test]
    fn grade_do_mes() {
        let c = month_cells("2026-12"); // 1º de dezembro de 2026 é terça
        assert_eq!(c.iter().take_while(|x| x.is_none()).count(), 2);
        assert_eq!(c.iter().flatten().count(), 31);
        assert_eq!(c.last().cloned().flatten().as_deref(), Some("2026-12-31"));
        assert_eq!(month_cells("2027-02").iter().flatten().count(), 28);
    }

    #[test]
    fn meses() {
        assert_eq!(shift_month("2025-12", 1), "2026-01");
        assert_eq!(shift_month("2025-01", -1), "2024-12");
        assert_eq!(local_to_ts("2025-12-13T09:30", "-03:00").as_deref(), Some("2025-12-13T09:30:00-03:00"));
        assert_eq!(local_to_ts("2025-12-13T25:00", "-03:00"), None);
    }
}
