//! Pesquisa Inteligente (Ctrl+K / ⌘K): clientes, OS, produtos, serviços, contratos,
//! agenda, películas e ações rápidas, como no app TypeScript.
use crate::Route;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub group: String,
    pub icon: String,
    pub title: String,
    pub subtitle: String,
    /// Destino: "os:<id>", "contract:<id>", "clients", "inventory", "services", "agenda"
    pub target: String,
}

/// Termo seguro para filtros `ilike` do PostgREST: sem vírgula, parênteses, curingas nem aspas.
pub fn clean_term(t: &str) -> String {
    t.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '.' | '@')).take(60).collect::<String>().trim().to_string()
}

#[server]
pub async fn smart_search(term: String) -> Result<Vec<Hit>, ServerFnError> {
    use serde_json::Value;
    let t = clean_term(&term);
    if t.chars().count() < 2 {
        return Ok(vec![]);
    }
    let db = crate::api::db::Db::new().await?;
    let p = format!("*{t}*");
    let ors = |cols: &[&str]| format!("({})", cols.iter().map(|c| format!("{c}.ilike.{p}")).collect::<Vec<_>>().join(","));
    let os_or = match t.parse::<i64>() {
        Ok(n) => format!("(client_name.ilike.{p},device_model.ilike.{p},os_number.eq.{n})"),
        Err(_) => ors(&["client_name", "device_model", "defect_reported", "serial_number"]),
    };
    let q = |sel: &str, or: String| vec![("select", sel.to_string()), ("or", or), ("limit", "5".to_string())];
    let qc = q("id,name,phone,type", ors(&["name", "phone", "contact_name"]));
    let qo = q("id,os_number,client_name,device_model,status", os_or);
    let qp = q("id,name,category,price_sell,stock_quantity", ors(&["name", "category"]));
    let qt = q("id,device_name,service_name,price", ors(&["device_name", "service_name", "line_name"]));
    let qk = q("id,contract_number,client_name,buyer_name,device_model", ors(&["client_name", "buyer_name", "device_model", "serial_number"]));
    let qe = q("id,title,date", ors(&["title", "description"]));
    let (c, o, pr, tp, ct, ev) = futures::join!(
        db.get::<Vec<Value>>("suppliers", &qc),
        db.get::<Vec<Value>>("service_orders", &qo),
        db.get::<Vec<Value>>("products", &qp),
        db.get::<Vec<Value>>("service_templates", &qt),
        db.get::<Vec<Value>>("contracts", &qk),
        db.get::<Vec<Value>>("calendar_events", &qe),
    );
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let mut out = vec![];
    for v in o.unwrap_or_default() {
        out.push(Hit { group: "Ordens de Serviço".into(), icon: "build".into(), title: format!("OS #{} · {}", v["os_number"].as_i64().unwrap_or(0), s(&v, "client_name")), subtitle: format!("{} · {}", s(&v, "device_model"), s(&v, "status")), target: format!("os:{}", s(&v, "id")) });
    }
    for v in c.unwrap_or_default() {
        let sup = v["type"] == "supplier";
        out.push(Hit { group: "Clientes e Fornecedores".into(), icon: if sup { "local_shipping" } else { "person" }.into(), title: s(&v, "name"), subtitle: s(&v, "phone"), target: if sup { "suppliers" } else { "clients" }.into() });
    }
    for v in pr.unwrap_or_default() {
        out.push(Hit { group: "Estoque".into(), icon: "inventory_2".into(), title: s(&v, "name"), subtitle: format!("{} · {} em estoque", crate::models::brl(v["price_sell"].as_f64().unwrap_or(0.0)), v["stock_quantity"].as_i64().unwrap_or(0)), target: "inventory".into() });
    }
    for v in tp.unwrap_or_default() {
        out.push(Hit { group: "Serviços".into(), icon: "devices".into(), title: format!("{} · {}", s(&v, "service_name"), s(&v, "device_name")), subtitle: crate::models::brl(v["price"].as_f64().unwrap_or(0.0)), target: "services".into() });
    }
    for v in ct.unwrap_or_default() {
        let who = Some(s(&v, "client_name")).filter(|x| !x.is_empty()).unwrap_or_else(|| s(&v, "buyer_name"));
        out.push(Hit { group: "Contratos".into(), icon: "history_edu".into(), title: format!("{} · {who}", s(&v, "contract_number")), subtitle: s(&v, "device_model"), target: format!("contract:{}", s(&v, "id")) });
    }
    for v in ev.unwrap_or_default() {
        out.push(Hit { group: "Agenda".into(), icon: "event".into(), title: s(&v, "title"), subtitle: crate::ui::short_dt(&s(&v, "date")), target: "agenda".into() });
    }
    Ok(out)
}

