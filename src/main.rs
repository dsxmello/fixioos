mod admin;
mod ai;
mod api;
mod auth;
mod calc;
mod cash;
mod contacts;
mod contracts;
mod dashboard;
#[cfg(feature = "server")]
mod demo;
mod financial;
mod flow;
mod import;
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
use storefront::{OnlineStore, Store, StoreModelPage, StoreProduct};
use os::{OsDetail, OsEdit, OsList, OsNew};

const CSS: Asset = asset!("/assets/main.css");
const THEME_CSS: Asset = asset!("/assets/theme.css");
// Fontes no próprio servidor: sem chamadas ao Google (privacidade e velocidade)
const FONT_TEXT: Asset = asset!("/assets/fonts/jakarta.woff2");
const ICON_SVG: Asset = asset!("/assets/icons/favicon.svg");
const ICON_APPLE: Asset = asset!("/assets/icons/apple-touch-icon.png");
const ICON_192: Asset = asset!("/assets/icons/pwa-192x192.png");
const ICON_512: Asset = asset!("/assets/icons/pwa-512x512.png");

/// Manifest do app instalável (mesmo do vite-pwa do TS).
#[cfg(feature = "server")]
/// Rotas da versão TypeScript -> rotas atuais.
#[cfg(feature = "server")]
const LEGACY_PATHS: [(&str, &str); 18] = [
    ("/dashboard", "/painel"),
    ("/calendar", "/agenda"),
    ("/catalog", "/servicos"),
    ("/catalog/service/new", "/servicos"),
    ("/catalog/service/{id}", "/servicos"),
    ("/catalog/peliculas", "/peliculas"),
    ("/compatibility", "/peliculas"),
    ("/inventory", "/estoque"),
    ("/financial", "/financeiro"),
    ("/financial/{tab}", "/financeiro"),
    ("/settings", "/configuracoes"),
    ("/settings/loja-online", "/loja-online"),
    ("/suppliers", "/fornecedores"),
    ("/activities", "/avisos"),
    ("/os/new", "/os/nova"),
    ("/definir-palavra-passe", "/reset-password"),
    ("/vitrine", "/"),
    ("/vitrine/{*rest}", "/"),
];

#[cfg(feature = "server")]
fn legacy_redirect(to: String, query: Option<String>) -> dioxus::server::axum::response::Redirect {
    let to = match query.filter(|q| !q.is_empty()) {
        // a consulta vem antes do #
        Some(q) => match to.split_once('#') {
            Some((path, hash)) => format!("{path}?{q}#{hash}"),
            None => format!("{to}?{q}"),
        },
        None => to,
    };
    dioxus::server::axum::response::Redirect::permanent(&to)
}

fn manifest() -> String {
    serde_json::json!({
        "id": "/", "name": "fixioOS", "short_name": "fixioOS",
        "description": "Gerenciador completo em tempo real para assistência técnica de celulares e eletrônicos.",
        "theme_color": "#F7F4FF", "background_color": "#211D20", "display": "standalone",
        "start_url": "/painel", "scope": "/", "lang": "pt-BR",
        "icons": [
            { "src": ICON_192.to_string(), "sizes": "192x192", "type": "image/png", "purpose": "any" },
            { "src": ICON_512.to_string(), "sizes": "512x512", "type": "image/png", "purpose": "any" },
            { "src": ICON_512.to_string(), "sizes": "512x512", "type": "image/png", "purpose": "maskable" },
        ],
    })
    .to_string()
}
const FONT_ICONS: Asset = asset!("/assets/fonts/symbols.woff2");

