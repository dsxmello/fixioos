//! Notificações push (Web Push com VAPID) e a rotina de avisos a cada 30 minutos:
//! gera os avisos automáticos no banco, envia os que vencem e faz a limpeza diária.
//! Sem chaves VAPID os avisos continuam no app, só não vão por push.
use dioxus::prelude::*;

/// Service worker servido em /sw.js (escopo da raiz, para abrir qualquer tela ao tocar).
pub const SERVICE_WORKER: &str = r#"
self.addEventListener('push', (event) => {
  let data = {};
  try { data = event.data ? event.data.json() : {}; } catch (e) { data = { body: event.data.text() }; }
  event.waitUntil(self.registration.showNotification(data.title || 'FixioOS', {
    body: data.body || '', data: data.data || {}, tag: data.tag || 'fixioos', requireInteraction: true,
  }));
});
self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  const path = (event.notification.data && event.notification.data.url) || '/';
  const url = new URL(path, self.location.origin);
  if (url.origin !== self.location.origin) return; // só abre telas do próprio app
  event.waitUntil(clients.matchAll({ type: 'window', includeUncontrolled: true }).then((list) => {
    for (const c of list) { if (c.url === url.href && 'focus' in c) return c.focus(); }
    return clients.openWindow(url.href);
  }));
});
"#;

const LABELS: [(&str, &str); 8] = [
    ("os_ready_not_picked", "aparelho(s) pronto(s) para retirada"),
    ("os_stalled", "OS parada(s)"),
    ("part_late", "peça(s) atrasada(s)"),
    ("quote_no_reply", "orçamento(s) sem resposta"),
    ("cash_open_yesterday", "caixa(s) ainda aberto(s)"),
    ("warranty_ending", "garantia(s) vencendo"),
    ("manual", "lembrete(s)"),
    ("custom", "lembrete(s)"),
];

/// Horário silencioso (padrão 20h–8h), na hora local da loja.
pub fn is_quiet(hour: i64, start: Option<i64>, end: Option<i64>) -> bool {
    let (s, e) = (start.unwrap_or(20), end.unwrap_or(8));
    if s > e { hour >= s || hour < e } else { hour >= s && hour < e }
}

