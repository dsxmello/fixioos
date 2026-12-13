mod admin;
mod ai;
mod api;
mod auth;
mod cash;
mod contacts;
mod contracts;
mod dashboard;
mod financial;
mod flow;
mod inventory;
mod layout;
mod ui;
mod models;
mod notices;
mod onboarding;
mod os;
#[cfg_attr(not(feature = "server"), allow(dead_code))] // parte das regras só roda no servidor
mod pay;
mod pdv;
mod search;
mod photos;
mod public;
mod push;
mod settings;
mod storefront;

use dioxus::prelude::*;
use cash::Cash;
use contacts::{Clients, Suppliers};
use dashboard::Dashboard;
use financial::Financial;
use flow::{Board, Parts, Quotes};
use inventory::{Inventory, Services};
use pdv::Pdv;
use notices::{Agenda, Notices};
use onboarding::Films;
use public::Tracking;
use photos::QuickUpload;
use contracts::{ContractClientForm, ContractEdit, ContractNew, ContractPublic, ContractView, Contracts};
use admin::Admin;
use ai::Assistant;
use auth::{AuthCallback, ResetPassword};
use settings::SettingsPage;
use storefront::{OnlineStore, Store, StoreProduct};
use os::{OsDetail, OsEdit, OsList, OsNew};

const CSS: Asset = asset!("/assets/main.css");
const THEME_CSS: Asset = asset!("/assets/theme.css");
// Fontes no próprio servidor: sem chamadas ao Google (privacidade e velocidade)
const FONT_TEXT: Asset = asset!("/assets/fonts/jakarta.woff2");
const FONT_ICONS: Asset = asset!("/assets/fonts/symbols.woff2");

#[derive(Routable, Clone, PartialEq)]
pub enum Route {
    #[route("/")]
    Login {},
    // Mesmo caminho do app TS: links já enviados aos clientes continuam valendo
    #[route("/tracking/:token")]
    Tracking { token: String },
    #[route("/os/upload/:token")]
    QuickUpload { token: String },
    #[route("/auth/callback")]
    AuthCallback {},
    #[route("/reset-password")]
    ResetPassword {},
    #[route("/store/:slug")]
    Store { slug: String },
    #[route("/store/:slug/p/:product")]
    StoreProduct { slug: String, product: String },
    #[redirect("/dashboard", || Route::Dashboard {})]
    #[redirect("/login", || Route::Login {})]
    #[redirect("/os/new", || Route::OsNew {})]
    #[redirect("/definir-palavra-passe", || Route::ResetPassword {})]
    #[redirect("/compatibility", || Route::Films {})]
    #[redirect("/catalog/peliculas", || Route::Films {})]
    #[redirect("/suppliers", || Route::Clients {})]
    #[redirect("/activities", || Route::Notices {})]
    #[redirect("/financial/movimentacoes", || Route::Financial {})]
    #[redirect("/financial/historico", || Route::Financial {})]
    #[redirect("/financial/relatorios", || Route::Financial {})]
    #[redirect("/calendar", || Route::Agenda {})]
    #[redirect("/inventory", || Route::Inventory {})]
    #[redirect("/financial", || Route::Financial {})]
    #[redirect("/settings", || Route::SettingsPage {})]
    #[redirect("/showcase", || Route::OnlineStore {})]
    #[redirect("/catalog", || Route::Services {})]
    #[redirect("/l/:slug", |slug: String| Route::Store { slug })]
    #[redirect("/store/:slug/s/:model", |slug: String, model: String| { let _ = model; Route::Store { slug } })]
    #[route("/contrato/:token")]
    ContractPublic { token: String },
    #[route("/formulario/:token")]
    ContractClientForm { token: String },
    // Links antigos do app TS
    #[redirect("/form/:token", |token: String| Route::ContractClientForm { token })]
    #[layout(Authed)]
    #[route("/painel")]
    Dashboard {},
    #[route("/os")]
    OsList {},
    #[route("/os/nova")]
    OsNew {},
    #[route("/os/:id")]
    OsDetail { id: String },
    #[route("/os/:id/editar")]
    OsEdit { id: String },
    #[route("/caixa")]
    Cash {},
    #[route("/clientes")]
    Clients {},
    #[route("/fornecedores")]
    Suppliers {},
    #[route("/estoque")]
    Inventory {},
    #[route("/servicos")]
    Services {},
    #[route("/pdv")]
    Pdv {},
    #[route("/financeiro")]
    Financial {},
    #[route("/orcamentos")]
    Quotes {},
    #[route("/mesa")]
    Board {},
    #[route("/encomendas")]
    Parts {},
    #[route("/avisos")]
    Notices {},
    #[route("/agenda")]
    Agenda {},
    #[route("/configuracoes")]
    SettingsPage {},
    #[route("/contracts")]
    Contracts {},
    #[route("/loja-online")]
    OnlineStore {},
    #[route("/admin")]
    Admin {},
    #[route("/assistente")]
    Assistant {},
    #[route("/peliculas")]
    Films {},
    #[route("/contracts/new")]
    ContractNew {},
    #[route("/contracts/:id")]
    ContractView { id: String },
    #[route("/contracts/:id/edit")]
    ContractEdit { id: String },
}

