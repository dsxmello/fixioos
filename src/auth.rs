//! Login com Google, recuperação de senha e troca de senha.
//! Os tokens voltam do Supabase no fragmento (#) da URL; o navegador os entrega ao
//! servidor, que confere com o Supabase e guarda só no cookie HttpOnly.
use crate::Route;
use crate::ui::*;
use dioxus::prelude::*;

/// URL de login com Google no Supabase (fluxo implícito, volta em /auth/callback).
#[server]
pub async fn google_url() -> Result<String, ServerFnError> {
    let sb = std::env::var("SUPABASE_URL").map_err(|_| crate::api::sb::fail("Servidor sem SUPABASE_URL"))?;
    let base = std::env::var("PUBLIC_URL").unwrap_or_default();
    if base.is_empty() {
        return Err(crate::api::sb::fail("Configure PUBLIC_URL no servidor para entrar com Google."));
    }
    let back = crate::public::url_encode(&format!("{}/auth/callback", base.trim_end_matches('/')));
    Ok(format!("{}/auth/v1/authorize?provider=google&redirect_to={back}", sb.trim_end_matches('/')))
}

/// Adota a sessão vinda do retorno do Google/e-mail de recuperação, depois de confirmar
/// com o Supabase que o token é válido.
#[server]
pub async fn adopt_session(access_token: String, refresh_token: String) -> Result<(), ServerFnError> {
    use crate::api::{sb::*, session::{write, Tokens}};
    use reqwest::Method;
    if access_token.len() > 8192 || refresh_token.is_empty() || refresh_token.len() > 512 || refresh_token.contains('|') {
        return Err(fail("Link inválido."));
    }
    send(req(Method::GET, "/auth/v1/user", Some(&access_token))?).await.map_err(|_| fail("Link expirado. Tente de novo."))?;
    write(Some(&Tokens { access_token, refresh_token }));
    Ok(())
}

/// Envia o e-mail de recuperação. Responde igual exista ou não o e-mail.
#[server]
pub async fn request_reset(email: String) -> Result<(), ServerFnError> {
    use crate::api::sb::*;
    use reqwest::Method;
    let base = std::env::var("PUBLIC_URL").unwrap_or_default();
    if base.is_empty() || !email.contains('@') || email.len() > 200 {
        return Err(fail("Informe um e-mail válido."));
    }
    let back = crate::public::url_encode(&format!("{}/reset-password", base.trim_end_matches('/')));
    let _ = req(Method::POST, &format!("/auth/v1/recover?redirect_to={back}"), None)?
        .json(&serde_json::json!({ "email": email.trim() }))
        .send()
        .await;
    Ok(())
}

#[server]
pub async fn change_password(password: String) -> Result<(), ServerFnError> {
    use crate::api::{sb::*, session::access_token};
    use reqwest::Method;
    if password.chars().count() < 6 || password.len() > 200 {
        return Err(fail("A senha precisa ter pelo menos 6 caracteres."));
    }
    let token = access_token().await?;
    send(req(Method::PUT, "/auth/v1/user", Some(&token))?.json(&serde_json::json!({ "password": password }))).await?;
    Ok(())
}

/// Lê os tokens do fragmento da URL e o apaga do histórico.
async fn take_fragment() -> Option<(String, String)> {
    let hash = document::eval("const h = window.location.hash; history.replaceState(null, '', window.location.pathname); return h;")
        .await
        .ok()?;
    parse_fragment(hash.as_str()?)
}

pub fn parse_fragment(hash: &str) -> Option<(String, String)> {
    let get = |k: &str| {
        hash.trim_start_matches('#').split('&').find_map(|kv| kv.strip_prefix(k)?.strip_prefix('=')).map(str::to_string)
    };
    Some((get("access_token")?, get("refresh_token")?))
}

#[component]
pub fn AuthCallback() -> Element {
    let nav = navigator();
    let mut error = use_signal(|| None::<String>);
    use_future(move || async move {
        let Some((a, r)) = take_fragment().await else {
            error.set(Some("Não foi possível entrar. Tente de novo.".into()));
            return;
        };
        match adopt_session(a, r).await {
            Ok(()) => { nav.replace(Route::Dashboard {}); }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    });
    rsx! {
        main { class: "login",
            div { class: "card",
                match error() {
                    Some(e) => rsx! { p { class: "error", role: "alert", "{crate::ui::clean_err(&e)}" } Link { to: Route::Login {}, "Voltar ao login" } },
                    None => rsx! { p { "Entrando…" } },
                }
            }
        }
    }
}

#[component]
pub fn ResetPassword() -> Element {
    let nav = navigator();
    let mut ready = use_signal(|| None::<Result<(), String>>);
    let mut pass = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    use_future(move || async move {
        let r = match take_fragment().await {
            Some((a, r)) => adopt_session(a, r).await.map_err(|e| crate::ui::clean_err(&e)),
            // Sem fragmento: talvez já tenha sessão (página recarregada)
            None => match crate::api::session_active().await {
                Ok(true) => Ok(()),
                _ => Err("Link inválido ou expirado. Peça um novo e-mail de recuperação.".into()),
            },
        };
        ready.set(Some(r));
    });
    let submit = move |e: FormEvent| async move {
        e.prevent_default();
        match change_password(pass()).await {
            Ok(()) => { nav.replace(Route::Dashboard {}); }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    rsx! {
        main { class: "login",
            match ready() {
                None => rsx! { crate::ui::Loading { compact: true } },
                Some(Err(e)) => rsx! { div { class: "card", p { class: "error", "{crate::ui::clean_err(&e)}" } Link { to: Route::Login {}, "Voltar ao login" } } },
                Some(Ok(())) => rsx! {
                    form { class: "card", onsubmit: submit,
                        h1 { "Nova senha" }
                        label { "Senha (mín. 6)"
                            input { r#type: "password", autocomplete: "new-password", required: true, minlength: 6, value: pass, oninput: move |e| pass.set(e.value()) }
                        }
                        ErrorMsg { error: error() }
                        button { r#type: "submit", "Salvar senha" }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fragmento() {
        let (a, r) = super::parse_fragment("#access_token=aaa.bbb&expires_in=3600&refresh_token=xyz&type=recovery").unwrap();
        assert_eq!((a.as_str(), r.as_str()), ("aaa.bbb", "xyz"));
        assert!(super::parse_fragment("#error=access_denied").is_none());
    }
}
