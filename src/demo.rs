//! Modo demonstração: cada visitante ganha uma loja de exemplo só em memória, sem Supabase.
//! `sb::req` aponta as chamadas de uma sessão demo para `HOST` e `sb::send` responde aqui,
//! imitando o PostgREST no que o app usa. O resto do app não sabe que é demo.
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const HOST: &str = "demo.invalid";
pub const BLOCKED: &str = "Indisponível no modo demonstração.";
/// RPCs sem login (páginas do cliente) que, no navegador do demo, leem a loja de exemplo.
pub const PUBLIC_RPCS: [&str; 11] = ["get_os_by_token", "get_public_store_by_owner", "approve_os", "update_os_photos_by_token",
    "get_public_store", "get_public_services", "get_public_product", "submit_store_request",
    "get_contract_by_token", "submit_contract_form_by_token", "sign_contract_by_token"];
const TTL: Duration = Duration::from_secs(2 * 60 * 60);
// Teto de memória: cada sessão guarda só algumas dezenas de linhas.
const MAX_SESSIONS: usize = 300;

type Tables = HashMap<String, Vec<Value>>;

struct Session {
    used: Instant,
    tables: Tables,
}

static SESSIONS: LazyLock<Mutex<HashMap<String, Session>>> = LazyLock::new(Default::default);

/// Id da sessão demo dentro do token do cookie ("demo.<uuid>"). Também é o id da loja.
pub fn sid(token: &str) -> Option<&str> {
    token.strip_prefix("demo.").filter(|s| crate::api::sb::is_uuid(s))
}

/// Cria uma loja de exemplo e devolve o token da sessão.
pub fn create() -> Option<String> {
    let mut all = SESSIONS.lock().ok()?;
    all.retain(|_, s| s.used.elapsed() < TTL);
    if all.len() >= MAX_SESSIONS {
        return None;
    }
    let id = uuid::Uuid::new_v4().to_string();
    all.insert(id.clone(), Session { used: Instant::now(), tables: seed(&id) });
    Some(format!("demo.{id}"))
}

pub fn alive(sid: &str) -> bool {
    SESSIONS.lock().is_ok_and(|all| all.get(sid).is_some_and(|s| s.used.elapsed() < TTL))
}

/// Responde uma requisição de sessão demo: (status, corpo JSON).
pub fn handle(method: &str, url: &reqwest::Url, headers: &reqwest::header::HeaderMap, body: &[u8]) -> (u16, String) {
    let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let sid = h("x-demo");
    let Ok(mut all) = SESSIONS.lock() else { return err(500, "lock") };
    let Some(sess) = all.get_mut(&sid).filter(|s| s.used.elapsed() < TTL) else {
        return (401, json!({ "message": "JWT expired" }).to_string());
    };
    sess.used = Instant::now();
    let path = url.path();
    let q: Vec<(String, String)> = url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let out = if let Some(name) = path.strip_prefix("/rest/v1/rpc/") {
        rpc(&mut sess.tables, &sid, name, &body)
    } else if let Some(table) = path.strip_prefix("/rest/v1/") {
        rest(&mut sess.tables, method, table, &q, &body, &h("prefer"), h("accept").contains("pgrst.object"))
    } else if path == "/auth/v1/user" && method == "GET" {
        Ok((200, json!({ "id": sid, "email": "demo@fixioos.app", "user_metadata": { "display_name": "Visitante" } })))
    } else if path == "/auth/v1/logout" {
        all.remove(&sid);
        Ok((204, Value::Null))
    } else {
        Err(BLOCKED.to_string())
    };
    match out {
        Ok((status, v)) => (status, if v.is_null() && status == 204 { String::new() } else { v.to_string() }),
        Err(msg) => {
            eprintln!("demo {method} {path}: {msg}");
            // P0001: o app mostra a mensagem como está (ver sb::error_message)
            (400, json!({ "code": "P0001", "message": msg }).to_string())
        }
    }
}

fn err(status: u16, msg: &str) -> (u16, String) {
    (status, json!({ "message": msg }).to_string())
}

// ---------- PostgREST ----------

const RESERVED: [&str; 6] = ["select", "order", "limit", "offset", "on_conflict", "columns"];

fn rest(t: &mut Tables, method: &str, table: &str, q: &[(String, String)], body: &Value, prefer: &str, single: bool) -> Result<(u16, Value), String> {
    let param = |k: &str| q.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    // `tabela.order` etc. valem para a tabela aninhada no select, não para esta
    let filters: Vec<&(String, String)> = q.iter().filter(|(k, _)| !RESERVED.contains(&k.as_str()) && !k.contains('.')).collect();
    let nested: HashMap<&str, &str> = q.iter().filter_map(|(k, v)| k.strip_suffix(".order").map(|rel| (rel, v.as_str()))).collect();
    let select = param("select").unwrap_or("*");
    let wants_rows = prefer.contains("return=representation") || param("select").is_some();
    match method {
        "GET" => {
            let mut rows: Vec<Value> = source(t, table).into_iter().filter(|r| filters.iter().all(|(k, v)| filter(r, k, v))).collect();
            if let Some(o) = param("order") {
                sort(&mut rows, o);
            }
            let off = param("offset").and_then(|v| v.parse().ok()).unwrap_or(0);
            let lim = param("limit").and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
            let rows: Vec<Value> = rows.into_iter().skip(off).take(lim).map(|r| project(t, table, &r, select, &nested)).collect();
            if single {
                return match rows.len() {
                    1 => Ok((200, rows.into_iter().next().unwrap_or_default())),
                    n => Err(format!("esperava 1 linha em {table}, veio {n}")),
                };
            }
            Ok((200, Value::Array(rows)))
        }
        "POST" => {
            let list = match body {
                Value::Array(a) => a.clone(),
                Value::Object(_) => vec![body.clone()],
                _ => return Err("corpo inválido".into()),
            };
            let upsert = prefer.contains("merge-duplicates");
            let keys: Vec<&str> = param("on_conflict").map(|c| c.split(',').collect()).unwrap_or_else(|| vec!["id"]);
            let mut out = vec![];
            for mut row in list {
                let rows = t.entry(table.to_string()).or_default();
                let found = upsert.then(|| rows.iter_mut().find(|r| keys.iter().all(|k| r.get(*k).is_some() && r.get(*k) == row.get(*k)))).flatten();
                if let Some(existing) = found {
                    merge(existing, &row);
                    out.push(existing.clone());
                } else {
                    defaults(t, table, &mut row);
                    t.entry(table.to_string()).or_default().push(row.clone());
                    out.push(row);
                }
            }
            if wants_rows {
                let rows: Vec<Value> = out.iter().map(|r| project(t, table, r, select, &nested)).collect();
                return Ok((201, if single { rows.into_iter().next().unwrap_or_default() } else { Value::Array(rows) }));
            }
            Ok((201, Value::Null))
        }
        "PATCH" => {
            let mut out = vec![];
            for r in t.entry(table.to_string()).or_default().iter_mut().filter(|r| filters.iter().all(|(k, v)| filter(r, k, v))) {
                merge(r, body);
                if r.get("updated_at").is_some() {
                    r["updated_at"] = json!(now());
                }
                out.push(r.clone());
            }
            Ok(if wants_rows { (200, Value::Array(out)) } else { (204, Value::Null) })
        }
        "DELETE" => {
            if filters.is_empty() {
                return Err("DELETE sem filtro".into());
            }
            t.entry(table.to_string()).or_default().retain(|r| !filters.iter().all(|(k, v)| filter(r, k, v)));
            Ok((204, Value::Null))
        }
        _ => Err(format!("método {method}")),
    }
}

