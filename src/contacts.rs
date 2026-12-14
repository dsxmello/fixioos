//! Clientes e fornecedores (tabela `suppliers`, separados por `type`).
use crate::models::brl;
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub contact_name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub document: Option<String>,
    pub rg: Option<String>,
    pub address: Option<String>,
    pub website: Option<String>,
    pub category: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub cashback_balance: Option<f64>,
}

const COLS: &str = "id,name,contact_name,phone,email,document,rg,address,website,category,type,cashback_balance";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClientOs {
    pub id: String,
    pub os_number: Option<i64>,
    #[serde(default)]
    pub client_name: Option<String>,
    #[serde(default)]
    pub client_phone: Option<String>,
    #[serde(default)]
    pub client_document: Option<String>,
    #[serde(default)]
    pub device_model: Option<String>,
    pub status: String,
    #[serde(default)]
    pub total_price: Option<f64>,
    pub created_at: String,
}

fn digits(s: Option<&str>) -> String {
    s.unwrap_or_default().chars().filter(|c| c.is_ascii_digit()).collect()
}

/// Mesma regra do TS (ContactDetailsModal): nome contido num ou noutro, ou telefone/documento iguais.
/// Diferença: OS sem nome não casa com todo mundo.
pub fn is_contact_os(c: &Contact, os: &ClientOs) -> bool {
    let cn = c.name.trim().to_lowercase();
    let on = os.client_name.as_deref().unwrap_or_default().trim().to_lowercase();
    let (cp, op) = (digits(c.phone.as_deref()), digits(os.client_phone.as_deref()));
    let cd = digits(c.document.as_deref().filter(|d| !d.is_empty()).or(c.rg.as_deref()));
    let od = digits(os.client_document.as_deref());
    (!cn.is_empty() && !on.is_empty() && (on.contains(&cn) || cn.contains(&on)))
        || (!cp.is_empty() && cp == op)
        || (!cd.is_empty() && cd == od)
}

#[server]
pub async fn contact_orders(contact: Contact) -> Result<Vec<ClientOs>, ServerFnError> {
    let all: Vec<ClientOs> = crate::api::db::Db::new().await?
        .get("service_orders", &[
            ("select", "id,os_number,client_name,client_phone,client_document,device_model,status,total_price,created_at".into()),
            ("order", "created_at.desc".into()),
            ("limit", "2000".into()),
        ])
        .await?;
    Ok(all.into_iter().filter(|o| is_contact_os(&contact, o)).collect())
}

fn valid_kind(k: &str) -> bool {
    k == "CLIENT" || k == "SUPPLIER"
}

#[server]
pub async fn list_contacts(kind: String) -> Result<Vec<Contact>, ServerFnError> {
    use crate::api::{db::Db, sb::fail};
    if !valid_kind(&kind) {
        return Err(fail("Tipo inválido."));
    }
    Db::new().await?.get("suppliers", &[("select", COLS.into()), ("type", format!("eq.{kind}")), ("order", "name.asc".into())]).await
}

#[server]
pub async fn save_contact(c: Contact) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    use serde_json::json;
    let kind = c.kind.clone().unwrap_or_default();
    if !valid_kind(&kind) || c.name.trim().is_empty() || !text_ok(&c.name, 200) {
        return Err(fail("Preencha o nome."));
    }
    for v in [&c.contact_name, &c.phone, &c.email, &c.document, &c.rg, &c.website, &c.category] {
        if !text_ok(v.as_deref().unwrap_or(""), 200) {
            return Err(fail("Campo muito longo."));
        }
    }
    if !text_ok(c.address.as_deref().unwrap_or(""), 500) {
        return Err(fail("Endereço muito longo."));
    }
    let db = Db::new().await?;
    // Saldo de cashback não é editado aqui: só muda pela entrega/PDV.
    let body = json!({
        "name": c.name.trim(), "contact_name": opt(&c.contact_name), "phone": opt(&c.phone),
        "email": opt(&c.email), "document": opt(&c.document), "rg": opt(&c.rg), "address": opt(&c.address),
        "website": opt(&c.website), "category": opt(&c.category), "type": kind,
    });
    if c.id.is_empty() {
        let mut body = body;
        body["user_id"] = json!(db.tenant().await?);
        db.insert::<serde_json::Value>("suppliers", &body).await?;
    } else {
        db.patch("suppliers", &c.id, &body).await?;
    }
    Ok(())
}

#[server]
pub async fn delete_contact(id: String) -> Result<(), ServerFnError> {
    crate::api::db::Db::new().await?.delete("suppliers", &id).await
}

