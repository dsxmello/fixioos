//! Orçamentos, mesa de reparo e encomendas de peças.
use crate::api::{self, PAGE_SIZE};
use crate::models::*;
use crate::pay::{round2, METHODS};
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

/// Um orçamento recém-criado (número e link para a tela de sucesso).
#[server]
pub async fn quote_card(id: String) -> Result<QuoteCard, ServerFnError> {
    use crate::api::{db::*, sb::fail};
    check_id(&id)?;
    let rows: Vec<QuoteCard> = Db::new().await?.get("service_orders", &[
        ("select", "id,os_number,client_name,client_phone,device_model,defect_reported,total_price,status,approved_by_client,public_token,updated_at".to_string()),
        ("id", format!("eq.{id}")),
    ]).await?;
    rows.into_iter().next().ok_or_else(|| fail("Orçamento não encontrado."))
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
    let mut list = use_resource(move || list_quotes(filter()));
    let mut created = use_signal(|| None::<QuoteCard>);
    let mut copied = use_signal(|| false);
    let base = use_resource(api::public_url);
    let nav = navigator();
    let mut new = use_signal(|| None::<NewOs>);
    // Peça a encomendar junto com o orçamento: (precisa, descrição, custo, fornecedor)
    let mut part = use_signal(|| (false, String::new(), 0.0f64, None::<String>));
    let suppliers = use_resource(|| crate::contacts::list_contacts("SUPPLIER".into()));
    let mut error = use_signal(|| None::<String>);
    let confirm = crate::ui::use_confirm();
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
            Ok(id) => {
                let (needs, desc, cost, sup) = part();
                if needs && !desc.trim().is_empty() {
                    if let Err(e) = create_part(desc, 1, cost, sup, Some(id.clone())).await {
                        // O orçamento já existe: avisa e segue para ele
                        document::eval(&format!("alert({});", serde_json::to_string(&format!("Orçamento criado, mas a peça não foi para Encomendas: {}. Adicione por lá.", crate::ui::clean_err(&e))).unwrap_or_default()));
                    }
                }
                part.set((false, String::new(), 0.0, None));
                match quote_card(id.clone()).await {
                    Ok(q) => { new.set(None); copied.set(false); created.set(Some(q)); list.restart(); }
                    Err(_) => { nav.push(Route::OsDetail { id }); }
                }
            }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let base_url = match &*base.read() { Some(Ok(b)) => b.clone(), _ => String::new() };

    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "Orçamentos" } p { class: "muted sub", "Crie um orçamento rápido, envie o link e, quando o cliente aprovar, a OS é gerada automaticamente." } }
            }
            button { class: "fab", aria_label: "Novo Orçamento", onclick: move |_| new.set(Some(NewOs::default())),
                span { class: "icon", aria_hidden: "true", "add" } span { "Novo Orçamento" } }
            if let Some(q) = created() {
                div { class: "modal-scrim", onclick: move |_| created.set(None) }
                div { class: "card form sheet quote-done", role: "dialog", aria_modal: "true", aria_label: "Orçamento criado",
                    span { class: "done-icon", aria_hidden: "true", span { class: "icon", "check_circle" } }
                    h2 { "Orçamento #{q.os_number.unwrap_or_default()} criado!" }
                    p { class: "muted small", "Envie o link para o cliente. Quando ele aprovar, a OS é gerada automaticamente com " strong { "este mesmo link" } "." }
                    if let Some(tk) = q.public_token.clone().filter(|_| !base_url.is_empty()) {
                        div { class: "link-box",
                            span { class: "icon accent", aria_hidden: "true", "link" }
                            span { class: "mono", "{base_url}/tracking/{tk}" }
                            button { r#type: "button", class: "tonal small", onclick: {
                                    let url = format!("{base_url}/tracking/{tk}");
                                    move |_| { document::eval(&format!("navigator.clipboard.writeText({})", serde_json::to_string(&url).unwrap_or_default())); copied.set(true); }
                                },
                                span { class: "icon", aria_hidden: "true", if copied() { "check" } else { "content_copy" } } if copied() { " Copiado" } else { " Copiar" } }
                        }
                    }
                    div { class: "actions",
                        if let Some(phone) = q.client_phone.as_ref().filter(|p| !p.is_empty() && !base_url.is_empty()) {
                            a { class: "btn", target: "_blank", rel: "noopener noreferrer",
                                href: "https://wa.me/{wa_phone(phone)}?text={url_encode(&share_message(&base_url, &q))}",
                                span { class: "icon", aria_hidden: "true", "chat" } " Enviar no WhatsApp" }
                        }
                        button { r#type: "button", class: "secondary", onclick: move |_| { created.set(None); new.set(Some(NewOs::default())); }, "Criar Outro" }
                    }
                    div { class: "actions",
                        Link { class: "link", to: Route::OsDetail { id: q.id.clone() }, "Ver orçamento" }
                        button { r#type: "button", class: "link", onclick: move |_| created.set(None), "Fechar" }
                    }
                }
            }
            if let Some(os) = new() {
                div { class: "modal-scrim", onclick: move |_| new.set(None) }
                form { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Novo orçamento", onsubmit: create,
                    h2 { "Novo Orçamento" }
                    div { class: "row",
                        Field { label: "Cliente *", required: true, value: os.client_name.clone(), on_input: move |v| new.write().as_mut().unwrap().client_name = v }
                        Field { label: "WhatsApp", kind: "tel", value: os.client_phone.clone(), on_input: move |v| new.write().as_mut().unwrap().client_phone = v }
                    }
                    Field { label: "Aparelho / Modelo *", required: true, value: os.device_model.clone(), on_input: move |v| new.write().as_mut().unwrap().device_model = v }
                    Money { label: "Valor para o cliente (R$)", value: os.manual_price, on_input: move |v| new.write().as_mut().unwrap().manual_price = v }
                    crate::calc::PriceCalc { on_apply: move |v| new.write().as_mut().unwrap().manual_price = v }
                    Area { label: "Defeito / serviço *", value: os.defect_reported.clone(), on_input: move |v| new.write().as_mut().unwrap().defect_reported = v }
                    div { class: "part-box",
                        label { class: "check",
                            input { r#type: "checkbox", checked: part().0,
                                onchange: { let dev = os.device_model.clone(); move |e: FormEvent| { let mut p = part.write(); p.0 = e.checked(); if p.1.is_empty() && !dev.is_empty() { p.1 = format!("Tela {dev}"); } } } }
                            span { strong { "Precisa encomendar peça" } br {} small { class: "muted", "A peça vai para Encomendas → A pedir. O cliente não vê." } }
                        }
                        if part().0 {
                            div { class: "row",
                                Field { label: "Peça", value: part().1, on_input: move |v| part.write().1 = v }
                                Money { label: "Quanto você paga (R$)", value: part().2, on_input: move |v| part.write().2 = v }
                            }
                            label { "Fornecedor"
                                select { onchange: move |e| part.write().3 = Some(e.value()).filter(|v| !v.is_empty()),
                                    option { value: "", "Escolher depois" }
                                    if let Some(Ok(list)) = &*suppliers.read() {
                                        for s in list.iter() { option { key: "{s.id}", value: "{s.id}", "{s.name}" } }
                                    }
                                }
                            }
                            if os.manual_price > 0.0 && part().2 > 0.0 {
                                p { class: "small muted",
                                    "Cliente paga {brl(os.manual_price)} · peça {brl(part().2)} · "
                                    span { class: if os.manual_price - part().2 >= 0.0 { "pos" } else { "neg" }, "sobra {brl(os.manual_price - part().2)}" } }
                            }
                        }
                    }
                    div { class: "row",
                        Field { label: "Prazo Estimado - Opcional", value: os.estimated_time.clone(), on_input: move |v| new.write().as_mut().unwrap().estimated_time = v }
                        Field { label: "Garantia - Opcional", value: os.warranty.clone(), on_input: move |v| new.write().as_mut().unwrap().warranty = v }
                    }
                    Area { label: "Mensagem para o cliente - Opcional", value: os.public_notes.clone(), on_input: move |v| new.write().as_mut().unwrap().public_notes = v }
                    ErrorMsg { error: error() }
                    div { class: "actions",
                        button { r#type: "submit", "Criar orçamento" }
                        button { r#type: "button", class: "secondary", onclick: move |_| new.set(None), "Cancelar" }
                    }
                }
            }
            if new().is_none() { ErrorMsg { error: error() } }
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
                            li { key: "{q.id}", class: "card quote-card",
                                div { class: "between",
                                    span { class: "cat-pill", "OS #{q.os_number.unwrap_or_default()}" }
                                    strong { class: "price", "{brl(q.total_price)}" }
                                }
                                Link { class: "quote-title", to: Route::OsDetail { id: q.id.clone() }, strong { "{q.client_name}" } }
                                p { class: "quote-device", span { class: "icon", aria_hidden: "true", "smartphone" } "{q.device_model}" }
                                if let Some(d) = q.defect_reported.as_ref().filter(|d| !d.trim().is_empty()) { p { class: "muted small clamp2", "{d}" } }
                                div { class: "card-actions",
                                if filter() == "waiting" && !base_url.is_empty() {
                                    if let Some(phone) = q.client_phone.as_ref().filter(|p| !p.trim().is_empty()) {
                                        a { class: "btn secondary small grow", target: "_blank", rel: "noopener noreferrer",
                                            href: "https://wa.me/{wa_phone(phone)}?text={url_encode(&share_message(&base_url, q))}",
                                            span { class: "icon", aria_hidden: "true", "chat" } "Enviar" }
                                    }
                                }
                                    if let Some(tk) = q.public_token.clone().filter(|_| !base_url.is_empty()) {
                                        button { r#type: "button", class: "round", title: "Copiar link do orçamento", aria_label: "Copiar link do orçamento #{q.os_number.unwrap_or_default()}",
                                            onclick: {
                                                let url = format!("{base_url}/tracking/{tk}");
                                                move |_| { document::eval(&format!("navigator.clipboard.writeText({})", serde_json::to_string(&url).unwrap_or_default())); }
                                            },
                                            span { class: "icon", aria_hidden: "true", "content_copy" } }
                                    }
                                    Link { class: "round", to: Route::OsDetail { id: q.id.clone() }, title: "Editar orçamento", aria_label: "Editar orçamento #{q.os_number.unwrap_or_default()}",
                                        span { class: "icon", aria_hidden: "true", "edit" } }
                                    if filter() != "approved" {
                                        button { r#type: "button", class: "round danger", title: "Excluir orçamento", aria_label: "Excluir orçamento #{q.os_number.unwrap_or_default()}",
                                            onclick: {
                                                let (id, text) = (q.id.clone(), format!("Excluir o orçamento de {} ({})? Esta ação não pode ser desfeita.", q.client_name, q.device_model));
                                                move |_| {
                                                    let id = id.clone();
                                                    confirm.delete("Excluir orçamento", text.clone(), move || {
                                                        let id = id.clone();
                                                        spawn(async move {
                                                            match api::delete_service_order(id).await {
                                                                Ok(()) => { error.set(None); list.restart(); }
                                                                Err(e) => error.set(Some(crate::ui::clean_err(&e))),
                                                            }
                                                        });
                                                    });
                                                }
                                            },
                                            span { class: "icon", aria_hidden: "true", "delete" } }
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
        "Reprovado" => ("block", "dot-err"),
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
        for s in BOARD.iter().chain(["Reprovado"].iter()) {
            all.extend(api::list_service_orders(String::new(), s.to_string(), 0).await?);
        }
        Ok::<_, ServerFnError>(all)
    });
    let mut error = use_signal(|| None::<String>);
    let mut late_only = use_signal(|| false);
    let mut search = use_signal(String::new);
    let mut tech = use_signal(String::new);
    let mut show_rejected = use_signal(|| false);
    let mut dragging = use_signal(|| None::<String>);
    let mut over = use_signal(|| None::<&'static str>);
    let confirm = crate::ui::use_confirm();
    // Reprovar ou tirar uma OS de Entregue pede confirmação, como no TS
    let move_to = move |(id, to): (String, String)| {
        let card = match &*data.peek() {
            Some(Ok(all)) => all.iter().find(|o| o.id == id).map(|o| (o.status.clone(), o.os_number.unwrap_or_default(), o.client_name.clone())),
            _ => None,
        };
        let target = to.clone();
        let go = move || {
            let (id, to) = (id.clone(), target.clone());
            spawn(async move {
                match api::change_status(id, to).await {
                    Ok(()) => data.restart(),
                    Err(e) => error.set(Some(crate::ui::clean_err(&e))),
                }
            });
        };
        match card {
            Some((from, _, _)) if from == to => {}
            Some((_, n, client)) if to == "Reprovado" => confirm.ask("Reprovar esta OS?",
                format!("A OS #{n} de {client} será marcada como Reprovada e arquivada na coluna final."), "Reprovar OS", crate::ui::Tone::Warning, go),
            Some((from, n, _)) if from == "Entregue" => confirm.ask("OS já entregue",
                format!("A OS #{n} já foi entregue ao cliente. Deseja realmente movê-la para \"{to}\"?"), "Mover assim mesmo", crate::ui::Tone::Warning, go),
            _ => go(),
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
                    let mut techs: Vec<String> = all.iter().filter_map(|o| o.technician.clone()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
                    techs.sort();
                    techs.dedup();
                    let shown: Vec<_> = all.iter()
                        .filter(|o| tech().is_empty() || o.technician.as_deref().map(str::trim) == Some(tech().as_str()))
                        .filter(|o| !late_only() || (!matches!(o.status.as_str(), "Entregue" | "Reprovado") && age_days(&o.created_at, &today) >= 7))
                        .filter(|o| q.is_empty() || o.client_name.to_lowercase().contains(&q) || o.device_model.to_lowercase().contains(&q) || o.os_number.is_some_and(|n| n.to_string() == q))
                        .cloned().collect();
                    let rejected = shown.iter().filter(|o| o.status == "Reprovado").count();
                    rsx! {
                        if !techs.is_empty() {
                            label { class: "tech-filter",
                                span { class: "icon", aria_hidden: "true", "engineering" }
                                select { aria_label: "Filtrar por técnico", value: tech, onchange: move |e| tech.set(e.value()),
                                    option { value: "", "Todos os técnicos" }
                                    for t in techs.iter() { option { key: "{t}", value: "{t}", "{t}" } }
                                }
                            }
                        }
                        div { class: if dragging.read().is_some() { "board is-dragging" } else { "board" },
                            for col in BOARD.iter().copied().chain(["Reprovado"]) {
                                if col == "Reprovado" && !show_rejected() {
                                    button { key: "{col}", r#type: "button", class: "column collapsed", title: "Expandir coluna Reprovado", aria_label: "Expandir coluna Reprovado ({rejected})",
                                        onclick: move |_| show_rejected.set(true),
                                        span { class: "icon", aria_hidden: "true", "block" }
                                        span { class: "vertical", "Reprovado" }
                                        span { class: "count", "{rejected}" }
                                    }
                                } else {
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
                                                if let Some(id) = dragging.take() { move_to((id, col.to_string())); }
                                            },
                                            div { class: "col-head",
                                                span { class: "dot {dot}" }
                                                span { class: "icon", aria_hidden: "true", "{icon}" }
                                                h2 { "{col}" }
                                                for n in std::iter::once(cards.len()) { span { key: "{n}", class: "count bump", "{n}" } }
                                                if col == "Reprovado" {
                                                    button { r#type: "button", class: "round", title: "Recolher coluna", aria_label: "Recolher coluna", onclick: move |_| show_rejected.set(false),
                                                        span { class: "icon", aria_hidden: "true", "close_fullscreen" } }
                                                }
                                            }
                                            if cards.is_empty() { p { class: "muted col-empty", "Nenhuma OS" } }
                                            for os in cards {
                                                {
                                                    let age = age_days(&os.created_at, &today);
                                                    let age_class = if matches!(col, "Entregue" | "Reprovado") { "" } else if age >= 7 { "age-red" } else if age >= 3 { "age-yellow" } else { "" };
                                                    rsx! {
                                                        div { key: "{os.id}", class: if dragging.read().as_deref() == Some(os.id.as_str()) { "card board-card dragging {age_class}" } else { "card board-card {age_class}" }, draggable: "true",
                                                            ondragstart: { let id = os.id.clone(); move |_| dragging.set(Some(id.clone())) },
                                                            ondragend: move |_| { over.set(None); dragging.set(None); },
                                                            div { class: "between",
                                                                span { class: "os-num", "#{os.os_number.unwrap_or_default()}" }
                                                                if !age_class.is_empty() { span { class: "age-pill", "{age}d" } }
                                                            }
                                                            Link { class: "board-link", to: Route::OsDetail { id: os.id.clone() }, strong { "{os.device_model}" } }
                                                            span { class: "os-client clamp", "{os.client_name}" }
                                                            div { class: "between",
                                                                if os.total_price > 0.0 { span { class: "os-price", "{brl(os.total_price)}" } } else { span {} }
                                                                span { class: "card-flags",
                                                                    if os.status == "Pago" { span { class: "icon flag-ok", role: "img", aria_label: "OS paga", title: "OS paga", "paid" } }
                                                                    if os.pending_parts() { span { class: "icon flag-warn", role: "img", aria_label: "Peça de encomenda pendente", title: "Peça de encomenda pendente", "local_shipping" } }
                                                                    if os.approved_by_client == Some(true) { span { class: "icon flag-ok2", role: "img", aria_label: "Orçamento aprovado pelo cliente", title: "Orçamento aprovado pelo cliente", "check_circle" } }
                                                                }
                                                            }
                                                            if col != "Entregue" {
                                                                select { class: "move", aria_label: "Mover OS #{os.os_number.unwrap_or_default()}", value: "",
                                                                    onchange: { let id = os.id.clone(); move |e: FormEvent| { if !e.value().is_empty() { move_to((id.clone(), e.value())); } } },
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
    pub device_model: Option<String>,
    pub is_relevant: Option<bool>,
}


#[server]
pub async fn list_part_orders() -> Result<Vec<PartOrder>, ServerFnError> {
    let rows: Vec<PartOrder> = crate::api::db::Db::new().await?
        .get("part_orders_list", &[
            ("select", "id,os_id,supplier_id,description,quantity,unit_cost,total_cost,status,payment_id,os_number,client_name,supplier_name,supplier_phone,device_model,is_relevant".into()),
            ("status", "neq.canceled".into()),
            ("or", "(status.neq.received,payment_id.is.null)".into()),
            ("order", "created_at.asc".into()),
        ])
        .await?;
    Ok(rows.into_iter().filter(|p| p.is_relevant != Some(false)).collect())
}

#[server]
pub async fn update_part(id: String, status: String, supplier_id: Option<String>, unit_cost: f64, quantity: i64) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    if !matches!(status.as_str(), "requested" | "ordered" | "received" | "canceled") || !money_ok(unit_cost) || !(1..=10_000).contains(&quantity) {
        return Err(fail("Dados inválidos."));
    }
    if let Some(s) = &supplier_id {
        check_id(s)?;
    }
    Db::new().await?.patch("part_orders", &id, &serde_json::json!({ "status": status, "supplier_id": supplier_id, "unit_cost": unit_cost, "quantity": quantity })).await
}

/// "Pedir no WhatsApp": marca as peças como pedidas a este fornecedor, de uma vez.
#[server]
pub async fn order_parts(ids: Vec<String>, supplier_id: String) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    if ids.is_empty() || ids.len() > 200 {
        return Err(fail("Escolha as peças."));
    }
    for id in ids.iter().chain([&supplier_id]) {
        check_id(id)?;
    }
    Db::new().await?
        .patch_where("part_orders", &[("id", format!("in.({})", ids.join(","))), ("status", "eq.requested".into())],
            &serde_json::json!({ "status": "ordered", "supplier_id": supplier_id }))
        .await
}

#[server]
pub async fn create_part(description: String, quantity: i64, unit_cost: f64, supplier_id: Option<String>, os_id: Option<String>) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    if description.trim().is_empty() || !text_ok(&description, 200) || !(1..=10_000).contains(&quantity) || !money_ok(unit_cost) {
        return Err(fail("Preencha a peça, quantidade e custo."));
    }
    for id in supplier_id.iter().chain(os_id.iter()) {
        check_id(id)?;
    }
    let db = Db::new().await?;
    db.insert::<serde_json::Value>("part_orders", &serde_json::json!({
        "user_id": db.tenant().await?, "os_id": os_id, "description": description.trim(), "quantity": quantity,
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

/// Próximo passo da peça ao tocar no círculo (igual ao TypeScript).
pub fn next_part_status(s: &str) -> Option<&'static str> {
    match s {
        "requested" => Some("ordered"),
        "ordered" => Some("received"),
        _ => None,
    }
}

/// Dívidas por fornecedor: peças pedidas ou recebidas, ainda não pagas, com custo.
/// Retorna (fornecedor, nome, ids, total), sem fornecedor por último.
pub fn part_debts(items: &[PartOrder]) -> Vec<(Option<String>, String, Vec<String>, f64)> {
    let mut out: Vec<(Option<String>, String, Vec<String>, f64)> = vec![];
    for p in items.iter().filter(|p| p.payment_id.is_none() && (p.status == "ordered" || p.status == "received")) {
        let cost = p.total_cost.unwrap_or(p.unit_cost * p.quantity as f64);
        if cost <= 0.0 {
            continue;
        }
        match out.iter_mut().find(|d| d.0 == p.supplier_id) {
            Some(d) => { d.2.push(p.id.clone()); d.3 = round2(d.3 + cost); }
            None => out.push((p.supplier_id.clone(), p.supplier_name.clone().unwrap_or_else(|| "Sem fornecedor".into()), vec![p.id.clone()], round2(cost))),
        }
    }
    out.sort_by_key(|d| d.0.is_none());
    out
}

#[component]
pub fn Parts() -> Element {
    let mut list = use_resource(list_part_orders);
    let suppliers = use_resource(|| crate::contacts::list_contacts("SUPPLIER".into()));
    let me = use_resource(crate::layout::me);
    let mut desc = use_signal(String::new);
    let mut cost = use_signal(String::new);
    let mut editing = use_signal(|| None::<PartOrder>);
    let mut pay_for = use_signal(|| None::<(String, Vec<PartOrder>, f64)>);
    let mut method = use_signal(|| "pix".to_string());
    let mut wa_open = use_signal(|| false);
    let mut wa_supplier = use_signal(String::new);
    let mut arrived_open = use_signal(|| false);
    // Aviso com "Desfazer" depois de mudar o status (o número evita esconder um aviso mais novo)
    let mut undo = use_signal(|| None::<(u32, String, Option<PartOrder>)>);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let confirm = crate::ui::use_confirm();

    let save = move |p: PartOrder| async move {
        match update_part(p.id, p.status, p.supplier_id, p.unit_cost, p.quantity).await {
            Ok(()) => { error.set(None); list.restart(); true }
            Err(e) => { error.set(Some(crate::ui::clean_err(&e))); false }
        }
    };
    let mut notify = move |text: String, before: Option<PartOrder>| {
        let n = undo.peek().as_ref().map_or(0, |u| u.0) + 1;
        undo.set(Some((n, text, before)));
        spawn(async move {
            let _ = document::eval("await new Promise(r => setTimeout(r, 6000)); return 1;").await;
            if undo.peek().as_ref().map(|u| u.0) == Some(n) { undo.set(None); }
        });
    };
    let advance = move |p: PartOrder| {
        let Some(next) = next_part_status(&p.status) else { return };
        let before = p.clone();
        let mut after = p.clone();
        after.status = next.into();
        spawn(async move {
            if save(after).await {
                let text = match (next, before.os_number) {
                    ("received", Some(n)) => format!("{}: recebida. A OS #{n} volta para a bancada quando todas chegarem.", before.description),
                    ("received", None) => format!("{}: recebida.", before.description),
                    _ => format!("{}: marcada como pedida.", before.description),
                };
                notify(text, Some(before));
            }
        });
    };
    let add = move |e: FormEvent| async move {
        e.prevent_default();
        if desc().trim().is_empty() || busy() { return; }
        busy.set(true);
        let c = parse_money(&cost()).max(0.0);
        match create_part(desc(), 1, c, None, None).await {
            Ok(()) => { desc.set(String::new()); cost.set(String::new()); error.set(None); list.restart(); }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
        busy.set(false);
        document::eval("document.getElementById('fx-new-part')?.focus()");
    };
    let pay = move |_| async move {
        let Some((_, parts, total)) = pay_for() else { return };
        busy.set(true);
        match pay_supplier(parts.iter().map(|p| p.id.clone()).collect(), method()).await {
            Ok(()) => { pay_for.set(None); error.set(None); list.restart(); notify(format!("Pagamento de {} registrado no caixa.", brl(total)), None); }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
        busy.set(false);
    };

    let sups = match &*suppliers.read() { Some(Ok(s)) => s.clone(), _ => vec![] };
    let with_phone: Vec<_> = sups.iter().filter(|s| s.phone.as_deref().is_some_and(|p| !p.trim().is_empty())).cloned().collect();
    let store = match &*me.read() { Some(Ok(m)) => m.store.clone(), _ => String::new() };
    let items = match &*list.read() { Some(Ok(i)) => i.clone(), _ => vec![] };
    let debts = part_debts(&items);
    let owed: f64 = debts.iter().map(|d| d.3).sum();
    let count = |s: &str| items.iter().filter(|p| p.status == s).count();
    let to_request: Vec<PartOrder> = items.iter().filter(|p| p.status == "requested").cloned().collect();

    let row = move |p: PartOrder| {
        let next = next_part_status(&p.status);
        let (cls, icon) = match p.status.as_str() { "received" => ("tick done", "check"), "ordered" => ("tick going", "local_shipping"), _ => ("tick", "check") };
        let context = match p.os_number {
            Some(n) => [Some(format!("OS #{n}")), p.client_name.clone(), p.device_model.clone()].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
            None => "Para estoque".into(),
        };
        let paid = p.payment_id.is_some();
        rsx! {
            div { key: "{p.id}", class: "todo-row",
                button { class: "{cls}", disabled: next.is_none(),
                    aria_label: if next == Some("ordered") { "Marcar como pedida: {p.description}" } else if next.is_some() { "Marcar como recebida: {p.description}" } else { "Recebida" },
                    onclick: { let p = p.clone(); move |_| advance(p.clone()) },
                    span { class: "icon", aria_hidden: "true", "{icon}" } }
                div { class: "todo-text",
                    p { class: if p.status == "received" { "strike" } else { "" },
                        if p.quantity > 1 { span { class: "accent", "{p.quantity}× " } }
                        "{p.description}" }
                    small { class: "muted", "{context}" if let Some(s) = &p.supplier_name { " · {s}" } if paid { " · pago" } }
                }
                label { class: if p.unit_cost > 0.0 { "cost-field" } else { "cost-field empty" },
                    span { aria_hidden: "true", "R$" }
                    input { inputmode: "decimal", placeholder: "0,00", disabled: paid, aria_label: "Custo de {p.description}",
                        value: if p.unit_cost > 0.0 { format!("{:.2}", p.unit_cost).replace('.', ",") } else { String::new() },
                        onfocus: move |_| { document::eval("document.activeElement?.select?.()"); },
                        onkeydown: move |e| { if e.key() == Key::Enter { document::eval("document.activeElement?.blur()"); } },
                        onchange: { let p = p.clone(); move |e: FormEvent| {
                            let v = parse_money(&e.value()).max(0.0);
                            if (v - p.unit_cost).abs() >= 0.005 { let mut p = p.clone(); p.unit_cost = v; spawn(async move { save(p).await; }); }
                        } } }
                }
                button { class: "round", title: "Mais opções", aria_label: "Mais opções de {p.description}", onclick: { let p = p.clone(); move |_| editing.set(Some(p.clone())) },
                    span { class: "icon", aria_hidden: "true", "more_vert" } }
            }
        }
    };

    rsx! {
        main { class: "page wide parts-page",
            header { class: "page-head",
                div { h1 { "Encomendas" }
                    p { class: "muted sub", "Peças para pedir, a caminho e o que falta pagar aos fornecedores." }
                }
            }
            div { class: "parts-layout",
                div { class: "parts-main",
                    form { class: "quick-add", onsubmit: add,
                        div { class: "searchbar",
                            span { class: "icon", aria_hidden: "true", "add" }
                            input { id: "fx-new-part", placeholder: "Adicionar peça… (ex.: Tela iPhone 11)", aria_label: "Nova peça", maxlength: 200, value: desc, oninput: move |e| desc.set(e.value()) }
                        }
                        input { class: "cost", inputmode: "decimal", placeholder: "R$ custo", aria_label: "Custo da nova peça", value: cost, oninput: move |e| cost.set(e.value()) }
                        button { r#type: "submit", aria_label: "Adicionar", disabled: desc().trim().is_empty() || busy(),
                            span { class: "icon", aria_hidden: "true", if busy() { "hourglass_top" } else { "arrow_upward" } } }
                    }
                    ErrorMsg { error: error() }
                    match &*list.read() {
                        None => rsx! { div { class: "card skeleton" } },
                        Some(Err(e)) => rsx! { p { class: "error", "Não foi possível carregar as encomendas. {crate::ui::clean_err(&e)}" } },
                        Some(Ok(all)) if all.is_empty() => rsx! {
                            div { class: "empty-state card",
                                span { class: "icon", aria_hidden: "true", "checklist" }
                                h3 { "Nenhuma peça na lista" }
                                p { "Adicione uma peça acima, ou marque a peça como encomenda na OS — ela aparece aqui sozinha." }
                            }
                        },
                        Some(Ok(all)) => rsx! {
                            if !to_request.is_empty() {
                                section { class: "todo-sec",
                                    div { class: "sec-head",
                                        h2 { "Para pedir " span { class: "count", "{to_request.len()}" } }
                                        small { class: "muted hint", "toque no círculo quando pedir" }
                                        if !with_phone.is_empty() {
                                            button { r#type: "button", class: "text-btn", onclick: { let first = with_phone[0].id.clone(); move |_| { wa_supplier.set(first.clone()); wa_open.set(true); } },
                                                span { class: "icon", aria_hidden: "true", "chat" } "Pedir no WhatsApp" }
                                        }
                                    }
                                    div { class: "card flush", for p in to_request.iter().cloned() { {row(p)} } }
                                }
                            }
                            if all.iter().any(|p| p.status == "ordered") {
                                section { class: "todo-sec",
                                    div { class: "sec-head",
                                        h2 { "A caminho " span { class: "count", "{count(\"ordered\")}" } }
                                        small { class: "muted hint", "toque no círculo quando chegar" }
                                    }
                                    div { class: "card flush", for p in all.iter().filter(|p| p.status == "ordered").cloned() { {row(p)} } }
                                }
                            }
                            if all.iter().any(|p| p.status == "received") {
                                section { class: "todo-sec",
                                    div { class: "sec-head",
                                        button { r#type: "button", class: "sec-toggle", aria_expanded: arrived_open(), onclick: move |_| arrived_open.toggle(),
                                            span { class: if arrived_open() { "icon chev open" } else { "icon chev" }, aria_hidden: "true", "chevron_right" }
                                            h2 { "Chegaram " span { class: "count", "{count(\"received\")}" } }
                                        }
                                    }
                                    if arrived_open() {
                                        div { class: "card flush", for p in all.iter().filter(|p| p.status == "received").cloned() { {row(p)} } }
                                    }
                                }
                            }
                        },
                    }
                }
                aside { class: "parts-side",
                    div { class: "parts-kpis",
                        div { class: "card kpi", span { class: "muted small", "Para pedir" } strong { "{count(\"requested\")}" } }
                        div { class: "card kpi", span { class: "muted small", "A caminho" } strong { "{count(\"ordered\")}" } }
                        div { class: "card kpi", span { class: "muted small", "A pagar" } strong { class: if owed > 0.0 { "warn" } else { "" }, "{brl(owed)}" } }
                    }
                    if !debts.is_empty() {
                        section { class: "todo-sec",
                            div { class: "sec-head", h2 { "A pagar" } strong { class: "push", "{brl(owed)}" } }
                            div { class: "card flush",
                                for (sid, name, ids, total) in debts.clone() {
                                    div { key: "{name}", class: "todo-row",
                                        span { class: "icon tile", aria_hidden: "true", "store" }
                                        div { class: "todo-text",
                                            p { "{name}" }
                                            small { class: "muted", "{ids.len()} peça(s)" if sid.is_none() { " · escolha o fornecedor no ⋮ de cada peça" } }
                                        }
                                        strong { class: "todo-cost", "{brl(total)}" }
                                        if sid.is_some() {
                                            button { class: "small", onclick: {
                                                let (name, parts) = (name.clone(), items.iter().filter(|p| ids.contains(&p.id)).cloned().collect::<Vec<_>>());
                                                move |_| { method.set("pix".into()); pay_for.set(Some((name.clone(), parts.clone(), total))) }
                                            }, "Pagar" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some((n, text, before)) = undo() {
                div { key: "{n}", class: "snackbar", role: "status",
                    span { "{text}" }
                    if let Some(b) = before {
                        button { r#type: "button", class: "text-btn", onclick: move |_| { undo.set(None); let b = b.clone(); spawn(async move { save(b).await; }); }, "Desfazer" }
                    }
                }
            }
            if let Some(p) = editing() {
                div { class: "modal-scrim", onclick: move |_| editing.set(None) }
                div { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "{p.description}",
                    h2 { "{p.description}" }
                    if let Some(os) = p.os_id.clone() {
                        Link { class: "link-accent", to: Route::OsDetail { id: os }, "Abrir OS #{p.os_number.unwrap_or_default()} →" }
                    }
                    div { class: "qty-supplier",
                        crate::ui::Number { label: "Quantidade", value: p.quantity, on_input: move |v: i64| editing.write().as_mut().unwrap().quantity = v.max(1) }
                        label { "Fornecedor"
                            select { value: p.supplier_id.clone().unwrap_or_default(),
                                onchange: move |e| editing.write().as_mut().unwrap().supplier_id = Some(e.value()).filter(|v| !v.is_empty()),
                                option { value: "", "Sem fornecedor" }
                                for s in sups.iter() { option { value: "{s.id}", "{s.name}" } }
                            }
                        }
                    }
                    if sups.is_empty() { p { class: "muted small", "Cadastre fornecedores em Clientes e Fornecedores." } }
                    if p.payment_id.is_some() { p { class: "muted small", "Esta peça já foi paga ao fornecedor." } }
                    button { onclick: move |_| { if let Some(p) = editing.peek().clone() { spawn(async move { if save(p).await { editing.set(None); } }); } }, "Salvar" }
                    if p.payment_id.is_none() {
                        button { class: "link danger", onclick: move |_| {
                            let Some(p) = editing.peek().clone() else { return };
                            let text = if p.os_id.is_some() { "A peça deixa de ser encomenda na OS." } else { "A peça sai da lista." };
                            confirm.ask(format!("Remover \"{}\"?", p.description), text, "Remover", crate::ui::Tone::Danger, move || {
                                let mut p = p.clone();
                                editing.set(None);
                                p.status = "canceled".into();
                                spawn(async move { save(p).await; });
                            });
                        }, "Remover da lista" }
                    }
                }
            }
            if wa_open() {
                div { class: "modal-scrim", onclick: move |_| wa_open.set(false) }
                div { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Pedir no WhatsApp",
                    h2 { "Pedir no WhatsApp" }
                    label { "Fornecedor"
                        select { value: wa_supplier(), onchange: move |e| wa_supplier.set(e.value()),
                            for s in with_phone.iter() { option { value: "{s.id}", "{s.name}" } }
                        }
                    }
                    div { class: "parts-summary",
                        for o in to_request.iter() {
                            p { key: "{o.id}", "• {o.quantity}× {o.description}" if let Some(m) = o.device_model.as_ref().filter(|m| !m.is_empty()) { " ({m})" } }
                        }
                    }
                    p { class: "muted small", "Abre a conversa com a lista pronta e marca as peças como pedidas." }
                    if let Some(s) = with_phone.iter().find(|s| s.id == wa_supplier()) {
                        a { class: "btn wa-order", target: "_blank", rel: "noopener noreferrer",
                            href: supplier_wa(s.phone.as_deref().unwrap_or_default(), &store, &to_request),
                            onclick: {
                                let (sid, name, ids) = (s.id.clone(), s.name.clone(), to_request.iter().map(|p| p.id.clone()).collect::<Vec<_>>());
                                move |_| {
                                    let (sid, name, ids) = (sid.clone(), name.clone(), ids.clone());
                                    spawn(async move {
                                        match order_parts(ids.clone(), sid).await {
                                            Ok(()) => { wa_open.set(false); list.restart(); notify(format!("{} peça(s) marcadas como pedidas para {name}.", ids.len()), None); }
                                            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
                                        }
                                    });
                                }
                            },
                            span { class: "icon", aria_hidden: "true", "chat" } " Abrir WhatsApp" }
                    }
                }
            }
            if let Some((name, parts, total)) = pay_for() {
                div { class: "modal-scrim", onclick: move |_| pay_for.set(None) }
                div { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Pagar fornecedor",
                    h2 { "Pagar {name}" }
                    div { class: "parts-summary rows",
                        for o in parts.iter() {
                            div { key: "{o.id}",
                                span { if o.quantity > 1 { "{o.quantity}× " } "{o.description}" if let Some(n) = o.os_number { span { class: "muted", " · OS #{n}" } } }
                                strong { "{brl(o.total_cost.unwrap_or(o.unit_cost * o.quantity as f64))}" }
                            }
                        }
                    }
                    div { class: "pay-grid", role: "radiogroup", aria_label: "Forma de pagamento",
                        for (k, l) in METHODS {
                            button { r#type: "button", role: "radio", aria_checked: method() == k, class: if method() == k { "pay-opt active" } else { "pay-opt" }, onclick: move |_| method.set(k.into()),
                                span { class: "icon", aria_hidden: "true", match k { "pix" => "qr_code_scanner", "cash" => "payments", "debit" => "account_balance_wallet", _ => "add_card" } }
                                "{l}" }
                        }
                    }
                    p { class: "muted small", "Sai do caixa aberto como “Compra de Peças”, em um lançamento só." }
                    button { disabled: busy(), onclick: pay, if busy() { "Pagando…" } else { "Pagar {brl(total)}" } }
                }
            }
        }
    }
}

/// Mensagem do pedido ao fornecedor, igual à do TS.
fn supplier_wa(phone: &str, store: &str, parts: &[PartOrder]) -> String {
    let lines: Vec<String> = parts.iter()
        .map(|o| format!("• {}x {}{}", o.quantity, o.description, o.device_model.as_ref().filter(|m| !m.is_empty()).map(|m| format!(" ({m})")).unwrap_or_default()))
        .collect();
    let text = format!("Olá! Aqui é da {}. Gostaria de pedir:\n{}\n\nObrigado!", if store.is_empty() { "loja" } else { store }, lines.join("\n"));
    format!("https://wa.me/{}?text={}", wa_phone(phone), url_encode(&text))
}

#[cfg(test)]
mod parts_tests {
    use super::*;
    fn p(id: &str, sup: Option<&str>, status: &str, cost: f64, paid: bool) -> PartOrder {
        PartOrder { id: id.into(), os_id: None, supplier_id: sup.map(Into::into), description: "Tela".into(), quantity: 1, unit_cost: cost,
            total_cost: None, status: status.into(), payment_id: paid.then(|| "x".into()), os_number: None, client_name: None,
            supplier_name: sup.map(|s| s.to_uppercase()), supplier_phone: None, device_model: None, is_relevant: None }
    }
    #[test]
    fn dividas() {
        let d = part_debts(&[p("1", None, "ordered", 10.0, false), p("2", Some("a"), "received", 20.0, false), p("3", Some("a"), "ordered", 5.5, false),
            p("4", Some("a"), "requested", 9.0, false), p("5", Some("a"), "ordered", 9.0, true), p("6", Some("b"), "ordered", 0.0, false)]);
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].1.as_str(), d[0].2.len(), d[0].3), ("A", 2, 25.5));
        assert_eq!((d[1].0.as_deref(), d[1].1.as_str()), (None, "Sem fornecedor"));
        assert_eq!(next_part_status("requested"), Some("ordered"));
        assert_eq!(next_part_status("received"), None);
    }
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