const ACTIONS: [(&str, &str, &str, &str); 7] = [
    ("add_task", "Criar Nova Ordem de Serviço (OS)", "os ordem servico serviço nova abrir atendimento aparelho defeito conserto", "os-new"),
    ("payments", "Abrir ou ver o Caixa", "caixa fundo sangria suprimento dinheiro abrir fechar", "cash"),
    ("qr_code_scanner", "Nova Venda no PDV (Frente de Caixa)", "venda pdv balcao balcão caixa vender recibo", "pdv"),
    ("inventory_2", "Adicionar Produto / Peça ao Estoque", "estoque produto peca peça acessorio inventario reposicao", "inventory"),
    ("person", "Cadastrar Novo Cliente", "cliente contato novo pessoa telefone cpf", "clients"),
    ("event", "Novo Evento na Agenda", "evento agenda agendar compromisso lembrete retorno", "agenda"),
    ("history_edu", "Criar Novo Contrato", "contrato termo garantia assinar compra venda aparelho", "contract-new"),
];

fn sem_acento(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c { 'á' | 'à' | 'â' | 'ã' => 'a', 'é' | 'ê' => 'e', 'í' => 'i', 'ó' | 'ô' | 'õ' => 'o', 'ú' => 'u', 'ç' => 'c', c => c }).collect()
}

/// Ações e películas, filtradas no próprio navegador (sem ir ao servidor).
pub fn local_hits(term: &str, films: &[crate::onboarding::Film]) -> Vec<Hit> {
    let t = sem_acento(term.trim());
    let mut out: Vec<Hit> = ACTIONS.iter()
        .filter(|(_, title, kw, _)| t.is_empty() || sem_acento(title).contains(&t) || sem_acento(kw).split(' ').any(|k| k.starts_with(&t) || t.contains(k) && k.len() > 3))
        .map(|(icon, title, _, target)| Hit { group: "Ações Rápidas".into(), icon: (*icon).into(), title: (*title).into(), subtitle: String::new(), target: (*target).into() })
        .collect();
    if t.chars().count() >= 2 {
        out.extend(crate::onboarding::search_films(films, term, "").into_iter().take(5).map(|f| Hit {
            group: "Películas".into(), icon: "layers".into(), title: f.modelo.clone(), subtitle: format!("Serve: {}", f.compat), target: "films".into(),
        }));
    }
    out
}

fn route_of(target: &str) -> Route {
    match target.split_once(':') {
        Some(("os", id)) => Route::OsDetail { id: id.into() },
        Some(("contract", id)) => Route::ContractView { id: id.into() },
        _ => match target {
            "os-new" => Route::OsNew {},
            "cash" => Route::Cash {},
            "pdv" => Route::Pdv {},
            "inventory" => Route::Inventory {},
            "clients" => Route::Clients {},
            "suppliers" => Route::Suppliers {},
            "services" => Route::Services {},
            "agenda" => Route::Agenda {},
            "contract-new" => Route::ContractNew {},
            "films" => Route::Films {},
            _ => Route::Dashboard {},
        },
    }
}

const SHORTCUT_JS: &str = r#"
window.addEventListener('keydown', (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); dioxus.send(true); }
});
"#;

