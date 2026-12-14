//! Caixa: abrir, acompanhar lançamentos e fechar com conferência.
use crate::api;
use crate::models::{brl, date_br};
use crate::pay::*;
use dioxus::prelude::*;

const LABELS: [&str; 4] = ["Dinheiro", "Pix", "Débito", "Crédito"];

#[component]
pub fn Cash() -> Element {
    rsx! { crate::financial::Financial {} }
}

#[component]
pub fn CashPanel() -> Element {
    let mut state = use_resource(api::cash_state);
    let mut amount = use_signal(|| None::<f64>);
    let mut counted = use_signal(|| None::<[f64; 4]>);
    let mut note = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let mut moving = use_signal(|| None::<&'static str>);
    let mut closing = use_signal(|| false);

    let run = move |fut: std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), ServerFnError>>>>| {
        spawn(async move {
            busy.set(true);
            error.set(None);
            match fut.await {
                Ok(()) => {
                    counted.set(None);
                    amount.set(None);
                    closing.set(false);
                    note.set(String::new());
                    state.restart();
                }
                Err(err) => error.set(Some(crate::ui::clean_err(&err))),
            }
            busy.set(false);
        });
    };
    let parse = |v: String| v.replace(',', ".").parse::<f64>().unwrap_or(0.0);

    let body = match &*state.read() {
        None => rsx! { crate::ui::Loading {} },
        Some(Err(err)) => rsx! { p { class: "error", role: "alert", "{err}" } },
        Some(Ok(CashState { open: None, last_closed_amount })) => {
            let suggested = last_closed_amount.unwrap_or(0.0);
            let value = amount().unwrap_or(suggested);
            rsx! {
                div { class: "closed-hero",
                    span { class: "icon lock", aria_hidden: "true", "lock" }
                    h2 { "Caixa Fechado" }
                    p { class: "muted", "Nenhum movimento registrado para hoje. Abra o caixa para começar a vender." }
                }
                section { class: "card form narrow-card",
                    label { "Dinheiro na gaveta para abrir"
                        input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal", value: "{value}",
                            oninput: move |e| amount.set(Some(parse(e.value()))) }
                    }
                    if last_closed_amount.is_some_and(|l| (l - value).abs() > 0.01) {
                        p { class: "muted", "Diferente do último fechamento ({brl(suggested)}): será lançado um ajuste de abertura." }
                    }
                    button { class: "block", disabled: busy(), onclick: move |_| run(Box::pin(api::open_cash(value))), "Abrir Caixa" }
                }
            }
        }
        Some(Ok(CashState { open: Some(flow), .. })) => {
            let exp = expected(flow);
            let cnt = counted().unwrap_or(exp);
            let diff: Vec<f64> = (0..4).map(|i| round2(cnt[i] - exp[i])).collect();
            let big = diff.iter().any(|d| d.abs() >= 5.0);
            let id = flow.id.clone();
            let initial = flow.initial_amount.unwrap_or(0.0);
            let gross: f64 = flow.transactions.iter().filter(|t| t.kind_type == "income").map(|t| t.amount).sum();
            let out: f64 = flow.transactions.iter().filter(|t| t.kind_type != "income").map(|t| t.amount).sum();
            let net = round2(gross - out);
            let margin = if gross > 0.0 { (net / gross * 100.0).round() } else { 0.0 };
            let wd: f64 = flow.transactions.iter().filter(|t| t.kind.as_deref() == Some("withdrawal")).map(|t| t.amount).sum();
            let dep: f64 = flow.transactions.iter().filter(|t| t.kind.as_deref() == Some("deposit")).map(|t| t.amount).sum();
            let sales: Vec<_> = flow.transactions.iter().filter(|t| t.kind.as_deref() == Some("sale")).collect();
            let sales_total: f64 = sales.iter().map(|t| t.amount).sum();
            rsx! {
                div { class: "card drawer",
                    div { class: "between drawer-top",
                        div {
                            p { class: "live", span { class: "pulse" } "Caixa aberto desde {date_br(&flow.date)}" }
                            small { class: "cap", "Na gaveta agora" }
                            strong { class: "drawer-cash", "data-count": "{exp[0]}", "{brl(exp[0])}" }
                            small { class: "muted", "Fundo {brl(initial)}" if wd > 0.0 { " · sangrias {brl(wd)}" } if dep > 0.0 { " · suprimentos {brl(dep)}" } }
                        }
                        div { class: "drawer-sales",
                            small { class: "cap", "Vendas" }
                            strong { "data-count": "{sales_total}", "{brl(sales_total)}" }
                            small { class: "muted", "{sales.len()} lançamento(s)" }
                        }
                    }
                    div { class: "drawer-methods",
                        for (l, v) in [("Pix", exp[1]), ("Débito", exp[2]), ("Crédito", exp[3])] {
                            div { key: "{l}", small { class: "cap", "{l}" } b { "data-count": "{v}", "{brl(v)}" } }
                        }
                    }
                    div { class: "drawer-actions",
                        for (k, l, icon) in [("income", "Entrada", "add_card"), ("expense", "Despesa", "receipt_long"), ("withdrawal", "Sangria", "outbox"), ("deposit", "Suprimento", "move_to_inbox")] {
                            button { key: "{k}", class: "secondary", onclick: move |_| moving.set(Some(k)), span { class: "icon", aria_hidden: "true", "{icon}" } "{l}" }
                        }
                        button { class: "close-btn", onclick: move |_| closing.set(true), span { class: "icon", aria_hidden: "true", "lock" } "Fechar caixa" }
                    }
                }
                if let Some(k) = moving() {
                    div { class: "modal-scrim", onclick: move |_| moving.set(None) }
                    div { class: "sheet sheet-wrap", role: "dialog", aria_modal: "true", aria_label: "Novo lançamento",
                        crate::financial::Moves { key: "{k}", initial: k.to_string(), on_done: move |_| { moving.set(None); state.restart(); } }
                    }
                }
                div { class: "fin-cards",
                    div { class: "card fin-main",
                        small { class: "cap", "Saldo em Caixa" }
                        strong { "data-count": "{initial + net}", "{brl(initial + net)}" }
                        small { class: "muted", "Fundo Inicial ({brl(initial)}) + Líquido" }
                    }
                    div { class: "card fin-card",
                        div { class: "fin-label", span { class: "icon tile ok", aria_hidden: "true", "payments" } small { class: "cap", "Faturamento Bruto" } }
                        strong { class: "pos", "data-count": "{gross}", "{brl(gross)}" }
                        small { class: "muted", "Total de Entradas no Turno" }
                    }
                    div { class: "card fin-card",
                        div { class: "fin-label", span { class: "icon tile", aria_hidden: "true", "account_balance_wallet" } small { class: "cap", "Faturamento Líquido" } }
                        strong { "data-count": "{net}", "{brl(net)}" }
                        small { class: "muted", "{margin}% margem" }
                    }
                    div { class: "card fin-card",
                        div { class: "fin-label", span { class: "icon tile bad", aria_hidden: "true", "trending_down" } small { class: "cap", "Saídas" } }
                        strong { class: "neg", "data-count": "{out}", "{brl(out)}" }
                        small { class: "muted", "Despesas, sangrias e pagamentos" }
                    }
                }
                section { class: "card",
                    div { class: "between",
                        h2 { "Movimentos do turno" }
                        small { class: "muted", "Aberto desde {date_br(&flow.date)}" }
                    }
                    ul { class: "tx-list",
                        if flow.transactions.is_empty() { li { class: "muted", "Nenhum lançamento ainda." } }
                        for t in flow.transactions.iter() {
                            li { key: "{t.id}",
                                span { "{t.description.clone().unwrap_or_default()}" }
                                span { class: "muted", "{method_label(t.payment_method.as_deref().unwrap_or(\"\"))}" }
                                span { class: if t.kind_type == "income" { "in" } else { "out" },
                                    if t.kind_type == "income" { "+{brl(t.amount)}" } else { "-{brl(t.amount)}" }
                                }
                            }
                        }
                    }
                }
                if closing() { div { class: "modal-scrim", onclick: move |_| closing.set(false) } }
                section { class: if closing() { "card form sheet" } else { "card form is-hidden" }, role: "dialog", aria_modal: "true", aria_label: "Fechar caixa",
                    h2 { "Fechar caixa" }
                    div { class: "close-grid",
                        span {} strong { "Esperado" } strong { "Contado" } strong { "Diferença" }
                        for i in 0..4 {
                            span { "{LABELS[i]}" }
                            span { "{brl(exp[i])}" }
                            input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal", aria_label: "Contado em {LABELS[i]}",
                                value: "{cnt[i]}",
                                oninput: move |e| {
                                    let mut c = counted().unwrap_or(exp);
                                    c[i] = parse(e.value());
                                    counted.set(Some(c));
                                } }
                            span { class: if diff[i].abs() >= 0.01 { "error" } else { "muted" }, "{brl(diff[i])}" }
                        }
                    }
                    label { if big { "Justificativa (obrigatória: diferença de R$ 5 ou mais)" } else { "Observação" }
                        textarea { rows: 2, value: "{note}", oninput: move |e| note.set(e.value()) }
                    }
                    button { disabled: busy() || (big && note().trim().chars().count() < 3),
                        onclick: move |_| run(Box::pin(api::close_cash(id.clone(), cnt, note()))), "Fechar caixa" }
                }
            }
        }
    };

    rsx! {
        {body}
        if let Some(msg) = error() { p { class: "error", role: "alert", "{msg}" } }
    }
}
