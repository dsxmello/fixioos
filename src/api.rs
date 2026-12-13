//! Server functions: rodam só no servidor. Chaves e URL do Supabase nunca vão para o cliente.
//! O acesso usa o JWT do próprio usuário no PostgREST, então as políticas RLS
//! (user_id = current_tenant_id()) continuam valendo para dono e equipe.
use crate::models::*;
use dioxus::prelude::*;

#[cfg(feature = "server")]
mod sb {
    use dioxus::prelude::ServerFnError;
    use reqwest::{Method, RequestBuilder, Response};
    use serde::de::DeserializeOwned;
    use std::sync::LazyLock;

    static HTTP: LazyLock<reqwest::Client> = LazyLock::new(reqwest::Client::new);

    pub fn fail(msg: impl Into<String>) -> ServerFnError {
        ServerFnError::new(msg.into())
    }

    /// Requisição ao Supabase. Sem token = chave anônima (só para o login).
    pub fn req(method: Method, path: &str, token: Option<&str>) -> Result<RequestBuilder, ServerFnError> {
        let url = std::env::var("SUPABASE_URL").map_err(|_| fail("Servidor sem SUPABASE_URL"))?;
        let key = std::env::var("SUPABASE_ANON_KEY").map_err(|_| fail("Servidor sem SUPABASE_ANON_KEY"))?;
        Ok(HTTP
            .request(method, format!("{}{path}", url.trim_end_matches('/')))
            .header("apikey", &key)
            .bearer_auth(token.unwrap_or(&key)))
    }

    pub async fn send(rb: RequestBuilder) -> Result<Response, ServerFnError> {
        let res = rb.send().await.map_err(|_| fail("Falha ao conectar no servidor."))?;
        if res.status().is_success() {
            return Ok(res);
        }
        let status = res.status().as_u16();
        let body = res.text().await.unwrap_or_default();
        Err(fail(error_message(status, &body)))
    }

    pub async fn json<T: DeserializeOwned>(rb: RequestBuilder) -> Result<T, ServerFnError> {
        send(rb).await?.json().await.map_err(|_| fail("Resposta inválida do servidor."))
    }

    /// Loja (tenant) do login atual: é o user_id gravado nas tabelas da loja.
    pub async fn tenant_id(token: &str) -> Result<String, ServerFnError> {
        let id: Option<String> =
            json(req(Method::POST, "/rest/v1/rpc/current_tenant_id", Some(token))?.json(&serde_json::json!({}))).await?;
        id.ok_or_else(|| fail("Seu login não está vinculado a nenhuma loja."))
    }

    /// Converte erros do Supabase em mensagens seguras: nunca repassa detalhes internos.
    pub fn error_message(status: u16, body: &str) -> String {
        if body.contains("ASSINATURA_VENCIDA") {
            return "Sua assinatura venceu. Renove para continuar.".into();
        }
        if status == 401 || body.contains("JWT expired") {
            return super::session::EXPIRED.into();
        }
        // RAISE EXCEPTION das funções do banco (P0001) são mensagens escritas para o usuário.
        #[derive(serde::Deserialize)]
        struct PgError {
            code: Option<String>,
            message: Option<String>,
        }
        if let Ok(PgError { code: Some(code), message: Some(msg) }) = serde_json::from_str(body) {
            if code == "P0001" {
                return msg;
            }
        }
        "Não foi possível concluir a operação.".into()
    }

    /// Filtro `or` do PostgREST para a busca. O texto vai entre aspas para que
    /// vírgulas/parênteses do usuário não alterem a consulta.
    pub fn search_filter(q: &str) -> String {
        let q: String = q.trim().chars().take(100).collect();
        let quoted = q.replace('\\', "\\\\").replace('"', "\\\"");
        let mut parts = vec![
            format!("client_name.ilike.\"*{quoted}*\""),
            format!("device_model.ilike.\"*{quoted}*\""),
        ];
        if (1..=9).contains(&q.len()) && q.chars().all(|c| c.is_ascii_digit()) {
            parts.push(format!("os_number.eq.{q}"));
        }
        format!("({})", parts.join(","))
    }