/// Vários avisos viram uma notificação só: "3 avisos para você".
pub fn summarize(items: &[(String, String, Option<String>)]) -> (String, String) {
    if let [(_, title, body)] = items {
        return (title.clone(), body.clone().unwrap_or_else(|| "Toque para ver os detalhes.".into()));
    }
    let mut counts: Vec<(String, usize)> = vec![];
    for (kind, _, _) in items {
        match counts.iter_mut().find(|(k, _)| k == kind) {
            Some(c) => c.1 += 1,
            None => counts.push((kind.clone(), 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1));
    let parts: Vec<String> = counts.iter().take(3).map(|(k, n)| {
        format!("{n} {}", LABELS.iter().find(|(l, _)| l == k).map_or("aviso(s)", |(_, v)| v))
    }).collect();
    (format!("{} avisos para você", items.len()), format!("{}{}", parts.join(", "), if counts.len() > 3 { " e mais." } else { "." }))
}

#[cfg(feature = "server")]
pub mod srv {
    use crate::api::sb::*;
    use dioxus::prelude::ServerFnError;
    use reqwest::Method;
    use serde_json::{Value, json};
    use web_push::{ContentEncoding, SubscriptionInfo, VapidSignatureBuilder, WebPushMessageBuilder};

    fn vapid() -> Option<(String, String)> {
        let private = std::env::var("VAPID_PRIVATE_KEY").ok().filter(|k| !k.is_empty())?;
        let subject = std::env::var("VAPID_SUBJECT").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "mailto:admin@localhost".into());
        Some((private, subject))
    }

    /// Envia para todas as inscrições do usuário; apaga as que o navegador já descartou.
    pub async fn send_to_user(user: &str, title: &str, body: &str, url: &str) -> Result<usize, ServerFnError> {
        let Some((private, subject)) = vapid() else { return Ok(0) };
        let subs: Vec<Value> = json(admin_req(Method::GET, "/rest/v1/push_subscriptions")?.query(&[
            ("select", "endpoint,subscription".to_string()),
            ("user_id", format!("eq.{user}")),
        ]))
        .await?;
        let payload = json!({ "title": format!("FixioOS · {title}"), "body": body, "data": { "url": url } }).to_string();
        let mut sent = 0;
        for row in subs {
            let s = &row["subscription"];
            let (Some(endpoint), Some(p256dh), Some(auth)) = (s["endpoint"].as_str(), s["keys"]["p256dh"].as_str(), s["keys"]["auth"].as_str()) else { continue };
            if !endpoint.starts_with("https://") {
                continue;
            }
            let info = SubscriptionInfo::new(endpoint, p256dh, auth);
            let msg = (|| {
                let mut sig = VapidSignatureBuilder::from_base64(&private, &info).ok()?;
                sig.add_claim("sub", subject.as_str());
                let mut b = WebPushMessageBuilder::new(&info);
                b.set_payload(ContentEncoding::Aes128Gcm, payload.as_bytes());
                b.set_vapid_signature(sig.build().ok()?);
                b.build().ok()
            })();
            let Some(msg) = msg else { continue };
            let req = web_push::request_builder::build_request::<Vec<u8>>(msg);
            let mut rb = HTTP.post(endpoint);
            for (k, v) in req.headers() {
                rb = rb.header(k.as_str(), v.as_bytes());
            }
            match rb.body(req.into_body()).send().await {
                Ok(r) if r.status().is_success() => sent += 1,
                Ok(r) if matches!(r.status().as_u16(), 404 | 410) => {
                    let _ = admin_req(Method::DELETE, "/rest/v1/push_subscriptions")?.query(&[("endpoint", format!("eq.{endpoint}"))]).send().await;
                }
                _ => {}
            }
        }
        Ok(sent)
    }

    async fn rpc(name: &str, body: Value) -> Result<Value, ServerFnError> {
        json(admin_req(Method::POST, &format!("/rest/v1/rpc/{name}"))?.json(&body)).await
    }

    /// Um ciclo da rotina de avisos (igual ao remindersCron do app TS).
    pub async fn run_cycle() -> Result<(), ServerFnError> {
        rpc("generate_reminders", json!({})).await?;
        let now = crate::ui::utc_iso_in(0);
        let utc_hour: i64 = now[11..13].parse().unwrap_or(0);
        if utc_hour == 3 && now[14..16].parse::<i64>().unwrap_or(0) < 30 {
            let _ = rpc("purge_old_reminders", json!({})).await;
            let _ = rpc("purge_old_app_errors", json!({})).await;
        }
        if vapid().is_none() {
            return Ok(());
        }
        let rows: Vec<Value> = serde_json::from_value(rpc("get_reminders_for_push", json!({})).await?).unwrap_or_default();
        if rows.is_empty() {
            return Ok(());
        }
        let stores: Vec<Value> = json(admin_req(Method::GET, "/rest/v1/stores")?.query(&[("select", "owner_id,config")])).await.unwrap_or_default();
        let local_hour = (utc_hour + 21) % 24; // America/Sao_Paulo (UTC-3, sem horário de verão)
        let mut per_user: Vec<(String, Vec<&Value>)> = vec![];
        for r in &rows {
            let user = r["user_id"].as_str().unwrap_or_default().to_string();
            let cfg = stores.iter().find(|s| s["owner_id"].as_str() == Some(&user)).map(|s| &s["config"]["alerts"]).cloned().unwrap_or(Value::Null);
            let kind = r["kind"].as_str().unwrap_or_default();
            // Tipo desligado: não envia nem marca (volta se religar)
            if cfg["push_disabled_kinds"].as_array().is_some_and(|a| a.iter().any(|k| k == kind)) {
                continue;
            }
            if r["severity"] != "urgent" && super::is_quiet(local_hour, cfg["quiet_hours_start"].as_i64(), cfg["quiet_hours_end"].as_i64()) {
                continue;
            }
            match per_user.iter_mut().find(|(u, _)| *u == user) {
                Some((_, v)) => v.push(r),
                None => per_user.push((user, vec![r])),
            }
        }
        let mut done: Vec<String> = vec![];
        for (user, items) in per_user {
            let list: Vec<(String, String, Option<String>)> = items.iter().map(|r| (
                r["kind"].as_str().unwrap_or_default().into(), r["title"].as_str().unwrap_or_default().into(), r["body"].as_str().map(Into::into),
            )).collect();
            let (title, body) = super::summarize(&list);
            let url = items[0]["os_id"].as_str().map_or("/avisos".to_string(), |id| format!("/os/{id}"));
            // Sem inscrição também marca, para a fila não crescer sem fim
            let _ = send_to_user(&user, &title, &body, &url).await;
            done.extend(items.iter().filter_map(|r| r["id"].as_str().map(str::to_string)));
        }
        if !done.is_empty() {
            rpc("mark_reminders_pushed", json!({ "p_ids": done })).await?;
        }
        Ok(())
    }

    /// Roda a rotina a cada 30 minutos enquanto o servidor estiver no ar.
    pub fn start() {
        // O servidor pode recriar o router (hot reload): a rotina sobe uma vez só.
        static STARTED: std::sync::Once = std::sync::Once::new();
        STARTED.call_once(start_once);
    }

    fn start_once() {
        if std::env::var("SUPABASE_SERVICE_ROLE_KEY").map_or(true, |k| k.is_empty()) {
            eprintln!("Rotina de avisos desativada: configure SUPABASE_SERVICE_ROLE_KEY.");
            return;
        }
        tokio::spawn(async {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(30 * 60));
            loop {
                tick.tick().await;
                if let Err(e) = run_cycle().await {
                    eprintln!("Rotina de avisos falhou: {e}");
                }
            }
        });
    }
}

