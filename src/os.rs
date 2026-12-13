//! Telas de ordem de serviço: lista, nova OS e detalhe.
use crate::api;
use crate::models::*;
use crate::pay::*;
use crate::Route;
use dioxus::prelude::*;

#[component]
pub fn OsList() -> Element {
    let mut search = use_signal(String::new);
    let mut status = use_signal(String::new);
    let mut page = use_signal(|| 0usize);
    let orders = use_resource(move || async move { api::list_service_orders(search(), status(), page()).await });

    rsx! {
        main { class: "page",
            header { class: "page-head",
                h1 { "Ordens de serviço" }
                Link { class: "btn", to: Route::OsNew {}, "+ Nova OS" }
            }
            div { class: "filters",
                input { r#type: "search", placeholder: "Buscar cliente, aparelho ou nº da OS",
                    aria_label: "Buscar", value: search,
                    oninput: move |e| { search.set(e.value()); page.set(0); } }
                select { aria_label: "Status", value: status,
                    onchange: move |e| { status.set(e.value()); page.set(0); },
                    option { value: "", "Todos os status" }
                    for s in STATUSES { option { value: s, "{s}" } }
                }
            }
            match &*orders.read() {
                None => rsx! { p { "Carregando…" } },
                Some(Err(err)) => rsx! { p { class: "error", role: "alert", "{err}" } },
                Some(Ok(list)) if list.is_empty() => rsx! { p { class: "muted", "Nenhuma OS encontrada." } },
                Some(Ok(list)) => rsx! {
                    ul { class: "os-list",
                        for os in list.iter() {
                            li { key: "{os.id}",
                                Link { class: "card os", to: Route::OsDetail { id: os.id.clone() },
                                    div { class: "os-head",
                                        strong { "#{os.os_number.unwrap_or_default()} · {os.client_name}" }
                                        span { class: "badge", "{os.status}" }
                                    }
                                    p { "{os.device_model}" }
                                    div { class: "os-head",
                                        span { class: "muted", "{date_br(&os.created_at)}" }
                                        span { class: "price", "{brl(os.total_price)}" }
                                    }
                                }
                            }
                        }
                    }
                    nav { class: "pager",
                        button { disabled: page() == 0, onclick: move |_| page -= 1, "Anterior" }
                        span { "Página {page() + 1}" }
                        button { disabled: list.len() < api::PAGE_SIZE, onclick: move |_| page += 1, "Próxima" }
                    }
                },
            }
        }
    }
}

