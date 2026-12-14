//! Loja online: página pública da loja (produtos da vitrine, serviços e pedido de orçamento),
//! página do produto, e na área logada a vitrine, a configuração da loja e os pedidos do site.
use crate::Route;
use crate::models::brl;
use crate::public::{url_encode, wa_phone};
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    pub slug: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub price: f64,
    pub images: Vec<String>,
    pub status: Option<String>,
    pub category: Option<String>,
    pub condition: Option<String>,
    pub warranty: Option<String>,
    /// Só na área logada (tabela showcase_item_costs).
    #[serde(skip_deserializing)]
    pub price_cost: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PublicService {
    pub line_name: Option<String>,
    pub device_name: Option<String>,
    pub service_name: Option<String>,
    pub description: Option<String>,
    pub repair_time: Option<String>,
    pub price_from: Option<f64>,
    pub price_mode: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StoreInfo {
    pub name: String,
    pub slug: String,
    pub tagline: String,
    pub about: String,
    pub address: String,
    pub whatsapp: String,
    pub phone: String,
    pub instagram: String,
    pub hours: String,
    pub warranty: String,
    pub maps_url: String,
    pub hero: String,
    #[serde(default)]
    pub reference_point: String,
    #[serde(default)]
    pub neighborhoods: String,
    #[serde(default)]
    pub testimonials: Vec<Testimonial>,
    #[serde(default)]
    pub reviews_url: String,
}

/// Depoimento de cliente cadastrado pela loja (config.testimonials do TS).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Testimonial {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "five")]
    pub stars: u8,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default, rename = "photoUrl")]
    pub photo_url: Option<String>,
}

fn five() -> u8 {
    5
}

/// Média e quantidade das avaliações (reviewStats do TS).
pub fn review_stats(ts: &[Testimonial]) -> (usize, f64) {
    let n = ts.len();
    (n, if n == 0 { 0.0 } else { ts.iter().map(|t| f64::from(t.stars)).sum::<f64>() / n as f64 })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StorePage {
    pub store: StoreInfo,
    pub products: Vec<Item>,
    pub services: Vec<PublicService>,
}

/// Igual ao slugify do TS (utils/slug.ts): sem acento, "+" vira "plus", sem limite de tamanho.
pub fn model_slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().replace('+', " plus ").chars() {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        };
        if c.is_ascii_alphanumeric() { out.push(c) } else if !out.ends_with('-') { out.push('-') }
    }
    out.trim_matches('-').to_string()
}

fn wa_link(phone: &str, device: &str) -> String {
    format!("https://wa.me/{}?text={}", wa_phone(phone), url_encode(&format!("Olá! Quero um orçamento para o meu {device}.")))
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoreModel {
    pub line: String,
    pub device: String,
    pub slug: String,
    pub services: Vec<PublicService>,
    pub min_price: Option<f64>,
}

/// Serviços agrupados por aparelho (groupServicesByModel do TS), ordenados por linha e modelo.
pub fn group_by_model(rows: &[PublicService]) -> Vec<StoreModel> {
    let mut out: Vec<StoreModel> = vec![];
    for r in rows {
        let device = r.device_name.clone().unwrap_or_default();
        let slug = model_slug(&device);
        if slug.is_empty() {
            continue;
        }
        let i = match out.iter().position(|m| m.slug == slug) {
            Some(i) => i,
            None => {
                out.push(StoreModel { line: r.line_name.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| "Outros".into()), device: device.trim().into(), slug, services: vec![], min_price: None });
                out.len() - 1
            }
        };
        let m = &mut out[i];
        m.services.push(r.clone());
        if let (Some("from"), Some(p)) = (r.price_mode.as_deref(), r.price_from) {
            if p > 0.0 {
                m.min_price = Some(m.min_price.map_or(p, |x| x.min(p)));
            }
        }
    }
    // Ordem natural ("iPhone 9" antes de "iPhone 11"), como localeCompare numeric do TS.
    let key = |s: &str| -> Vec<(String, u64)> {
        let mut v = vec![];
        let (mut txt, mut num) = (String::new(), String::new());
        for c in s.to_lowercase().chars() {
            if c.is_ascii_digit() { num.push(c) } else {
                if !num.is_empty() { v.push((std::mem::take(&mut txt), num.parse().unwrap_or(0))); num.clear(); }
                txt.push(c);
            }
        }
        v.push((txt, num.parse().unwrap_or(0)));
        v
    };
    out.sort_by(|a, b| a.line.to_lowercase().cmp(&b.line.to_lowercase()).then_with(|| key(&a.device).cmp(&key(&b.device))));
    out
}

