//! Inteligência artificial (Google Gemini): abrir OS a partir de texto/fala, assistente
//! técnico, análise de estoque e textos para o cliente. Só para usuários logados, para
//! ninguém de fora gastar a chave. Sem GEMINI_API_KEY, as telas avisam e nada quebra.
use crate::models::NewOs;
#[cfg(feature = "server")]
use crate::models::{OsItem, brl};
use crate::ui::*;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

const MODELS: [&str; 2] = ["gemini-2.5-flash", "gemini-2.0-flash"];
const MAX_INPUT: usize = 4000;

/// Primeiro objeto JSON dentro da resposta (o modelo às vezes embrulha em texto).
pub fn extract_json(raw: &str) -> Option<serde_json::Value> {
    serde_json::from_str(raw.trim()).ok().or_else(|| {
        let (a, b) = (raw.find('{')?, raw.rfind('}')?);
        serde_json::from_str(raw.get(a..=b)?).ok()
    })
}

#[cfg(feature = "server")]
async fn gemini(prompt: &str, system: &str, json_out: bool, temperature: f64) -> Result<String, ServerFnError> {
    use crate::api::sb::{HTTP, fail};
    // Exige login: a chave é da plataforma
    crate::api::session::access_token().await?;
    // A chave paga é da plataforma: visitantes da demonstração não gastam
    if crate::api::session::is_demo() {
        return Err(fail(crate::demo::BLOCKED));
    }
    let key = std::env::var("GEMINI_API_KEY").ok().filter(|k| !k.is_empty()).ok_or_else(|| fail("IA não configurada no servidor (GEMINI_API_KEY)."))?;
    let mut body = serde_json::json!({
        "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
        "generationConfig": { "temperature": temperature },
    });
    if !system.is_empty() {
        body["systemInstruction"] = serde_json::json!({ "parts": [{ "text": system }] });
    }
    if json_out {
        body["generationConfig"]["responseMimeType"] = "application/json".into();
    }
    for model in MODELS {
        for attempt in 0..2u64 {
            let res = HTTP
                .post(format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"))
                .header("x-goog-api-key", &key)
                .json(&body)
                .send()
                .await;
            let Ok(res) = res else { continue };
            let status = res.status().as_u16();
            if res.status().is_success() {
                let v: serde_json::Value = res.json().await.map_err(|_| fail("Resposta inválida da IA."))?;
                let text: String = v["candidates"][0]["content"]["parts"].as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect();
                return Ok(text);
            }
            // Sobrecarga: espera e tenta de novo; outro erro: tenta o próximo modelo
            if status == 429 || status == 503 {
                tokio::time::sleep(std::time::Duration::from_millis(600 * (attempt + 1))).await;
            } else {
                break;
            }
        }
    }
    Err(fail("A IA está indisponível agora. Tente de novo em instantes."))
}

/// Texto ou fala do técnico -> campos da nova OS.
#[server]
pub async fn parse_os_text(text: String) -> Result<NewOs, ServerFnError> {
    use crate::api::sb::fail;
    if text.trim().is_empty() || text.len() > MAX_INPUT {
        return Err(fail("Descreva a OS em até 4000 caracteres."));
    }
    let prompt = format!(r#"O técnico de uma assistência técnica de celulares ditou ou digitou as informações abaixo para abrir uma Ordem de Serviço:

"""
{text}
"""

Extraia os dados e retorne SOMENTE um JSON com este formato (strings vazias quando não houver):
{{"client_name": "", "client_phone": "", "device_model": "", "device_color": "", "device_imei": "",
  "defect_reported": "descrição clara e profissional do defeito", "accessories": "",
  "items": [{{"name": "serviço ou peça", "price": 0.0, "quantity": 1}}]}}"#);
    let raw = gemini(&prompt, "Você é especialista em assistência técnica de smartphones. Responda SEMPRE em JSON válido.", true, 0.2).await?;
    let v = extract_json(&raw).ok_or_else(|| fail("A IA não entendeu. Tente descrever de outro jeito."))?;
    let s = |k: &str| v[k].as_str().unwrap_or_default().trim().chars().take(300).collect::<String>();
    let items = v["items"].as_array().into_iter().flatten().filter_map(|i| {
        let name = i["name"].as_str()?.trim().chars().take(200).collect::<String>();
        let price = i["price"].as_f64().filter(|p| p.is_finite() && *p >= 0.0 && *p < 1_000_000.0).unwrap_or(0.0);
        let quantity = i["quantity"].as_i64().filter(|q| (1..=999).contains(q)).unwrap_or(1) as i32;
        (!name.is_empty()).then(|| OsItem { name, quantity, unit_price: price, ..Default::default() })
    }).take(30).collect();
    Ok(NewOs {
        client_name: s("client_name"),
        client_phone: s("client_phone"),
        device_model: s("device_model"),
        device_color: s("device_color"),
        device_imei: s("device_imei"),
        defect_reported: s("defect_reported"),
        accessories: s("accessories"),
        items,
        ..Default::default()
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatMsg {
    pub from_user: bool,
    pub text: String,
}

#[server]
pub async fn chat(messages: Vec<ChatMsg>) -> Result<String, ServerFnError> {
    use crate::api::sb::fail;
    let recent: Vec<&ChatMsg> = messages.iter().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect();
    if recent.is_empty() || recent.iter().map(|m| m.text.len()).sum::<usize>() > MAX_INPUT * 3 {
        return Err(fail("Mensagem muito longa."));
    }
    let history: String = recent.iter().map(|m| format!("{}: {}\n", if m.from_user { "Técnico" } else { "Assistente" }, m.text)).collect();
    gemini(
        &format!("Histórico da conversa:\n{history}\nResponda como Assistente:"),
        "Você é o Assistente do FixioOS, especialista em reparo de celulares (placas, telas, baterias, microssoldagem) e em gestão de assistências técnicas. Responda em português do Brasil, de forma objetiva e técnica.",
        false,
        0.5,
    )
    .await
}

/// Análise do estoque: lê os produtos do banco (não confia em dados vindos do navegador).
#[server]
pub async fn inventory_advice(question: String) -> Result<String, ServerFnError> {
    use crate::api::sb::fail;
    if question.len() > 1000 {
        return Err(fail("Pergunta muito longa."));
    }
    let products = crate::inventory::list_products().await?;
    let low: Vec<String> = products.iter().filter(|p| p.low()).take(80).map(|p| {
        format!("- {} (estoque {}, mínimo {}, custo {}, venda {})", p.name, p.stock_quantity.unwrap_or(0), p.min_stock.unwrap_or(0),
            brl(p.price_cost.unwrap_or(0.0)), brl(p.price_sell.unwrap_or(0.0)))
    }).collect();
    let prompt = format!(
        "Estoque de uma assistência técnica: {} itens cadastrados, {} com estoque baixo:\n{}\n\n{}\n\nResponda em texto simples, com tópicos curtos: o que repor primeiro e por quê, e 3 recomendações práticas.",
        products.len(), low.len(), low.join("\n"),
        if question.trim().is_empty() { "Faça uma análise geral de reposição." } else { question.trim() },
    );
    gemini(&prompt, "Você é consultor de compras e estoque para assistências técnicas de celulares.", false, 0.3).await
}

/// Texto pronto para uma OS: mensagem de WhatsApp, proposta de orçamento ou laudo.
#[server]
pub async fn os_text(id: String, kind: String, note: String) -> Result<String, ServerFnError> {
    use crate::api::sb::fail;
    let goal = match kind.as_str() {
        "whatsapp" => "uma mensagem cordial para WhatsApp avisando o cliente sobre a OS, com o aparelho, o serviço, o valor e a garantia",
        "quote" => "uma proposta formal de orçamento com os serviços, peças, formas de pagamento (Pix e cartão) e garantia",
        "report" => "um laudo técnico claro explicando o diagnóstico, o serviço feito e os testes realizados",
        _ => return Err(fail("Tipo inválido.")),
    };
    if note.len() > 1000 {
        return Err(fail("Instrução muito longa."));
    }
    let os = crate::api::get_service_order(id).await?;
    let f = &os.fields;
    let items: Vec<String> = f.items.iter().map(|i| format!("{}x {} ({})", i.quantity, i.name, brl(i.unit_price))).collect();
    // Só o necessário: sem senha do aparelho nem documento do cliente
    let data = format!(
        "OS #{}\nCliente: {}\nAparelho: {}\nDefeito: {}\nLaudo: {}\nItens: {}\nTotal: {}\nGarantia: {}\nPrazo: {}",
        os.os_number.unwrap_or_default(), f.client_name.split_whitespace().next().unwrap_or_default(), f.device_model,
        s(&f.defect_reported), s(&f.technical_report), items.join("; "), brl(f.total_price), s(&f.warranty), s(&f.estimated_time),
    );
    gemini(
        &format!("Escreva {goal}.\n\nDados:\n{data}\n{}\nResponda só com o texto pronto para copiar.", if note.trim().is_empty() { String::new() } else { format!("Instrução do técnico: {}", note.trim()) }),
        "Você escreve textos profissionais para assistências técnicas de celulares, em português do Brasil.",
        false,
        0.4,
    )
    .await
}

const DICTATE_JS: &str = r#"
const R = window.SpeechRecognition || window.webkitSpeechRecognition;
if (!R) return { error: 'Este navegador não reconhece fala. Digite o texto.' };
const r = new R(); r.lang = 'pt-BR'; r.interimResults = false; r.maxAlternatives = 1;
return await new Promise((ok) => {
  r.onresult = (e) => ok({ text: Array.from(e.results).map(x => x[0].transcript).join(' ') });
  r.onerror = (e) => ok({ error: 'Não foi possível ouvir: ' + e.error });
  r.onend = () => ok({ text: '' });
  r.start();
});
"#;

/// Caixa "Preencher com IA" da nova OS.
#[component]
pub fn AiFill(on_fill: EventHandler<NewOs>) -> Element {
    let mut text = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let dictate = move |_| async move {
        let v = document::eval(DICTATE_JS).await.unwrap_or_default();
        match (v["text"].as_str(), v["error"].as_str()) {
            (_, Some(e)) => error.set(Some(e.into())),
            (Some(t), _) if !t.is_empty() => { let cur = text(); text.set(format!("{cur} {t}").trim().to_string()); }
            _ => {}
        }
    };
    let fill = move |_| async move {
        busy.set(true);
        error.set(None);
        match parse_os_text(text()).await {
            Ok(os) => on_fill.call(os),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
        busy.set(false);
    };
    rsx! {
        details { class: "card",
            summary { "Preencher com IA (texto ou fala)" }
            Area { label: "Ex.: Maria, 11 98888-7777, iPhone 13 com tela quebrada, troca de tela 650 reais", value: text(), on_input: move |v| text.set(v) }
            div { class: "actions",
                button { r#type: "button", class: "secondary", onclick: dictate, "🎤 Falar" }
                button { r#type: "button", disabled: busy() || text().trim().is_empty(), onclick: fill, if busy() { "Lendo…" } else { "Preencher" } }
            }
            ErrorMsg { error: error() }
        }
    }
}

/// Gerador de textos na tela da OS.
#[component]
pub fn OsTextTool(id: String) -> Element {
    let mut kind = use_signal(|| "whatsapp".to_string());
    let mut note = use_signal(String::new);
    let mut out = use_signal(|| None::<Result<String, String>>);
    let mut busy = use_signal(|| false);
    let run = move |_| {
        let id = id.clone();
        async move {
            busy.set(true);
            out.set(Some(os_text(id, kind(), note()).await.map_err(|e| crate::ui::clean_err(&e))));
            busy.set(false);
        }
    };
    rsx! {
        details { class: "card no-print",
            summary { "Escrever texto com IA" }
            div { class: "row",
                label { "Tipo"
                    select { value: kind(), onchange: move |e| kind.set(e.value()),
                        option { value: "whatsapp", "Mensagem de WhatsApp" }
                        option { value: "quote", "Proposta de orçamento" }
                        option { value: "report", "Laudo técnico" }
                    }
                }
                Field { label: "Instrução (opcional)", value: note(), on_input: move |v| note.set(v) }
            }
            button { disabled: busy(), onclick: run, if busy() { "Escrevendo…" } else { "Gerar" } }
            match out() {
                Some(Ok(t)) => rsx! { label { "Texto" textarea { rows: 8, value: "{t}" } } },
                Some(Err(e)) => rsx! { p { class: "error", role: "alert", "{crate::ui::clean_err(&e)}" } },
                None => rsx! {},
            }
        }
    }
}

#[component]
pub fn Assistant() -> Element {
    let mut msgs = use_signal(Vec::<ChatMsg>::new);
    let mut input = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut advice = use_signal(|| None::<String>);
    let send_msg = move |e: FormEvent| async move {
        e.prevent_default();
        let t = input().trim().to_string();
        if t.is_empty() {
            return;
        }
        msgs.write().push(ChatMsg { from_user: true, text: t });
        input.set(String::new());
        busy.set(true);
        match chat(msgs()).await {
            Ok(r) => msgs.write().push(ChatMsg { from_user: false, text: r }),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
        busy.set(false);
    };
    let analyze = move |_| async move {
        busy.set(true);
        match inventory_advice(String::new()).await {
            Ok(r) => advice.set(Some(r)),
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
        busy.set(false);
    };
    rsx! {
        main { class: "page narrow",
            header { class: "page-head",
                div { h1 { "Assistente IA" } p { class: "muted sub", "Pergunte sobre estoque, OS e vendas da sua assistência." } }
            }
            section { class: "card",
                h2 { "Estoque" }
                button { class: "secondary", disabled: busy(), onclick: analyze, "Analisar o que repor" }
                if let Some(a) = advice() { p { class: "pre", "{a}" } }
            }
            section { class: "card chat",
                h2 { "Pergunte sobre reparos" }
                for (i, m) in msgs.read().iter().enumerate() {
                    p { key: "{i}", class: if m.from_user { "msg me" } else { "msg pre" }, "{m.text}" }
                }
                if busy() { p { class: "muted", "Pensando…" } }
                form { class: "quick-add", onsubmit: send_msg,
                    input { class: "grow", aria_label: "Sua pergunta", placeholder: "Ex.: iPhone 11 não carrega após troca de conector", value: input(), oninput: move |e| input.set(e.value()) }
                    button { r#type: "submit", disabled: busy(), aria_label: "Enviar", span { class: "icon", aria_hidden: "true", "arrow_upward" } }
                }
            }
            ErrorMsg { error: error() }
            p { class: "muted", small { "As respostas da IA podem conter erros: confira antes de usar." } }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn json_embrulhado() {
        assert_eq!(super::extract_json("```json\n{\"a\": 1}\n```").unwrap()["a"], 1);
        assert!(super::extract_json("sem json").is_none());
    }
}