/// Botão do menu + janela de busca.
#[component]
pub fn SmartSearch() -> Element {
    let mut open = use_signal(|| false);
    let mut q = use_signal(String::new);
    let mut sel = use_signal(|| 0usize);
    let films = use_hook(crate::onboarding::films);
    let nav = navigator();
    use_hook(|| {
        spawn(async move {
            let mut ev = document::eval(SHORTCUT_JS);
            while ev.recv::<bool>().await.is_ok() {
                open.set(true);
            }
        });
    });
    // Busca no servidor com atraso curto (debounce); a resposta antiga é descartada pelo use_resource
    let remote = use_resource(move || async move {
        let term = q();
        if !open() || clean_term(&term).chars().count() < 2 {
            return vec![];
        }
        #[cfg(target_arch = "wasm32")]
        { let _ = document::eval("await new Promise(r => setTimeout(r, 220));").await; }
        if term != *q.peek() {
            return vec![];
        }
        smart_search(term).await.unwrap_or_default()
    });
    let mut hits = local_hits(&q(), &films);
    // Ações primeiro só quando a busca está vazia; com termo, resultados reais antes
    if !q().trim().is_empty() {
        let remote: Vec<Hit> = remote.read().clone().unwrap_or_default();
        hits = remote.into_iter().chain(hits).collect();
    }
    let n = hits.len();
    let mut go = move |target: String| {
        open.set(false);
        q.set(String::new());
        nav.push(route_of(&target));
    };
    let hits2 = hits.clone();
    let rows: Vec<(bool, Hit)> = hits.iter().enumerate().map(|(i, h)| (i == 0 || hits[i - 1].group != h.group, h.clone())).collect();
    rsx! {
        button { class: "search-btn", onclick: move |_| open.set(true), aria_haspopup: "dialog",
            span { class: "icon", aria_hidden: "true", "search" }
            span { class: "who", strong { "Pesquisa Inteligente" } small { "Buscar clientes, OS, peças…" } }
            kbd { "⌘K" }
        }
        if open() {
            div { class: "modal-scrim", onclick: move |_| open.set(false) }
            div { class: "search-modal", role: "dialog", aria_modal: "true", aria_label: "Pesquisa Inteligente",
                div { class: "search-input",
                    span { class: "icon", aria_hidden: "true", "search" }
                    input { autofocus: true, placeholder: "Pesquisar por cliente, OS, produto, contrato...", aria_label: "Pesquisar",
                        role: "combobox", aria_expanded: "true", aria_controls: "fx-search-list", aria_activedescendant: "fx-hit-{sel()}",
                        value: q(), oninput: move |e| { q.set(e.value()); sel.set(0); },
                        onmounted: move |e| async move { let _ = e.set_focus(true).await; },
                        onkeydown: move |e| match e.key() {
                            Key::Escape => open.set(false),
                            Key::ArrowDown if n > 0 => { e.prevent_default(); sel.set((sel() + 1) % n) }
                            Key::ArrowUp if n > 0 => { e.prevent_default(); sel.set((sel() + n - 1) % n) }
                            Key::Enter => if let Some(h) = hits2.get(sel()) { go(h.target.clone()) },
                            _ => {}
                        },
                    }
                    button { class: "icon-btn", aria_label: "Fechar", onclick: move |_| open.set(false), span { class: "icon", "close" } }
                }
                ul { id: "fx-search-list", class: "search-list", role: "listbox",
                    if n == 0 { li { class: "muted empty", "Nada encontrado." } }
                    for (i, (first, h)) in rows.into_iter().enumerate() {
                        if first {
                            li { class: "search-group", role: "presentation", "{h.group}" }
                        }
                        li { id: "fx-hit-{i}", role: "option", aria_selected: "{i == sel()}", class: if i == sel() { "hit on" } else { "hit" },
                            onclick: { let t = h.target.clone(); move |_| go(t.clone()) },
                            onmouseenter: move |_| sel.set(i),
                            span { class: "icon tile", aria_hidden: "true", "{h.icon}" }
                            span { class: "who", strong { "{h.title}" } if !h.subtitle.is_empty() { small { class: "muted", "{h.subtitle}" } } }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn termo_e_acoes() {
        assert_eq!(clean_term("a,b(c)%*'d"), "abcd");
        assert_eq!(clean_term(" iPhone 13 "), "iPhone 13");
        let films = crate::onboarding::films();
        assert_eq!(local_hits("", &films).len(), ACTIONS.len());
        assert!(local_hits("venda", &films).iter().any(|h| h.target == "pdv"));
        assert!(local_hits("iphone 11", &films).iter().any(|h| h.group == "Películas"));
        assert!(matches!(route_of("os:abc"), Route::OsDetail { .. }));
    }
}
