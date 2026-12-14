//! Financeiro: sangria/suprimento, despesas, despesas fixas, histórico de caixas e relatório.
use crate::models::{brl, date_br};
use crate::pay::{METHODS, method_label, round2};
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tx {
    pub id: String,
    #[serde(rename = "type")]
    pub kind_type: String,
    pub kind: Option<String>,
    pub amount: f64,
    pub net_profit: Option<f64>,
    pub description: Option<String>,
    pub category: Option<String>,
    pub payment_method: Option<String>,
    pub date: Option<String>,
}

#[cfg(feature = "server")]
async fn open_flow_id(db: &crate::api::db::Db) -> Result<String, ServerFnError> {
    let open: Vec<serde_json::Value> = db
        .get("cash_flows", &[("select", "id".into()), ("status", "eq.OPEN".into()), ("order", "date.desc".into()), ("limit", "1".into())])
        .await?;
    open.first()
        .and_then(|f| f["id"].as_str())
        .map(str::to_string)
        .ok_or_else(|| crate::api::sb::fail("Caixa fechado. Abra o caixa primeiro."))
}

/// kind: withdrawal (sangria), deposit (suprimento) ou expense (despesa avulsa).
#[server]
pub async fn add_movement(kind: String, amount: f64, description: String, method: String, category: String) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    use serde_json::json;
    if !money_ok(amount) || amount <= 0.0 || description.trim().is_empty() || !text_ok(&description, 300) || !text_ok(&category, 100) {
        return Err(fail("Preencha valor e descrição."));
    }
    let (ty, net, desc, cat, pm) = match kind.as_str() {
        "withdrawal" => ("expense", 0.0, format!("Sangria: {}", description.trim()), "Sangria".to_string(), "cash".to_string()),
        "deposit" => ("income", 0.0, format!("Suprimento: {}", description.trim()), "Suprimento".to_string(), "cash".to_string()),
        // Entrada avulsa (como no TS): receita com lucro igual ao valor; o banco chama de "sale"
        "income" if METHODS.iter().any(|(m, _)| *m == method) => {
            ("income", amount, description.trim().to_string(), if category.trim().is_empty() { "Venda".into() } else { category.trim().into() }, method)
        }
        "expense" if METHODS.iter().any(|(m, _)| *m == method) => {
            ("expense", -amount, description.trim().to_string(), if category.trim().is_empty() { "Geral".into() } else { category.trim().into() }, method)
        }
        _ => return Err(fail("Movimento inválido.")),
    };
    let db = Db::new().await?;
    let flow = open_flow_id(&db).await?;
    db.insert::<serde_json::Value>("transactions", &json!({
        "user_id": db.tenant().await?, "cash_flow_id": flow, "type": ty, "kind": if kind == "income" { "sale" } else { kind.as_str() }, "amount": round2(amount),
        "net_profit": round2(net), "description": desc, "category": cat, "payment_method": pm,
    }))
    .await?;
    Ok(())
}

