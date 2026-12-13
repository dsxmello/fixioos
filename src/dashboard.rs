//! Painel: OS por status, faturamento do dia e do mês, caixa, estoque baixo e atividades.
use crate::financial::{Tx, summarize};
use crate::models::{brl, date_br};
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub read: Option<bool>,
    pub date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub os_by_status: Vec<(String, usize)>,
    pub today: Vec<Tx>,
    pub month: Vec<Tx>,
    pub cash_open: bool,
    pub low_stock: usize,
    pub activities: Vec<Activity>,
}

#[server]
pub async fn dashboard(today: String, tz: String) -> Result<Summary, ServerFnError> {
    use crate::api::{db::Db, sb::fail};
    let (d0, d1) = day_range(&today, &today, &tz).ok_or_else(|| fail("Data inválida."))?;
    let (m0, _) = day_range(&format!("{}-01", today.get(..7).unwrap_or_default()), &today, &tz).ok_or_else(|| fail("Data inválida."))?;
    let db = Db::new().await?;
    let tx_cols = "id,type,kind,amount,net_profit,description,category,payment_method,date";
    #[derive(Deserialize)]
    struct S {
        status: String,
    }
    #[derive(Deserialize)]
    struct P {
        stock_quantity: Option<i64>,
        min_stock: Option<i64>,
    }
    let range = |a: &str, b: &str| -> Vec<(&str, String)> {
        vec![("select", tx_cols.into()), ("and", format!("(date.gte.{a},date.lt.{b})")), ("order", "date.desc".into())]
    };
    let q_os = [("select", "status".to_string()), ("status", "not.in.(Entregue,Pago,Reprovado)".into())];
    let (q_today, q_month) = (range(&d0, &d1), range(&m0, &d1));
    let q_cash = [("select", "id".to_string()), ("status", "eq.OPEN".into()), ("limit", "1".into())];
    let q_prod = [("select", "stock_quantity,min_stock".to_string()), ("destination", "neq.test".into())];
    let q_act = [("select", "id,title,description,read,date".to_string()), ("order", "date.desc".into()), ("limit", "10".into())];
    let (os, today_tx, month, open, prods, activities) = futures::join!(
        db.get::<Vec<S>>("service_orders", &q_os),
        db.get::<Vec<Tx>>("transactions", &q_today),
        db.get::<Vec<Tx>>("transactions", &q_month),
        db.get::<Vec<serde_json::Value>>("cash_flows", &q_cash),
        db.get::<Vec<P>>("products", &q_prod),
        db.get::<Vec<Activity>>("activities", &q_act),
    );
    let os = os?;
    let month = month?;
    let os_by_status = crate::models::STATUSES.iter().map(|s| (s.to_string(), os.iter().filter(|o| o.status == *s).count())).filter(|(_, n)| *n > 0).collect();
    Ok(Summary {
        os_by_status,
        today: today_tx?,
        month,
        cash_open: !open?.is_empty(),
        low_stock: prods?.iter().filter(|p| p.stock_quantity.unwrap_or(0) <= p.min_stock.unwrap_or(0) && p.min_stock.unwrap_or(0) > 0).count(),
        activities: activities.unwrap_or_default(),
    })
}

#[component]
pub fn Dashboard() -> Element {
    let data = use_resource(|| dashboard(today_iso(), tz_offset()));
    rsx! {
        main { class: "page",
            crate::onboarding::Onboarding {}
            header { class: "page-head",
                Greeting {}
                div { class: "actions",
                    Link { class: "btn", to: crate::Route::OsNew {}, "+ Nova OS" }
                    Link { class: "btn", to: crate::Route::Pdv {}, "Vender" }
                }
            }
            match &*data.read() {
                None => rsx! { p { "Carregando…" } },
                Some(Err(err)) => rsx! { p { class: "error", role: "alert", "{err}" } },
                Some(Ok(d)) => {
                    let (ti, _, tp, _, _) = summarize(&d.today);
                    let (mi, me, mp, _, _) = summarize(&d.month);
                    let active: usize = d.os_by_status.iter().map(|(_, n)| n).sum();
                    rsx! {
                        if !d.cash_open {
                            p { class: "card notice", "Caixa fechado. " Link { to: crate::Route::Cash {}, "Abrir caixa" } }
                        }
                        div { class: "stats",
                            div { class: "card stat", span { "Faturamento hoje" } strong { "{brl(ti)}" } small { class: "muted", "Lucro {brl(tp)}" } }
                            div { class: "card stat", span { "Faturamento no mês" } strong { "{brl(mi)}" } small { class: "muted", "Despesas {brl(me)}" } }
                            div { class: "card stat", span { "Lucro no mês" } strong { class: if mp < 0.0 { "out" } else { "in" }, "{brl(mp)}" } }
                            Link { class: "card stat plain-link", to: crate::Route::OsList {}, span { "OS em andamento" } strong { "{active}" } }
                            if d.low_stock > 0 {
                                Link { class: "card stat plain-link", to: crate::Route::Inventory {}, span { "Estoque baixo" } strong { class: "out", "{d.low_stock}" } }
                            }
                        }
                        div { class: "row top",
                            section { class: "card",
                                h2 { "OS por status" }
                                if d.os_by_status.is_empty() { p { class: "muted", "Nenhuma OS em andamento." } }
                                for (s, n) in d.os_by_status.iter() {
                                    div { class: "item-row", span { "{s}" } strong { "{n}" } }
                                }
                            }
                            section { class: "card",
                                h2 { "Atividades recentes" }
                                if d.activities.is_empty() { p { class: "muted", "Nada por aqui ainda." } }
                                for a in d.activities.iter() {
                                    div { key: "{a.id}", class: "activity",
                                        strong { "{a.title}" }
                                        if let Some(desc) = &a.description { p { "{desc}" } }
                                        small { class: "muted", "{a.date.as_deref().map(date_br).unwrap_or_default()}" }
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

/// "Boa Tarde! Nome" e a data, como no site oficial. Calculado só no navegador (hora local).
#[component]
fn Greeting() -> Element {
    let me = use_resource(crate::layout::me);
    let mut g = use_signal(|| None::<(&'static str, String)>);
    use_effect(move || g.set(Some(crate::ui::greeting())));
    let name = me.read().as_ref().and_then(|r| r.as_ref().ok()).map(|m| m.name.clone()).unwrap_or_default();
    rsx! {
        div {
            h1 { class: "greet", if let Some((hello, _)) = g() { "{hello} " } else { "Painel " } em { "{name}" } }
            if let Some((_, date)) = g() { p { class: "greet-date", "{date}" } }
        }
    }
}
