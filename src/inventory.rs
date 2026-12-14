//! Estoque (products) e catálogo de serviços (service_templates).
//! Edição grava só os campos desta tela: o resto da linha (fotos, variações…) fica intacto.
use crate::models::brl;
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Product {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub barcode: Option<String>,
    pub price_cost: Option<f64>,
    pub price_sell: Option<f64>,
    pub stock_quantity: Option<i64>,
    pub min_stock: Option<i64>,
    pub for_sale_pdv: Option<bool>,
    pub destination: Option<String>,
}

impl Product {
    pub fn low(&self) -> bool {
        self.stock_quantity.unwrap_or(0) <= self.min_stock.unwrap_or(0)
    }
}

#[server]
pub async fn list_products() -> Result<Vec<Product>, ServerFnError> {
    crate::api::db::Db::new().await?.get("products", &[("select", "*".into()), ("order", "name.asc".into())]).await
}

#[server]
pub async fn save_product(p: Product) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    use serde_json::json;
    let nums = [p.price_cost.unwrap_or(0.0), p.price_sell.unwrap_or(0.0)];
    if p.name.trim().is_empty() || !text_ok(&p.name, 200) {
        return Err(fail("Preencha o nome do produto."));
    }
    if nums.iter().any(|v| !money_ok(*v))
        || [p.stock_quantity, p.min_stock].iter().any(|q| !(0..=1_000_000).contains(&q.unwrap_or(0)))
        || !matches!(p.destination.as_deref(), None | Some("sale" | "test"))
    {
        return Err(fail("Valores inválidos."));
    }
    let db = Db::new().await?;
    let mut body = json!({
        "name": p.name.trim(), "category": opt(&p.category),
        "price_cost": nums[0], "price_sell": nums[1],
        "stock_quantity": p.stock_quantity.unwrap_or(0), "min_stock": p.min_stock.unwrap_or(0),
        "for_sale_pdv": p.for_sale_pdv.unwrap_or(true), "destination": p.destination.clone().unwrap_or_else(|| "sale".into()),
    });
    // Só manda o código quando preenchido: há bancos sem a coluna barcode (o TS também lê com select *).
    if p.barcode.as_deref().is_some_and(|b| !b.trim().is_empty()) {
        body["barcode"] = json!(opt(&p.barcode));
    }
    if p.id.is_empty() {
        body["user_id"] = json!(db.tenant().await?);
        db.insert::<serde_json::Value>("products", &body).await?;
    } else {
        db.patch("products", &p.id, &body).await?;
    }
    Ok(())
}

#[server]
pub async fn delete_product(id: String) -> Result<(), ServerFnError> {
    crate::api::db::Db::new().await?.delete("products", &id).await
}

