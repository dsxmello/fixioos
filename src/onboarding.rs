//! Primeiro acesso (configurar a loja) e a consulta de películas compatíveis.
use crate::ui::*;
use dioxus::prelude::*;
use serde::Deserialize;

#[server]
pub async fn needs_setup() -> Result<bool, ServerFnError> {
    let db = crate::api::db::Db::new().await?;
    let tenant = db.tenant().await?;
    #[derive(Deserialize)]
    struct Row {
        setup_completed: Option<bool>,
    }
    let rows: Vec<Row> = db.get("profiles", &[("select", "setup_completed".into()), ("user_id", format!("eq.{tenant}"))]).await?;
    Ok(rows.first().is_some_and(|r| r.setup_completed != Some(true)))
}

/// Salva nome/contato e cria a loja online; com `skip`, só marca como feito.
#[server]
pub async fn finish_setup(skip: bool, name: String, slug: String, phone: String, address: String) -> Result<(), ServerFnError> {
    use crate::api::db::*;
    use serde_json::json;
    let db = Db::new().await?;
    let tenant = db.tenant().await?;
    if !skip {
        let mut store = crate::storefront::my_store().await?;
        store.name = name.trim().into();
        store.slug = slug.trim().to_lowercase();
        let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
        if !digits.is_empty() {
            store.whatsapp = if digits.len() <= 11 { format!("55{digits}") } else { digits };
        }
        store.address = address.trim().into();
        crate::storefront::save_store(store).await?; // valida nome e endereço
        db.patch_by("profiles", "user_id", &tenant, &json!({
            "store_name": name.trim(), "phone": crate::api::db::opt(&Some(phone)), "address": crate::api::db::opt(&Some(address)),
        }))
        .await?;
    }
    db.patch_by("profiles", "user_id", &tenant, &json!({ "setup_completed": true })).await
}

pub fn slugify(s: &str) -> String {
    let map = |c: char| match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        c if c.is_ascii_alphanumeric() => c,
        _ => '-',
    };
    let raw: String = s.to_lowercase().chars().map(map).collect();
    raw.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-").chars().take(40).collect()
}

/// Cartão de boas-vindas no painel, enquanto a loja não foi configurada.
#[component]
pub fn Onboarding() -> Element {
    let mut need = use_resource(needs_setup);
    let mut name = use_signal(String::new);
    let mut slug = use_signal(String::new);
    let mut phone = use_signal(String::new);
    let mut address = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    if !matches!(&*need.read(), Some(Ok(true))) {
        return rsx! {};
    }
    let save = move |skip: bool| async move {
        match finish_setup(skip, name(), slug(), phone(), address()).await {
            Ok(()) => need.restart(),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    rsx! {
        form { class: "card form", onsubmit: move |e: FormEvent| { e.prevent_default(); spawn(save(false)); },
            h2 { "Bem-vindo! Vamos configurar sua loja" }
            Field { label: "Nome da loja *", required: true, value: name(), on_input: move |v: String| { slug.set(slugify(&v)); name.set(v) } }
            Field { label: "Endereço da sua página (letras, números e hífen) *", required: true, value: slug(), on_input: move |v| slug.set(v) }
            div { class: "row",
                Field { label: "WhatsApp", kind: "tel", value: phone(), on_input: move |v| phone.set(v) }
                Field { label: "Endereço", value: address(), on_input: move |v| address.set(v) }
            }
            ErrorMsg { error: error() }
            div { class: "actions",
                button { r#type: "submit", "Salvar" }
                button { r#type: "button", class: "link", onclick: move |_| { spawn(save(true)); }, "Pular por agora" }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Film {
    pub marca: String,
    pub modelo: String,
    pub compat: String,
}

pub fn films() -> Vec<Film> {
    serde_json::from_str(include_str!("peliculas.json")).unwrap_or_default()
}

/// Busca em modelo e na lista de compatíveis, sem diferenciar maiúsculas.
pub fn search_films<'a>(all: &'a [Film], q: &str, brand: &str) -> Vec<&'a Film> {
    let q = q.trim().to_uppercase();
    all.iter()
        .filter(|f| brand.is_empty() || f.marca == brand)
        .filter(|f| q.is_empty() || f.modelo.contains(&q) || f.compat.contains(&q))
        .collect()
}

#[component]
pub fn Films() -> Element {
    let all = use_hook(films);
    let mut q = use_signal(String::new);
    let mut brand = use_signal(String::new);
    let mut brands: Vec<String> = all.iter().map(|f| f.marca.clone()).collect();
    brands.sort();
    brands.dedup();
    let found = search_films(&all, &q(), &brand());
    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "Catálogo" } p { class: "muted sub", "Compatibilidade de películas entre modelos." } }
            }
            crate::ui::CatalogTabs { films: true }
            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Marcas",
                button { role: "tab", aria_selected: brand().is_empty(), class: if brand().is_empty() { "chip active" } else { "chip" }, onclick: move |_| brand.set(String::new()), "Todas" }
                for b in brands.iter().cloned() {
                    button { key: "{b}", role: "tab", aria_selected: brand() == b, class: if brand() == b { "chip active" } else { "chip" },
                        onclick: { let b = b.clone(); move |_| brand.set(b.clone()) }, "{b}" }
                }
            }
            div { class: "searchbar",
                span { class: "icon", aria_hidden: "true", "search" }
                input { r#type: "search", placeholder: "Buscar modelo (ex.: iPhone 11, A32)…", aria_label: "Buscar modelo", value: q, oninput: move |e| q.set(e.value()) }
            }
            p { class: "muted small list-count", "{found.len()} modelo(s)" }
            if found.is_empty() {
                div { class: "empty-state card",
                    span { class: "icon", aria_hidden: "true", "search" }
                    h3 { "Nenhum modelo encontrado" }
                    p { "Tente outro nome ou escolha outra marca." }
                }
            } else {
                div { class: "card flush film-list",
                    div { class: "film-row film-head", aria_hidden: "true", span { "Marca / modelo referência" } span { "Modelos compatíveis" } }
                    for f in found.iter() {
                        div { key: "{f.marca}{f.modelo}", class: "film-row",
                            div { class: "film-model",
                                span { class: "icon tile", aria_hidden: "true", "smartphone" }
                                div { small { "{f.marca}" } strong { "{f.marca} {f.modelo}" } }
                            }
                            div { class: "film-compat",
                                for c in f.compat.split(',').map(str::trim).filter(|c| !c.is_empty()) { span { key: "{c}", class: "mini-chip", "{c}" } }
                            }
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
    fn dados_e_busca() {
        let all = films();
        assert!(all.len() > 50);
        assert!(!search_films(&all, "iphone 11", "").is_empty());
        assert!(search_films(&all, "xr", "APPLE").iter().all(|f| f.marca == "APPLE"));
        assert_eq!(slugify("Assistência do João!"), "assistencia-do-joao");
    }
}
