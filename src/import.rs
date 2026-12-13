//! Importar lista de fornecedor em JSON para o catálogo de serviços (ImportSupplierJsonModal do TS).
//! Aceita nomes de campo em português ou inglês; variações viram um serviço com "variations"
//! (agrupado, padrão do TS) ou um serviço por variação.
use crate::models::brl;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Variation {
    pub name: String,
    pub price: f64,
    pub cost: f64,
    pub cash_price: Option<f64>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportRow {
    pub line: String,
    pub device: String,
    pub service: String,
    pub price: f64,
    pub cost: f64,
    pub cash_price: Option<f64>,
    pub repair_time: Option<String>,
    pub description: Option<String>,
    pub variations: Vec<Variation>,
}

fn text(v: &Value, keys: &[&str]) -> String {
    keys.iter().find_map(|k| match &v[*k] {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }).unwrap_or_default()
}

fn num(v: &Value, keys: &[&str]) -> f64 {
    keys.iter().find_map(|k| match &v[*k] {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let s = s.replace("R$", "");
            let s = s.trim();
            // "1.234,50" (brasileiro) ou "12.5"
            if s.contains(',') { s.replace('.', "").replace(',', ".").parse().ok() } else { s.parse().ok() }
        }
        _ => None,
    }).filter(|x: &f64| x.is_finite() && *x >= 0.0).unwrap_or(0.0)
}

/// Preço de venda quando a lista só traz o custo (mesma regra do TS).
pub fn markup(cost: f64, mode: &str, value: f64) -> f64 {
    match mode {
        "fixed" => cost + value,
        "percent" => (cost * (1.0 + value / 100.0)).round(),
        _ => if cost > 50.0 { cost + 120.0 } else { cost * 2.0 },
    }
}

const PRICE: [&str; 6] = ["price", "preco", "preco_venda", "valor", "valor_venda", "venda"];
const COST: [&str; 6] = ["cost", "custo", "preco_custo", "valor_custo", "valor_peca", "preco_fornecedor"];
const CASH: [&str; 3] = ["cash_price", "preco_pix", "preco_avista"];

/// Lê a lista; devolve as linhas válidas e quantas foram ignoradas (sem aparelho ou serviço).
pub fn parse(input: &str, mode: &str, value: f64) -> Result<(Vec<ImportRow>, usize), String> {
    let v: Value = serde_json::from_str(input.trim()).map_err(|e| format!("JSON inválido: {e}"))?;
    let list: Vec<Value> = match v {
        Value::Array(a) => a,
        Value::Object(ref o) => ["items", "data", "itens", "produtos", "servicos", "services"].iter()
            .find_map(|k| o.get(*k).and_then(Value::as_array).cloned())
            .unwrap_or_else(|| vec![v.clone()]),
        _ => return Err("O JSON precisa ser uma lista de itens.".into()),
    };
    if list.len() > 2000 {
        return Err("Máximo de 2000 itens por importação.".into());
    }
    let price_of = |r: &Value, cost: f64| { let p = num(r, &PRICE); if p == 0.0 && cost > 0.0 { markup(cost, mode, value) } else { p } };
    let mut rows = vec![];
    let mut skipped = 0;
    for r in &list {
        let device = text(r, &["device_name", "modelo", "aparelho", "model", "device", "dispositivo", "nome"]);
        let service = text(r, &["service_name", "servico", "peca", "peça", "item", "tipo_servico", "title"]);
        if device.is_empty() || service.is_empty() {
            skipped += 1;
            continue;
        }
        let cost = num(r, &COST);
        let variations = r["variations"].as_array().or(r["variacoes"].as_array()).map(|vs| vs.iter().filter_map(|x| {
            let name = text(x, &["name", "nome", "qualidade", "tipo"]);
            if name.is_empty() { return None; }
            let c = num(x, &COST);
            Some(Variation { name, price: price_of(x, c), cost: c, cash_price: Some(num(x, &CASH)).filter(|p| *p > 0.0), description: Some(text(x, &["description", "descricao"])).filter(|d| !d.is_empty()) })
        }).collect()).unwrap_or_default();
        rows.push(ImportRow {
            line: Some(text(r, &["line_name", "linha", "marca", "fabricante", "brand"])).filter(|l| !l.is_empty()).unwrap_or_else(|| "Outros".into()),
            device, service, price: price_of(r, cost), cost,
            cash_price: Some(num(r, &CASH)).filter(|p| *p > 0.0),
            repair_time: Some(text(r, &["repair_time", "tempo", "prazo"])).filter(|t| !t.is_empty()),
            description: Some(text(r, &["description", "descricao", "descrição"])).filter(|d| !d.is_empty()),
            variations,
        });
    }
    Ok((rows, skipped))
}

