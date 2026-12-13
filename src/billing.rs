//! Assinatura do FixioOS pelo Mercado Pago (cartão recorrente ou Pix de 30 dias) e o webhook.
//! O webhook nunca confia no corpo da notificação: busca o recurso na API do Mercado Pago
//! e só então grava em `subscriptions` com a service_role.
use crate::models::brl;
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

pub const GRACE_DAYS: i64 = 3;
pub const PIX_PERIOD_DAYS: i64 = 30;
const DAY: i64 = 86_400;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Subscription {
    pub status: String,
    pub trial_ends_at: Option<String>,
    pub current_period_end: Option<String>,
    pub payment_method: Option<String>,
    pub mp_preapproval_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Access {
    pub has_access: bool,
    pub days_left: Option<i64>,
    pub in_grace: bool,
}

/// Mesma regra de subscription_has_access no banco.
pub fn access(sub: Option<&Subscription>, now: i64) -> Access {
    let Some(sub) = sub else { return Access::default() };
    if sub.status == "courtesy" {
        return Access { has_access: true, ..Default::default() };
    }
    let until = if sub.status == "trialing" { &sub.trial_ends_at } else { &sub.current_period_end };
    let Some(until) = until.as_deref().and_then(iso_to_epoch) else { return Access::default() };
    let diff = until - now;
    let grace = if sub.status == "trialing" { 0 } else { GRACE_DAYS * DAY };
    let has = diff + grace > 0;
    Access { has_access: has, days_left: Some(diff.div_euclid(DAY) + i64::from(diff.rem_euclid(DAY) > 0)), in_grace: has && diff <= 0 }
}

/// Vencimento depois de um Pix aprovado: soma 30 dias ao que ainda resta.
pub fn extend_after_pix(sub: Option<&Subscription>, now: i64) -> i64 {
    let mut best = now;
    if let Some(s) = sub {
        if let Some(t) = s.current_period_end.as_deref().and_then(iso_to_epoch) {
            best = best.max(t);
        }
        if s.status == "trialing" {
            if let Some(t) = s.trial_ends_at.as_deref().and_then(iso_to_epoch) {
                best = best.max(t);
            }
        }
    }
    best + PIX_PERIOD_DAYS * DAY
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Preapproval {
    pub id: String,
    pub status: String,
    pub external_reference: Option<String>,
    pub next_payment_date: Option<String>,
}

/// Estado do cartão no Mercado Pago -> alteração em `subscriptions` (None = nada muda).
/// Nunca encurta um vencimento já pago nem mexe em cortesia.
pub fn patch_from_preapproval(sub: Option<&Subscription>, pre: &Preapproval) -> Option<serde_json::Value> {
    use serde_json::json;
    if sub.is_some_and(|s| s.status == "courtesy") {
        return None;
    }
    match pre.status.as_str() {
        "authorized" => {
            let cur = sub.and_then(|s| s.current_period_end.as_deref()).and_then(iso_to_epoch).unwrap_or(0);
            let next = pre.next_payment_date.as_deref().and_then(iso_to_epoch).unwrap_or(0);
            let best = cur.max(next);
            Some(json!({ "status": "active", "payment_method": "card", "mp_preapproval_id": pre.id,
                "current_period_end": (best > 0).then(|| epoch_to_iso(best)) }))
        }
        "paused" => Some(json!({ "status": "past_due", "mp_preapproval_id": pre.id })),
        "cancelled" => match sub.and_then(|s| s.mp_preapproval_id.as_deref()) {
            Some(cur) if cur != pre.id => None, // tentativa antiga
            _ => Some(json!({ "status": "canceled" })),
        },
        _ => None,
    }
}

/// x-signature do Mercado Pago: HMAC-SHA256 de "id:<data.id>;request-id:<x-request-id>;ts:<ts>;".
pub fn verify_signature(secret: &str, x_signature: &str, request_id: Option<&str>, data_id: &str) -> bool {
    #[cfg(feature = "server")]
    {
        use hmac::{Hmac, Mac};
        let mut ts = None;
        let mut v1 = None;
        for part in x_signature.split(',') {
            match part.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
                Some(("ts", v)) => ts = Some(v),
                Some(("v1", v)) => v1 = Some(v),
                _ => {}
            }
        }
        let (Some(ts), Some(v1)) = (ts, v1) else { return false };
        let id = if data_id.chars().all(|c| c.is_ascii_alphanumeric()) { data_id.to_lowercase() } else { data_id.to_string() };
        let mut manifest = format!("id:{id};");
        if let Some(r) = request_id {
            manifest += &format!("request-id:{r};");
        }
        manifest += &format!("ts:{ts};");
        let Ok(expected) = (0..v1.len() / 2).map(|i| u8::from_str_radix(v1.get(i * 2..i * 2 + 2).unwrap_or("zz"), 16)).collect::<Result<Vec<u8>, _>>() else { return false };
        let Ok(mut mac) = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()) else { return false };
        mac.update(manifest.as_bytes());
        mac.verify_slice(&expected).is_ok() // comparação em tempo constante
    }
    #[cfg(not(feature = "server"))]
    {
        let _ = (secret, x_signature, request_id, data_id);
        false
    }
}