#[component]
pub fn OsNew() -> Element {
    let nav = navigator();
    let mut os = use_signal(NewOs::default);
    let mut item = use_signal(|| OsItem { quantity: 1, ..Default::default() });
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let submit = move |e: FormEvent| {
        async move {
            e.prevent_default();
            if let Err(msg) = os.read().validate() {
                error.set(Some(msg));
                return;
            }
            busy.set(true);
            match api::create_service_order(os()).await {
                Ok(id) => { nav.replace(Route::OsDetail { id }); }
                Err(err) => error.set(Some(err.to_string())),
            }
            busy.set(false);
        }
    };

    let add_item = move |_| {
        let it = item();
        if it.name.trim().is_empty() || it.quantity < 1 {
            return;
        }
        os.write().items.push(it);
        item.set(OsItem { quantity: 1, ..Default::default() });
    };

    // Campo de texto ligado a um campo de NewOs.
    macro_rules! text {
        ($label:expr, $field:ident) => { text!($label, $field, "text", false) };
        ($label:expr, $field:ident, $ty:expr, $req:expr) => {
            rsx! {
                label { {$label}
                    input { r#type: $ty, required: $req, value: os.read().$field.clone(),
                        oninput: move |e| os.write().$field = e.value() }
                }
            }
        };
    }

    rsx! {
        main { class: "page narrow",
            header { class: "page-head",
                h1 { "Nova OS" }
                Link { to: Route::OsList {}, "Voltar" }
            }
            form { class: "card form", onsubmit: submit,
                fieldset {
                    legend { "Cliente" }
                    {text!("Nome *", client_name, "text", true)}
                    {text!("Telefone / WhatsApp", client_phone, "tel", false)}
                }
                fieldset {
                    legend { "Aparelho" }
                    {text!("Modelo *", device_model, "text", true)}
                    div { class: "row",
                        {text!("IMEI / Série", device_imei)}
                        {text!("Cor", device_color)}
                    }
                    label { "Defeito relatado *"
                        textarea { required: true, rows: 3, value: "{os.read().defect_reported}",
                            oninput: move |e| os.write().defect_reported = e.value() }
                    }
                    {text!("Acessórios deixados", accessories)}
                }
                fieldset {
                    legend { "Peças e serviços" }
                    for (i, it) in os.read().items.iter().enumerate() {
                        div { key: "{i}", class: "item-row",
                            span { "{it.quantity}× {it.name}" }
                            span { "{brl(it.unit_price * it.quantity as f64)}" }
                            button { r#type: "button", class: "link", aria_label: "Remover {it.name}",
                                onclick: move |_| { os.write().items.remove(i); }, "Remover" }
                        }
                    }
                    div { class: "row item-add",
                        label { "Item"
                            input { value: "{item.read().name}", oninput: move |e| item.write().name = e.value() }
                        }
                        label { "Qtd"
                            input { r#type: "number", min: 1, value: "{item.read().quantity}",
                                oninput: move |e| item.write().quantity = e.value().parse().unwrap_or(1) }
                        }
                        label { "Preço"
                            input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal",
                                value: "{item.read().unit_price}",
                                oninput: move |e| item.write().unit_price = parse_money(&e.value()) }
                        }
                        button { r#type: "button", onclick: add_item, "Adicionar" }
                    }
                    if os.read().items.is_empty() {
                        label { "Valor do serviço"
                            input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal",
                                value: "{os.read().manual_price}",
                                oninput: move |e| os.write().manual_price = parse_money(&e.value()) }
                        }
                    }
                    p { class: "total", "Total: {brl(os.read().total_price())}" }
                }
                if let Some(msg) = error() {
                    p { class: "error", role: "alert", "{msg}" }
                }
                button { r#type: "submit", disabled: busy(), if busy() { "Salvando…" } else { "Criar OS" } }
            }
        }
    }
}