#[component]
pub fn Clients() -> Element {
    rsx! { Contacts { kind: "CLIENT" } }
}

#[component]
pub fn Suppliers() -> Element {
    rsx! { Contacts { kind: "SUPPLIER" } }
}

#[component]
fn Contacts(kind: &'static str) -> Element {
    let client = kind == "CLIENT";
    let mut list = use_resource(move || list_contacts(kind.to_string()));
    let mut search = use_signal(String::new);
    let mut editing = use_signal(|| None::<Contact>);
    let mut viewing = use_signal(|| None::<Contact>);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let save = move |e: FormEvent| async move {
        e.prevent_default();
        let Some(c) = editing() else { return };
        busy.set(true);
        match save_contact(c).await {
            Ok(()) => {
                editing.set(None);
                error.set(None);
                list.restart();
            }
            Err(err) => error.set(Some(crate::ui::clean_err(&err))),
        }
        busy.set(false);
    };
    let confirm = crate::ui::use_confirm();
    let remove = move |id: String| {
        confirm.delete("Excluir cadastro?", "Essa ação não pode ser desfeita.", move || {
            let id = id.clone();
            spawn(async move {
                if let Err(err) = delete_contact(id).await {
                    error.set(Some(crate::ui::clean_err(&err)));
                } else {
                    editing.set(None);
                    list.restart();
                }
            });
        });
    };

    let q = search().to_lowercase();
    let title = if client { "Clientes" } else { "Fornecedores" };

    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "{title}" }
                    p { class: "muted sub", if client { "Gerencie os clientes da sua assistência técnica e acompanhe o histórico de OS." } else { "Gerencie parceiros de peças e contatos de compra da sua assistência." } } }
            }
            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Tipo de cadastro",
                Link { class: if client { "chip active" } else { "chip" }, to: crate::Route::Clients {}, "Clientes" }
                Link { class: if client { "chip" } else { "chip active" }, to: crate::Route::Suppliers {}, "Fornecedores" }
            }
            button { class: "fab", aria_label: "Novo cadastro", onclick: move |_| editing.set(Some(Contact { kind: Some(kind.into()), ..Default::default() })),
                span { class: "icon", aria_hidden: "true", "add" } span { if client { "Novo Cliente" } else { "Novo Fornecedor" } } }
            if let Some(c) = viewing() {
                ContactProfile { key: "{c.id}", contact: c.clone(), client,
                    on_close: move |_| viewing.set(None),
                    on_edit: move |c: Contact| { viewing.set(None); editing.set(Some(c)); } }
            }
            if let Some(c) = editing() {
                div { class: "modal-scrim", onclick: move |_| editing.set(None) }
                form { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Cadastro", onsubmit: save,
                    h2 { if c.id.is_empty() { "Novo cadastro" } else { "Editar cadastro" } }
                    Field { label: "Nome *", required: true, value: c.name.clone(), on_input: move |v| editing.write().as_mut().unwrap().name = v }
                    div { class: "row",
                        Field { label: "Telefone / WhatsApp", kind: "tel", value: s(&c.phone), on_input: move |v| editing.write().as_mut().unwrap().phone = Some(v) }
                        Field { label: "E-mail", kind: "email", value: s(&c.email), on_input: move |v| editing.write().as_mut().unwrap().email = Some(v) }
                    }
                    div { class: "row",
                        Field { label: if client { "CPF / CNPJ" } else { "CNPJ" }, value: s(&c.document), on_input: move |v| editing.write().as_mut().unwrap().document = Some(v) }
                        if client {
                            Field { label: "RG", value: s(&c.rg), on_input: move |v| editing.write().as_mut().unwrap().rg = Some(v) }
                        } else {
                            Field { label: "Pessoa de contato", value: s(&c.contact_name), on_input: move |v| editing.write().as_mut().unwrap().contact_name = Some(v) }
                        }
                    }
                    Field { label: "Endereço", value: s(&c.address), on_input: move |v| editing.write().as_mut().unwrap().address = Some(v) }
                    div { class: "row",
                        Field { label: "Categoria", value: s(&c.category), on_input: move |v| editing.write().as_mut().unwrap().category = Some(v) }
                        if !client {
                            Field { label: "Site", kind: "url", value: s(&c.website), on_input: move |v| editing.write().as_mut().unwrap().website = Some(v) }
                        }
                    }
                    if client && c.cashback_balance.unwrap_or(0.0) > 0.0 {
                        p { class: "muted", "Saldo de cashback: {brl(c.cashback_balance.unwrap_or(0.0))}" }
                    }
                    ErrorMsg { error: error() }
                    div { class: "actions",
                        button { r#type: "submit", disabled: busy(), "Salvar" }
                        button { r#type: "button", class: "secondary", onclick: move |_| editing.set(None), "Cancelar" }
                        if !c.id.is_empty() {
                            button { r#type: "button", class: "link", onclick: move |_| remove(c.id.clone()), "Excluir" }
                        }
                    }
                }
            }
            div { class: "searchbar",
                span { class: "icon", aria_hidden: "true", "search" }
                input { r#type: "search", placeholder: "Buscar {title.to_lowercase()}...", aria_label: "Buscar por nome, telefone ou documento",
                    value: search, oninput: move |e| search.set(e.value()) }
            }
            match &*list.read() {
                None => rsx! { div { class: "contact-grid", for i in 0..6 { div { key: "{i}", class: "card skeleton" } } } },
                Some(Err(err)) => rsx! { p { class: "error", "{crate::ui::clean_err(err)}" } },
                Some(Ok(items)) => {
                    let shown: Vec<&Contact> = items.iter().filter(|c| {
                        q.is_empty() || [Some(&c.name), c.phone.as_ref(), c.document.as_ref(), c.email.as_ref()]
                            .into_iter().flatten().any(|v| v.to_lowercase().contains(&q))
                    }).collect();
                    rsx! {
                        if shown.is_empty() {
                            div { class: "empty-state card", span { class: "icon", aria_hidden: "true", if client { "group" } else { "store" } } p { "Nenhum cadastro encontrado." } }
                        }
                        ul { class: "contact-grid",
                            for c in shown {
                                {
                                    let phone: String = c.phone.clone().unwrap_or_default().chars().filter(|d| d.is_ascii_digit()).collect();
                                    let initial = c.name.trim().chars().next().map(|x| x.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
                                    let line = match (&c.contact_name, client) {
                                        (Some(n), false) if !n.is_empty() && *n != c.name => n.clone(),
                                        _ => c.phone.clone().filter(|p| !p.is_empty()).unwrap_or_else(|| "Sem telefone".into()),
                                    };
                                    rsx! {
                                        li { key: "{c.id}", class: "contact-card",
                                            button { class: "contact-main", onclick: { let c = c.clone(); move |_| viewing.set(Some(c.clone())) },
                                                span { class: "avatar", aria_hidden: "true", "{initial}" }
                                                span { class: "todo-text",
                                                    strong { "{c.name}" }
                                                    small { class: "muted", "{line}"
                                                        if c.cashback_balance.unwrap_or(0.0) > 0.0 { span { class: "pos", " · {brl(c.cashback_balance.unwrap_or(0.0))} cashback" } } }
                                                }
                                            }
                                            if !phone.is_empty() {
                                                a { class: "wa-btn", href: "https://wa.me/{crate::public::wa_phone(&phone)}", target: "_blank", rel: "noopener noreferrer", aria_label: "WhatsApp de {c.name}",
                                                    span { class: "icon", aria_hidden: "true", "chat" } }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Perfil do cliente com histórico de OS (ContactDetailsModal do TS).
#[component]
fn ContactProfile(contact: Contact, client: bool, on_close: EventHandler<()>, on_edit: EventHandler<Contact>) -> Element {
    let nav = navigator();
    let orders = use_resource({
        let c = contact.clone();
        move || contact_orders(c.clone())
    });
    let c = contact.clone();
    let initial = c.name.trim().chars().next().map(|x| x.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    let list = match &*orders.read() { Some(Ok(o)) => o.clone(), _ => vec![] };
    let spent: f64 = list.iter().map(|o| o.total_price.unwrap_or(0.0)).sum();
    let not = |v: &Option<String>| v.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Não informado".into());
    // Nova OS já com o cliente (a tela da OS nova lê fx_os_prefill uma vez)
    let new_os = {
        let c = c.clone();
        move |_| {
            let mut d = crate::models::NewOs::default();
            d.client_name = c.name.clone();
            d.client_phone = c.phone.clone().unwrap_or_default();
            d.client_document = c.document.clone().filter(|x| !x.is_empty()).or(c.rg.clone()).unwrap_or_default();
            d.client_address = c.address.clone().unwrap_or_default();
            if let Ok(js) = serde_json::to_string(&serde_json::to_string(&d).unwrap_or_default()) {
                document::eval(&format!("sessionStorage.setItem('fx_os_prefill', {js});"));
            }
            nav.push(crate::Route::OsNew {});
        }
    };
    rsx! {
        div { class: "modal-scrim", onclick: move |_| on_close.call(()) }
        div { class: "card form sheet profile", role: "dialog", aria_modal: "true", aria_label: "Perfil de {c.name}",
            div { class: "between",
                h2 { if client { "Perfil do Cliente & Histórico de OS" } else { "Fornecedor" } }
                button { r#type: "button", class: "round", aria_label: "Fechar", onclick: move |_| on_close.call(()), span { class: "icon", aria_hidden: "true", "close" } }
            }
            div { class: "profile-head",
                span { class: "avatar", aria_hidden: "true", "{initial}" }
                div { class: "todo-text", p { "{c.name}" } small { class: "muted", "{not(&c.phone)}" } }
                button { r#type: "button", class: "secondary small", onclick: { let c = c.clone(); move |_| on_edit.call(c.clone()) }, span { class: "icon", aria_hidden: "true", "edit" } " Editar" }
                if client { button { r#type: "button", class: "small", onclick: new_os, span { class: "icon", aria_hidden: "true", "add" } " Nova OS" } }
            }
            if client {
                div { class: "profile-metrics",
                    div { class: "metric-ok", div { class: "between", small { class: "cap", "Saldo Cashback" } span { class: "icon", aria_hidden: "true", "savings" } } strong { "{brl(c.cashback_balance.unwrap_or(0.0))}" } }
                    div { class: "metric-accent", div { class: "between", small { class: "cap", "Ordens de Serviço" } span { class: "icon", aria_hidden: "true", "receipt_long" } } strong { "{list.len()} " if list.len() == 1 { "OS" } else { "OSs" } } }
                    div { class: "metric-plain", div { class: "between", small { class: "cap", "Total Gasto" } span { class: "icon", aria_hidden: "true", "payments" } } strong { "{brl(spent)}" } }
                }
            }
            div { class: "profile-data",
                small { class: "cap", "Dados do Contato" }
                div { class: "profile-grid",
                    span { "Telefone: " strong { "{not(&c.phone)}" } }
                    span { "CPF/RG: " strong { "{not(&c.document.clone().filter(|d| !d.is_empty()).or(c.rg.clone()))}" } }
                    span { "E-mail: " strong { "{not(&c.email)}" } }
                    span { "Categoria: " strong { "{c.category.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| \"Geral\".into())}" } }
                }
                if let Some(a) = c.address.as_ref().filter(|a| !a.is_empty()) { span { "Endereço: " strong { "{a}" } } }
            }
            if client {
                small { class: "cap", span { class: "icon accent", aria_hidden: "true", "history" } " Histórico de OSs ({list.len()})" }
                match &*orders.read() {
                    None => rsx! { p { class: "muted center", "Carregando ordens de serviço..." } },
                    Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(e)}" } },
                    Some(Ok(_)) if list.is_empty() => rsx! { p { class: "muted center", "Nenhuma OS deste cliente ainda." } },
                    Some(Ok(_)) => rsx! {
                        div { class: "card flush profile-os",
                            for o in list.iter() {
                                Link { key: "{o.id}", class: "todo-row", to: crate::Route::OsDetail { id: o.id.clone() },
                                    span { class: "icon tile", aria_hidden: "true", "{crate::models::device_icon(o.device_model.as_deref().unwrap_or_default())}" }
                                    div { class: "todo-text",
                                        p { "{o.device_model.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| \"Aparelho não informado\".into())}" }
                                        small { class: "muted", "#{o.os_number.unwrap_or_default()} · {crate::models::date_br(&o.created_at)}" }
                                    }
                                    span { class: "status-pill {crate::os::status_class(&o.status)}", "{o.status}" }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    #[test]
    fn os_do_cliente() {
        let c = Contact { name: "Maria Silva".into(), phone: Some("(11) 99999-0000".into()), ..Default::default() };
        let os = |n: &str, p: &str| ClientOs { id: "1".into(), os_number: None, client_name: Some(n.into()), client_phone: Some(p.into()),
            client_document: None, device_model: None, status: "Pendente".into(), total_price: None, created_at: String::new() };
        assert!(is_contact_os(&c, &os("maria silva", "")));
        assert!(is_contact_os(&c, &os("Outra", "11999990000")));
        assert!(!is_contact_os(&c, &os("", "")));
        assert!(!is_contact_os(&c, &os("João", "11888880000")));
    }
}