#[cfg(feature = "server")]
mod srv {
    use super::*;
    use crate::api::sb::*;
    use reqwest::Method;
    use serde_json::{Value, json};

    pub const PIX_REF: &str = "pix:";
    pub const REASON: &str = "FixioOS Pro — assinatura mensal";

    pub struct Env {
        pub mp_token: String,
        pub plan: f64,
        pub site: String,
    }

    pub fn env() -> Result<Env, ServerFnError> {
        let mp_token = std::env::var("MP_ACCESS_TOKEN").unwrap_or_default();
        let plan: f64 = std::env::var("MP_PLAN_AMOUNT").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        if mp_token.is_empty() || plan <= 0.0 {
            return Err(fail("Cobrança não configurada no servidor (MP_ACCESS_TOKEN, MP_PLAN_AMOUNT)."));
        }
        Ok(Env { mp_token, plan, site: std::env::var("PUBLIC_URL").unwrap_or_default().trim_end_matches('/').to_string() })
    }

    pub async fn mp<T: serde::de::DeserializeOwned>(e: &Env, method: Method, path: &str, body: Option<Value>, idem: Option<String>) -> Result<T, ServerFnError> {
        let mut rb = HTTP.request(method, format!("https://api.mercadopago.com{path}")).bearer_auth(&e.mp_token);
        if let Some(k) = idem {
            rb = rb.header("X-Idempotency-Key", k);
        }
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let res = rb.send().await.map_err(|_| fail("Falha ao falar com o Mercado Pago."))?;
        let ok = res.status().is_success();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if !ok {
            let msg = v["message"].as_str().unwrap_or("erro").chars().take(200).collect::<String>();
            return Err(fail(&format!("Mercado Pago: {msg}")));
        }
        serde_json::from_value(v).map_err(|_| fail("Resposta inválida do Mercado Pago."))
    }

    pub async fn get_sub(user: &str) -> Result<Option<Subscription>, ServerFnError> {
        let rows: Vec<Subscription> = json(admin_req(Method::GET, "/rest/v1/subscriptions")?.query(&[
            ("select", "status,trial_ends_at,current_period_end,payment_method,mp_preapproval_id".to_string()),
            ("user_id", format!("eq.{user}")),
        ]))
        .await?;
        Ok(rows.into_iter().next())
    }

    pub async fn save_sub(user: &str, mut patch: Value) -> Result<(), ServerFnError> {
        patch["user_id"] = json!(user);
        send(admin_req(Method::POST, "/rest/v1/subscriptions?on_conflict=user_id")?
            .header("Prefer", "resolution=merge-duplicates,return=minimal")
            .json(&patch))
        .await?;
        Ok(())
    }