/// Linhas para gravar: agrupado (1 serviço com "variations") ou uma por variação.
pub fn to_templates(rows: &[ImportRow], group: bool) -> Vec<Value> {
    let base = |r: &ImportRow, device: String, price: f64, cash: Option<f64>, desc: Option<String>| serde_json::json!({
        "line_name": r.line, "device_name": device, "service_name": r.service, "price": crate::pay::round2(price),
        "cash_price": cash, "repair_time": r.repair_time, "description": desc, "location_type": "shop",
        "variations": [], // em lote o PostgREST exige as mesmas chaves em todas as linhas
    });
    let mut out = vec![];
    for r in rows {
        if group || r.variations.is_empty() {
            let mut t = base(r, r.device.clone(), r.price, r.cash_price, r.description.clone());
            t["variations"] = serde_json::to_value(&r.variations).unwrap_or_default();
            out.push(t);
        } else {
            for v in &r.variations {
                out.push(base(r, format!("{} ({})", r.device, v.name), if v.price > 0.0 { v.price } else { r.price },
                    v.cash_price.or(r.cash_price), v.description.clone().or(r.description.clone())));
            }
        }
    }
    out
}

#[server]
pub async fn import_templates(rows: Vec<ImportRow>, group: bool, supplier_id: Option<String>) -> Result<usize, ServerFnError> {
    use crate::api::{db::*, sb::fail};
    if rows.is_empty() || rows.len() > 2000 {
        return Err(fail("Nada para importar."));
    }
    if let Some(s) = &supplier_id {
        check_id(s)?;
    }
    let ok = |s: &str, n: usize| text_ok(s, n);
    for r in &rows {
        if !ok(&r.line, 100) || !ok(&r.device, 200) || !ok(&r.service, 200) || !money_ok(r.price)
            || !ok(r.description.as_deref().unwrap_or(""), 2000) || !ok(r.repair_time.as_deref().unwrap_or(""), 100)
            || r.variations.len() > 50 || r.variations.iter().any(|v| !ok(&v.name, 120) || !money_ok(v.price) || !money_ok(v.cost))
        {
            return Err(fail(&format!("Item inválido: {} · {}", r.device.chars().take(60).collect::<String>(), r.service.chars().take(60).collect::<String>())));
        }
    }
    let db = Db::new().await?;
    let tenant = db.tenant().await?;
    let mut all = to_templates(&rows, group);
    for t in &mut all {
        t["user_id"] = Value::String(tenant.clone());
        t["supplier_id"] = supplier_id.clone().map_or(Value::Null, Value::String);
    }
    for chunk in all.chunks(100) {
        db.insert::<Value>("service_templates", &Value::Array(chunk.to_vec())).await?;
    }
    Ok(all.len())
}

const SAMPLE: &str = r#"[
  { "line_name": "Apple", "device_name": "iPhone 11", "service_name": "Troca de Tela", "price": 380, "cost": 160, "repair_time": "40 min",
    "variations": [ { "name": "Tela Incell HD", "price": 290, "cost": 120 }, { "name": "Tela OLED Premium", "price": 420, "cost": 190 } ] },
  { "line_name": "Apple", "device_name": "iPhone 11", "service_name": "Troca de Bateria", "price": 220, "cost": 85, "repair_time": "35 min" },
  { "marca": "Samsung", "modelo": "Galaxy A54", "peca": "Tela", "custo": 150 }
]"#;