/// Linhas da tabela, ou da view montada na hora.
fn source(t: &Tables, table: &str) -> Vec<Value> {
    let rows = |n: &str| t.get(n).cloned().unwrap_or_default();
    if table != "part_orders_list" {
        return rows(table);
    }
    let (os, sup, items) = (rows("service_orders"), rows("suppliers"), rows("service_order_items"));
    let by_id = |list: &[Value], id: &Value| list.iter().find(|r| !id.is_null() && r.get("id") == Some(id)).cloned();
    rows("part_orders")
        .into_iter()
        .map(|mut p| {
            let o = by_id(&os, &p["os_id"]).unwrap_or_default();
            let s = by_id(&sup, &p["supplier_id"]).unwrap_or_default();
            let total = p["quantity"].as_f64().unwrap_or(1.0) * p["unit_cost"].as_f64().unwrap_or(0.0);
            let desc = p["description"].as_str().unwrap_or("").trim().to_lowercase();
            let on_item = items.iter().any(|i| {
                i.get("os_id") == p.get("os_id") && i["on_order"] == json!(true) && i["name"].as_str().unwrap_or("").trim().to_lowercase() == desc
            });
            let relevant = p["os_id"].is_null() || p["status"] != json!("requested") || (o["status"] != json!("Reprovado") && (p["from_item"] != json!(true) || on_item));
            for (k, v) in [
                ("total_cost", json!((total * 100.0).round() / 100.0)),
                ("os_number", o["os_number"].clone()),
                ("client_name", o["client_name"].clone()),
                ("device_model", o["device_model"].clone()),
                ("os_status", o["status"].clone()),
                ("supplier_name", s["name"].clone()),
                ("supplier_phone", s["phone"].clone()),
                ("is_relevant", json!(relevant)),
            ] {
                p[k] = v;
            }
            p
        })
        .collect()
}

fn merge(row: &mut Value, patch: &Value) {
    if let (Some(r), Some(p)) = (row.as_object_mut(), patch.as_object()) {
        for (k, v) in p {
            r.insert(k.clone(), v.clone());
        }
    }
}

/// Valores padrão e gatilhos do banco que o app espera.
fn defaults(t: &Tables, table: &str, row: &mut Value) {
    let Some(r) = row.as_object_mut() else { return };
    let mut set = |k: &str, v: Value| {
        r.entry(k.to_string()).or_insert(v);
    };
    set("id", json!(uuid::Uuid::new_v4().to_string()));
    set("created_at", json!(now()));
    match table {
        "service_orders" => {
            let next = t.get(table).map_or(0, |rows| rows.iter().filter_map(|o| o["os_number"].as_i64()).max().unwrap_or(0)) + 1;
            set("os_number", json!(next));
            set("status", json!("Pendente"));
            set("photos", json!([]));
            set("checklist", json!({}));
            set("updated_at", json!(now()));
        }
        "cash_flows" => {
            set("status", json!("OPEN"));
            set("date", json!(now()));
        }
        "reminders" => {
            set("status", json!("pending"));
            set("severity", json!("info"));
        }
        "showcase_items" => {
            set("status", json!("active"));
            set("images", json!([]));
        }
        "calendar_events" => set("type", json!("other")),
        "suppliers" => set("type", json!("SUPPLIER")),
        "products" => {
            set("photos", json!([]));
            set("destination", json!("sale"));
            set("for_sale_pdv", json!(true));
        }
        "service_order_history" => set("type", json!("info")),
        "activities" => {
            set("read", json!(false));
            set("metadata", json!({}));
            set("date", json!(now()));
        }
        "transactions" => set("date", json!(now())),
        "part_orders" => {
            set("status", json!("requested"));
            set("quantity", json!(1));
            set("unit_cost", json!(0));
            set("from_item", json!(false));
        }
        "service_templates" => {
            set("variations", json!([]));
            set("location_type", json!("shop"));
        }
        "contracts" => set("status", json!("pending_signature")),
        _ => {}
    }
}

/// Texto do valor para comparar com o filtro.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Tira as aspas que o app põe em valores com vírgula/parênteses.
fn unquote(v: &str) -> String {
    match v.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
        Some(inner) => inner.replace("\\\"", "\"").replace("\\\\", "\\"),
        None => v.to_string(),
    }
}