    /// Registra o evento; false se já tinha sido processado (idempotência).
    pub async fn record_event(user: Option<&str>, resource: &str, id: &str, status: &str, amount: Option<f64>, payload: &Value) -> Result<bool, ServerFnError> {
        let rows: Vec<Value> = json(admin_req(Method::POST, "/rest/v1/billing_events?on_conflict=mp_resource,mp_id,mp_status")?
            .header("Prefer", "resolution=ignore-duplicates,return=representation")
            .json(&json!({ "user_id": user, "mp_resource": resource, "mp_id": id, "mp_status": status, "amount": amount, "payload": payload })))
        .await?;
        Ok(!rows.is_empty())
    }

    pub async fn apply_pix(e: &Env, p: &Value) -> Result<(), ServerFnError> {
        let reference = p["external_reference"].as_str().unwrap_or_default();
        let Some(user) = reference.strip_prefix(PIX_REF).filter(|u| is_uuid(u)) else { return Ok(()) };
        let amount = p["transaction_amount"].as_f64().unwrap_or(0.0);
        if p["status"] != "approved" || amount + 0.001 < e.plan {
            return Ok(());
        }
        let id = p["id"].to_string();
        if !record_event(Some(user), "payment", &id, "approved", Some(amount), p).await? {
            return Ok(());
        }
        let sub = get_sub(user).await?;
        if sub.as_ref().is_some_and(|s| s.status == "courtesy") {
            return Ok(());
        }
        let card_active = sub.as_ref().is_some_and(|s| s.status == "active" && s.payment_method.as_deref() == Some("card"));
        save_sub(user, json!({
            "status": "active",
            "payment_method": if card_active { "card" } else { "pix" },
            "current_period_end": epoch_to_iso(extend_after_pix(sub.as_ref(), now_epoch())),
        }))
        .await
    }

    pub async fn sync_preapproval(e: &Env, pre_id: &str, resource: &str, id: &str, status: Option<&str>, amount: Option<f64>, payload: Option<&Value>) -> Result<(), ServerFnError> {
        let raw: Value = mp(e, Method::GET, &format!("/preapproval/{}", crate::public::url_encode(pre_id)), None, None).await?;
        let pre: Preapproval = serde_json::from_value(raw.clone()).map_err(|_| fail("Assinatura inválida."))?;
        let Some(user) = pre.external_reference.as_deref().filter(|u| is_uuid(u)) else { return Ok(()) };
        record_event(Some(user), resource, id, status.unwrap_or(&pre.status), amount, payload.unwrap_or(&raw)).await?;
        let sub = get_sub(user).await?;
        if let Some(patch) = patch_from_preapproval(sub.as_ref(), &pre) {
            save_sub(user, patch).await?;
        }
        Ok(())
    }

