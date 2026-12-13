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

#[component]
pub fn Notices() -> Element {
    let mut list = use_resource(list_reminders);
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
    rsx! {
        main { class: "page narrow",
            header { class: "page-head",
                div { h1 { "Avisos" } p { class: "muted sub", "Acompanhe tudo o que acontece na sua assistência." } }
                button { onclick: move |_| new.set(Some((String::new(), String::new(), format!("{}T09:00", today_iso())))), "+ Lembrete" }
            }
            if let Some((t, b, d)) = new() {
                form { class: "card form", onsubmit: create,
                    Field { label: "Título *", required: true, value: t, on_input: move |v| new.write().as_mut().unwrap().0 = v }
                    Area { label: "Detalhes", value: b, on_input: move |v| new.write().as_mut().unwrap().1 = v }
                    Field { label: "Quando", kind: "datetime-local", value: d, on_input: move |v| new.write().as_mut().unwrap().2 = v }
                    div { class: "actions",
                        button { r#type: "submit", "Salvar" }
                        button { r#type: "button", class: "secondary", onclick: move |_| new.set(None), "Cancelar" }
                    }
                }
            }
            crate::push::PushToggle {}
            ErrorMsg { error: error() }
            match &*list.read() {
                None => rsx! { p { "Carregando…" } },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(items)) if items.is_empty() => rsx! { p { class: "muted", "Tudo em dia. Nenhum aviso pendente." } },
                Some(Ok(items)) => rsx! {
                    ul { class: "os-list single",
                        for r in items.iter() {
                            li { key: "{r.id}", class: "card sev-{r.severity.clone().unwrap_or_default()}",
                                div { class: "os-head",
                                    strong { "{r.title}" }
                                    span { class: "muted", "{r.due_at.as_deref().map(short_dt).unwrap_or_default()}" }
                                }
                                if let Some(b) = &r.body { p { "{b}" } }
                                if r.status == "snoozed" { p { class: "muted", "Adiado até {r.snoozed_until.as_deref().map(short_dt).unwrap_or_default()}" } }
                                div { class: "actions",
                                    if let Some(os) = &r.os_id { Link { class: "btn", to: Route::OsDetail { id: os.clone() }, "Abrir OS" } }
                                    button { onclick: { let id = r.id.clone(); move |_| act((id.clone(), "done")) }, "Concluir" }
                                    button { class: "secondary", onclick: { let id = r.id.clone(); move |_| act((id.clone(), "snooze")) }, "Adiar 1 dia" }
                                    button { class: "link", onclick: { let id = r.id.clone(); move |_| act((id.clone(), "dismiss")) }, "Dispensar" }
                                }
                            }
                        }
                    }
                },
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
pub async fn create_event(title: String, description: String, when_local: String, tz: String) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    let date = local_to_ts(&when_local, &tz).ok_or_else(|| fail("Data inválida."))?;
    if title.trim().is_empty() || !text_ok(&title, 200) || !text_ok(&description, 2000) {
        return Err(fail("Preencha o título."));
    }
    let db = Db::new().await?;
    db.insert::<serde_json::Value>("calendar_events", &serde_json::json!({
        "user_id": db.tenant().await?, "title": title.trim(), "description": Some(description.trim()).filter(|d| !d.is_empty()),
        "date": date, "type": "event",
    }))
    .await?;
    Ok(())
}

#[server]
pub async fn delete_event(id: String) -> Result<(), ServerFnError> {
    crate::api::db::Db::new().await?.delete("calendar_events", &id).await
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
    let mut error = use_signal(|| None::<String>);
    let create = move |e: FormEvent| async move {
        e.prevent_default();
        let Some((t, d, w)) = new() else { return };
        match create_event(t, d, w, tz_offset()).await {
            Ok(()) => {
                new.set(None);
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
    rsx! {
        main { class: "page narrow",
            header { class: "page-head",
                div { h1 { "Agenda" } p { class: "muted sub", "Prazos e Compromissos" } }
                button { onclick: move |_| new.set(Some((String::new(), String::new(), format!("{}T09:00", today_iso())))), "+ Compromisso" }
            }
            if let Some((t, d, w)) = new() {
                form { class: "card form", onsubmit: create,
                    Field { label: "Título *", required: true, value: t, on_input: move |v| new.write().as_mut().unwrap().0 = v }
                    Field { label: "Quando", kind: "datetime-local", value: w, on_input: move |v| new.write().as_mut().unwrap().2 = v }
                    Area { label: "Descrição", value: d, on_input: move |v| new.write().as_mut().unwrap().1 = v }
                    div { class: "actions",
                        button { r#type: "submit", "Salvar" }
                        button { r#type: "button", class: "secondary", onclick: move |_| new.set(None), "Cancelar" }
                    }
                }
            }
            nav { class: "pager",
                button { class: "secondary", onclick: move |_| { let m = shift_month(&month(), -1); month.set(m) }, "← Anterior" }
                strong { "{month().get(5..7).unwrap_or_default()}/{month().get(..4).unwrap_or_default()}" }
                button { class: "secondary", onclick: move |_| { let m = shift_month(&month(), 1); month.set(m) }, "Próximo →" }
            }
            ErrorMsg { error: error() }
            match &*list.read() {
                None => rsx! { p { "Carregando…" } },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(items)) if items.is_empty() => rsx! { p { class: "muted", "Nenhum compromisso neste mês." } },
                Some(Ok(items)) => rsx! {
                    ul { class: "tx-list",
                        for ev in items.iter() {
                            li { key: "{ev.id}",
                                span { strong { "{short_dt(&ev.date)} " } "{ev.title}"
                                    if let Some(d) = &ev.description { br {} small { class: "muted", "{d}" } } }
                                if let Some(os) = &ev.os_id { Link { to: Route::OsDetail { id: os.clone() }, "OS" } } else { span {} }
                                button { class: "link", onclick: { let id = ev.id.clone(); move |_| remove(id.clone()) }, "Excluir" }
                            }
                        }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meses() {
        assert_eq!(shift_month("2025-12", 1), "2026-01");
        assert_eq!(shift_month("2025-01", -1), "2024-12");
        assert_eq!(local_to_ts("2025-12-13T09:30", "-03:00").as_deref(), Some("2025-12-13T09:30:00-03:00"));
        assert_eq!(local_to_ts("2025-12-13T25:00", "-03:00"), None);
    }
}
