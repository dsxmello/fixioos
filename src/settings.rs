//! Configurações: dados da loja, conta (cashback e taxas), equipe e troca de loja.
use crate::pay::{CardFees, MAX_INSTALLMENTS};
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StoreProfile {
    pub store_name: Option<String>,
    pub phone: Option<String>,
    pub whatsapp: Option<String>,
    pub email: Option<String>,
    pub cnpj: Option<String>,
    pub address: Option<String>,
    pub cep: Option<String>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub opening_hours: Option<String>,
    pub instagram: Option<String>,
    pub about_text: Option<String>,
    pub technician_name: Option<String>,
    pub warranty_terms_text: Option<String>,
    pub cashback_percent: Option<f64>,
    pub welcome_cashback_bonus: Option<f64>,
    pub technician_description: Option<String>,
    pub warranty_days: Option<i64>,
    pub max_installments: Option<i64>,
    pub default_margin: Option<f64>,
    pub default_labor: Option<f64>,
    pub service_in_store: Option<bool>,
    pub service_on_site: Option<bool>,
    pub service_on_site_fee: Option<f64>,
    pub service_pickup: Option<bool>,
    pub service_pickup_fee: Option<f64>,
    pub business_type: Option<String>,
    pub google_reviews_url: Option<String>,
}

const PROFILE_COLS: &str = "store_name,phone,whatsapp,email,cnpj,address,cep,city,state,opening_hours,instagram,about_text,technician_name,warranty_terms_text,cashback_percent,welcome_cashback_bonus,technician_description,warranty_days,max_installments,default_margin,default_labor,service_in_store,service_on_site,service_on_site_fee,service_pickup,service_pickup_fee,business_type,google_reviews_url";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub profile: StoreProfile,
    pub fees: CardFees,
}

#[server]
pub async fn load_settings() -> Result<Settings, ServerFnError> {
    use crate::api::db::Db;
    #[derive(Deserialize)]
    struct Row {
        #[serde(flatten)]
        profile: StoreProfile,
        card_fees: Option<serde_json::Value>,
        default_card_fee: Option<f64>,
    }
    let db = Db::new().await?;
    let tenant = db.tenant().await?;
    let rows: Vec<Row> = db.get("profiles", &[("select", format!("{PROFILE_COLS},card_fees,default_card_fee")), ("user_id", format!("eq.{tenant}"))]).await?;
    Ok(match rows.into_iter().next() {
        Some(r) => Settings { fees: CardFees::from_json(r.card_fees.as_ref().unwrap_or(&serde_json::Value::Null), r.default_card_fee), profile: r.profile },
        None => Settings { profile: StoreProfile::default(), fees: CardFees::default() },
    })
}

