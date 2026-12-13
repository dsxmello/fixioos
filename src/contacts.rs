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
    let remove = move |id: String| async move {
        if let Err(err) = delete_contact(id).await {
            error.set(Some(crate::ui::clean_err(&err)));
        } else {
            editing.set(None);
            list.restart();
        }
    };

    let q = search().to_lowercase();
    let title = if client { "Clientes" } else { "Fornecedores" };

    rsx! {
        main { class: "page",
            header { class: "page-head",
                h1 { "{title}" }
                button { class: "desktop-only", onclick: move |_| editing.set(Some(Contact { kind: Some(kind.into()), ..Default::default() })), "+ Novo" }
            }
            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Tipo de cadastro",
                Link { class: if client { "chip active" } else { "chip" }, to: crate::Route::Clients {}, "Clientes" }
                Link { class: if client { "chip" } else { "chip active" }, to: crate::Route::Suppliers {}, "Fornecedores" }
            }
            button { class: "fab", aria_label: "Novo cadastro", onclick: move |_| editing.set(Some(Contact { kind: Some(kind.into()), ..Default::default() })),
                span { class: "icon", aria_hidden: "true", "add" } span { "Novo" } }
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
                                            button { class: "contact-main", onclick: { let c = c.clone(); move |_| editing.set(Some(c.clone())) },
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