/// Botão "Importar lista" + janela de importação.
#[component]
pub fn ImportButton(on_done: EventHandler<()>) -> Element {
    let mut open = use_signal(|| false);
    let mut input = use_signal(String::new);
    let mut mode = use_signal(|| "none".to_string());
    let mut value = use_signal(|| 100.0);
    let mut group = use_signal(|| true);
    let mut busy = use_signal(|| false);
    let mut msg = use_signal(|| None::<Result<String, String>>);
    let mut supplier = use_signal(|| None::<String>);
    let suppliers = use_resource(|| crate::contacts::list_contacts("SUPPLIER".into()));
    let parsed = if input().trim().is_empty() { None } else { Some(parse(&input(), &mode(), value())) };
    let rows = match &parsed { Some(Ok((r, _))) => r.clone(), _ => vec![] };
    let count = to_templates(&rows, group()).len();
    let run = {
        let rows = rows.clone();
        move |_| {
            let rows = rows.clone();
            spawn(async move {
                busy.set(true);
                msg.set(Some(match import_templates(rows, group(), supplier()).await {
                    Ok(n) => { input.set(String::new()); on_done.call(()); Ok(format!("{n} serviço(s) importado(s).")) }
                    Err(e) => Err(crate::ui::clean_err(&e)),
                }));
                busy.set(false);
            });
        }
    };
    rsx! {
        button { r#type: "button", class: "secondary", onclick: move |_| { msg.set(None); open.set(true); },
            span { class: "icon", aria_hidden: "true", "upload_file" } " Importar lista" }
        if open() {
            div { class: "modal-scrim", onclick: move |_| open.set(false) }
            div { class: "card form sheet import", role: "dialog", aria_modal: "true", aria_label: "Importar lista do fornecedor",
                div { class: "between",
                    h2 { "Importar lista do fornecedor" }
                    button { r#type: "button", class: "round", aria_label: "Fechar", onclick: move |_| open.set(false), span { class: "icon", aria_hidden: "true", "close" } }
                }
                p { class: "muted small", "Cole o JSON da tabela do fornecedor. Campos em português ou inglês (modelo/device_name, peca/service_name, preco/price, custo/cost, marca/line_name)." }
                label { "JSON"
                    textarea { rows: 8, class: "mono", placeholder: "[ {{ \"modelo\": \"iPhone 11\", \"peca\": \"Tela\", \"custo\": 150 }} ]", value: input, oninput: move |e| input.set(e.value()) }
                }
                div { class: "import-tools",
                    label { class: "btn secondary small", r#for: "import-file", span { class: "icon", aria_hidden: "true", "upload_file" } " Abrir arquivo .json" }
                    input { id: "import-file", r#type: "file", accept: ".json,application/json", class: "visually-hidden",
                        onchange: move |_| async move {
                            let js = "const f = document.getElementById('import-file').files[0]; if (!f) return null; if (f.size > 2000000) return { err: 'Arquivo grande demais (máx. 2 MB).' }; const t = await f.text(); document.getElementById('import-file').value = ''; return { text: t };";
                            if let Ok(v) = document::eval(js).await {
                                if let Some(e) = v["err"].as_str() { msg.set(Some(Err(e.into()))); }
                                if let Some(t) = v["text"].as_str() { msg.set(None); input.set(t.into()); }
                            }
                        } }
                    button { r#type: "button", class: "link", onclick: move |_| input.set(SAMPLE.into()), "Carregar exemplo" }
                }
                label { "Fornecedor (opcional)"
                    select { onchange: move |e| supplier.set(Some(e.value()).filter(|v| !v.is_empty())),
                        option { value: "", "—" }
                        if let Some(Ok(list)) = &*suppliers.read() {
                            for s in list.iter() { option { key: "{s.id}", value: "{s.id}", selected: supplier().as_deref() == Some(s.id.as_str()), "{s.name}" } }
                        }
                    }
                }
                div {
                    small { class: "muted", "Quando a lista só tem o custo, o preço de venda é:" }
                    div { class: "chips", role: "radiogroup", aria_label: "Margem sobre o custo",
                        for (k, l) in [("none", "Automático"), ("fixed", "Custo + R$"), ("percent", "Custo + %")] {
                            button { r#type: "button", role: "radio", aria_checked: mode() == k, class: if mode() == k { "chip active" } else { "chip" }, onclick: move |_| mode.set(k.into()), "{l}" }
                        }
                    }
                    if mode() != "none" {
                        input { r#type: "number", min: 0, step: "1", aria_label: "Valor da margem", value: "{value}", oninput: move |e| value.set(crate::ui::parse_money(&e.value())) }
                    }
                }
                label { class: "check",
                    input { r#type: "checkbox", checked: group(), onchange: move |e| group.set(e.checked()) }
                    "Agrupar variações (um serviço com opções de qualidade)"
                }
                match &parsed {
                    Some(Err(e)) => rsx! { p { class: "error", role: "alert", "{e}" } },
                    Some(Ok((rows, skipped))) => rsx! {
                        p { class: "small", strong { "{rows.len()}" } " item(ns) lidos → " strong { "{count}" } " serviço(s) a criar"
                            if *skipped > 0 { span { class: "warn-text", " · {skipped} ignorado(s) sem aparelho ou serviço" } } }
                        div { class: "card flush import-preview",
                            for (i, r) in rows.iter().take(30).enumerate() {
                                div { key: "{i}", class: "todo-row",
                                    div { class: "todo-text",
                                        p { "{r.device} · {r.service}" }
                                        small { class: "muted", "{r.line}" if !r.variations.is_empty() { " · {r.variations.len()} variação(ões)" } if r.cost > 0.0 { " · custo {brl(r.cost)}" } }
                                    }
                                    strong { "{brl(r.price)}" }
                                }
                            }
                        }
                    },
                    None => rsx! {},
                }
                match msg() {
                    Some(Ok(m)) => rsx! { p { class: "ok", role: "status", "{m}" } },
                    Some(Err(m)) => rsx! { p { class: "error", role: "alert", "{m}" } },
                    None => rsx! {},
                }
                button { r#type: "button", class: "block", disabled: busy() || count == 0, onclick: run,
                    if busy() { "Importando…" } else { "Importar {count} serviço(s)" } }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_lista_do_fornecedor() {
        let (rows, skipped) = parse(SAMPLE, "none", 0.0).unwrap();
        assert_eq!((rows.len(), skipped), (3, 0));
        assert_eq!(rows[0].variations.len(), 2);
        assert_eq!((rows[2].line.as_str(), rows[2].device.as_str(), rows[2].service.as_str()), ("Samsung", "Galaxy A54", "Tela"));
        assert_eq!(rows[2].price, 270.0); // só custo 150 → automático: 150 + 120
        assert_eq!(to_templates(&rows, true).len(), 3);
        assert_eq!(to_templates(&rows, false).len(), 4); // 2 variações + 2 sem variação
        assert_eq!(to_templates(&rows, false)[0]["device_name"], "iPhone 11 (Tela Incell HD)");
        let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        let all = to_templates(&rows, true);
        assert!(all.iter().all(|t| keys(t) == keys(&all[0])));
    }

    #[test]
    fn margem_e_erros() {
        assert_eq!(markup(40.0, "none", 0.0), 80.0);
        assert_eq!(markup(100.0, "fixed", 50.0), 150.0);
        assert_eq!(markup(100.0, "percent", 35.0), 135.0);
        assert!(parse("isso não é json", "none", 0.0).is_err());
        let (rows, skipped) = parse(r#"{"items":[{"modelo":"X"},{"modelo":"Y","servico":"Tela","preco":"R$ 1.234,50"}]}"#, "none", 0.0).unwrap();
        assert_eq!((rows.len(), skipped, rows[0].price), (1, 1, 1234.5));
        let (rows, _) = parse(r#"[{"modelo":"Z","peca":"Bateria","preco":"12.5"}]"#, "none", 0.0).unwrap();
        assert_eq!(rows[0].price, 12.5);
    }
}