/// Grava o perfil da loja (o banco exige a permissão "settings").
#[server]
pub async fn save_settings(s: Settings) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    use serde_json::json;
    let p = &s.profile;
    let texts = [&p.store_name, &p.phone, &p.whatsapp, &p.email, &p.cnpj, &p.cep, &p.city, &p.state, &p.instagram, &p.technician_name, &p.business_type];
    // Link de avaliação vai para clientes: só https
    let review = p.google_reviews_url.as_deref().unwrap_or("").trim();
    if !review.is_empty() && (!review.starts_with("https://") || !text_ok(review, 500)) {
        return Err(fail("O link de avaliação do Google precisa começar com https://"));
    }
    if texts.iter().any(|v| !text_ok(v.as_deref().unwrap_or(""), 200))
        || [&p.address, &p.opening_hours].iter().any(|v| !text_ok(v.as_deref().unwrap_or(""), 500))
        || [&p.about_text, &p.warranty_terms_text, &p.technician_description].iter().any(|v| !text_ok(v.as_deref().unwrap_or(""), 5000))
        || !(0..=3650).contains(&p.warranty_days.unwrap_or(90))
        || !(1..=i64::from(MAX_INSTALLMENTS)).contains(&p.max_installments.unwrap_or(12))
        || !(0.0..=1000.0).contains(&p.default_margin.unwrap_or(0.0))
        || [p.default_labor, p.service_on_site_fee, p.service_pickup_fee].iter().any(|v| !money_ok(v.unwrap_or(0.0)))
        || !(0.0..=100.0).contains(&p.cashback_percent.unwrap_or(5.0))
        || !money_ok(p.welcome_cashback_bonus.unwrap_or(0.0))
        || !(0.0..=100.0).contains(&s.fees.debit)
        || s.fees.credit.iter().any(|(n, f)| !(1..=MAX_INSTALLMENTS).contains(n) || !(0.0..=100.0).contains(f))
    {
        return Err(fail("Valores inválidos."));
    }
    let credit: serde_json::Map<String, serde_json::Value> = s.fees.credit.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
    let db = Db::new().await?;
    let tenant = db.tenant().await?;
    db.patch_by("profiles", "user_id", &tenant, &json!({
        "store_name": opt(&p.store_name), "phone": opt(&p.phone), "whatsapp": opt(&p.whatsapp), "email": opt(&p.email),
        "cnpj": opt(&p.cnpj), "address": opt(&p.address), "cep": opt(&p.cep), "city": opt(&p.city), "state": opt(&p.state),
        "opening_hours": opt(&p.opening_hours), "instagram": opt(&p.instagram), "about_text": opt(&p.about_text),
        "technician_name": opt(&p.technician_name), "warranty_terms_text": opt(&p.warranty_terms_text),
        "cashback_percent": p.cashback_percent.unwrap_or(5.0), "welcome_cashback_bonus": p.welcome_cashback_bonus.unwrap_or(0.0),
        "card_fees": { "debit": s.fees.debit, "credit": credit },
        "technician_description": opt(&p.technician_description), "warranty_days": p.warranty_days.unwrap_or(90),
        "max_installments": p.max_installments.unwrap_or(12), "default_margin": p.default_margin.unwrap_or(0.0),
        "default_labor": p.default_labor.unwrap_or(0.0), "service_in_store": p.service_in_store.unwrap_or(true),
        "service_on_site": p.service_on_site.unwrap_or(false), "service_on_site_fee": p.service_on_site_fee.unwrap_or(0.0),
        "service_pickup": p.service_pickup.unwrap_or(false), "service_pickup_fee": p.service_pickup_fee.unwrap_or(0.0),
        "business_type": opt(&p.business_type), "google_reviews_url": opt(&p.google_reviews_url),
    }))
    .await?;
    // A vitrine lê o link de avaliação da configuração da loja (como o TS grava)
    let rows: Vec<serde_json::Value> = db.get("stores", &[("select", "config".into()), ("owner_id", format!("eq.{tenant}"))]).await?;
    if let Some(mut config) = rows.into_iter().next().map(|r| r["config"].clone()).filter(|c| c.is_object()) {
        config["googleReviewsUrl"] = json!(review);
        db.patch_by("stores", "owner_id", &tenant, &json!({ "config": config })).await?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub user_id: String,
    pub role: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub permissions: Option<std::collections::BTreeMap<String, bool>>,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TenantRef {
    pub tenant_id: String,
    pub role: Option<String>,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Team {
    pub tenant_id: Option<String>,
    pub role: Option<String>,
    pub tenants: Vec<TenantRef>,
    pub members: Vec<Member>,
}

pub const PERMISSIONS: [(&str, &str); 8] = [
    ("cash", "Usar o caixa"),
    ("cash_close", "Fechar o caixa"),
    ("financial", "Ver o financeiro"),
    ("costs", "Ver custos e lucro"),
    ("catalog_edit", "Editar catálogo e estoque"),
    ("settings", "Mexer nas configurações"),
    ("parts_order", "Pedir peças"),
    ("suppliers_pay", "Pagar fornecedores"),
];

#[server]
pub async fn load_team() -> Result<Team, ServerFnError> {
    use crate::api::db::Db;
    #[derive(Deserialize)]
    struct Ctx {
        tenant_id: Option<String>,
        role: Option<String>,
        #[serde(default)]
        tenants: Vec<TenantRef>,
    }
    let db = Db::new().await?;
    let ctx: Ctx = db.rpc("my_team_context", &serde_json::json!({})).await?;
    let members: Vec<Member> = match &ctx.tenant_id {
        Some(t) => db.get("store_members", &[
            ("select", "user_id,role,display_name,email,permissions,active".into()),
            ("tenant_id", format!("eq.{t}")),
            ("order", "created_at.asc".into()),
        ]).await?,
        None => vec![],
    };
    Ok(Team { tenant_id: ctx.tenant_id, role: ctx.role, tenants: ctx.tenants, members })
}

#[server]
pub async fn switch_store(tenant_id: String) -> Result<(), ServerFnError> {
    crate::api::db::check_id(&tenant_id)?;
    crate::api::db::Db::new().await?.call("switch_tenant", &serde_json::json!({ "p_tenant_id": tenant_id })).await
}

#[server]
pub async fn update_member(user_id: String, display_name: String, permissions: std::collections::BTreeMap<String, bool>, active: bool) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    check_id(&user_id)?;
    if display_name.trim().is_empty() || !text_ok(&display_name, 80) || permissions.keys().any(|k| !PERMISSIONS.iter().any(|(p, _)| p == k)) {
        return Err(fail("Dados inválidos."));
    }
    Db::new().await?
        .call("team_update_member", &serde_json::json!({
            "p_user_id": user_id, "p_display_name": display_name.trim(), "p_permissions": permissions, "p_active": active,
        }))
        .await
}

/// Dono cria o login de um funcionário (igual a server/teamHandler.ts do TS).
#[server]
pub async fn create_member(email: String, password: String, display_name: String, permissions: std::collections::BTreeMap<String, bool>) -> Result<(), ServerFnError> {
    use crate::api::{db::Db, sb::*};
    use reqwest::Method;
    use serde_json::json;
    let email = email.trim().to_lowercase();
    let name: String = display_name.trim().chars().take(80).collect();
    let valid_email = email.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !email.contains(char::is_whitespace));
    if !valid_email {
        return Err(fail("Informe um e-mail válido."));
    }
    if password.chars().count() < 6 {
        return Err(fail("A senha precisa ter pelo menos 6 caracteres."));
    }
    if name.is_empty() {
        return Err(fail("Informe o nome do funcionário."));
    }
    let perms: serde_json::Map<String, serde_json::Value> =
        PERMISSIONS.iter().map(|(k, _)| (k.to_string(), json!(permissions.get(*k).copied().unwrap_or(false)))).collect();

    // Quem chama e em qual loja: resolvido pelo banco com o login do usuário
    let db = Db::new().await?;
    #[derive(Deserialize)]
    struct Ctx {
        tenant_id: Option<String>,
        role: Option<String>,
    }
    let ctx: Ctx = db.rpc("my_team_context", &json!({})).await?;
    let tenant = ctx.tenant_id.ok_or_else(|| fail("Sessão expirada. Entre novamente."))?;
    if ctx.role.as_deref() != Some("owner") {
        return Err(fail("Só o dono da loja gerencia a equipe."));
    }
    #[derive(Deserialize)]
    struct Me {
        id: String,
    }
    let me: Me = json(req(Method::GET, "/auth/v1/user", Some(&db.token))?).await?;

    let res = admin_req(Method::POST, "/auth/v1/admin/users")?
        .json(&json!({
            "email": email, "password": password, "email_confirm": true,
            "app_metadata": { "invited_tenant": tenant }, "user_metadata": { "display_name": name },
        }))
        .send()
        .await
        .map_err(|_| fail("Não foi possível criar o login agora."))?;
    if res.status().as_u16() == 422 {
        return Err(fail("Este e-mail já tem uma conta no FixioOS. Use outro e-mail."));
    }
    if !res.status().is_success() {
        return Err(fail("Não foi possível criar o login agora."));
    }
    let new_id = res.json::<Me>().await.map_err(|_| fail("Resposta inválida."))?.id;

    let member = admin_req(Method::POST, "/rest/v1/store_members")?
        .header("Prefer", "return=minimal")
        .json(&json!({
            "tenant_id": tenant, "user_id": new_id, "role": "member", "display_name": name,
            "email": email, "permissions": perms, "created_by": me.id,
        }))
        .send()
        .await;
    let member_ok = matches!(&member, Ok(r) if r.status().is_success());
    if !member_ok {
        // Desfaz o login criado para não deixar conta solta
        let _ = admin_req(Method::DELETE, &format!("/auth/v1/admin/users/{new_id}"))?.send().await;
        let body = match member { Ok(r) => r.text().await.unwrap_or_default(), Err(_) => String::new() };
        return Err(fail(if body.contains("LIMITE_EQUIPE") { "Seu plano inclui até 3 funcionários por loja." } else { "Não foi possível adicionar o funcionário agora." }));
    }
    let _ = admin_req(Method::PATCH, &format!("/rest/v1/profiles?user_id=eq.{new_id}"))?.json(&json!({ "active_tenant_id": tenant })).send().await;
    // O gatilho de novo cadastro pode ter criado loja e assinatura próprias para o funcionário: remove
    let _ = admin_req(Method::DELETE, &format!("/rest/v1/store_members?user_id=eq.{new_id}&tenant_id=eq.{new_id}"))?.send().await;
    let _ = admin_req(Method::DELETE, &format!("/rest/v1/subscriptions?user_id=eq.{new_id}"))?.send().await;
    Ok(())
}