#[component]
pub fn OsDetail(id: String) -> Element {
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let mut detail = use_resource({
        let id = id.clone();
        move || api::get_service_order(id.clone())
    });

    let set_status = use_callback(move |to: String| {
        let id = id.clone();
        spawn(async move {
            busy.set(true);
            error.set(None);
            match api::change_status(id, to).await {
                Ok(()) => detail.restart(),
                Err(err) => error.set(Some(err.to_string())),
            }
            busy.set(false);
        });
    });

    rsx! {
        main { class: "page narrow",
            header { class: "page-head",
                Link { to: Route::OsList {}, "← Ordens de serviço" }
            }
            match &*detail.read() {
                None => rsx! { p { "Carregando…" } },
                Some(Err(err)) => rsx! { p { class: "error", role: "alert", "{err}" } },
                Some(Ok(os)) => {
                    let current = os.status.clone();
                    rsx! {
                        section { class: "card",
                            div { class: "os-head",
                                h1 { "OS #{os.os_number.unwrap_or_default()}" }
                                span { class: "badge", "{os.status}" }
                            }
                            p { class: "muted", "Aberta em {date_br(&os.created_at)}" }
                            dl { class: "facts",
                                dt { "Cliente" } dd { "{os.client_name}" }
                                if let Some(p) = &os.client_phone { dt { "Telefone" } dd { "{p}" } }
                                dt { "Aparelho" } dd { "{os.device_model}" }
                                if let Some(v) = &os.device_color { dt { "Cor" } dd { "{v}" } }
                                if let Some(v) = &os.device_imei { dt { "IMEI / Série" } dd { "{v}" } }
                                if let Some(v) = &os.defect_reported { dt { "Defeito" } dd { "{v}" } }
                                if let Some(v) = &os.technical_report { dt { "Laudo" } dd { "{v}" } }
                                if let Some(v) = &os.accessories { dt { "Acessórios" } dd { "{v}" } }
                            }
                        }
                        section { class: "card",
                            h2 { "Peças e serviços" }
                            if os.items.is_empty() { p { class: "muted", "Sem itens." } }
                            for (i, it) in os.items.iter().enumerate() {
                                div { key: "{i}", class: "item-row",
                                    span { "{it.quantity}× {it.name}" }
                                    span { "{brl(it.unit_price * it.quantity as f64)}" }
                                }
                            }
                            p { class: "total", "Total: {brl(os.total_price)}" }
                        }
                        section { class: "card",
                            h2 { "Mudar status" }
                            div { class: "chips",
                                for s in STATUSES.into_iter().filter(|s| !PAYMENT_STATUSES.contains(s)) {
                                    button {
                                        class: if s == current { "chip active" } else { "chip" },
                                        disabled: busy() || s == current,
                                        onclick: move |_| set_status(s.to_string()),
                                        "{s}"
                                    }
                                }
                            }
                            if let Some(msg) = error() {
                                p { class: "error", role: "alert", "{msg}" }
                            }
                        }
                        if !PAYMENT_STATUSES.contains(&current.as_str()) {
                            Delivery { id: os.id.clone(), on_done: move |_| detail.restart() }
                        }
                        section { class: "card",
                            h2 { "Histórico" }
                            ol { class: "timeline",
                                for (i, h) in os.history.iter().enumerate() {
                                    li { key: "{i}",
                                        strong { "{h.status}" }
                                        span { class: "muted", " · {date_br(&h.created_at)}" }
                                        if let Some(d) = &h.description { p { "{d}" } }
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

/// Aceita "12,50" e "12.50".
fn parse_money(s: &str) -> f64 {
    s.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0)
}

/// Entrega da OS: cashback, formas de pagamento (com taxa da maquininha) ou fiado.
#[component]
fn Delivery(id: String, on_done: EventHandler<()>) -> Element {
    let info = use_resource({
        let id = id.clone();
        move || api::delivery_info(id.clone())
    });
    let mut use_cashback = use_signal(|| false);
    let mut lines = use_signal(Vec::<PaymentLine>::new);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let to_pay = use_memo(move || match &*info.read() {
        Some(Ok(i)) => {
            let applied = if use_cashback() { i.cashback_balance.min(i.total) } else { 0.0 };
            round2((i.total - applied).max(0.0))
        }
        _ => 0.0,
    });
    // Valor a receber mudou: recomeça com uma forma só (igual ao TS)
    use_effect(move || lines.set(vec![PaymentLine::new("pix", to_pay())]));

    let deliver = use_callback(move |unpaid: bool| {
        let id = id.clone();
        spawn(async move {
            busy.set(true);
            error.set(None);
            match api::deliver_os(id, use_cashback(), unpaid, lines()).await {
                Ok(()) => on_done.call(()),
                Err(err) => error.set(Some(err.to_string())),
            }
            busy.set(false);
        });
    });

    let guard = info.read();
    let i = match &*guard {
        None => return rsx! { section { class: "card", p { "Carregando entrega…" } } },
        Some(Err(err)) => return rsx! { section { class: "card", p { class: "error", "{err}" } } },
        Some(Ok(i)) => i.clone(),
    };
    drop(guard);
    let fees = i.fees.clone();
    let left = remaining(to_pay(), &lines.read());
    let complete = to_pay() <= 0.0 || is_complete(to_pay(), &lines.read());

    rsx! {
        section { class: "card delivery",
            h2 { "Entregar" }
            if !i.cash_open {
                p { class: "error", role: "alert",
                    "Caixa fechado. "
                    Link { to: Route::Cash {}, "Abra o caixa" }
                    " para entregar a OS."
                }
            } else {
                if i.cashback_balance > 0.0 {
                    label { class: "check",
                        input { r#type: "checkbox", checked: use_cashback(), onchange: move |e| use_cashback.set(e.checked()) }
                        "Usar cashback do cliente ({brl(i.cashback_balance.min(i.total))})"
                    }
                }
                p { "A receber: " strong { "{brl(to_pay())}" } }
                if to_pay() > 0.0 {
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
                if let Some(msg) = error() { p { class: "error", role: "alert", "{msg}" } }
                div { class: "actions",
                    button { disabled: busy() || !complete, onclick: move |_| deliver(false),
                        if busy() { "Salvando…" } else { "Confirmar entrega" } }
                    button { class: "secondary", disabled: busy(), onclick: move |_| deliver(true), "Entregar sem pagamento" }
                }
            }
        }
    }
}
