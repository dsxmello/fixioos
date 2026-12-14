//! Painel: OS por status, faturamento do dia e do mês, caixa, estoque baixo e atividades.
use crate::financial::Tx;
use crate::pay::round2;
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

/// Um ponto do gráfico: rótulo, receita bruta e líquida (bruto − despesas, mínimo 0).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub label: String,
    pub bruto: f64,
    pub liquido: f64,
}

/// Totais de um período: receita, despesas e lucro estimado.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Totals {
    pub revenue: f64,
    pub expenses: f64,
    pub profit: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub week: Vec<Point>,
    pub month: Vec<Point>,
    pub week_totals: Totals,
    pub month_totals: Totals,
    pub today: f64,
    pub cash: crate::pay::CashState,
    pub pending: usize,
    pub next_event: Option<crate::notices::Event>,
    /// A pedir, a caminho, a pagar (R$)
    pub parts: (usize, usize, f64),
    /// (nome, quantidade, mínimo) dos produtos no estoque mínimo
    pub low_stock: Vec<(String, i64, i64)>,
    pub activities: Vec<Activity>,
}

/// Semana (seg..dom) e mês (Sem 1..4) a partir das transações, como no app TypeScript.
pub fn build_charts(txs: &[Tx], today: &str, tz: &str) -> (Vec<Point>, Vec<Point>, Totals, Totals, f64) {
    let t = days_from_civil(today).unwrap_or(0);
    let monday = t - (t + 3).rem_euclid(7); // 1970-01-01 foi quinta
    let month_prefix = today.get(..7).unwrap_or_default();
    let mut week: Vec<Point> = ["Seg", "Ter", "Qua", "Qui", "Sex", "Sáb", "Dom"].iter().map(|l| Point { label: (*l).into(), bruto: 0.0, liquido: 0.0 }).collect();
    let mut month: Vec<Point> = (1..=4).map(|i| Point { label: format!("Sem {i}"), bruto: 0.0, liquido: 0.0 }).collect();
    let (mut wt, mut mt, mut today_rev) = (Totals::default(), Totals::default(), 0.0);
    let mut wexp = [0.0; 7];
    let mut mexp = [0.0; 4];
    for tx in txs.iter().filter(|t| matches!(t.kind.as_deref(), Some("sale" | "expense"))) {
        let Some(day) = tx.date.as_deref().and_then(|d| local_day(d, tz)) else { continue };
        let Some(dn) = days_from_civil(&day) else { continue };
        let income = tx.kind_type == "income";
        let profit = if income { tx.net_profit.unwrap_or(tx.amount) } else { -tx.amount };
        let add = |tot: &mut Totals| {
            if income { tot.revenue += tx.amount } else { tot.expenses += tx.amount }
            tot.profit += profit;
        };
        if (0..7).contains(&(dn - monday)) {
            let i = (dn - monday) as usize;
            add(&mut wt);
            if income { week[i].bruto += tx.amount } else { wexp[i] += tx.amount }
        }
        if day.starts_with(month_prefix) {
            let d: usize = day[8..10].parse().unwrap_or(1);
            let i = ((d - 1) / 7).min(3);
            add(&mut mt);
            if income { month[i].bruto += tx.amount } else { mexp[i] += tx.amount }
        }
        if day == today && income {
            today_rev += tx.amount;
        }
    }
    for (p, e) in week.iter_mut().zip(wexp).chain(month.iter_mut().zip(mexp)) {
        p.liquido = round2((p.bruto - e).max(0.0));
        p.bruto = round2(p.bruto);
    }
    for x in [&mut wt, &mut mt] {
        *x = Totals { revenue: round2(x.revenue), expenses: round2(x.expenses), profit: round2(x.profit) };
    }
    (week, month, wt, mt, round2(today_rev))
}