    /// Dono da loja atual (a assinatura é da loja).
    pub async fn owner() -> Result<(String, Option<String>), ServerFnError> {
        let db = crate::api::db::Db::new().await?;
        #[derive(Deserialize)]
        struct Ctx {
            tenant_id: Option<String>,
            role: Option<String>,
        }
        let ctx: Ctx = db.rpc("my_team_context", &json!({})).await?;
        if ctx.role.as_deref() != Some("owner") {
            return Err(fail("Só o dono da loja gerencia a assinatura."));
        }
        #[derive(Deserialize)]
        struct Me {
            email: Option<String>,
        }
        let me: Me = json(req(Method::GET, "/auth/v1/user", Some(&db.token))?).await?;
        Ok((ctx.tenant_id.ok_or_else(|| fail("Sessão expirada, entre novamente."))?, me.email))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BillingState {
    pub sub: Option<Subscription>,
    pub access: Access,
    pub plan: f64,
}

/// Lido com o login do usuário (RLS: a equipe vê a assinatura da loja).
#[server]
pub async fn billing_state() -> Result<BillingState, ServerFnError> {
    let db = crate::api::db::Db::new().await?;
    let rows: Vec<Subscription> = db.get("subscriptions", &[("select", "status,trial_ends_at,current_period_end,payment_method,mp_preapproval_id".into())]).await?;
    let sub = rows.into_iter().next();
    Ok(BillingState {
        access: access(sub.as_ref(), now_epoch()),
        sub,
        plan: std::env::var("MP_PLAN_AMOUNT").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0),
    })
}

#[server]
pub async fn subscribe_card(payer_email: String) -> Result<String, ServerFnError> {
    use crate::api::sb::fail;
    use serde_json::json;
    let e = srv::env()?;
    let (user, email) = srv::owner().await?;
    let payer = if payer_email.trim().is_empty() { email.unwrap_or_default() } else { payer_email.trim().to_lowercase() };
    if !payer.contains('@') || payer.len() > 200 {
        return Err(fail("Informe um e-mail válido."));
    }
    #[derive(Deserialize)]
    struct Pre {
        id: String,
        init_point: String,
    }
    let pre: Pre = srv::mp(&e, reqwest::Method::POST, "/preapproval", Some(json!({
        "reason": srv::REASON, "external_reference": user, "payer_email": payer,
        "back_url": format!("{}/assinatura", e.site), "status": "pending",
        "auto_recurring": { "frequency": 1, "frequency_type": "months", "transaction_amount": e.plan, "currency_id": "BRL" },
    })), None).await?;
    let sub = srv::get_sub(&user).await?;
    // Guarda a tentativa sem mudar o status: só o webhook ativa
    if !sub.is_some_and(|s| s.status == "active" && s.payment_method.as_deref() == Some("card")) {
        srv::save_sub(&user, json!({ "mp_preapproval_id": pre.id, "mp_payer_email": payer })).await?;
    }
    if !pre.init_point.starts_with("https://") {
        return Err(fail("Resposta inválida do Mercado Pago."));
    }
    Ok(pre.init_point)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pix {
    pub payment_id: String,
    pub qr_code: String,
    pub qr_code_base64: String,
    pub amount: f64,
}

#[server]
pub async fn create_pix() -> Result<Pix, ServerFnError> {
    use serde_json::{Value, json};
    let e = srv::env()?;
    let (user, email) = srv::owner().await?;
    let p: Value = srv::mp(&e, reqwest::Method::POST, "/v1/payments", Some(json!({
        "transaction_amount": e.plan, "description": "FixioOS Pro — 30 dias", "payment_method_id": "pix",
        "external_reference": format!("{}{user}", srv::PIX_REF),
        "notification_url": format!("{}/api/mpWebhook", e.site),
        "date_of_expiration": epoch_to_iso(now_epoch() + 30 * 60).replace('Z', ".000-00:00"),
        "payer": { "email": email },
    })), Some(format!("pix-{user}-{}", uuid::Uuid::new_v4().simple()))).await?;
    let tx = &p["point_of_interaction"]["transaction_data"];
    Ok(Pix {
        payment_id: p["id"].to_string(),
        qr_code: tx["qr_code"].as_str().unwrap_or_default().into(),
        qr_code_base64: tx["qr_code_base64"].as_str().unwrap_or_default().into(),
        amount: p["transaction_amount"].as_f64().unwrap_or(e.plan),
    })
}

/// Consulta o Pix (caso o webhook atrase).
#[server]
pub async fn check_pix(payment_id: String) -> Result<String, ServerFnError> {
    use crate::api::sb::fail;
    if payment_id.is_empty() || !payment_id.chars().all(|c| c.is_ascii_digit()) {
        return Err(fail("Pagamento inválido."));
    }
    let e = srv::env()?;
    let (user, _) = srv::owner().await?;
    let p: serde_json::Value = srv::mp(&e, reqwest::Method::GET, &format!("/v1/payments/{payment_id}"), None, None).await?;
    if p["external_reference"].as_str() != Some(&format!("{}{user}", srv::PIX_REF)) {
        return Err(fail("Pagamento não encontrado."));
    }
    srv::apply_pix(&e, &p).await?;
    Ok(p["status"].as_str().unwrap_or_default().into())
}

#[server]
pub async fn cancel_card() -> Result<(), ServerFnError> {
    use crate::api::sb::fail;
    let e = srv::env()?;
    let (user, _) = srv::owner().await?;
    let sub = srv::get_sub(&user).await?;
    let pre = sub.as_ref().and_then(|s| s.mp_preapproval_id.clone()).ok_or_else(|| fail("Nenhuma assinatura no cartão para cancelar."))?;
    let _: serde_json::Value = srv::mp(&e, reqwest::Method::PUT, &format!("/preapproval/{}", crate::public::url_encode(&pre)), Some(serde_json::json!({ "status": "cancelled" })), None).await?;
    // Mantém o acesso até o fim do período já pago
    if !sub.is_some_and(|s| s.status == "courtesy") {
        srv::save_sub(&user, serde_json::json!({ "status": "canceled" })).await?;
    }
    Ok(())
}

/// POST /api/mpWebhook (rota axum registrada em main).
#[cfg(feature = "server")]
pub async fn webhook(
    dioxus::server::axum::extract::Query(q): dioxus::server::axum::extract::Query<std::collections::HashMap<String, String>>,
    headers: dioxus::server::axum::http::HeaderMap,
    body: String,
) -> dioxus::server::axum::http::StatusCode {
    use dioxus::server::axum::http::StatusCode;
    use serde_json::Value;
    let Ok(e) = srv::env() else { return StatusCode::SERVICE_UNAVAILABLE };
    let b: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let kind = q.get("type").or(q.get("topic")).cloned().or(b["type"].as_str().map(str::to_string)).or(b["topic"].as_str().map(str::to_string)).unwrap_or_default();
    let id = q.get("data.id").or(q.get("id")).cloned()
        .or(match &b["data"]["id"] { Value::String(s) => Some(s.clone()), Value::Number(n) => Some(n.to_string()), _ => None })
        .unwrap_or_default();
    if kind.is_empty() || id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return StatusCode::OK;
    }
    let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok());
    if let Ok(secret) = std::env::var("MP_WEBHOOK_SECRET").map(|s| s.trim().to_string()) {
        if !secret.is_empty() && !verify_signature(&secret, h("x-signature").unwrap_or_default(), h("x-request-id"), &id) {
            return StatusCode::UNAUTHORIZED;
        }
    }
    let r: Result<(), ServerFnError> = async {
        match kind.as_str() {
            "payment" => {
                let p: Value = srv::mp(&e, reqwest::Method::GET, &format!("/v1/payments/{id}"), None, None).await?;
                if p["external_reference"].as_str().unwrap_or_default().starts_with(srv::PIX_REF) {
                    srv::apply_pix(&e, &p).await
                } else {
                    // cobrança mensal do cartão: re-sincroniza a assinatura recorrente
                    let pre = match p["metadata"]["preapproval_id"].as_str() {
                        Some(x) => Some(x.to_string()),
                        None => match p["external_reference"].as_str().filter(|u| crate::api::sb::is_uuid(u)) {
                            Some(u) => srv::get_sub(u).await?.and_then(|s| s.mp_preapproval_id),
                            None => None,
                        },
                    };
                    match pre {
                        Some(pre) => srv::sync_preapproval(&e, &pre, "payment", &p["id"].to_string(), p["status"].as_str(), p["transaction_amount"].as_f64(), Some(&p)).await,
                        None => Ok(()),
                    }
                }
            }
            "subscription_preapproval" | "preapproval" => srv::sync_preapproval(&e, &id, "preapproval", &id, None, None, None).await,
            "subscription_authorized_payment" => {
                let ap: Value = srv::mp(&e, reqwest::Method::GET, &format!("/authorized_payments/{id}"), None, None).await?;
                let pre = ap["preapproval_id"].as_str().unwrap_or_default().to_string();
                srv::sync_preapproval(&e, &pre, "authorized_payment", &ap["id"].to_string(), ap["status"].as_str(), ap["transaction_amount"].as_f64(), Some(&ap)).await
            }
            _ => Ok(()),
        }
    }
    .await;
    // 500 faz o Mercado Pago reenviar mais tarde
    if r.is_ok() { StatusCode::OK } else { StatusCode::INTERNAL_SERVER_ERROR }
}