#[server]
pub async fn vapid_public_key() -> Result<String, ServerFnError> {
    Ok(std::env::var("VAPID_PUBLIC_KEY").unwrap_or_default())
}

#[server]
pub async fn save_push_subscription(endpoint: String, p256dh: String, auth: String) -> Result<(), ServerFnError> {
    use crate::api::{db::Db, sb::*};
    if !endpoint.starts_with("https://") || endpoint.len() > 1000 || p256dh.len() > 200 || auth.len() > 100 || p256dh.is_empty() || auth.is_empty() {
        return Err(fail("Inscrição inválida."));
    }
    let db = Db::new().await?;
    let tenant = db.tenant().await?;
    send(req(reqwest::Method::POST, "/rest/v1/push_subscriptions?on_conflict=endpoint", Some(&db.token))?
        .header("Prefer", "resolution=merge-duplicates,return=minimal")
        .json(&serde_json::json!({ "user_id": tenant, "endpoint": endpoint, "subscription": { "endpoint": endpoint, "keys": { "p256dh": p256dh, "auth": auth } } })))
    .await?;
    Ok(())
}

const SUBSCRIBE_JS: &str = r#"
const key = await dioxus.recv();
if (!('serviceWorker' in navigator) || !('PushManager' in window)) return { error: 'Este navegador não suporta notificações.' };
if (await Notification.requestPermission() !== 'granted') return { error: 'Permissão de notificação negada.' };
const reg = await navigator.serviceWorker.register('/sw.js');
await navigator.serviceWorker.ready;
const raw = atob(key.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat((4 - key.length % 4) % 4));
const appKey = Uint8Array.from(raw, c => c.charCodeAt(0));
const old = await reg.pushManager.getSubscription();
if (old) await old.unsubscribe();
const sub = (await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: appKey })).toJSON();
return { endpoint: sub.endpoint, p256dh: sub.keys.p256dh, auth: sub.keys.auth };
"#;

/// Botão para receber os avisos neste aparelho.
#[component]
pub fn PushToggle() -> Element {
    let key = use_resource(vapid_public_key);
    let mut msg = use_signal(|| None::<Result<String, String>>);
    let Some(Ok(k)) = key.read().clone() else { return rsx! {} };
    if k.is_empty() {
        return rsx! {};
    }
    let enable = move |_| {
        let k = k.clone();
        async move {
            let ev = document::eval(SUBSCRIBE_JS);
            let _ = ev.send(k);
            let v = ev.await.unwrap_or_default();
            if let Some(e) = v["error"].as_str() {
                msg.set(Some(Err(e.into())));
                return;
            }
            let s = |f: &str| v[f].as_str().unwrap_or_default().to_string();
            msg.set(Some(match save_push_subscription(s("endpoint"), s("p256dh"), s("auth")).await {
                Ok(()) => Ok("Notificações ativadas neste aparelho.".into()),
                Err(e) => Err(crate::ui::clean_err(&e)),
            }));
        }
    };
    rsx! {
        button { class: "secondary", onclick: enable, "Receber avisos neste aparelho" }
        match msg() {
            Some(Ok(m)) => rsx! { p { class: "ok", role: "status", "{m}" } },
            Some(Err(m)) => rsx! { p { class: "error", role: "alert", "{m}" } },
            None => rsx! {},
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silencio_e_resumo() {
        assert!(is_quiet(22, None, None) && is_quiet(3, None, None) && !is_quiet(12, None, None));
        assert!(is_quiet(13, Some(12), Some(14)) && !is_quiet(15, Some(12), Some(14)));
        let one = vec![("manual".to_string(), "Ligar".to_string(), None)];
        assert_eq!(summarize(&one).0, "Ligar");
        let many = vec![
            ("os_stalled".to_string(), "a".to_string(), None),
            ("os_stalled".to_string(), "b".to_string(), None),
            ("part_late".to_string(), "c".to_string(), None),
        ];
        assert_eq!(summarize(&many), ("3 avisos para você".into(), "2 OS parada(s), 1 peça(s) atrasada(s).".into()));
    }
}
