//! Server functions: rodam só no servidor. Chaves e URL do Supabase nunca vão para o cliente.
//! O acesso usa o JWT do próprio usuário no PostgREST, então as políticas RLS
//! (user_id = current_tenant_id()) continuam valendo para dono e equipe.
use crate::models::*;
use crate::pay::*;
use dioxus::prelude::*;

#[cfg(feature = "server")]
pub(crate) mod sb {
    use dioxus::prelude::ServerFnError;
    use reqwest::{Method, RequestBuilder, Response};
    use serde::de::DeserializeOwned;
    use std::sync::LazyLock;

    pub static HTTP: LazyLock<reqwest::Client> = LazyLock::new(reqwest::Client::new);

    pub fn fail(msg: impl Into<String>) -> ServerFnError {
        ServerFnError::new(msg.into())
    }

    /// Requisição ao Supabase. Sem token = chave anônima (só para o login).
    pub fn req(method: Method, path: &str, token: Option<&str>) -> Result<RequestBuilder, ServerFnError> {
        // Sessão demo: respondida em memória por `send` (ver crate::demo)
        // Páginas públicas da OS (acompanhamento/aprovação) abertas por quem está no demo
        let public_demo = token.is_none()
            && (crate::demo::PUBLIC_RPCS.iter().any(|r| path == format!("/rest/v1/rpc/{r}")) || (method == Method::GET && path == "/rest/v1/showcase_items"));
        let demo = token.and_then(crate::demo::sid).map(str::to_string).or_else(|| public_demo.then(super::session::demo_sid).flatten());
        if let Some(sid) = demo {
            return Ok(HTTP.request(method, format!("http://{}{path}", crate::demo::HOST)).header("x-demo", sid));
        }
        let url = std::env::var("SUPABASE_URL").map_err(|_| fail("Servidor sem SUPABASE_URL"))?;
        let key = std::env::var("SUPABASE_ANON_KEY").map_err(|_| fail("Servidor sem SUPABASE_ANON_KEY"))?;
        Ok(HTTP
            .request(method, format!("{}{path}", url.trim_end_matches('/')))
            .header("apikey", &key)
            .bearer_auth(token.unwrap_or(&key)))
    }

    /// Requisição com a service_role (só para o que o Supabase exige: criar login, trocar senha).
    /// Nunca usar para ler/gravar dados da loja: isso ignoraria o RLS.
    pub fn admin_req(method: Method, path: &str) -> Result<RequestBuilder, ServerFnError> {
        if super::session::is_demo() {
            return Err(fail(crate::demo::BLOCKED));
        }
        let url = std::env::var("SUPABASE_URL").map_err(|_| fail("Servidor sem SUPABASE_URL"))?;
        let key = std::env::var("SUPABASE_SERVICE_ROLE_KEY")
            .ok()
            .filter(|k| !k.is_empty())
            .ok_or_else(|| fail("Equipe não configurada no servidor (SUPABASE_SERVICE_ROLE_KEY)."))?;
        Ok(HTTP.request(method, format!("{}{path}", url.trim_end_matches('/'))).header("apikey", &key).bearer_auth(&key))
    }

    pub async fn send(rb: RequestBuilder) -> Result<Response, ServerFnError> {
        let (client, request) = rb.build_split();
        let request = request.map_err(|_| fail("Falha ao conectar no servidor."))?;
        let res = if request.url().host_str() == Some(crate::demo::HOST) {
            let body = request.body().and_then(|b| b.as_bytes()).unwrap_or_default();
            let (status, text) = crate::demo::handle(request.method().as_str(), request.url(), request.headers(), body);
            let http_res = dioxus::fullstack::http::Response::builder()
                .status(status)
                .header("content-type", "application/json")
                .body(text)
                .map_err(|_| fail("Falha ao conectar no servidor."))?;
            Response::from(http_res)
        } else {
            client.execute(request).await.map_err(|_| fail("Falha ao conectar no servidor."))?
        };
        if res.status().is_success() {
            return Ok(res);
        }
        let status = res.status().as_u16();
        let path = res.url().path().to_string();
        let body = res.text().await.unwrap_or_default();
        // O cliente só vê a mensagem segura; o motivo real fica no log do servidor.
        eprintln!("supabase {status} {path}: {}", body.chars().take(500).collect::<String>());
        Err(fail(error_message(status, &body)))
    }

