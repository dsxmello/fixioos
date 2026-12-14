//! Contratos de intermediação: cadastro, documento, assinaturas e etapas
//! (pagamento → nota fiscal → entrega), mais o formulário e a assinatura do cliente pelo link.
use crate::Route;
use crate::models::{brl, date_br};
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

pub const STATUS: [(&str, &str); 7] = [
    ("draft", "Rascunho"),
    ("awaiting_client_form", "Aguardando dados do cliente"),
    ("pending_signature", "Aguardando assinatura"),
    ("signed", "Assinado"),
    ("paid", "Pago"),
    ("delivered", "Entregue"),
    ("canceled", "Cancelado"),
];
pub const CONDITIONS: [(&str, &str); 5] = [
    ("novo_lacrado", "Novo lacrado"),
    ("seminovo_garantido", "Seminovo com garantia"),
    ("seminovo_grade_a", "Seminovo grade A"),
    ("seminovo_grade_b", "Seminovo grade B"),
    ("usado", "Usado"),
];

pub fn status_label(s: &str) -> &str {
    STATUS.iter().find(|(k, _)| *k == s).map_or(s, |(_, l)| l)
}

/// Campos que a loja preenche. Texto vazio é gravado como "" (várias colunas são NOT NULL).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContractFields {
    pub intermediary_name: String,
    pub intermediary_person_type: String,
    pub intermediary_document: String,
    pub intermediary_email: String,
    pub intermediary_phone: String,
    pub intermediary_street: String,
    pub intermediary_number: String,
    pub intermediary_complement: String,
    pub intermediary_neighborhood: String,
    pub intermediary_city: String,
    pub intermediary_state: String,
    pub intermediary_cep: String,
    pub buyer_name: String,
    pub buyer_document: String,
    pub buyer_rg: String,
    pub buyer_email: String,
    pub buyer_phone: String,
    pub buyer_nationality: String,
    pub buyer_marital_status: String,
    pub buyer_profession: String,
    pub buyer_street: String,
    pub buyer_number: String,
    pub buyer_complement: String,
    pub buyer_neighborhood: String,
    pub buyer_city: String,
    pub buyer_state: String,
    pub buyer_cep: String,
    pub device_model: String,
    pub device_storage: String,
    pub device_color: String,
    pub device_condition: String,
    pub device_notes: String,
    pub total_value: f64,
    pub pix_key: String,
    pub delivery_deadline_days: i64,
    pub delivery_extension_days: i64,
    pub max_delivery_days: i64,
    pub cancellation_fee_percent: f64,
    pub forum_city: String,
    pub contract_city: String,
    pub contract_date: String,
    pub notes: String,
}

impl Default for ContractFields {
    fn default() -> Self {
        Self {
            intermediary_name: String::new(),
            intermediary_person_type: "pf".into(),
            intermediary_document: String::new(),
            intermediary_email: String::new(),
            intermediary_phone: String::new(),
            intermediary_street: String::new(),
            intermediary_number: String::new(),
            intermediary_complement: String::new(),
            intermediary_neighborhood: String::new(),
            intermediary_city: String::new(),
            intermediary_state: String::new(),
            intermediary_cep: String::new(),
            buyer_name: String::new(),
            buyer_document: String::new(),
            buyer_rg: String::new(),
            buyer_email: String::new(),
            buyer_phone: String::new(),
            buyer_nationality: "Brasileira".into(),
            buyer_marital_status: "Solteiro(a)".into(),
            buyer_profession: "Autônomo(a)".into(),
            buyer_street: String::new(),
            buyer_number: String::new(),
            buyer_complement: String::new(),
            buyer_neighborhood: String::new(),
            buyer_city: String::new(),
            buyer_state: String::new(),
            buyer_cep: String::new(),
            device_model: String::new(),
            device_storage: String::new(),
            device_color: String::new(),
            device_condition: "novo_lacrado".into(),
            device_notes: String::new(),
            total_value: 0.0,
            pix_key: String::new(),
            delivery_deadline_days: 7,
            delivery_extension_days: 7,
            max_delivery_days: 14,
            cancellation_fee_percent: 20.0,
            forum_city: String::new(),
            contract_city: String::new(),
            contract_date: String::new(),
            notes: String::new(),
        }
    }
}