fn main() {
    // Desktop chama o servidor remoto; a URL vem do build, nunca do código.
    #[cfg(all(feature = "desktop", not(feature = "server")))]
    if let Some(url) = option_env!("FIXIOOS_SERVER_URL") {
        dioxus::fullstack::set_server_url(url);
    }
    #[cfg(feature = "server")]
    dioxus::serve(|| async move {
        use dioxus::server::axum::{http::header, routing::get};
        push::srv::start();
        let sw = get(|| async { ([(header::CONTENT_TYPE, "text/javascript"), (header::CACHE_CONTROL, "no-cache")], push::SERVICE_WORKER) });
        Ok::<_, anyhow::Error>(dioxus::server::router(App).route("/sw.js", sw))
    });
    #[cfg(not(feature = "server"))]
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    rsx! {
        document::Title { "fixioOS" }
        document::Script { {layout::EARLY_THEME_JS} }
        document::Link { rel: "preload", href: FONT_TEXT, r#as: "font", r#type: "font/woff2", crossorigin: "anonymous" }
        document::Style { {format!("@font-face{{font-family:'Plus Jakarta Sans';font-weight:400 800;font-display:swap;src:url({FONT_TEXT}) format('woff2')}}@font-face{{font-family:'Material Symbols Rounded';font-weight:400 600;font-display:block;src:url({FONT_ICONS}) format('woff2')}}")} }
        document::Stylesheet { href: THEME_CSS }
        document::Stylesheet { href: CSS }
        document::Meta { name: "viewport", content: "width=device-width, initial-scale=1" }
        Router::<Route> {}
    }
}

#[component]
fn Login() -> Element {
    let nav = navigator();
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let submit = move |e: FormEvent| async move {
        e.prevent_default();
        busy.set(true);
        match api::login(email(), password()).await {
            Ok(()) => {
                password.set(String::new());
                nav.push(Route::Dashboard {});
            }
            Err(err) => error.set(Some(crate::ui::clean_err(&err))),
        }
        busy.set(false);
    };
    let mut info = use_signal(|| None::<String>);
    let google = move |_| async move {
        match auth::google_url().await {
            // Sai do app para o Google; volta em /auth/callback
            Ok(url) => { let _ = document::eval(&format!("window.location.href = {};", serde_json::to_string(&url).unwrap_or_default())); }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let forgot = move |_| async move {
        match auth::request_reset(email()).await {
            Ok(()) => info.set(Some("Se o e-mail estiver cadastrado, enviamos o link de recuperação.".into())),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };

    rsx! {
        main { class: "login",
            form { class: "card", onsubmit: submit,
                h1 { "fixioOS" }
                label { "E-mail"
                    input { r#type: "email", autocomplete: "username", required: true,
                        value: email, oninput: move |e| email.set(e.value()) }
                }
                label { "Senha"
                    input { r#type: "password", autocomplete: "current-password", required: true,
                        value: password, oninput: move |e| password.set(e.value()) }
                }
                if let Some(msg) = error() {
                    p { class: "error", role: "alert", "{msg}" }
                }
                button { r#type: "submit", disabled: busy(), if busy() { "Entrando…" } else { "Entrar" } }
                button { r#type: "button", class: "secondary", onclick: google, "Entrar com Google" }
                button { r#type: "button", class: "link", onclick: forgot, "Esqueci minha senha" }
                if let Some(msg) = info() { p { class: "ok", role: "status", "{msg}" } }
            }
        }
    }
}

/// Área logada: confere a sessão (cookie HttpOnly) no servidor; sem sessão volta ao login.
#[component]
fn Authed() -> Element {
    let nav = navigator();
    let active = use_resource(|| api::session_active());
    let logout = move |_| async move {
        let _ = api::logout().await;
        nav.replace(Route::Login {});
    };
    match active() {
        None => rsx! { p { class: "page muted", "Carregando…" } },
        Some(Ok(true)) => rsx! { layout::Shell { on_logout: move |_| { spawn(logout(())); } } },
        _ => {
            nav.replace(Route::Login {});
            rsx! {}
        }
    }
}

#[cfg(test)]
mod route_tests {
    use super::Route;
    use std::str::FromStr;

    #[test]
    fn links_do_app_antigo() {
        assert!(Route::from_str("/os/new").ok() == Some(Route::OsNew {}));
        assert!(Route::from_str("/dashboard").ok() == Some(Route::Dashboard {}));
        assert!(Route::from_str("/os/abc").ok() == Some(Route::OsDetail { id: "abc".into() }));
    }
}