#[server]
/// Gera uma senha provisória aleatória (no servidor, gerador seguro) e devolve ao dono.
pub async fn reset_member_password(user_id: String) -> Result<String, ServerFnError> {
    use crate::api::{db::*, sb::*};
    use reqwest::Method;
    check_id(&user_id)?;
    let password: String = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();
    let db = Db::new().await?;
    #[derive(Deserialize)]
    struct Ctx {
        tenant_id: Option<String>,
        role: Option<String>,
    }
    let ctx: Ctx = db.rpc("my_team_context", &serde_json::json!({})).await?;
    if ctx.role.as_deref() != Some("owner") {
        return Err(fail("Só o dono da loja gerencia a equipe."));
    }
    // Confere que é funcionário DESTA loja (lido com o login do dono, via RLS)
    let rows: Vec<serde_json::Value> = db.get("store_members", &[
        ("select", "id".into()), ("tenant_id", format!("eq.{}", ctx.tenant_id.unwrap_or_default())),
        ("user_id", format!("eq.{user_id}")), ("role", "eq.member".into()),
    ]).await?;
    if rows.is_empty() {
        return Err(fail("Funcionário não encontrado."));
    }
    send(admin_req(Method::PUT, &format!("/auth/v1/admin/users/{user_id}"))?.json(&serde_json::json!({ "password": password }))).await?;
    Ok(password)
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Store,
    Account,
    Team,
    Look,
    Alerts,
    Print,
    Tools,
}

const TABS: [(Tab, &str, &str); 7] = [
    (Tab::Store, "storefront", "Dados da Loja"),
    (Tab::Account, "person", "Conta"),
    (Tab::Team, "groups", "Equipe"),
    (Tab::Look, "palette", "Aparência"),
    (Tab::Alerts, "notifications", "Notificações"),
    (Tab::Print, "print", "Impressão"),
    (Tab::Tools, "build", "Integrações"),
];

