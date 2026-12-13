mod api;
mod models;
mod os;

use dioxus::prelude::*;
use os::{OsDetail, OsList, OsNew};

const CSS: Asset = asset!("/assets/main.css");

#[derive(Routable, Clone, PartialEq)]
pub enum Route {
    #[route("/")]
    Login {},
    #[route("/os")]
    OsList {},
    #[route("/os/nova")]
    OsNew {},
    #[route("/os/:id")]
    OsDetail { id: String },
}

/// Token só em memória: some ao fechar/recarregar, e nunca fica em localStorage (menos exposição a XSS).
/// shortcut: sem refresh token; quando a sessão expira o usuário entra de novo. Trocar por cookie HttpOnly + refresh.
#[derive(Clone, Copy)]
struct Session(Signal<Option<String>>);

fn main() {
    // Desktop chama o servidor remoto; a URL vem do build, nunca do código.
    #[cfg(all(feature = "desktop", not(feature = "server")))]
    if let Some(url) = option_env!("FIXIOOS_SERVER_URL") {
        dioxus::fullstack::set_server_url(url);
    }
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    use_context_provider(|| Session(Signal::new(None)));
    rsx! {
        document::Stylesheet { href: CSS }
        document::Meta { name: "viewport", content: "width=device-width, initial-scale=1" }
        Router::<Route> {}
    }
}

#[component]
fn Login() -> Element {
    let mut session = use_context::<Session>();
    let nav = navigator();
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let submit = move |e: FormEvent| async move {
        e.prevent_default();
        busy.set(true);
        match api::login(email(), password()).await {
            Ok(token) => {
                password.set(String::new());
                session.0.set(Some(token));
                nav.push(Route::OsList {});
            }
            Err(err) => error.set(Some(err.to_string())),
        }
        busy.set(false);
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
            }
        }
    }
}

/// Token da sessão; sem login manda para a tela de entrada.
pub fn use_token() -> Option<String> {
    let token = use_context::<Session>().0();
    if token.is_none() {
        navigator().replace(Route::Login {});
    }
    token
}
