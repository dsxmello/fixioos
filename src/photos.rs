//! Fotos da OS: a imagem é reduzida no navegador (até 1200px, WebP/JPEG) e o servidor
//! confere o tipo pelo conteúdo antes de gravar no Storage do Supabase (bucket PFP).
use crate::Route;
use crate::ui::*;
use dioxus::prelude::*;

pub const MAX_PHOTOS: usize = 3;
// Cabe no limite de corpo do servidor (2 MB) mesmo em base64.
const MAX_BYTES: usize = 1_000_000;

/// Tipo real da imagem pelos primeiros bytes (não confia no nome nem no navegador).
pub fn image_kind(b: &[u8]) -> Option<(&'static str, &'static str)> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("image/jpeg", "jpg"))
    } else if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(("image/png", "png"))
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

/// "data:image/...;base64,XXXX" -> bytes, com limite de tamanho.
pub fn decode_data_url(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let (head, data) = s.split_once(',')?;
    if !head.starts_with("data:image/") || !head.ends_with(";base64") || data.len() > MAX_BYTES * 4 / 3 + 4 {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    (bytes.len() <= MAX_BYTES).then_some(bytes)
}

#[cfg(feature = "server")]
async fn store(folder_owner: &str, token: Option<&str>, bytes: Vec<u8>) -> Result<String, ServerFnError> {
    store_in(folder_owner, "OS", token, bytes).await
}

#[cfg(feature = "server")]
async fn store_in(folder_owner: &str, sub: &str, token: Option<&str>, bytes: Vec<u8>) -> Result<String, ServerFnError> {
    use crate::api::sb::*;
    let (mime, ext) = image_kind(&bytes).ok_or_else(|| fail("Envie uma foto (JPG, PNG ou WebP)."))?;
    let path = format!("{folder_owner}/{sub}/{}.{ext}", uuid::Uuid::new_v4().simple());
    send(req(reqwest::Method::POST, &format!("/storage/v1/object/PFP/{path}"), token)?
        .header("Content-Type", mime)
        .header("Cache-Control", "3600")
        .body(bytes))
    .await?;
    let base = std::env::var("SUPABASE_URL").unwrap_or_default();
    Ok(format!("{}/storage/v1/object/public/PFP/{path}", base.trim_end_matches('/')))
}

/// Loja logada: grava a foto na pasta do próprio login e adiciona à OS.
#[server]
pub async fn add_os_photo(id: String, image: String) -> Result<(), ServerFnError> {
    use crate::api::{db::*, sb::fail, session::jwt_sub};
    check_id(&id)?;
    let bytes = decode_data_url(&image).ok_or_else(|| fail("Foto muito grande ou inválida."))?;
    let db = Db::new().await?;
    #[derive(serde::Deserialize)]
    struct Row {
        photos: Option<Vec<String>>,
    }
    let rows: Vec<Row> = db.get("service_orders", &[("select", "photos".into()), ("id", format!("eq.{id}"))]).await?;
    let mut photos = rows.into_iter().next().ok_or_else(|| fail("OS não encontrada."))?.photos.unwrap_or_default();
    if photos.len() >= MAX_PHOTOS {
        return Err(fail("Limite de 3 fotos por OS."));
    }
    let uid = jwt_sub(&db.token).ok_or_else(|| fail("Sessão expirada, entre novamente."))?;
    photos.push(store(&uid, Some(&db.token), bytes).await?);
    db.patch("service_orders", &id, &serde_json::json!({ "photos": photos })).await
}

/// Imagem da loja online (ex.: foto do cliente num depoimento). Devolve a URL pública.
#[server]
pub async fn upload_store_image(image: String) -> Result<String, ServerFnError> {
    use crate::api::{db::Db, sb::fail, session::jwt_sub};
    let bytes = decode_data_url(&image).ok_or_else(|| fail("Foto muito grande ou inválida."))?;
    let db = Db::new().await?;
    let uid = jwt_sub(&db.token).ok_or_else(|| fail("Sessão expirada, entre novamente."))?;
    store_in(&uid, "STORE", Some(&db.token), bytes).await
}

/// Link público (celular do técnico ou do cliente): pasta "public" + RPC que limita a 3 fotos.
#[server]
pub async fn add_os_photo_by_token(token: String, image: String) -> Result<(), ServerFnError> {
    use crate::api::sb::*;
    let os = crate::public::track_os(token.clone()).await?.ok_or_else(|| fail("Link inválido."))?;
    if os.photos.len() >= MAX_PHOTOS {
        return Err(fail("Limite de 3 fotos atingido."));
    }
    if matches!(os.status.as_str(), "Entregue" | "Pago") {
        return Err(fail("Esta OS já foi entregue."));
    }
    let bytes = decode_data_url(&image).ok_or_else(|| fail("Foto muito grande ou inválida."))?;
    let url = store("public", None, bytes).await?;
    send(req(reqwest::Method::POST, "/rest/v1/rpc/update_os_photos_by_token", None)?.json(&serde_json::json!({ "p_token": token, "p_photos": [url] }))).await?;
    Ok(())
}

/// Lê as fotos escolhidas no input e reduz cada uma; devolve data URLs.
pub const SHRINK_JS: &str = r#"
const input = document.getElementById(await dioxus.recv());
const files = Array.from(input.files || []).slice(0, await dioxus.recv());
const out = [];
for (const f of files) {
  if (!f.type.startsWith('image/')) continue;
  const bmp = await createImageBitmap(f);
  const k = Math.min(1, 1200 / Math.max(bmp.width, bmp.height));
  const c = document.createElement('canvas');
  c.width = Math.round(bmp.width * k); c.height = Math.round(bmp.height * k);
  c.getContext('2d').drawImage(bmp, 0, 0, c.width, c.height);
  let url = c.toDataURL('image/webp', 0.8);
  if (!url.startsWith('data:image/webp')) url = c.toDataURL('image/jpeg', 0.8);
  out.push(url);
}
input.value = '';
return out;
"#;

#[component]
pub fn PhotoUpload(id: String, token: Option<String>, count: usize, on_done: EventHandler<()>) -> Element {
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let left = MAX_PHOTOS.saturating_sub(count);
    let upload = move |_| {
        let (id, token) = (id.clone(), token.clone());
        async move {
            busy.set(true);
            error.set(None);
            let ev = document::eval(SHRINK_JS);
            let _ = ev.send("os-photo-input");
            let _ = ev.send(left);
            let images: Vec<String> = match ev.await.ok().map(serde_json::from_value) {
                Some(Ok(v)) => v,
                _ => {
                    error.set(Some("Não foi possível ler a foto.".into()));
                    busy.set(false);
                    return;
                }
            };
            for img in images {
                let r = match &token {
                    Some(t) => add_os_photo_by_token(t.clone(), img).await,
                    None => add_os_photo(id.clone(), img).await,
                };
                if let Err(e) = r {
                    error.set(Some(crate::ui::clean_err(&e)));
                    break;
                }
            }
            busy.set(false);
            on_done.call(());
        }
    };
    rsx! {
        if left > 0 {
            label { class: "btn secondary upload",
                if busy() { "Enviando…" } else { "Adicionar fotos ({left} restantes)" }
                input { id: "os-photo-input", r#type: "file", accept: "image/*", multiple: true, capture: "environment",
                    disabled: busy(), class: "visually-hidden", onchange: upload }
            }
        } else {
            p { class: "muted", "Limite de {MAX_PHOTOS} fotos atingido." }
        }
        ErrorMsg { error: error() }
    }
}

/// Links públicos da OS para copiar/enviar.
#[component]
pub fn OsLinks(token: String) -> Element {
    let base = use_resource(crate::api::public_url);
    let b = match &*base.read() { Some(Ok(b)) if !b.is_empty() => b.clone(), _ => return rsx! {} };
    rsx! {
        details { class: "qr-box",
            summary { span { class: "icon", aria_hidden: "true", "qr_code_scanner" } " Capturar fotos com o celular" }
            div { class: "qr-body",
                crate::ui::Qr { value: format!("{b}/os/upload/{token}"), size: 180, label: "QR Code para enviar fotos desta OS" }
                div {
                    strong { "Escaneie com a Câmera" }
                    p { class: "muted small", "Abra a câmera do celular e aponte para o código para enviar fotos do aparelho direto para esta OS." }
                }
            }
        }
        p { class: "muted",
            small { "Acompanhamento do cliente: " a { href: "{b}/tracking/{token}", target: "_blank", rel: "noopener", "{b}/tracking/{token}" } }
            br {}
            small { "Enviar fotos pelo celular: " a { href: "{b}/os/upload/{token}", target: "_blank", rel: "noopener", "{b}/os/upload/{token}" } }
        }
    }
}

/// Página pública para mandar fotos pelo celular.
#[component]
pub fn QuickUpload(token: String) -> Element {
    let mut data = use_resource({
        let token = token.clone();
        move || crate::public::track_os(token.clone())
    });
    rsx! {
        main { class: "page narrow public",
            match &*data.read() {
                None => rsx! { crate::ui::Loading {} },
                Some(Err(e)) => rsx! { p { class: "error", "{crate::ui::clean_err(&e)}" } },
                Some(Ok(None)) => rsx! { crate::ui::InvalidLink { text: "Este link não existe mais ou foi digitado errado. Confira com a loja." } },
                Some(Ok(Some(os))) => rsx! {
                    section { class: "card",
                        h1 { "Fotos da OS #{os.os_number.unwrap_or_default()}" }
                        p { "{os.device_model.clone().unwrap_or_default()}" }
                        div { class: "photos",
                            for u in os.photos.iter() { img { key: "{u}", src: "{u}", alt: "Foto do aparelho" } }
                        }
                        PhotoUpload { id: String::new(), token: Some(token.clone()), count: os.photos.len(), on_done: move |_| data.restart() }
                        Link { to: Route::Tracking { token: token.clone() }, "Ver acompanhamento" }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imagens() {
        assert_eq!(image_kind(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap().1, "jpg");
        assert_eq!(image_kind(b"RIFF\0\0\0\0WEBPVP8 ").unwrap().1, "webp");
        assert!(image_kind(b"<svg onload=x>").is_none());
        assert_eq!(decode_data_url("data:image/png;base64,iVBORw0K").unwrap()[..4], [0x89, b'P', b'N', b'G']);
        assert!(decode_data_url("data:text/html;base64,PGI+").is_none());
    }
}

/// Visualizador de fotos em tela cheia (ImageViewerModal do TS): setas, zoom, baixar, Esc fecha.
#[component]
pub fn ImageViewer(photos: Vec<String>, start: usize, on_close: EventHandler<()>) -> Element {
    let n = photos.len();
    let mut i = use_signal(|| start.min(n.saturating_sub(1)));
    let mut zoom = use_signal(|| false);
    let mut go = move |d: isize| {
        if n > 1 {
            i.set(((i() as isize + d).rem_euclid(n as isize)) as usize);
            zoom.set(false);
        }
    };
    // Foco no diálogo para o teclado funcionar logo ao abrir
    use_effect(|| { document::eval("document.getElementById('img-viewer')?.focus()"); });
    let url = photos.get(i()).cloned().unwrap_or_default();
    rsx! {
        div { id: "img-viewer", class: "viewer", role: "dialog", aria_modal: "true", aria_label: "Foto {i() + 1} de {n}", tabindex: "-1",
            onkeydown: move |e: KeyboardEvent| match e.key() {
                Key::Escape => on_close.call(()),
                Key::ArrowRight => go(1),
                Key::ArrowLeft => go(-1),
                _ => {}
            },
            div { class: "viewer-bar",
                span { class: "viewer-count", "{i() + 1} / {n}" }
                button { r#type: "button", class: "round", aria_label: if zoom() { "Diminuir" } else { "Ampliar" }, onclick: move |_| zoom.toggle(),
                    span { class: "icon", aria_hidden: "true", if zoom() { "zoom_out" } else { "zoom_in" } } }
                a { class: "round", href: "{url}", download: "foto-{i() + 1}.jpg", target: "_blank", rel: "noopener noreferrer", aria_label: "Baixar foto",
                    span { class: "icon", aria_hidden: "true", "download" } }
                button { r#type: "button", class: "round", aria_label: "Fechar", onclick: move |_| on_close.call(()),
                    span { class: "icon", aria_hidden: "true", "close" } }
            }
            div { class: "viewer-stage", onclick: move |_| on_close.call(()),
                img { key: "{url}", class: if zoom() { "zoomed" } else { "" }, src: "{url}", alt: "Foto do aparelho {i() + 1}",
                    onclick: move |e| { e.stop_propagation(); zoom.toggle(); } }
            }
            if n > 1 {
                button { r#type: "button", class: "round viewer-nav prev", aria_label: "Foto anterior", onclick: move |_| go(-1),
                    span { class: "icon", aria_hidden: "true", "chevron_left" } }
                button { r#type: "button", class: "round viewer-nav next", aria_label: "Próxima foto", onclick: move |_| go(1),
                    span { class: "icon", aria_hidden: "true", "chevron_right" } }
            }
        }
    }
}

/// Grade de miniaturas que abre o visualizador.
#[component]
pub fn PhotoGrid(photos: Vec<String>) -> Element {
    let mut open = use_signal(|| None::<usize>);
    rsx! {
        div { class: "photos",
            for (k, url) in photos.iter().enumerate() {
                button { key: "{url}", r#type: "button", class: "photo-btn", aria_label: "Ampliar foto {k + 1}", onclick: move |_| open.set(Some(k)),
                    img { src: "{url}", alt: "Foto do aparelho", loading: "lazy" } }
            }
        }
        if let Some(k) = open() {
            ImageViewer { photos: photos.clone(), start: k, on_close: move |_| open.set(None) }
        }
    }
}

#[cfg(all(test, feature = "server"))]
mod viewer_render_tests {
    use super::*;
    #[test]
    fn visualizador_renderiza() {
        let photos = vec!["https://x.test/1.jpg".to_string(), "https://x.test/2.jpg".into(), "https://x.test/3.jpg".into()];
        #[component]
        fn Root(photos: Vec<String>, start: usize) -> Element {
            rsx! { ImageViewer { photos, start, on_close: |_| {} } }
        }
        let mut dom = VirtualDom::new_with_props(Root, RootProps { photos, start: 1 });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("2 / 3"), "{html}");
        assert!(html.contains("https://x.test/2.jpg"));
        assert!(html.contains("Foto anterior") && html.contains("Próxima foto") && html.contains("Baixar foto"));
        // Uma foto só: sem setas
        let mut one = VirtualDom::new_with_props(Root, RootProps { photos: vec!["https://x.test/1.jpg".into()], start: 5 });
        one.rebuild_in_place();
        let h = dioxus::ssr::render(&one);
        assert!(h.contains("1 / 1") && !h.contains("Próxima foto"));
    }

    #[test]
    fn qr_renderiza() {
        let mut dom = VirtualDom::new_with_props(crate::ui::Qr, crate::ui::QrProps { value: "https://x.test/store/loja-exemplo".into(), size: 120, label: "QR da loja".into() });
        dom.rebuild_in_place();
        let html = dioxus::ssr::render(&dom);
        assert!(html.contains("<svg") && html.contains("QR da loja"));
    }
}