#[derive(Routable, Clone, PartialEq)]
pub enum Route {
    #[route("/")]
    Home {},
    #[route("/login")]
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
    #[route("/store/:slug/s/:model")]
    StoreModelPage { slug: String, model: String },
    #[redirect("/dashboard", || Route::Dashboard {})]
    #[redirect("/vitrine", || Route::Home {})]
    #[redirect("/vitrine/:..rest", |rest: Vec<String>| { let _ = rest; Route::Home {} })]
    #[redirect("/assinatura", || Route::Dashboard {})]
    #[redirect("/catalog/service/:id", |id: String| { let _ = id; Route::Services {} })]
    #[redirect("/settings/:tab", |tab: String| { let _ = tab; Route::SettingsPage {} })]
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
        let mf = get(|| async { ([(header::CONTENT_TYPE, "application/manifest+json")], manifest()) });
        let mut r = dioxus::server::router(App).route("/sw.js", sw).route("/manifest.webmanifest", mf);
        // Endereços antigos da versão TypeScript (favoritos e links já enviados a clientes)
        for (old, new) in LEGACY_PATHS {
            r = r.route(old, get(move |q: dioxus::server::axum::extract::RawQuery| async move { legacy_redirect(new.to_string(), q.0) }));
        }
        for (old, prefix) in [("/l/{key}", "/store/"), ("/form/{key}", "/formulario/"), ("/settings/{key}", "/configuracoes#")] {
            r = r.route(old, get(move |dioxus::server::axum::extract::Path(key): dioxus::server::axum::extract::Path<String>, q: dioxus::server::axum::extract::RawQuery| async move {
                let key = if key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') { key } else { String::new() };
                legacy_redirect(format!("{prefix}{key}"), q.0)
            }));
        }
        Ok::<_, anyhow::Error>(r)
    });
    #[cfg(not(feature = "server"))]
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    rsx! {
        document::Title { "fixioOS" }
        document::Script { {layout::EARLY_THEME_JS} }
        document::Script { {layout::RIPPLE_JS} }
        document::Script { {layout::REVEAL_JS} }
        document::Script { {layout::COUNT_JS} }
        document::Script { {layout::EXIT_JS} }
        document::Link { rel: "preload", href: FONT_TEXT, r#as: "font", r#type: "font/woff2", crossorigin: "anonymous" }
        document::Style { {format!("@font-face{{font-family:'Plus Jakarta Sans';font-weight:400 800;font-display:swap;src:url({FONT_TEXT}) format('woff2')}}@font-face{{font-family:'Material Symbols Rounded';font-weight:400 600;font-display:block;src:url({FONT_ICONS}) format('woff2')}}")} }
        document::Stylesheet { href: THEME_CSS }
        document::Stylesheet { href: CSS }
        document::Meta { name: "viewport", content: "width=device-width, initial-scale=1, viewport-fit=cover" }
        document::Meta { name: "theme-color", content: "#F7F4FF" }
        document::Link { rel: "manifest", href: "/manifest.webmanifest" }
        document::Link { rel: "icon", r#type: "image/svg+xml", href: ICON_SVG }
        document::Link { rel: "apple-touch-icon", href: ICON_APPLE }
        ui::ConfirmHost { Router::<Route> {} }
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

    let demo = move |_| async move {
        busy.set(true);
        match api::login_demo().await {
            Ok(()) => { nav.push(Route::Dashboard {}); }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
        busy.set(false);
    };

    let mut show = use_signal(|| false);
    rsx! {
        main { class: "login",
            div { class: "login-card",
                div { class: "login-head",
                    span { class: "icon brand", aria_hidden: "true", "build_circle" }
                    h1 { "FixioOS" }
                    p { class: "muted", "Acesse o painel da sua assistência técnica" }
                }
                form { class: "form", onsubmit: submit,
                    if let Some(msg) = error() { p { class: "alert err", role: "alert", "{msg}" } }
                    if let Some(msg) = info() { p { class: "alert ok", role: "status", "{msg}" } }
                    label { class: "caps", "E-mail"
                        input { r#type: "email", autocomplete: "username", required: true, placeholder: "seu@email.com", autofocus: true,
                            value: email, oninput: move |e| email.set(e.value()) }
                    }
                    div { class: "pw",
                        label { class: "caps", "Senha"
                            input { r#type: if show() { "text" } else { "password" }, autocomplete: "current-password", required: true, placeholder: "••••••••",
                                value: password, oninput: move |e| password.set(e.value()) }
                        }
                        button { r#type: "button", class: "icon-btn eye", aria_label: if show() { "Ocultar senha" } else { "Exibir senha" }, onclick: move |_| show.toggle(),
                            span { class: "icon", if show() { "visibility_off" } else { "visibility" } } }
                    }
                    div { class: "right", button { r#type: "button", class: "text-link", onclick: forgot, "Esqueceu a senha?" } }
                    button { r#type: "submit", class: "primary-lg", disabled: busy(), if busy() { "Entrando…" } else { "Entrar" } }
                }
                div { class: "or", span { "ou" } }
                button { r#type: "button", class: "google", onclick: google,
                    svg { view_box: "0 0 24 24", width: "20", height: "20", "aria-hidden": "true",
                        path { fill: "#4285F4", d: "M22.56 12.25c0-.78-.07-1.53-.2-2.25H12v4.26h5.92a5.06 5.06 0 0 1-2.2 3.32v2.76h3.57c2.08-1.92 3.27-4.74 3.27-8.09z" }
                        path { fill: "#34A853", d: "M12 23c2.97 0 5.46-.98 7.28-2.66l-3.57-2.76c-.98.66-2.23 1.06-3.71 1.06-2.86 0-5.29-1.93-6.16-4.53H2.18v2.84A11 11 0 0 0 12 23z" }
                        path { fill: "#FBBC05", d: "M5.84 14.11a6.6 6.6 0 0 1 0-4.22V7.05H2.18a11 11 0 0 0 0 9.9l3.66-2.84z" }
                        path { fill: "#EA4335", d: "M12 5.38c1.62 0 3.06.56 4.21 1.64l3.15-3.15A11 11 0 0 0 2.18 7.05l3.66 2.84c.87-2.6 3.3-4.51 6.16-4.51z" }
                    }
                    "Entrar com Google"
                }
                button { r#type: "button", class: "google", disabled: busy(), onclick: demo, "Ver demonstração (sem cadastro)" }
                p { class: "muted center small", Link { to: Route::Home {}, "Conheça o FixioOS" } }
            }
        }
    }
}

const FEATURES: [(&str, &str, &str); 4] = [
    ("build", "Ordens de Serviço", "Cadastro rápido, aprovação do cliente pelo link público, fotos e laudo técnico."),
    ("storefront", "Página da sua loja", "Uma vitrine online pública em /store/sua-loja com serviços, FAQ, depoimentos e WhatsApp."),
    ("history_edu", "Contratos com assinatura digital", "Contratos de intermediação gerados pelo sistema e assinados pelo celular do cliente."),
    ("account_balance_wallet", "Financeiro e PDV", "Frente de caixa, fluxo financeiro, cashback e programa de indicação integrados."),
];

/// Página inicial: apresentação para visitantes; quem já entrou vai direto ao painel.
#[component]
fn Home() -> Element {
    let nav = navigator();
    let active = use_resource(api::session_active);
    if matches!(active(), Some(Ok(true))) {
        nav.replace(Route::Dashboard {});
    }
    rsx! {
        div { class: "home",
            header { class: "home-bar",
                div { class: "brand-row", span { class: "icon brand sm", aria_hidden: "true", "build_circle" } strong { "FixioOS" } }
                Link { class: "btn", to: Route::Login {}, "Entrar" }
            }
            main {
                section { class: "hero",
                    span { class: "chip-pill", span { class: "pulse" } "Gestão em tempo real para assistências técnicas" }
                    h1 { "O sistema completo da sua " span { class: "accent", "assistência técnica" } }
                    p { class: "muted", "Ordens de serviço, contratos com assinatura digital, financeiro, vitrine online e uma página pública só da sua loja — tudo em um só lugar." }
                    div { class: "actions center",
                        Link { class: "btn big-btn", to: Route::Login {}, "Começar agora" }
                        a { class: "btn ghost big-btn", href: "#recursos", "Ver recursos" }
                    }
                }
                section { id: "recursos", class: "features",
                    for (icon, title, text) in FEATURES {
                        div { key: "{title}", class: "card feature",
                            span { class: "icon tile", aria_hidden: "true", "{icon}" }
                            div { h3 { "{title}" } p { class: "muted", "{text}" } }
                        }
                    }
                }
            }
            footer { class: "home-foot",
                span { "© FixioOS · código aberto" }
                Link { to: Route::Login {}, "Entrar" }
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
    fn rotas_antigas_do_ts() {
        assert!("/vitrine/x/y".parse::<Route>().ok() == Some(Route::Home {}));
        assert!("/settings/equipe".parse::<Route>().ok() == Some(Route::SettingsPage {}));
        assert!("/store/loja/s/iphone-13".parse::<Route>().ok() == Some(Route::StoreModelPage { slug: "loja".into(), model: "iphone-13".into() }));
    }

    #[test]
    fn links_do_app_antigo() {
        assert!(Route::from_str("/os/new").ok() == Some(Route::OsNew {}));
        assert!(Route::from_str("/dashboard").ok() == Some(Route::Dashboard {}));
        assert!(Route::from_str("/os/abc").ok() == Some(Route::OsDetail { id: "abc".into() }));
    }
}