#[server]
pub async fn dashboard(today: String, tz: String) -> Result<Summary, ServerFnError> {
    use crate::api::{db::Db, sb::fail};
    let t = days_from_civil(&today).ok_or_else(|| fail("Data inválida."))?;
    let monday = iso_date(t - (t + 3).rem_euclid(7));
    let first = format!("{}-01", today.get(..7).unwrap_or_default());
    let from = if monday < first { monday } else { first };
    let (a, b) = day_range(&from, &today, &tz).ok_or_else(|| fail("Data inválida."))?;
    let db = Db::new().await?;
    #[derive(Deserialize)]
    struct P {
        name: Option<String>,
        stock_quantity: Option<i64>,
        min_stock: Option<i64>,
    }
    let (now, _) = day_range(&today, &today, &tz).ok_or_else(|| fail("Data inválida."))?;
    let q_tx = [("select", "id,type,kind,amount,net_profit,description,category,payment_method,date".to_string()), ("and", format!("(date.gte.{a},date.lt.{b})"))];
    let q_os = [("select", "id".to_string()), ("status", "eq.Pendente".into())];
    let q_prod = [("select", "name,stock_quantity,min_stock".to_string()), ("destination", "neq.test".into())];
    let q_act = [("select", "id,title,description,read,date".to_string()), ("order", "date.desc".into()), ("limit", "8".into())];
    let q_ev = [("select", "id,title,description,date,type,os_id".to_string()), ("date", format!("gte.{now}")), ("order", "date.asc".into()), ("limit", "1".into())];
    let (txs, os, prods, activities, events, cash, parts) = futures::join!(
        db.get::<Vec<Tx>>("transactions", &q_tx),
        db.get::<Vec<serde_json::Value>>("service_orders", &q_os),
        db.get::<Vec<P>>("products", &q_prod),
        db.get::<Vec<Activity>>("activities", &q_act),
        db.get::<Vec<crate::notices::Event>>("calendar_events", &q_ev),
        crate::api::cash_state(),
        crate::flow::list_part_orders(),
    );
    let (week, month, week_totals, month_totals, today_rev) = build_charts(&txs?, &today, &tz);
    let parts = parts.unwrap_or_default();
    let count = |s: &str| parts.iter().filter(|p| p.status == s).count();
    let to_pay: f64 = parts.iter().filter(|p| p.payment_id.is_none() && matches!(p.status.as_str(), "ordered" | "received")).map(|p| p.total_cost.unwrap_or(p.unit_cost * p.quantity as f64)).sum();
    Ok(Summary {
        week,
        month,
        week_totals,
        month_totals,
        today: today_rev,
        cash: cash?,
        pending: os?.len(),
        next_event: events.unwrap_or_default().into_iter().next(),
        parts: (count("requested"), count("ordered"), round2(to_pay)),
        low_stock: prods?.into_iter()
            .filter(|p| p.stock_quantity.unwrap_or(0) <= p.min_stock.unwrap_or(0) && p.min_stock.unwrap_or(0) > 0)
            .map(|p| (p.name.unwrap_or_default(), p.stock_quantity.unwrap_or(0), p.min_stock.unwrap_or(0)))
            .collect(),
        activities: activities.unwrap_or_default(),
    })
}

/// Curva suave (Catmull-Rom) por pontos (x, y), em comandos SVG.
pub fn smooth_path(pts: &[(f64, f64)]) -> String {
    let Some(&(x0, y0)) = pts.first() else { return String::new() };
    let mut d = format!("M{x0:.1},{y0:.1}");
    for i in 0..pts.len().saturating_sub(1) {
        let p0 = pts[i.saturating_sub(1)];
        let (p1, p2) = (pts[i], pts[i + 1]);
        let p3 = pts[(i + 2).min(pts.len() - 1)];
        // Controles presos entre os pontos: a curva nunca passa abaixo de zero
        let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, (p1.1 + (p2.1 - p0.1) / 6.0).clamp(p1.1.min(p2.1), p1.1.max(p2.1)));
        let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, (p2.1 - (p3.1 - p1.1) / 6.0).clamp(p1.1.min(p2.1), p1.1.max(p2.1)));
        d += &format!(" C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}", c1.0, c1.1, c2.0, c2.1, p2.0, p2.1);
    }
    d
}

