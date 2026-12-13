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
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);

    let submit = move |e: FormEvent| async move {
        e.prevent_default();
        if let Err(msg) = os.read().validate() {
            error.set(Some(msg));
            return;
        }
        busy.set(true);
        match api::create_service_order(os()).await {
            Ok(id) => {
                nav.replace(Route::OsDetail { id });
            }
            Err(err) => error.set(Some(err.to_string())),
        }
        busy.set(false);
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
                    ItemsEditor { items: os.read().items.clone(), on_change: move |items| os.write().items = items }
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

/// Lista de peças/serviços com remoção, situação de compra e linha para adicionar.
#[component]
fn ItemsEditor(items: Vec<OsItem>, on_change: EventHandler<Vec<OsItem>>) -> Element {
    let mut draft = use_signal(|| OsItem { quantity: 1, ..Default::default() });
    let list = items.clone();
    let add = move |_| {
        let it = draft();
        if it.name.trim().is_empty() || it.quantity < 1 {
            return;
        }
        let mut next = list.clone();
        next.push(it);
        on_change.call(next);
        draft.set(OsItem { quantity: 1, ..Default::default() });
    };

    rsx! {
        for (i, it) in items.iter().enumerate() {
            div { key: "{i}", class: "item-row",
                span { "{it.quantity}× {it.name}" }
                if it.on_order == Some(true) || it.procurement_status.is_some() {
                    select { aria_label: "Situação da compra de {it.name}",
                        value: it.procurement_status.clone().unwrap_or_else(|| PROCUREMENT[0].into()),
                        onchange: {
                            let items = items.clone();
                            move |e: FormEvent| {
                                let mut next = items.clone();
                                next[i].procurement_status = Some(e.value());
                                on_change.call(next);
                            }
                        },
                        for p in PROCUREMENT { option { value: p, "{p}" } }
                    }
                }
                span { "{brl(it.unit_price * it.quantity as f64)}" }
                button { r#type: "button", class: "link", aria_label: "Remover {it.name}",
                    onclick: {
                        let items = items.clone();
                        move |_| {
                            let mut next = items.clone();
                            next.remove(i);
                            on_change.call(next);
                        }
                    },
                    "Remover"
                }
            }
        }
        div { class: "row item-add",
            label { "Item"
                input { value: "{draft.read().name}", oninput: move |e| draft.write().name = e.value() }
            }
            label { "Qtd"
                input { r#type: "number", min: 1, value: "{draft.read().quantity}",
                    oninput: move |e| draft.write().quantity = e.value().parse().unwrap_or(1) }
            }
            label { "Preço"
                input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal",
                    value: "{draft.read().unit_price}",
                    oninput: move |e| draft.write().unit_price = parse_money(&e.value()) }
            }
            button { r#type: "button", onclick: add, "Adicionar" }
        }
    }
}

/// Grade 3x3 do padrão de desbloqueio: toque nos pontos na ordem ("0,4,8").
#[component]
fn PatternGrid(value: String, on_change: EventHandler<String>) -> Element {
    let points: Vec<u8> = value.split(',').filter_map(|p| p.parse().ok()).collect();
    rsx! {
        div { class: "pattern",
            div { class: "pattern-grid", role: "group", aria_label: "Padrão de desbloqueio",
                for n in 0u8..9 {
                    {
                        let order = points.iter().position(|p| *p == n);
                        let points = points.clone();
                        rsx! {
                            button { r#type: "button", class: if order.is_some() { "dot on" } else { "dot" },
                                aria_label: "Ponto {n + 1}", aria_pressed: order.is_some(),
                                onclick: move |_| {
                                    if !points.contains(&n) {
                                        let mut p = points.clone();
                                        p.push(n);
                                        on_change.call(p.iter().map(u8::to_string).collect::<Vec<_>>().join(","));
                                    }
                                },
                                if let Some(o) = order { "{o + 1}" }
                            }
                        }
                    }
                }
            }
            button { r#type: "button", class: "link", onclick: move |_| on_change.call(String::new()), "Limpar padrão" }
        }
    }
}

fn unlock_text(f: &OsFields) -> String {
    match (f.unlock_type.as_deref(), f.unlock_pattern.as_deref()) {
        (Some("pin"), Some(p)) => format!("PIN {p}"),
        (Some("pattern"), Some(p)) => {
            let pts: Vec<String> = p.split(',').filter_map(|x| x.parse::<u8>().ok()).map(|x| (x + 1).to_string()).collect();
            format!("Padrão {}", pts.join("-"))
        }
        (Some("pin" | "pattern"), None) => "Possui senha".into(),
        _ => "Sem senha".into(),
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
                    let f = &os.fields;
                    let checked: Vec<&str> = CHECKLIST.iter()
                        .filter(|(k, _)| f.checklist.as_ref().and_then(|c| c.get(*k).copied().flatten()).unwrap_or(false))
                        .map(|(_, l)| *l).collect();
                    rsx! {
                        section { class: "card",
                            div { class: "os-head",
                                h1 { "OS #{os.os_number.unwrap_or_default()}" }
                                span { class: "badge", "{os.status}" }
                            }
                            p { class: "muted",
                                "Aberta em {date_br(&os.created_at)} · "
                                Link { to: Route::OsEdit { id: os.id.clone() }, "Editar" }
                            }
                            dl { class: "facts",
                                dt { "Cliente" } dd { "{f.client_name}" }
                                if let Some(v) = &f.client_phone { dt { "Telefone" } dd { "{v}" } }
                                if let Some(v) = &f.client_document { dt { "CPF/RG" } dd { "{v}" } }
                                if let Some(v) = &f.client_address { dt { "Endereço" } dd { "{v}" } }
                                dt { "Aparelho" } dd { "{f.device_model}" }
                                if let Some(v) = &f.device_color { dt { "Cor" } dd { "{v}" } }
                                if let Some(v) = &f.device_imei { dt { "IMEI" } dd { "{v}" } }
                                if let Some(v) = &f.serial_number { dt { "Nº de série" } dd { "{v}" } }
                                dt { "Senha" } dd { "{unlock_text(f)}" }
                                if let Some(v) = &f.accessories { dt { "Acessórios" } dd { "{v}" } }
                                if !checked.is_empty() { dt { "Checklist OK" } dd { "{checked.join(\", \")}" } }
                                if let Some(v) = &f.defect_reported { dt { "Defeito" } dd { "{v}" } }
                                if let Some(v) = &f.technical_report { dt { "Laudo" } dd { "{v}" } }
                                if let Some(v) = &f.technician { dt { "Técnico" } dd { "{v}" } }
                                if let Some(v) = &f.estimated_time { dt { "Prazo" } dd { "{v}" } }
                                if let Some(v) = &f.warranty { dt { "Garantia" } dd { "{v}" } }
                                if let Some(v) = &f.public_notes { dt { "Observações" } dd { "{v}" } }
                            }
                            if let Some(photos) = f.photos.as_ref().filter(|p| !p.is_empty()) {
                                div { class: "photos",
                                    for url in photos.iter() {
                                        a { key: "{url}", href: "{url}", target: "_blank", rel: "noopener noreferrer",
                                            img { src: "{url}", alt: "Foto do aparelho", loading: "lazy" }
                                        }
                                    }
                                }
                            }
                        }
                        section { class: "card",
                            h2 { "Peças e serviços" }
                            if f.items.is_empty() { p { class: "muted", "Sem itens." } }
                            for (i, it) in f.items.iter().enumerate() {
                                div { key: "{i}", class: "item-row",
                                    span { "{it.quantity}× {it.name}" }
                                    if let Some(p) = &it.procurement_status { span { class: "badge", "{p}" } }
                                    span { "{brl(it.unit_price * it.quantity as f64)}" }
                                }
                            }
                            p { class: "total", "Total: {brl(f.total_price)}" }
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

/// Edição completa da OS.
#[component]
pub fn OsEdit(id: String) -> Element {
    let detail = use_resource({
        let id = id.clone();
        move || api::get_service_order(id.clone())
    });
    rsx! {
        main { class: "page narrow",
            header { class: "page-head",
                h1 { "Editar OS" }
                Link { to: Route::OsDetail { id: id.clone() }, "Cancelar" }
            }
            match &*detail.read() {
                None => rsx! { p { "Carregando…" } },
                Some(Err(err)) => rsx! { p { class: "error", role: "alert", "{err}" } },
                Some(Ok(os)) => rsx! { EditForm { os: os.clone() } },
            }
        }
    }
}

#[component]
fn EditForm(os: crate::models::OsDetail) -> Element {
    let nav = navigator();
    let original = os.fields.clone();
    let mut f = use_signal(|| os.fields.clone());
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let id = os.id.clone();

    let submit = move |e: FormEvent| {
        let id = id.clone();
        async move {
            e.prevent_default();
            if let Err(msg) = f.read().validate() {
                error.set(Some(msg));
                return;
            }
            busy.set(true);
            match api::update_service_order(id.clone(), f()).await {
                Ok(()) => {
                    nav.replace(Route::OsDetail { id });
                }
                Err(err) => error.set(Some(err.to_string())),
            }
            busy.set(false);
        }
    };

    // Campo de texto opcional (Option<String>) de OsFields.
    macro_rules! t {
        ($label:expr, $field:ident) => { t!($label, $field, "text") };
        ($label:expr, $field:ident, $ty:expr) => {
            rsx! {
                label { {$label}
                    input { r#type: $ty, value: f.read().$field.clone().unwrap_or_default(),
                        oninput: move |e| f.write().$field = Some(e.value()) }
                }
            }
        };
    }
    macro_rules! area {
        ($label:expr, $field:ident) => {
            rsx! {
                label { {$label}
                    textarea { rows: 3, value: f.read().$field.clone().unwrap_or_default(),
                        oninput: move |e| f.write().$field = Some(e.value()) }
                }
            }
        };
    }

    let unlock = f.read().unlock_type.clone().unwrap_or_else(|| "none".into());
    let total = f.read().computed_total();
    let requote = os.approved_by_client == Some(true)
        && (f.read().items != original.items || (total - original.total_price).abs() >= 0.005);

    rsx! {
        form { class: "card form", onsubmit: submit,
            fieldset {
                legend { "Cliente" }
                label { "Nome *"
                    input { required: true, value: f.read().client_name.clone(), oninput: move |e| f.write().client_name = e.value() }
                }
                div { class: "row",
                    {t!("Telefone / WhatsApp", client_phone, "tel")}
                    {t!("CPF / RG", client_document)}
                }
                {t!("Endereço", client_address)}
            }
            fieldset {
                legend { "Aparelho" }
                label { "Modelo *"
                    input { required: true, value: f.read().device_model.clone(), oninput: move |e| f.write().device_model = e.value() }
                }
                div { class: "row",
                    {t!("IMEI", device_imei)}
                    {t!("Nº de série", serial_number)}
                    {t!("Cor", device_color)}
                }
                {t!("Acessórios deixados", accessories)}
            }
            fieldset {
                legend { "Senha do aparelho" }
                div { class: "chips", role: "radiogroup",
                    for (k, label) in [("none", "Sem senha"), ("pin", "PIN / senha"), ("pattern", "Padrão")] {
                        button { r#type: "button", role: "radio", aria_checked: unlock == k,
                            class: if unlock == k { "chip active" } else { "chip" },
                            onclick: move |_| {
                                let mut w = f.write();
                                if w.unlock_type.as_deref() != Some(k) {
                                    w.unlock_type = Some(k.into());
                                    w.unlock_pattern = None;
                                }
                            },
                            "{label}"
                        }
                    }
                }
                if unlock == "pin" { {t!("Senha", unlock_pattern)} }
                if unlock == "pattern" {
                    PatternGrid { value: f.read().unlock_pattern.clone().unwrap_or_default(),
                        on_change: move |p: String| f.write().unlock_pattern = Some(p) }
                }
            }
            fieldset {
                legend { "Checklist de entrada" }
                div { class: "checklist",
                    for (k, label) in CHECKLIST {
                        label { class: "check",
                            input { r#type: "checkbox",
                                checked: f.read().checklist.as_ref().and_then(|c| c.get(k).copied().flatten()).unwrap_or(false),
                                onchange: move |e| { f.write().checklist.get_or_insert_default().insert(k.into(), Some(e.checked())); } }
                            "{label}"
                        }
                    }
                }
            }
            fieldset {
                legend { "Diagnóstico" }
                {area!("Defeito relatado", defect_reported)}
                {area!("Laudo técnico", technical_report)}
            }
            fieldset {
                legend { "Peças e serviços" }
                ItemsEditor { items: f.read().items.clone(), on_change: move |items| f.write().items = items }
                if f.read().items.is_empty() {
                    label { "Valor do serviço"
                        input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal",
                            value: "{f.read().total_price}",
                            oninput: move |e| f.write().total_price = parse_money(&e.value()) }
                    }
                }
                p { class: "total", "Total: {brl(total)}" }
                if requote {
                    p { class: "error", role: "status",
                        "Esta OS já foi aprovada pelo cliente: ao salvar, ela volta para Orçado e precisa de nova aprovação." }
                }
            }
            fieldset {
                legend { "Detalhes" }
                div { class: "row",
                    {t!("Técnico", technician)}
                    {t!("Prazo estimado", estimated_time)}
                    {t!("Garantia", warranty)}
                }
                {area!("Observações para o cliente", public_notes)}
            }
            if let Some(photos) = f.read().photos.clone().filter(|p| !p.is_empty()) {
                fieldset {
                    legend { "Fotos" }
                    div { class: "photos",
                        for url in photos {
                            div { key: "{url}", class: "photo",
                                img { src: "{url}", alt: "Foto do aparelho", loading: "lazy" }
                                button { r#type: "button", class: "link",
                                    onclick: {
                                        let url = url.clone();
                                        move |_| { if let Some(p) = f.write().photos.as_mut() { p.retain(|u| *u != url); } }
                                    },
                                    "Remover"
                                }
                            }
                        }
                    }
                }
            }
            if let Some(msg) = error() {
                p { class: "error", role: "alert", "{msg}" }
            }
            button { r#type: "submit", disabled: busy(), if busy() { "Salvando…" } else { "Salvar alterações" } }
        }
    }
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

/// Aceita "12,50" e "12.50".
fn parse_money(s: &str) -> f64 {
    s.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0)
}
