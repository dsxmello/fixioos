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
}

const PROFILE_COLS: &str = "store_name,phone,whatsapp,email,cnpj,address,cep,city,state,opening_hours,instagram,about_text,technician_name,warranty_terms_text,cashback_percent,welcome_cashback_bonus";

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
    let texts = [&p.store_name, &p.phone, &p.whatsapp, &p.email, &p.cnpj, &p.cep, &p.city, &p.state, &p.instagram, &p.technician_name];
    if texts.iter().any(|v| !text_ok(v.as_deref().unwrap_or(""), 200))
        || [&p.address, &p.opening_hours].iter().any(|v| !text_ok(v.as_deref().unwrap_or(""), 500))
        || [&p.about_text, &p.warranty_terms_text].iter().any(|v| !text_ok(v.as_deref().unwrap_or(""), 5000))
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
    }))
    .await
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
}

#[component]
pub fn SettingsPage() -> Element {
    let mut tab = use_signal(|| Tab::Store);
    rsx! {
        main { class: "page narrow",
            h1 { "Configurações" }
            nav { class: "chips", role: "tablist",
                for (t, l) in [(Tab::Store, "Dados da loja"), (Tab::Account, "Cashback e taxas"), (Tab::Team, "Equipe"), (Tab::Look, "Aparência")] {
                    button { role: "tab", aria_selected: tab() == t, class: if tab() == t { "chip active" } else { "chip" }, onclick: move |_| tab.set(t), "{l}" }
                }
            }
            match tab() {
                Tab::Team => rsx! { TeamTab {} },
                Tab::Look => rsx! { crate::layout::ThemePicker {} },
                t => rsx! { ProfileTab { account: t == Tab::Account } },
            }
        }
    }
}

#[component]
fn ProfileTab(account: bool) -> Element {
    let data = use_resource(load_settings);
    rsx! {
        match &*data.read() {
            None => rsx! { p { "Carregando…" } },
            Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
            Some(Ok(s)) => rsx! { ProfileForm { initial: s.clone(), account } },
        }
    }
}

#[component]
fn ProfileForm(initial: Settings, account: bool) -> Element {
    let mut st = use_signal(|| initial.clone());
    let mut msg = use_signal(|| None::<Result<String, String>>);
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
    rsx! {
        form { class: "card form", onsubmit: save,
            if !account {
                {f!("Nome da loja", store_name)}
                div { class: "row", {f!("Telefone", phone, "tel")} {f!("WhatsApp", whatsapp, "tel")} {f!("E-mail", email, "email")} }
                div { class: "row", {f!("CNPJ", cnpj)} {f!("Instagram", instagram)} }
                {f!("Endereço", address)}
                div { class: "row", {f!("CEP", cep)} {f!("Cidade", city)} {f!("UF", state)} }
                {f!("Horário de funcionamento", opening_hours)}
                {f!("Técnico responsável", technician_name)}
                Area { label: "Sobre a loja", value: s(&p.about_text), on_input: move |v| st.write().profile.about_text = Some(v) }
                Area { label: "Termos de garantia (impressos na OS)", value: s(&p.warranty_terms_text), on_input: move |v| st.write().profile.warranty_terms_text = Some(v) }
            } else {
                h2 { "Cashback" }
                div { class: "row",
                    Money { label: "Cashback por compra (%)", value: p.cashback_percent.unwrap_or(5.0), on_input: move |v| st.write().profile.cashback_percent = Some(v) }
                    Money { label: "Bônus de boas-vindas (R$)", value: p.welcome_cashback_bonus.unwrap_or(15.0), on_input: move |v| st.write().profile.welcome_cashback_bonus = Some(v) }
                }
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
            match msg() {
                Some(Ok(m)) => rsx! { p { class: "ok", role: "status", "{m}" } },
                Some(Err(m)) => rsx! { p { class: "error", role: "alert", "{m}" } },
                None => rsx! {},
            }
            button { r#type: "submit", "Salvar" }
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
            Ok(()) => team.restart(),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
    };

    rsx! {
        ErrorMsg { error: error() }
        if let Some(m) = ok() { p { class: "ok", role: "status", "{m}" } }
        match &*team.read() {
            None => rsx! { p { "Carregando…" } },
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