/// Divide por vírgula fora de parênteses e aspas.
fn split_top(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth, mut quoted, mut esc) = (vec![], String::new(), 0, false, false);
    for c in s.chars() {
        match c {
            _ if esc => esc = false,
            '\\' if quoted => esc = true,
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Filtro PostgREST de uma coluna (`eq.x`, `not.is.null`, `or=(...)`).
fn filter(row: &Value, key: &str, expr: &str) -> bool {
    if key == "or" || key == "and" {
        let inner = expr.trim().trim_start_matches('(').trim_end_matches(')');
        let parts = split_top(inner);
        let test = |p: &String| p.split_once('.').is_some_and(|(col, e)| filter(row, col, e));
        return if key == "or" { parts.iter().any(test) } else { parts.iter().all(test) };
    }
    if let Some(rest) = expr.strip_prefix("not.") {
        return !filter(row, key, rest);
    }
    let Some((op, raw)) = expr.split_once('.') else { return false };
    let val = unquote(raw);
    let field = row.get(key).unwrap_or(&Value::Null);
    match op {
        "is" => match val.as_str() {
            "null" => field.is_null(),
            "true" => field == &json!(true),
            "false" => field == &json!(false),
            _ => false,
        },
        _ if field.is_null() => false,
        "eq" => same(field, &val),
        "neq" => !same(field, &val),
        "gt" => cmp(field, &val) == Some(Ordering::Greater),
        "gte" => matches!(cmp(field, &val), Some(Ordering::Greater | Ordering::Equal)),
        "lt" => cmp(field, &val) == Some(Ordering::Less),
        "lte" => matches!(cmp(field, &val), Some(Ordering::Less | Ordering::Equal)),
        "like" => glob(&text(field), &val),
        "ilike" => glob(&text(field).to_lowercase(), &val.to_lowercase()),
        "in" => split_top(val.trim_start_matches('(').trim_end_matches(')')).iter().any(|v| same(field, &unquote(v))),
        _ => {
            eprintln!("demo: operador não suportado {op}");
            false
        }
    }
}

fn same(field: &Value, val: &str) -> bool {
    match field {
        Value::Number(n) => val.parse::<f64>().is_ok_and(|v| n.as_f64() == Some(v)),
        _ => text(field) == val,
    }
}

fn cmp(field: &Value, val: &str) -> Option<Ordering> {
    if let (Some(a), Ok(b)) = (field.as_f64(), val.parse::<f64>()) {
        return a.partial_cmp(&b);
    }
    let a = text(field);
    match (epoch(&a), epoch(val)) {
        (Some(x), Some(y)) => x.partial_cmp(&y),
        _ => Some(a.as_str().cmp(val)),
    }
}

/// `*` e `%` como curinga.
fn glob(s: &str, pat: &str) -> bool {
    let parts: Vec<&str> = pat.split(['*', '%']).collect();
    let mut pos = 0;
    for (i, p) in parts.iter().enumerate() {
        if i == 0 {
            if !s.starts_with(p) {
                return false;
            }
            pos = p.len();
        } else if i == parts.len() - 1 {
            return s.len() >= pos + p.len() && s.ends_with(p);
        } else if let Some(at) = s[pos..].find(p) {
            pos += at + p.len();
        } else {
            return false;
        }
    }
    pos == s.len()
}

/// "AAAA-MM-DD[THH:MM[:SS[.fff]]][Z|±HH:MM]" em segundos desde 1970.
fn epoch(s: &str) -> Option<f64> {
    if s.len() < 10 || !s.is_char_boundary(10) {
        return None;
    }
    let days = crate::ui::days_from_civil(&s[..10])?;
    let mut secs = days as f64 * 86_400.0;
    let rest = &s[10..];
    if let Some(time) = rest.strip_prefix(['T', ' ']) {
        let tz_at = time.find(['Z', '+', '-']).unwrap_or(time.len());
        let mut hms = time[..tz_at].split(':').map(|x| x.parse::<f64>().unwrap_or(0.0));
        secs += hms.next().unwrap_or(0.0) * 3600.0 + hms.next().unwrap_or(0.0) * 60.0 + hms.next().unwrap_or(0.0);
        let tz = &time[tz_at..];
        if let Some(sign) = tz.chars().next().filter(|c| *c == '+' || *c == '-') {
            let mut p = tz[1..].split(':').map(|x| x.parse::<f64>().unwrap_or(0.0));
            let off = p.next().unwrap_or(0.0) * 3600.0 + p.next().unwrap_or(0.0) * 60.0;
            secs -= if sign == '+' { off } else { -off };
        }
    } else if !rest.is_empty() {
        return None;
    }
    Some(secs)
}

fn sort(rows: &mut [Value], order: &str) {
    let keys: Vec<(String, bool)> = order
        .split(',')
        .map(|o| {
            let mut p = o.split('.');
            (p.next().unwrap_or("").to_string(), p.any(|x| x == "desc"))
        })
        .collect();
    rows.sort_by(|a, b| {
        for (k, desc) in &keys {
            let (x, y) = (a.get(k).unwrap_or(&Value::Null), b.get(k).unwrap_or(&Value::Null));
            // Padrão do PostgREST: nulos no fim em asc e no começo em desc
            let o = match (x.is_null(), y.is_null()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                _ => cmp(x, &text(y)).unwrap_or(Ordering::Equal),
            };
            let o = if *desc { o.reverse() } else { o };
            if o != Ordering::Equal {
                return o;
            }
        }
        Ordering::Equal
    });
}

/// Aplica o `select`: colunas, `*` e tabelas aninhadas (`tabela(colunas)`).
fn project(t: &Tables, table: &str, row: &Value, select: &str, nested: &HashMap<&str, &str>) -> Value {
    let mut out = Map::new();
    for item in split_top(select) {
        let item = item.trim();
        if item == "*" {
            if let Some(o) = row.as_object() {
                out.extend(o.clone());
            }
        } else if let Some(open) = item.find('(') {
            let (name, inner) = (&item[..open], &item[open + 1..item.len() - 1]);
            let (alias, rel) = name.split_once(':').unwrap_or((name, name));
            let rel = rel.split('!').next().unwrap_or(rel);
            out.insert(alias.to_string(), embed(t, table, row, rel, inner, nested));
        } else {
            let (alias, col) = item.split_once(':').unwrap_or((item, item));
            out.insert(alias.to_string(), row.get(col).cloned().unwrap_or(Value::Null));
        }
    }
    Value::Object(out)
}

fn embed(t: &Tables, parent: &str, row: &Value, rel: &str, select: &str, nested: &HashMap<&str, &str>) -> Value {
    let mut rows = source(t, rel);
    if let Some(o) = nested.get(rel) {
        sort(&mut rows, o);
    }
    let fk = match (parent, rel) {
        ("service_orders", _) => "os_id".to_string(),
        _ => format!("{}_id", parent.trim_end_matches('s')),
    };
    if rows.iter().any(|r| r.get(&fk).is_some()) {
        return Value::Array(rows.iter().filter(|r| r.get(&fk) == row.get("id")).map(|r| project(t, rel, r, select, nested)).collect());
    }
    // Muitos-para-um: a linha aponta para a outra tabela (`<tabela>_id`)
    let id = row.get(format!("{}_id", rel.trim_end_matches('s'))).cloned().unwrap_or(Value::Null);
    rows.iter().find(|r| !id.is_null() && r.get("id") == Some(&id)).map_or(Value::Null, |r| project(t, rel, r, select, nested))
}

// ---------- Funções do banco (RPC) ----------

fn rpc(t: &mut Tables, tenant: &str, name: &str, a: &Value) -> Result<(u16, Value), String> {
    let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let n = |k: &str| a.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    match name {
        "current_tenant_id" => Ok((200, json!(tenant))),
        "has_permission" => Ok((200, json!(true))),
        "my_team_context" => {
            let store = t.get("profiles").and_then(|p| p.first()).map(|p| p["store_name"].clone()).unwrap_or_default();
            Ok((200, json!({ "tenant_id": tenant, "is_platform_admin": false, "role": "owner", "permissions": {},
                "tenants": [{ "tenant_id": tenant, "role": "owner", "name": store }] })))
        }
        "generate_reminders" => Ok((200, Value::Null)),
        "resolve_reminders_for_os" => {
            let (os, st) = (s("p_os_id"), s("p_new_status"));
            let kinds: &[&str] = match st.as_str() {
                "Entregue" | "Pago" | "Reprovado" => &["os_stalled", "os_ready_not_picked", "part_late", "quote_no_reply"],
                "Concluído" => &["os_stalled", "part_late", "quote_no_reply"],
                "Pendente" | "Em Análise" => &["os_ready_not_picked", "part_late", "quote_no_reply"],
                "Aguardando Peça" => &["os_stalled", "os_ready_not_picked", "quote_no_reply"],
                "Orçado" => &["os_stalled", "os_ready_not_picked", "part_late"],
                _ => &[],
            };
            t.entry("reminders".into()).or_default().retain(|r| {
                !(r["os_id"] == json!(os) && matches!(r["status"].as_str(), Some("pending" | "snoozed")) && !r["dedupe_key"].is_null() && kinds.contains(&r["kind"].as_str().unwrap_or("")))
            });
            Ok((204, Value::Null))
        }
        "apply_os_status_transition" => {
            const ALLOWED: [&str; 27] = [
                "client_id", "client_name", "client_phone", "client_document", "client_address", "device_model", "device_icon", "device_imei",
                "device_color", "serial_number", "defect_reported", "technical_report", "accessories", "unlock_pattern", "unlock_type",
                "checklist", "total_parts", "total_labor", "total_price", "applied_cashback", "public_token", "approved_by_client",
                "warranty", "technician", "estimated_time", "public_notes", "photos",
            ];
            let (id, status) = (s("p_os_id"), s("p_new_status"));
            if !["Pendente", "Em Análise", "Orçado", "Aguardando Peça", "Concluído", "Entregue", "Pago", "Reprovado"].contains(&status.as_str()) {
                return Err(format!("Status de OS inválido: {status}"));
            }
            let os = t.entry("service_orders".into()).or_default().iter_mut().find(|o| o["id"] == json!(id)).ok_or("OS não encontrada ou sem permissão.")?;
            if os["status"] == json!(status) {
                return Err("A OS já está neste status.".into());
            }
            if let Some(up) = a.get("p_updates").and_then(Value::as_object) {
                for (k, v) in up.iter().filter(|(k, v)| ALLOWED.contains(&k.as_str()) && !v.is_null()) {
                    os[k] = v.clone();
                }
            }
            os["status"] = json!(status);
            os["updated_at"] = json!(now());
            let mark = status == "Concluído" || status == "Entregue";
            if !s("p_history_status").is_empty() {
                let mut h = json!({ "os_id": id, "user_id": tenant, "status": s("p_history_status"), "description": a.get("p_history_description").cloned().unwrap_or_default(),
                    "type": a.get("p_history_type").and_then(Value::as_str).unwrap_or("status") });
                defaults(t, "service_order_history", &mut h);
                t.entry("service_order_history".into()).or_default().push(h);
            }
            if let Some(items) = a.get("p_items").and_then(Value::as_array) {
                t.entry("service_order_items".into()).or_default().retain(|i| i["os_id"] != json!(id));
                for r in items {
                    let mut i = json!({ "os_id": id, "user_id": tenant,
                        "product_id": r.get("product_id").filter(|p| p.as_str().is_some_and(|x| !x.is_empty())).cloned().unwrap_or_default(),
                        "name": r["name"], "quantity": r.get("quantity").filter(|v| !v.is_null()).cloned().unwrap_or(json!(1)),
                        "unit_price": r.get("unit_price").filter(|v| !v.is_null()).cloned().unwrap_or(json!(0)),
                        "cost": r.get("cost").filter(|v| !v.is_null()).cloned().unwrap_or(json!(0)),
                        "labor": r.get("labor").filter(|v| !v.is_null()).cloned().unwrap_or(json!(0)),
                        "margin": r.get("margin").filter(|v| !v.is_null()).cloned().unwrap_or(json!(0)),
                        "on_order": if mark { json!(false) } else { r.get("on_order").filter(|v| !v.is_null()).cloned().unwrap_or(json!(false)) },
                        "procurement_status": if mark { json!("Recebido") } else { r.get("procurement_status").cloned().unwrap_or_default() } });
                    defaults(t, "service_order_items", &mut i);
                    t.entry("service_order_items".into()).or_default().push(i);
                }
            } else if mark {
                for i in t.entry("service_order_items".into()).or_default().iter_mut().filter(|i| i["os_id"] == json!(id)) {
                    i["on_order"] = json!(false);
                    i["procurement_status"] = json!("Recebido");
                }
            }
            Ok((204, Value::Null))
        }
        // Igual à função SQL pay_supplier: um fornecedor, custo > 0, caixa aberto
        "pay_supplier" => {
            let ids: Vec<Value> = a["p_order_ids"].as_array().cloned().unwrap_or_default();
            let method = s("p_payment_method");
            if !matches!(method.as_str(), "pix" | "cash" | "card" | "debit") {
                return Err("Forma de pagamento inválida.".into());
            }
            let orders: Vec<Value> = t.get("part_orders").map_or(vec![], |l| l.iter()
                .filter(|o| ids.contains(&o["id"]) && o["payment_id"].is_null() && o["status"] != json!("canceled")).cloned().collect());
            if orders.is_empty() || orders.len() != ids.len() {
                return Err("Alguma peça não está disponível para pagamento (já paga ou cancelada).".into());
            }
            let supplier = orders[0]["supplier_id"].clone();
            if supplier.is_null() || orders.iter().any(|o| o["supplier_id"] != supplier) {
                return Err("Escolha peças de um único fornecedor.".into());
            }
            let amount = (orders.iter().map(|o| o["quantity"].as_f64().unwrap_or(1.0) * o["unit_cost"].as_f64().unwrap_or(0.0)).sum::<f64>() * 100.0).round() / 100.0;
            if amount <= 0.0 {
                return Err("Informe o custo das peças antes de pagar.".into());
            }
            let flow = t.get("cash_flows").and_then(|f| f.iter().find(|f| f["status"] == json!("OPEN")).map(|f| f["id"].clone())).ok_or("CAIXA_FECHADO")?;
            let name = t.get("suppliers").and_then(|l| l.iter().find(|x| x["id"] == supplier).map(|x| x["name"].clone())).and_then(|v| v.as_str().map(String::from)).unwrap_or("fornecedor".into());
            let mut tx = json!({ "user_id": tenant, "cash_flow_id": flow, "type": "expense", "amount": amount, "description": format!("Pagamento {name} — {} peça(s)", orders.len()),
                "category": "Compra de Peças", "payment_method": method, "net_profit": -amount });
            defaults(t, "transactions", &mut tx);
            let mut pay = json!({ "user_id": tenant, "supplier_id": supplier, "amount": amount, "payment_method": method, "transaction_id": tx["id"] });
            defaults(t, "supplier_payments", &mut pay);
            t.entry("transactions".into()).or_default().push(tx);
            t.entry("supplier_payments".into()).or_default().push(pay.clone());
            for o in t.entry("part_orders".into()).or_default().iter_mut().filter(|o| ids.contains(&o["id"])) {
                o["payment_id"] = pay["id"].clone();
            }
            Ok((200, pay))
        }
        "close_cash_flow" => {
            let id = s("p_flow_id");
            let flow = t.get("cash_flows").and_then(|f| f.iter().find(|f| f["id"] == json!(id) && f["status"] == json!("OPEN")).cloned()).ok_or("Caixa não encontrado ou já fechado.")?;
            let total = |m: &str| -> f64 {
                t.get("transactions").map_or(0.0, |txs| {
                    txs.iter()
                        .filter(|x| x["cash_flow_id"] == json!(id))
                        .filter(|x| {
                            let pm = x["payment_method"].as_str().unwrap_or("").to_lowercase();
                            let k = match pm.as_str() { "cash" | "dinheiro" => "cash", "pix" => "pix", "debit" => "debit", "card" | "credit" => "card", _ => "other" };
                            k == m
                        })
                        .map(|x| x["amount"].as_f64().unwrap_or(0.0) * if x["type"] == json!("income") { 1.0 } else { -1.0 })
                        .sum()
                })
            };
            let r2 = |v: f64| (v * 100.0).round() / 100.0;
            let exp = [flow["initial_amount"].as_f64().unwrap_or(0.0) + total("cash"), total("pix"), total("debit"), total("card")];
            let got = [n("p_counted_cash"), n("p_counted_pix"), n("p_counted_debit"), n("p_counted_card")];
            let diff_cash = r2(got[0] - exp[0]);
            let max_diff = (0..4).map(|i| (got[i] - exp[i]).abs()).fold(0.0, f64::max);
            let just = s("p_justification").trim().to_string();
            if max_diff >= 5.0 && just.chars().count() < 3 {
                return Err("JUSTIFICATIVA_OBRIGATORIA".into());
            }
            if diff_cash.abs() >= 0.01 {
                let desc = if just.is_empty() { if diff_cash < 0.0 { "Quebra de Caixa" } else { "Sobra de Caixa" } } else { just.as_str() };
                let mut tx = json!({ "user_id": tenant, "cash_flow_id": id, "type": if diff_cash < 0.0 { "expense" } else { "income" }, "kind": "adjustment",
                    "amount": diff_cash.abs(), "description": desc, "category": "Ajuste de Caixa", "payment_method": "cash", "net_profit": 0 });
                defaults(t, "transactions", &mut tx);
                t.entry("transactions".into()).or_default().push(tx);
            }
            let f = t.entry("cash_flows".into()).or_default().iter_mut().find(|f| f["id"] == json!(id)).ok_or("Caixa não encontrado.")?;
            for (k, v) in [
                ("status", json!("CLOSED")), ("final_amount", json!(got[0])), ("counted_pix", json!(got[1])), ("counted_debit", json!(got[2])),
                ("counted_card", json!(got[3])), ("expected_cash", json!(exp[0])), ("expected_pix", json!(exp[1])), ("expected_debit", json!(exp[2])),
                ("expected_card", json!(exp[3])), ("diff_total", json!(r2((0..4).map(|i| got[i] - exp[i]).sum()))),
                ("closing_observation", if just.is_empty() { Value::Null } else { json!(just) }), ("closed_by", json!(tenant)), ("closed_at", json!(now())),
            ] {
                f[k] = v;
            }
            Ok((200, f.clone()))
        }
        "get_os_by_token" => {
            let Some(o) = t.get("service_orders").and_then(|l| l.iter().find(|o| o["public_token"] == json!(s("p_token"))).cloned()) else {
                return Ok((200, Value::Null));
            };
            let of = |table: &str| -> Vec<Value> { t.get(table).map_or(vec![], |l| l.iter().filter(|r| r["os_id"] == o["id"]).cloned().collect()) };
            let items: Vec<Value> = of("service_order_items").iter()
                .map(|i| json!({ "id": i["id"], "name": i["name"], "price": i["unit_price"], "quantity": i["quantity"], "product_id": i["product_id"] })).collect();
            let mut history = of("service_order_history");
            sort(&mut history, "created_at.desc");
            let history: Vec<Value> = history.iter()
                .map(|h| json!({ "id": h["id"], "date": h["created_at"], "title": h["status"], "description": h["description"], "type": h.get("type").cloned().unwrap_or(json!("info")) })).collect();
            let mut v = o.clone();
            v["items"] = json!(items);
            v["history"] = json!(history);
            v["cashback_earn"] = Value::Null;
            Ok((200, v))
        }
        "get_public_store_by_owner" => {
            let p = t.get("profiles").and_then(|l| l.first()).cloned().unwrap_or_default();
            Ok((200, json!({ "store_name": p["store_name"], "whatsapp": p["whatsapp"], "phone": p["phone"], "address": p["address"], "logo_url": p["logo_url"] })))
        }
        "approve_os" => {
            let ok = a["p_approved"] == json!(true);
            let o = t.entry("service_orders".into()).or_default().iter_mut().find(|o| o["public_token"] == json!(s("p_token"))).ok_or("OS não encontrada")?;
            o["approved_by_client"] = json!(ok);
            o["status"] = json!(if ok { "Pendente" } else { "Reprovado" });
            o["updated_at"] = json!(now());
            let id = o["id"].clone();
            let mut h = json!({ "os_id": id, "user_id": tenant, "status": if ok { "Aprovado pelo Cliente" } else { "Reprovado pelo Cliente" },
                "description": if ok { "O cliente aprovou o orçamento via link." } else { "O cliente reprovou o orçamento." } });
            defaults(t, "service_order_history", &mut h);
            t.entry("service_order_history".into()).or_default().push(h);
            Ok((204, Value::Null))
        }
        // Contrato pelo link público (mesmas regras do SQL: token >= 10, não altera depois de assinado)
        "get_contract_by_token" | "submit_contract_form_by_token" | "sign_contract_by_token" => {
            let tk = s("p_token");
            if tk.len() < 10 {
                return if name == "get_contract_by_token" { Ok((200, Value::Null)) } else { Err("Token inválido".into()) };
            }
            let list = t.entry("contracts".into()).or_default();
            let Some(c) = list.iter_mut().find(|c| c["public_token"].as_str() == Some(tk.as_str())) else {
                return if name == "get_contract_by_token" { Ok((200, Value::Null)) } else { Err("Contrato não encontrado ou já assinado".into()) };
            };
            if name == "get_contract_by_token" {
                return Ok((200, c.clone()));
            }
            if c["buyer_signature"]["signed"].as_bool().unwrap_or(false) {
                return Err("Contrato não encontrado ou já assinado".into());
            }
            if name == "submit_contract_form_by_token" {
                if let Some(o) = a["p_payload"].as_object() {
                    for (k, v) in o.iter().filter(|(k, _)| k.starts_with("buyer_") && *k != "buyer_signature") {
                        c[k.as_str()] = v.clone();
                    }
                }
                c["client_form_submitted"] = json!(true);
                c["client_form_submitted_at"] = json!(now());
                c["status"] = json!("pending_signature");
            } else {
                let mut sig = a["p_signature"].clone();
                if !sig.is_object() { sig = json!({}); }
                sig["signed"] = json!(true);
                sig["signed_at"] = json!(now());
                c["buyer_signature"] = sig;
                c["status"] = json!("signed");
            }
            c["updated_at"] = json!(now());
            Ok((200, c.clone()))
        }
        // Loja pública do demo (só a loja desta sessão existe aqui)
        "get_public_store" | "get_public_services" | "get_public_product" | "submit_store_request" => {
            let slug = if name == "get_public_product" { s("p_store_slug") } else { s("p_slug") }.trim().to_lowercase();
            let Some(store) = t.get("stores").and_then(|l| l.iter().find(|x| x["slug"].as_str().map(str::to_lowercase) == Some(slug.clone())).cloned()) else {
                return match name {
                    "submit_store_request" => Err("Loja não encontrada".into()),
                    "get_public_product" => Ok((200, Value::Null)),
                    _ => Ok((200, json!([]))),
                };
            };
            let mut config = store["config"].clone();
            if !config.is_object() { config = json!({}); }
            config["ownerUserId"] = json!(tenant);
            match name {
                "get_public_store" => Ok((200, json!([{ "id": store["id"], "name": store["name"], "slug": store["slug"], "config": config, "created_at": store["created_at"] }]))),
                "get_public_services" => {
                    let mode = config["publicPriceMode"].as_str().unwrap_or("from").to_string();
                    let rows: Vec<Value> = t.get("service_templates").map_or(vec![], |l| l.iter().map(|x| json!({
                        "line_name": x["line_name"], "device_name": x["device_name"], "service_name": x["service_name"], "description": x["description"],
                        "repair_time": x["repair_time"], "price_from": x["price"], "price_mode": mode })).collect());
                    Ok((200, json!(rows)))
                }
                "get_public_product" => {
                    let ps = s("p_product_slug").trim().to_lowercase();
                    let item = t.get("showcase_items").and_then(|l| l.iter().find(|i| i["slug"].as_str() == Some(ps.as_str()) && i["status"] != json!("inactive")).cloned());
                    Ok((200, item.map_or(Value::Null, |mut i| { if let Some(o) = i.as_object_mut() { o.remove("user_id"); }
                        json!({ "store": { "name": store["name"], "slug": store["slug"], "config": config }, "product": i }) })))
                }
                _ => {
                    let phone: String = s("p_phone").chars().filter(char::is_ascii_digit).collect();
                    if s("p_name").trim().chars().count() < 2 || !(10..=13).contains(&phone.len()) {
                        return Err("Informe nome e WhatsApp com DDD".into());
                    }
                    let mut r = json!({ "user_id": tenant, "name": s("p_name").trim(), "phone": phone, "device": s("p_device"), "service": s("p_service"),
                        "message": s("p_message"), "source": s("p_source"), "ref": s("p_ref"), "status": "new" });
                    defaults(t, "site_requests", &mut r);
                    let id = r["id"].clone();
                    t.entry("site_requests".into()).or_default().push(r);
                    Ok((200, id))
                }
            }
        }
        _ => {
            eprintln!("demo: RPC {name} sem versão de demonstração");
            Err(BLOCKED.into())
        }
    }
}

// ---------- Dados de exemplo ----------

/// Agora em UTC no formato do Supabase.
fn now() -> String {
    at(0.0)
}

/// Data/hora a `days` dias de agora (negativo = passado), em UTC.
fn at(days: f64) -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64 + (days * 86_400.0) as i64;
    let s = secs.rem_euclid(86_400);
    format!("{}T{:02}:{:02}:{:02}+00:00", crate::ui::iso_date(secs.div_euclid(86_400)), s / 3600, s % 3600 / 60, s % 60)
}

fn seed(t: &str) -> Tables {
    let id = || uuid::Uuid::new_v4().to_string();
    let mut db: Tables = HashMap::new();
    let mut add = |table: &str, mut row: Value| {
        let r = row.as_object_mut().expect("linha de exemplo é objeto");
        r.entry("user_id").or_insert_with(|| json!(t));
        r.entry("id").or_insert_with(|| json!(uuid::Uuid::new_v4().to_string()));
        r.entry("created_at").or_insert_with(|| json!(now()));
        db.entry(table.to_string()).or_default().push(row);
    };
    add("profiles", json!({ "id": t, "store_name": "Assistência Demo", "setup_completed": true, "role": "USER", "theme_preference": "dark",
        "primary_color": "#65558F", "phone": "(11) 99999-0000", "whatsapp": "11999990000", "city": "São Paulo", "state": "SP",
        "address": "Rua Exemplo, 100 - Centro", "technician_name": "Técnico Demo", "default_margin": 30, "default_labor": 0,
        "default_card_fee": 4.99, "cashback_percent": 5, "welcome_cashback_bonus": 15, "warranty_days": 90, "max_installments": 12,
        "active_tenant_id": t, "subscription_status": "active" }));
    add("stores", json!({ "owner_id": t, "slug": format!("demo-{}", &t[..8]), "name": "Assistência Demo", "is_public": true, "config": { "tagline": "Conserto de celulares com garantia", "whatsapp": "11999990000", "openingHours": "Seg a Sáb, 9h às 18h", "fullAddress": "Rua Exemplo, 100 - Centro" } }));
    add("store_members", json!({ "tenant_id": t, "role": "owner", "permissions": {}, "active": true, "display_name": "Visitante", "email": "demo@fixioos.app" }));
    let funcionario = json!({ "tenant_id": t, "role": "member", "permissions": { "cash_close": true }, "active": true, "display_name": "Rafael (técnico)",
        "email": "rafael@exemplo.com", "created_at": at(1.0 / 86_400.0), "user_id": id() });

    add("store_members", funcionario);
    let (ana, bruno, carla, diego) = (id(), id(), id(), id());
    for (cid, name, phone) in [(&ana, "Ana Souza", "11988887777"), (&bruno, "Bruno Lima", "11977776666"), (&carla, "Carla Mendes", "11966665555"), (&diego, "Diego Rocha", "11955554444")] {
        add("suppliers", json!({ "id": cid, "name": name, "phone": phone, "type": "CLIENT", "cashback_balance": 0 }));
    }
    let fornecedor = id();
    add("suppliers", json!({ "id": fornecedor, "name": "Peças Express", "contact_name": "Marcos", "phone": "11944443333", "type": "SUPPLIER", "category": "Telas e baterias" }));
    add("suppliers", json!({ "name": "Distribuidora Central", "phone": "11933332222", "type": "SUPPLIER", "category": "Acessórios" }));

    let tela = id();
    for (pid, name, cat, cost, sell, stock, min) in [
        (tela.clone(), "Tela iPhone 11 Incell", "Telas", 180.0, 0.0, 3, 2),
        (id(), "Bateria Samsung A32", "Baterias", 55.0, 0.0, 1, 2),
        (id(), "Película 3D", "Películas", 4.0, 25.0, 40, 10),
        (id(), "Capinha Anti-impacto", "Acessórios", 8.0, 35.0, 25, 5),
        (id(), "Cabo USB-C 1m", "Acessórios", 6.0, 29.9, 30, 5),
        (id(), "Carregador 20W", "Acessórios", 22.0, 69.9, 8, 3),
    ] {
        add("products", json!({ "id": pid, "name": name, "category": cat, "price_cost": cost, "price_sell": sell, "stock_quantity": stock, "min_stock": min,
            "for_sale_pdv": sell > 0.0, "destination": if sell > 0.0 { "sale" } else { "test" }, "photos": [] }));
    }
    for (line, device, service, price) in [("Apple", "iPhone 11", "Troca de tela", 450.0), ("Apple", "iPhone 11", "Troca de bateria", 280.0), ("Samsung", "Galaxy A32", "Troca de bateria", 220.0), ("Samsung", "Galaxy A32", "Troca de conector", 160.0)] {
        add("service_templates", json!({ "line_name": line, "device_name": device, "service_name": service, "price": price, "cash_price": price * 0.95,
            "repair_time": "1 dia", "location_type": "shop", "variations": [] }));
    }

    let os = |n: i64, cid: &str, client: &str, phone: &str, model: &str, defect: &str, status: &str, total: f64, ago: f64| {
        json!({ "id": uuid::Uuid::new_v4().to_string(), "os_number": n, "client_id": cid, "client_name": client, "client_phone": phone, "device_model": model,
            "defect_reported": defect, "status": status, "total_price": total, "total_parts": 0, "total_labor": total, "created_at": at(-ago), "updated_at": at(-ago / 2.0),
            "public_token": uuid::Uuid::new_v4().to_string(), "approved_by_client": status != "Orçado", "unlock_type": "none", "checklist": {}, "photos": [],
            "technician": "Técnico Demo", "warranty": "90 dias" })
    };
    let orders = [
        os(1, &ana, "Ana Souza", "11988887777", "iPhone 11", "Tela quebrada após queda", "Entregue", 450.0, 9.0),
        os(2, &bruno, "Bruno Lima", "11977776666", "Galaxy A32", "Bateria descarrega rápido", "Concluído", 220.0, 4.0),
        os(3, &carla, "Carla Mendes", "11966665555", "iPhone 11", "Não liga", "Em Análise", 0.0, 1.0),
        os(4, &diego, "Diego Rocha", "11955554444", "Moto G52", "Conector de carga com mau contato", "Orçado", 160.0, 2.0),
        os(5, &ana, "Ana Souza", "11988887777", "iPad 9", "Tela touch falhando", "Aguardando Peça", 520.0, 3.0),
        os(6, &bruno, "Bruno Lima", "11977776666", "Redmi Note 11", "Caiu na água", "Pendente", 0.0, 0.2),
    ];
    for o in &orders {
        let (oid, status) = (o["id"].clone(), o["status"].as_str().unwrap_or("").to_string());
        add("service_order_history", json!({ "os_id": oid, "status": "OS criada", "type": "status", "description": "Aparelho recebido na loja.", "created_at": o["created_at"] }));
        if status != "Pendente" {
            add("service_order_history", json!({ "os_id": oid, "status": status, "type": "status", "description": format!("Status alterado para {status}."), "created_at": o["updated_at"] }));
        }
        let total = o["total_price"].as_f64().unwrap_or(0.0);
        if total > 0.0 {
            add("service_order_items", json!({ "os_id": oid, "name": "Mão de obra", "quantity": 1, "unit_price": total, "cost": 0, "labor": total, "margin": 0,
                "on_order": status == "Aguardando Peça", "procurement_status": if status == "Aguardando Peça" { json!("Pedido") } else { Value::Null } }));
        }
        add("service_orders", o.clone());
    }
    add("part_orders", json!({ "os_id": orders[4]["id"], "supplier_id": fornecedor, "description": "Tela iPad 9", "quantity": 1, "unit_cost": 260, "status": "ordered",
        "from_item": false, "ordered_at": at(-2.0) }));
    add("part_orders", json!({ "description": "Bateria Samsung A32", "quantity": 2, "unit_cost": 55, "status": "requested", "from_item": false }));

    // Caixa: ontem fechado, hoje aberto com vendas; semana com entradas para o gráfico
    let (ontem, hoje) = (id(), id());
    add("cash_flows", json!({ "id": ontem, "date": at(-1.0), "created_at": at(-1.0), "status": "CLOSED", "initial_amount": 100, "final_amount": 380, "expected_cash": 380, "closed_at": at(-0.6), "closed_by": t }));
    add("cash_flows", json!({ "id": hoje, "date": now(), "status": "OPEN", "initial_amount": 100, "opened_by": t }));
    for (flow, ago, desc, amount, method, cat) in [
        (&ontem, 1.0, "OS #1 - iPhone 11", 450.0, "pix", "Serviço"),
        (&ontem, 1.0, "Venda PDV - Película 3D", 25.0, "cash", "Venda"),
        (&hoje, 0.1, "Venda PDV - Carregador 20W", 69.9, "card", "Venda"),
        (&hoje, 0.05, "Venda PDV - Capinha Anti-impacto", 35.0, "cash", "Venda"),
    ] {
        add("transactions", json!({ "cash_flow_id": flow, "type": "income", "kind": "sale", "amount": amount, "net_profit": amount * 0.6, "description": desc,
            "category": cat, "payment_method": method, "date": at(-ago) }));
    }
    for (ago, amount) in [(2.0, 180.0), (3.0, 260.0), (5.0, 320.0), (6.0, 140.0)] {
        add("transactions", json!({ "type": "income", "kind": "sale", "amount": amount, "net_profit": amount * 0.5, "description": "Serviço", "category": "Serviço",
            "payment_method": "pix", "date": at(-ago) }));
    }
    add("transactions", json!({ "type": "expense", "kind": "expense", "amount": 260, "net_profit": 0, "description": "Tela iPad 9 - Peças Express", "category": "Peças",
        "payment_method": "pix", "date": at(-2.0) }));
    add("fixed_expenses", json!({ "title": "Aluguel", "amount": 1800, "category": "Aluguel", "due_day": 10, "recurrent": true, "payment_method": "pix", "paid_months": [] }));
    add("fixed_expenses", json!({ "title": "Internet", "amount": 120, "category": "Contas", "due_day": 15, "recurrent": true, "payment_method": "pix", "paid_months": [] }));

    for (ago, title, desc) in [
        (0.1, "Venda realizada", "Carregador 20W vendido no PDV."),
        (0.2, "Nova OS", "OS #6 aberta para Bruno Lima."),
        (1.0, "OS entregue", "OS #1 entregue para Ana Souza."),
        (1.0, "Caixa Fechado", "Caixa fechado sem diferença."),
    ] {
        add("activities", json!({ "type": "info", "title": title, "description": desc, "read": false, "metadata": {}, "date": at(-ago) }));
    }
    for (ahead, title, kind) in [(0.3, "Retirada: Galaxy A32 (Bruno)", "pickup"), (1.5, "Chegada da tela do iPad", "parts"), (3.0, "Visita técnica", "other")] {
        add("calendar_events", json!({ "title": title, "description": "", "date": at(ahead), "type": kind }));
    }
    for (title, cat, desc, price, cost) in [
        ("iPhone 13 128GB Seminovo", "Celulares", "Bateria 89%, sem marcas de uso. 90 dias de garantia.", 2899.0, 2300.0),
        ("Galaxy S23 256GB", "Celulares", "Lacrado, nota fiscal e 1 ano de garantia.", 3499.0, 2950.0),
        ("Fone Bluetooth TWS", "Acessórios", "Estojo com carga, até 20 h de bateria.", 129.9, 60.0),
    ] {
        let slug: String = title.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        add("showcase_items", json!({ "slug": slug, "title": title, "category": cat, "description": desc, "price": price, "price_cost": cost, "status": "active",
            "condition": "", "warranty": "", "images": [] }));
    }
    // Contratos de venda: um assinado e pago, outro esperando os dados do cliente
    let year = now().get(..4).unwrap_or("2026").to_string();
    let store = json!({ "intermediary_name": "Assistência Demo", "intermediary_person_type": "pj", "intermediary_city": "São Paulo", "intermediary_state": "SP", "forum_city": "São Paulo/SP",
        "pix_key": "demo@fixioos.app", "delivery_deadline_days": 7, "delivery_extension_days": 7, "max_delivery_days": 30, "cancellation_fee_percent": 10 });
    for (n, buyer, phone, model, storage, value, status, signed, days) in [
        (1, "Carla Mendes", "11966665555", "iPhone 13", "128GB", 2500.0, "paid", true, -6.0),
        (2, "Diego Rocha", "11955554444", "Galaxy S23", "256GB", 2900.0, "awaiting_client_form", false, -1.0),
    ] {
        let mut c = store.clone();
        let sig = json!({ "signed": signed, "signer_name": if signed { Some(buyer) } else { None }, "signed_at": if signed { Some(at(days + 1.0)) } else { None } });
        c.as_object_mut().unwrap().extend(json!({
            "contract_number": format!("#{n:03}/{year}"), "status": status, "public_token": format!("ct_demo_{n:04}"), "created_at": at(days),
            "client_form_submitted": signed, "buyer_name": if signed { buyer } else { "" }, "buyer_phone": phone, "buyer_city": "São Paulo", "buyer_state": "SP",
            "device_model": model, "device_storage": storage, "device_color": "Preto", "device_condition": "novo_lacrado", "total_value": value,
            "buyer_signature": sig, "intermediary_signature": sig, "payment_confirmed": signed, "payment_confirmed_at": if signed { Some(at(days + 1.0)) } else { None },
        }).as_object().unwrap().clone());
        add("contracts", c);
    }
    add("reminders", json!({ "kind": "os_ready_not_picked", "severity": "warning", "title": "OS #2 pronta e não retirada", "body": "Avise o Bruno que o Galaxy A32 está pronto.",
        "os_id": orders[1]["id"], "due_at": now(), "status": "pending", "dedupe_key": format!("ready-{}", orders[1]["os_number"]) }));
    add("reminders", json!({ "kind": "quote_no_reply", "severity": "info", "title": "Orçamento sem resposta", "body": "Diego ainda não respondeu o orçamento da OS #4.",
        "os_id": orders[3]["id"], "due_at": now(), "status": "pending", "dedupe_key": format!("quote-{}", orders[3]["os_number"]) }));
    db
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtros() {
        let r = json!({ "a": "Ana Souza", "n": 5, "d": "2026-12-14T13:00:00+00:00", "x": null, "b": true });
        assert!(filter(&r, "a", "ilike.*souza*"));
        assert!(!filter(&r, "a", "like.*souza*"));
        assert!(filter(&r, "n", "eq.5") && filter(&r, "n", "gte.5") && !filter(&r, "n", "gt.5"));
        assert!(filter(&r, "d", "gte.2026-12-14T00:00:00-03:00"));
        assert!(!filter(&r, "d", "gte.2026-12-14T12:00:00-03:00"));
        assert!(filter(&r, "x", "is.null") && filter(&r, "a", "not.is.null") && filter(&r, "b", "eq.true"));
        assert!(filter(&r, "a", "in.(\"Ana Souza\",Bruno)"));
        assert!(filter(&r, "or", "(a.ilike.\"*zz*\",n.eq.5)") && !filter(&r, "or", "(a.ilike.\"*zz*\",n.eq.6)"));
    }

    #[test]
    fn crud_e_embed() {
        let sid = "00000000-0000-4000-8000-000000000000";
        let mut t = seed(sid);
        let q = |s: &str| vec![("select".to_string(), s.to_string()), ("order".to_string(), "os_number.desc".to_string())];
        let (_, v) = rest(&mut t, "GET", "service_orders", &q("id,os_number,service_order_items(on_order)"), &Value::Null, "", false).unwrap();
        let list = v.as_array().unwrap();
        assert_eq!(list[0]["os_number"], json!(6));
        assert!(list.iter().any(|o| o["service_order_items"].as_array().is_some_and(|i| !i.is_empty())));
        let (_, v) = rest(&mut t, "POST", "service_orders", &[("select".into(), "id,os_number".into())], &json!({ "client_name": "X", "device_model": "Y" }), "return=representation", false).unwrap();
        assert_eq!(v[0]["os_number"], json!(7));
        let id = v[0]["id"].as_str().unwrap().to_string();
        rpc(&mut t, sid, "apply_os_status_transition", &json!({ "p_os_id": id, "p_new_status": "Concluído", "p_history_status": "Pronto" })).unwrap();
        let (_, v) = rest(&mut t, "GET", "service_orders", &[("id".into(), format!("eq.{id}"))], &Value::Null, "", true).unwrap();
        assert_eq!(v["status"], json!("Concluído"));
        rest(&mut t, "DELETE", "service_orders", &[("id".into(), format!("eq.{id}"))], &Value::Null, "", false).unwrap();
        assert!(rest(&mut t, "GET", "service_orders", &[("id".into(), format!("eq.{id}"))], &Value::Null, "", true).is_err());
    }

    #[test]
    fn caixa_aberto_com_ordem_aninhada() {
        let mut t = seed("00000000-0000-4000-8000-000000000000");
        let q: Vec<(String, String)> = [("select", "id,transactions(id,date)"), ("status", "eq.OPEN"), ("order", "date.desc"), ("limit", "1"), ("transactions.order", "date.desc")]
            .iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let (_, v) = rest(&mut t, "GET", "cash_flows", &q, &Value::Null, "", false).unwrap();
        let txs = v[0]["transactions"].as_array().unwrap();
        assert_eq!(txs.len(), 2);
        assert!(epoch(txs[0]["date"].as_str().unwrap()) >= epoch(txs[1]["date"].as_str().unwrap()));
    }

    #[test]
    fn fecha_caixa() {
        let sid = "00000000-0000-4000-8000-000000000000";
        let mut t = seed(sid);
        let open = t["cash_flows"].iter().find(|f| f["status"] == json!("OPEN")).unwrap()["id"].as_str().unwrap().to_string();
        // Esperado em dinheiro: 100 de fundo + 35 de venda
        assert!(rpc(&mut t, sid, "close_cash_flow", &json!({ "p_flow_id": open, "p_counted_cash": 100, "p_counted_card": 69.9 })).is_err());
        let (_, f) = rpc(&mut t, sid, "close_cash_flow", &json!({ "p_flow_id": open, "p_counted_cash": 135, "p_counted_card": 69.9 })).unwrap();
        assert_eq!(f["status"], json!("CLOSED"));
        assert_eq!(f["diff_total"], json!(0.0));
    }
}