pub fn status_label(s: &str) -> &'static str {
    match s {
        "trialing" => "Período de teste",
        "active" => "Ativa",
        "past_due" => "Pagamento pendente",
        "canceled" => "Cancelada",
        "courtesy" => "Cortesia",
        _ => "Sem assinatura",
    }
}

/// Aviso no topo quando o acesso está acabando ou acabou.
#[component]
pub fn BillingBanner() -> Element {
    let state = use_resource(billing_state);
    let Some(Ok(s)) = &*state.read() else { return rsx! {} };
    let msg = match (s.access.has_access, s.access.days_left) {
        (false, _) => "Sua assinatura venceu: o sistema está só para consulta.".to_string(),
        (true, _) if s.access.in_grace => "Assinatura vencida: você está nos dias de carência.".to_string(),
        (true, Some(d)) if d <= 3 && s.sub.as_ref().is_some_and(|x| x.status != "courtesy") => format!("Sua assinatura vence em {d} dia(s)."),
        _ => return rsx! {},
    };
    rsx! {
        div { class: "banner no-print", role: "status", "{msg} " Link { to: crate::Route::BillingPage {}, "Renovar" } }
    }
}

#[component]
pub fn BillingPage() -> Element {
    let mut state = use_resource(billing_state);
    let mut pix = use_signal(|| None::<Pix>);
    let mut email = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut info = use_signal(|| None::<String>);
    let card = move |_| async move {
        match subscribe_card(email()).await {
            Ok(url) => { document::eval(&format!("window.location.href = {};", serde_json::to_string(&url).unwrap_or_default())); }
            Err(e) => error.set(Some(e.to_string())),
        }
    };
    let make_pix = move |_| async move {
        match create_pix().await {
            Ok(p) => pix.set(Some(p)),
            Err(e) => error.set(Some(e.to_string())),
        }
    };
    let check = move |_| async move {
        let Some(p) = pix() else { return };
        match check_pix(p.payment_id).await {
            Ok(s) if s == "approved" => { info.set(Some("Pagamento confirmado. Obrigado!".into())); pix.set(None); state.restart(); }
            Ok(_) => info.set(Some("Ainda não recebemos o pagamento. Pode levar alguns segundos.".into())),
            Err(e) => error.set(Some(e.to_string())),
        }
    };
    let cancel = move |_| async move {
        match cancel_card().await {
            Ok(()) => state.restart(),
            Err(e) => error.set(Some(e.to_string())),
        }
    };
    rsx! {
        main { class: "page narrow",
            h1 { "Assinatura" }
            match &*state.read() {
                None => rsx! { p { "Carregando…" } },
                Some(Err(e)) => rsx! { p { class: "error", "{e}" } },
                Some(Ok(s)) => {
                    let sub = s.sub.clone().unwrap_or_default();
                    let until = if sub.status == "trialing" { sub.trial_ends_at.clone() } else { sub.current_period_end.clone() };
                    rsx! {
                        section { class: "card",
                            div { class: "os-head", strong { "FixioOS Pro" } span { class: "badge", "{status_label(&sub.status)}" } }
                            if s.plan > 0.0 { p { class: "price", "{brl(s.plan)} por mês" } }
                            if let Some(u) = until { p { "Acesso até {crate::models::date_br(&u)}" } }
                            if let Some(m) = &sub.payment_method { p { class: "muted", "Forma de pagamento: " if m == "card" { "cartão" } else { "Pix" } } }
                        }
                        if sub.status != "courtesy" {
                            section { class: "card form",
                                h2 { "Pagar com Pix (30 dias)" }
                                if let Some(p) = pix() {
                                    if !p.qr_code_base64.is_empty() { img { class: "qr", src: "data:image/png;base64,{p.qr_code_base64}", alt: "QR code do Pix" } }
                                    label { "Pix copia e cola" textarea { readonly: true, rows: 3, value: "{p.qr_code}" } }
                                    p { "Valor: {brl(p.amount)} · válido por 30 minutos" }
                                    button { onclick: check, "Já paguei" }
                                } else {
                                    button { onclick: make_pix, "Gerar Pix" }
                                }
                                h2 { "Cartão de crédito (renova todo mês)" }
                                if sub.status == "active" && sub.payment_method.as_deref() == Some("card") {
                                    button { class: "secondary", onclick: cancel, "Cancelar renovação automática" }
                                } else {
                                    Field { label: "E-mail da sua conta Mercado Pago", kind: "email", value: email(), on_input: move |v| email.set(v) }
                                    button { onclick: card, "Assinar com cartão" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(m) = info() { p { class: "ok", role: "status", "{m}" } }
            ErrorMsg { error: error() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(status: &str, end: Option<&str>) -> Subscription {
        Subscription { status: status.into(), current_period_end: end.map(Into::into), trial_ends_at: end.map(Into::into), ..Default::default() }
    }

    #[test]
    fn acesso() {
        let now = iso_to_epoch("2026-01-10T00:00:00Z").unwrap();
        assert!(access(Some(&sub("active", Some("2026-01-12T00:00:00Z"))), now).has_access);
        let a = access(Some(&sub("active", Some("2026-01-09T00:00:00Z"))), now);
        assert!(a.has_access && a.in_grace);
        assert!(!access(Some(&sub("active", Some("2026-01-06T00:00:00Z"))), now).has_access);
        assert!(!access(Some(&sub("trialing", Some("2026-01-09T00:00:00Z"))), now).has_access);
        assert!(access(Some(&sub("courtesy", None)), now).has_access);
        assert!(!access(None, now).has_access);
    }

    #[test]
    fn pix_e_cartao() {
        let now = iso_to_epoch("2026-01-10T00:00:00Z").unwrap();
        let s = sub("active", Some("2026-01-20T00:00:00Z"));
        assert_eq!(epoch_to_iso(extend_after_pix(Some(&s), now)), "2026-02-19T00:00:00Z");
        assert_eq!(epoch_to_iso(extend_after_pix(None, now)), "2026-02-09T00:00:00Z");
        let pre = Preapproval { id: "b".into(), status: "cancelled".into(), ..Default::default() };
        let mut cur = sub("active", None);
        cur.mp_preapproval_id = Some("a".into());
        assert!(patch_from_preapproval(Some(&cur), &pre).is_none());
        let ok = Preapproval { id: "a".into(), status: "authorized".into(), next_payment_date: Some("2026-02-10T00:00:00.000-04:00".into()), ..Default::default() };
        assert_eq!(patch_from_preapproval(Some(&cur), &ok).unwrap()["current_period_end"], "2026-02-10T04:00:00Z");
        assert!(patch_from_preapproval(Some(&sub("courtesy", None)), &ok).is_none());
    }

    #[cfg(feature = "server")]
    #[test]
    fn assinatura_webhook() {
        use hmac::{Hmac, Mac};
        let mut mac = Hmac::<sha2::Sha256>::new_from_slice(b"segredo").unwrap();
        mac.update(b"id:123;request-id:abc;ts:99;");
        let hex: String = mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect();
        assert!(verify_signature("segredo", &format!("ts=99,v1={hex}"), Some("abc"), "123"));
        assert!(!verify_signature("outro", &format!("ts=99,v1={hex}"), Some("abc"), "123"));
        assert!(!verify_signature("segredo", "ts=99", Some("abc"), "123"));
    }
}
