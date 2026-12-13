//! Orçamentos, mesa de reparo e encomendas de peças.
use crate::api::{self, PAGE_SIZE};
use crate::models::*;
use crate::pay::METHODS;
use crate::public::{url_encode, wa_phone};
use crate::ui::*;
use crate::Route;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuoteCard {
    pub id: String,
    pub os_number: Option<i64>,
    pub client_name: String,
    pub client_phone: Option<String>,
    pub device_model: String,
    pub defect_reported: Option<String>,
    pub total_price: f64,
    pub status: String,
    pub approved_by_client: Option<bool>,
    pub public_token: Option<String>,
    pub updated_at: Option<String>,
}

/// filter: waiting (aguardando o cliente), approved (virou OS) ou rejected.
#[server]
pub async fn list_quotes(filter: String) -> Result<Vec<QuoteCard>, ServerFnError> {
    let mut q = vec![
        ("select", "id,os_number,client_name,client_phone,device_model,defect_reported,total_price,status,approved_by_client,public_token,updated_at".to_string()),
        ("order", "updated_at.desc".into()),
        ("limit", "300".into()),
    ];
    match filter.as_str() {
        "waiting" => q.extend([("status", "eq.Orçado".into()), ("approved_by_client", "eq.false".into())]),
        "approved" => q.extend([("approved_by_client", "eq.true".into()), ("status", "neq.Reprovado".into())]),
        "rejected" => q.push(("status", "eq.Reprovado".into())),
        _ => return Err(crate::api::sb::fail("Filtro inválido.")),
    }
    crate::api::db::Db::new().await?.get("service_orders", &q).await
}

fn share_message(base: &str, q: &QuoteCard) -> String {
    let first = q.client_name.split_whitespace().next().unwrap_or_default();
    let link = q.public_token.as_deref().map(|t| format!("{base}/tracking/{t}")).unwrap_or_default();
    format!(
        "Olá, {first}! Segue o orçamento do seu {} (OS #{}): {}.\nVeja e aprove aqui: {link}",
        q.device_model,
        q.os_number.unwrap_or_default(),
        brl(q.total_price)
    )
}