fn valid_slug(s: &str) -> bool {
    (3..=40).contains(&s.len()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Só links http(s): o texto vem da configuração da loja e vai para href/src.
fn safe_url(u: &str) -> String {
    if u.starts_with("https://") || u.starts_with("http://") { u.to_string() } else { String::new() }
}

#[cfg(feature = "server")]
fn store_info(v: &serde_json::Value) -> StoreInfo {
    let c = &v["config"];
    let s = |k: &str| c[k].as_str().unwrap_or_default().trim().to_string();
    StoreInfo {
        name: v["name"].as_str().map(str::to_string).unwrap_or_else(|| s("storeName")),
        slug: v["slug"].as_str().unwrap_or_default().to_string(),
        tagline: s("tagline"),
        about: s("aboutText"),
        address: if s("fullAddress").is_empty() { s("address") } else { s("fullAddress") },
        whatsapp: s("whatsapp"),
        phone: s("phone"),
        instagram: s("instagramHandle"),
        hours: s("openingHours"),
        warranty: s("warrantyText"),
        maps_url: safe_url(&s("googleMapsUrl")),
        hero: safe_url(&s("heroImageUrl")),
        reference_point: s("referencePoint"),
        neighborhoods: s("neighborhoods"),
        testimonials: serde_json::from_value::<Vec<Testimonial>>(c["testimonials"].clone()).unwrap_or_default().into_iter()
            .filter(|t| !t.name.trim().is_empty() || !t.text.trim().is_empty())
            .map(|mut t| { t.stars = t.stars.clamp(1, 5); t.photo_url = t.photo_url.map(|u| safe_url(&u)).filter(|u| !u.is_empty()); t })
            .take(30).collect(),
        reviews_url: safe_url(&s("googleReviewsUrl")),
    }
}

#[server]
pub async fn store_page(slug: String) -> Result<Option<StorePage>, ServerFnError> {
    use crate::api::sb::*;
    use reqwest::Method;
    use serde_json::{Value, json};
    let slug = slug.trim().to_lowercase();
    if !valid_slug(&slug) {
        return Ok(None);
    }
    let rows: Vec<Value> = json(req(Method::POST, "/rest/v1/rpc/get_public_store", None)?.json(&json!({ "p_slug": slug }))).await?;
    let Some(v) = rows.into_iter().next() else { return Ok(None) };
    let c = &v["config"];
    let show = |k: &str| c["storefront"][k].as_bool().unwrap_or(true);
    let owner = c["ownerUserId"].as_str().unwrap_or_default();
    let products: Vec<Item> = if show("products") && is_uuid(owner) {
        json(req(Method::GET, "/rest/v1/showcase_items", None)?.query(&[
            ("select", "id,slug,title,description,price,images,status,category,condition,warranty".to_string()),
            ("user_id", format!("eq.{owner}")),
            ("status", "eq.active".into()),
            ("order", "created_at.desc".into()),
            ("limit", "200".into()),
        ]))
        .await
        .unwrap_or_default()
    } else {
        vec![]
    };
    let services: Vec<PublicService> = json(req(Method::POST, "/rest/v1/rpc/get_public_services", None)?.json(&json!({ "p_slug": slug })))
        .await
        .unwrap_or_default();
    Ok(Some(StorePage { store: store_info(&v), products, services }))
}

#[server]
pub async fn product_page(slug: String, product: String) -> Result<Option<(StoreInfo, Item)>, ServerFnError> {
    use crate::api::sb::*;
    use serde_json::json;
    if !valid_slug(&slug.to_lowercase()) || product.len() > 120 {
        return Ok(None);
    }
    let v: serde_json::Value = json(req(reqwest::Method::POST, "/rest/v1/rpc/get_public_product", None)?
        .json(&json!({ "p_store_slug": slug, "p_product_slug": product })))
    .await?;
    if v.is_null() {
        return Ok(None);
    }
    let mut p = v["product"].clone();
    if let Some(o) = p.as_object_mut() {
        o.retain(|_, x| !x.is_null());
    }
    let item: Item = serde_json::from_value(p).map_err(|_| fail("Produto inválido."))?;
    Ok(Some((store_info(&v["store"]), item)))
}

/// Pedido de orçamento pelo site. O banco limita a 5 pedidos por hora por número.
#[server]
pub async fn send_request(slug: String, name: String, phone: String, device: String, service: String, message: String, source: String, reference: String) -> Result<(), ServerFnError> {
    use crate::api::sb::*;
    if !matches!(source.as_str(), "loja" | "servico" | "produto") || [&name, &phone, &device, &service, &reference].iter().any(|v| v.len() > 200) || message.len() > 1000 {
        return Err(fail("Dados inválidos."));
    }
    send(req(reqwest::Method::POST, "/rest/v1/rpc/submit_store_request", None)?.json(&serde_json::json!({
        "p_slug": slug, "p_name": name, "p_phone": phone, "p_device": device, "p_service": service,
        "p_message": message, "p_source": source, "p_ref": reference,
    })))
    .await?;
    Ok(())
}

#[component]
fn RequestForm(slug: String, source: String, reference: String, device: String, service: String) -> Element {
    let mut name = use_signal(String::new);
    let mut phone = use_signal(String::new);
    let mut dev = use_signal(|| device.clone());
    let mut msg = use_signal(String::new);
    let mut state = use_signal(|| None::<Result<(), String>>);
    let submit = move |e: FormEvent| {
        e.prevent_default();
        let (slug, source, reference, service) = (slug.clone(), source.clone(), reference.clone(), service.clone());
        async move {
            let r = send_request(slug, name(), phone(), dev(), service, msg(), source, reference).await;
            state.set(Some(r.map_err(|e| crate::ui::clean_err(&e))));
        }
    };
    rsx! {
        if let Some(Ok(())) = state() {
            p { class: "ok", role: "status", "Pedido enviado! A loja vai falar com você pelo WhatsApp." }
        } else {
            form { class: "card form", onsubmit: submit,
                h2 { "Pedir orçamento" }
                div { class: "row",
                    Field { label: "Seu nome *", required: true, value: name(), on_input: move |v| name.set(v) }
                    Field { label: "WhatsApp com DDD *", kind: "tel", required: true, value: phone(), on_input: move |v| phone.set(v) }
                }
                Field { label: "Aparelho", value: dev(), on_input: move |v| dev.set(v) }
                Area { label: "O que aconteceu?", value: msg(), on_input: move |v| msg.set(v) }
                if let Some(Err(e)) = state() { p { class: "error", role: "alert", "{crate::ui::clean_err(&e)}" } }
                button { r#type: "submit", "Enviar pedido" }
            }
        }
    }
}

#[component]
fn StoreHeader(s: StoreInfo) -> Element {
    rsx! {
        header { class: "store-hero card",
            if !s.hero.is_empty() { img { class: "hero", src: "{s.hero}", alt: "" } }
            h1 { "{s.name}" }
            if !s.tagline.is_empty() { p { "{s.tagline}" } }
            div { class: "actions",
                if !s.whatsapp.is_empty() { a { class: "btn", href: "https://wa.me/{wa_phone(&s.whatsapp)}", target: "_blank", rel: "noopener noreferrer", "WhatsApp" } }
                if !s.maps_url.is_empty() { a { class: "btn secondary", href: "{s.maps_url}", target: "_blank", rel: "noopener noreferrer", "Como chegar" } }
                if !s.instagram.is_empty() { a { class: "btn secondary", href: "https://instagram.com/{url_encode(s.instagram.trim_start_matches('@'))}", target: "_blank", rel: "noopener noreferrer", "Instagram" } }
            }
        }
    }
}

#[component]
pub fn Store(slug: String) -> Element {
    let data = use_resource({
        let slug = slug.clone();
        move || store_page(slug.clone())
    });
    let mut line = use_signal(String::new);
    rsx! {
        main { class: "page public",
            match &*data.read() {
                None => rsx! { crate::ui::Loading {} },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(None)) => rsx! { section { class: "card", h1 { "Loja não encontrada" } } },
                Some(Ok(Some(p))) => {
                    let mut lines: Vec<String> = p.services.iter().filter_map(|s| s.line_name.clone()).collect();
                    lines.dedup();
                    lines.sort();
                    lines.dedup();
                    let cur = if line().is_empty() { lines.first().cloned().unwrap_or_default() } else { line() };
                    rsx! {
                        StoreHeader { s: p.store.clone() }
                        if !p.services.is_empty() {
                            section { class: "card",
                                h2 { "Serviços" }
                                nav { class: "chips",
                                    for l in lines.iter() {
                                        button { class: if *l == cur { "chip active" } else { "chip" }, onclick: { let l = l.clone(); move |_| line.set(l.clone()) }, "{l}" }
                                    }
                                }
                                ul { class: "tx-list",
                                    for (i, s) in p.services.iter().filter(|s| s.line_name.as_deref().unwrap_or_default() == cur).enumerate() {
                                        li { key: "{i}",
                                            span { Link { to: Route::StoreModelPage { slug: slug.clone(), model: model_slug(s.device_name.as_deref().unwrap_or_default()) }, strong { "{s.device_name.clone().unwrap_or_default()}" } } " · {s.service_name.clone().unwrap_or_default()}"
                                                if let Some(t) = &s.repair_time { br {} small { class: "muted", "Prazo: {t}" } } }
                                            span { match (s.price_mode.as_deref(), s.price_from) {
                                                (Some("consult"), _) | (_, None) => "Sob consulta".to_string(),
                                                (_, Some(v)) => format!("a partir de {}", brl(v)),
                                            } }
                                        }
                                    }
                                }
                            }
                        }
                        if !p.products.is_empty() {
                            section { class: "card",
                                h2 { "Produtos" }
                                div { class: "products",
                                    for it in p.products.iter() {
                                        Link { key: "{it.id}", class: "product", to: Route::StoreProduct { slug: slug.clone(), product: it.slug.clone().unwrap_or_default() },
                                            div { class: "product-visual",
                                                if let Some(img) = it.images.first().map(|u| safe_url(u)).filter(|u| !u.is_empty()) { img { src: "{img}", alt: "{it.title}", loading: "lazy" } }
                                                else { span { class: "icon tile", aria_hidden: "true", "smartphone" } }
                                            }
                                            if let Some(c) = it.category.as_ref().filter(|c| !c.is_empty()) { span { class: "cat-pill", "{c}" } }
                                            strong { class: "clamp2", "{it.title}" }
                                            span { class: "price", "{brl(it.price)}" }
                                        }
                                    }
                                }
                            }
                        }
                        RequestForm { slug: slug.clone(), source: "loja", reference: "", device: "", service: "" }
                        Reviews { list: p.store.testimonials.clone(), url: p.store.reviews_url.clone() }
                        section { class: "card",
                            if !p.store.about.is_empty() { h2 { "Sobre" } p { "{p.store.about}" } }
                            if !p.store.address.is_empty() { p { strong { "Endereço: " } "{p.store.address}" } }
                            if !p.store.reference_point.is_empty() { p { strong { "Referência: " } "{p.store.reference_point}" } }
                            if !p.store.neighborhoods.is_empty() { p { strong { "Atendemos: " } "{p.store.neighborhoods}" } }
                            if !p.store.hours.is_empty() { p { strong { "Horário: " } "{p.store.hours}" } }
                            if !p.store.warranty.is_empty() { p { strong { "Garantia: " } "{p.store.warranty}" } }
                        }
                    }
                }
            }
        }
    }
}

/// /store/:slug/s/:model — serviços de um aparelho ("Conserto de iPhone 13"), como o ModelPage do TS.
#[component]
pub fn StoreModelPage(slug: String, model: String) -> Element {
    let data = use_resource({
        let slug = slug.clone();
        move || store_page(slug.clone())
    });
    let mut asking = use_signal(|| None::<String>);
    rsx! {
        main { class: "page public",
            match &*data.read() {
                None => rsx! { div { class: "os-list single", for i in 0..4 { div { key: "{i}", class: "card skeleton" } } } },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(None)) => rsx! { section { class: "card", h1 { "Loja não encontrada" } } },
                Some(Ok(Some(p))) => {
                    let models = group_by_model(&p.services);
                    match models.iter().find(|m| m.slug == model).cloned() {
                        None => rsx! {
                            div { class: "empty-state",
                                h1 { "Modelo não encontrado" }
                                p { class: "muted", "Esse aparelho não está no catálogo online, mas a loja pode orçar." }
                                Link { class: "btn secondary", to: Route::Store { slug: slug.clone() }, "Ver a loja" }
                            }
                            RequestForm { slug: slug.clone(), source: "servico", reference: "", device: "", service: "" }
                        },
                        Some(m) => {
                            let siblings: Vec<StoreModel> = models.iter().filter(|x| x.line == m.line && x.slug != m.slug).take(12).cloned().collect();
                            let n = m.services.len();
                            rsx! {
                                div { class: "model-layout",
                                    div { class: "model-main",
                                        nav { class: "crumbs", aria_label: "Navegação",
                                            Link { to: Route::Store { slug: slug.clone() }, "{p.store.name}" }
                                            span { class: "icon", aria_hidden: "true", "chevron_right" }
                                            span { "{m.line}" }
                                            span { class: "icon", aria_hidden: "true", "chevron_right" }
                                            strong { "{m.device}" }
                                        }
                                        header { class: "model-head",
                                            span { class: "icon tile big", aria_hidden: "true", "{crate::models::device_icon(&m.device)}" }
                                            div {
                                                h1 { "Conserto de {m.device}" }
                                                p { class: "muted", "{n} " if n == 1 { "serviço" } else { "serviços" }
                                                    if let Some(v) = m.min_price { " · a partir de " strong { "{brl(v)}" } } }
                                            }
                                        }
                                        ul { class: "os-list single",
                                            for s in m.services.iter() {
                                                li { key: "{s.service_name.clone().unwrap_or_default()}", class: "card model-service",
                                                    div { class: "todo-text",
                                                        h2 { "{s.service_name.clone().unwrap_or_default()}" }
                                                        if let Some(d) = &s.description { p { class: "muted clamp2", "{d}" } }
                                                        if let Some(t) = &s.repair_time { small { class: "muted", span { class: "icon", aria_hidden: "true", "schedule" } " {t}" } }
                                                    }
                                                    div { class: "model-price",
                                                        match (s.price_mode.as_deref(), s.price_from) {
                                                            (Some("from"), Some(v)) => rsx! { small { class: "muted", "a partir de" } strong { "{brl(v)}" } },
                                                            _ => rsx! { strong { class: "accent", "Sob consulta" } },
                                                        }
                                                        button { class: "tonal", onclick: { let sv = s.service_name.clone().unwrap_or_default(); move |_| asking.set(Some(sv.clone())) }, "Pedir orçamento" }
                                                    }
                                                }
                                            }
                                        }
                                        p { class: "muted small", "O valor final depende da avaliação do aparelho. O orçamento é sem compromisso." }
                                        if let Some(sv) = asking() {
                                            RequestForm { key: "{sv}", slug: slug.clone(), source: "servico", reference: m.slug.clone(), device: m.device.clone(), service: sv }
                                        }
                                    }
                                    aside { class: "model-side",
                                        div { class: "card",
                                            h2 { "Fale com a {p.store.name}" }
                                            button { class: "block", onclick: move |_| asking.set(Some(String::new())), "Pedir orçamento do {m.device}" }
                                            if !p.store.whatsapp.is_empty() {
                                                a { class: "btn secondary block", target: "_blank", rel: "noopener noreferrer",
                                                    href: wa_link(&p.store.whatsapp, &m.device),
                                                    "WhatsApp" }
                                            }
                                            if !p.store.address.is_empty() { p { class: "muted small", span { class: "icon", aria_hidden: "true", "location_on" } " {p.store.address}" } }
                                            if !p.store.hours.is_empty() { p { class: "muted small", span { class: "icon", aria_hidden: "true", "schedule" } " {p.store.hours}" } }
                                        }
                                        if !siblings.is_empty() {
                                            div { class: "card",
                                                h2 { "Outros modelos {m.line}" }
                                                div { class: "chips",
                                                    for x in siblings {
                                                        Link { key: "{x.slug}", class: "chip", to: Route::StoreModelPage { slug: slug.clone(), model: x.slug.clone() }, "{x.device}" }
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
    }
}

#[component]
pub fn StoreProduct(slug: String, product: String) -> Element {
    let data = use_resource({
        let (slug, product) = (slug.clone(), product.clone());
        move || product_page(slug.clone(), product.clone())
    });
    rsx! {
        main { class: "page narrow public",
            match &*data.read() {
                None => rsx! { crate::ui::Loading {} },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(None)) => rsx! { section { class: "card", h1 { "Produto não encontrado" } Link { to: Route::Store { slug: slug.clone() }, "Ver a loja" } } },
                Some(Ok(Some((s, it)))) => rsx! {
                    Link { to: Route::Store { slug: slug.clone() }, "← {s.name}" }
                    section { class: "card",
                        div { class: "photos",
                            for u in it.images.iter().map(|u| safe_url(u)).filter(|u| !u.is_empty()) { img { key: "{u}", src: "{u}", alt: "{it.title}" } }
                        }
                        h1 { "{it.title}" }
                        p { class: "price", "{brl(it.price)}" }
                        if it.status.as_deref() == Some("sold") { p { class: "badge", "Vendido" } }
                        if let Some(c) = &it.condition { p { "Condição: {c}" } }
                        if let Some(w) = &it.warranty { p { "Garantia: {w}" } }
                        if let Some(d) = &it.description { p { "{d}" } }
                        if !s.whatsapp.is_empty() {
                            a { class: "btn", target: "_blank", rel: "noopener noreferrer",
                                href: interest_link(&s.whatsapp, it),
                                "Quero este" }
                        }
                    }
                    RequestForm { slug: slug.clone(), source: "produto", reference: it.title.clone(), device: it.title.clone(), service: "" }
                },
            }
        }
    }
}

fn interest_link(whatsapp: &str, it: &Item) -> String {
    let text = format!("Olá! Tenho interesse no {} ({})", it.title, brl(it.price));
    format!("https://wa.me/{}?text={}", wa_phone(whatsapp), url_encode(&text))
}

// ---------- área logada ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MyStore {
    pub exists: bool,
    pub slug: String,
    pub name: String,
    pub is_public: bool,
    pub tagline: String,
    pub about: String,
    pub address: String,
    pub whatsapp: String,
    pub instagram: String,
    pub hours: String,
    pub warranty: String,
    pub maps_url: String,
    pub hero: String,
    #[serde(default)]
    pub reference_point: String,
    #[serde(default)]
    pub neighborhoods: String,
    #[serde(default)]
    pub testimonials: Vec<Testimonial>,
    pub show_products: bool,
    pub show_services: bool,
    pub price_mode: String,
}

#[server]
pub async fn my_store() -> Result<MyStore, ServerFnError> {
    use crate::api::db::Db;
    let db = Db::new().await?;
    let tenant = db.tenant().await?;
    let rows: Vec<serde_json::Value> = db.get("stores", &[("select", "slug,name,is_public,config".into()), ("owner_id", format!("eq.{tenant}"))]).await?;
    let Some(v) = rows.into_iter().next() else { return Ok(MyStore { show_products: true, show_services: true, is_public: true, price_mode: "from".into(), ..Default::default() }) };
    let i = store_info(&v);
    let c = &v["config"];
    Ok(MyStore {
        exists: true,
        slug: i.slug,
        name: i.name,
        is_public: v["is_public"].as_bool().unwrap_or(true),
        tagline: i.tagline,
        about: i.about,
        address: i.address,
        whatsapp: i.whatsapp,
        instagram: i.instagram,
        hours: i.hours,
        warranty: i.warranty,
        maps_url: i.maps_url,
        hero: i.hero,
        reference_point: i.reference_point,
        neighborhoods: i.neighborhoods,
        testimonials: i.testimonials,
        show_products: c["storefront"]["products"].as_bool().unwrap_or(true),
        show_services: c["storefront"]["services"].as_bool().unwrap_or(true),
        price_mode: c["publicPriceMode"].as_str().unwrap_or("from").into(),
    })
}

/// Grava só as chaves que esta tela edita; o resto da configuração da loja é mantido.
#[server]
pub async fn save_store(s: MyStore) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    use serde_json::{Value, json};
    let slug = s.slug.trim().to_lowercase();
    if !valid_slug(&slug) {
        return Err(fail("Endereço da loja: 3 a 40 letras minúsculas, números ou hífen."));
    }
    let texts = [&s.name, &s.tagline, &s.address, &s.whatsapp, &s.instagram, &s.hours, &s.maps_url, &s.hero, &s.reference_point, &s.neighborhoods];
    if s.name.trim().is_empty() || texts.iter().any(|t| !text_ok(t, 300)) || !text_ok(&s.about, 3000) || !text_ok(&s.warranty, 2000)
        || !matches!(s.price_mode.as_str(), "from" | "consult")
        || s.testimonials.len() > 30
        || s.testimonials.iter().any(|t| !text_ok(&t.name, 80) || !text_ok(&t.text, 500) || !(1..=5).contains(&t.stars) || !text_ok(t.date.as_deref().unwrap_or(""), 40))
    {
        return Err(fail("Dados inválidos."));
    }
    let db = Db::new().await?;
    let tenant = db.tenant().await?;
    let rows: Vec<Value> = db.get("stores", &[("select", "id,config".into()), ("owner_id", format!("eq.{tenant}"))]).await?;
    let taken: Vec<Value> = db.get("stores", &[("select", "id".into()), ("slug", format!("eq.{slug}")), ("owner_id", format!("neq.{tenant}"))]).await?;
    if !taken.is_empty() {
        return Err(fail("Este endereço já está em uso por outra loja."));
    }
    let mut config = rows.first().map(|r| r["config"].clone()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    let wa: String = s.whatsapp.chars().filter(char::is_ascii_digit).collect();
    for (k, v) in [
        ("storeName", json!(s.name.trim())), ("tagline", json!(s.tagline.trim())), ("aboutText", json!(s.about.trim())),
        ("fullAddress", json!(s.address.trim())), ("whatsapp", json!(wa)), ("instagramHandle", json!(s.instagram.trim())),
        ("openingHours", json!(s.hours.trim())), ("warrantyText", json!(s.warranty.trim())),
        ("googleMapsUrl", json!(safe_url(s.maps_url.trim()))), ("heroImageUrl", json!(safe_url(s.hero.trim()))),
        ("referencePoint", json!(s.reference_point.trim())), ("neighborhoods", json!(s.neighborhoods.trim())),
        ("testimonials", json!(s.testimonials.iter().filter(|t| !t.name.trim().is_empty() || !t.text.trim().is_empty()).map(|t| json!({
            "id": if t.id.is_empty() { uuid::Uuid::new_v4().simple().to_string() } else { t.id.chars().take(40).collect() },
            "name": t.name.trim(), "stars": t.stars, "text": t.text.trim(), "date": t.date.as_deref().map(str::trim).filter(|d| !d.is_empty()),
            "photoUrl": t.photo_url.as_deref().map(safe_url).filter(|u| !u.is_empty()),
        })).collect::<Vec<_>>())),
        ("storefront", json!({ "products": s.show_products, "services": s.show_services })),
        ("publicPriceMode", json!(s.price_mode)), ("ownerUserId", json!(tenant)),
    ] {
        config[k] = v;
    }
    let body = json!({ "slug": slug, "name": s.name.trim(), "is_public": s.is_public, "config": config });
    match rows.first().and_then(|r| r["id"].as_str()) {
        Some(id) => db.patch("stores", id, &body).await,
        None => {
            let mut b = body;
            b["owner_id"] = json!(tenant);
            db.insert::<Value>("stores", &b).await.map(|_| ())
        }
    }
}

#[server]
pub async fn list_items() -> Result<Vec<Item>, ServerFnError> {
    use crate::api::db::Db;
    let db = Db::new().await?;
    let mut items: Vec<Item> = db.get("showcase_items", &[("select", "id,slug,title,description,price,images,status,category,condition,warranty".into()), ("order", "created_at.desc".into())]).await?;
    #[derive(Deserialize)]
    struct Cost {
        item_id: String,
        price_cost: f64,
    }
    let costs: Vec<Cost> = db.get("showcase_item_costs", &[("select", "item_id,price_cost".into())]).await.unwrap_or_default();
    for it in &mut items {
        it.price_cost = costs.iter().find(|c| c.item_id == it.id).map_or(0.0, |c| c.price_cost);
    }
    Ok(items)
}

#[server]
pub async fn save_item(it: Item) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::*};
    use serde_json::json;
    let imgs: Vec<String> = it.images.iter().map(|u| safe_url(u.trim())).filter(|u| !u.is_empty()).take(10).collect();
    if it.title.trim().is_empty() || !text_ok(&it.title, 200) || !money_ok(it.price) || !money_ok(it.price_cost)
        || it.description.as_deref().is_some_and(|d| !text_ok(d, 3000))
        || !matches!(it.status.as_deref().unwrap_or("active"), "active" | "inactive" | "sold")
        || imgs.iter().any(|u| u.len() > 1000)
    {
        return Err(fail("Dados inválidos."));
    }
    let db = Db::new().await?;
    let body = json!({
        "title": it.title.trim(), "description": opt(&it.description), "price": it.price, "images": imgs,
        "status": it.status.clone().unwrap_or_else(|| "active".into()), "category": it.category.clone().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| "Geral".into()),
        "condition": opt(&it.condition), "warranty": opt(&it.warranty),
    });
    let id = if it.id.is_empty() {
        let mut b = body;
        b["user_id"] = json!(db.tenant().await?);
        #[derive(Deserialize)]
        struct Id {
            id: String,
        }
        // O PostgREST devolve a lista das linhas criadas
        let created: Vec<Id> = db.insert("showcase_items", &b).await?;
        created.into_iter().next().map(|r| r.id).ok_or_else(|| crate::api::sb::fail("Resposta inválida do servidor."))?
    } else {
        db.patch("showcase_items", &it.id, &body).await?;
        it.id.clone()
    };
    // upsert do custo (só a loja enxerga)
    send(req(reqwest::Method::POST, "/rest/v1/showcase_item_costs", Some(&db.token))?
        .header("Prefer", "resolution=merge-duplicates,return=minimal")
        .json(&json!({ "item_id": id, "price_cost": it.price_cost })))
    .await?;
    Ok(())
}

#[server]
pub async fn delete_item(id: String) -> Result<(), ServerFnError> {
    crate::api::db::Db::new().await?.delete("showcase_items", &id).await
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SiteRequest {
    pub id: String,
    pub name: String,
    pub phone: String,
    pub device: Option<String>,
    pub service: Option<String>,
    pub message: Option<String>,
    pub source: String,
    pub r#ref: Option<String>,
    pub status: String,
    pub os_id: Option<String>,
    pub created_at: String,
}

#[server]
pub async fn list_requests() -> Result<Vec<SiteRequest>, ServerFnError> {
    crate::api::db::Db::new().await?
        .get("site_requests", &[("select", "id,name,phone,device,service,message,source,ref,status,os_id,created_at".into()), ("status", "neq.dismissed".into()), ("order", "created_at.desc".into()), ("limit", "200".into())])
        .await
}

/// Vira orçamento (cria a OS como "Orçado") ou é dispensado.
#[server]
pub async fn handle_request(id: String, action: String) -> Result<Option<String>, ServerFnError> {
    use crate::api::{db::*, sb::fail};
    check_id(&id)?;
    let db = Db::new().await?;
    match action.as_str() {
        "dismiss" => db.patch("site_requests", &id, &serde_json::json!({ "status": "dismissed" })).await.map(|_| None),
        "quote" => {
            let rows: Vec<SiteRequest> = db.get("site_requests", &[("select", "id,name,phone,device,service,message,source,ref,status,os_id,created_at".into()), ("id", format!("eq.{id}"))]).await?;
            let r = rows.into_iter().next().ok_or_else(|| fail("Pedido não encontrado."))?;
            if let Some(os) = r.os_id {
                return Ok(Some(os));
            }
            let defect = [r.service.clone(), r.message.clone()].into_iter().flatten().filter(|s| !s.trim().is_empty()).collect::<Vec<_>>().join(" — ");
            let os = crate::models::NewOs {
                client_name: r.name.clone(),
                client_phone: r.phone.clone(),
                device_model: r.device.clone().filter(|d| !d.trim().is_empty()).unwrap_or_else(|| "A definir".into()),
                defect_reported: if defect.is_empty() { "Pedido pelo site".into() } else { defect },
                as_quote: true,
                ..Default::default()
            };
            let os_id = crate::api::create_service_order(os).await?;
            db.patch("site_requests", &id, &serde_json::json!({ "status": "quoted", "os_id": os_id })).await?;
            Ok(Some(os_id))
        }
        _ => Err(fail("Ação inválida.")),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Requests,
    Items,
    Settings,
}

#[component]
pub fn OnlineStore() -> Element {
    let mut tab = use_signal(|| Tab::Requests);
    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "Vitrine Online" } p { class: "muted sub", "Gerencie os produtos em destaque na sua loja." } }
            }
            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Loja online",
                for (t, l) in [(Tab::Requests, "Pedidos do site"), (Tab::Items, "Vitrine"), (Tab::Settings, "Configurar loja")] {
                    button { role: "tab", aria_selected: tab() == t, class: if tab() == t { "chip active" } else { "chip" }, onclick: move |_| tab.set(t), "{l}" }
                }
            }
            match tab() {
                Tab::Requests => rsx! { Requests {} },
                Tab::Items => rsx! { Items {} },
                Tab::Settings => rsx! { StoreSettings {} },
            }
        }
    }
}

#[component]
pub fn Requests() -> Element {
    let nav = navigator();
    let mut list = use_resource(list_requests);
    let mut error = use_signal(|| None::<String>);
    let act = move |(id, a): (String, &'static str)| async move {
        match handle_request(id, a.into()).await {
            Ok(Some(os)) => { nav.push(Route::OsDetail { id: os }); }
            Ok(None) => list.restart(),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    rsx! {
        ErrorMsg { error: error() }
        match &*list.read() {
            None => rsx! { crate::ui::Loading {} },
            Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
            Some(Ok(items)) if items.is_empty() => rsx! {
                div { class: "empty-state card",
                    span { class: "icon", aria_hidden: "true", "storefront" }
                    h3 { "Nenhum pedido pelo site ainda" }
                    p { "Quando um cliente pedir orçamento ou produto pela sua loja online, ele aparece aqui." }
                }
            },
            Some(Ok(items)) => rsx! {
                ul { class: "os-list single",
                    for r in items.iter() {
                        li { key: "{r.id}", class: "card",
                            div { class: "os-head", strong { "{r.name}" } span { class: "muted", "{short_dt(&r.created_at)}" } }
                            p { "{r.device.clone().unwrap_or_default()} {r.service.clone().unwrap_or_default()}" }
                            if let Some(m) = &r.message { p { class: "muted", "{m}" } }
                            div { class: "actions",
                                a { class: "btn", href: "https://wa.me/{wa_phone(&r.phone)}", target: "_blank", rel: "noopener noreferrer", "WhatsApp" }
                                if let Some(os) = &r.os_id { Link { class: "btn secondary", to: Route::OsDetail { id: os.clone() }, "Ver orçamento" } }
                                else {
                                    button { onclick: { let id = r.id.clone(); move |_| act((id.clone(), "quote")) }, "Criar orçamento" }
                                    button { class: "link", onclick: { let id = r.id.clone(); move |_| act((id.clone(), "dismiss")) }, "Dispensar" }
                                }
                            }
                        }
                    }
                }
            },
        }
    }
}

#[component]
fn Items() -> Element {
    let mut list = use_resource(list_items);
    let mut edit = use_signal(|| None::<Item>);
    let mut error = use_signal(|| None::<String>);
    let save = move |e: FormEvent| async move {
        e.prevent_default();
        let Some(it) = edit() else { return };
        match save_item(it).await {
            Ok(()) => { edit.set(None); list.restart(); }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let confirm = crate::ui::use_confirm();
    let remove = move |id: String| {
        confirm.delete("Excluir anúncio?", "Essa ação não pode ser desfeita.", move || {
            let id = id.clone();
            spawn(async move {
                match delete_item(id).await {
                    Ok(()) => list.restart(),
                    Err(e) => error.set(Some(crate::ui::clean_err(&e))),
                }
            });
        });
    };
    rsx! {
        button { class: "fab", aria_label: "Novo Anúncio", onclick: move |_| edit.set(Some(Item { status: Some("active".into()), ..Default::default() })),
            span { class: "icon", aria_hidden: "true", "add" } span { "Novo Anúncio" } }
        if let Some(it) = edit() {
            div { class: "modal-scrim", onclick: move |_| edit.set(None) }
            form { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Anúncio", onsubmit: save,
                h2 { if it.id.is_empty() { "Novo anúncio" } else { "Editar anúncio" } }
                Field { label: "Título *", required: true, value: it.title.clone(), on_input: move |v| edit.write().as_mut().unwrap().title = v }
                div { class: "row",
                    Money { label: "Preço", value: it.price, on_input: move |v| edit.write().as_mut().unwrap().price = v }
                    Money { label: "Custo (só você vê)", value: it.price_cost, on_input: move |v| edit.write().as_mut().unwrap().price_cost = v }
                    label { "Situação"
                        select { value: it.status.clone().unwrap_or_default(), onchange: move |e| edit.write().as_mut().unwrap().status = Some(e.value()),
                            option { value: "active", "À venda" } option { value: "inactive", "Pausado" } option { value: "sold", "Vendido" } }
                    }
                }
                div { class: "row",
                    Field { label: "Categoria", value: s(&it.category), on_input: move |v| edit.write().as_mut().unwrap().category = Some(v) }
                    Field { label: "Condição", value: s(&it.condition), on_input: move |v| edit.write().as_mut().unwrap().condition = Some(v) }
                    Field { label: "Garantia", value: s(&it.warranty), on_input: move |v| edit.write().as_mut().unwrap().warranty = Some(v) }
                }
                Area { label: "Descrição", value: s(&it.description), on_input: move |v| edit.write().as_mut().unwrap().description = Some(v) }
                Area { label: "Fotos (um link https por linha)", value: it.images.join("\n"),
                    on_input: move |v: String| edit.write().as_mut().unwrap().images = v.lines().map(str::to_string).collect() }
                ErrorMsg { error: error() }
                div { class: "actions",
                    button { r#type: "submit", "Salvar" }
                    button { r#type: "button", class: "secondary", onclick: move |_| edit.set(None), "Cancelar" }
                }
            }
        }
        match &*list.read() {
            None => rsx! { crate::ui::Loading {} },
            Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
            Some(Ok(items)) => rsx! {
                if items.is_empty() {
                    div { class: "empty-state card",
                        span { class: "icon", aria_hidden: "true", "storefront" }
                        h3 { "Nenhum anúncio na vitrine" }
                        p { "Toque em Novo Anúncio para mostrar um aparelho na sua loja online." }
                    }
                }
                ul { class: "product-grid",
                    for it in items.iter() {
                        li { key: "{it.id}",
                            div { class: "card product-card",
                                match it.status.as_deref() {
                                    Some("sold") => rsx! { span { class: "test-badge", "Vendido" } },
                                    Some("inactive") => rsx! { span { class: "test-badge", "Pausado" } },
                                    _ => rsx! {},
                                }
                                div { class: "product-visual",
                                    if let Some(img) = it.images.iter().find(|i| i.starts_with("https://")) { img { src: "{img}", alt: "", loading: "lazy" } }
                                    else { span { class: "icon tile", aria_hidden: "true", "smartphone" } }
                                }
                                div { class: "product-info",
                                    if let Some(c) = it.category.as_ref().filter(|c| !c.is_empty()) { span { class: "cat-pill", "{c}" } }
                                    strong { class: "clamp2", "{it.title}" }
                                    if let Some(d) = it.description.as_ref().filter(|d| !d.is_empty()) { span { class: "muted small clamp1", "{d}" } }
                                }
                                div { class: "product-foot",
                                    div { class: "between",
                                        span { class: "os-price", "{brl(it.price)}" }
                                        if it.price_cost > 0.0 { small { class: "ok-text", "Lucro {brl(it.price - it.price_cost)}" } }
                                    }
                                    div { class: "card-actions",
                                        button { class: "secondary small grow", onclick: { let it = it.clone(); move |_| edit.set(Some(it.clone())) },
                                            span { class: "icon", aria_hidden: "true", "edit" } " Editar" }
                                        button { class: "round danger", title: "Excluir", aria_label: "Excluir {it.title}", onclick: { let id = it.id.clone(); move |_| remove(id.clone()) },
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

#[component]
fn StoreSettings() -> Element {
    let data = use_resource(my_store);
    rsx! {
        match &*data.read() {
            None => rsx! { crate::ui::Loading {} },
            Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
            Some(Ok(st)) => rsx! { StoreSettingsForm { initial: st.clone() } },
        }
    }
}

#[component]
fn StoreSettingsForm(initial: MyStore) -> Element {
    let mut st = use_signal(|| initial.clone());
    let mut msg = use_signal(|| None::<Result<(), String>>);
    let base = use_resource(crate::api::public_url);
    let save = move |e: FormEvent| async move {
        e.prevent_default();
        msg.set(Some(save_store(st()).await.map_err(|e| crate::ui::clean_err(&e))));
    };
    macro_rules! t {
        ($label:expr, $field:ident) => {
            rsx! { Field { label: $label, value: st.read().$field.clone(), on_input: move |v| st.write().$field = v } }
        };
    }
    let link = match &*base.read() { Some(Ok(b)) if !b.is_empty() => format!("{b}/store/{}", st.read().slug), _ => String::new() };
    rsx! {
        div { class: "os-edit",
        form { class: "card form", onsubmit: save,
            fieldset {
            legend { span { class: "icon", aria_hidden: "true", "storefront" } "Identidade" }
            div { class: "row", {t!("Nome da loja *", name)} {t!("Endereço no site (ex.: minha-loja) *", slug)} }
            if initial.exists && !link.is_empty() {
                p { class: "muted", "Sua loja: " a { href: "{link}", target: "_blank", rel: "noopener", "{link}" } }
                details { class: "qr-box",
                    summary { span { class: "icon", aria_hidden: "true", "qr_code_scanner" } " QR Code da sua loja" }
                    div { class: "qr-body",
                        crate::ui::Qr { value: link.clone(), size: 200, label: "QR Code da loja online" }
                        div {
                            p { class: "muted small", "Imprima e cole no balcão: o cliente aponta a câmera e abre a sua loja." }
                            a { class: "btn secondary small", download: "qrcode-loja.svg",
                                href: "data:image/svg+xml;charset=utf-8,{crate::public::url_encode(&crate::ui::qr_svg(&link, 600))}",
                                span { class: "icon", aria_hidden: "true", "download" } " Baixar QR Code" }
                        }
                    }
                }
            }
            {t!("Frase de destaque", tagline)}
            Area { label: "Sobre a loja", value: st.read().about.clone(), on_input: move |v| st.write().about = v }
            }
            fieldset {
            legend { span { class: "icon", aria_hidden: "true", "location_on" } "Contato e endereço" }
            div { class: "row", {t!("WhatsApp", whatsapp)} {t!("Instagram (@)", instagram)} {t!("Horário", hours)} }
            {t!("Endereço completo", address)}
            div { class: "row", {t!("Ponto de referência", reference_point)} {t!("Bairros atendidos", neighborhoods)} }
            {t!("Link do Google Maps", maps_url)}
            }
            fieldset {
            legend { span { class: "icon", aria_hidden: "true", "palette" } "Aparência e garantia" }
            {t!("Imagem de capa (link https)", hero)}
            Area { label: "Texto de garantia", value: st.read().warranty.clone(), on_input: move |v| st.write().warranty = v }
            }
            fieldset { class: "testimonials",
                legend { span { class: "icon", aria_hidden: "true", "chat" } "Depoimentos" }
                p { class: "muted small", "Avaliações de clientes reais. Aparecem na página da loja com a média de estrelas." }
                if st.read().testimonials.is_empty() { p { class: "muted small", "Nenhum depoimento ainda." } }
                for (i, tm) in st.read().testimonials.clone().into_iter().enumerate() {
                    div { key: "{i}", class: "testimonial-row",
                        div { class: "row",
                            label { class: "review-photo", title: if tm.photo_url.is_some() { "Trocar foto do cliente" } else { "Enviar foto do cliente" },
                                if let Some(u) = &tm.photo_url { img { src: "{u}", alt: "" } } else { span { class: "icon", aria_hidden: "true", "add_a_photo" } }
                                input { id: "review-photo-{i}", r#type: "file", accept: "image/*", class: "visually-hidden", aria_label: "Foto do cliente",
                                    onchange: move |_| async move {
                                        let ev = document::eval(crate::photos::SHRINK_JS);
                                        let _ = ev.send(format!("review-photo-{i}"));
                                        let _ = ev.send(1);
                                        let imgs: Vec<String> = ev.await.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
                                        let Some(img) = imgs.into_iter().next() else { return };
                                        match crate::photos::upload_store_image(img).await {
                                            Ok(url) => { if let Some(t) = st.write().testimonials.get_mut(i) { t.photo_url = Some(url); } }
                                            Err(e) => msg.set(Some(Err(crate::ui::clean_err(&e)))),
                                        }
                                    } }
                            }
                            input { aria_label: "Nome do cliente", placeholder: "Nome do cliente", value: "{tm.name}", oninput: move |e| st.write().testimonials[i].name = e.value() }
                            select { aria_label: "Estrelas", value: "{tm.stars}", onchange: move |e| st.write().testimonials[i].stars = e.value().parse().unwrap_or(5),
                                for n in (1u8..=5).rev() { option { value: "{n}", selected: tm.stars == n, "{n} ★" } }
                            }
                            input { aria_label: "Quando", placeholder: "Há 1 semana", value: "{tm.date.clone().unwrap_or_default()}", oninput: move |e| st.write().testimonials[i].date = Some(e.value()) }
                            button { r#type: "button", class: "round danger", aria_label: "Remover depoimento", onclick: move |_| { st.write().testimonials.remove(i); },
                                span { class: "icon", aria_hidden: "true", "delete" } }
                        }
                        input { aria_label: "O que o cliente disse", placeholder: "O que o cliente disse", value: "{tm.text}", oninput: move |e| st.write().testimonials[i].text = e.value() }
                    }
                }
                if st.read().testimonials.len() < 30 {
                    button { r#type: "button", class: "tonal small", onclick: move |_| st.write().testimonials.push(Testimonial { stars: 5, ..Default::default() }),
                        span { class: "icon", aria_hidden: "true", "add" } " Adicionar" }
                }
            }
            fieldset { legend { span { class: "icon", aria_hidden: "true", "visibility" } "O que mostrar" }
                label { class: "check", input { r#type: "checkbox", checked: st.read().is_public, onchange: move |e| st.write().is_public = e.checked() } "Loja publicada" }
                label { class: "check", input { r#type: "checkbox", checked: st.read().show_products, onchange: move |e| st.write().show_products = e.checked() } "Produtos da vitrine" }
                label { class: "check", input { r#type: "checkbox", checked: st.read().show_services, onchange: move |e| st.write().show_services = e.checked() } "Serviços e preços" }
                label { "Preço dos serviços"
                    select { value: st.read().price_mode.clone(), onchange: move |e| st.write().price_mode = e.value(),
                        option { value: "from", "A partir de" } option { value: "consult", "Sob consulta" } }
                }
            }
            match msg() {
                Some(Ok(())) => rsx! { p { class: "ok", role: "status", "Salvo." } },
                Some(Err(m)) => rsx! { p { class: "error", role: "alert", "{m}" } },
                None => rsx! {},
            }
            div { class: "sticky-bottom", span { class: "muted small", "Salve para atualizar a sua loja online." } button { r#type: "submit", span { class: "icon", aria_hidden: "true", "save" } " Salvar" } }
        }
        }
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;
    fn s(line: &str, dev: &str, mode: &str, p: Option<f64>) -> PublicService {
        PublicService { line_name: Some(line.into()), device_name: Some(dev.into()), service_name: Some("Tela".into()), price_mode: Some(mode.into()), price_from: p, ..Default::default() }
    }
    #[test]
    fn modelos() {
        assert_eq!(model_slug("iPhone 13 Pro Max"), "iphone-13-pro-max");
        assert_eq!(model_slug("Galaxy S23+"), "galaxy-s23-plus");
        assert_eq!(model_slug("  Moto G (5ª) "), "moto-g-5");
        let g = group_by_model(&[s("Apple", "iPhone 11", "from", Some(300.0)), s("Apple", "iPhone 9", "consult", None), s("Apple", "iPhone 11", "from", Some(250.0)), s("", "Xyz", "from", Some(0.0))]);
        assert_eq!(g.iter().map(|m| m.device.as_str()).collect::<Vec<_>>(), ["iPhone 9", "iPhone 11", "Xyz"]);
        assert_eq!((g[1].services.len(), g[1].min_price), (2, Some(250.0)));
        assert_eq!((g[0].min_price, g[2].line.as_str(), g[2].min_price), (None, "Outros", None));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validacoes() {
        assert!(valid_slug("minha-loja") && !valid_slug("Minha Loja") && !valid_slug("ab"));
        assert_eq!(safe_url("javascript:alert(1)"), "");
        assert_eq!(safe_url("https://x.com/a.jpg"), "https://x.com/a.jpg");
    }
}

/// Seção "Avaliações" da vitrine (StoreReviews do TS): média, distribuição e depoimentos.
#[component]
fn Reviews(list: Vec<Testimonial>, url: String) -> Element {
    let mut all = use_signal(|| false);
    if list.is_empty() {
        return rsx! {};
    }
    let (count, avg) = review_stats(&list);
    let avg_txt = format!("{avg:.1}").replace('.', ",");
    let dist: Vec<(u8, usize)> = (1..=5).rev().map(|n| (n, list.iter().filter(|t| t.stars == n).count())).collect();
    let shown: Vec<Testimonial> = if all() { list.clone() } else { list.iter().take(6).cloned().collect() };
    let stars = |v: f64| (1..=5).map(|i| if f64::from(i) <= v.round() { '★' } else { '☆' }).collect::<String>();
    rsx! {
        section { id: "avaliacoes", class: "reviews",
            h2 { "Avaliações" }
            div { class: "reviews-grid",
                div { class: "card reviews-summary",
                    div { class: "reviews-score",
                        p { class: "big", "{avg_txt}" }
                        span { class: "stars", aria_label: "{avg:.1} de 5 estrelas", "{stars(avg)}" }
                        small { class: "muted", "{count} " if count == 1 { "avaliação" } else { "avaliações" } }
                    }
                    div { class: "reviews-dist",
                        for (n, c) in dist {
                            div { key: "{n}", class: "dist-row",
                                span { "{n}" }
                                div { class: "bar", div { class: "fill", style: "width: {c * 100 / count}%" } }
                            }
                        }
                    }
                    if !url.is_empty() {
                        a { class: "btn secondary block", href: "{url}", target: "_blank", rel: "noopener noreferrer",
                            span { class: "icon", aria_hidden: "true", "rate_review" } " Avaliar no Google" }
                    }
                }
                div { class: "reviews-list",
                    for (i, t) in shown.iter().enumerate() {
                        div { key: "{i}", class: "card review",
                            div { class: "review-head",
                                if let Some(ph) = &t.photo_url { img { class: "avatar", src: "{ph}", alt: "" } }
                                else { span { class: "avatar", aria_hidden: "true", "{t.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()}" } }
                                div { strong { "{t.name}" } if let Some(d) = &t.date { small { class: "muted", " · {d}" } } }
                            }
                            span { class: "stars", aria_label: "{t.stars} de 5 estrelas", "{stars(f64::from(t.stars))}" }
                            if !t.text.is_empty() { p { "{t.text}" } }
                        }
                    }
                    if list.len() > 6 && !all() {
                        button { r#type: "button", class: "secondary", onclick: move |_| all.set(true), "Ver todas as {count} avaliações" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;
    #[test]
    fn media_das_avaliacoes() {
        let t = |s| Testimonial { stars: s, name: "Cliente".into(), ..Default::default() };
        assert_eq!(review_stats(&[]), (0, 0.0));
        assert_eq!(review_stats(&[t(5), t(4), t(3)]), (3, 4.0));
        let parsed: Vec<Testimonial> = serde_json::from_str(r#"[{"name":"Ana","text":"Ótimo","photoUrl":"https://x.test/a.jpg"}]"#).unwrap();
        assert_eq!((parsed[0].stars, parsed[0].photo_url.as_deref()), (5, Some("https://x.test/a.jpg")));
    }
    /// Renderiza a seção de avaliações com dados de exemplo e confere o HTML.
    #[cfg(feature = "server")]
    #[test]
    fn secao_de_avaliacoes_renderiza() {
        let list: Vec<Testimonial> = (0..8).map(|i| Testimonial { name: format!("Cliente {i}"), stars: if i == 0 { 3 } else { 5 }, text: "Ótimo serviço".into(), ..Default::default() }).collect();
        let mut dom = VirtualDom::new_with_props(Reviews, ReviewsProps { list, url: "https://exemplo.test/review".into() });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("Avaliações"));
        assert!(html.contains("4,8"), "média 4,75 arredondada: {html}");
        assert!(html.contains("8 avaliações"));
        assert_eq!(html.matches("class=\"card review\"").count(), 6, "mostra só 6 antes de Ver todas");
        assert!(html.contains("Ver todas as 8 avaliações"));
        assert!(html.contains("Avaliar no Google"));
        // Sem depoimentos, a seção não aparece
        let mut empty = VirtualDom::new_with_props(Reviews, ReviewsProps { list: vec![], url: String::new() });
        empty.rebuild_in_place();
        assert!(!dioxus::ssr::render(&empty).contains("Avaliações"));
    }
}
