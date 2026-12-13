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
    rsx! {
        main { class: "page",
            h1 { "Admin da plataforma" }
            match &*data.read() {
                None => rsx! { p { "Carregando…" } },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok((tenants, errors))) => rsx! {
                    section { class: "card",
                        h2 { "Lojas ({tenants.len()})" }
                        div { class: "table-wrap",
                            table {
                                thead { tr { th { "Loja" } th { "E-mail" } th { "Cadastro" } th { "Último acesso" } th { "OS 30d" } th { "Erros 7d" } } }
                                tbody {
                                    for t in tenants.iter() {
                                        tr { key: "{t.user_id}",
                                            td { "{t.store_name.clone().unwrap_or_default()}" if let Some(s) = &t.store_slug { br {} small { class: "muted", "/store/{s}" } } }
                                            td { "{t.email.clone().unwrap_or_default()}" }
                                            td { "{t.signed_up_at.as_deref().map(date_br).unwrap_or_default()}" }
                                            td { "{t.last_sign_in_at.as_deref().map(date_br).unwrap_or_default()}" }
                                            td { "{t.os_last_30d.unwrap_or(0)}" }
                                            td { "{t.errors_last_7d.unwrap_or(0)}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    section { class: "card",
                        h2 { "Erros recentes" }
                        ul { class: "tx-list",
                            for e in errors.iter() {
                                li { key: "{e.id}",
                                    span { strong { "{short_dt(&e.created_at)} " } "{e.message.clone().unwrap_or_default()}"
                                        br {} small { class: "muted", "{e.email.clone().unwrap_or_default()} · {e.url.clone().unwrap_or_default()}" } }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}