/// Nomes das abas na versão TypeScript.
fn tab_from_slug(s: &str) -> Option<Tab> {
    Some(match s {
        "loja" => Tab::Store,
        "conta" => Tab::Account,
        "equipe" => Tab::Team,
        "aparencia" => Tab::Look,
        "notificacoes" => Tab::Alerts,
        "impressao" => Tab::Print,
        "integracoes" => Tab::Tools,
        _ => return None,
    })
}

#[component]
pub fn SettingsPage() -> Element {
    let mut tab = use_signal(|| Tab::Store);
    // Abre na aba do endereço antigo (/settings/equipe -> /configuracoes#equipe)
    use_effect(move || {
        spawn(async move {
            if let Ok(h) = document::eval("return location.hash.slice(1);").await {
                if let Some(t) = tab_from_slug(h.as_str().unwrap_or_default()) {
                    tab.set(t);
                }
            }
        });
    });
    rsx! {
        main { class: "page settings",
            header { class: "page-head",
                div { h1 { "Configurações" } p { class: "muted sub", "Gerencie sua assistência, perfil e preferências." } }
            }
            div { class: "settings-layout",
                nav { class: "settings-tabs", role: "tablist", aria_label: "Seções",
                    for (t, icon, l) in TABS {
                        button { role: "tab", aria_selected: tab() == t, class: if tab() == t { "nav-item active" } else { "nav-item" }, onclick: move |_| tab.set(t),
                            span { class: "icon", aria_hidden: "true", "{icon}" } span { "{l}" }
                        }
                    }
                    Link { class: "nav-item", to: crate::Route::OnlineStore {}, span { class: "icon", aria_hidden: "true", "storefront" } span { "Loja Online" } }
                }
                div { class: "settings-body",
                    // Chave por aba: o painel é recriado e entra com animação
                    for k in std::iter::once(tab() as u8) {
                        div { key: "{k}", class: "tab-panel",
                            match tab() {
                                Tab::Team => rsx! { TeamTab {} },
                                Tab::Look => rsx! { crate::layout::ThemePicker {} },
                                Tab::Alerts => rsx! { AlertsTab {} },
                                Tab::Tools => rsx! { ToolsTab {} },
                                t => rsx! { ProfileTab { key: "{t as u8}", tab: t } },
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ProfileTab(tab: Tab) -> Element {
    let data = use_resource(load_settings);
    rsx! {
        match &*data.read() {
            None => rsx! { crate::ui::Loading {} },
            Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
            Some(Ok(s)) => rsx! { ProfileForm { initial: s.clone(), tab } },
        }
    }
}

/// Liga/desliga acessível (role=switch), no lugar do botão-pílula do app TypeScript.
#[component]
pub fn Switch(label: String, checked: bool, on_change: EventHandler<bool>) -> Element {
    rsx! {
        button { r#type: "button", role: "switch", aria_checked: "{checked}", aria_label: "{label}", class: if checked { "switch on" } else { "switch" },
            onclick: move |_| on_change.call(!checked), span {} }
    }
}

#[component]
fn ProfileForm(initial: Settings, tab: Tab) -> Element {
    let mut st = use_signal(|| initial.clone());
    let mut msg = use_signal(|| None::<Result<String, String>>);
    let mut auto_print = use_signal(|| false);
    use_effect(move || {
        spawn(async move {
            let v = document::eval("return localStorage.getItem('autoPrint') === 'true';").await.ok().and_then(|v| v.as_bool()).unwrap_or(false);
            auto_print.set(v);
        });
    });
    let save = move |e: FormEvent| async move {
        e.prevent_default();
        msg.set(Some(save_settings(st()).await.map(|_| "Salvo.".to_string()).map_err(|e| crate::ui::clean_err(&e))));
    };
    macro_rules! f {
        ($label:expr, $field:ident) => { f!($label, $field, "text") };
        ($label:expr, $field:ident, $kind:expr) => {
            rsx! { Field { label: $label, kind: $kind, value: s(&st.read().profile.$field), on_input: move |v| st.write().profile.$field = Some(v) } }
        };
    }
    let p = st.read().profile.clone();
    let fees = st.read().fees.clone();
    let modes = [
        ("store", "Na Loja", p.service_in_store.unwrap_or(true), None),
        ("home_repair_service", "Domicílio", p.service_on_site.unwrap_or(false), Some(p.service_on_site_fee.unwrap_or(0.0))),
        ("local_shipping", "Leva e Traz", p.service_pickup.unwrap_or(false), Some(p.service_pickup_fee.unwrap_or(0.0))),
    ];
    rsx! {
        form { class: "form", onsubmit: save,
            match tab {
                Tab::Store => rsx! {
                    section { class: "card form",
                        h2 { "Identidade" }
                        p { class: "muted small", "Nome e dados legais. Aparecem na loja online, nas OS e nos recibos." }
                        {f!("Nome da loja", store_name)}
                        div { class: "row", {f!("CNPJ (opcional)", cnpj)} {f!("Ramo de atuação", business_type)} }
                        Area { label: "Sobre a loja", value: s(&p.about_text), on_input: move |v| st.write().profile.about_text = Some(v) }
                    }
                    section { class: "card form",
                        h2 { "Contato" }
                        p { class: "muted small", "Como os clientes falam com você" }
                        div { class: "row", {f!("WhatsApp (com DDD)", whatsapp, "tel")} {f!("Telefone fixo", phone, "tel")} }
                        div { class: "row", {f!("E-mail", email, "email")} {f!("Instagram", instagram)} }
                        {f!("Horário de funcionamento", opening_hours)}
                    }
                    section { class: "card form",
                        h2 { "Endereço" }
                        p { class: "muted small", "Onde os clientes levam os aparelhos. O CEP preenche o resto." }
                        Field { label: "CEP", value: s(&p.cep), on_input: move |v: String| {
                            st.write().profile.cep = Some(v.clone());
                            let d: String = v.chars().filter(char::is_ascii_digit).collect();
                            if d.len() == 8 {
                                spawn(async move {
                                    let js = format!("try {{ const r = await fetch('https://viacep.com.br/ws/{d}/json/'); const j = await r.json(); return j.erro ? null : j; }} catch (e) {{ return null; }}");
                                    if let Ok(j) = document::eval(&js).await {
                                        let g = |k: &str| j[k].as_str().filter(|x| !x.is_empty()).map(String::from);
                                        if g("localidade").is_some() {
                                            let addr = [g("logradouro"), g("bairro")].into_iter().flatten().collect::<Vec<_>>().join(", ");
                                            let mut w = st.write();
                                            if !addr.is_empty() { w.profile.address = Some(addr); }
                                            w.profile.city = g("localidade");
                                            w.profile.state = g("uf");
                                        }
                                    }
                                });
                            }
                        } }
                        {f!("Rua, número e bairro", address)}
                        div { class: "row", {f!("Cidade", city)} {f!("UF", state)} }
                        {f!("Link de avaliação do Google", google_reviews_url, "url")}
                    }
                },
                Tab::Print => rsx! {
                    section { class: "card form",
                        h2 { "Regras de Impressão" }
                        div { class: "switch-row",
                            div { strong { "Impressão automática" } small { class: "muted", "Abre a impressão assim que uma OS nova é salva (neste aparelho)." } }
                            Switch { label: "Imprimir ordem de serviço automaticamente", checked: auto_print(), on_change: move |v: bool| {
                                auto_print.set(v);
                                document::eval(&format!("localStorage.setItem('autoPrint', '{v}')"));
                            } }
                        }
                        Area { label: "Termos de garantia (impressos na OS)", rows: 8, value: s(&p.warranty_terms_text), on_input: move |v| st.write().profile.warranty_terms_text = Some(v) }
                    }
                },
                _ => rsx! {
                    section { class: "card form",
                        h2 { "Identidade do Técnico" }
                        {f!("Seu Nome Profissional", technician_name)}
                        Area { label: "Descrição (aparece na loja online)", value: s(&p.technician_description), on_input: move |v| st.write().profile.technician_description = Some(v) }
                    }
                    section { class: "card form",
                        h2 { "Regras de Negócio" }
                        div { class: "row",
                            Number { label: "Garantia (Dias)", value: p.warranty_days.unwrap_or(90), on_input: move |v: i64| st.write().profile.warranty_days = Some(v) }
                            Number { label: "Máx. Parcelas", value: p.max_installments.unwrap_or(12), on_input: move |v: i64| st.write().profile.max_installments = Some(v) }
                        }
                    }
                    section { class: "card form",
                        h2 { "Padrões de Precificação e Serviços" }
                        div { class: "row",
                            Money { label: "Margem Padrão na Peça (%)", value: p.default_margin.unwrap_or(0.0), on_input: move |v| st.write().profile.default_margin = Some(v) }
                            Money { label: "Mão de Obra Padrão (R$)", value: p.default_labor.unwrap_or(0.0), on_input: move |v| st.write().profile.default_labor = Some(v) }
                        }
                    }
                    section { class: "card form",
                        h2 { "Programa de Fidelidade & Cashback" }
                        div { class: "row",
                            Money { label: "Porcentagem de Cashback (%)", value: p.cashback_percent.unwrap_or(5.0), on_input: move |v| st.write().profile.cashback_percent = Some(v) }
                            Money { label: "Bônus de Boas-Vindas (R$)", value: p.welcome_cashback_bonus.unwrap_or(15.0), on_input: move |v| st.write().profile.welcome_cashback_bonus = Some(v) }
                        }
                    }
                    section { class: "card form",
                        h2 { "Taxas da maquininha (%)" }
                        Money { label: "Débito", value: fees.debit, on_input: move |v| st.write().fees.debit = v }
                        div { class: "fees",
                            for n in 1..=MAX_INSTALLMENTS {
                                label { "Crédito {n}x"
                                    input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal",
                                        value: fees.credit.get(&n).map(|v| v.to_string()).unwrap_or_default(),
                                        placeholder: if n > 1 { "igual à anterior" } else { "" },
                                        oninput: move |e| {
                                            let v = e.value();
                                            let mut w = st.write();
                                            if v.trim().is_empty() && n > 1 { w.fees.credit.remove(&n); } else { w.fees.credit.insert(n, parse_money(&v)); }
                                        } }
                                }
                            }
                        }
                        p { class: "muted", "Parcela sem taxa própria usa a taxa da maior parcela configurada abaixo dela." }
                    }
                    section { class: "card form",
                        h2 { "Modalidades de Atendimento" }
                        div { class: "modes",
                            for (i, (icon, label, on, fee)) in modes.into_iter().enumerate() {
                                div { key: "{i}", class: if on { "mode on" } else { "mode" },
                                    div { class: "mode-head",
                                        span { class: "icon", aria_hidden: "true", "{icon}" }
                                        Switch { label: "Ativar modalidade {label}", checked: on, on_change: move |v: bool| {
                                            let mut w = st.write();
                                            match i { 0 => w.profile.service_in_store = Some(v), 1 => w.profile.service_on_site = Some(v), _ => w.profile.service_pickup = Some(v) }
                                        } }
                                    }
                                    strong { "{label}" }
                                    if let Some(fee) = fee {
                                        Money { label: "Taxa (R$)", value: fee, on_input: move |v| {
                                            let mut w = st.write();
                                            if i == 1 { w.profile.service_on_site_fee = Some(v) } else { w.profile.service_pickup_fee = Some(v) }
                                        } }
                                    }
                                }
                            }
                        }
                    }
                },
            }
            match msg() {
                Some(Ok(m)) => rsx! { p { class: "ok", role: "status", "{m}" } },
                Some(Err(m)) => rsx! { p { class: "error", role: "alert", "{m}" } },
                None => rsx! {},
            }
            div { class: "sticky-bottom", span { class: "muted small", "Salve para aplicar as mudanças." } button { r#type: "submit", span { class: "icon", aria_hidden: "true", "save" } " Salvar" } }
        }
    }
}

/// Tipos de aviso que podem ter o push desligado (iguais aos do app TypeScript).
pub const PUSH_KINDS: [(&str, &str, &str); 7] = [
    ("os_ready_not_picked", "Aparelho pronto p/ retirada", "OS concluída que o cliente não veio buscar"),
    ("os_stalled", "OS parada", "Sem movimento há vários dias"),
    ("part_late", "Peça atrasada", "Comprada e não chegou"),
    ("quote_no_reply", "Orçamento sem resposta", "Cliente não respondeu ao orçamento"),
    ("cash_open_yesterday", "Caixa aberto de ontem", "Caixa do dia anterior sem fechar"),
    ("warranty_ending", "Garantia vencendo", "Oportunidade de oferta (película/limpeza)"),
    ("manual", "Lembretes com hora marcada", "Seus lembretes manuais e de agenda"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alerts {
    pub quiet_start: i64,
    pub quiet_end: i64,
    pub disabled: Vec<String>,
}

#[server]
pub async fn load_alerts() -> Result<Option<Alerts>, ServerFnError> {
    let db = crate::api::db::Db::new().await?;
    let tenant = db.tenant().await?;
    let rows: Vec<serde_json::Value> = db.get("stores", &[("select", "config".into()), ("owner_id", format!("eq.{tenant}"))]).await?;
    Ok(rows.first().map(|r| {
        let a = &r["config"]["alerts"];
        Alerts {
            quiet_start: a["quiet_hours_start"].as_i64().unwrap_or(20),
            quiet_end: a["quiet_hours_end"].as_i64().unwrap_or(8),
            disabled: a["push_disabled_kinds"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(String::from)).collect(),
        }
    }))
}

/// Grava só config.alerts, preservando o resto da configuração da loja.
#[server]
pub async fn save_alerts(a: Alerts) -> Result<(), ServerFnError> {
    use crate::api::sb::fail;
    if !(0..24).contains(&a.quiet_start) || !(0..24).contains(&a.quiet_end) || a.disabled.iter().any(|k| !PUSH_KINDS.iter().any(|(id, _, _)| id == k)) {
        return Err(fail("Valores inválidos."));
    }
    let db = crate::api::db::Db::new().await?;
    let tenant = db.tenant().await?;
    let rows: Vec<serde_json::Value> = db.get("stores", &[("select", "config".into()), ("owner_id", format!("eq.{tenant}"))]).await?;
    let mut config = rows.into_iter().next().map(|r| r["config"].clone()).filter(|c| c.is_object()).ok_or_else(|| fail("Crie a loja online primeiro."))?;
    let mut alerts = config["alerts"].as_object().cloned().unwrap_or_default();
    alerts.insert("quiet_hours_start".into(), a.quiet_start.into());
    alerts.insert("quiet_hours_end".into(), a.quiet_end.into());
    alerts.insert("push_disabled_kinds".into(), a.disabled.into());
    config["alerts"] = alerts.into();
    db.patch_by("stores", "owner_id", &tenant, &serde_json::json!({ "config": config })).await
}

#[component]
fn AlertsTab() -> Element {
    let data = use_resource(load_alerts);
    let mut cur = use_signal(|| None::<Alerts>);
    let mut msg = use_signal(|| None::<Result<String, String>>);
    let a = cur().or_else(|| data.read().as_ref().and_then(|r| r.as_ref().ok()).cloned().flatten());
    let save = move |n: Alerts| async move {
        cur.set(Some(n.clone()));
        msg.set(Some(save_alerts(n).await.map(|_| "Salvo.".to_string()).map_err(|e| crate::ui::clean_err(&e))));
    };
    let hours = |sel: i64| rsx! { for h in 0..24 { option { value: "{h}", selected: h == sel, "{h:02}:00" } } };
    rsx! {
        section { class: "card form",
            h2 { "Notificações Push & PWA" }
            p { class: "muted", "Receba os avisos da loja no celular ou no computador, mesmo com o app fechado." }
            crate::push::PushToggle {}
            details { class: "muted",
                summary { "Instalar no iPhone / iPad" }
                p { "1. Toque no botão Compartilhar (quadrado com seta para cima) no Safari. 2. Role e toque em Adicionar à Tela de Início. 3. Toque em Adicionar. Depois abra o app pela tela inicial e ative as notificações." }
            }
        }
        section { class: "card form",
            h2 { "Horário Silencioso & Tipos de Aviso" }
            match (&*data.read(), a) {
                (None, _) => rsx! { crate::ui::Loading { compact: true } },
                (Some(Err(e)), _) => rsx! { p { class: "error", "{crate::ui::clean_err(e)}" } },
                (_, None) => rsx! { p { class: "muted", "Crie a loja online (Configurações › Loja Online) para configurar os avisos." } },
                (_, Some(a)) => {
                    let a2 = a.clone();
                    let a3 = a.clone();
                    rsx! {
                        p { class: "muted", "Avisos urgentes chegam a qualquer hora; os demais esperam o fim do horário silencioso." }
                        div { class: "row",
                            label { "Silêncio a partir de"
                                select { onchange: move |e| { let mut n = a2.clone(); n.quiet_start = e.value().parse().unwrap_or(20); spawn(save(n)); }, {hours(a.quiet_start)} }
                            }
                            label { "Até"
                                select { onchange: move |e| { let mut n = a3.clone(); n.quiet_end = e.value().parse().unwrap_or(8); spawn(save(n)); }, {hours(a.quiet_end)} }
                            }
                        }
                        for (id, label, desc) in PUSH_KINDS {
                            div { key: "{id}", class: "switch-row",
                                div { strong { "{label}" } small { class: "muted", "{desc}" } }
                                Switch { label: format!("{} push de {label}", if a.disabled.iter().any(|k| k == id) { "Ligar" } else { "Desligar" }), checked: !a.disabled.iter().any(|k| k == id), on_change: {
                                    let a = a.clone();
                                    move |on: bool| {
                                        let mut n = a.clone();
                                        n.disabled.retain(|k| k != id);
                                        if !on { n.disabled.push(id.to_string()); }
                                        spawn(save(n));
                                    }
                                } }
                            }
                        }
                    }
                }
            }
            match msg() {
                Some(Ok(m)) => rsx! { p { class: "ok", role: "status", "{m}" } },
                Some(Err(m)) => rsx! { p { class: "error", role: "alert", "{m}" } },
                None => rsx! {},
            }
        }
    }
}

#[component]
fn ToolsTab() -> Element {
    let mut done = use_signal(|| false);
    let confirm = crate::ui::use_confirm();
    rsx! {
        section { class: "card form",
            h2 { "Ajuda e Diagnóstico" }
            p { class: "muted", "Se algo não carregar como deveria, atualize a página. Persistindo, limpe os dados locais abaixo: sua conta e os dados da loja ficam no servidor e não são apagados." }
        }
        section { class: "card form",
            h2 { "Cache do Navegador e Dados Locais" }
            p { class: "muted", "Apaga preferências deste aparelho (tema, impressão automática) e o cache do app. Você continua conectado." }
            button { class: "secondary", onclick: move |_| {
                confirm.ask("Limpar dados locais?", "Preferências deste aparelho e o cache do app serão apagados. Você continua conectado.", "Limpar", crate::ui::Tone::Warning, move || {
                    document::eval("localStorage.clear(); sessionStorage.clear(); if (window.caches) caches.keys().then(ks => ks.forEach(k => caches.delete(k)));");
                    done.set(true);
                });
            }, "Limpar dados locais" }
            if done() { p { class: "ok", role: "status", "Dados locais apagados. Atualize a página." } }
        }
    }
}

#[component]
fn TeamTab() -> Element {
    let mut team = use_resource(load_team);
    let mut new = use_signal(|| None::<(String, String, String)>);
    let mut perms = use_signal(std::collections::BTreeMap::<String, bool>::new);
    let mut error = use_signal(|| None::<String>);
    let mut ok = use_signal(|| None::<String>);

    let create = move |e: FormEvent| async move {
        e.prevent_default();
        let Some((name, email, pass)) = new() else { return };
        match create_member(email, pass, name, perms()).await {
            Ok(()) => {
                new.set(None);
                team.restart();
            }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let toggle = move |(m, key, value): (Member, String, Option<bool>)| async move {
        let mut p = m.permissions.clone().unwrap_or_default();
        let active = match value {
            Some(v) => { p.insert(key, v); m.active }
            None => !m.active,
        };
        match update_member(m.user_id.clone(), m.display_name.clone().unwrap_or_default(), p, active).await {
            Ok(()) => team.restart(),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let reset = move |user_id: String| async move {
        match reset_member_password(user_id).await {
            Ok(pass) => ok.set(Some(format!("Nova senha provisória: {pass} — passe ao funcionário e peça para trocar."))),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };
    let switch = move |id: String| async move {
        match switch_store(id).await {
            // Recarrega do zero para não misturar dados das duas lojas
            Ok(()) => { let _ = document::eval("location.assign('/painel')"); }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };

    rsx! {
        ErrorMsg { error: error() }
        if let Some(m) = ok() { p { class: "ok", role: "status", "{m}" } }
        match &*team.read() {
            None => rsx! { crate::ui::Loading {} },
            Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
            Some(Ok(t)) => {
                let owner = t.role.as_deref() == Some("owner");
                rsx! {
                    if t.tenants.len() > 1 {
                        section { class: "card",
                            h2 { "Suas lojas" }
                            for tr in t.tenants.iter() {
                                div { class: "item-row",
                                    span { "{tr.name.clone().unwrap_or_default()}" }
                                    if Some(&tr.tenant_id) == t.tenant_id.as_ref() { span { class: "badge", "Atual" } } else {
                                        button { class: "secondary", onclick: { let id = tr.tenant_id.clone(); move |_| switch(id.clone()) }, "Usar esta" }
                                    }
                                }
                            }
                        }
                    }
                    if owner {
                        button { onclick: move |_| new.set(Some(Default::default())), "+ Funcionário" }
                    } else {
                        p { class: "muted", "Só o dono da loja gerencia a equipe." }
                    }
                    if let Some((name, email, pass)) = new() {
                        form { class: "card form", onsubmit: create,
                            Field { label: "Nome *", required: true, value: name, on_input: move |v| new.write().as_mut().unwrap().0 = v }
                            Field { label: "E-mail de login *", kind: "email", required: true, value: email, on_input: move |v| new.write().as_mut().unwrap().1 = v }
                            Field { label: "Senha inicial (mín. 6) *", kind: "password", required: true, value: pass, on_input: move |v| new.write().as_mut().unwrap().2 = v }
                            fieldset { legend { "Permissões" }
                                for (k, l) in PERMISSIONS {
                                    label { class: "check",
                                        input { r#type: "checkbox", checked: perms.read().get(k).copied().unwrap_or(false), onchange: move |e| { perms.write().insert(k.into(), e.checked()); } }
                                        "{l}"
                                    }
                                }
                            }
                            div { class: "actions",
                                button { r#type: "submit", "Criar login" }
                                button { r#type: "button", class: "secondary", onclick: move |_| new.set(None), "Cancelar" }
                            }
                        }
                    }
                    for m in t.members.iter() {
                        section { key: "{m.user_id}", class: "card",
                            div { class: "os-head",
                                strong { "{m.display_name.clone().or(m.email.clone()).unwrap_or_default()}" }
                                span { class: "badge", if m.role == "owner" { "Dono" } else if m.active { "Ativo" } else { "Desativado" } }
                            }
                            if let Some(e) = &m.email { p { class: "muted", "{crate::ui::clean_err(&e)}" } }
                            if owner && m.role == "member" {
                                div { class: "checklist",
                                    for (k, l) in PERMISSIONS {
                                        label { class: "check",
                                            input { r#type: "checkbox", checked: m.permissions.as_ref().and_then(|p| p.get(k).copied()).unwrap_or(false),
                                                onchange: { let m = m.clone(); move |e: FormEvent| { spawn(toggle((m.clone(), k.to_string(), Some(e.checked())))); } } }
                                            "{l}"
                                        }
                                    }
                                }
                                div { class: "actions",
                                    button { class: "secondary", onclick: { let m = m.clone(); move |_| toggle((m.clone(), String::new(), None)) },
                                        if m.active { "Desativar" } else { "Reativar" } }
                                    button { class: "secondary", onclick: { let id = m.user_id.clone(); move |_| reset(id.clone()) }, "Gerar nova senha" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tab_slug_tests {
    use super::*;
    #[test]
    fn abas_do_typescript() {
        let all = ["loja", "conta", "equipe", "aparencia", "notificacoes", "impressao", "integracoes"].map(tab_from_slug);
        assert!(all.iter().all(Option::is_some));
        assert!(all.iter().zip(TABS).all(|(t, (want, _, _))| *t == Some(want)), "mesma ordem das abas");
        assert!(tab_from_slug("").is_none() && tab_from_slug("loja-online").is_none());
    }
}