/// Lançamentos de um período (datas locais "AAAA-MM-DD", inclusive).
#[server]
pub async fn transactions_between(from: String, to: String, tz: String) -> Result<Vec<Tx>, ServerFnError> {
    let (a, b) = day_range(&from, &to, &tz).ok_or_else(|| crate::api::sb::fail("Período inválido."))?;
    crate::api::db::Db::new().await?
        .get("transactions", &[
            ("select", "id,type,kind,amount,net_profit,description,category,payment_method,date".into()),
            ("and", format!("(date.gte.{a},date.lt.{b})")),
            ("order", "date.desc".into()),
            ("limit", "5000".into()),
        ])
        .await
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClosedCash {
    pub id: String,
    pub date: String,
    pub closed_at: Option<String>,
    pub initial_amount: Option<f64>,
    pub final_amount: Option<f64>,
    pub expected_cash: Option<f64>,
    pub diff_total: Option<f64>,
    pub closing_observation: Option<String>,
}

#[server]
pub async fn cash_history() -> Result<Vec<ClosedCash>, ServerFnError> {
    crate::api::db::Db::new().await?
        .get("cash_flows", &[
            ("select", "id,date,closed_at,initial_amount,final_amount,expected_cash,diff_total,closing_observation".into()),
            ("status", "eq.CLOSED".into()),
            ("order", "date.desc".into()),
            ("limit", "60".into()),
        ])
        .await
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FixedExpense {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub amount: f64,
    pub category: Option<String>,
    pub due_day: Option<i64>,
    pub recurrent: Option<bool>,
    pub end_month: Option<String>,
    pub payment_method: Option<String>,
    #[serde(default)]
    pub paid_months: Option<Vec<String>>,
}

impl FixedExpense {
    pub fn applies(&self, month: &str) -> bool {
        self.recurrent.unwrap_or(true) || self.end_month.as_deref().is_none_or(|e| e >= month)
    }
    pub fn paid(&self, month: &str) -> bool {
        self.paid_months.as_ref().is_some_and(|p| p.iter().any(|m| m == month))
    }
}

fn valid_month(m: &str) -> bool {
    m.len() == 7 && days_from_civil(&format!("{m}-01")).is_some()
}

#[server]
pub async fn list_fixed() -> Result<Vec<FixedExpense>, ServerFnError> {
    crate::api::db::Db::new().await?
        .get("fixed_expenses", &[
            ("select", "id,title,amount,category,due_day,recurrent,end_month,payment_method,paid_months".into()),
            ("order", "due_day.asc".into()),
        ])
        .await
}

#[server]
pub async fn save_fixed(e: FixedExpense) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    use serde_json::json;
    if e.title.trim().is_empty() || !text_ok(&e.title, 200) || !money_ok(e.amount) || !(1..=31).contains(&e.due_day.unwrap_or(1))
        || e.end_month.as_deref().is_some_and(|m| !m.is_empty() && !valid_month(m))
        || !METHODS.iter().any(|(m, _)| Some(*m) == e.payment_method.as_deref().or(Some("pix")))
    {
        return Err(fail("Preencha título, valor e dia de vencimento."));
    }
    let db = Db::new().await?;
    let recurrent = e.recurrent.unwrap_or(true);
    let body = json!({
        "title": e.title.trim(), "amount": round2(e.amount), "category": opt(&e.category), "due_day": e.due_day.unwrap_or(1),
        "recurrent": recurrent, "end_month": if recurrent { serde_json::Value::Null } else { opt(&e.end_month) },
        "payment_method": e.payment_method.clone().unwrap_or_else(|| "pix".into()),
    });
    if e.id.is_empty() {
        let mut body = body;
        body["user_id"] = json!(db.tenant().await?);
        body["paid_months"] = json!([]);
        db.insert::<serde_json::Value>("fixed_expenses", &body).await?;
    } else {
        db.patch("fixed_expenses", &e.id, &body).await?;
    }
    Ok(())
}

#[server]
pub async fn delete_fixed(id: String) -> Result<(), ServerFnError> {
    crate::api::db::Db::new().await?.delete("fixed_expenses", &id).await
}

/// Marca/desmarca o mês como pago. Ao pagar com o caixa aberto lança a despesa; ao desfazer, remove o lançamento (igual ao TS).
#[server]
pub async fn toggle_fixed_paid(id: String, month: String, method: String) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail};
    use serde_json::json;
    if !valid_month(&month) || !METHODS.iter().any(|(m, _)| *m == method) {
        return Err(fail("Dados inválidos."));
    }
    check_id(&id)?;
    let db = Db::new().await?;
    let e: FixedExpense = db
        .get::<Vec<FixedExpense>>("fixed_expenses", &[
            ("select", "id,title,amount,category,due_day,recurrent,end_month,payment_method,paid_months".into()),
            ("id", format!("eq.{id}")),
        ])
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| fail("Despesa não encontrada."))?;
    let desc = format!("Despesa Fixa: {} ({month})", e.title);
    let mut months = e.paid_months.clone().unwrap_or_default();
    let flow = open_flow_id(&db).await.ok();
    if e.paid(&month) {
        months.retain(|m| *m != month);
        if let Some(flow) = &flow {
            let rows: Vec<serde_json::Value> = db
                .get("transactions", &[("select", "id".into()), ("cash_flow_id", format!("eq.{flow}")), ("description", format!("eq.{desc}"))])
                .await?;
            for r in rows {
                if let Some(tid) = r["id"].as_str() {
                    db.delete("transactions", tid).await?;
                }
            }
        }
    } else {
        months.push(month.clone());
        if let Some(flow) = &flow {
            db.insert::<serde_json::Value>("transactions", &json!({
                "user_id": db.tenant().await?, "cash_flow_id": flow, "type": "expense", "kind": "expense",
                "amount": e.amount, "net_profit": -e.amount, "description": desc,
                "category": e.category.clone().unwrap_or_else(|| "Geral".into()), "payment_method": method,
            }))
            .await?;
        }
    }
    db.patch("fixed_expenses", &id, &json!({ "paid_months": months })).await
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Cash,
    Moves,
    Fixed,
    History,
    Report,
}

