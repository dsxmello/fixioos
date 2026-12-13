//! Páginas públicas do cliente final: acompanhamento da OS e aprovação do orçamento.
//! O servidor chama as RPCs públicas e repassa ao navegador só o que o cliente pode ver
//! (a RPC devolve a OS inteira, inclusive senha do aparelho e documentos).
use crate::models::{brl, date_br};
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PublicItem {
    pub name: Option<String>,
    pub price: Option<f64>,
    pub quantity: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PublicHistory {
    pub date: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PublicOs {
    pub os_number: Option<i64>,
    pub status: String,
    pub client_first_name: String,
    pub device_model: Option<String>,
    pub defect_reported: Option<String>,
    pub technical_report: Option<String>,
    pub total_price: Option<f64>,
    pub approved_by_client: Option<bool>,
    pub warranty: Option<String>,
    pub estimated_time: Option<String>,
    pub public_notes: Option<String>,
    pub photos: Vec<String>,
    pub cashback_earn: Option<f64>,
    pub items: Vec<PublicItem>,
    pub history: Vec<PublicHistory>,
    pub store_name: Option<String>,
    pub store_whatsapp: Option<String>,
    pub store_address: Option<String>,
    pub store_logo: Option<String>,
}

impl PublicOs {
    pub fn can_approve(&self) -> bool {
        self.status == "Orçado" && self.approved_by_client != Some(true)
    }
}

fn valid_token(t: &str) -> bool {
    (6..=64).contains(&t.len()) && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(feature = "server")]
async fn fetch_public(token: &str) -> Result<Option<(PublicOs, serde_json::Value)>, ServerFnError> {
    use crate::api::sb::*;
    use reqwest::Method;
    use serde_json::{Value, json};
    if !valid_token(token) {
        return Ok(None);
    }
    let v: Value = json(req(Method::POST, "/rest/v1/rpc/get_os_by_token", None)?.json(&json!({ "p_token": token }))).await?;
    if v.is_null() {
        return Ok(None);
    }
    let owner = v["user_id"].as_str().unwrap_or_default().to_string();
    let store: Value = if is_uuid(&owner) {
        json(req(Method::POST, "/rest/v1/rpc/get_public_store_by_owner", None)?.json(&json!({ "p_user_id": owner })))
            .await
            .unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    let s = |v: &Value, k: &str| v[k].as_str().filter(|x| !x.is_empty()).map(str::to_string);
    let os = PublicOs {
        os_number: v["os_number"].as_i64(),
        status: s(&v, "status").unwrap_or_default(),
        // Só o primeiro nome: a página é acessível a quem tiver o link
        client_first_name: s(&v, "client_name").unwrap_or_default().split_whitespace().next().unwrap_or_default().to_string(),
        device_model: s(&v, "device_model"),
        defect_reported: s(&v, "defect_reported"),
        technical_report: s(&v, "technical_report"),
        total_price: v["total_price"].as_f64(),
        approved_by_client: v["approved_by_client"].as_bool(),
        warranty: s(&v, "warranty"),
        estimated_time: s(&v, "estimated_time"),
        public_notes: s(&v, "public_notes"),
        photos: serde_json::from_value(v["photos"].clone()).unwrap_or_default(),
        cashback_earn: v["cashback_earn"].as_f64(),
        items: serde_json::from_value(v["items"].clone()).unwrap_or_default(),
        history: serde_json::from_value(v["history"].clone()).unwrap_or_default(),
        store_name: s(&store, "store_name"),
        store_whatsapp: s(&store, "whatsapp").or(s(&store, "phone")),
        store_address: s(&store, "address"),
        store_logo: s(&store, "logo_url"),
    };
    Ok(Some((os, v)))
}

#[server]
pub async fn track_os(token: String) -> Result<Option<PublicOs>, ServerFnError> {
    Ok(fetch_public(&token).await?.map(|(os, _)| os))
}

/// Aprovação/recusa pelo cliente. Só vale para orçamento ainda não aprovado
/// (a RPC aceitaria mudar o status de qualquer OS com o link).
#[server]
pub async fn answer_quote(token: String, approved: bool) -> Result<(), ServerFnError> {
    use crate::api::sb::*;
    use reqwest::Method;
    let (os, raw) = fetch_public(&token).await?.ok_or_else(|| fail("Orçamento não encontrado."))?;
    if !os.can_approve() {
        return Err(fail("Este orçamento já foi respondido."));
    }
    send(req(Method::POST, "/rest/v1/rpc/approve_os", None)?.json(&serde_json::json!({ "p_token": token, "p_approved": approved }))).await?;
    // Avisa a loja por push (falha no push não desfaz a resposta do cliente)
    if let (Some(owner), Some(id)) = (raw["user_id"].as_str(), raw["id"].as_str()) {
        let title = if approved { "Orçamento aprovado!" } else { "Orçamento recusado" };
        let body = format!("A OS #{} de {} foi {} pelo cliente.", os.os_number.unwrap_or_default(), os.client_first_name, if approved { "APROVADA" } else { "RECUSADA" });
        let _ = crate::push::srv::send_to_user(owner, title, &body, &format!("/os/{id}")).await;
    }
    Ok(())
}

/// Só dígitos, com DDI 55 quando faltar (links do WhatsApp).
pub fn wa_phone(p: &str) -> String {
    let d: String = p.chars().filter(char::is_ascii_digit).collect();
    if d.len() <= 11 && !d.is_empty() { format!("55{d}") } else { d }
}

/// Codifica texto para usar em URL (RFC 3986).
pub fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[component]
pub fn Tracking(token: String) -> Element {
    let mut data = use_resource({
        let token = token.clone();
        move || track_os(token.clone())
    });
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let answer = use_callback(move |approved: bool| {
        let token = token.clone();
        spawn(async move {
            busy.set(true);
            match answer_quote(token, approved).await {
                Ok(()) => data.restart(),
                Err(e) => error.set(Some(crate::ui::clean_err(&e))),
            }
            busy.set(false);
        });
    });

    rsx! {
        main { class: "page narrow public",
            match &*data.read() {
                None => rsx! { p { "Carregando…" } },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(None)) => rsx! { section { class: "card", h1 { "Link inválido" } p { "Não encontramos esta ordem de serviço." } } },
                Some(Ok(Some(os))) => rsx! {
                    header { class: "store-head",
                        if let Some(logo) = &os.store_logo { img { src: "{logo}", alt: "", class: "logo" } }
                        strong { "{os.store_name.clone().unwrap_or_else(|| \"Assistência técnica\".into())}" }
                    }
                    section { class: "card",
                        p { class: "muted", "Olá, {os.client_first_name}!" }
                        div { class: "os-head",
                            h1 { "OS #{os.os_number.unwrap_or_default()}" }
                            span { class: "badge", "{os.status}" }
                        }
                        dl { class: "facts",
                            if let Some(v) = &os.device_model { dt { "Aparelho" } dd { "{v}" } }
                            if let Some(v) = &os.defect_reported { dt { "Defeito" } dd { "{v}" } }
                            if let Some(v) = &os.technical_report { dt { "Laudo" } dd { "{v}" } }
                            if let Some(v) = &os.estimated_time { dt { "Prazo" } dd { "{v}" } }
                            if let Some(v) = &os.warranty { dt { "Garantia" } dd { "{v}" } }
                            if let Some(v) = &os.public_notes { dt { "Observações" } dd { "{v}" } }
                        }
                    }
                    section { class: "card",
                        h2 { "Orçamento" }
                        for (i, it) in os.items.iter().enumerate() {
                            div { key: "{i}", class: "item-row",
                                span { "{it.quantity.unwrap_or(1.0)}× {it.name.clone().unwrap_or_default()}" }
                                span { "{brl(it.price.unwrap_or(0.0) * it.quantity.unwrap_or(1.0))}" }
                            }
                        }
                        p { class: "total", "Total: {brl(os.total_price.unwrap_or(0.0))}" }
                        if let Some(c) = os.cashback_earn.filter(|c| *c > 0.0) {
                            p { class: "ok", "Você ganha {brl(c)} de cashback ao pagar." }
                        }
                        if os.can_approve() {
                            div { class: "actions",
                                button { disabled: busy(), onclick: move |_| answer(true), "Aprovar orçamento" }
                                button { class: "secondary", disabled: busy(), onclick: move |_| answer(false), "Recusar" }
                            }
                        }
                        if let Some(e) = error() { p { class: "error", role: "alert", "{crate::ui::clean_err(&e)}" } }
                    }
                    if !os.photos.is_empty() {
                        section { class: "card",
                            h2 { "Fotos" }
                            div { class: "photos",
                                for url in os.photos.iter() { img { key: "{url}", src: "{url}", alt: "Foto do aparelho", loading: "lazy" } }
                            }
                        }
                    }
                    section { class: "card",
                        h2 { "Andamento" }
                        ol { class: "timeline",
                            for (i, h) in os.history.iter().enumerate() {
                                li { key: "{i}",
                                    strong { "{h.title.clone().unwrap_or_default()}" }
                                    span { class: "muted", " · {h.date.as_deref().map(date_br).unwrap_or_default()}" }
                                    if let Some(d) = &h.description { p { "{d}" } }
                                }
                            }
                        }
                    }
                    if let Some(w) = &os.store_whatsapp {
                        a { class: "btn", href: "https://wa.me/{wa_phone(w)}", target: "_blank", rel: "noopener noreferrer", "Falar com a loja no WhatsApp" }
                    }
                    if let Some(a) = &os.store_address { p { class: "muted", "{a}" } }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utilidades() {
        assert_eq!(wa_phone("(11) 98765-4321"), "5511987654321");
        assert_eq!(wa_phone("5511987654321"), "5511987654321");
        assert_eq!(url_encode("Olá, OS #1"), "Ol%C3%A1%2C%20OS%20%231");
        assert!(valid_token("abc123xyz") && !valid_token("a b c d e f") && !valid_token("x"));
    }
}