#[component]
pub fn Inventory() -> Element {
    let mut list = use_resource(list_products);
    let mut search = use_signal(String::new);
    let mut only_low = use_signal(|| false);
    let mut editing = use_signal(|| None::<Product>);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let save = move |e: FormEvent| async move {
        e.prevent_default();
        let Some(p) = editing() else { return };
        busy.set(true);
        match save_product(p).await {
            Ok(()) => {
                editing.set(None);
                error.set(None);
                list.restart();
            }
            Err(err) => error.set(Some(crate::ui::clean_err(&err))),
        }
        busy.set(false);
    };
    let confirm = crate::ui::use_confirm();
    let remove = move |id: String| {
        confirm.delete("Excluir produto?", "Essa ação não pode ser desfeita.", move || {
            let id = id.clone();
            spawn(async move {
                match delete_product(id).await {
                    Ok(()) => {
                        editing.set(None);
                        list.restart();
                    }
                    Err(err) => error.set(Some(crate::ui::clean_err(&err))),
                }
            });
        });
    };
    let q = search().to_lowercase();
    let mut category = use_signal(String::new);

    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "Estoque" } p { class: "muted sub", "Controle de produtos, peças de reposição e acessórios." } }
            }
            button { class: "fab", aria_label: "Novo produto", onclick: move |_| editing.set(Some(Product { for_sale_pdv: Some(true), destination: Some("sale".into()), ..Default::default() })),
                span { class: "icon", aria_hidden: "true", "add" } span { "Novo Produto" } }
            if let Some(p) = editing() {
                div { class: "modal-scrim", onclick: move |_| editing.set(None) }
                form { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Produto", onsubmit: save,
                    h2 { if p.id.is_empty() { "Novo produto" } else { "Editar produto" } }
                    Field { label: "Nome *", required: true, value: p.name.clone(), on_input: move |v| editing.write().as_mut().unwrap().name = v }
                    div { class: "row",
                        Field { label: "Categoria", value: s(&p.category), on_input: move |v| editing.write().as_mut().unwrap().category = Some(v) }
                        Field { label: "Código de barras", value: s(&p.barcode), on_input: move |v| editing.write().as_mut().unwrap().barcode = Some(v) }
                    }
                    div { class: "row",
                        Money { label: "Preço de custo", value: p.price_cost.unwrap_or(0.0), on_input: move |v| editing.write().as_mut().unwrap().price_cost = Some(v) }
                        Money { label: "Preço de venda", value: p.price_sell.unwrap_or(0.0), on_input: move |v| editing.write().as_mut().unwrap().price_sell = Some(v) }
                    }
                    div { class: "row",
                        Number { label: "Quantidade", value: p.stock_quantity.unwrap_or(0), on_input: move |v| editing.write().as_mut().unwrap().stock_quantity = Some(v) }
                        Number { label: "Estoque mínimo", value: p.min_stock.unwrap_or(0), on_input: move |v| editing.write().as_mut().unwrap().min_stock = Some(v) }
                    }
                    div { class: "chips", role: "radiogroup",
                        for (k, label) in [("sale", "Venda"), ("test", "Peça de teste")] {
                            button { r#type: "button", role: "radio", aria_checked: p.destination.as_deref() == Some(k),
                                class: if p.destination.as_deref() == Some(k) { "chip active" } else { "chip" },
                                onclick: move |_| {
                                    let mut w = editing.write();
                                    let w = w.as_mut().unwrap();
                                    w.destination = Some(k.into());
                                    w.for_sale_pdv = Some(k == "sale");
                                },
                                "{label}"
                            }
                        }
                    }
                    ErrorMsg { error: error() }
                    div { class: "actions",
                        button { r#type: "submit", disabled: busy(), "Salvar" }
                        button { r#type: "button", class: "secondary", onclick: move |_| editing.set(None), "Cancelar" }
                        if !p.id.is_empty() {
                            button { r#type: "button", class: "link", onclick: move |_| remove(p.id.clone()), "Excluir" }
                        }
                    }
                }
            }
            if let Some(Ok(items)) = &*list.read() {
                {
                    let mut cats: Vec<String> = items.iter().filter_map(|p| p.category.clone()).filter(|c| !c.trim().is_empty()).collect();
                    cats.sort();
                    cats.dedup();
                    rsx! {
                        nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Categorias",
                            button { role: "tab", aria_selected: category().is_empty() && !only_low(), class: if category().is_empty() && !only_low() { "chip active" } else { "chip" },
                                onclick: move |_| { category.set(String::new()); only_low.set(false); }, "Todos" }
                            button { role: "tab", aria_selected: only_low(), class: if only_low() { "chip active" } else { "chip" },
                                onclick: move |_| { category.set(String::new()); only_low.set(true); }, "Estoque baixo" }
                            for c in cats {
                                button { key: "{c}", role: "tab", aria_selected: category() == c, class: if category() == c { "chip active" } else { "chip" },
                                    onclick: { let c = c.clone(); move |_| { category.set(c.clone()); only_low.set(false); } }, "{c}" }
                            }
                        }
                    }
                }
            }
            div { class: "searchbar",
                span { class: "icon", aria_hidden: "true", "search" }
                input { r#type: "search", placeholder: "Buscar por nome ou categoria...", aria_label: "Buscar",
                    value: search, oninput: move |e| search.set(e.value()) }
            }
            match &*list.read() {
                None => rsx! { crate::ui::Loading {} },
                Some(Err(err)) => rsx! { p { class: "error", "{err}" } },
                Some(Ok(items)) => {
                    let shown: Vec<&Product> = items.iter()
                        .filter(|p| !only_low() || p.low())
                        .filter(|p| category().is_empty() || p.category.as_deref() == Some(category().as_str()))
                        .filter(|p| q.is_empty() || [Some(&p.name), p.category.as_ref(), p.barcode.as_ref()]
                            .into_iter().flatten().any(|v| v.to_lowercase().contains(&q)))
                        .collect();
                    let value: f64 = items.iter().map(|p| p.price_cost.unwrap_or(0.0) * p.stock_quantity.unwrap_or(0).max(0) as f64).sum();
                    rsx! {
                        p { class: "muted", "{items.len()} produtos · valor em estoque (custo) {brl(value)}" }
                        ul { class: "product-grid",
                            for p in shown {
                                li { key: "{p.id}",
                                    button { class: "card product-card", onclick: { let p = p.clone(); move |_| editing.set(Some(p.clone())) },
                                        if p.for_sale_pdv == Some(false) { span { class: "test-badge", "Peça de Teste" } }
                                        div { class: "product-visual", span { class: "icon tile", aria_hidden: "true", "inventory_2" } }
                                        div { class: "product-info",
                                            strong { class: "clamp2", "{p.name}" }
                                            span { class: "os-client", "{p.category.clone().unwrap_or_else(|| \"Geral\".into())}" }
                                        }
                                        div { class: "product-foot",
                                            div { class: "between",
                                                span { class: "os-price", "{brl(p.price_sell.unwrap_or(0.0))}" }
                                                if p.price_cost.unwrap_or(0.0) > 0.0 { small { class: "muted", "Custo: {brl(p.price_cost.unwrap_or(0.0))}" } }
                                            }
                                            div { class: "between stock",
                                                span { class: "os-client", "Estoque:" }
                                                strong { class: if p.low() { "out" } else { "" }, "{p.stock_quantity.unwrap_or(0)} un" if p.low() { " · baixo" } }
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Template {
    #[serde(default)]
    pub id: String,
    pub line_name: Option<String>,
    pub device_name: String,
    pub service_name: String,
    pub price: Option<f64>,
    pub cash_price: Option<f64>,
    pub description: Option<String>,
    pub repair_time: Option<String>,
    pub location_type: Option<String>,
    pub has_freebie: Option<bool>,
    pub freebie_description: Option<String>,
    pub discount_percent: Option<f64>,
    pub public_price_mode: Option<String>,
}

const TEMPLATE_COLS: &str = "id,line_name,device_name,service_name,price,cash_price,description,repair_time,location_type,has_freebie,freebie_description,discount_percent,public_price_mode";

#[server]
pub async fn list_templates() -> Result<Vec<Template>, ServerFnError> {
    crate::api::db::Db::new().await?
        .get("service_templates", &[("select", TEMPLATE_COLS.into()), ("order", "line_name.asc,device_name.asc,service_name.asc".into())])
        .await
}

#[server]
pub async fn save_template(t: Template) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    use serde_json::json;
    if t.device_name.trim().is_empty() || t.service_name.trim().is_empty() {
        return Err(fail("Preencha o aparelho e o serviço."));
    }
    let texts = [&t.line_name, &t.repair_time, &t.freebie_description];
    if !text_ok(&t.device_name, 200) || !text_ok(&t.service_name, 200) || texts.iter().any(|v| !text_ok(v.as_deref().unwrap_or(""), 200))
        || !text_ok(t.description.as_deref().unwrap_or(""), 2000)
        || [t.price, t.cash_price].iter().any(|v| !money_ok(v.unwrap_or(0.0)))
        || !(0.0..=100.0).contains(&t.discount_percent.unwrap_or(0.0))
        || !matches!(t.location_type.as_deref(), None | Some("shop" | "both" | "local"))
        || !matches!(t.public_price_mode.as_deref(), None | Some("" | "from" | "consult" | "hidden"))
    {
        return Err(fail("Valores inválidos."));
    }
    let db = Db::new().await?;
    let body = json!({
        "line_name": opt(&t.line_name), "device_name": t.device_name.trim(), "service_name": t.service_name.trim(),
        "price": t.price.unwrap_or(0.0), "cash_price": t.cash_price, "description": opt(&t.description),
        "repair_time": opt(&t.repair_time), "location_type": t.location_type.clone().unwrap_or_else(|| "shop".into()),
        "has_freebie": t.has_freebie.unwrap_or(false), "freebie_description": opt(&t.freebie_description),
        "discount_percent": t.discount_percent.unwrap_or(0.0), "public_price_mode": opt(&t.public_price_mode),
    });
    if t.id.is_empty() {
        let mut body = body;
        body["user_id"] = json!(db.tenant().await?);
        db.insert::<serde_json::Value>("service_templates", &body).await?;
    } else {
        db.patch("service_templates", &t.id, &body).await?;
    }
    Ok(())
}

#[server]
pub async fn delete_template(id: String) -> Result<(), ServerFnError> {
    crate::api::db::Db::new().await?.delete("service_templates", &id).await
}

/// Filtros de uma linha (e opcionalmente de um modelo dentro dela). Linha vazia = serviços sem linha.
#[cfg(feature = "server")]
fn group_filters(tenant: &str, line: &str, model: Option<&str>) -> Vec<(&'static str, String)> {
    let mut f = vec![("user_id", format!("eq.{tenant}"))];
    if line.trim().is_empty() {
        f.push(("or", "(line_name.is.null,line_name.eq.\"\")".into()));
    } else {
        f.push(("line_name", format!("eq.{line}")));
    }
    if let Some(m) = model {
        f.push(("device_name", format!("eq.{m}")));
    }
    f
}

/// Renomeia uma linha inteira ou um modelo dentro dela (Editar Linha / Editar Modelo do TS).
#[server]
pub async fn rename_catalog_group(line: String, model: Option<String>, new_name: String) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    let new_name = new_name.trim().to_string();
    if new_name.is_empty() || !text_ok(&new_name, 200) || !text_ok(&line, 200) || !text_ok(model.as_deref().unwrap_or(""), 200) {
        return Err(fail("Nome inválido."));
    }
    let db = Db::new().await?;
    let tenant = db.tenant().await?;
    let body = if model.is_some() { serde_json::json!({ "device_name": new_name }) } else { serde_json::json!({ "line_name": new_name }) };
    db.patch_where("service_templates", &group_filters(&tenant, &line, model.as_deref()), &body).await
}

/// Exclui todos os serviços de uma linha ou de um modelo dela (Excluir Linha / Excluir Modelo do TS).
#[server]
pub async fn delete_catalog_group(line: String, model: Option<String>) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    if !text_ok(&line, 200) || !text_ok(model.as_deref().unwrap_or(""), 200) || model.as_deref().is_some_and(|m| m.trim().is_empty()) {
        return Err(fail("Nome inválido."));
    }
    let db = Db::new().await?;
    let tenant = db.tenant().await?;
    db.delete_where("service_templates", &group_filters(&tenant, &line, model.as_deref())).await
}

/// Linhas e modelos do catálogo, para renomear ou excluir em grupo.
#[component]
fn CatalogGroups(items: Vec<Template>, on_done: EventHandler<()>) -> Element {
    let mut error = use_signal(|| None::<String>);
    let mut groups: std::collections::BTreeMap<String, std::collections::BTreeMap<String, usize>> = Default::default();
    for t in &items {
        *groups.entry(t.line_name.clone().unwrap_or_default().trim().to_string()).or_default().entry(t.device_name.clone()).or_default() += 1;
    }
    let rename = move |line: String, model: Option<String>| async move {
        let cur = model.clone().unwrap_or_else(|| line.clone());
        let what = if model.is_some() { "Nome do Modelo" } else { "Nome da Linha" };
        let js = format!("return prompt({}, {});", serde_json::to_string(what).unwrap_or_default(), serde_json::to_string(&cur).unwrap_or_default());
        let Some(new) = document::eval(&js).await.ok().and_then(|v| v.as_str().map(String::from)) else { return };
        if new.trim().is_empty() || new.trim() == cur { return; }
        match rename_catalog_group(line, model, new).await {
            Ok(()) => { error.set(None); on_done.call(()); }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let confirm = crate::ui::use_confirm();
    let remove = move |line: String, model: Option<String>, n: usize| {
        let name = model.clone().unwrap_or_else(|| if line.is_empty() { "Sem linha".into() } else { line.clone() });
        let title = if model.is_some() { "Excluir modelo?" } else { "Excluir linha?" };
        confirm.delete(title, format!("\"{name}\" e seus {n} serviço(s) serão excluídos. Essa ação não pode ser desfeita."), move || {
            let (line, model) = (line.clone(), model.clone());
            spawn(async move {
                match delete_catalog_group(line, model).await {
                    Ok(()) => { error.set(None); on_done.call(()); }
                    Err(e) => error.set(Some(crate::ui::clean_err(&e))),
                }
            });
        });
    };
    rsx! {
        details { class: "card groups",
            summary { span { class: "icon", aria_hidden: "true", "account_tree" } " Linhas e modelos" }
            ErrorMsg { error: error() }
            for (line, models) in groups.into_iter() {
                {
                    let total: usize = models.values().sum();
                    let label = if line.is_empty() { "Sem linha".to_string() } else { line.clone() };
                    rsx! {
                        div { key: "{line}", class: "group-line",
                            div { class: "group-row",
                                strong { "{label}" } small { class: "muted", " · {total} serviço(s)" }
                                span { class: "spacer" }
                                if !line.is_empty() {
                                    button { r#type: "button", class: "round", aria_label: "Editar Linha {label}", title: "Editar Linha",
                                        onclick: { let l = line.clone(); move |_| { spawn(rename(l.clone(), None)); } },
                                        span { class: "icon", aria_hidden: "true", "edit" } }
                                }
                                button { r#type: "button", class: "round danger", aria_label: "Excluir Linha {label}", title: "Excluir Linha",
                                    onclick: { let l = line.clone(); move |_| remove(l.clone(), None, total) },
                                    span { class: "icon", aria_hidden: "true", "delete" } }
                            }
                            for (model, n) in models.into_iter() {
                                div { key: "{model}", class: "group-row sub",
                                    span { "{model}" } small { class: "muted", " · {n}" }
                                    span { class: "spacer" }
                                    button { r#type: "button", class: "round", aria_label: "Editar Modelo {model}", title: "Editar Modelo",
                                        onclick: { let (l, m) = (line.clone(), model.clone()); move |_| { spawn(rename(l.clone(), Some(m.clone()))); } },
                                        span { class: "icon", aria_hidden: "true", "edit" } }
                                    button { r#type: "button", class: "round danger", aria_label: "Excluir Modelo {model}", title: "Excluir Modelo",
                                        onclick: { let (l, m) = (line.clone(), model.clone()); move |_| remove(l.clone(), Some(m.clone()), n) },
                                        span { class: "icon", aria_hidden: "true", "delete" } }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn Services() -> Element {
    let mut list = use_resource(list_templates);
    let mut search = use_signal(String::new);
    let mut editing = use_signal(|| None::<Template>);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let save = move |e: FormEvent| async move {
        e.prevent_default();
        let Some(t) = editing() else { return };
        busy.set(true);
        match save_template(t).await {
            Ok(()) => {
                editing.set(None);
                error.set(None);
                list.restart();
            }
            Err(err) => error.set(Some(crate::ui::clean_err(&err))),
        }
        busy.set(false);
    };
    let confirm = crate::ui::use_confirm();
    let remove = move |id: String| {
        confirm.delete("Excluir serviço?", "Essa ação não pode ser desfeita.", move || {
            let id = id.clone();
            spawn(async move {
                match delete_template(id).await {
                    Ok(()) => {
                        editing.set(None);
                        list.restart();
                    }
                    Err(err) => error.set(Some(crate::ui::clean_err(&err))),
                }
            });
        });
    };
    let q = search().to_lowercase();

    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "Catálogo" } p { class: "muted sub", "Serviços e preços por linha e modelo." } }
                crate::import::ImportButton { on_done: move |_| list.restart() }
            }
            crate::ui::CatalogTabs { films: false }
            button { class: "fab", aria_label: "Novo Serviço", onclick: move |_| editing.set(Some(Template { location_type: Some("shop".into()), ..Default::default() })),
                span { class: "icon", aria_hidden: "true", "add" } span { "Novo Serviço" } }
            if let Some(t) = editing() {
                div { class: "modal-scrim", onclick: move |_| editing.set(None) }
                form { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Serviço", onsubmit: save,
                    h2 { if t.id.is_empty() { "Novo serviço" } else { "Editar serviço" } }
                    div { class: "row",
                        Field { label: "Linha (ex.: iPhone)", value: s(&t.line_name), on_input: move |v| editing.write().as_mut().unwrap().line_name = Some(v) }
                        Field { label: "Aparelho *", required: true, value: t.device_name.clone(), on_input: move |v| editing.write().as_mut().unwrap().device_name = v }
                    }
                    Field { label: "Serviço *", required: true, value: t.service_name.clone(), on_input: move |v| editing.write().as_mut().unwrap().service_name = v }
                    div { class: "row",
                        Money { label: "Preço", value: t.price.unwrap_or(0.0), on_input: move |v| editing.write().as_mut().unwrap().price = Some(v) }
                        Money { label: "Preço à vista", value: t.cash_price.unwrap_or(0.0), on_input: move |v| editing.write().as_mut().unwrap().cash_price = Some(v).filter(|v| *v > 0.0) }
                        Field { label: "Tempo de reparo", value: s(&t.repair_time), on_input: move |v| editing.write().as_mut().unwrap().repair_time = Some(v) }
                    }
                    Area { label: "Descrição", value: s(&t.description), on_input: move |v| editing.write().as_mut().unwrap().description = Some(v) }
                    label { "Atendimento"
                        select { value: t.location_type.clone().unwrap_or_else(|| "shop".into()),
                            onchange: move |e| editing.write().as_mut().unwrap().location_type = Some(e.value()),
                            option { value: "shop", "Na loja" }
                            option { value: "local", "No local do cliente" }
                            option { value: "both", "Ambos" }
                        }
                    }
                    label { "Preço na loja online"
                        select { value: t.public_price_mode.clone().unwrap_or_default(),
                            onchange: move |e| editing.write().as_mut().unwrap().public_price_mode = Some(e.value()).filter(|v| !v.is_empty()),
                            option { value: "", "Padrão da loja" }
                            option { value: "from", "A partir de" }
                            option { value: "consult", "Sob consulta" }
                            option { value: "hidden", "Oculto" }
                        }
                    }
                    label { class: "check",
                        input { r#type: "checkbox", checked: t.has_freebie.unwrap_or(false), onchange: move |e| editing.write().as_mut().unwrap().has_freebie = Some(e.checked()) }
                        "Inclui brinde"
                    }
                    if t.has_freebie.unwrap_or(false) {
                        Field { label: "Brinde", value: s(&t.freebie_description), on_input: move |v| editing.write().as_mut().unwrap().freebie_description = Some(v) }
                    }
                    ErrorMsg { error: error() }
                    div { class: "actions",
                        button { r#type: "submit", disabled: busy(), "Salvar" }
                        button { r#type: "button", class: "secondary", onclick: move |_| editing.set(None), "Cancelar" }
                        if !t.id.is_empty() {
                            button { r#type: "button", class: "link", onclick: move |_| remove(t.id.clone()), "Excluir" }
                        }
                    }
                }
            }
            div { class: "searchbar",
                span { class: "icon", aria_hidden: "true", "search" }
                input { r#type: "search", placeholder: "Buscar aparelho ou serviço", aria_label: "Buscar",
                    value: search, oninput: move |e| search.set(e.value()) }
            }
            match &*list.read() {
                None => rsx! { crate::ui::Loading {} },
                Some(Err(err)) => rsx! { p { class: "error", "{err}" } },
                Some(Ok(items)) => rsx! {
                    CatalogGroups { items: items.clone(), on_done: move |_| list.restart() }
                    ul { class: "os-list",
                        for t in items.iter().filter(|t| q.is_empty()
                            || format!("{} {} {}", t.line_name.clone().unwrap_or_default(), t.device_name, t.service_name).to_lowercase().contains(&q)) {
                            li { key: "{t.id}",
                                button { class: "card os plain", onclick: { let t = t.clone(); move |_| editing.set(Some(t.clone())) },
                                    div { class: "os-head",
                                        strong { "{t.service_name}" }
                                        span { class: "price", "{brl(t.price.unwrap_or(0.0))}" }
                                    }
                                    p { "{t.line_name.clone().unwrap_or_default()} {t.device_name}" }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

#[cfg(all(test, feature = "server"))]
mod group_tests {
    #[test]
    fn filtros_de_linha_e_modelo() {
        let f = super::group_filters("t1", "Apple", Some("iPhone 11"));
        assert_eq!(f, vec![("user_id", "eq.t1".to_string()), ("line_name", "eq.Apple".into()), ("device_name", "eq.iPhone 11".into())]);
        let f = super::group_filters("t1", "", None);
        assert_eq!(f[1], ("or", "(line_name.is.null,line_name.eq.\"\")".to_string()));
    }
}

#[cfg(all(test, feature = "server"))]
mod groups_render_tests {
    use super::*;
    #[test]
    fn linhas_e_modelos_renderiza() {
        let t = |l: Option<&str>, d: &str, s: &str| Template { line_name: l.map(String::from), device_name: d.into(), service_name: s.into(), ..Default::default() };
        let items = vec![t(Some("Apple"), "iPhone 11", "Tela"), t(Some("Apple"), "iPhone 11", "Bateria"), t(Some("Apple"), "iPhone 12", "Tela"), t(None, "Genérico", "Limpeza")];
        #[component]
        fn Root(items: Vec<Template>) -> Element {
            rsx! { crate::ui::ConfirmHost { CatalogGroups { items, on_done: |_| {} } } }
        }
        let mut dom = VirtualDom::new_with_props(Root, RootProps { items });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("Linhas e modelos"));
        assert!(html.contains("Apple") && html.contains(" · 3 serviço(s)"));
        assert!(html.contains("iPhone 11") && html.contains(" · 2"));
        assert!(html.contains("Sem linha"));
        assert!(html.contains("Excluir Modelo iPhone 12"));
        // "Sem linha" pode ser excluída, mas não renomeada
        assert!(!html.contains("Editar Linha Sem linha"));
    }
}
