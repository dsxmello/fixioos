//! PDV: venda de produtos do estoque e itens avulsos, com as mesmas formas de pagamento da entrega.
use crate::contacts::{Contact, list_contacts};
use crate::inventory::{Product, list_products};
use crate::models::brl;
use crate::pay::*;
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

/// Editor das formas de pagamento (usado na entrega da OS e no PDV).
#[component]
pub fn PaymentLines(to_pay: f64, fees: CardFees, lines: Signal<Vec<PaymentLine>>) -> Element {
    let left = remaining(to_pay, &lines.read());
    rsx! {
                    for (n, line) in lines().into_iter().enumerate() {
                        div { key: "{n}", class: "pay-line",
                            select { aria_label: "Forma de pagamento", value: "{line.method}",
                                onchange: move |e| {
                                    let mut l = lines.write();
                                    l[n].method = e.value();
                                    l[n].pass_fee = l[n].method == "card";
                                },
                                for (k, label) in METHODS { option { value: k, "{label}" } }
                            }
                            input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal", aria_label: "Valor",
                                value: "{line.base}",
                                oninput: move |e| lines.write()[n].base = e.value().replace(',', ".").parse().unwrap_or(0.0) }
                            if line.method == "card" {
                                select { aria_label: "Parcelas", value: "{line.installments}",
                                    onchange: move |e| lines.write()[n].installments = e.value().parse().unwrap_or(1),
                                    for p in 1..=MAX_INSTALLMENTS { option { value: p, "{p}x" } }
                                }
                            }
                            if line.method == "card" || line.method == "debit" {
                                label { class: "check",
                                    input { r#type: "checkbox", checked: line.pass_fee,
                                        onchange: move |e| lines.write()[n].pass_fee = e.checked() }
                                    "Cliente paga a taxa ({fees.percent(&line.method, line.installments)}%)"
                                }
                            }
                            span { class: "muted", "Cobrar {brl(resolve(&line, &fees).charged)}" }
                            if lines.read().len() > 1 {
                                button { r#type: "button", class: "link", onclick: move |_| { lines.write().remove(n); }, "Remover" }
                            }
                        }
                    }
                    if left.abs() >= 0.01 {
                        p { class: if left > 0.0 { "muted" } else { "error" },
                            if left > 0.0 { "Falta {brl(left)}" } else { "Passou {brl(-left)} do valor" }
                        }
                    }
                    button { r#type: "button", class: "secondary", disabled: left <= 0.0,
                        onclick: move |_| lines.write().push(PaymentLine::new("cash", left)), "+ Outra forma" }
                
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CartLine {
    pub product_id: Option<String>,
    pub name: String,
    pub price: f64,
    pub quantity: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PdvInfo {
    pub fees: CardFees,
    pub cash_open: bool,
}

#[server]
pub async fn pdv_info() -> Result<PdvInfo, ServerFnError> {
    use crate::api::db::Db;
    let db = Db::new().await?;
    #[derive(Deserialize)]
    struct P {
        card_fees: Option<serde_json::Value>,
        default_card_fee: Option<f64>,
    }
    let tenant = db.tenant().await?;
    let p: Vec<P> = db.get("profiles", &[("select", "card_fees,default_card_fee".into()), ("user_id", format!("eq.{tenant}"))]).await?;
    let open: Vec<serde_json::Value> = db.get("cash_flows", &[("select", "id".into()), ("status", "eq.OPEN".into()), ("limit", "1".into())]).await?;
    let fees = p.first().map(|p| CardFees::from_json(p.card_fees.as_ref().unwrap_or(&serde_json::Value::Null), p.default_card_fee)).unwrap_or_default();
    Ok(PdvInfo { fees, cash_open: !open.is_empty() })
}

/// Registra a venda. Preço e custo dos produtos vêm do banco; só itens avulsos usam o preço digitado.
/// Igual ao TS, a venda não dá baixa no estoque.
#[server]
pub async fn pdv_sale(cart: Vec<CartLine>, client_id: Option<String>, use_cashback: bool, lines: Vec<PaymentLine>) -> Result<f64, ServerFnError> {
    use crate::api::{db::*, sb::fail};
    use serde_json::json;
    if cart.is_empty() || cart.len() > 200 {
        return Err(fail("Carrinho vazio."));
    }
    let db = Db::new().await?;
    let tenant = db.tenant().await?;

    #[derive(Deserialize)]
    struct Prod {
        id: String,
        price_sell: Option<f64>,
        price_cost: Option<f64>,
    }
    let ids: Vec<&str> = cart.iter().filter_map(|c| c.product_id.as_deref()).collect();
    for id in &ids {
        check_id(id)?;
    }
    let prods: Vec<Prod> = if ids.is_empty() {
        vec![]
    } else {
        db.get("products", &[("select", "id,price_sell,price_cost".into()), ("id", format!("in.({})", ids.join(",")))]).await?
    };
    let (mut total, mut cost) = (0.0, 0.0);
    for c in &cart {
        if !(1..=10_000).contains(&c.quantity) || c.name.trim().is_empty() || !text_ok(&c.name, 200) {
            return Err(fail("Item inválido."));
        }
        let q = c.quantity as f64;
        match &c.product_id {
            Some(id) => {
                let p = prods.iter().find(|p| &p.id == id).ok_or_else(|| fail("Produto não encontrado."))?;
                total += p.price_sell.unwrap_or(0.0) * q;
                cost += p.price_cost.unwrap_or(0.0) * q;
            }
            None if money_ok(c.price) => total += c.price * q,
            None => return Err(fail("Preço inválido.")),
        }
    }
    let total = round2(total);

    #[derive(Deserialize)]
    struct Client {
        id: String,
        name: String,
        cashback_balance: Option<f64>,
    }
    let client: Option<Client> = match &client_id {
        Some(id) => {
            check_id(id)?;
            db.get::<Vec<Client>>("suppliers", &[("select", "id,name,cashback_balance".into()), ("id", format!("eq.{id}"))]).await?.into_iter().next()
        }
        None => None,
    };
    let balance = client.as_ref().and_then(|c| c.cashback_balance).unwrap_or(0.0).max(0.0);
    let applied = if use_cashback { round2(balance.min(total)) } else { 0.0 };
    let payable = round2(total - applied);

    let open: Vec<serde_json::Value> = db.get("cash_flows", &[("select", "id".into()), ("status", "eq.OPEN".into()), ("order", "date.desc".into()), ("limit", "1".into())]).await?;
    let flow_id = open.first().and_then(|f| f["id"].as_str()).ok_or_else(|| fail("Caixa fechado. Abra o caixa para vender."))?.to_string();

    if payable > 0.0 {
        if !is_complete(payable, &lines) {
            return Err(fail("A soma das formas de pagamento precisa ser igual ao total."));
        }
        #[derive(Deserialize)]
        struct P {
            card_fees: Option<serde_json::Value>,
            default_card_fee: Option<f64>,
        }
        let p: Vec<P> = db.get("profiles", &[("select", "card_fees,default_card_fee".into()), ("user_id", format!("eq.{tenant}"))]).await?;
        let fees = p.first().map(|p| CardFees::from_json(p.card_fees.as_ref().unwrap_or(&serde_json::Value::Null), p.default_card_fee)).unwrap_or_default();
        let resolved: Vec<Resolved> = lines.iter().map(|l| resolve(l, &fees)).collect();
        // Vender abaixo do custo (ou com cashback) dá prejuízo: o lucro pode ser negativo (igual ao TS)
        let profits = split_profit(payable - cost, payable, &resolved);
        let client_note = client.as_ref().map(|c| format!(" - Cliente: {}", c.name)).unwrap_or_default();
        let cashback_note = if applied > 0.0 { format!(" (Cashback Resgatado: -{})", brl(applied)) } else { String::new() };
        let n = resolved.len();
        let rows: Vec<_> = resolved.iter().zip(&profits).enumerate().map(|(i, (p, profit))| json!({
            "user_id": tenant, "cash_flow_id": flow_id, "type": "income", "kind": "sale",
            "amount": p.charged, "net_profit": profit, "fee_amount": p.fee,
            "installments": (p.line.method == "card").then_some(p.line.installments),
            "payment_method": p.line.method, "category": "Venda",
            "description": format!("Venda PDV - {} itens{client_note}{cashback_note}{}", cart.len(),
                if n > 1 { format!(" ({}/{n})", i + 1) } else { String::new() }),
        })).collect();
        db.insert::<serde_json::Value>("transactions", &json!(rows)).await?;
    }

    // Cashback: resgata o usado; sem resgate, gera sobre o valor pago (falha não desfaz a venda)
    let mut earned = 0.0;
    if let Some(c) = &client {
        #[derive(Deserialize)]
        struct P {
            cashback_percent: Option<f64>,
        }
        let pct = db.get::<Vec<P>>("profiles", &[("select", "cashback_percent".into()), ("user_id", format!("eq.{tenant}"))]).await
            .ok().and_then(|p| p.into_iter().next()).and_then(|p| p.cashback_percent).unwrap_or(5.0);
        earned = if applied > 0.0 { 0.0 } else { earned_cashback(payable, pct) };
        let _ = db.patch("suppliers", &c.id, &json!({ "cashback_balance": round2((balance - applied + earned).max(0.0)) })).await;
    }
    Ok(earned)
}

#[component]
pub fn Pdv() -> Element {
    let products = use_resource(list_products);
    let clients = use_resource(|| list_contacts("CLIENT".into()));
    let mut info = use_resource(pdv_info);
    let mut cart = use_signal(Vec::<CartLine>::new);
    let mut search = use_signal(String::new);
    let mut category = use_signal(String::new);
    let mut show_adhoc = use_signal(|| false);
    let mut scanning = use_signal(|| false);
    let mut client = use_signal(|| None::<Contact>);
    let mut client_search = use_signal(String::new);
    let mut use_cashback = use_signal(|| false);
    let mut lines = use_signal(Vec::<PaymentLine>::new);
    let mut adhoc = use_signal(|| (String::new(), 0.0));
    let mut error = use_signal(|| None::<String>);
    let mut done = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let total = use_memo(move || round2(cart.read().iter().map(|c| c.price * c.quantity as f64).sum()));
    let payable = use_memo(move || {
        let bal = if use_cashback() { client.read().as_ref().and_then(|c| c.cashback_balance).unwrap_or(0.0) } else { 0.0 };
        round2((total() - bal.min(total())).max(0.0))
    });
    use_effect(move || lines.set(vec![PaymentLine::new("pix", payable())]));

    let mut add = move |p: &Product| {
        let mut c = cart.write();
        if let Some(line) = c.iter_mut().find(|l| l.product_id.as_deref() == Some(p.id.as_str())) {
            line.quantity += 1;
        } else {
            c.push(CartLine { product_id: Some(p.id.clone()), name: p.name.clone(), price: p.price_sell.unwrap_or(0.0), quantity: 1 });
        }
    };
    let checkout = move |_| async move {
        busy.set(true);
        error.set(None);
        let client_id = client.read().as_ref().map(|c| c.id.clone()); // não segurar o borrow durante o await
        match pdv_sale(cart(), client_id, use_cashback(), lines()).await {
            Ok(earned) => {
                done.set(Some(if earned > 0.0 { format!("Venda registrada! Cliente ganhou {} de cashback.", brl(earned)) } else { "Venda registrada.".into() }));
                cart.set(vec![]);
                client.set(None);
                use_cashback.set(false);
            }
            Err(err) => error.set(Some(crate::ui::clean_err(&err))),
        }
        busy.set(false);
    };

    let q = search().to_lowercase();
    let cq = client_search().to_lowercase();
    let fees = match &*info.read() { Some(Ok(i)) => Some(i.clone()), _ => None };
    let complete = payable() <= 0.0 || is_complete(payable(), &lines.read());

    rsx! {
        main { class: "page pdv",
            section {
                header { class: "page-head",
                    div { h1 { "Frente de Caixa" } p { class: "muted sub", "Realize vendas e escaneie produtos em tempo real." } }
                }
                if let Some(Ok(list)) = &*products.read() {
                    {
                        let mut cats: Vec<String> = list.iter().filter_map(|p| p.category.clone()).filter(|c| !c.trim().is_empty()).collect();
                        cats.sort();
                        cats.dedup();
                        rsx! {
                            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Categorias",
                                button { role: "tab", aria_selected: category().is_empty(), class: if category().is_empty() { "chip active" } else { "chip" }, onclick: move |_| category.set(String::new()), "Todos" }
                                for c in cats {
                                    button { key: "{c}", role: "tab", aria_selected: category() == c, class: if category() == c { "chip active" } else { "chip" },
                                        onclick: { let c = c.clone(); move |_| category.set(c.clone()) }, "{c}" }
                                }
                            }
                        }
                    }
                }
                div { class: "search-row",
                    div { class: "searchbar",
                        span { class: "icon", aria_hidden: "true", "search" }
                        input { r#type: "search", placeholder: "Buscar produto...", aria_label: "Buscar produto ou código de barras",
                            value: search, oninput: move |e| search.set(e.value()),
                            onkeydown: move |e| {
                                // Leitor de código de barras: Enter com o código exato adiciona direto
                                if e.key() == Key::Enter {
                                    if let Some(Ok(list)) = &*products.read() {
                                        if let Some(p) = list.iter().find(|p| p.barcode.as_deref() == Some(search().trim())) {
                                            add(p);
                                            search.set(String::new());
                                        }
                                    }
                                }
                            } }
                    }
                    button { class: "pill-btn outline", aria_label: "Escanear", onclick: move |_| scanning.set(true),
                        span { class: "icon", aria_hidden: "true", "barcode_scanner" } span { class: "hide-sm", "Escanear" } }
                    button { class: "pill-btn outline", aria_label: "Item avulso", aria_expanded: "{show_adhoc()}", onclick: move |_| show_adhoc.toggle(),
                        span { class: "icon", aria_hidden: "true", "add" } span { class: "hide-sm", "Item Avulso" } }
                }
                if scanning() {
                    BarcodeScanner {
                        on_close: move |_| scanning.set(false),
                        on_scan: move |code: String| {
                            let found = match &*products.read() { Some(Ok(list)) => list.iter().find(|p| p.barcode.as_deref() == Some(code.as_str())).cloned(), _ => None };
                            match found {
                                Some(p) => add(&p),
                                None => { search.set(code); scanning.set(false); }
                            }
                        },
                    }
                }
                if show_adhoc() {
                    div { class: "card row adhoc",
                        Field { label: "Descrição", value: adhoc().0, on_input: move |v| adhoc.write().0 = v }
                        Money { label: "Preço", value: adhoc().1, on_input: move |v| adhoc.write().1 = v }
                        button { r#type: "button", onclick: move |_| {
                            let (name, price) = adhoc();
                            if !name.trim().is_empty() && price > 0.0 {
                                cart.write().push(CartLine { product_id: None, name, price, quantity: 1 });
                                adhoc.set((String::new(), 0.0));
                                show_adhoc.set(false);
                            }
                        }, "Adicionar" }
                    }
                }
                match &*products.read() {
                    None => rsx! { div { class: "os-grid", for i in 0..8 { div { key: "{i}", class: "card skeleton os-tile" } } } },
                    Some(Err(err)) => rsx! { p { class: "error", "{crate::ui::clean_err(err)}" } },
                    Some(Ok(list)) => {
                        let shown: Vec<Product> = list.iter().filter(|p| p.for_sale_pdv != Some(false) && p.destination.as_deref() != Some("test"))
                            .filter(|p| category().is_empty() || p.category.as_deref() == Some(category().as_str()))
                            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.barcode.as_deref() == Some(q.as_str())).take(60).cloned().collect();
                        rsx! {
                            if shown.is_empty() {
                                div { class: "empty-state card", span { class: "icon", aria_hidden: "true", "sentiment_dissatisfied" } p { "Nenhum produto encontrado. Cadastre no Estoque ou use Item Avulso." } }
                            }
                            ul { class: "os-grid pdv-grid",
                                for p in shown {
                                    {
                                        let idx = cart.read().iter().position(|l| l.product_id.as_deref() == Some(p.id.as_str()));
                                        let qty = idx.map(|i| cart.read()[i].quantity).unwrap_or(0);
                                        rsx! {
                                            li { key: "{p.id}", class: "pdv-cell",
                                                button { class: "card os-tile", aria_label: "Adicionar {p.name}", onclick: { let p = p.clone(); move |_| add(&p) },
                                                    span { class: "icon os-icon", aria_hidden: "true", "inventory_2" }
                                                    strong { class: "clamp2", "{p.name}" }
                                                    span { class: "os-client", "{p.category.clone().unwrap_or_else(|| \"Geral\".into())}" }
                                                    span { class: "os-price", "{brl(p.price_sell.unwrap_or(0.0))}" }
                                                    if p.low() { span { class: "status-pill st-warn", "{p.stock_quantity.unwrap_or(0)} un" } }
                                                }
                                                if let Some(i) = idx {
                                                    div { class: "in-cart",
                                                        span { "No Carrinho" }
                                                        div { class: "qty",
                                                            button { r#type: "button", aria_label: "Diminuir quantidade no carrinho",
                                                                onclick: move |_| { let mut w = cart.write(); if w[i].quantity > 1 { w[i].quantity -= 1 } else { w.remove(i); } },
                                                                span { class: "icon", "remove" } }
                                                            // Chave pela quantidade: o número "pula" a cada mudança
                                                            for q in std::iter::once(qty) { strong { key: "{q}", class: "bump", "{q}" } }
                                                            button { r#type: "button", aria_label: "Aumentar quantidade no carrinho", onclick: move |_| cart.write()[i].quantity += 1,
                                                                span { class: "icon", "add" } }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
            if !cart.read().is_empty() {
                a { class: "fab cart-fab", href: "#carrinho", aria_label: "Abrir carrinho",
                    span { class: "icon", aria_hidden: "true", "shopping_cart" }
                    span { "{cart.read().iter().map(|c| c.quantity).sum::<i64>()} · {brl(total())}" }
                }
            }
            aside { id: "carrinho", class: "card cart",
                h2 { "Carrinho de compras" }
                if let Some(msg) = done() { p { class: "ok", role: "status", "{msg}" } }
                if cart.read().is_empty() { p { class: "muted", "Toque em um produto para adicionar." } }
                for (i, c) in cart().into_iter().enumerate() {
                    div { key: "{i}", class: "item-row",
                        span { "{c.name}" }
                        div { class: "qty",
                            button { r#type: "button", class: "secondary", aria_label: "Menos",
                                onclick: move |_| { let mut w = cart.write(); if w[i].quantity > 1 { w[i].quantity -= 1 } else { w.remove(i); } }, "−" }
                            for q in std::iter::once(c.quantity) { span { key: "{q}", class: "bump", "{q}" } }
                            button { r#type: "button", class: "secondary", aria_label: "Mais", onclick: move |_| cart.write()[i].quantity += 1, "+" }
                        }
                        span { "{brl(c.price * c.quantity as f64)}" }
                    }
                }
                h3 { "Cliente (cashback)" }
                if let Some(c) = client() {
                    div { class: "item-row",
                        span { "{c.name}" }
                        span { class: "muted", "Saldo {brl(c.cashback_balance.unwrap_or(0.0))}" }
                        button { class: "link", onclick: move |_| { client.set(None); use_cashback.set(false); }, "Trocar" }
                    }
                    if c.cashback_balance.unwrap_or(0.0) > 0.0 {
                        label { class: "check",
                            input { r#type: "checkbox", checked: use_cashback(), onchange: move |e| use_cashback.set(e.checked()) }
                            "Usar cashback"
                        }
                    }
                } else {
                    input { r#type: "search", class: "search", placeholder: "Buscar cliente (opcional)", aria_label: "Buscar cliente",
                        value: client_search, oninput: move |e| client_search.set(e.value()) }
                    if !cq.is_empty() {
                        if let Some(Ok(list)) = &*clients.read() {
                            ul { class: "picker",
                                for c in list.iter().filter(|c| c.name.to_lowercase().contains(&cq) || c.phone.as_deref().is_some_and(|p| p.contains(&cq))).take(8) {
                                    li { key: "{c.id}",
                                        button { class: "link", onclick: { let c = c.clone(); move |_| { client.set(Some(c.clone())); client_search.set(String::new()); } },
                                            "{c.name}" }
                                    }
                                }
                            }
                        }
                    }
                }
                p { class: "total", "data-count": "{total()}", "Total: {brl(total())}" }
                if payable() != total() { p { class: "total", "A pagar: {brl(payable())}" } }
                match fees {
                    None => rsx! {},
                    Some(i) if !i.cash_open => rsx! {
                        p { class: "error", "Caixa fechado. " Link { to: crate::Route::Cash {}, "Abra o caixa" } " para vender." }
                        button { class: "secondary", onclick: move |_| info.restart(), "Já abri" }
                    },
                    Some(i) => rsx! {
                        if !cart.read().is_empty() && payable() > 0.0 {
                            PaymentLines { to_pay: payable(), fees: i.fees.clone(), lines }
                        }
                        ErrorMsg { error: error() }
                        button { disabled: busy() || cart.read().is_empty() || !complete, onclick: checkout,
                            if busy() { "Registrando…" } else { "Finalizar venda" } }
                    },
                }
            }
        }
    }
}

/// Câmera + BarcodeDetector do navegador (igual ao TS). Envia {code} a cada leitura ou {err}.
const SCAN_JS: &str = r#"
let v=null;for(let i=0;i<40&&!v;i++){v=document.getElementById('fx-scan-video');if(!v)await new Promise(r=>setTimeout(r,25));}
if(!v){return;}
if(!('BarcodeDetector' in window)){dioxus.send({err:'Este navegador não lê código de barras pela câmera. Use o Chrome no Android ou um leitor USB.'});return;}
let s;try{s=await navigator.mediaDevices.getUserMedia({video:{facingMode:'environment'}});}catch(e){dioxus.send({err:'Não foi possível abrir a câmera. Verifique a permissão do navegador.'});return;}
window.__fxScan=s;v.srcObject=s;await v.play().catch(()=>{});
const d=new BarcodeDetector({formats:['code_128','code_39','ean_13','ean_8','upc_a','upc_e']});
while(window.__fxScan===s){try{const r=await d.detect(v);if(r.length){dioxus.send({code:r[0].rawValue});await new Promise(x=>setTimeout(x,1500));}}catch(e){}await new Promise(x=>requestAnimationFrame(x));}
"#;
const SCAN_STOP_JS: &str = "if(window.__fxScan){window.__fxScan.getTracks().forEach(t=>t.stop());window.__fxScan=null;}";

#[component]
pub fn BarcodeScanner(on_scan: EventHandler<String>, on_close: EventHandler<()>) -> Element {
    let mut error = use_signal(|| None::<String>);
    let mut last = use_signal(|| None::<String>);
    use_future(move || async move {
        let mut ev = document::eval(SCAN_JS);
        while let Ok(msg) = ev.recv::<serde_json::Value>().await {
            if let Some(e) = msg["err"].as_str() {
                error.set(Some(e.to_string()));
            } else if let Some(code) = msg["code"].as_str().map(str::trim).filter(|c| !c.is_empty() && c.len() <= 64) {
                last.set(Some(code.to_string()));
                on_scan.call(code.to_string());
            }
        }
    });
    use_drop(|| { document::eval(SCAN_STOP_JS); });
    rsx! {
        div { class: "modal-scrim", onclick: move |_| on_close.call(()) }
        div { class: "card form sheet scanner", role: "dialog", aria_modal: "true", aria_label: "Escanear código de barras",
            div { class: "between",
                h2 { "Escanear" }
                button { r#type: "button", class: "round", aria_label: "Fechar", onclick: move |_| on_close.call(()), span { class: "icon", aria_hidden: "true", "close" } }
            }
            if let Some(e) = error() {
                p { class: "error", role: "alert", "{e}" }
            } else {
                div { class: "scan-frame",
                    video { id: "fx-scan-video", autoplay: true, muted: true, playsinline: "true" }
                    span { class: "scan-line", aria_hidden: "true" }
                }
                p { class: "muted small", role: "status",
                    if let Some(c) = last() { "Lido: {c}" } else { "Aponte a câmera para o código de barras do produto." } }
            }
        }
    }
}
