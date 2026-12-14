//! Telas de ordem de serviço: lista, nova OS e detalhe.
use crate::api;
use crate::models::*;
use crate::pay::*;
use crate::pdv::PaymentLines;
use crate::Route;
use crate::ui::parse_money;
use dioxus::prelude::*;

#[component]
pub fn OsList() -> Element {
    let mut search = use_signal(String::new);
    let mut stage = use_signal(String::new);
    let mut page = use_signal(|| 0usize);
    let orders = use_resource(move || async move { api::list_service_orders(search(), stage(), page()).await });
    let tabs = std::iter::once(("", "Todas")).chain(STAGES.iter().map(|(id, l, _)| (*id, *l)));
    rsx! {
        main { class: "page",
            header { class: "page-head",
                div { h1 { "Ordens de Serviço" } p { class: "muted sub", "Gerencie e acompanhe o status das ordens de serviço da sua assistência." } }
            }
            nav { class: "chips tabs-scroll", role: "tablist", aria_label: "Etapa da OS",
                for (id, label) in tabs {
                    button { key: "{id}", role: "tab", aria_selected: stage() == id, class: if stage() == id { "chip active" } else { "chip" },
                        onclick: move |_| { stage.set(id.to_string()); page.set(0); }, "{label}" }
                }
            }
            div { class: "searchbar",
                span { class: "icon", aria_hidden: "true", "search" }
                input { r#type: "search", placeholder: "Buscar por cliente, modelo ou ID...", aria_label: "Buscar", value: search,
                    oninput: move |e| { search.set(e.value()); page.set(0); } }
            }
            match &*orders.read() {
                None => rsx! { div { class: "os-grid", for i in 0..8 { div { key: "{i}", class: "card skeleton os-tile" } } } },
                Some(Err(err)) => rsx! { p { class: "error", role: "alert", "{crate::ui::clean_err(err)}" } },
                Some(Ok(list)) if list.is_empty() => rsx! {
                    div { class: "empty-state", span { class: "icon", aria_hidden: "true", "build" } p { "Nenhuma OS encontrada." } }
                },
                Some(Ok(list)) => rsx! {
                    ul { class: "os-grid",
                        for os in list.iter() {
                            li { key: "{os.id}",
                                Link { class: "card os-tile", to: Route::OsDetail { id: os.id.clone() },
                                    match os.photos.as_ref().and_then(|p| p.first()).filter(|u| u.starts_with("https://")) {
                                        Some(url) => rsx! { img { class: "os-photo", src: "{url}", alt: "", loading: "lazy" } },
                                        None => rsx! { span { class: "icon os-icon", aria_hidden: "true", "{device_icon(&os.device_model)}" } },
                                    }
                                    span { class: "status-pill {status_class(&os.status)}", "{os.status}" }
                                    strong { class: "clamp", "{os.device_model}" }
                                    span { class: "os-client clamp", "{os.client_name}" }
                                    span { class: "os-price", if os.total_price > 0.0 { "{brl(os.total_price)}" } else { "---" } }
                                    span { class: "os-num", "#{os.os_number.unwrap_or_default()}" }
                                }
                            }
                        }
                    }
                    if page() > 0 || list.len() >= api::PAGE_SIZE {
                        nav { class: "pager",
                            button { class: "secondary", disabled: page() == 0, onclick: move |_| page -= 1, "Anterior" }
                            span { "Página {page() + 1}" }
                            button { class: "secondary", disabled: list.len() < api::PAGE_SIZE, onclick: move |_| page += 1, "Próxima" }
                        }
                    }
                },
            }
            Link { class: "fab", to: Route::OsNew {}, aria_label: "Nova OS", span { class: "icon", aria_hidden: "true", "add" } span { "Nova OS" } }
        }
    }
}

/// Cor do status (mesma regra do app TypeScript).
pub fn status_class(s: &str) -> &'static str {
    match s {
        "Pendente" => "st-neutral",
        "Orçado" => "st-info",
        "Aguardando Peça" => "st-warn",
        "Concluído" => "st-ok",
        "Entregue" => "st-strong",
        _ => "st-accent",
    }
}

/// Só vale guardar rascunho com algo preenchido.
pub fn draft_has_content(o: &NewOs) -> bool {
    [&o.client_name, &o.client_phone, &o.device_model, &o.defect_reported].iter().any(|v| !v.trim().is_empty())
}