    pub async fn json<T: DeserializeOwned>(rb: RequestBuilder) -> Result<T, ServerFnError> {
        send(rb).await?.json().await.map_err(|e| {
            eprintln!("supabase resposta inválida: {e}");
            fail("Resposta inválida do servidor.")
        })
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
            // Só acontece se a migration 0023_free_access não foi aplicada no banco
            return "Gravação bloqueada pelo banco (assinatura). Peça ao administrador para aplicar a migration 0023_free_access.".into();
        }
        if body.contains("JUSTIFICATIVA_OBRIGATORIA") {
            return "Diferença de R$ 5 ou mais: explique o motivo para fechar o caixa.".into();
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
            // Mensagens escritas para o usuário: RAISE de regra (P0001/P0002) e falta de permissão em português.
            if code == "P0001" || code == "P0002" || (code == "42501" && !msg.starts_with("permission denied")) {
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
pub(crate) mod session {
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

    /// Id do usuário (claim `sub`) do token já validado pelo Supabase.
    pub fn jwt_sub(jwt: &str) -> Option<String> {
        if let Some(sid) = crate::demo::sid(jwt) {
            return Some(sid.to_string());
        }
        #[derive(serde::Deserialize)]
        struct Claims {
            sub: String,
        }
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(jwt.split('.').nth(1)?).ok()?;
        serde_json::from_slice::<Claims>(&payload).ok().map(|c| c.sub).filter(|s| super::sb::is_uuid(s))
    }

    /// A requisição atual é de uma sessão demo (cookie com token "demo.<id>").
    pub fn is_demo() -> bool {
        FullstackContext::current().is_some_and(|ctx| {
            let parts = ctx.parts_mut();
            parts.headers.get(http::header::COOKIE).and_then(|h| h.to_str().ok()).and_then(parse_cookie).is_some_and(|v| v.starts_with("demo."))
        })
    }

    /// Id da sessão demo do cookie desta requisição, se houver.
    pub fn demo_sid() -> Option<String> {
        let ctx = FullstackContext::current()?;
        let parts = ctx.parts_mut();
        let raw = parse_cookie(parts.headers.get(http::header::COOKIE)?.to_str().ok()?)?;
        crate::demo::sid(raw.split('|').next()?).map(str::to_string)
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
        if let Some(sid) = crate::demo::sid(access) {
            return if crate::demo::alive(sid) { Ok(access.to_string()) } else { Err(fail(EXPIRED)) };
        }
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
                // O resto desta requisição usa o token novo: o refresh antigo já foi trocado
                // e reutilizá-lo faria o Supabase revogar a sessão.
                if let (Some(ctx), Ok(v)) = (
                    FullstackContext::current(),
                    http::HeaderValue::from_str(&format!("{COOKIE}={}|{}", t.access_token, t.refresh_token)),
                ) {
                    ctx.parts_mut().headers.insert(http::header::COOKIE, v);
                }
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

/// Acesso ao Supabase com o login da requisição: um token por chamada de server function.
#[cfg(feature = "server")]
pub(crate) mod db {
    use super::{sb::*, session::access_token};
    use dioxus::prelude::ServerFnError;
    use reqwest::Method;
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    pub struct Db {
        pub token: String,
    }

    impl Db {
        pub async fn new() -> Result<Self, ServerFnError> {
            Ok(Self { token: access_token().await? })
        }

        pub async fn tenant(&self) -> Result<String, ServerFnError> {
            tenant_id(&self.token).await
        }

        pub async fn get<T: DeserializeOwned>(&self, table: &str, query: &[(&str, String)]) -> Result<T, ServerFnError> {
            json(req(Method::GET, &format!("/rest/v1/{table}"), Some(&self.token))?.query(query)).await
        }

        /// Insere e devolve as linhas criadas.
        pub async fn insert<T: DeserializeOwned>(&self, table: &str, body: &Value) -> Result<T, ServerFnError> {
            json(req(Method::POST, &format!("/rest/v1/{table}"), Some(&self.token))?
                .header("Prefer", "return=representation")
                .json(body))
            .await
        }

        pub async fn patch(&self, table: &str, id: &str, body: &Value) -> Result<(), ServerFnError> {
            check_id(id)?;
            send(req(Method::PATCH, &format!("/rest/v1/{table}"), Some(&self.token))?
                .query(&[("id", format!("eq.{id}"))])
                .json(body))
            .await?;
            Ok(())
        }

        /// PATCH filtrando por uma coluna qualquer (ex.: profiles.user_id).
        pub async fn patch_by(&self, table: &str, column: &str, value: &str, body: &Value) -> Result<(), ServerFnError> {
            send(req(Method::PATCH, &format!("/rest/v1/{table}"), Some(&self.token))?
                .query(&[(column, format!("eq.{value}"))])
                .json(body))
            .await?;
            Ok(())
        }

        /// PATCH/DELETE com filtros PostgREST já montados (ex.: [("line_name", "eq.Apple")]).
        pub async fn patch_where(&self, table: &str, filters: &[(&str, String)], body: &Value) -> Result<(), ServerFnError> {
            send(req(Method::PATCH, &format!("/rest/v1/{table}"), Some(&self.token))?.query(filters).json(body)).await?;
            Ok(())
        }

        pub async fn delete_where(&self, table: &str, filters: &[(&str, String)]) -> Result<(), ServerFnError> {
            if filters.is_empty() {
                return Err(fail("Filtro obrigatório."));
            }
            send(req(Method::DELETE, &format!("/rest/v1/{table}"), Some(&self.token))?.query(filters)).await?;
            Ok(())
        }

        pub async fn delete(&self, table: &str, id: &str) -> Result<(), ServerFnError> {
            check_id(id)?;
            send(req(Method::DELETE, &format!("/rest/v1/{table}"), Some(&self.token))?.query(&[("id", format!("eq.{id}"))])).await?;
            Ok(())
        }

        pub async fn rpc<T: DeserializeOwned>(&self, name: &str, args: &Value) -> Result<T, ServerFnError> {
            json(req(Method::POST, &format!("/rest/v1/rpc/{name}"), Some(&self.token))?.json(args)).await
        }

        /// RPC sem retorno útil.
        pub async fn call(&self, name: &str, args: &Value) -> Result<(), ServerFnError> {
            send(req(Method::POST, &format!("/rest/v1/rpc/{name}"), Some(&self.token))?.json(args)).await?;
            Ok(())
        }
    }

    pub fn check_id(id: &str) -> Result<(), ServerFnError> {
        if is_uuid(id) { Ok(()) } else { Err(fail("Registro não encontrado.")) }
    }

    /// Texto opcional: vazio vira null.
    pub fn opt(s: &Option<String>) -> Value {
        s.as_deref().map(str::trim).filter(|v| !v.is_empty()).map_or(Value::Null, |v| json!(v))
    }

    pub fn money_ok(v: f64) -> bool {
        v.is_finite() && (0.0..=10_000_000.0).contains(&v)
    }

    pub fn text_ok(v: &str, max: usize) -> bool {
        v.chars().count() <= max
    }
}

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

/// Entra numa loja de demonstração (dados de exemplo só em memória, somem em 2 h sem uso).
#[server]
pub async fn login_demo() -> Result<(), ServerFnError> {
    let token = crate::demo::create().ok_or_else(|| fail("Demonstração lotada agora. Tente de novo em alguns minutos."))?;
    write(Some(&Tokens { access_token: token, refresh_token: "demo".into() }));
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
        ("select", "id,os_number,client_name,device_model,status,total_price,created_at,photos,approved_by_client,technician,service_order_items(on_order,procurement_status)".to_string()),
        ("order", "created_at.desc".into()),
        ("limit", limit),
        ("offset", offset),
    ];
    if let Some((_, _, list)) = STAGES.iter().find(|(id, _, _)| *id == status) {
        q.push(("status", format!("in.({})", list.join(","))));
    } else if !status.is_empty() {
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

#[cfg(feature = "server")]
const DETAIL_SELECT: &str = "id,os_number,status,approved_by_client,created_at,public_token,\
    client_name,client_phone,client_document,client_address,device_model,device_imei,device_color,\
    serial_number,accessories,defect_reported,technical_report,unlock_type,unlock_pattern,checklist,\
    warranty,technician,estimated_time,public_notes,photos,total_price,\
    items:service_order_items(name,quantity,unit_price,product_id,cost,labor,margin,on_order,procurement_status),\
    history:service_order_history(status,description,created_at)";

#[cfg(feature = "server")]
async fn fetch_detail(token: &str, id: &str) -> Result<OsDetail, ServerFnError> {
    if !is_uuid(id) {
        return Err(fail("OS não encontrada."));
    }
    let res = req(Method::GET, "/rest/v1/service_orders", Some(token))?
        .query(&[("select", DETAIL_SELECT), ("id", &format!("eq.{id}")), ("history.order", "created_at.desc")])
        .header("Accept", "application/vnd.pgrst.object+json");
    json(res).await.map_err(|e| {
        // 406 = nenhuma linha (inexistente ou de outra loja, via RLS)
        if e.to_string().contains("Não foi possível") { fail("OS não encontrada.") } else { e }
    })
}

/// OS completa com itens e histórico, numa consulta só.
#[server]
pub async fn get_service_order(id: String) -> Result<OsDetail, ServerFnError> {
    let token = access_token().await?;
    fetch_detail(&token, &id).await
}

/// Salva a edição da OS. Regras do form TS:
/// - itens definem o total; em Concluído/Entregue ficam como recebidos;
/// - OS já aprovada com preço/itens alterados volta para "Orçado" e perde a aprovação;
/// - observação pública nova gera "Nova Nota" no histórico;
/// - lançamentos já pagos têm o lucro recalculado.
#[server]
pub async fn update_service_order(id: String, mut fields: OsFields) -> Result<(), ServerFnError> {
    fields.validate().map_err(fail)?;
    let token = access_token().await?;
    let old = fetch_detail(&token, &id).await?;
    let tenant = tenant_id(&token).await?;

    // Fotos: por enquanto só remoção (upload ainda não portado), então só aceita as que já existem.
    let old_photos = old.fields.photos.clone().unwrap_or_default();
    if fields.photos.as_ref().is_some_and(|p| p.iter().any(|u| !old_photos.contains(u))) {
        return Err(fail("Foto inválida."));
    }

    let done = matches!(old.status.as_str(), "Concluído" | "Entregue");
    if done {
        for i in &mut fields.items {
            i.on_order = Some(false);
            i.procurement_status = Some("Recebido".into());
        }
    }
    let total = round2(fields.computed_total());
    let items_changed = fields.items != old.fields.items;
    let price_changed = (total - old.fields.total_price).abs() >= 0.005;
    let requote = old.approved_by_client == Some(true) && (items_changed || price_changed);

    let text = |v: &Option<String>| v.as_deref().and_then(none_if_empty).map(str::to_string);
    let unlock_type = fields.unlock_type.clone().unwrap_or_else(|| "none".into());
    let mut updates = json!({
        "client_name": fields.client_name.trim(),
        "client_phone": text(&fields.client_phone),
        "client_document": text(&fields.client_document),
        "client_address": text(&fields.client_address),
        "device_model": fields.device_model.trim(),
        "device_imei": text(&fields.device_imei),
        "device_color": text(&fields.device_color),
        "serial_number": text(&fields.serial_number),
        "accessories": text(&fields.accessories),
        "defect_reported": text(&fields.defect_reported),
        "technical_report": text(&fields.technical_report),
        "unlock_pattern": if unlock_type == "none" { None } else { text(&fields.unlock_pattern) },
        "unlock_type": unlock_type,
        "checklist": fields.checklist.clone().unwrap_or_default(),
        "warranty": text(&fields.warranty),
        "technician": text(&fields.technician),
        "estimated_time": text(&fields.estimated_time),
        "public_notes": text(&fields.public_notes),
        "photos": fields.photos.clone().unwrap_or(old_photos),
        "total_parts": round2(items_total(&fields.items)),
        "total_price": total,
    });
    if requote {
        updates["approved_by_client"] = json!(false);
    }
    let requote_desc = format!(
        "O orçamento foi alterado de {} para {}. O status retornou para 'Orçado' para nova aprovação do cliente.",
        brl(old.fields.total_price),
        brl(total)
    );
    let os_row = OsRow::load(&token, &id).await?;

    if requote && old.status != "Orçado" {
        // Tudo numa transação: campos, itens, status e histórico
        send(req(Method::POST, "/rest/v1/rpc/apply_os_status_transition", Some(&token))?.json(&json!({
            "p_os_id": id,
            "p_new_status": "Orçado",
            "p_updates": updates,
            "p_items": if items_changed { Some(&fields.items) } else { None },
            "p_history_status": "Orçamento Alterado (Re-Orçado)",
            "p_history_description": requote_desc,
            "p_history_type": "status",
        })))
        .await?;
        let _ = send(req(Method::POST, "/rest/v1/rpc/resolve_reminders_for_os", Some(&token))?
            .json(&json!({ "p_os_id": id, "p_new_status": "Orçado" })))
        .await;
    } else {
        if items_changed {
            replace_items(&token, &tenant, &id, &fields.items).await?;
        }
        send(req(Method::PATCH, "/rest/v1/service_orders", Some(&token))?
            .query(&[("id", format!("eq.{id}"))])
            .json(&updates)) // updated_at: trigger update_service_orders_updated_at
        .await?;
        if requote {
            add_history(&token, &tenant, &id, "Orçamento Alterado (Re-Orçado)", "status", &requote_desc).await;
        }
        // Peça nova a encomendar: a OS passa a aguardar a peça (regra do TS; orçamento em aprovação fica como está)
        let on_order = |items: &[OsItem]| items.iter().filter(|i| i.on_order == Some(true)).count();
        if !requote && on_order(&fields.items) > on_order(&old.fields.items)
            && !matches!(old.status.as_str(), "Concluído" | "Entregue" | "Pago" | "Reprovado" | "Orçado" | "Aguardando Peça")
        {
            let row = OsRow::load(&token, &id).await?;
            transition(&token, &row, "Aguardando Peça", json!({})).await?;
        }
    }

    if requote {
        let _ = send(req(Method::POST, "/rest/v1/activities", Some(&token))?.json(&json!({
            "user_id": tenant, "type": "OS_STATUS", "title": "OS Alterada e Re-Orçada",
            "description": format!("OS #{} alterada pelo técnico. Preço anterior: {} -> Novo: {}. Nova aprovação pendente.",
                os_row.short(), brl(old.fields.total_price), brl(total)),
            "metadata": { "osId": id, "oldPrice": old.fields.total_price, "newPrice": total },
        })))
        .await;
    }
    let new_notes = text(&fields.public_notes);
    if new_notes.is_some() && new_notes != text(&old.fields.public_notes) {
        add_history(&token, &tenant, &id, "Nova Nota", "note", "Técnico adicionou observações públicas.").await;
    }
    if items_changed || price_changed {
        // Custo com os itens novos (lidos de novo para pegar o preço de custo dos produtos)
        let cost = OsRow::load(&token, &id).await.map(|o| o.items_cost()).unwrap_or(0.0);
        resync_paid_profits(&token, os_row.short(), cost).await;
    }
    Ok(())
}

/// Troca os itens sem risco de perder dados: insere os novos e só depois apaga os antigos.
#[cfg(feature = "server")]
async fn replace_items(token: &str, tenant: &str, os_id: &str, items: &[OsItem]) -> Result<(), ServerFnError> {
    #[derive(serde::Deserialize)]
    struct Id {
        id: String,
    }
    let old: Vec<Id> = json(req(Method::GET, "/rest/v1/service_order_items", Some(token))?
        .query(&[("select", "id".to_string()), ("os_id", format!("eq.{os_id}"))]))
    .await?;
    if !items.is_empty() {
        let rows: Vec<_> = items
            .iter()
            .map(|i| {
                json!({
                    "os_id": os_id, "user_id": tenant, "name": i.name.trim(), "quantity": i.quantity,
                    "unit_price": i.unit_price, "product_id": i.product_id,
                    "cost": i.cost.unwrap_or(0.0), "labor": i.labor.unwrap_or(0.0), "margin": i.margin.unwrap_or(0.0),
                    "on_order": i.on_order.unwrap_or(false), "procurement_status": i.procurement_status,
                })
            })
            .collect();
        send(req(Method::POST, "/rest/v1/service_order_items", Some(token))?.json(&rows)).await?;
    }
    if !old.is_empty() {
        let ids: Vec<&str> = old.iter().map(|i| i.id.as_str()).collect();
        send(req(Method::DELETE, "/rest/v1/service_order_items", Some(token))?
            .query(&[("id", format!("in.({})", ids.join(",")))]))
        .await?;
    }
    Ok(())
}

/// Entrada no histórico; falha não desfaz o que já foi salvo (igual ao TS).
#[cfg(feature = "server")]
async fn add_history(token: &str, tenant: &str, os_id: &str, status: &str, kind: &str, description: &str) {
    if let Ok(rb) = req(Method::POST, "/rest/v1/service_order_history", Some(token)) {
        let _ = send(rb.json(&json!({
            "os_id": os_id, "user_id": tenant, "status": status, "type": kind, "description": description,
        })))
        .await;
    }
}

/// Recalcula o lucro dos lançamentos de venda já pagos desta OS ("OS #xxxx").
#[cfg(feature = "server")]
async fn resync_paid_profits(token: &str, short: &str, items_cost: f64) {
    #[derive(serde::Deserialize)]
    struct Tx {
        id: String,
        amount: f64,
        fee_amount: Option<f64>,
    }
    let Ok(rb) = req(Method::GET, "/rest/v1/transactions", Some(token)) else { return };
    let Ok(txs) = json::<Vec<Tx>>(rb.query(&[
        ("select", "id,amount,fee_amount".to_string()),
        ("type", "eq.income".into()),
        ("kind", "eq.sale".into()),
        ("description", format!("like.*OS #{short}*")),
    ]))
    .await
    else {
        return;
    };
    let paid: Vec<(f64, f64)> = txs.iter().map(|t| (t.amount, t.fee_amount.unwrap_or(0.0))).collect();
    for (t, profit) in txs.iter().zip(resync_profits(&paid, items_cost)) {
        if let Ok(rb) = req(Method::PATCH, "/rest/v1/transactions", Some(token)) {
            let _ = send(rb.query(&[("id", format!("eq.{}", t.id))]).json(&json!({ "net_profit": profit }))).await;
        }
    }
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
                "status": if os.as_quote { "Orçado" } else if os.items.iter().any(|i| i.on_order == Some(true)) { "Aguardando Peça" } else { "Pendente" },
                "unlock_type": "none",
                "checklist": {},
                "total_parts": os.items_total(),
                "total_labor": 0,
                "total_price": os.total_price(),
                "approved_by_client": false,
                "client_document": none_if_empty(&os.client_document),
                "client_address": none_if_empty(&os.client_address),
                "estimated_time": none_if_empty(&os.estimated_time),
                "warranty": none_if_empty(&os.warranty),
                "public_notes": none_if_empty(&os.public_notes),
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
                    "cost": i.cost.unwrap_or(0.0), "labor": 0, "margin": 0, "on_order": i.on_order.unwrap_or(false),
                    "procurement_status": i.procurement_status,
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

/// Dados da OS usados nas transições (lidos do banco, nunca do cliente).
#[cfg(feature = "server")]
#[derive(serde::Deserialize)]
struct OsRow {
    id: String,
    status: String,
    client_id: Option<String>,
    client_name: String,
    client_phone: Option<String>,
    device_model: String,
    total_price: f64,
    #[serde(default)]
    items: Vec<CostItem>,
}

#[cfg(feature = "server")]
#[derive(serde::Deserialize)]
struct CostItem {
    quantity: Option<f64>,
    cost: Option<f64>,
    product: Option<ProductCost>,
}

#[cfg(feature = "server")]
#[derive(serde::Deserialize)]
struct ProductCost {
    price_cost: Option<f64>,
}

#[cfg(feature = "server")]
impl OsRow {
    async fn load(token: &str, id: &str) -> Result<Self, ServerFnError> {
        if !is_uuid(id) {
            return Err(fail("OS não encontrada."));
        }
        let rb = req(Method::GET, "/rest/v1/service_orders", Some(token))?
            .query(&[
                (
                    "select",
                    "id,status,client_id,client_name,client_phone,device_model,total_price,\
                     items:service_order_items(quantity,cost,product:products(price_cost))",
                ),
                ("id", &format!("eq.{id}")),
            ])
            .header("Accept", "application/vnd.pgrst.object+json");
        json(rb).await.map_err(|e| if e.to_string().contains("Não foi possível") { fail("OS não encontrada.") } else { e })
    }

    /// "OS #xxxx": últimos 4 caracteres do id, como o Financeiro do TS identifica os lançamentos.
    fn short(&self) -> &str {
        &self.id[self.id.len() - 4..]
    }

    /// Custo das peças: custo do item, senão preço de custo do produto (computeItemsTotalCost).
    /// shortcut: o TS também procurava custo em service_templates, mas essa tabela não tem coluna de custo no schema.
    fn items_cost(&self) -> f64 {
        self.items
            .iter()
            .map(|i| {
                let unit = i.cost.filter(|c| *c != 0.0).or(i.product.as_ref().and_then(|p| p.price_cost)).unwrap_or(0.0);
                unit * i.quantity.unwrap_or(1.0)
            })
            .sum()
    }
}

/// Status + histórico pela RPC transacional; depois avisos e atividade (falhas não desfazem a transição).
#[cfg(feature = "server")]
async fn transition(token: &str, os: &OsRow, to: &str, updates: serde_json::Value) -> Result<(), ServerFnError> {
    let from = &os.status;
    send(req(Method::POST, "/rest/v1/rpc/apply_os_status_transition", Some(token))?.json(&json!({
        "p_os_id": os.id,
        "p_new_status": to,
        "p_updates": updates,
        "p_history_status": format!("Status: {to}"),
        "p_history_description": format!("Alterado de {from} para {to}"),
        "p_history_type": "status",
    })))
    .await?;
    let _ = send(req(Method::POST, "/rest/v1/rpc/resolve_reminders_for_os", Some(token))?
        .json(&json!({ "p_os_id": os.id, "p_new_status": to })))
    .await;
    if let Ok(tenant) = tenant_id(token).await {
        let _ = send(req(Method::POST, "/rest/v1/activities", Some(token))?.json(&json!({
            "user_id": tenant,
            "type": "OS_STATUS",
            "title": "Status de OS Alterado",
            "description": format!("OS #{} ({}): {from} -> {to}", os.short(), os.device_model),
            "metadata": { "osId": os.id, "oldStatus": from, "newStatus": to },
        })))
        .await;
    }
    Ok(())
}

/// Muda o status (exceto Entregue/Pago, que passam pelo fluxo de entrega).
/// Exclui a OS (o banco só deixa apagar as da própria loja).
#[server]
pub async fn delete_service_order(id: String) -> Result<(), ServerFnError> {
    if id.is_empty() || id.len() > 64 {
        return Err(fail("OS inválida."));
    }
    db::Db::new().await?.delete("service_orders", &id).await
}

/// Permissão da equipe (dono tem todas). Só para esconder dados na tela; o banco aplica de verdade.
#[server]
pub async fn can(permission: String) -> Result<bool, ServerFnError> {
    if !permission.chars().all(|c| c.is_ascii_lowercase() || c == '_') || permission.len() > 40 {
        return Err(fail("Permissão inválida."));
    }
    db::Db::new().await?.rpc("has_permission", &json!({ "p_permission": permission })).await
}

#[server]
pub async fn change_status(id: String, to: String) -> Result<(), ServerFnError> {
    if !STATUSES.contains(&to.as_str()) {
        return Err(fail("Status de OS inválido."));
    }
    if PAYMENT_STATUSES.contains(&to.as_str()) {
        return Err(fail("Use \"Entregar\" para registrar a entrega e o pagamento."));
    }
    let token = access_token().await?;
    let os = OsRow::load(&token, &id).await?;
    if os.status == to {
        return Err(fail("A OS já está neste status."));
    }
    transition(&token, &os, &to, json!({})).await
}

// ---------------------------------------------------------------------------------
// Caixa
// ---------------------------------------------------------------------------------

#[cfg(feature = "server")]
async fn open_flow(token: &str) -> Result<Option<OpenCash>, ServerFnError> {
    let rows: Vec<OpenCash> = json(req(Method::GET, "/rest/v1/cash_flows", Some(token))?.query(&[
        ("select", "id,date,initial_amount,transactions(id,type,kind,amount,description,payment_method,date)"),
        ("status", "eq.OPEN"),
        ("order", "date.desc"),
        ("limit", "1"),
        ("transactions.order", "date.desc"),
    ]))
    .await?;
    Ok(rows.into_iter().next())
}

#[cfg(feature = "server")]
async fn last_closed_amount(token: &str) -> Result<Option<f64>, ServerFnError> {
    #[derive(serde::Deserialize)]
    struct Closed {
        final_amount: Option<f64>,
    }
    let last: Vec<Closed> = json(req(Method::GET, "/rest/v1/cash_flows", Some(token))?.query(&[
        ("select", "final_amount"),
        ("status", "eq.CLOSED"),
        ("order", "date.desc"),
        ("limit", "1"),
    ]))
    .await?;
    Ok(last.into_iter().next().and_then(|c| c.final_amount))
}

/// Caixa aberto (com lançamentos) e o valor do último fechamento.
#[server]
pub async fn cash_state() -> Result<CashState, ServerFnError> {
    let token = access_token().await?;
    Ok(CashState { open: open_flow(&token).await?, last_closed_amount: last_closed_amount(&token).await? })
}

/// Abre o caixa; diferença para o último fechamento vira "Ajuste de Abertura" (igual ao TS).
#[server]
pub async fn open_cash(amount: f64) -> Result<(), ServerFnError> {
    if !amount.is_finite() || !(0.0..=10_000_000.0).contains(&amount) {
        return Err(fail("Valor inválido."));
    }
    let token = access_token().await?;
    if open_flow(&token).await?.is_some() {
        return Err(fail("Já existe um caixa aberto."));
    }
    let state_last = last_closed_amount(&token).await?;
    let tenant = tenant_id(&token).await?;
    #[derive(serde::Deserialize)]
    struct Created {
        id: String,
    }
    let flow: Created = json(
        req(Method::POST, "/rest/v1/cash_flows?select=id", Some(&token))?
            .header("Prefer", "return=representation")
            .header("Accept", "application/vnd.pgrst.object+json")
            .json(&json!({ "user_id": tenant, "status": "OPEN", "initial_amount": round2(amount) })),
    )
    .await?;
    if let Some(last) = state_last {
        let diff = round2(amount - last);
        if diff.abs() > 0.01 {
            send(req(Method::POST, "/rest/v1/transactions", Some(&token))?.json(&json!({
                "user_id": tenant, "cash_flow_id": flow.id,
                "type": if diff < 0.0 { "expense" } else { "income" },
                "kind": "adjustment", "amount": diff.abs(), "net_profit": 0,
                "description": "Ajuste de Abertura (Quebra/Sobra)", "category": "Ajuste de Caixa",
                "payment_method": "cash",
            })))
            .await?;
        }
    }
    Ok(())
}

/// Fecha o caixa pela RPC do banco (confere permissão, calcula esperado, exige justificativa).
#[server]
pub async fn close_cash(id: String, counted: [f64; 4], justification: String) -> Result<(), ServerFnError> {
    if !is_uuid(&id) || counted.iter().any(|v| !v.is_finite() || !(0.0..=10_000_000.0).contains(v)) {
        return Err(fail("Valores inválidos."));
    }
    let token = access_token().await?;
    send(req(Method::POST, "/rest/v1/rpc/close_cash_flow", Some(&token))?.json(&json!({
        "p_flow_id": id,
        "p_counted_cash": counted[0], "p_counted_pix": counted[1],
        "p_counted_debit": counted[2], "p_counted_card": counted[3],
        "p_justification": justification.trim().chars().take(500).collect::<String>(),
    })))
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------------
// Entrega com pagamento
// ---------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DeliveryInfo {
    pub total: f64,
    pub cashback_balance: f64,
    pub cash_open: bool,
    pub fees: CardFees,
}

#[cfg(feature = "server")]
#[derive(serde::Deserialize)]
struct Client {
    id: String,
    cashback_balance: Option<f64>,
}

#[cfg(feature = "server")]
#[derive(serde::Deserialize)]
struct Profile {
    cashback_percent: Option<f64>,
    card_fees: Option<serde_json::Value>,
    default_card_fee: Option<f64>,
}

/// Cliente cadastrado da OS: pelo id, ou pelo telefone quando a OS não tem cliente vinculado.
#[cfg(feature = "server")]
async fn find_client(token: &str, os: &OsRow) -> Result<Option<Client>, ServerFnError> {
    let filter = match (&os.client_id, os.client_phone.as_deref().and_then(none_if_empty)) {
        (Some(id), _) if is_uuid(id) => ("id", format!("eq.{id}")),
        (None, Some(phone)) => ("phone", format!("eq.{phone}")),
        _ => return Ok(None),
    };
    let rows: Vec<Client> = json(req(Method::GET, "/rest/v1/suppliers", Some(token))?.query(&[
        ("select", "id,cashback_balance".to_string()),
        filter,
        ("limit", "1".into()),
    ]))
    .await?;
    Ok(rows.into_iter().next())
}

#[cfg(feature = "server")]
async fn load_profile(token: &str, tenant: &str) -> Result<Profile, ServerFnError> {
    let rows: Vec<Profile> = json(req(Method::GET, "/rest/v1/profiles", Some(token))?.query(&[
        ("select", "cashback_percent,card_fees,default_card_fee"),
        ("user_id", &format!("eq.{tenant}")),
    ]))
    .await?;
    Ok(rows.into_iter().next().unwrap_or(Profile { cashback_percent: None, card_fees: None, default_card_fee: None }))
}

/// O que a tela de entrega precisa: total, cashback do cliente, caixa aberto e taxas.
#[server]
pub async fn delivery_info(id: String) -> Result<DeliveryInfo, ServerFnError> {
    let token = access_token().await?;
    let os = OsRow::load(&token, &id).await?;
    let tenant = tenant_id(&token).await?;
    let profile = load_profile(&token, &tenant).await?;
    let client = find_client(&token, &os).await?;
    Ok(DeliveryInfo {
        total: os.total_price,
        cashback_balance: client.and_then(|c| c.cashback_balance).unwrap_or(0.0).max(0.0),
        cash_open: open_flow(&token).await?.is_some(),
        fees: CardFees::from_json(profile.card_fees.as_ref().unwrap_or(&serde_json::Value::Null), profile.default_card_fee),
    })
}

/// Entrega a OS: registra o pagamento no caixa, muda para Entregue e atualiza o cashback.
/// Valores, taxas e lucro são recalculados aqui a partir do banco; o cliente só escolhe as formas.
#[server]
pub async fn deliver_os(id: String, use_cashback: bool, unpaid: bool, lines: Vec<PaymentLine>) -> Result<(), ServerFnError> {
    let token = access_token().await?;
    let os = OsRow::load(&token, &id).await?;
    if PAYMENT_STATUSES.contains(&os.status.as_str()) {
        return Err(fail("Esta OS já foi entregue."));
    }
    let tenant = tenant_id(&token).await?;
    let profile = load_profile(&token, &tenant).await?;
    let client = find_client(&token, &os).await?;
    let balance = client.as_ref().and_then(|c| c.cashback_balance).unwrap_or(0.0).max(0.0);
    let applied = if use_cashback { round2(balance.min(os.total_price)) } else { 0.0 };
    let to_pay = round2((os.total_price - applied).max(0.0));

    // 1. Pagamento no caixa (nada é gravado antes de tudo estar validado)
    let mut created: Vec<String> = Vec::new();
    if !unpaid && to_pay > 0.0 {
        if !is_complete(to_pay, &lines) {
            return Err(fail("A soma das formas de pagamento precisa ser igual ao valor a receber."));
        }
        let flow = open_flow(&token)
            .await?
            .ok_or_else(|| fail("Caixa fechado. Abra o caixa para entregar a OS."))?;
        let fees = CardFees::from_json(profile.card_fees.as_ref().unwrap_or(&serde_json::Value::Null), profile.default_card_fee);
        let resolved: Vec<Resolved> = lines.iter().map(|l| resolve(l, &fees)).collect();
        let profit = (to_pay - os.items_cost()).max(0.0);
        let profits = split_profit(profit, to_pay, &resolved);
        let prefix = format!("OS #{} - {}", os.short(), os.client_name);

        // Entrega repetida da mesma OS no mesmo caixa: substitui os lançamentos anteriores
        let old: Vec<serde_json::Value> = flow
            .transactions
            .iter()
            .filter(|t| t.kind_type == "income" && t.description.as_deref().is_some_and(|d| d.contains(&format!("OS #{}", os.short()))))
            .map(|t| json!(t.id))
            .collect();

        let rows: Vec<_> = resolved
            .iter()
            .zip(&profits)
            .enumerate()
            .map(|(i, (p, profit))| {
                let n = resolved.len();
                json!({
                    "user_id": tenant, "cash_flow_id": flow.id, "type": "income", "kind": "sale",
                    "amount": p.charged, "net_profit": profit, "fee_amount": p.fee,
                    "installments": (p.line.method == "card").then_some(p.line.installments),
                    "payment_method": p.line.method, "category": "Serviço",
                    "description": if n > 1 { format!("{prefix} ({}/{n})", i + 1) } else { prefix.clone() },
                })
            })
            .collect();
        #[derive(serde::Deserialize)]
        struct Id {
            id: String,
        }
        let ids: Vec<Id> = json(
            req(Method::POST, "/rest/v1/transactions?select=id", Some(&token))?
                .header("Prefer", "return=representation")
                .json(&rows),
        )
        .await?;
        created = ids.into_iter().map(|i| i.id).collect();
        for old_id in old {
            let _ = send(req(Method::DELETE, "/rest/v1/transactions", Some(&token))?
                .query(&[("id", format!("eq.{}", old_id.as_str().unwrap_or_default()))]))
            .await;
        }
    }

    // 2. Status Entregue (+ cashback usado); se falhar, desfaz os lançamentos
    if let Err(e) = transition(&token, &os, "Entregue", json!({ "applied_cashback": applied })).await {
        for id in &created {
            let _ = send(req(Method::DELETE, "/rest/v1/transactions", Some(&token))?.query(&[("id", format!("eq.{id}"))])).await;
        }
        return Err(e);
    }

    // 3. Cashback: resgata o usado e gera novo só quando pagou sem resgatar (igual ao TS; falha não desfaz)
    if let Some(c) = client {
        let earned = if !unpaid && applied <= 0.0 { earned_cashback(to_pay, profile.cashback_percent.unwrap_or(5.0)) } else { 0.0 };
        let new_balance = round2((balance - applied + earned).max(0.0));
        let _ = send(req(Method::PATCH, "/rest/v1/suppliers", Some(&token))?
            .query(&[("id", format!("eq.{}", c.id))])
            .json(&json!({ "cashback_balance": new_balance })))
        .await;
    }
    Ok(())
}

/// Endereço público do app (links de acompanhamento enviados ao cliente).
#[server]
pub async fn public_url() -> Result<String, ServerFnError> {
    Ok(std::env::var("PUBLIC_URL").unwrap_or_default().trim_end_matches('/').to_string())
}
