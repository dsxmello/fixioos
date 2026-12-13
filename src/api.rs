//! Server functions: rodam só no servidor. Chaves e URL do Supabase nunca vão para o cliente.
//! O acesso usa o JWT do próprio usuário no PostgREST, então as políticas RLS continuam valendo.
use crate::models::ServiceOrder;
use dioxus::prelude::*;

#[cfg(feature = "server")]
fn supabase() -> Result<(String, String), ServerFnError> {
    let url = std::env::var("SUPABASE_URL").map_err(|_| ServerFnError::new("servidor sem SUPABASE_URL"))?;
    let key = std::env::var("SUPABASE_ANON_KEY").map_err(|_| ServerFnError::new("servidor sem SUPABASE_ANON_KEY"))?;
    Ok((url.trim_end_matches('/').to_string(), key))
}

/// Login por e-mail/senha no Supabase Auth. Devolve o access token.
#[server]
pub async fn login(email: String, password: String) -> Result<String, ServerFnError> {
    #[derive(serde::Deserialize)]
    struct Token {
        access_token: String,
    }
    let (url, key) = supabase()?;
    let res = reqwest::Client::new()
        .post(format!("{url}/auth/v1/token?grant_type=password"))
        .header("apikey", &key)
        .json(&serde_json::json!({ "email": email.trim(), "password": password }))
        .send()
        .await
        .map_err(|_| ServerFnError::new("falha ao conectar no servidor de autenticação"))?;
    // Mensagem genérica: não revela se o e-mail existe.
    if !res.status().is_success() {
        return Err(ServerFnError::new("E-mail ou senha inválidos"));
    }
    let token: Token = res.json().await.map_err(|_| ServerFnError::new("resposta inválida"))?;
    Ok(token.access_token)
}

/// Últimas 50 OS do usuário logado (RLS filtra pelo dono).
#[server]
pub async fn list_service_orders(token: String) -> Result<Vec<ServiceOrder>, ServerFnError> {
    let (url, key) = supabase()?;
    let res = reqwest::Client::new()
        .get(format!("{url}/rest/v1/service_orders"))
        .query(&[
            ("select", "id,os_number,client_name,device_model,status,total_price,created_at"),
            ("order", "created_at.desc"),
            ("limit", "50"),
        ])
        .header("apikey", &key)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|_| ServerFnError::new("falha ao conectar no banco"))?;
    match res.status().as_u16() {
        200 => res.json().await.map_err(|_| ServerFnError::new("resposta inválida")),
        401 => Err(ServerFnError::new("Sessão expirada, entre novamente")),
        _ => Err(ServerFnError::new("Erro ao carregar ordens de serviço")),
    }
}