#[component]
pub fn OsNew() -> Element {
    let nav = navigator();
    let mut os = use_signal(NewOs::default);
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let mut restored = use_signal(|| false);
    let mut loaded = use_signal(|| false);

    // Rascunho automático no navegador (como o TypeScript): restaura ao abrir e grava a cada mudança.
    use_future(move || async move {
        // Vindo do perfil do cliente: começa com o cliente preenchido, sem aviso de rascunho
        if let Ok(v) = document::eval("const p = sessionStorage.getItem('fx_os_prefill'); sessionStorage.removeItem('fx_os_prefill'); return p;").await {
            if let Some(d) = v.as_str().and_then(|s| serde_json::from_str::<NewOs>(s).ok()) {
                os.set(d);
                loaded.set(true);
                return;
            }
        }
        if let Ok(v) = document::eval("return localStorage.getItem('fx_os_draft');").await {
            if let Some(d) = v.as_str().and_then(|s| serde_json::from_str::<NewOs>(s).ok()).filter(draft_has_content) {
                os.set(d);
                restored.set(true);
            }
        }
        loaded.set(true);
    });
    use_effect(move || {
        let o = os();
        if loaded() && draft_has_content(&o) {
            if let Ok(js) = serde_json::to_string(&serde_json::to_string(&o).unwrap_or_default()) {
                document::eval(&format!("localStorage.setItem('fx_os_draft', {js});"));
            }
        }
    });

    let submit = move |e: FormEvent| async move {
        e.prevent_default();
        if let Err(msg) = os.read().validate() {
            error.set(Some(msg));
            return;
        }
        busy.set(true);
        match api::create_service_order(os()).await {
            Ok(id) => {
                // Impressão automática (Configurações › Impressão): a tela da OS imprime ao abrir
                document::eval("localStorage.removeItem('fx_os_draft'); if (localStorage.getItem('autoPrint') === 'true') sessionStorage.setItem('fx_print_once', '1');");
                nav.replace(Route::OsDetail { id });
            }
            Err(err) => error.set(Some(crate::ui::clean_err(&err))),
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
        main { class: "page new-os",
            header { class: "page-head",
                div { class: "os-title",
                    Link { class: "icon-btn", to: Route::OsList {}, aria_label: "Voltar para a lista", span { class: "icon", "arrow_back" } }
                    h1 { "Nova OS" }
                }
                button { r#type: "submit", form: "fx-new-os", class: "pill-btn", disabled: busy(),
                    span { class: "icon", aria_hidden: "true", "save" } span { if busy() { "Salvando…" } else { "Salvar" } } }
            }
            if restored() {
                div { class: "card draft-banner", role: "status",
                    span { class: "icon tile", aria_hidden: "true", "history" }
                    div { class: "todo-text",
                        p { "Rascunho recuperado automaticamente" }
                        small { class: "muted", "Restauramos as informações que você estava preenchendo antes de sair." }
                    }
                    button { r#type: "button", class: "tonal", onclick: move |_| {
                        document::eval("localStorage.removeItem('fx_os_draft');");
                        os.set(NewOs::default());
                        restored.set(false);
                    }, "Descartar" }
                }
            }
            crate::ai::AiFill { on_fill: move |n: NewOs| os.set(n) }
            div { class: "os-edit",
            form { id: "fx-new-os", class: "card form", onsubmit: submit,
                fieldset {
                    legend { span { class: "icon", aria_hidden: "true", "person" } "Cliente" }
                    {text!("Nome Completo *", client_name, "text", true)}
                    div { class: "row",
                        {text!("Telefone / WhatsApp", client_phone, "tel", false)}
                        {text!("CPF ou RG", client_document)}
                    }
                    {text!("Endereço Completo (Rua, Nº, Bairro, Cidade/UF, CEP)", client_address)}
                }
                fieldset {
                    legend { span { class: "icon", aria_hidden: "true", "smartphone" } "Aparelho" }
                    {text!("Modelo *", device_model, "text", true)}
                    div { class: "row",
                        {text!("IMEI / Serial", device_imei)}
                        {text!("Cor", device_color)}
                    }
                    label { "Defeito Relatado *"
                        textarea { required: true, rows: 3, value: "{os.read().defect_reported}",
                            oninput: move |e| os.write().defect_reported = e.value() }
                    }
                    {text!("Acessórios (Capa, Chip, Cartão SD)", accessories)}
                }
                fieldset {
                    legend { span { class: "icon", aria_hidden: "true", "build" } "Peças e serviços" }
                    ItemsEditor { items: os.read().items.clone(), on_change: move |items| os.write().items = items }
                    if os.read().items_total() == 0.0 {
                        label { "Valor do serviço"
                            input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal",
                                value: "{os.read().manual_price}",
                                oninput: move |e| os.write().manual_price = parse_money(&e.value()) }
                        }
                        crate::calc::PriceCalc { on_apply: move |v| os.write().manual_price = v }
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
}

/// Lista de peças/serviços com remoção, situação de compra e linha para adicionar.
#[component]
fn ItemsEditor(items: Vec<OsItem>, on_change: EventHandler<Vec<OsItem>>) -> Element {
    let mut draft = use_signal(|| OsItem { quantity: 1, ..Default::default() });
    let stock = use_resource(crate::inventory::list_products);
    let costs = use_resource(|| api::can("costs".into()));
    let see_costs = matches!(&*costs.read(), Some(Ok(true)));
    let list = items.clone();
    let add = move |_| {
        let mut it = draft();
        if it.name.trim().is_empty() || it.quantity < 1 {
            return;
        }
        // Item digitado = peça a encomendar (regra do TS): o valor é o custo e vai para Encomendas;
        // o preço do cliente fica no valor do serviço.
        let typed = it.cost.unwrap_or(0.0);
        let found = match &*stock.read() {
            Some(Ok(ps)) => ps.iter().find(|p| p.name.trim().eq_ignore_ascii_case(it.name.trim())).cloned(),
            _ => None,
        };
        let on_order = match found {
            Some(p) => {
                // Produto do estoque: usa o custo cadastrado se nada foi digitado; encomenda só sem saldo
                it.product_id = Some(p.id.clone());
                if typed <= 0.0 { it.cost = p.price_cost; }
                p.stock_quantity.unwrap_or(0) <= 0
            }
            None => true,
        };
        it.on_order = Some(on_order);
        it.procurement_status = on_order.then(|| PROCUREMENT[0].into());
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
                if it.unit_price > 0.0 { span { "{brl(it.unit_price * it.quantity as f64)}" } }
                if see_costs && it.cost.unwrap_or(0.0) > 0.0 { span { class: "muted small", "custo {brl(it.cost.unwrap_or(0.0) * it.quantity as f64)}" } }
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
            label { "Peça"
                input { value: "{draft.read().name}", placeholder: "Ex.: Tela iPhone XR incell", list: "stock-parts", autocomplete: "off",
                    oninput: move |e| draft.write().name = e.value() }
            }
            // Sugestões do estoque (o TS tinha um seletor de peças): escolher um produto liga a peça a ele
            datalist { id: "stock-parts",
                if let Some(Ok(ps)) = &*stock.read() {
                    for pr in ps.iter().filter(|p| p.destination.as_deref() != Some("test")) {
                        option { key: "{pr.id}", value: "{pr.name}", "{pr.stock_quantity.unwrap_or(0)} em estoque" }
                    }
                }
            }
            label { "Qtd"
                input { r#type: "number", min: 1, value: "{draft.read().quantity}",
                    oninput: move |e| draft.write().quantity = e.value().parse().unwrap_or(1) }
            }
            label { "Quanto você paga pela peça"
                input { r#type: "number", min: 0, step: "0.01", inputmode: "decimal", placeholder: "0,00",
                    value: "{draft.read().cost.unwrap_or(0.0)}",
                    oninput: move |e| draft.write().cost = Some(parse_money(&e.value())) }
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
    let nav = navigator();
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let mut info = use_signal(|| None::<String>);
    let mut detail = use_resource({
        let id = id.clone();
        move || api::get_service_order(id.clone())
    });
    use_effect(move || {
        if matches!(&*detail.read(), Some(Ok(_))) {
            document::eval("if (sessionStorage.getItem('fx_print_once')) { sessionStorage.removeItem('fx_print_once'); setTimeout(() => window.print(), 300); }");
        }
    });

    let mut confirm_done = use_signal(|| false);
    let mut sharing = use_signal(|| false);
    let base = use_resource(api::public_url);
    let set_status = use_callback({
        let id = id.clone();
        move |to: String| {
            let id = id.clone();
            spawn(async move {
                busy.set(true);
                error.set(None);
                match api::change_status(id, to).await {
                    Ok(()) => detail.restart(),
                    Err(err) => error.set(Some(crate::ui::clean_err(&err))),
                }
                busy.set(false);
            });
        }
    });
    let confirm = crate::ui::use_confirm();
    let delete = {
        let id = id.clone();
        move |_| {
            let id = id.clone();
            confirm.delete("Excluir OS?", "Essa ação não pode ser desfeita.", move || {
                let id = id.clone();
                spawn(async move {
                    match api::delete_service_order(id).await {
                        Ok(()) => { nav.replace(Route::OsList {}); }
                        Err(err) => error.set(Some(crate::ui::clean_err(&err))),
                    }
                });
            });
        }
    };

    let body = match &*detail.read() {
        None => rsx! { div { class: "card skeleton tall" } },
        Some(Err(err)) => rsx! { p { class: "error", role: "alert", "{crate::ui::clean_err(err)}" } },
        Some(Ok(os)) => {
            let current = os.status.clone();
            let f = &os.fields;
            let done = matches!(current.as_str(), "Concluído");
            let closed = PAYMENT_STATUSES.contains(&current.as_str()) || current == "Reprovado";
            let track = os.public_token.clone();
            let base_url = match &*base.read() { Some(Ok(b)) => b.clone(), _ => String::new() };
            let share_link = track.clone().map(|tk| format!("{base_url}/tracking/{tk}"));
            let first = os.fields.client_name.split_whitespace().next().unwrap_or_default().to_string();
            let phone = os.fields.client_phone.clone().filter(|p| !p.trim().is_empty());
            let wa_href = phone.as_ref().map(|p| format!("https://wa.me/{}?text={}", crate::public::wa_phone(p),
                crate::public::url_encode(&done_message(&first, &os.fields.device_model, os.os_number.unwrap_or_default(), os.fields.total_price,
                    &os.public_token.as_ref().map(|t| format!("{base_url}/tracking/{t}")).unwrap_or_default()))));
            rsx! {
                if let (true, Some(link)) = (sharing(), share_link.clone()) {
                    div { class: "modal-scrim", onclick: move |_| sharing.set(false) }
                    div { class: "card sheet confirm", role: "dialog", aria_modal: "true", aria_label: "Compartilhar Acompanhamento",
                        span { class: "confirm-icon", aria_hidden: "true", span { class: "icon", "share" } }
                        h2 { "Link de Acompanhamento" }
                        p { class: "muted small", "Envie este link para o cliente acompanhar o status da OS, aprovar orçamentos e ver o histórico." }
                        div { class: "share-link",
                            span { "{link}" }
                            button { r#type: "button", class: "icon-btn", title: "Copiar Link", aria_label: "Copiar Link",
                                onclick: {
                                    let link = link.clone();
                                    move |_| {
                                        document::eval(&format!("navigator.clipboard.writeText({})", serde_json::to_string(&link).unwrap_or_default()));
                                        info.set(Some("Link copiado.".into()));
                                    }
                                },
                                span { class: "icon", "content_copy" } }
                        }
                        div { class: "share-actions",
                            button { r#type: "button", autofocus: true,
                                onclick: {
                                    let link = link.clone();
                                    move |_| {
                                        let l = serde_json::to_string(&link).unwrap_or_default();
                                        document::eval(&format!("const l = {l}; if (navigator.share) navigator.share({{ title: 'Acompanhe sua OS', url: l }}).catch(() => {{}}); else navigator.clipboard.writeText(l);"));
                                    }
                                },
                                span { class: "icon", aria_hidden: "true", "share" } " Compartilhar" }
                            button { r#type: "button", class: "secondary", onclick: move |_| sharing.set(false), "Fechar" }
                        }
                    }
                }
                if confirm_done() {
                    div { class: "modal-scrim", onclick: move |_| confirm_done.set(false) }
                    div { class: "card form sheet quote-done", role: "dialog", aria_modal: "true", aria_label: "Reparo concluído",
                        span { class: "done-icon", aria_hidden: "true", span { class: "icon", "build_circle" } }
                        h2 { "Reparo Concluído!" }
                        p { class: "muted small", "Deseja avisar o cliente " strong { "{os.fields.client_name}" } " via WhatsApp que o aparelho já está pronto para retirada?" }
                        if let Some(p) = &phone { span { class: "chip active", "WhatsApp: {p}" } }
                        div { class: "stack",
                            if let Some(href) = wa_href.clone() {
                                a { class: "btn ok-btn", href: "{href}", target: "_blank", rel: "noopener noreferrer",
                                    onclick: move |_| { confirm_done.set(false); set_status("Concluído".to_string()); },
                                    span { class: "icon", aria_hidden: "true", "chat" } " Sim, enviar WhatsApp de Pronto" }
                            }
                            button { r#type: "button", class: "tonal", disabled: busy(), onclick: move |_| { confirm_done.set(false); set_status("Concluído".to_string()); },
                                span { class: "icon", aria_hidden: "true", "check" } " Apenas Concluir (Sem WhatsApp)" }
                            button { r#type: "button", class: "link", onclick: move |_| confirm_done.set(false), "Cancelar" }
                        }
                    }
                }
                header { class: "os-bar",
                    div { class: "os-title",
                        Link { class: "icon-btn", to: Route::OsList {}, aria_label: "Voltar para a lista", span { class: "icon", "arrow_back" } }
                        h1 { "OS #{os.os_number.unwrap_or_default()}" }
                        span { class: "status-pill {status_class(&current)}", "{current}" }
                    }
                    div { class: "os-actions no-print",
                        button { class: "round danger", title: "Excluir OS", aria_label: "Excluir OS", onclick: delete, span { class: "icon", "delete" } }
                        if os.public_token.is_some() {
                            button { class: "round", title: "Compartilhar OS", aria_label: "Compartilhar OS", onclick: move |_| sharing.set(true), span { class: "icon", "share" } }
                        }
                        button { class: "round", title: "Imprimir OS", aria_label: "Imprimir OS", onclick: move |_| { document::eval("window.print()"); }, span { class: "icon", "print" } }
                        if !done && !closed {
                            button { class: "pill-btn success", disabled: busy(), onclick: move |_| confirm_done.set(true), span { class: "icon", "check_circle" } span { "Concluir" } }
                        }
                        if !closed {
                            a { class: "pill-btn success", href: "#entrega", span { class: "icon", "handshake" } span { "Entregar" } }
                        }
                    }
                }
                if let Some(msg) = error() { p { class: "alert err", role: "alert", "{msg}" } }
                if let Some(msg) = info() { p { class: "alert ok", role: "status", "{msg}" } }
                div { class: "os-edit no-print", EditForm { os: os.clone(), on_saved: move |_| detail.restart() } }
                div { class: "os-sections",
                    section { class: "card print-only",
                        h2 { class: "sec", span { class: "icon", aria_hidden: "true", "person" } "Informações do Cliente" }
                        dl { class: "facts",
                            dt { "Cliente" } dd { "{f.client_name}" }
                            if let Some(v) = &f.client_phone { dt { "Telefone" } dd { "{v}" } }
                            if let Some(v) = &f.client_document { dt { "CPF/RG" } dd { "{v}" } }
                            if let Some(v) = &f.client_address { dt { "Endereço" } dd { "{v}" } }
                        }
                    }
                    section { class: "card print-only",
                        h2 { class: "sec", span { class: "icon", aria_hidden: "true", "smartphone" } "Aparelho" }
                        dl { class: "facts",
                            dt { "Aparelho" } dd { "{f.device_model}" }
                            if let Some(v) = &f.device_color { dt { "Cor" } dd { "{v}" } }
                            if let Some(v) = &f.device_imei { dt { "IMEI" } dd { "{v}" } }
                            if let Some(v) = &f.serial_number { dt { "Nº de série" } dd { "{v}" } }
                            if let Some(v) = &f.accessories { dt { "Acessórios" } dd { "{v}" } }
                            if let Some(v) = &f.defect_reported { dt { "Defeito" } dd { "{v}" } }
                            if let Some(v) = &f.technical_report { dt { "Laudo" } dd { "{v}" } }
                        }
                    }
                    section { class: "card print-only",
                        h2 { class: "sec", span { class: "icon", aria_hidden: "true", "inventory_2" } "Peças e Serviços" }
                        if f.items.is_empty() { p { class: "muted", "Sem itens." } }
                        for (i, it) in f.items.iter().enumerate() {
                            div { key: "{i}", class: "item-row",
                                span { "{it.quantity}× {it.name}" }
                                if let Some(p) = &it.procurement_status { span { class: "badge", "{p}" } }
                                span { "{brl(it.unit_price * it.quantity as f64)}" }
                            }
                        }
                    }
                    section { class: "card",
                        h2 { class: "sec", span { class: "icon", aria_hidden: "true", "payments" } "Orçamento & Status" }
                        div { class: "total-box", span { class: "muted", "Total" } strong { "{brl(f.total_price)}" } }
                        dl { class: "facts",
                            if let Some(v) = &f.technician { dt { "Técnico" } dd { "{v}" } }
                            if let Some(v) = &f.estimated_time { dt { "Prazo" } dd { "{v}" } }
                            if let Some(v) = &f.warranty { dt { "Garantia" } dd { "{v}" } }
                            if let Some(v) = &f.public_notes { dt { "Observações" } dd { "{v}" } }
                            dt { "Aberta em" } dd { "{date_br(&os.created_at)}" }
                        }
                        div { class: "chips no-print", role: "group", aria_label: "Mudar status",
                            for s in STATUSES.into_iter().filter(|s| !PAYMENT_STATUSES.contains(s)) {
                                button { class: if s == current { "chip active" } else { "chip" }, aria_pressed: "{s == current}",
                                    disabled: busy() || s == current, onclick: move |_| set_status(s.to_string()), "{s}" }
                            }
                        }
                        crate::ai::OsTextTool { id: os.id.clone() }
                    }
                    section { class: "card print-only",
                        h2 { class: "sec", span { class: "icon", aria_hidden: "true", "checklist" } "Checklist Entrada" }
                        ul { class: "check-grid",
                            for (k, label) in CHECKLIST {
                                {
                                    let ok = f.checklist.as_ref().and_then(|c| c.get(k).copied().flatten()).unwrap_or(false);
                                    rsx! { li { key: "{k}", class: if ok { "on" } else { "" }, span { class: "icon", aria_hidden: "true", if ok { "check_circle" } else { "radio_button_unchecked" } } "{label}" span { class: "visually-hidden", if ok { " (ok)" } else { " (não verificado)" } } } }
                                }
                            }
                        }
                    }
                    section { class: "card",
                        h2 { class: "sec", span { class: "icon", aria_hidden: "true", "photo_camera" } "Fotos do Aparelho" }
                        if let Some(photos) = f.photos.as_ref().filter(|p| !p.is_empty()) {
                            div { class: "photos print-only",
                                for url in photos.iter() {
                                    a { key: "{url}", href: "{url}", target: "_blank", rel: "noopener noreferrer",
                                        img { src: "{url}", alt: "Foto do aparelho", loading: "lazy" }
                                    }
                                }
                            }
                        }
                        div { class: "no-print",
                            crate::photos::PhotoUpload { id: os.id.clone(), token: None, count: f.photos.as_ref().map_or(0, Vec::len), on_done: move |_| detail.restart() }
                            if let Some(tk) = &os.public_token { crate::photos::OsLinks { token: tk.clone() } }
                        }
                    }
                    section { class: "card print-only",
                        h2 { class: "sec", span { class: "icon", aria_hidden: "true", "lock" } "Segurança" }
                        p { "{unlock_text(f)}" }
                    }
                    if !closed {
                        div { id: "entrega", Delivery { id: os.id.clone(), on_done: move |_| detail.restart() } }
                    }
                    section { class: "card",
                        h2 { class: "sec", span { class: "icon", aria_hidden: "true", "history" } "Histórico da OS" }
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
                div { class: "mobile-actions no-print",
                    if !done && !closed {
                        button { class: "pill-btn success", disabled: busy(), onclick: move |_| confirm_done.set(true), span { class: "icon", "check_circle" } span { "Concluir" } }
                    } else if !closed {
                        a { class: "pill-btn success", href: "#entrega", span { class: "icon", "handshake" } span { "Entregar" } }
                    }
                }
            }
        }
    };
    rsx! { main { class: "page os-page", {body} } }
}

/// Edição completa da OS.
#[component]
pub fn OsEdit(id: String) -> Element {
    rsx! { OsDetail { id } }
}

/// Edição completa da OS, dentro da própria tela da OS (como o formulário único do TypeScript).
#[component]
fn EditForm(os: crate::models::OsDetail, on_saved: EventHandler<()>) -> Element {
    let original = os.fields.clone();
    let mut f = use_signal(|| os.fields.clone());
    let mut error = use_signal(|| None::<String>);
    let mut busy = use_signal(|| false);
    let mut removed = use_signal(Vec::<String>::new);
    let mut viewing = use_signal(|| None::<usize>);
    let mut saved = use_signal(|| false);
    let id = os.id.clone();
    // Fotos atuais (podem ter chegado por upload depois que o formulário abriu), menos as removidas aqui.
    let photos: Vec<String> = os.fields.photos.clone().unwrap_or_default().into_iter().filter(|u| !removed.read().contains(u)).collect();
    // Campo apagado ("") conta como vazio (None), senão digitar e apagar deixaria o aviso ligado.
    fn norm(x: &crate::models::OsFields) -> serde_json::Value {
        let mut v = serde_json::to_value(x).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.remove("photos");
            o.values_mut().filter(|x| x.as_str() == Some("")).for_each(|x| *x = serde_json::Value::Null);
        }
        v
    }
    let dirty = norm(&f.read()) != norm(&original) || !removed.read().is_empty();
    // Fechar ou recarregar a aba com alterações não salvas: o navegador pergunta antes
    use_effect(use_reactive!(|dirty| { let _ = document::eval(&format!("window.__fxDirty={dirty}")); }));
    use_drop(|| { let _ = document::eval("window.__fxDirty=false"); });

    let keep = photos.clone();
    let submit = move |e: FormEvent| {
        let id = id.clone();
        let photos = keep.clone();
        async move {
            e.prevent_default();
            if let Err(msg) = f.read().validate() {
                error.set(Some(msg));
                return;
            }
            busy.set(true);
            let mut fields = f();
            fields.photos = Some(photos);
            match api::update_service_order(id.clone(), fields.clone()).await {
                Ok(()) => {
                    f.set(fields);
                    removed.set(vec![]);
                    saved.set(true);
                    error.set(None);
                    on_saved.call(());
                }
                Err(err) => error.set(Some(crate::ui::clean_err(&err))),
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
                legend { span { class: "icon", aria_hidden: "true", "person" } "Cliente" }
                label { "Nome Completo *"
                    input { required: true, value: f.read().client_name.clone(), oninput: move |e| f.write().client_name = e.value() }
                }
                div { class: "row",
                    {t!("Telefone / WhatsApp", client_phone, "tel")}
                    {t!("CPF ou RG", client_document)}
                }
                {t!("Endereço do Cliente (Rua, Nº, Bairro, Cidade/UF, CEP)", client_address)}
            }
            fieldset {
                legend { span { class: "icon", aria_hidden: "true", "smartphone" } "Aparelho" }
                label { "Modelo *"
                    input { required: true, value: f.read().device_model.clone(), oninput: move |e| f.write().device_model = e.value() }
                }
                div { class: "row",
                    {t!("IMEI", device_imei)}
                    {t!("Nº de série", serial_number)}
                    {t!("Cor", device_color)}
                }
                {t!("Acessórios (Capa, Chip, Cartão SD)", accessories)}
            }
            fieldset {
                legend { span { class: "icon", aria_hidden: "true", "lock" } "Senha do aparelho" }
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
                if unlock == "pin" { {t!("Senha PIN", unlock_pattern)} }
                if unlock == "pattern" {
                    PatternGrid { value: f.read().unlock_pattern.clone().unwrap_or_default(),
                        on_change: move |p: String| f.write().unlock_pattern = Some(p) }
                }
            }
            fieldset {
                legend { span { class: "icon", aria_hidden: "true", "checklist" } "Checklist de entrada" }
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
                legend { span { class: "icon", aria_hidden: "true", "build" } "Diagnóstico" }
                {area!("Defeito relatado", defect_reported)}
                {area!("Laudo técnico", technical_report)}
            }
            fieldset {
                legend { span { class: "icon", aria_hidden: "true", "build" } "Peças e serviços" }
                ItemsEditor { items: f.read().items.clone(), on_change: move |items| f.write().items = items }
                if crate::models::items_total(&f.read().items) == 0.0 {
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
                legend { span { class: "icon", aria_hidden: "true", "description" } "Detalhes" }
                div { class: "row",
                    {t!("Técnico", technician)}
                    {t!("Prazo estimado", estimated_time)}
                    {t!("Garantia", warranty)}
                }
                {area!("Observações para o cliente", public_notes)}
            }
            if let Some(k) = viewing() {
                crate::photos::ImageViewer { photos: photos.clone(), start: k, on_close: move |_| viewing.set(None) }
            }
            if !photos.is_empty() {
                fieldset {
                    legend { span { class: "icon", aria_hidden: "true", "photo_camera" } "Fotos" }
                    div { class: "photos",
                        for url in photos.clone() {
                            div { key: "{url}", class: "photo",
                                button { r#type: "button", class: "photo-btn", aria_label: "Ampliar foto",
                                    onclick: { let i = photos.iter().position(|p| *p == url).unwrap_or(0); move |_| viewing.set(Some(i)) },
                                    img { src: "{url}", alt: "Foto do aparelho", loading: "lazy" } }
                                button { r#type: "button", class: "link",
                                    onclick: {
                                        let url = url.clone();
                                        move |_| removed.write().push(url.clone())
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
            div { class: if dirty { "save-bar show" } else { "save-bar" }, role: "status",
                span { class: "muted", if busy() { "Salvando…" } else if dirty { "Alterações não salvas" } else if saved() { "Tudo salvo" } else { "" } }
                button { r#type: "submit", disabled: busy() || !dirty, span { class: "icon", aria_hidden: "true", "save" } " Salvar" }
            }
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
                Err(err) => error.set(Some(crate::ui::clean_err(&err))),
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
                    PaymentLines { to_pay: to_pay(), fees: fees.clone(), lines }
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


#[cfg(test)]
mod draft_tests {
    #[test]
    fn rascunho() {
        let mut o = crate::models::NewOs::default();
        assert!(!super::draft_has_content(&o));
        o.device_model = "  ".into();
        assert!(!super::draft_has_content(&o));
        o.client_phone = "11999990000".into();
        assert!(super::draft_has_content(&o));
    }
}

/// Aviso de "pronto para retirar" (mesmo texto do TS).
pub fn done_message(first: &str, device: &str, number: i64, total: f64, link: &str) -> String {
    format!(
        "Olá, {first}! Passando para avisar que o reparo do seu {device} (OS #{number}) foi concluído com sucesso! 🎉\n\nVocê já pode passar aqui na assistência para retirar seu aparelho.\n\nValor total: R$ {total:.2}\nAcompanhe aqui: {link}"
    )
}

#[cfg(test)]
mod done_tests {
    #[test]
    fn aviso_de_pronto() {
        let m = super::done_message("Ana", "iPhone 11", 42, 350.0, "https://exemplo.test/tracking/x");
        assert!(m.starts_with("Olá, Ana! ") && m.contains("(OS #42)") && m.contains("R$ 350.00") && m.ends_with("/tracking/x"));
    }
}

#[cfg(all(test, feature = "server"))]
mod form_render_tests {
    use super::*;
    use crate::models::{OsDetail, OsFields, OsItem};

    #[component]
    fn Root(os: OsDetail) -> Element {
        rsx! { EditForm { os, on_saved: |_| {} } }
    }

    /// Formulário da OS com dados de exemplo: rótulos do TS, peça a encomendar e valor do serviço.
    #[test]
    fn formulario_da_os_renderiza() {
        let mut f = OsFields { client_name: "Maria Exemplo".into(), device_model: "Moto G".into(), total_price: 250.0, ..Default::default() };
        f.items = vec![OsItem { name: "Tela Moto G".into(), quantity: 1, unit_price: 0.0, cost: Some(90.0), on_order: Some(true),
            procurement_status: Some("Aguardando Compra".into()), ..Default::default() }];
        let os = OsDetail { id: "00000000-0000-0000-0000-000000000001".into(), status: "Aguardando Peça".into(), fields: f, ..Default::default() };
        let mut dom = VirtualDom::new_with_props(Root, RootProps { os });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        for label in ["Nome Completo *", "CPF ou RG", "Endereço do Cliente", "IMEI", "Acessórios (Capa, Chip, Cartão SD)", "Conector Carga", "Quanto você paga pela peça"] {
            assert!(html.contains(label), "falta {label}");
        }
        assert!(html.contains("Maria Exemplo") && html.contains("Tela Moto G"));
        // Peça só com custo: o valor do serviço continua visível e o custo não aparece sem permissão
        assert!(html.contains("Valor do serviço"));
        assert!(!html.contains("custo R$"));
    }
}