#[component]
pub fn Quotes() -> Element {
    let mut filter = use_signal(|| "waiting".to_string());
    let list = use_resource(move || list_quotes(filter()));
    let base = use_resource(api::public_url);
    let nav = navigator();
    let mut new = use_signal(|| None::<NewOs>);
    let mut error = use_signal(|| None::<String>);
    let mut search = use_signal(String::new);

    let create = move |e: FormEvent| async move {
        e.prevent_default();
        let Some(mut os) = new() else { return };
        os.as_quote = true;
        if let Err(m) = os.validate() {
            error.set(Some(m));
            return;
        }
        match api::create_service_order(os).await {
            Ok(id) => { nav.push(Route::OsDetail { id }); }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let base_url = match &*base.read() { Some(Ok(b)) => b.clone(), _ => String::new() };

    rsx! {
        main { class: "page",
            header { class: "page-head",
                h1 { "Orçamentos" }
                button { class: "desktop-only", onclick: move |_| new.set(Some(NewOs::default())), "+ Novo Orçamento" }
            }
            button { class: "fab", aria_label: "Novo Orçamento", onclick: move |_| new.set(Some(NewOs::default())),
                span { class: "icon", aria_hidden: "true", "add" } span { "Novo Orçamento" } }
            if let Some(os) = new() {
                div { class: "modal-scrim", onclick: move |_| new.set(None) }
                form { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Novo orçamento", onsubmit: create,
                    h2 { "Novo Orçamento" }
                    div { class: "row",
                        Field { label: "Cliente *", required: true, value: os.client_name.clone(), on_input: move |v| new.write().as_mut().unwrap().client_name = v }
                        Field { label: "WhatsApp", kind: "tel", value: os.client_phone.clone(), on_input: move |v| new.write().as_mut().unwrap().client_phone = v }
                    }
                    Field { label: "Aparelho *", required: true, value: os.device_model.clone(), on_input: move |v| new.write().as_mut().unwrap().device_model = v }
                    Area { label: "Defeito *", value: os.defect_reported.clone(), on_input: move |v| new.write().as_mut().unwrap().defect_reported = v }
                    Money { label: "Valor do orçamento", value: os.manual_price, on_input: move |v| new.write().as_mut().unwrap().manual_price = v }
                    ErrorMsg { error: error() }
                    div { class: "actions",
                        button { r#type: "submit", "Criar orçamento" }
                        button { r#type: "button", class: "secondary", onclick: move |_| new.set(None), "Cancelar" }
                    }
                }
            }
            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Situação do orçamento",
                for (k, label) in [("waiting", "Aguardando"), ("approved", "Aprovados"), ("rejected", "Reprovados"), ("site", "Do site")] {
                    button { role: "tab", aria_selected: filter() == k, class: if filter() == k { "chip active" } else { "chip" },
                        onclick: move |_| { filter.set(k.into()); search.set(String::new()); }, "{label}" }
                }
            }
            if filter() != "site" {
                div { class: "searchbar",
                    span { class: "icon", aria_hidden: "true", "search" }
                    input { r#type: "search", placeholder: "Buscar por cliente, aparelho ou defeito...", aria_label: "Buscar", value: search, oninput: move |e| search.set(e.value()) }
                }
            }
            if base_url.is_empty() {
                p { class: "muted", "Configure PUBLIC_URL no servidor para enviar o link de aprovação." }
            }
            if filter() == "site" {
                crate::storefront::Requests {}
            } else {
            match &*list.read() {
                None => rsx! { div { class: "os-list", for i in 0..3 { div { key: "{i}", class: "card skeleton" } } } },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(items)) if items.is_empty() => rsx! { div { class: "empty-state", span { class: "icon", aria_hidden: "true", "request_quote" } p { "Nenhum orçamento aqui." } } },
                Some(Ok(items)) => {
                    let sq = search().to_lowercase();
                    let shown: Vec<&QuoteCard> = items.iter().filter(|q| sq.is_empty()
                        || q.client_name.to_lowercase().contains(&sq) || q.device_model.to_lowercase().contains(&sq)
                        || q.defect_reported.as_deref().unwrap_or_default().to_lowercase().contains(&sq)).collect();
                    let potential: f64 = shown.iter().map(|q| q.total_price).sum();
                    rsx! {
                    if filter() == "waiting" && !shown.is_empty() {
                        p { class: "muted small", "{shown.len()} aguardando aprovação • {brl(potential)} em potencial" }
                    }
                    ul { class: "os-list",
                        for q in shown {
                            li { key: "{q.id}", class: "card",
                                div { class: "os-head",
                                    Link { to: Route::OsDetail { id: q.id.clone() }, strong { "#{q.os_number.unwrap_or_default()} · {q.client_name}" } }
                                    span { class: "price", "{brl(q.total_price)}" }
                                }
                                p { "{q.device_model}" }
                                if let Some(d) = &q.defect_reported { p { class: "muted", "{d}" } }
                                if filter() == "waiting" && !base_url.is_empty() {
                                    if let Some(phone) = q.client_phone.as_ref().filter(|p| !p.trim().is_empty()) {
                                        a { class: "btn", target: "_blank", rel: "noopener noreferrer",
                                            href: "https://wa.me/{wa_phone(phone)}?text={url_encode(&share_message(&base_url, q))}",
                                            "Enviar no WhatsApp" }
                                    }
                                }
                            }
                        }
                    }
                    }
                },
            }
            }
        }
    }
}

/// Colunas da mesa (Pago só aparece junto com Entregue, como no TS).
const BOARD: [&str; 6] = ["Pendente", "Em Análise", "Orçado", "Aguardando Peça", "Concluído", "Entregue"];

/// Ícone e cor de cada coluna (iguais ao app TypeScript).
fn column_style(s: &str) -> (&'static str, &'static str) {
    match s {
        "Pendente" => ("schedule", "dot-neutral"),
        "Em Análise" => ("search", "dot-accent"),
        "Orçado" => ("request_quote", "dot-info"),
        "Aguardando Peça" => ("local_shipping", "dot-warn"),
        "Concluído" => ("check_circle", "dot-ok"),
        _ => ("handshake", "dot-strong"),
    }
}

/// Dias desde a abertura: amarelo a partir de 3, vermelho a partir de 7 (padrão do TypeScript).
pub fn age_days(created_at: &str, today: &str) -> i64 {
    match (crate::ui::days_from_civil(created_at.get(..10).unwrap_or_default()), crate::ui::days_from_civil(today)) {
        (Some(a), Some(b)) => (b - a).max(0),
        _ => 0,
    }
}

#[component]
pub fn Board() -> Element {
    let mut data = use_resource(|| async {
        let mut all = vec![];
        for s in BOARD {
            all.extend(api::list_service_orders(String::new(), s.to_string(), 0).await?);
        }
        Ok::<_, ServerFnError>(all)
    });
    let mut error = use_signal(|| None::<String>);
    let mut late_only = use_signal(|| false);
    let mut search = use_signal(String::new);
    let mut dragging = use_signal(|| None::<String>);
    let mut over = use_signal(|| None::<&'static str>);
    let move_to = move |(id, to): (String, String)| async move {
        match api::change_status(id, to).await {
            Ok(()) => data.restart(),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let today = crate::ui::today_iso();
    let q = search().to_lowercase();
    rsx! {
        main { class: "page wide",
            header { class: "page-head",
                div { h1 { "Mesa de Reparo" } p { class: "muted sub", "Arraste os cartões entre as colunas ou use \"Mover para…\"." } }
            }
            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Filtro de prazo",
                button { role: "tab", aria_selected: !late_only(), class: if !late_only() { "chip active" } else { "chip" }, onclick: move |_| late_only.set(false), "Todas" }
                button { role: "tab", aria_selected: late_only(), class: if late_only() { "chip active" } else { "chip" }, onclick: move |_| late_only.set(true), "Atrasadas" }
            }
            div { class: "searchbar",
                span { class: "icon", aria_hidden: "true", "search" }
                input { r#type: "search", placeholder: "Buscar por cliente, modelo ou nº da OS...", aria_label: "Buscar", value: search, oninput: move |e| search.set(e.value()) }
            }
            ErrorMsg { error: error() }
            match &*data.read() {
                None => rsx! { div { class: "board", for i in 0..4 { div { key: "{i}", class: "card skeleton tall" } } } },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(all)) => {
                    let shown: Vec<_> = all.iter()
                        .filter(|o| !late_only() || (o.status != "Entregue" && age_days(&o.created_at, &today) >= 7))
                        .filter(|o| q.is_empty() || o.client_name.to_lowercase().contains(&q) || o.device_model.to_lowercase().contains(&q) || o.os_number.is_some_and(|n| n.to_string() == q))
                        .cloned().collect();
                    rsx! {
                        div { class: "board",
                            for col in BOARD {
                                {
                                    let (icon, dot) = column_style(col);
                                    let cards: Vec<_> = shown.iter().filter(|o| o.status == col).cloned().collect();
                                    rsx! {
                                        section { key: "{col}", class: if over() == Some(col) { "column drop" } else { "column" }, aria_label: "{col}",
                                            ondragover: move |e| { e.prevent_default(); over.set(Some(col)); },
                                            ondragleave: move |_| over.set(None),
                                            ondrop: move |e| {
                                                e.prevent_default();
                                                over.set(None);
                                                if let Some(id) = dragging.take() { spawn(move_to((id, col.to_string()))); }
                                            },
                                            div { class: "col-head",
                                                span { class: "dot {dot}" }
                                                span { class: "icon", aria_hidden: "true", "{icon}" }
                                                h2 { "{col}" }
                                                span { class: "count", "{cards.len()}" }
                                            }
                                            if cards.is_empty() { p { class: "muted col-empty", "Nenhuma OS" } }
                                            for os in cards {
                                                {
                                                    let age = age_days(&os.created_at, &today);
                                                    let age_class = if col == "Entregue" { "" } else if age >= 7 { "age-red" } else if age >= 3 { "age-yellow" } else { "" };
                                                    rsx! {
                                                        div { key: "{os.id}", class: "card board-card {age_class}", draggable: "true",
                                                            ondragstart: { let id = os.id.clone(); move |_| dragging.set(Some(id.clone())) },
                                                            ondragend: move |_| over.set(None),
                                                            div { class: "between",
                                                                span { class: "os-num", "#{os.os_number.unwrap_or_default()}" }
                                                                if !age_class.is_empty() { span { class: "age-pill", "{age}d" } }
                                                            }
                                                            Link { class: "board-link", to: Route::OsDetail { id: os.id.clone() }, strong { "{os.device_model}" } }
                                                            span { class: "os-client clamp", "{os.client_name}" }
                                                            if os.total_price > 0.0 { span { class: "os-price", "{brl(os.total_price)}" } }
                                                            if col != "Entregue" {
                                                                select { class: "move", aria_label: "Mover OS #{os.os_number.unwrap_or_default()}", value: "",
                                                                    onchange: { let id = os.id.clone(); move |e: FormEvent| { if !e.value().is_empty() { spawn(move_to((id.clone(), e.value()))); } } },
                                                                    option { value: "", "Mover para…" }
                                                                    for s in BOARD.iter().filter(|s| **s != col && **s != "Entregue") { option { value: *s, "{s}" } }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        p { class: "muted", "Mostra até {PAGE_SIZE} OS por coluna. Para entregar, abra a OS." }
                    }
                },
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartOrder {
    pub id: String,
    pub os_id: Option<String>,
    pub supplier_id: Option<String>,
    pub description: String,
    pub quantity: i64,
    pub unit_cost: f64,
    pub total_cost: Option<f64>,
    pub status: String,
    pub payment_id: Option<String>,
    pub os_number: Option<i64>,
    pub client_name: Option<String>,
    pub supplier_name: Option<String>,
    pub supplier_phone: Option<String>,
    pub is_relevant: Option<bool>,
}

pub const PART_STATUS: [(&str, &str); 3] = [("requested", "A pedir"), ("ordered", "Pedido"), ("received", "Recebido")];

#[server]
pub async fn list_part_orders() -> Result<Vec<PartOrder>, ServerFnError> {
    let rows: Vec<PartOrder> = crate::api::db::Db::new().await?
        .get("part_orders_list", &[
            ("select", "id,os_id,supplier_id,description,quantity,unit_cost,total_cost,status,payment_id,os_number,client_name,supplier_name,supplier_phone,is_relevant".into()),
            ("status", "neq.canceled".into()),
            ("or", "(status.neq.received,payment_id.is.null)".into()),
            ("order", "created_at.asc".into()),
        ])
        .await?;
    Ok(rows.into_iter().filter(|p| p.is_relevant != Some(false)).collect())
}

#[server]
pub async fn update_part(id: String, status: String, supplier_id: Option<String>, unit_cost: f64) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    if !matches!(status.as_str(), "requested" | "ordered" | "received" | "canceled") || !money_ok(unit_cost) {
        return Err(fail("Dados inválidos."));
    }
    if let Some(s) = &supplier_id {
        check_id(s)?;
    }
    Db::new().await?.patch("part_orders", &id, &serde_json::json!({ "status": status, "supplier_id": supplier_id, "unit_cost": unit_cost })).await
}

#[server]
pub async fn create_part(description: String, quantity: i64, unit_cost: f64, supplier_id: Option<String>) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    if description.trim().is_empty() || !text_ok(&description, 200) || !(1..=10_000).contains(&quantity) || !money_ok(unit_cost) {
        return Err(fail("Preencha a peça, quantidade e custo."));
    }
    if let Some(s) = &supplier_id {
        check_id(s)?;
    }
    let db = Db::new().await?;
    db.insert::<serde_json::Value>("part_orders", &serde_json::json!({
        "user_id": db.tenant().await?, "description": description.trim(), "quantity": quantity,
        "unit_cost": unit_cost, "supplier_id": supplier_id, "status": "requested",
    }))
    .await?;
    Ok(())
}

/// Paga ao fornecedor as encomendas escolhidas e lança a saída no caixa (RPC pay_supplier).
#[server]
pub async fn pay_supplier(ids: Vec<String>, method: String) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    if ids.is_empty() || ids.len() > 200 || !METHODS.iter().any(|(m, _)| *m == method) {
        return Err(fail("Escolha as encomendas e a forma de pagamento."));
    }
    for id in &ids {
        check_id(id)?;
    }
    Db::new().await?
        .call("pay_supplier", &serde_json::json!({ "p_order_ids": ids, "p_payment_method": method, "p_note": null }))
        .await
        .map_err(|e| if crate::ui::clean_err(&e).contains("CAIXA_FECHADO") { fail("Abra o caixa para registrar o pagamento ao fornecedor.") } else { e })
}

#[component]
pub fn Parts() -> Element {
    let mut list = use_resource(list_part_orders);
    let suppliers = use_resource(|| crate::contacts::list_contacts("SUPPLIER".into()));
    let mut selected = use_signal(Vec::<String>::new);
    let mut method = use_signal(|| "pix".to_string());
    let mut new = use_signal(|| None::<(String, i64, f64, Option<String>)>);
    let mut error = use_signal(|| None::<String>);

    let update = move |p: PartOrder| async move {
        match update_part(p.id, p.status, p.supplier_id, p.unit_cost).await {
            Ok(()) => list.restart(),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let pay = move |_| async move {
        match pay_supplier(selected(), method()).await {
            Ok(()) => {
                selected.set(vec![]);
                list.restart();
            }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let create = move |e: FormEvent| async move {
        e.prevent_default();
        let Some((d, q, c, s)) = new() else { return };
        match create_part(d, q, c, s).await {
            Ok(()) => {
                new.set(None);
                list.restart();
            }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let sups = match &*suppliers.read() { Some(Ok(s)) => s.clone(), _ => vec![] };

    rsx! {
        main { class: "page narrow",
            header { class: "page-head",
                h1 { "Encomendas de peças" }
                button { onclick: move |_| new.set(Some((String::new(), 1, 0.0, None))), "+ Encomenda" }
            }
            if let Some((d, q, c, _)) = new() {
                form { class: "card form", onsubmit: create,
                    Field { label: "Peça *", required: true, value: d, on_input: move |v| new.write().as_mut().unwrap().0 = v }
                    div { class: "row",
                        Number { label: "Quantidade", value: q, on_input: move |v: i64| new.write().as_mut().unwrap().1 = v.max(1) }
                        Money { label: "Custo unitário", value: c, on_input: move |v| new.write().as_mut().unwrap().2 = v }
                        label { "Fornecedor"
                            select { onchange: move |e| new.write().as_mut().unwrap().3 = Some(e.value()).filter(|v| !v.is_empty()),
                                option { value: "", "—" }
                                for s in sups.iter() { option { value: "{s.id}", "{s.name}" } }
                            }
                        }
                    }
                    div { class: "actions",
                        button { r#type: "submit", "Salvar" }
                        button { r#type: "button", class: "secondary", onclick: move |_| new.set(None), "Cancelar" }
                    }
                }
            }
            ErrorMsg { error: error() }
            match &*list.read() {
                None => rsx! { p { "Carregando…" } },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(items)) if items.is_empty() => rsx! { p { class: "muted", "Nenhuma encomenda pendente." } },
                Some(Ok(items)) => {
                    let total: f64 = items.iter().filter(|p| selected.read().contains(&p.id)).map(|p| p.unit_cost * p.quantity as f64).sum();
                    rsx! {
                        ul { class: "os-list single",
                            for p in items.iter() {
                                li { key: "{p.id}", class: "card",
                                    div { class: "os-head",
                                        label { class: "check",
                                            input { r#type: "checkbox", disabled: p.payment_id.is_some(), checked: selected.read().contains(&p.id),
                                                aria_label: "Selecionar para pagar",
                                                onchange: { let id = p.id.clone(); move |e: FormEvent| { let mut s = selected.write(); if e.checked() { s.push(id.clone()) } else { s.retain(|x| *x != id) } } } }
                                            strong { "{p.quantity}× {p.description}" }
                                        }
                                        span { "{brl(p.unit_cost * p.quantity as f64)}" }
                                    }
                                    if let Some(n) = p.os_number { p { class: "muted", "OS #{n} · {p.client_name.clone().unwrap_or_default()}" } }
                                    if p.payment_id.is_some() { p { class: "ok", "Pago ao fornecedor" } }
                                    div { class: "row",
                                        label { "Situação"
                                            select { value: "{p.status}",
                                                onchange: { let p = p.clone(); move |e: FormEvent| { let mut p = p.clone(); p.status = e.value(); update(p) } },
                                                for (k, l) in PART_STATUS { option { value: k, "{l}" } }
                                                option { value: "canceled", "Cancelar" }
                                            }
                                        }
                                        label { "Fornecedor"
                                            select { value: p.supplier_id.clone().unwrap_or_default(),
                                                onchange: { let p = p.clone(); move |e: FormEvent| { let mut p = p.clone(); p.supplier_id = Some(e.value()).filter(|v| !v.is_empty()); update(p) } },
                                                option { value: "", "—" }
                                                for s in sups.iter() { option { value: "{s.id}", "{s.name}" } }
                                            }
                                        }
                                        if let Some(phone) = p.supplier_phone.as_ref().filter(|_| p.status == "requested") {
                                            a { class: "btn", target: "_blank", rel: "noopener noreferrer",
                                                href: supplier_wa(phone, p),
                                                "Pedir no WhatsApp" }
                                        }
                                    }
                                }
                            }
                        }
                        if !selected.read().is_empty() {
                            div { class: "card actions sticky-bottom",
                                span { "Pagar {brl(total)} ao fornecedor com" }
                                select { value: method(), onchange: move |e| method.set(e.value()),
                                    for (k, l) in METHODS { option { value: k, "{l}" } }
                                }
                                button { onclick: pay, "Registrar pagamento" }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn supplier_wa(phone: &str, p: &PartOrder) -> String {
    let text = format!("Olá! Gostaria de pedir: {}x {}", p.quantity, p.description);
    format!("https://wa.me/{}?text={}", wa_phone(phone), url_encode(&text))
}

#[cfg(test)]
mod board_tests {
    #[test]
    fn idade() {
        assert_eq!(super::age_days("2026-12-06T10:00:00+00:00", "2026-12-13"), 7);
        assert_eq!(super::age_days("2026-12-14T10:00:00+00:00", "2026-12-13"), 0);
        assert_eq!(super::age_days("lixo", "2026-12-13"), 0);
    }
}