    pub fn is_uuid(s: &str) -> bool {
        s.len() == 36
            && s.chars().enumerate().all(|(i, c)| match i {
                8 | 13 | 18 | 23 => c == '-',
                _ => c.is_ascii_hexdigit(),
            })
    }

    pub fn none_if_empty(s: &str) -> Option<&str> {
        Some(s.trim()).filter(|s| !s.is_empty())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn busca_nao_quebra_filtro() {
            assert_eq!(
                search_filter(r#"a,b)"x"#),
                r#"(client_name.ilike."*a,b)\"x*",device_model.ilike."*a,b)\"x*")"#
            );
            assert!(search_filter("123").ends_with(",os_number.eq.123)"));
            assert!(!search_filter("12a").contains("os_number"));
        }

        #[test]
        fn erros_seguros() {
            assert_eq!(error_message(400, r#"{"code":"P0001","message":"A OS já está neste status."}"#), "A OS já está neste status.");
            assert_eq!(error_message(400, r#"{"code":"42501","message":"permission denied for table x"}"#), "Não foi possível concluir a operação.");
            assert_eq!(error_message(401, ""), "Sessão expirada, entre novamente.");
            assert!(error_message(400, r#"{"message":"ASSINATURA_VENCIDA"}"#).contains("assinatura"));
        }

        #[test]
        fn valida_uuid() {
            assert!(is_uuid("123e4567-e89b-12d3-a456-426614174000"));
            assert!(!is_uuid("123e4567-e89b-12d3-a456-42661417400&"));
            assert!(!is_uuid("x"));
        }
    }
}

/// Sessão em cookie HttpOnly (o JavaScript da página e o app nunca veem o token).
/// Um cookie só, porque o Dioxus envia um único Set-Cookie por resposta: "access|refresh".
#[cfg(feature = "server")]
mod session {
    use super::sb::{fail, json, req};
    use base64::Engine;
    use dioxus::fullstack::{FullstackContext, http};
    use dioxus::prelude::ServerFnError;
    use reqwest::Method;

    pub const EXPIRED: &str = "Sessão expirada, entre novamente.";
    const COOKIE: &str = "fx_session";

    #[derive(serde::Deserialize)]
    pub struct Tokens {
        pub access_token: String,
        pub refresh_token: String,
    }

    pub fn parse_cookie(header: &str) -> Option<&str> {
        header.split(';').find_map(|c| c.trim().strip_prefix("fx_session=")).filter(|v| !v.is_empty())
    }

    /// Validade (exp) do JWT, sem verificar assinatura: quem verifica é o Supabase a cada chamada.
    pub fn jwt_exp(jwt: &str) -> Option<u64> {
        #[derive(serde::Deserialize)]
        struct Claims {
            exp: u64,
        }
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(jwt.split('.').nth(1)?).ok()?;
        serde_json::from_slice::<Claims>(&payload).ok().map(|c| c.exp)
    }

    /// Grava (Some) ou apaga (None) o cookie da sessão na resposta.
    pub fn write(tokens: Option<&Tokens>) {
        let Some(ctx) = FullstackContext::current() else { return };
        let (value, max_age) = match tokens {
            Some(t) => (format!("{}|{}", t.access_token, t.refresh_token), 60 * 60 * 24 * 30),
            None => (String::new(), 0),
        };
        // Secure sempre, exceto em desenvolvimento local sem HTTPS (COOKIE_INSECURE=1).
        let secure = if std::env::var_os("COOKIE_INSECURE").is_some() { "" } else { "; Secure" };
        let cookie = format!("{COOKIE}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}");
        if let Ok(v) = http::HeaderValue::from_str(&cookie) {
            ctx.add_response_header(http::header::SET_COOKIE, v);
        }
    }

    async fn refresh(refresh_token: &str) -> Result<Tokens, ServerFnError> {
        json(
            req(Method::POST, "/auth/v1/token?grant_type=refresh_token", None)?
                .json(&serde_json::json!({ "refresh_token": refresh_token })),
        )
        .await
    }

    /// Access token válido da requisição atual; renova antes de expirar.
    pub async fn access_token() -> Result<String, ServerFnError> {
        let raw = FullstackContext::current()
            .and_then(|ctx| {
                let parts = ctx.parts_mut();
                let header = parts.headers.get(http::header::COOKIE)?.to_str().ok()?;
                parse_cookie(header).map(str::to_string)
            })
            .ok_or_else(|| fail(EXPIRED))?;
        let (access, refresh_token) = raw.split_once('|').ok_or_else(|| fail(EXPIRED))?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if jwt_exp(access).is_some_and(|exp| exp > now + 60) {
            return Ok(access.to_string());
        }
        match refresh(refresh_token).await {
            Ok(t) => {
                write(Some(&t));
                Ok(t.access_token)
            }
            Err(_) => {
                write(None);
                Err(fail(EXPIRED))
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn le_cookie_e_exp() {
            assert_eq!(parse_cookie("a=1; fx_session=x|y; b=2"), Some("x|y"));
            assert_eq!(parse_cookie("fx_session="), None);
            assert_eq!(parse_cookie("other=1"), None);
            let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"exp":1700000000}"#);
            assert_eq!(jwt_exp(&format!("h.{payload}.s")), Some(1_700_000_000));
            assert_eq!(jwt_exp("lixo"), None);
        }
    }
}

#[cfg(feature = "server")]
use {reqwest::Method, sb::*, serde_json::json, session::*};

/// Login por e-mail/senha no Supabase Auth. Os tokens ficam só no cookie HttpOnly.
#[server]
pub async fn login(email: String, password: String) -> Result<(), ServerFnError> {
    let res = req(Method::POST, "/auth/v1/token?grant_type=password", None)?
        .json(&json!({ "email": email.trim(), "password": password }))
        .send()
        .await
        .map_err(|_| fail("Falha ao conectar no servidor de autenticação."))?;
    // Mensagem genérica: não revela se o e-mail existe.
    if !res.status().is_success() {
        return Err(fail("E-mail ou senha inválidos."));
    }
    let tokens: Tokens = res.json().await.map_err(|_| fail("Resposta inválida do servidor."))?;
    write(Some(&tokens));
    Ok(())
}

/// Encerra a sessão: revoga o refresh token no Supabase e apaga o cookie.
#[server]
pub async fn logout() -> Result<(), ServerFnError> {
    if let Ok(token) = access_token().await {
        let _ = send(req(Method::POST, "/auth/v1/logout", Some(&token))?).await;
    }
    write(None);
    Ok(())
}

/// true se há sessão válida (renova o token se preciso).
#[server]
pub async fn session_active() -> Result<bool, ServerFnError> {
    Ok(access_token().await.is_ok())
}

pub const PAGE_SIZE: usize = 30;

/// OS da loja, mais novas primeiro, com busca e filtro de status.
#[server]
pub async fn list_service_orders(
    search: String,
    status: String,
    page: usize,
) -> Result<Vec<OsSummary>, ServerFnError> {
    let token = access_token().await?;
    let offset = (page.min(10_000) * PAGE_SIZE).to_string();
    let limit = PAGE_SIZE.to_string();
    let mut q = vec![
        ("select", "id,os_number,client_name,device_model,status,total_price,created_at".to_string()),
        ("order", "created_at.desc".into()),
        ("limit", limit),
        ("offset", offset),
    ];
    if !status.is_empty() {
        if !STATUSES.contains(&status.as_str()) {
            return Err(fail("Status inválido."));
        }
        q.push(("status", format!("eq.{status}")));
    }
    if !search.trim().is_empty() {
        q.push(("or", search_filter(&search)));
    }
    json(req(Method::GET, "/rest/v1/service_orders", Some(&token))?.query(&q)).await
}

/// OS completa com itens e histórico, numa consulta só.
#[server]
pub async fn get_service_order(id: String) -> Result<OsDetail, ServerFnError> {
    if !is_uuid(&id) {
        return Err(fail("OS não encontrada."));
    }
    let token = access_token().await?;
    let res = req(Method::GET, "/rest/v1/service_orders", Some(&token))?
        .query(&[
            (
                "select",
                "id,os_number,status,client_name,client_phone,device_model,device_imei,device_color,\
                 defect_reported,technical_report,accessories,total_price,created_at,\
                 items:service_order_items(name,quantity,unit_price),\
                 history:service_order_history(status,description,created_at)",
            ),
            ("id", &format!("eq.{id}")),
            ("history.order", "created_at.desc"),
        ])
        .header("Accept", "application/vnd.pgrst.object+json");
    json(res).await.map_err(|e| {
        // 406 = nenhuma linha (inexistente ou de outra loja, via RLS)
        if e.to_string().contains("Não foi possível") { fail("OS não encontrada.") } else { e }
    })
}

/// Cria a OS (status Pendente), seus itens e a entrada "OS Criada" no histórico.
#[server]
pub async fn create_service_order(os: NewOs) -> Result<String, ServerFnError> {
    os.validate().map_err(fail)?;
    let token = access_token().await?;
    let tenant = tenant_id(&token).await?;

    #[derive(serde::Deserialize)]
    struct Created {
        id: String,
    }
    let created: Created = json(
        req(Method::POST, "/rest/v1/service_orders?select=id", Some(&token))?
            .header("Prefer", "return=representation")
            .header("Accept", "application/vnd.pgrst.object+json")
            .json(&json!({
                "user_id": tenant,
                "client_name": os.client_name.trim(),
                "client_phone": none_if_empty(&os.client_phone),
                "device_model": os.device_model.trim(),
                "device_imei": none_if_empty(&os.device_imei),
                "device_color": none_if_empty(&os.device_color),
                "defect_reported": os.defect_reported.trim(),
                "accessories": none_if_empty(&os.accessories),
                "status": "Pendente",
                "unlock_type": "none",
                "checklist": {},
                "total_parts": os.items_total(),
                "total_labor": 0,
                "total_price": os.total_price(),
                "approved_by_client": false,
                // Token do link público de acompanhamento: aleatório criptográfico (o TS usava Math.random).
                "public_token": uuid::Uuid::new_v4().simple().to_string(),
            })),
    )
    .await?;

    if !os.items.is_empty() {
        let rows: Vec<_> = os
            .items
            .iter()
            .map(|i| {
                json!({
                    "os_id": created.id, "user_id": tenant, "name": i.name.trim(),
                    "quantity": i.quantity, "unit_price": i.unit_price,
                    "cost": 0, "labor": 0, "margin": 0, "on_order": false,
                })
            })
            .collect();
        if let Err(e) = send(req(Method::POST, "/rest/v1/service_order_items", Some(&token))?.json(&rows)).await {
            // Sem itens a OS ficaria com total errado: desfaz a criação.
            let _ = send(req(Method::DELETE, "/rest/v1/service_orders", Some(&token))?.query(&[("id", format!("eq.{}", created.id))])).await;
            return Err(e);
        }
    }

    // Igual ao TS: falha no histórico não invalida a OS.
    let _ = send(req(Method::POST, "/rest/v1/service_order_history", Some(&token))?.json(&json!({
        "os_id": created.id, "user_id": tenant, "status": "OS Criada", "type": "creation",
        "description": "Aparelho recebido na assistência.",
    })))
    .await;

    Ok(created.id)
}

/// Muda o status pela RPC transacional `apply_os_status_transition` (status + histórico).
/// shortcut: não grava a activity "Status de OS Alterado" do TS; portar junto com o módulo de atividades.
#[server]
pub async fn change_status(id: String, from: String, to: String) -> Result<(), ServerFnError> {
    if !is_uuid(&id) || !STATUSES.contains(&to.as_str()) || !STATUSES.contains(&from.as_str()) {
        return Err(fail("Status de OS inválido."));
    }
    if PAYMENT_STATUSES.contains(&to.as_str()) {
        return Err(fail("Entrega e pagamento ainda não estão disponíveis nesta versão."));
    }
    let token = access_token().await?;
    send(req(Method::POST, "/rest/v1/rpc/apply_os_status_transition", Some(&token))?.json(&json!({
        "p_os_id": id,
        "p_new_status": to,
        "p_history_status": format!("Status: {to}"),
        "p_history_description": format!("Alterado de {from} para {to}"),
        "p_history_type": "status",
    })))
    .await?;
    Ok(())
}