#[component]
pub fn Financial() -> Element {
    let mut tab = use_signal(|| Tab::Cash);
    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "Financeiro" } p { class: "muted sub", "Controle o fluxo de caixa, despesas recorrentes e histórico." } }
            }
            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Financeiro",
                for (t, label) in [(Tab::Cash, "Caixa do Dia"), (Tab::Moves, "Movimentações"), (Tab::Report, "Relatórios"), (Tab::Fixed, "Despesas Fixas"), (Tab::History, "Histórico")] {
                    button { role: "tab", aria_selected: tab() == t, class: if tab() == t { "chip active" } else { "chip" }, onclick: move |_| tab.set(t), "{label}" }
                }
            }
            match tab() {
                Tab::Cash => rsx! { crate::cash::CashPanel {} },
                Tab::Moves => rsx! { Moves {} },
                Tab::Fixed => rsx! { Fixed {} },
                Tab::History => rsx! { History {} },
                Tab::Report => rsx! { Report {} },
            }
        }
    }
}

#[component]
pub fn Moves(#[props(default)] initial: Option<String>, on_done: Option<EventHandler<()>>) -> Element {
    let mut kind = use_signal(|| initial.clone().unwrap_or_else(|| "expense".to_string()));
    let mut amount = use_signal(|| 0.0);
    let mut desc = use_signal(String::new);
    let mut category = use_signal(String::new);
    let mut method = use_signal(|| "cash".to_string());
    let mut msg = use_signal(|| None::<Result<String, String>>);
    let mut busy = use_signal(|| false);
    let submit = move |e: FormEvent| async move {
        e.prevent_default();
        busy.set(true);
        msg.set(Some(match add_movement(kind(), amount(), desc(), method(), category()).await {
            Ok(()) => {
                amount.set(0.0);
                desc.set(String::new());
                if let Some(h) = on_done { h.call(()) }
                Ok("Lançamento registrado no caixa.".into())
            }
            Err(e) => Err(crate::ui::clean_err(&e)),
        }));
        busy.set(false);
    };
    let hint = match kind().as_str() {
        "withdrawal" => "Dinheiro que sai da gaveta sem ser despesa (banco, cofre). Não conta como gasto.",
        "deposit" => "Dinheiro que entra na gaveta sem ser venda (reforço de troco). Não conta como faturamento.",
        "income" => "Venda ou serviço recebido fora do PDV e da OS; entra no faturamento.",
        _ => "Gasto da loja pago agora; entra no caixa e no relatório.",
    };
    rsx! {
        form { class: "card form", onsubmit: submit,
            div { class: "chips", role: "radiogroup",
                for (k, label) in [("income", "Entrada"), ("expense", "Despesa"), ("withdrawal", "Sangria"), ("deposit", "Suprimento")] {
                    button { r#type: "button", role: "radio", aria_checked: kind() == k, class: if kind() == k { "chip active" } else { "chip" },
                        onclick: move |_| kind.set(k.into()), "{label}" }
                }
            }
            p { class: "muted", "{hint}" }
            Money { label: "Valor", value: amount(), on_input: move |v| amount.set(v) }
            Field { label: if kind() == "expense" { "Descrição" } else { "Motivo" }, required: true, value: desc(), on_input: move |v| desc.set(v) }
            if kind() == "expense" || kind() == "income" {
                div { class: "row",
                    Field { label: "Categoria", value: category(), on_input: move |v| category.set(v) }
                    label { "Forma"
                        select { value: method(), onchange: move |e| method.set(e.value()),
                            for (k, l) in METHODS { option { value: k, "{l}" } }
                        }
                    }
                }
            }
            match msg() {
                Some(Ok(m)) => rsx! { p { class: "ok", role: "status", "{m}" } },
                Some(Err(m)) => rsx! { p { class: "error", role: "alert", "{m}" } },
                None => rsx! {},
            }
            button { r#type: "submit", disabled: busy(), "Registrar" }
        }
    }
}

#[component]
fn Fixed() -> Element {
    let mut list = use_resource(list_fixed);
    let confirm = crate::ui::use_confirm();
    let mut editing = use_signal(|| None::<FixedExpense>);
    let mut pay_method = use_signal(|| "pix".to_string());
    let mut error = use_signal(|| None::<String>);
    let month = today_iso()[..7].to_string();

    let save = move |e: FormEvent| async move {
        e.prevent_default();
        let Some(x) = editing() else { return };
        match save_fixed(x).await {
            Ok(()) => {
                editing.set(None);
                error.set(None);
                list.restart();
            }
            Err(err) => error.set(Some(crate::ui::clean_err(&err))),
        }
    };
    let toggle = move |(id, m): (String, String)| async move {
        match toggle_fixed_paid(id, m, pay_method()).await {
            Ok(()) => list.restart(),
            Err(err) => error.set(Some(crate::ui::clean_err(&err))),
        }
    };

    rsx! {
        div { class: "toolbar",
            button { class: "pill-btn", onclick: move |_| editing.set(Some(FixedExpense { recurrent: Some(true), due_day: Some(10), payment_method: Some("pix".into()), ..Default::default() })),
                span { class: "icon", aria_hidden: "true", "add" } span { "Nova despesa fixa" } }
            label { class: "inline-label", "Pagar com"
                select { value: pay_method(), onchange: move |e| pay_method.set(e.value()),
                    for (k, l) in METHODS { option { value: k, "{l}" } }
                }
            }
        }
        if let Some(x) = editing() {
            div { class: "modal-scrim", onclick: move |_| editing.set(None) }
            form { class: "card form sheet", role: "dialog", aria_modal: "true", aria_label: "Despesa fixa", onsubmit: save,
                h2 { if x.id.is_empty() { "Nova despesa fixa" } else { "Editar despesa fixa" } }
                Field { label: "Título *", required: true, value: x.title.clone(), on_input: move |v| editing.write().as_mut().unwrap().title = v }
                div { class: "row",
                    Money { label: "Valor", value: x.amount, on_input: move |v| editing.write().as_mut().unwrap().amount = v }
                    Number { label: "Dia de vencimento", value: x.due_day.unwrap_or(1), on_input: move |v| editing.write().as_mut().unwrap().due_day = Some(v) }
                    Field { label: "Categoria", value: s(&x.category), on_input: move |v| editing.write().as_mut().unwrap().category = Some(v) }
                }
                label { class: "check",
                    input { r#type: "checkbox", checked: x.recurrent.unwrap_or(true), onchange: move |e| editing.write().as_mut().unwrap().recurrent = Some(e.checked()) }
                    "Todo mês, sem data para acabar"
                }
                if !x.recurrent.unwrap_or(true) {
                    Field { label: "Até o mês", kind: "month", value: s(&x.end_month), on_input: move |v| editing.write().as_mut().unwrap().end_month = Some(v) }
                }
                ErrorMsg { error: error() }
                div { class: "actions",
                    button { r#type: "submit", "Salvar" }
                    button { r#type: "button", class: "secondary", onclick: move |_| editing.set(None), "Cancelar" }
                    if !x.id.is_empty() {
                        button { r#type: "button", class: "link", onclick: move |_| {
                            let id = x.id.clone();
                            confirm.delete("Excluir despesa fixa?", "Essa ação não pode ser desfeita.", move || {
                                let id = id.clone();
                                spawn(async move { if delete_fixed(id).await.is_ok() { editing.set(None); list.restart(); } });
                            });
                        }, "Excluir" }
                    }
                }
            }
        }
        if editing().is_none() { ErrorMsg { error: error() } }
        match &*list.read() {
            None => rsx! { crate::ui::Loading {} },
            Some(Err(err)) => rsx! { p { class: "error", "{err}" } },
            Some(Ok(items)) => {
                let due: Vec<&FixedExpense> = items.iter().filter(|x| x.applies(&month)).collect();
                let open: f64 = due.iter().filter(|x| !x.paid(&month)).map(|x| x.amount).sum();
                rsx! {
                    p { class: "muted small list-count", "Em aberto este mês: " strong { "{brl(open)}" } }
                    if due.is_empty() {
                        div { class: "empty-state card",
                            span { class: "icon", aria_hidden: "true", "event" }
                            h3 { "Nenhuma despesa fixa" }
                            p { "Cadastre aluguel, internet e outras contas do mês para não esquecer de pagar." }
                        }
                    } else {
                        div { class: "card flush",
                            for x in due {
                                div { key: "{x.id}", class: "todo-row",
                                    span { class: "day-badge", "{x.due_day.unwrap_or(1)}" }
                                    button { class: "todo-text plain-left", onclick: { let x = x.clone(); move |_| editing.set(Some(x.clone())) },
                                        p { "{x.title}" }
                                        small { class: "muted", "Vence dia {x.due_day.unwrap_or(1)}" if let Some(c) = x.category.as_ref().filter(|c| !c.is_empty()) { " · {c}" } }
                                    }
                                    strong { class: "todo-cost", "{brl(x.amount)}" }
                                    button { class: if x.paid(&month) { "chip active" } else { "chip" },
                                        onclick: { let id = x.id.clone(); let m = month.clone(); move |_| toggle((id.clone(), m.clone())) },
                                        if x.paid(&month) { "Pago ✓" } else { "Pagar" } }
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
fn History() -> Element {
    let list = use_resource(cash_history);
    rsx! {
        match &*list.read() {
            None => rsx! { crate::ui::Loading {} },
            Some(Err(err)) => rsx! { p { class: "error", "{err}" } },
            Some(Ok(items)) if items.is_empty() => rsx! {
                div { class: "empty-state card",
                    span { class: "icon", aria_hidden: "true", "history" }
                    h3 { "Nenhum caixa fechado ainda" }
                    p { "Cada fechamento de caixa aparece aqui, com o que era esperado e o que foi contado." }
                }
            },
            Some(Ok(items)) => rsx! {
                div { class: "card flush",
                    for c in items.iter() {
                        {
                            let diff = c.diff_total.unwrap_or(0.0);
                            rsx! {
                                div { key: "{c.id}", class: "hist-row",
                                    div { class: "hist-date",
                                        strong { "{date_br(&c.date)}" }
                                        if let Some(o) = c.closing_observation.as_ref().filter(|o| !o.trim().is_empty()) { small { class: "muted clamp1", "{o}" } }
                                    }
                                    div { small { class: "muted", "Abertura" } span { "{brl(c.initial_amount.unwrap_or(0.0))}" } }
                                    div { small { class: "muted", "Esperado" } span { "{c.expected_cash.map(brl).unwrap_or_else(|| \"—\".into())}" } }
                                    div { small { class: "muted", "Contado" } span { "{brl(c.final_amount.unwrap_or(0.0))}" } }
                                    div { small { class: "muted", "Diferença" }
                                        strong { class: if diff.abs() < 0.01 { "" } else if diff > 0.0 { "ok-text" } else { "err-text" }, "{brl(diff)}" } }
                                }
                            }
                        }
                    }
                }
            },
        }
    }
}

/// Totais do período: só vendas e despesas (sangria, suprimento e ajuste só movem dinheiro).
pub fn summarize(txs: &[Tx]) -> (f64, f64, f64, Vec<(String, f64)>, Vec<(String, f64)>) {
    let ops = txs.iter().filter(|t| matches!(t.kind.as_deref(), Some("sale" | "expense")));
    let (mut income, mut expense, mut profit) = (0.0, 0.0, 0.0);
    let mut by_method: Vec<(String, f64)> = vec![];
    let mut by_cat: Vec<(String, f64)> = vec![];
    let add = |v: &mut Vec<(String, f64)>, k: String, x: f64| match v.iter_mut().find(|(n, _)| *n == k) {
        Some(e) => e.1 += x,
        None => v.push((k, x)),
    };
    for t in ops {
        profit += t.net_profit.unwrap_or(if t.kind_type == "income" { t.amount } else { -t.amount });
        if t.kind_type == "income" {
            income += t.amount;
            add(&mut by_method, method_label(t.payment_method.as_deref().unwrap_or("")).to_string(), t.amount);
        } else {
            expense += t.amount;
            add(&mut by_cat, t.category.clone().unwrap_or_else(|| "Geral".into()), t.amount);
        }
    }
    for v in [&mut by_method, &mut by_cat] {
        v.iter_mut().for_each(|e| e.1 = round2(e.1));
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
    }
    (round2(income), round2(expense), round2(profit), by_method, by_cat)
}

#[component]
fn Report() -> Element {
    let today = today_iso();
    let mut from = use_signal(|| format!("{}-01", &today[..7]));
    let mut to = use_signal(move || today.clone());
    let data = use_resource(move || transactions_between(from(), to(), tz_offset()));
    rsx! {
        div { class: "row",
            Field { label: "De", kind: "date", value: from(), on_input: move |v| from.set(v) }
            Field { label: "Até", kind: "date", value: to(), on_input: move |v| to.set(v) }
        }
        match &*data.read() {
            None => rsx! { crate::ui::Loading {} },
            Some(Err(err)) => rsx! { p { class: "error", "{err}" } },
            Some(Ok(txs)) => {
                let (income, expense, profit, by_method, by_cat) = summarize(txs);
                rsx! {
                    div { class: "stats",
                        div { class: "card stat", span { "Faturamento" } strong { "{brl(income)}" } }
                        div { class: "card stat", span { "Despesas" } strong { "{brl(expense)}" } }
                        div { class: "card stat", span { "Lucro líquido" } strong { class: if profit < 0.0 { "out" } else { "in" }, "{brl(profit)}" } }
                    }
                    div { class: "row top",
                        section { class: "card",
                            h2 { "Recebido por forma" }
                            for (k, v) in by_method { div { class: "item-row", span { "{k}" } span { "{brl(v)}" } } }
                        }
                        section { class: "card",
                            h2 { "Despesas por categoria" }
                            for (k, v) in by_cat { div { class: "item-row", span { "{k}" } span { "{brl(v)}" } } }
                        }
                    }
                    section { class: "card",
                        h2 { "Lançamentos" }
                        ul { class: "tx-list",
                            for t in txs.iter() {
                                li { key: "{t.id}",
                                    span { "{t.date.as_deref().map(date_br).unwrap_or_default()} · {t.description.clone().unwrap_or_default()}" }
                                    span { class: "muted", "{method_label(t.payment_method.as_deref().unwrap_or(\"\"))}" }
                                    span { class: if t.kind_type == "income" { "in" } else { "out" },
                                        if t.kind_type == "income" { "+{brl(t.amount)}" } else { "-{brl(t.amount)}" } }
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
mod tests {
    use super::*;

    fn tx(t: &str, kind: &str, amount: f64, profit: Option<f64>, method: &str, cat: &str) -> Tx {
        Tx {
            id: String::new(), kind_type: t.into(), kind: Some(kind.into()), amount, net_profit: profit,
            description: None, category: Some(cat.into()), payment_method: Some(method.into()), date: None,
        }
    }

    #[test]
    fn resumo_ignora_sangria() {
        let txs = vec![
            tx("income", "sale", 100.0, Some(60.0), "pix", "Serviço"),
            tx("expense", "expense", 30.0, None, "cash", "Aluguel"),
            tx("expense", "withdrawal", 50.0, Some(0.0), "cash", "Sangria"),
        ];
        let (i, e, p, m, c) = summarize(&txs);
        assert_eq!((i, e, p), (100.0, 30.0, 30.0));
        assert_eq!(m, vec![("Pix".to_string(), 100.0)]);
        assert_eq!(c, vec![("Aluguel".to_string(), 30.0)]);
    }

    #[test]
    fn despesa_fixa_mes() {
        let mut f = FixedExpense { recurrent: Some(false), end_month: Some("2025-06".into()), paid_months: Some(vec!["2025-05".into()]), ..Default::default() };
        assert!(f.applies("2025-06") && !f.applies("2025-07"));
        assert!(f.paid("2025-05") && !f.paid("2025-06"));
        f.recurrent = Some(true);
        assert!(f.applies("2030-01"));
    }
}