impl ContractFields {
    /// Limites de tamanho e faixas numéricas (o conteúdo vai para um documento jurídico).
    pub fn validate(&self, need_buyer: bool) -> Result<(), String> {
        let v = serde_json::to_value(self).map_err(|_| "Dados inválidos.".to_string())?;
        let too_long = v.as_object().into_iter().flatten().any(|(k, x)| {
            x.as_str().is_some_and(|s| s.chars().count() > if k == "notes" || k == "device_notes" { 2000 } else { 200 })
        });
        if too_long {
            return Err("Algum campo passou do tamanho permitido.".into());
        }
        if self.intermediary_name.trim().is_empty() || self.device_model.trim().is_empty() {
            return Err("Preencha a loja (intermediadora) e o aparelho.".into());
        }
        if need_buyer && (self.buyer_name.trim().is_empty() || self.buyer_document.trim().is_empty()) {
            return Err("Preencha nome e CPF do comprador, ou envie o formulário para o cliente preencher.".into());
        }
        let days_ok = |d: i64| (0..=365).contains(&d);
        if !(self.total_value.is_finite() && (0.0..=10_000_000.0).contains(&self.total_value))
            || !days_ok(self.delivery_deadline_days)
            || !days_ok(self.delivery_extension_days)
            || !days_ok(self.max_delivery_days)
            || !(0.0..=100.0).contains(&self.cancellation_fee_percent)
            || !CONDITIONS.iter().any(|(k, _)| *k == self.device_condition)
            || !matches!(self.intermediary_person_type.as_str(), "pf" | "pj")
            || (!self.contract_date.is_empty() && days_from_civil(&self.contract_date).is_none())
        {
            return Err("Valores inválidos.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Signature {
    pub signed: bool,
    pub signature_image: Option<String>,
    pub signed_at: Option<String>,
    pub signer_name: Option<String>,
    pub signer_ip: Option<String>,
    pub signer_device: Option<String>,
    pub auth_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contract {
    pub id: String,
    pub contract_number: String,
    pub status: String,
    pub public_token: String,
    pub created_at: String,
    pub client_form_submitted: bool,
    #[serde(flatten)]
    pub f: ContractFields,
    pub buyer_signature: Signature,
    pub intermediary_signature: Signature,
    pub payment_confirmed: bool,
    pub payment_confirmed_at: Option<String>,
    pub invoice_number: Option<String>,
    pub invoice_date: Option<String>,
    pub invoice_key: Option<String>,
    pub invoice_url: Option<String>,
    pub device_imei: Option<String>,
    pub device_serial: Option<String>,
    pub delivered_at: Option<String>,
    pub delivered_to: Option<String>,
}

#[cfg(feature = "server")]
fn from_row(mut v: serde_json::Value) -> Result<Contract, ServerFnError> {
    // null vira o padrão do campo (o banco tem colunas nulas que aqui são texto)
    if let Some(o) = v.as_object_mut() {
        o.retain(|_, x| !x.is_null());
    }
    serde_json::from_value(v).map_err(|_| crate::api::sb::fail("Contrato inválido."))
}

#[server]
pub async fn list_contracts() -> Result<Vec<Contract>, ServerFnError> {
    let rows: Vec<serde_json::Value> = crate::api::db::Db::new().await?
        .get("contracts", &[("select", "*".into()), ("order", "created_at.desc".into()), ("limit", "500".into())])
        .await?;
    rows.into_iter().map(from_row).collect()
}

#[server]
pub async fn get_contract(id: String) -> Result<Contract, ServerFnError> {
    use crate::api::{db::*, sb::fail};
    check_id(&id)?;
    let rows: Vec<serde_json::Value> = Db::new().await?.get("contracts", &[("select", "*".into()), ("id", format!("eq.{id}"))]).await?;
    from_row(rows.into_iter().next().ok_or_else(|| fail("Contrato não encontrado."))?)
}

/// Valores iniciais de um contrato novo, com os dados da loja.
#[server]
pub async fn contract_defaults() -> Result<ContractFields, ServerFnError> {
    let s = crate::settings::load_settings().await?.profile;
    let t = |o: Option<String>| o.unwrap_or_default();
    Ok(ContractFields {
        intermediary_person_type: if s.cnpj.as_deref().is_some_and(|c| !c.is_empty()) { "pj" } else { "pf" }.into(),
        intermediary_name: t(s.store_name),
        intermediary_document: t(s.cnpj),
        intermediary_email: t(s.email),
        intermediary_phone: t(s.whatsapp.or(s.phone)),
        intermediary_street: t(s.address),
        intermediary_city: t(s.city.clone()),
        intermediary_state: t(s.state.clone()),
        intermediary_cep: t(s.cep),
        contract_city: match (s.city, s.state) {
            (Some(c), Some(st)) if !c.is_empty() => format!("{c}/{st}"),
            _ => String::new(),
        },
        ..Default::default()
    })
}

/// Cria (id None) ou atualiza. `send_form`: o cliente preenche os próprios dados pelo link.
#[server]
pub async fn save_contract(id: Option<String>, f: ContractFields, send_form: bool) -> Result<String, ServerFnError> {
    use crate::api::{db::*, sb::fail};
    f.validate(!send_form).map_err(fail)?;
    let db = Db::new().await?;
    let mut body = serde_json::to_value(&f).map_err(|_| fail("Dados inválidos."))?;
    let o = body.as_object_mut().unwrap();
    for k in ["contract_date"] {
        if o[k].as_str() == Some("") {
            o.insert(k.into(), serde_json::Value::Null);
        }
    }
    o.insert("value_in_words".into(), number_in_words(f.total_value).into());
    match id {
        Some(id) => {
            check_id(&id)?;
            let cur = get_contract(id.clone()).await?;
            if cur.buyer_signature.signed {
                return Err(fail("Contrato já assinado pelo cliente: não pode mais ser alterado."));
            }
            db.patch("contracts", &id, &body).await?;
            Ok(id)
        }
        None => {
            let year = &crate::ui::utc_iso_in(0)[..4];
            let existing: Vec<serde_json::Value> = db.get("contracts", &[("select", "id".into())]).await?;
            o.insert("user_id".into(), db.tenant().await?.into());
            o.insert("contract_number".into(), format!("#{:03}/{year}", existing.len() + 1).into());
            o.insert("title".into(), format!("CONTRATO DE INTERMEDIAÇÃO DE PRODUTOS DA LINHA APPLE {year}").into());
            o.insert("public_token".into(), format!("ct_{}", uuid::Uuid::new_v4().simple()).into());
            o.insert("status".into(), if send_form { "awaiting_client_form" } else { "pending_signature" }.into());
            if f.contract_date.is_empty() {
                o.insert("contract_date".into(), crate::ui::utc_iso_in(0)[..10].into());
            }
            #[derive(Deserialize)]
            struct Id {
                id: String,
            }
            // O PostgREST devolve a lista das linhas criadas
            let created: Vec<Id> = db.insert("contracts", &body).await?;
            created.into_iter().next().map(|r| r.id).ok_or_else(|| fail("Resposta inválida do servidor."))
        }
    }
}

#[server]
pub async fn delete_contract(id: String) -> Result<(), ServerFnError> {
    crate::api::db::Db::new().await?.delete("contracts", &id).await
}

/// Imagem PNG da assinatura desenhada (data URL), com limite de tamanho.
fn valid_signature(img: &str) -> bool {
    img.starts_with("data:image/png;base64,") && img.len() < 400_000
}

#[cfg(feature = "server")]
fn request_meta() -> (String, String) {
    let Some(ctx) = dioxus::fullstack::FullstackContext::current() else { return Default::default() };
    let parts = ctx.parts_mut();
    let h = |k: &str| parts.headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let ip = h("x-forwarded-for").split(',').next().unwrap_or_default().trim().to_string();
    (if ip.is_empty() { h("x-real-ip") } else { ip }, h("user-agent").chars().take(300).collect())
}

/// Assinatura na loja: da intermediadora, ou do comprador presencialmente.
#[server]
pub async fn sign_contract(id: String, party: String, image: String) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    if !valid_signature(&image) {
        return Err(fail("Assinatura inválida."));
    }
    let c = get_contract(id.clone()).await?;
    let (ip, device) = request_meta();
    let now = crate::ui::utc_iso_in(0);
    let hash = format!("AUTH-{}", uuid::Uuid::new_v4().simple().to_string().to_uppercase());
    let body = match party.as_str() {
        "intermediary" => serde_json::json!({ "intermediary_signature": {
            "signed": true, "signature_image": image, "signed_at": now, "signer_name": c.f.intermediary_name, "auth_hash": hash } }),
        "buyer" if !c.buyer_signature.signed => serde_json::json!({ "status": "signed", "buyer_signature": {
            "signed": true, "signature_image": image, "signed_at": now, "signer_name": c.f.buyer_name,
            "signer_ip": format!("{ip} (assinatura presencial)"), "signer_device": device, "auth_hash": hash } }),
        _ => return Err(fail("Assinatura inválida.")),
    };
    Db::new().await?.patch("contracts", &id, &body).await
}

/// Etapas depois da assinatura: stage = paid | invoice | delivered | status.
#[server]
pub async fn contract_stage(id: String, stage: String, data: std::collections::BTreeMap<String, String>) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    use serde_json::json;
    if data.values().any(|v| v.chars().count() > 500) {
        return Err(fail("Dados inválidos."));
    }
    let c = get_contract(id.clone()).await?;
    let g = |k: &str| data.get(k).map(|s| s.trim()).filter(|s| !s.is_empty());
    let now = crate::ui::utc_iso_in(0);
    let body = match stage.as_str() {
        "paid" => {
            let mut b = json!({ "payment_confirmed": true, "payment_confirmed_at": now });
            if c.status == "signed" {
                b["status"] = "paid".into();
            }
            b
        }
        "invoice" => {
            if g("invoice_date").is_some_and(|d| days_from_civil(d).is_none()) {
                return Err(fail("Data inválida."));
            }
            json!({ "invoice_number": g("invoice_number"), "invoice_date": g("invoice_date"), "invoice_key": g("invoice_key"),
                    "invoice_url": g("invoice_url").filter(|u| u.starts_with("https://")),
                    "device_imei": g("device_imei"), "device_serial": g("device_serial") })
        }
        "delivered" => {
            // Data e hora informadas (horário do aparelho); sem elas, agora
            let when = match (g("delivered_at"), g("tz")) {
                (Some(l), Some(tz)) => crate::ui::local_to_ts(l, tz).ok_or_else(|| fail("Data inválida."))?,
                _ => now,
            };
            json!({ "status": "delivered", "delivered_at": when, "delivered_to": g("delivered_to"), "delivery_notes": g("delivery_notes") })
        }
        "status" => {
            let s = g("status").unwrap_or_default();
            if !STATUS.iter().any(|(k, _)| *k == s) {
                return Err(fail("Situação inválida."));
            }
            json!({ "status": s })
        }
        _ => return Err(fail("Ação inválida.")),
    };
    Db::new().await?.patch("contracts", &id, &body).await
}

// ---------- link público ----------

fn valid_token(t: &str) -> bool {
    (10..=80).contains(&t.len()) && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[server]
pub async fn contract_by_token(token: String) -> Result<Option<Contract>, ServerFnError> {
    use crate::api::sb::*;
    if !valid_token(&token) {
        return Ok(None);
    }
    let v: serde_json::Value = json(req(reqwest::Method::POST, "/rest/v1/rpc/get_contract_by_token", None)?.json(&serde_json::json!({ "p_token": token }))).await?;
    if v.is_null() {
        return Ok(None);
    }
    let mut c = from_row(v)?;
    c.id.clear(); // o visitante não precisa do id interno
    Ok(Some(c))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BuyerForm {
    pub buyer_name: String,
    pub buyer_document: String,
    pub buyer_rg: String,
    pub buyer_nationality: String,
    pub buyer_marital_status: String,
    pub buyer_profession: String,
    pub buyer_phone: String,
    pub buyer_email: String,
    pub buyer_cep: String,
    pub buyer_street: String,
    pub buyer_number: String,
    pub buyer_complement: String,
    pub buyer_neighborhood: String,
    pub buyer_city: String,
    pub buyer_state: String,
    pub buyer_instagram: String,
    pub buyer_how_met_us: String,
}

impl BuyerForm {
    pub fn validate(&self) -> Result<(), String> {
        let v = serde_json::to_value(self).map_err(|_| "Dados inválidos.".to_string())?;
        if v.as_object().into_iter().flatten().any(|(_, x)| x.as_str().is_some_and(|s| s.chars().count() > 200)) {
            return Err("Algum campo passou do tamanho permitido.".into());
        }
        let digits = |s: &str| s.chars().filter(char::is_ascii_digit).count();
        if self.buyer_name.trim().is_empty() || digits(&self.buyer_document) != 11 {
            return Err("Informe seu nome completo e um CPF válido (11 dígitos).".into());
        }
        if !self.buyer_email.contains('@') || digits(&self.buyer_phone) < 10 {
            return Err("Informe e-mail e WhatsApp com DDD.".into());
        }
        if self.buyer_street.trim().is_empty() || self.buyer_city.trim().is_empty() || self.buyer_state.trim().is_empty() {
            return Err("Preencha o endereço (rua, cidade e UF).".into());
        }
        Ok(())
    }
}

#[server]
pub async fn submit_buyer_form(token: String, form: BuyerForm) -> Result<(), ServerFnError> {
    use crate::api::sb::*;
    if !valid_token(&token) {
        return Err(fail("Link inválido."));
    }
    form.validate().map_err(fail)?;
    let mut payload = serde_json::to_value(&form).map_err(|_| fail("Dados inválidos."))?;
    for (_, v) in payload.as_object_mut().unwrap().iter_mut() {
        if let Some(s) = v.as_str() {
            *v = s.trim().into();
        }
    }
    send(req(reqwest::Method::POST, "/rest/v1/rpc/submit_contract_form_by_token", None)?.json(&serde_json::json!({ "p_token": token, "p_payload": payload }))).await?;
    Ok(())
}

#[server]
pub async fn sign_by_token(token: String, image: String) -> Result<(), ServerFnError> {
    use crate::api::sb::*;
    if !valid_token(&token) || !valid_signature(&image) {
        return Err(fail("Assinatura inválida."));
    }
    let c = contract_by_token(token.clone()).await?.ok_or_else(|| fail("Contrato não encontrado."))?;
    if c.status == "awaiting_client_form" || c.status == "draft" || c.status == "canceled" {
        return Err(fail("Este contrato ainda não está pronto para assinatura."));
    }
    let (ip, device) = request_meta();
    let sig = serde_json::json!({
        "signature_image": image, "signer_name": c.f.buyer_name, "signer_ip": if ip.is_empty() { "não informado".into() } else { ip },
        "signer_device": device, "auth_hash": format!("AUTH-{}", uuid::Uuid::new_v4().simple().to_string().to_uppercase()),
    });
    send(req(reqwest::Method::POST, "/rest/v1/rpc/sign_contract_by_token", None)?.json(&serde_json::json!({ "p_token": token, "p_signature": sig }))).await?;
    Ok(())
}

// ---------- texto ----------

/// Valor por extenso em reais.
pub fn number_in_words(amount: f64) -> String {
    const UNITS: [&str; 10] = ["", "um", "dois", "três", "quatro", "cinco", "seis", "sete", "oito", "nove"];
    const TEENS: [&str; 10] = ["dez", "onze", "doze", "treze", "quatorze", "quinze", "dezesseis", "dezessete", "dezoito", "dezenove"];
    const TENS: [&str; 10] = ["", "", "vinte", "trinta", "quarenta", "cinquenta", "sessenta", "setenta", "oitenta", "noventa"];
    const HUNDREDS: [&str; 10] = ["", "cento", "duzentos", "trezentos", "quatrocentos", "quinhentos", "seiscentos", "setecentos", "oitocentos", "novecentos"];
    fn group(n: u64) -> String {
        if n == 100 {
            return "cem".into();
        }
        let (h, r) = (n / 100, n % 100);
        let mut parts = vec![];
        if h > 0 {
            parts.push(HUNDREDS[h as usize].to_string());
        }
        if (10..20).contains(&r) {
            parts.push(TEENS[(r - 10) as usize].into());
        } else {
            if r >= 20 {
                parts.push(TENS[(r / 10) as usize].into());
            }
            if r % 10 > 0 {
                parts.push(UNITS[(r % 10) as usize].into());
            }
        }
        parts.join(" e ")
    }
    if !amount.is_finite() || amount <= 0.0 {
        return "zero reais".into();
    }
    let total = (amount * 100.0).round() as u64;
    let (int, cents) = (total / 100, total % 100);
    let mut out = match int {
        0 => String::new(),
        1 => "um real".into(),
        _ => {
            let mut p = vec![];
            let (mi, th, un) = (int / 1_000_000, int / 1000 % 1000, int % 1000);
            if mi > 0 {
                p.push(if mi == 1 { "um milhão".into() } else { format!("{} milhões", group(mi)) });
            }
            if th > 0 {
                p.push(if th == 1 { "mil".into() } else { format!("{} mil", group(th)) });
            }
            if un > 0 {
                p.push(group(un));
            }
            let de = if un == 0 && th == 0 { " de" } else { "" };
            format!("{}{de} reais", p.join(" e "))
        }
    };
    if cents > 0 {
        let c = if cents == 1 { "um centavo".into() } else { format!("{} centavos", group(cents)) };
        out = if out.is_empty() { c } else { format!("{out} e {c}") };
    }
    out
}

fn n_words(n: f64) -> String {
    number_in_words(n).trim_end_matches(" reais").trim_end_matches(" de").to_string()
}

pub fn format_doc(v: &str) -> String {
    let d: String = v.chars().filter(char::is_ascii_digit).collect();
    match d.len() {
        11 => format!("{}.{}.{}-{}", &d[..3], &d[3..6], &d[6..9], &d[9..]),
        14 => format!("{}.{}.{}/{}-{}", &d[..2], &d[2..5], &d[5..8], &d[8..12], &d[12..]),
        _ => v.to_string(),
    }
}

fn date_words(iso: &str) -> String {
    const M: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
    match days_from_civil(iso) {
        Some(d) => {
            let (y, m, day) = civil_from_days(d);
            format!("{day} de {} de {y}", M[(m - 1) as usize])
        }
        None => iso.to_string(),
    }
}

fn address(parts: [(&str, &str); 6]) -> String {
    let [street, number, compl, hood, city, cep] = parts;
    [
        street.1.to_string(),
        if number.1.is_empty() { String::new() } else { format!("nº {}", number.1) },
        compl.1.to_string(),
        if hood.1.is_empty() { String::new() } else { format!("Bairro {}", hood.1) },
        if city.1.is_empty() { String::new() } else { format!("{} - {}", city.1, city.0) },
        if cep.1.is_empty() { String::new() } else { format!("CEP {}", cep.1) },
    ]
    .into_iter()
    .filter(|s| !s.trim().is_empty())
    .collect::<Vec<_>>()
    .join(", ")
}

#[component]
pub fn ContractDocument(c: Contract) -> Element {
    let f = &c.f;
    let year = f.contract_date.get(..4).or(c.created_at.get(..4)).unwrap_or_default().to_string();
    let i_addr = address([("", &f.intermediary_street), ("", &f.intermediary_number), ("", &f.intermediary_complement), ("", &f.intermediary_neighborhood), (&f.intermediary_state, &f.intermediary_city), ("", &f.intermediary_cep)]);
    let b_addr = address([("", &f.buyer_street), ("", &f.buyer_number), ("", &f.buyer_complement), ("", &f.buyer_neighborhood), (&f.buyer_state, &f.buyer_city), ("", &f.buyer_cep)]);
    let pj = f.intermediary_person_type == "pj";
    let fee = f.cancellation_fee_percent;
    let sig = |s: &Signature, who: &str, name: &str| {
        let who = who.to_string();
        let name = name.to_string();
        let s = s.clone();
        rsx! {
            div { class: "sig",
                if let Some(img) = s.signature_image.as_ref().filter(|_| s.signed) { img { src: "{img}", alt: "Assinatura de {who}" } }
                else if s.signed { p { "[Assinado eletronicamente]" } } else { p { class: "muted", "Aguardando assinatura" } }
                hr {}
                strong { "{name}" }
                p { "{who}" }
                if s.signed {
                    small { class: "muted", "Assinado em {s.signed_at.as_deref().map(short_dt).unwrap_or_default()}"
                        if let Some(ip) = &s.signer_ip { " · IP {ip}" }
                        if let Some(h) = &s.auth_hash { br {} "{h}" } }
                }
            }
        }
    };
    rsx! {
        article { class: "contract-doc",
            h1 { "CONTRATO DE INTERMEDIAÇÃO DE PRODUTOS DA LINHA APPLE {year}" }
            p { class: "muted", "Contrato nº {c.contract_number} · Emitido em {date_br(&c.created_at)}" }
            p { strong { "INTERMEDIADORA: " } "{f.intermediary_name}, "
                if pj { "pessoa jurídica de direito privado, inscrita no CNPJ sob o nº " } else { "pessoa física, inscrita no CPF sob o nº " }
                strong { "{format_doc(&f.intermediary_document)}" }
                ", endereço eletrônico {f.intermediary_email}, com endereço à "
                if i_addr.is_empty() { "conforme informado pelo emitente" } else { "{i_addr}" }
                ", neste ato denominada " strong { "Intermediadora" } "." }
            p { strong { "COMPRADOR: " } "{f.buyer_name}, {f.buyer_nationality}, {f.buyer_marital_status}, {f.buyer_profession}, inscrito no CPF nº "
                strong { "{format_doc(&f.buyer_document)}" }
                if !f.buyer_rg.is_empty() { ", portador(a) do RG nº {f.buyer_rg}" }
                ", endereço eletrônico {f.buyer_email}, residente e domiciliado na "
                if b_addr.is_empty() { "conforme informado pelo adquirente" } else { "{b_addr}" }
                "; com a finalidade específica de compromisso de Compra e Venda de Produtos da Linha Apple." }
            h2 { "PRELIMINARMENTE" }
            p { "A Intermediadora realiza o sonho de pessoas interessadas na aquisição de produtos eletrônicos da linha Apple através do processo de importação direta de Fornecedor Nacional e dos Estados Unidos." }
            p { "Considerando que o comprador está ciente que o serviço ora prestado pela Intermediadora é de intermediação de encomenda direta de Fornecedor Nacional e dos Estados Unidos, considerando que o comprador fez contato com a intermediadora através das redes sociais com a intenção de realizar a sua encomenda nos moldes que será explorado abaixo, originando então o desenvolvimento desta relação contratual." }
            p { "Resolvem as partes celebrar o presente contrato, que será regido pelas cláusulas e condições abaixo expostas." }
            h2 { "CLÁUSULA PRIMEIRA – DO OBJETO" }
            p { strong { "1.1. " } "O presente contrato tem por objeto a intermediação realizada pela INTERMEDIADORA na aquisição de produto novo, original e lacrado da linha Apple, junto a fornecedores nacionais e internacionais, em nome do COMPRADOR." }
            p { strong { "1.2. " } "O produto objeto deste contrato é: " strong { "{f.device_model} {f.device_storage} na cor {f.device_color}" } "." }
            h2 { "CLÁUSULA SEGUNDA – DO VALOR E PAGAMENTO" }
            p { strong { "2.1. " } "O valor total do produto é de " strong { "{brl(f.total_value)} ({number_in_words(f.total_value)})" } ", a ser pago à INTERMEDIADORA via pix, no ato da assinatura do presente contrato." }
            p { strong { "2.2. " } "A comprovação do pagamento se dará mediante envio do comprovante à INTERMEDIADORA, sendo o contrato considerado válido após essa confirmação." }
            h2 { "CLÁUSULA TERCEIRA – DO PRAZO E ENTREGA" }
            p { strong { "3.1. " } "O prazo estimado para entrega é de até " strong { "{f.delivery_deadline_days} ({n_words(f.delivery_deadline_days as f64)}) dias úteis" } " após a confirmação do pagamento." }
            p { strong { "3.2. " } "Em casos de força maior, como atrasos alfandegários, escassez de estoque global ou imprevistos logísticos, o prazo poderá ser prorrogado uma única vez por até " strong { "{f.delivery_extension_days} ({n_words(f.delivery_extension_days as f64)}) dias úteis" } ", mediante comunicação prévia ao COMPRADOR." }
            p { strong { "3.3. " } "Caso o produto não seja entregue dentro do prazo total de " strong { "{f.max_delivery_days} ({n_words(f.max_delivery_days as f64)}) dias úteis" } ", o COMPRADOR poderá optar por: solicitar reembolso integral dos valores pagos; ou aguardar nova previsão de entrega." }
            p { strong { "3.4. " } "O reembolso integral será realizado em até 7 (sete) dias úteis após a solicitação formal." }
            p { strong { "3.5. " } "Em caso de extravio, o COMPRADOR poderá escolher entre reembolso integral ou reenvio de um novo produto." }
            h2 { "CLÁUSULA QUARTA – DA GARANTIA E NOTA FISCAL" }
            p { strong { "4.1. " } "A INTERMEDIADORA garante que o produto entregue será novo, original, lacrado e com número de série válido pela Apple." }
            p { strong { "4.2. " } "O produto possui garantia oficial da Apple de 1 (um) ano, contada a partir da ativação do dispositivo, podendo ser validada pelo site oficial da Apple." }
            p { strong { "4.3. " } "A INTERMEDIADORA compromete-se a auxiliar o COMPRADOR no acionamento da garantia junto à Apple." }
            p { strong { "4.4. " } "A nota fiscal será emitida pelo fornecedor responsável pela venda, em nome do COMPRADOR, no ato da expedição do produto, sendo enviada ao WhatsApp informado no mesmo dia do envio ou junto ao recebimento do produto." }
            h2 { "CLÁUSULA QUINTA – DA RESCISÃO E DO REEMBOLSO" }
            p { strong { "5.1. " } "O presente contrato terá vigência até a conclusão dos serviços descritos na Cláusula Primeira." }
            p { strong { "5.2. " } "Em caso de desistência antes da confirmação do pagamento, não haverá cobrança de qualquer valor." }
            p { strong { "5.3. " } "Em caso de desistência após a confirmação do pagamento e início do processo de importação, o COMPRADOR poderá solicitar o cancelamento mediante retenção de " strong { "{fee}% ({n_words(fee)} por cento)" } " do valor pago, a título de custos operacionais e taxas administrativas, além das tarifas cobradas por operadoras de pagamento, se houver." }
            p { strong { "5.4. " } "O reembolso será realizado em até 7 (sete) dias úteis, contados da solicitação formal, mediante depósito na conta informada pelo COMPRADOR." }
            p { strong { "5.5. " } "Caso o produto já tenha sido enviado ou entregue, o cancelamento somente será aceito se o produto estiver em perfeitas condições, sem sinais de uso, com lacre original intacto, acessórios e embalagem completa, devendo ser devolvido no prazo máximo de 7 (sete) dias corridos a contar do recebimento, conforme legislação vigente." }
            p { strong { "5.6. " } "O não atendimento às condições previstas na cláusula anterior implicará perda do direito ao reembolso integral, sendo considerado o contrato plenamente cumprido pela INTERMEDIADORA." }
            h2 { "CLÁUSULA SEXTA – DA CONFIDENCIALIDADE" }
            p { strong { "6.1. " } "O COMPRADOR compromete-se a manter sob sigilo os termos deste contrato, valores e condições comerciais, não podendo divulgar cópias ou informações a terceiros, exceto: para órgãos de defesa do consumidor ou autoridades competentes, em caso de necessidade legítima; para assessoria jurídica ou contábil, se necessário." }
            p { strong { "6.2. " } "O compartilhamento indevido de informações a terceiros com intuito de prejudicar a imagem ou reputação da INTERMEDIADORA ensejará multa de R$ 5.000,00 (cinco mil reais), além da indenização por eventuais prejuízos comprovados." }
            h2 { "CLÁUSULA SÉTIMA – DA PROTEÇÃO DE DADOS (LGPD)" }
            p { strong { "7.1. " } "As partes comprometem-se a cumprir as disposições da Lei Geral de Proteção de Dados (Lei nº 13.709/2018)." }
            p { strong { "7.2. " } "Os dados do COMPRADOR serão utilizados exclusivamente para execução deste contrato, mantidos sob sigilo e segurança, e excluídos após o término da relação, salvo obrigações legais." }
            h2 { "CLÁUSULA OITAVA – DISPOSIÇÕES GERAIS" }
            p { strong { "8.1. " } "A eventual tolerância de uma das partes quanto ao descumprimento de obrigações não implicará renúncia ou novação contratual." }
            p { strong { "8.2. " } "O presente contrato não estabelece vínculo de sociedade, emprego ou representação comercial entre as partes." }
            h2 { "CLÁUSULA NONA – DO FORO" }
            p { "As partes elegem o Foro Central da Comarca de " strong { if f.forum_city.is_empty() { "{f.contract_city}" } else { "{f.forum_city}" } } " para dirimir quaisquer conflitos oriundos deste contrato, com renúncia a qualquer outro, por mais privilegiado que seja." }
            p { class: "right", "{f.contract_city}, {date_words(&f.contract_date)}." }
            div { class: "sigs",
                {sig(&c.buyer_signature, "COMPRADOR", &f.buyer_name)}
                {sig(&c.intermediary_signature, "INTERMEDIADORA", &f.intermediary_name)}
            }
        }
    }
}

// ---------- assinatura desenhada ----------

static PAD_JS: &str = r#"
const c = document.getElementById('sigpad'); if (!c || c.dataset.ready) return; c.dataset.ready = 1;
const r = window.devicePixelRatio || 1; c.width = c.offsetWidth * r; c.height = c.offsetHeight * r;
const x = c.getContext('2d'); x.scale(r, r); x.lineWidth = 2.2; x.lineCap = 'round'; x.strokeStyle = '#111';
let d = false; const p = e => { const b = c.getBoundingClientRect(); return [e.clientX - b.left, e.clientY - b.top]; };
c.addEventListener('pointerdown', e => { d = true; c.dataset.drawn = 1; c.setPointerCapture(e.pointerId); x.beginPath(); x.moveTo(...p(e)); });
c.addEventListener('pointermove', e => { if (d) { x.lineTo(...p(e)); x.stroke(); } });
c.addEventListener('pointerup', () => d = false);
"#;

/// Quadro para assinar com o dedo/mouse; `on_sign` recebe a imagem PNG.
#[component]
pub fn SignaturePad(on_sign: EventHandler<String>, label: String) -> Element {
    let mut error = use_signal(|| None::<String>);
    rsx! {
        div { class: "sigpad-wrap",
            canvas { id: "sigpad", class: "sigpad", aria_label: "Área para assinar", onmounted: move |_| { document::eval(PAD_JS); } }
            div { class: "actions",
                button { r#type: "button", class: "secondary", onclick: move |_| {
                    document::eval("const c=document.getElementById('sigpad'); c.getContext('2d').clearRect(0,0,c.width,c.height); delete c.dataset.drawn;");
                }, "Limpar" }
                button { r#type: "button", onclick: move |_| async move {
                    let v = document::eval("const c=document.getElementById('sigpad'); return c.dataset.drawn ? c.toDataURL('image/png') : '';").await;
                    match v.ok().and_then(|v| v.as_str().map(str::to_string)).filter(|s| !s.is_empty()) {
                        Some(img) => on_sign.call(img),
                        None => error.set(Some("Desenhe a assinatura no quadro.".into())),
                    }
                }, "{label}" }
            }
            ErrorMsg { error: error() }
        }
    }
}

// ---------- telas da loja ----------

#[component]
pub fn Contracts() -> Element {
    let list = use_resource(list_contracts);
    let mut tab = use_signal(|| "all");
    let mut search = use_signal(String::new);
    let signed = |s: &str| matches!(s, "signed" | "paid" | "delivered");
    let items = match &*list.read() { Some(Ok(i)) => i.clone(), _ => vec![] };
    let count = |k: &str| items.iter().filter(|c| match k { "all" => true, "signed" => signed(&c.status), k => c.status == k }).count();
    let q = search().to_lowercase();
    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "Contratos" } p { class: "muted sub", "Gerencie o fluxo de contratos. Envie formulários para o cliente preencher ou crie manualmente." } }
            }
            Link { class: "fab", to: Route::ContractNew {}, aria_label: "Novo contrato",
                span { class: "icon", aria_hidden: "true", "add" } span { "Novo Contrato" } }
            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Situação do contrato",
                for (k, label) in [("all", "Todos"), ("awaiting_client_form", "Aguardando Cliente"), ("pending_signature", "Contrato Gerado"), ("signed", "Assinados")] {
                    button { role: "tab", aria_selected: tab() == k, class: if tab() == k { "chip active" } else { "chip" }, onclick: move |_| tab.set(k),
                        "{label} " span { class: "count", "{count(k)}" } }
                }
            }
            div { class: "searchbar",
                span { class: "icon", aria_hidden: "true", "search" }
                input { r#type: "search", placeholder: "Buscar por cliente, CPF, modelo ou nº do contrato...", aria_label: "Buscar", value: search, oninput: move |e| search.set(e.value()) }
            }
            match &*list.read() {
                None => rsx! { div { class: "os-list", for i in 0..3 { div { key: "{i}", class: "card skeleton" } } } },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(all)) => {
                    let shown: Vec<_> = all.iter()
                        .filter(|c| match tab() { "all" => true, "signed" => signed(&c.status), k => c.status == k })
                        .filter(|c| q.is_empty() || [&c.contract_number, &c.f.buyer_name, &c.f.buyer_document, &c.f.device_model].iter().any(|v| v.to_lowercase().contains(&q)))
                        .cloned().collect();
                    rsx! {
                        if shown.is_empty() {
                            div { class: "empty-state card", span { class: "icon", aria_hidden: "true", "description" } p { "Nenhum contrato encontrado." } }
                        }
                        ul { class: "os-list single",
                            for c in shown {
                                li { key: "{c.id}",
                                    Link { class: "card contract-card", to: Route::ContractView { id: c.id.clone() },
                                        div { class: "contract-meta",
                                            span { class: "mono-pill", "{c.contract_number}" }
                                            small { class: "muted", "{date_br(&c.created_at)}" }
                                            span { class: if signed(&c.status) { "status-pill st-ok" } else if c.status == "awaiting_client_form" { "status-pill st-warn" } else { "status-pill" }, "{status_label(&c.status)}" }
                                        }
                                        div { class: "contract-device",
                                            strong { "{c.f.device_model}" }
                                            small { class: "muted", "{c.f.device_storage} • {c.f.device_color}" }
                                        }
                                        if c.status == "awaiting_client_form" {
                                            p { class: "muted contract-who", span { class: "icon", aria_hidden: "true", "hourglass_top" } em { "Link de formulário enviado. Aguardando dados do cliente..." } }
                                        } else {
                                            p { class: "muted contract-who", span { class: "icon", aria_hidden: "true", "person" } "Comprador: " strong { "{c.f.buyer_name}" } }
                                        }
                                        span { class: "os-price", "{brl(c.f.total_value)}" }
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

#[component]
pub fn ContractNew() -> Element {
    let data = use_resource(contract_defaults);
    rsx! {
        match &*data.read() {
            None => rsx! { crate::ui::Loading {} },
            Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
            Some(Ok(f)) => rsx! { ContractForm { id: None, initial: f.clone() } },
        }
    }
}

#[component]
pub fn ContractEdit(id: String) -> Element {
    let data = use_resource({
        let id = id.clone();
        move || get_contract(id.clone())
    });
    rsx! {
        match &*data.read() {
            None => rsx! { crate::ui::Loading {} },
            Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
            Some(Ok(c)) => rsx! { ContractForm { id: Some(c.id.clone()), initial: c.f.clone() } },
        }
    }
}

#[component]
fn ContractForm(id: Option<String>, initial: ContractFields) -> Element {
    let nav = navigator();
    let mut f = use_signal(|| initial.clone());
    let mut error = use_signal(|| None::<String>);
    let editing = id.is_some();
    let save = use_callback(move |send_form: bool| {
        let id = id.clone();
        spawn(async move {
            if let Err(m) = f.read().validate(!send_form) {
                error.set(Some(m));
                return;
            }
            match save_contract(id, f(), send_form).await {
                Ok(id) => { nav.replace(Route::ContractView { id }); }
                Err(e) => error.set(Some(crate::ui::clean_err(&e))),
            }
        });
    });
    macro_rules! t {
        ($label:expr, $field:ident) => {
            rsx! { Field { label: $label, value: f.read().$field.clone(), on_input: move |v| f.write().$field = v } }
        };
    }
    macro_rules! n {
        ($label:expr, $field:ident) => {
            rsx! { Number { label: $label, value: f.read().$field, on_input: move |v: i64| f.write().$field = v } }
        };
    }
    rsx! {
        main { class: "page new-os",
            header { class: "page-head",
                div { class: "os-title",
                    Link { class: "icon-btn", to: Route::Contracts {}, aria_label: "Voltar para contratos", span { class: "icon", "arrow_back" } }
                    h1 { if editing { "Editar contrato" } else { "Novo contrato" } }
                }
                button { r#type: "submit", form: "fx-contract", class: "pill-btn",
                    span { class: "icon", aria_hidden: "true", "save" } span { "Salvar" } }
            }
            div { class: "os-edit",
            form { id: "fx-contract", class: "card form", onsubmit: move |e: FormEvent| { e.prevent_default(); save(false) },
                fieldset {
                legend { span { class: "icon", aria_hidden: "true", "smartphone" } "Aparelho" }
                div { class: "row", {t!("Modelo *", device_model)} {t!("Armazenamento", device_storage)} {t!("Cor", device_color)} }
                div { class: "row",
                    label { "Condição"
                        select { value: f.read().device_condition.clone(), onchange: move |e| f.write().device_condition = e.value(),
                            for (k, l) in CONDITIONS { option { value: k, "{l}" } } }
                    }
                    Money { label: "Valor total", value: f.read().total_value, on_input: move |v| f.write().total_value = v }
                    {t!("Chave PIX", pix_key)}
                }
                p { class: "muted small", "Valor por extenso: {number_in_words(f.read().total_value)}" }
                }
                fieldset {
                legend { span { class: "icon", aria_hidden: "true", "person" } "Comprador" }
                p { class: "muted small", "Pode deixar em branco e enviar o formulário para o cliente preencher." }
                div { class: "row", {t!("Nome completo", buyer_name)} {t!("CPF", buyer_document)} {t!("RG", buyer_rg)} }
                div { class: "row", {t!("WhatsApp", buyer_phone)} {t!("E-mail", buyer_email)} }
                div { class: "row", {t!("Nacionalidade", buyer_nationality)} {t!("Estado civil", buyer_marital_status)} {t!("Profissão", buyer_profession)} }
                div { class: "row", {t!("Rua", buyer_street)} {t!("Número", buyer_number)} {t!("Complemento", buyer_complement)} }
                div { class: "row", {t!("Bairro", buyer_neighborhood)} {t!("Cidade", buyer_city)} {t!("UF", buyer_state)} {t!("CEP", buyer_cep)} }
                }
                fieldset {
                legend { span { class: "icon", aria_hidden: "true", "store" } "Intermediadora (sua loja)" }
                div { class: "row",
                    {t!("Nome / razão social *", intermediary_name)}
                    label { "Tipo"
                        select { value: f.read().intermediary_person_type.clone(), onchange: move |e| f.write().intermediary_person_type = e.value(),
                            option { value: "pf", "Pessoa física" } option { value: "pj", "Pessoa jurídica" } }
                    }
                    {t!("CPF/CNPJ", intermediary_document)}
                }
                div { class: "row", {t!("E-mail", intermediary_email)} {t!("Telefone", intermediary_phone)} }
                div { class: "row", {t!("Rua", intermediary_street)} {t!("Número", intermediary_number)} {t!("Complemento", intermediary_complement)} }
                div { class: "row", {t!("Bairro", intermediary_neighborhood)} {t!("Cidade", intermediary_city)} {t!("UF", intermediary_state)} {t!("CEP", intermediary_cep)} }
                }
                fieldset {
                legend { span { class: "icon", aria_hidden: "true", "description" } "Prazos e cláusulas" }
                div { class: "row", {n!("Prazo (dias úteis)", delivery_deadline_days)} {n!("Prorrogação (dias)", delivery_extension_days)} {n!("Prazo máximo (dias)", max_delivery_days)} }
                div { class: "row",
                    Money { label: "Retenção na desistência (%)", value: f.read().cancellation_fee_percent, on_input: move |v| f.write().cancellation_fee_percent = v }
                    {t!("Foro (cidade/UF)", forum_city)} {t!("Cidade do contrato", contract_city)}
                    Field { label: "Data", kind: "date", value: f.read().contract_date.clone(), on_input: move |v| f.write().contract_date = v }
                }
                Area { label: "Observações internas", value: f.read().notes.clone(), on_input: move |v| f.write().notes = v }
                }
                ErrorMsg { error: error() }
                div { class: "actions",
                    button { r#type: "submit", "Salvar contrato" }
                    if !editing { button { r#type: "button", class: "secondary", onclick: move |_| save(true), "Salvar e pedir dados ao cliente" } }
                }
            }
            }
        }
    }
}

#[component]
pub fn ContractView(id: String) -> Element {
    let nav = navigator();
    let confirm = crate::ui::use_confirm();
    let mut data = use_resource({
        let id = id.clone();
        move || get_contract(id.clone())
    });
    let base = use_resource(crate::api::public_url);
    let mut error = use_signal(|| None::<String>);
    let mut signing = use_signal(|| None::<&'static str>);
    let mut form = use_signal(std::collections::BTreeMap::<String, String>::new);
    let mut stage_open = use_signal(|| None::<&'static str>);
    let id2 = id.clone();
    let id3 = id.clone();
    let id4 = id.clone();
    let stage = use_callback(move |(s, d): (&'static str, std::collections::BTreeMap<String, String>)| {
        let id = id2.clone();
        spawn(async move {
            match contract_stage(id, s.into(), d).await {
                Ok(()) => { stage_open.set(None); data.restart(); }
                Err(e) => error.set(Some(crate::ui::clean_err(&e))),
            }
        });
    });
    let base_url = match &*base.read() { Some(Ok(b)) => b.clone(), _ => String::new() };

    rsx! {
        main { class: "page contract-view",
            match &*data.read() {
                None => rsx! { crate::ui::Loading {} },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(c)) => {
                    let sign_link = format!("{base_url}/contrato/{}", c.public_token);
                    let form_link = format!("{base_url}/formulario/{}", c.public_token);
                    let first = c.f.buyer_name.split_whitespace().next().unwrap_or_default().to_string();
                    let msg = if c.status == "awaiting_client_form" {
                        format!("Olá{}! Para gerar seu contrato do {}, preencha seus dados aqui: {form_link}", if first.is_empty() { String::new() } else { format!(", {first}") }, c.f.device_model)
                    } else {
                        format!("Olá, {first}! Seu contrato de intermediação do {} está pronto. Confira as cláusulas e assine pelo celular: {sign_link}", c.f.device_model)
                    };
                    let wa = format!("https://wa.me/{}?text={}", crate::public::wa_phone(&c.f.buyer_phone), crate::public::url_encode(&msg));
                    let paid = c.payment_confirmed;
                    let invoiced = c.invoice_number.is_some() || c.device_imei.is_some();
                    let delivered = c.status == "delivered" || c.delivered_at.is_some();
                    rsx! {
                        header { class: "page-head no-print",
                            div { class: "os-title",
                                Link { class: "icon-btn", to: Route::Contracts {}, aria_label: "Voltar para contratos", span { class: "icon", "arrow_back" } }
                                h1 { "Contrato {c.contract_number}" }
                                span { class: "status-pill", "{status_label(&c.status)}" }
                            }
                            div { class: "os-actions",
                                button { class: "round danger", title: "Excluir contrato", aria_label: "Excluir contrato", onclick: move |_| {
                                    let id = id4.clone();
                                    confirm.delete("Excluir contrato?", "Essa ação não pode ser desfeita.", move || {
                                        let id = id.clone();
                                        spawn(async move { if delete_contract(id).await.is_ok() { nav.replace(Route::Contracts {}); } });
                                    });
                                }, span { class: "icon", aria_hidden: "true", "delete" } }
                                button { class: "round", title: "Imprimir / PDF", aria_label: "Imprimir / PDF", onclick: move |_| { document::eval("window.print()"); },
                                    span { class: "icon", aria_hidden: "true", "print" } }
                                if !c.buyer_signature.signed {
                                    Link { class: "pill-btn outline", to: Route::ContractEdit { id: id3.clone() }, span { class: "icon", aria_hidden: "true", "edit" } span { "Editar" } }
                                }
                                if !base_url.is_empty() && !c.f.buyer_phone.is_empty() && !c.buyer_signature.signed {
                                    a { class: "pill-btn success", href: "{wa}", target: "_blank", rel: "noopener noreferrer",
                                        span { class: "icon", aria_hidden: "true", "chat" }
                                        span { if c.status == "awaiting_client_form" { "Pedir dados no WhatsApp" } else { "Enviar para assinar" } } }
                                }
                            }
                        }
                        div { class: "kpis no-print",
                            div { class: "card kpi", span { class: "muted small", "Valor" } strong { "{brl(c.f.total_value)}" } }
                            div { class: "card kpi", span { class: "muted small", "Assinatura do cliente" }
                                strong { class: if c.buyer_signature.signed { "ok-text" } else { "" }, if c.buyer_signature.signed { "Assinado" } else { "Pendente" } } }
                            div { class: "card kpi", span { class: "muted small", "Assinatura da loja" }
                                strong { class: if c.intermediary_signature.signed { "ok-text" } else { "" }, if c.intermediary_signature.signed { "Assinado" } else { "Pendente" } } }
                            label { class: "card kpi", span { class: "muted small", "Situação" }
                                select { aria_label: "Mudar situação", value: "{c.status}",
                                    onchange: move |e| { let mut m = std::collections::BTreeMap::new(); m.insert("status".into(), e.value()); stage((("status"), m)) },
                                    for (k, l) in STATUS { option { value: k, "{l}" } } } }
                        }
                        section { class: "card no-print",
                            if !base_url.is_empty() {
                                p { class: "muted", small { "Link de assinatura: {sign_link}" } br {} small { "Formulário do cliente: {form_link}" } }
                            }
                            h2 { "Andamento" }
                            ol { class: "steps",
                                li { class: if c.buyer_signature.signed { "done" } else { "" }, "Assinado pelo cliente" }
                                li { class: if paid { "done" } else { "" }, "Pagamento"
                                    if !paid { " " button { class: "link", onclick: move |_| stage(("paid", Default::default())), "Confirmar pagamento" } } }
                                li { class: if invoiced { "done" } else { "" }, "Nota fiscal"
                                    if let Some(n) = &c.invoice_number { " · NF {n}" }
                                    " " button { class: "link", onclick: move |_| stage_open.set(Some("invoice")), if invoiced { "Alterar" } else { "Registrar" } }
                                    if invoiced && !c.f.buyer_phone.trim().is_empty() {
                                        " " a { class: "link", target: "_blank", rel: "noopener noreferrer",
                                            href: "https://wa.me/{crate::public::wa_phone(&c.f.buyer_phone)}?text={crate::public::url_encode(&invoice_message(&c))}",
                                            "Enviar NF no WhatsApp" }
                                    } }
                                li { class: if delivered { "done" } else { "" }, "Entrega"
                                    if let Some(d) = &c.delivered_at { " · {short_dt(d)}" } else { " " button { class: "link", onclick: move |_| stage_open.set(Some("delivered")), "Registrar entrega" } } }
                            }
                            if let Some(s) = stage_open() {
                                form { class: "form", onsubmit: move |e: FormEvent| { e.prevent_default(); stage((s, form())) },
                                    if s == "invoice" {
                                        for (k, l) in [("invoice_number", "Nº da nota"), ("invoice_date", "Data (AAAA-MM-DD)"), ("invoice_key", "Chave de acesso"), ("invoice_url", "Link do PDF (https)"), ("device_imei", "IMEI"), ("device_serial", "Número de série")] {
                                            Field { label: l, value: form.read().get(k).cloned().unwrap_or_default(), on_input: move |v| { form.write().insert(k.into(), v); } }
                                        }
                                    } else {
                                        Field { label: "Data e hora", kind: "datetime-local", value: form.read().get("delivered_at").cloned().unwrap_or_else(|| crate::ui::now_local().replace(' ', "T")),
                                            on_input: move |v| { form.write().insert("delivered_at".into(), v); form.write().insert("tz".into(), crate::ui::tz_offset()); } }
                                        Field { label: "Recebido por", value: form.read().get("delivered_to").cloned().unwrap_or_default(), on_input: move |v| { form.write().insert("delivered_to".into(), v); } }
                                        Area { label: "Observações", value: form.read().get("delivery_notes").cloned().unwrap_or_default(), on_input: move |v| { form.write().insert("delivery_notes".into(), v); } }
                                    }
                                    div { class: "actions",
                                        button { r#type: "submit", "Salvar" }
                                        button { r#type: "button", class: "secondary", onclick: move |_| stage_open.set(None), "Cancelar" }
                                    }
                                }
                            }
                            div { class: "actions",
                                if !c.intermediary_signature.signed { button { onclick: move |_| signing.set(Some("intermediary")), "Assinar pela loja" } }
                                if !c.buyer_signature.signed && c.status != "awaiting_client_form" { button { class: "secondary", onclick: move |_| signing.set(Some("buyer")), "Cliente assina aqui (presencial)" } }
                            }
                            if let Some(party) = signing() {
                                SignaturePad { label: "Salvar assinatura", on_sign: { let id = id.clone(); move |img: String| { let id = id.clone(); spawn(async move {
                                    match sign_contract(id, party.into(), img).await {
                                        Ok(()) => { signing.set(None); data.restart(); }
                                        Err(e) => error.set(Some(crate::ui::clean_err(&e))),
                                    }
                                }); } } }
                            }
                            ErrorMsg { error: error() }
                        }
                        ContractDocument { c: c.clone() }
                    }
                }
            }
        }
    }
}

// ---------- telas públicas ----------

#[component]
pub fn ContractPublic(token: String) -> Element {
    let mut data = use_resource({
        let token = token.clone();
        move || contract_by_token(token.clone())
    });
    let mut error = use_signal(|| None::<String>);
    let mut agreed = use_signal(|| false);
    rsx! {
        main { class: "page narrow public",
            match &*data.read() {
                None => rsx! { crate::ui::Loading {} },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(None)) => rsx! { crate::ui::InvalidLink { text: "Não encontramos este contrato. Confira o link com a loja." } },
                Some(Ok(Some(c))) if c.status == "awaiting_client_form" => rsx! {
                    section { class: "card", h1 { "Falta preencher seus dados" }
                        Link { class: "btn", to: Route::ContractClientForm { token: token.clone() }, "Preencher agora" } }
                },
                Some(Ok(Some(c))) => rsx! {
                    ContractDocument { c: c.clone() }
                    if c.buyer_signature.signed {
                        section { class: "card no-print", p { class: "ok", "Contrato assinado. Obrigado!" }
                            button { onclick: move |_| { document::eval("window.print()"); }, "Baixar / imprimir cópia" } }
                    } else {
                        section { class: "card no-print",
                            label { class: "check",
                                input { r#type: "checkbox", checked: agreed(), onchange: move |e| agreed.set(e.checked()) }
                                "Li e concordo com todas as cláusulas deste contrato."
                            }
                            if agreed() {
                                SignaturePad { label: "Assinar contrato", on_sign: { let token = token.clone(); move |img: String| { let token = token.clone(); spawn(async move {
                                    match sign_by_token(token, img).await {
                                        Ok(()) => data.restart(),
                                        Err(e) => error.set(Some(crate::ui::clean_err(&e))),
                                    }
                                }); } } }
                            }
                            ErrorMsg { error: error() }
                        }
                    }
                },
            }
        }
    }
}

#[component]
pub fn ContractClientForm(token: String) -> Element {
    let nav = navigator();
    let info = use_resource({
        let token = token.clone();
        move || contract_by_token(token.clone())
    });
    let mut f = use_signal(|| BuyerForm { buyer_nationality: "Brasileira".into(), ..Default::default() });
    let mut error = use_signal(|| None::<String>);
    let submit = move |e: FormEvent| {
        e.prevent_default();
        let token = token.clone();
        async move {
            if let Err(m) = f.read().validate() {
                error.set(Some(m));
                return;
            }
            match submit_buyer_form(token.clone(), f()).await {
                Ok(()) => { nav.replace(Route::ContractPublic { token }); }
                Err(e) => error.set(Some(crate::ui::clean_err(&e))),
            }
        }
    };
    macro_rules! t {
        ($label:expr, $field:ident) => { t!($label, $field, "text") };
        ($label:expr, $field:ident, $kind:expr) => {
            rsx! { Field { label: $label, kind: $kind, value: f.read().$field.clone(), on_input: move |v| f.write().$field = v } }
        };
    }
    rsx! {
        main { class: "page narrow public",
            match &*info.read() {
                Some(Ok(Some(c))) if c.buyer_signature.signed => rsx! { section { class: "card", p { "Este contrato já foi assinado." } } },
                Some(Ok(None)) => rsx! { crate::ui::InvalidLink { text: "Este link não existe mais ou foi digitado errado. Confira com a loja." } },
                Some(Ok(Some(c))) => rsx! {
                    section { class: "card",
                        h1 { "Seus dados para o contrato" }
                        p { "{c.f.intermediary_name} · {c.f.device_model} {c.f.device_storage} {c.f.device_color} · {brl(c.f.total_value)}" }
                        p { class: "muted", "Usamos seus dados só para este contrato (LGPD)." }
                    }
                    form { class: "card form", onsubmit: submit,
                        div { class: "row", {t!("Nome completo *", buyer_name)} {t!("CPF *", buyer_document)} {t!("RG", buyer_rg)} }
                        div { class: "row", {t!("WhatsApp com DDD *", buyer_phone, "tel")} {t!("E-mail *", buyer_email, "email")} {t!("Instagram", buyer_instagram)} }
                        div { class: "row", {t!("Nacionalidade", buyer_nationality)} {t!("Estado civil", buyer_marital_status)} {t!("Profissão", buyer_profession)} }
                        div { class: "row", {t!("CEP", buyer_cep)} {t!("Rua *", buyer_street)} {t!("Número", buyer_number)} }
                        div { class: "row", {t!("Complemento", buyer_complement)} {t!("Bairro", buyer_neighborhood)} {t!("Cidade *", buyer_city)} {t!("UF *", buyer_state)} }
                        {t!("Como nos conheceu?", buyer_how_met_us)}
                        ErrorMsg { error: error() }
                        button { r#type: "submit", "Enviar e ver o contrato" }
                    }
                },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                None => rsx! { crate::ui::Loading {} },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extenso() {
        assert_eq!(number_in_words(1.0), "um real");
        assert_eq!(number_in_words(8990.0), "oito mil e novecentos e noventa reais");
        assert_eq!(number_in_words(1000.0), "mil reais");
        assert_eq!(number_in_words(2_000_000.0), "dois milhões de reais");
        assert_eq!(number_in_words(100.5), "cem reais e cinquenta centavos");
        assert_eq!(number_in_words(0.01), "um centavo");
        assert_eq!(n_words(14.0), "quatorze");
        assert_eq!(n_words(20.0), "vinte");
    }

    #[test]
    fn documentos_e_validacao() {
        assert_eq!(format_doc("12345678901"), "123.456.789-01");
        assert_eq!(format_doc("12345678000199"), "12.345.678/0001-99");
        assert_eq!(date_words("2026-09-10"), "10 de setembro de 2026");
        assert!(valid_signature("data:image/png;base64,AAAA") && !valid_signature("javascript:x"));
        let mut f = ContractFields { intermediary_name: "Loja".into(), device_model: "iPhone".into(), ..Default::default() };
        assert!(f.validate(false).is_ok() && f.validate(true).is_err());
        f.cancellation_fee_percent = 150.0;
        assert!(f.validate(false).is_err());
    }
}

/// Mensagem da nota fiscal para o cliente (mesmas linhas do TS).
pub fn invoice_message(c: &Contract) -> String {
    let first = c.f.buyer_name.split_whitespace().next().unwrap_or_default();
    let mut lines = vec![format!("Olá, {first}! Segue a nota fiscal do seu {} {}.", c.f.device_model, c.f.device_storage).replace("  ", " ").replace(" .", ".")];
    if let Some(n) = &c.invoice_number { lines.push(format!("NF nº {n}")); }
    if let Some(i) = &c.device_imei { lines.push(format!("IMEI: {i}")); }
    if let Some(s) = &c.device_serial { lines.push(format!("Nº de série: {s}")); }
    if let Some(u) = c.invoice_url.as_ref().filter(|u| u.starts_with("https://")) { lines.push(format!("\n{u}")); }
    lines.join("\n")
}

#[cfg(test)]
mod invoice_tests {
    use super::*;
    #[test]
    fn mensagem_da_nf() {
        let mut c = Contract { invoice_number: Some("123".into()), device_imei: Some("3500".into()), ..Default::default() };
        c.f.buyer_name = "Ana Souza".into();
        c.f.device_model = "iPhone 13".into();
        c.f.device_storage = "128GB".into();
        assert_eq!(invoice_message(&c), "Olá, Ana! Segue a nota fiscal do seu iPhone 13 128GB.\nNF nº 123\nIMEI: 3500");
    }
}