#[component]
fn Chart(points: Vec<Point>, liquid: bool, current: usize) -> Element {
    let (w, h, pad) = (700.0, 180.0, 12.0);
    let vals: Vec<f64> = points.iter().map(|p| if liquid { p.liquido } else { p.bruto }).collect();
    let max = vals.iter().cloned().fold(0.0, f64::max).max(100.0);
    let n = vals.len().max(2) as f64;
    let pts: Vec<(f64, f64)> = vals.iter().enumerate().map(|(i, v)| (pad + i as f64 * (w - 2.0 * pad) / (n - 1.0), h - pad - v / max * (h - 2.0 * pad))).collect();
    let line = smooth_path(&pts);
    let area = format!("{line} L{:.1},{h} L{pad},{h} Z", pts.last().map(|p| p.0).unwrap_or(pad));
    let cur = pts.get(current).copied();
    let summary: Vec<String> = points.iter().zip(&vals).map(|(p, v)| format!("{} {}", p.label, brl(*v))).collect();
    rsx! {
        figure { class: "chart",
            svg { view_box: "0 0 {w} {h}", preserve_aspect_ratio: "none", role: "img", "aria-label": "Faturamento: {summary.join(\", \")}",
                defs {
                    linearGradient { id: "fx-area", x1: "0", y1: "0", x2: "0", y2: "1",
                        stop { offset: "0%", stop_color: "var(--accent)", stop_opacity: "0.35" }
                        stop { offset: "100%", stop_color: "var(--accent)", stop_opacity: "0" }
                    }
                }
                g { class: "chart-draw",
                path { d: "{area}", fill: "url(#fx-area)" }
                path { d: "{line}", fill: "none", stroke: "var(--accent)", stroke_width: "3", vector_effect: "non-scaling-stroke", stroke_linecap: "round" }
                }
                if let Some((x, y)) = cur {
                    g { class: "chart-dot",
                    line { x1: "{x}", x2: "{x}", y1: "0", y2: "{h}", stroke: "var(--accent)", stroke_dasharray: "3 4", stroke_opacity: "0.5", vector_effect: "non-scaling-stroke" }
                    circle { cx: "{x}", cy: "{y}", r: "5", fill: "var(--accent)", stroke: "var(--card)", stroke_width: "2", vector_effect: "non-scaling-stroke" }
                    }
                }
            }
            figcaption { class: "chart-labels",
                for (i, p) in points.iter().enumerate() {
                    span { key: "{i}", class: if i == current { "on" } else { "" }, "{p.label}" }
                }
            }
        }
    }
}

