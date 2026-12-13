//! Painel da plataforma: lojas cadastradas e erros recentes. As RPCs conferem
//! is_platform_admin() no banco; aqui só exibimos.
use crate::models::date_br;
use crate::ui::short_dt;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tenant {
    pub user_id: String,
    pub email: Option<String>,
    pub store_name: Option<String>,
    pub store_slug: Option<String>,
    pub signed_up_at: Option<String>,
    pub last_sign_in_at: Option<String>,
    pub os_last_30d: Option<i64>,
    pub showcase_items: Option<i64>,
    pub last_os_at: Option<String>,
    pub errors_last_7d: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppError {
    pub id: i64,
    pub created_at: String,
    pub email: Option<String>,
    pub message: Option<String>,
    pub url: Option<String>,
    pub release: Option<String>,
}

#[server]
pub async fn admin_data() -> Result<(Vec<Tenant>, Vec<AppError>), ServerFnError> {
    let db = crate::api::db::Db::new().await?;
    let tenants: Vec<Tenant> = db.rpc("admin_list_tenants", &serde_json::json!({})).await?;
    let errors: Vec<AppError> = db.rpc("admin_recent_errors", &serde_json::json!({ "p_limit": 100 })).await?;
    Ok((tenants, errors))
}

#[component]
pub fn Admin() -> Element {
    let data = use_resource(admin_data);
    let mut tab = use_signal(|| "lojistas");
    let mut search = use_signal(String::new);
    let q = search().to_lowercase();
    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "Admin da Plataforma" } p { class: "muted sub", "Lojistas e saúde do FixioOS." } }
            }
            match &*data.read() {
                None => rsx! { div { class: "fin-cards", for i in 0..4 { div { key: "{i}", class: "card skeleton" } } } },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok((tenants, errors))) => {
                    let active = tenants.iter().filter(|t| t.os_last_30d.unwrap_or(0) > 0).count();
                    let showcase = tenants.iter().filter(|t| t.showcase_items.unwrap_or(0) > 0).count();
                    let shown: Vec<&Tenant> = tenants.iter().filter(|t| q.is_empty()
                        || [&t.email, &t.store_name, &t.store_slug].iter().any(|v| v.as_deref().unwrap_or_default().to_lowercase().contains(&q))).collect();
                    rsx! {
                        div { class: "kpis",
                            for (label, value) in [("Lojistas", tenants.len()), ("Ativos (OS em 30 dias)", active), ("Com vitrine", showcase), ("Erros recentes", errors.len())] {
                                div { key: "{label}", class: "card kpi", small { class: "muted", "{label}" } strong { "{value}" } }
                            }
                        }
                        nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Admin",
                            for (k, label) in [("lojistas", "Lojistas"), ("erros", "Erros")] {
                                button { role: "tab", aria_selected: tab() == k, class: if tab() == k { "chip active" } else { "chip" }, onclick: move |_| tab.set(k), "{label}" }
                            }
                        }
                        if tab() == "lojistas" {
                            div { class: "searchbar",
                                span { class: "icon", aria_hidden: "true", "search" }
                                input { r#type: "search", placeholder: "Buscar por e-mail, loja ou slug", aria_label: "Buscar lojista", value: search, oninput: move |e| search.set(e.value()) }
                            }
                            if shown.is_empty() { p { class: "muted center", "Nenhum lojista encontrado." } }
                            ul { class: "os-list single",
                                for t in shown {
                                    li { key: "{t.user_id}", class: "card tenant",
                                        div { class: "between",
                                            div { class: "todo-text",
                                                p { "{t.store_name.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| \"Sem nome\".into())}" }
                                                small { class: "muted", "{t.email.clone().unwrap_or_default()}" }
                                            }
                                            if let Some(s) = &t.store_slug {
                                                a { class: "link-accent", href: "/store/{s}", target: "_blank", rel: "noopener noreferrer", "Ver vitrine ↗" }
                                            }
                                        }
                                        div { class: "tenant-facts",
                                            span { "Cadastro: {t.signed_up_at.as_deref().map(date_br).unwrap_or_default()}" }
                                            span { "Último acesso: {t.last_sign_in_at.as_deref().map(date_br).unwrap_or_default()}" }
                                            span { "OS (30 dias): " b { "{t.os_last_30d.unwrap_or(0)}" } }
                                            span { "Vitrine: " b { "{t.showcase_items.unwrap_or(0)}" } " itens" }
                                            span { class: if t.errors_last_7d.unwrap_or(0) > 0 { "warn-text" } else { "" }, "Erros (7 dias): {t.errors_last_7d.unwrap_or(0)}" }
                                        }
                                    }
                                }
                            }
                        } else {
                            if errors.is_empty() { p { class: "muted center", "Nenhum erro recente." } }
                            div { class: "card flush",
                                for e in errors.iter() {
                                    div { key: "{e.id}", class: "todo-row",
                                        span { class: "icon sev sev-urgent", aria_hidden: "true", "warning" }
                                        div { class: "todo-text",
                                            p { "{e.message.clone().unwrap_or_default()}" }
                                            small { class: "muted", "{short_dt(&e.created_at)} · {e.email.clone().unwrap_or_default()} · {e.url.clone().unwrap_or_default()}" }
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
