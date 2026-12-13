//! Caixa: abrir, acompanhar lançamentos e fechar com conferência.
use crate::api;
use crate::models::{brl, date_br};
use crate::pay::*;
use dioxus::prelude::*;

const LABELS: [&str; 4] = ["Dinheiro", "Pix", "Débito", "Crédito"];

#[component]
pub fn Cash() -> Element {
    let mut state = use_resource(api::cash_state);
    let mut amount = use_signal(|| None::<f64>);
    let mut counted = use_signal(|| None::<[f64; 4]>);
    let mut note = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let run = move |fut: std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), ServerFnError>>>>| {
        spawn(async move {
            busy.set(true);
            error.set(None);
            match fut.await {
                Ok(()) => {
                    counted.set(None);
                    amount.set(None);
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
        None => rsx! { p { "Carregando…" } },
        Some(Err(err)) => rsx! { p { class: "error", role: "alert", "{err}" } },
        Some(Ok(CashState { open: None, last_closed_amount })) => {
            let suggested = last_closed_amount.unwrap_or(0.0);
            let value = amount().unwrap_or(suggested);
            rsx! {
                section { class: "card form",
                    h2 { "Caixa fechado" }
                    label { "Dinheiro na gaveta para abrir"
                        input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal", value: "{value}",
                            oninput: move |e| amount.set(Some(parse(e.value()))) }
                    }
                    if last_closed_amount.is_some_and(|l| (l - value).abs() > 0.01) {
                        p { class: "muted", "Diferente do último fechamento ({brl(suggested)}): será lançado um ajuste de abertura." }
                    }
                    button { disabled: busy(), onclick: move |_| run(Box::pin(api::open_cash(value))), "Abrir caixa" }
                }
            }
        }
        Some(Ok(CashState { open: Some(flow), .. })) => {
            let exp = expected(flow);
            let cnt = counted().unwrap_or(exp);
            let diff: Vec<f64> = (0..4).map(|i| round2(cnt[i] - exp[i])).collect();
            let big = diff.iter().any(|d| d.abs() >= 5.0);
            let id = flow.id.clone();
            rsx! {
                section { class: "card",
                    h2 { "Caixa aberto" }
                    p { class: "muted", "Desde {date_br(&flow.date)}" }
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
                section { class: "card form",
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
        main { class: "page narrow",
            h1 { "Caixa" }
            {body}
            if let Some(msg) = error() { p { class: "error", role: "alert", "{msg}" } }
        }
    }
}