#[component]
pub fn Dashboard() -> Element {
    let data = use_resource(|| dashboard(today_iso(), tz_offset()));
    let mut month_view = use_signal(|| false);
    let mut liquid = use_signal(|| false);
    let mut hide = use_signal(|| false);
    let money = move |v: f64| if hide() { "R$ ••••".to_string() } else { brl(v) };
    rsx! {
        main { class: "page dash",
            crate::onboarding::Onboarding {}
            header { class: "page-head",
                Greeting {}
                button { class: "icon-btn", aria_label: if hide() { "Mostrar valores" } else { "Ocultar valores" }, aria_pressed: "{hide()}", onclick: move |_| hide.toggle(),
                    span { class: "icon", if hide() { "visibility_off" } else { "visibility" } }
                }
            }
            match &*data.read() {
                None => rsx! { div { class: "dash-grid", div { class: "card skeleton tall" } div { class: "card skeleton" } } },
                Some(Err(err)) => rsx! { p { class: "error", role: "alert", "{crate::ui::clean_err(err)}" } },
                Some(Ok(d)) => {
                    let (points, tot) = if month_view() { (d.month.clone(), d.month_totals.clone()) } else { (d.week.clone(), d.week_totals.clone()) };
                    let t = days_from_civil(&today_iso()).unwrap_or(0);
                    let current = if month_view() { ((today_iso()[8..10].parse::<usize>().unwrap_or(1) - 1) / 7).min(3) } else { (t + 3).rem_euclid(7) as usize };
                    let vals: Vec<f64> = points.iter().map(|p| if liquid() { p.liquido } else { p.bruto }).collect();
                    let best = points.iter().zip(&vals).filter(|(_, v)| **v > 0.0).max_by(|a, b| a.1.total_cmp(b.1)).map(|(p, v)| (p.label.clone(), *v));
                    let headline = if liquid() { tot.revenue - tot.expenses } else { tot.revenue };
                    let pct = |x: f64| if tot.revenue > 0.0 { (x / tot.revenue * 100.0).round() as i64 } else { 0 };
                    let (fund, open) = match &d.cash.open { Some(f) => (crate::pay::expected(f)[0], true), None => (d.cash.last_closed_amount.unwrap_or(0.0), false) };
                    let (to_order, on_way, to_pay) = d.parts;
                    rsx! {
                        div { class: "dash-grid",
                            section { class: "card revenue",
                                div { class: "card-head",
                                    span { class: "icon tile", "payments" }
                                    div { h2 { "Faturamento" } small { class: "muted", if month_view() { "Este mês" } else { "Esta semana" } } }
                                    div { class: "seg", role: "tablist",
                                        button { role: "tab", aria_selected: "{!month_view()}", class: if !month_view() { "on" } else { "" }, onclick: move |_| month_view.set(false), "Semana" }
                                        button { role: "tab", aria_selected: "{month_view()}", class: if month_view() { "on" } else { "" }, onclick: move |_| month_view.set(true), "Mês" }
                                    }
                                }
                                div { class: "headline",
                                    div {
                                        span { class: if liquid() { "dot ok" } else { "dot" } } span { class: "muted", if liquid() { " Líquido" } else { " Receita bruta" } }
                                        p { class: "big", "data-count": if !hide() { "{headline}" }, "{money(headline)}" }
                                    }
                                    div { class: "mini-stats",
                                        div { small { if month_view() { "Semana atual" } else { "Hoje" } } strong { "data-count": if !hide() { "{vals.get(current).copied().unwrap_or(0.0)}" }, "{money(vals.get(current).copied().unwrap_or(0.0))}" } }
                                        div { small { if month_view() { "Melhor semana" } else { "Melhor dia" } if let Some((l, _)) = &best { " · {l}" } } strong { "data-count": if !hide() { "{best.as_ref().map(|b| b.1).unwrap_or(0.0)}" }, "{money(best.as_ref().map(|b| b.1).unwrap_or(0.0))}" } }
                                    }
                                }
                                Chart { key: "{month_view()}-{liquid()}", points: points.clone(), liquid: liquid(), current }
                                div { class: "metric-row",
                                    button { class: if !liquid() { "metric on" } else { "metric" }, aria_pressed: "{!liquid()}", onclick: move |_| liquid.set(false),
                                        small { span { class: "dot" } " Receita bruta" } strong { "data-count": if !hide() { "{tot.revenue}" }, "{money(tot.revenue)}" } small { class: "muted", "Tudo que entrou" } }
                                    Link { class: "metric", to: crate::Route::Financial {},
                                        small { "Despesas" } strong { class: "out", "data-count": if !hide() { "{tot.expenses}" }, "−{money(tot.expenses)}" } small { class: "muted", if tot.revenue > 0.0 { "{pct(tot.expenses)}% da receita" } else { "Saídas do período" } } }
                                    button { class: if liquid() { "metric on" } else { "metric" }, aria_pressed: "{liquid()}", onclick: move |_| liquid.set(true),
                                        small { span { class: "dot ok" } " Líquido" } strong { class: "in", "data-count": if !hide() { "{tot.revenue - tot.expenses}" }, "{money(tot.revenue - tot.expenses)}" } small { class: "muted", "Receita − despesas" } }
                                    Link { class: "metric", to: crate::Route::Financial {},
                                        small { "Lucro estimado" } strong { "data-count": if !hide() { "{tot.profit}" }, "{money(tot.profit)}" } small { class: "muted", if tot.revenue > 0.0 { "Margem de {pct(tot.profit)}%" } else { "Após custos" } } }
                                }
                            }
                            div { class: "side",
                                section { class: "card fund",
                                    small { class: "overline", "Fundo de caixa (somente dinheiro)" }
                                    span { class: if open { "pill ok" } else { "pill off" }, if open { "● Aberto" } else { "● Fechado" } }
                                    p { class: "big-2", "{money(fund)}" }
                                    if let Some(f) = &d.cash.open {
                                        if let [c, x, k] = crate::pay::shift_expenses(f) {
                                            if c + x + k > 0.0 {
                                                div { class: "shift-exp",
                                                    div { class: "between", span { "Despesas do Turno:" } strong { class: "out", "−{money(c + x + k)}" } }
                                                    div { class: "chips",
                                                        if x > 0.0 { span { class: "tag pix", "Pix: −{money(x)}" } }
                                                        if c > 0.0 { span { class: "tag cash", "Dinheiro: −{money(c)}" } }
                                                        if k > 0.0 { span { class: "tag card", "Cartão: −{money(k)}" } }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if open {
                                        div { class: "fund-actions",
                                            Link { class: "btn ok-btn", to: crate::Route::Pdv {}, "PDV" }
                                            Link { class: "btn secondary round-btn", to: crate::Route::Cash {}, aria_label: "Ver caixa", span { class: "icon", aria_hidden: "true", "payments" } }
                                        }
                                    } else {
                                        Link { class: "btn block", to: crate::Route::Cash {}, "ABRIR CAIXA" }
                                    }
                                }
                                div { class: "pair",
                                    Link { class: "card tile-card", to: crate::Route::OsList {},
                                        div { span { class: "icon tile", "pending_actions" } strong { class: "count", "{d.pending}" } }
                                        div { strong { "Pendentes" } small { class: "muted", "Ordens de serviço" } }
                                    }
                                    Link { class: "card tile-card", to: crate::Route::Agenda {},
                                        div { span { class: "icon tile alt", "event" } strong { class: "count", if d.next_event.is_some() { "1" } else { "0" } } }
                                        match &d.next_event {
                                            Some(e) => rsx! { div { strong { "{e.title}" } small { class: "muted", "{short_dt(&e.date)}" } } },
                                            None => rsx! { div { strong { "Agenda Vazia" } small { class: "muted", "Sem compromissos" } } },
                                        }
                                    }
                                }
                                if !d.low_stock.is_empty() {
                                    section { class: "card low-stock",
                                        div { class: "card-head",
                                            span { class: "icon sev sev-urgent", aria_hidden: "true", "warning" }
                                            div { h2 { "Estoque Mínimo" } small { class: "muted", "Reposição recomendada" } }
                                            Link { class: "link", to: crate::Route::Inventory {}, "Estoque" }
                                        }
                                        div { class: "low-list",
                                            for (i, (name, qty, min)) in d.low_stock.iter().enumerate() {
                                                Link { key: "{i}", class: "low-row", to: crate::Route::Inventory {},
                                                    span { class: "todo-text", "{name}" }
                                                    span { class: "low-qty", "{qty} un (Mín: {min})" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Link { class: "card parts-card", to: crate::Route::Parts {},
                            div { class: "card-head",
                                span { class: "icon tile", "local_shipping" }
                                h2 { "Encomendas" }
                                span { class: "icon", "chevron_right" }
                            }
                            div { class: "trio",
                                div { small { "A pedir" } strong { "{to_order}" } }
                                div { small { "A caminho" } strong { "{on_way}" } }
                                div { small { "A pagar" } strong { "{money(to_pay)}" } }
                            }
                        }
                        div { class: "dash-bottom",
                            div { class: "quick",
                                Link { class: "card quick-btn", to: crate::Route::OsNew {}, span { class: "icon", "add_circle" } "Nova OS" }
                                Link { class: "card quick-btn", to: crate::Route::Inventory {}, span { class: "icon", "inventory_2" } "Estoque" }
                                Link { class: "card quick-btn", to: crate::Route::Films {}, span { class: "icon", "devices" } "Películas" }
                                Link { class: "card quick-btn", to: crate::Route::SettingsPage {}, span { class: "icon", "tune" } "Ajustes" }
                            }
                            section { class: "card",
                                div { class: "card-head", h2 { "Atividades Recentes" } Link { to: crate::Route::Notices {}, "Ver todas" } }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tx(kind: &str, ty: &str, amount: f64, date: &str) -> Tx {
        Tx { id: "x".into(), kind_type: ty.into(), kind: Some(kind.into()), amount, net_profit: None, description: None, category: None, payment_method: None, date: Some(date.into()) }
    }

    #[test]
    fn graficos() {
        // 2026-12-13 é domingo: semana começa em 07/12
        let txs = [
            tx("sale", "income", 100.0, "2026-12-07T12:00:00+00:00"),
            tx("sale", "income", 50.0, "2026-12-14T01:00:00+00:00"), // 13/12 22h em -03:00
            tx("expense", "expense", 30.0, "2026-12-08T12:00:00+00:00"),
            tx("withdrawal", "expense", 999.0, "2026-12-08T12:00:00+00:00"), // sangria não conta
            tx("sale", "income", 20.0, "2026-12-01T12:00:00+00:00"),
        ];
        let (w, m, wt, mt, today) = build_charts(&txs, "2026-12-13", "-03:00");
        assert_eq!((w[0].bruto, w[6].bruto, w[1].liquido), (100.0, 50.0, 0.0));
        assert_eq!(wt, Totals { revenue: 150.0, expenses: 30.0, profit: 120.0 });
        assert_eq!((m[0].bruto, m[1].bruto, m[1].liquido), (120.0, 50.0, 20.0));
        assert_eq!(mt.revenue, 170.0);
        assert_eq!(today, 50.0);
        assert!(smooth_path(&[(0.0, 10.0), (5.0, 0.0), (10.0, 10.0)]).starts_with("M0.0,10.0 C"));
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
