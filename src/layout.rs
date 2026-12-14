//! Moldura do app logado, igual à do site oficial: menu lateral com grupos, cartão da
//! loja e tema (cor + claro/escuro) salvo no perfil.
use crate::Route;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Me {
    pub name: String,
    pub store: String,
    pub logo: Option<String>,
    pub color: String,
    pub dark: bool,
    pub admin: bool,
    /// "owner" ou "member" na loja atual
    pub role: String,
    /// Lojas do login: (id, nome, papel), para trocar de loja
    pub stores: Vec<(String, String, String)>,
    pub tenant: String,
    /// Nome completo da pessoa (o `name` é só o primeiro, para a saudação)
    pub person: String,
}

pub const THEMES: [(&str, &str); 11] = [
    ("blue", "Azul"), ("indigo", "Índigo"), ("purple", "Roxo"), ("pink", "Rosa"), ("red", "Vinho"), ("orange", "Laranja"),
    ("yellow", "Âmbar"), ("green", "Verde"), ("teal", "Verde-água"), ("cyan", "Ciano"), ("slate", "Grafite"),
];

/// Cores antigas (hex) ou desconhecidas caem no roxo padrão, como no app oficial.
pub fn theme_or_default(c: &str) -> &'static str {
    THEMES.iter().find(|(v, _)| *v == c).map(|(v, _)| *v).unwrap_or("purple")
}

#[server]
pub async fn me() -> Result<Me, ServerFnError> {
    use crate::api::sb::*;
    let db = crate::api::db::Db::new().await?;
    let tenant = db.tenant().await?;
    #[derive(Deserialize)]
    struct P {
        store_name: Option<String>,
        logo_url: Option<String>,
        primary_color: Option<String>,
        theme_preference: Option<String>,
        role: Option<String>,
    }
    let rows: Vec<P> = db.get("profiles", &[("select", "store_name,logo_url,primary_color,theme_preference,role".into()), ("user_id", format!("eq.{tenant}"))]).await?;
    let p = rows.into_iter().next();
    #[derive(Deserialize, Default)]
    struct U {
        email: Option<String>,
        #[serde(default)]
        user_metadata: serde_json::Value,
    }
    let u: U = json(req(reqwest::Method::GET, "/auth/v1/user", Some(&db.token))?).await.unwrap_or_default();
    let meta = |k: &str| u.user_metadata[k].as_str().map(str::to_string).filter(|s| !s.trim().is_empty());
    // Mesma ordem do TS: nome escolhido, nome na equipe, nome do cadastro, e-mail
    #[derive(Deserialize)]
    struct Member {
        display_name: Option<String>,
    }
    let team_name = match crate::api::session::jwt_sub(&db.token) {
        Some(uid) => db
            .get::<Vec<Member>>("store_members", &[("select", "display_name".into()), ("tenant_id", format!("eq.{tenant}")), ("user_id", format!("eq.{uid}"))])
            .await
            .ok()
            .and_then(|v| v.into_iter().next())
            .and_then(|m| m.display_name)
            .filter(|s| !s.trim().is_empty()),
        None => None,
    };
    let name = meta("display_name").or(team_name).or_else(|| meta("full_name")).or_else(|| meta("name"))
        .or_else(|| u.email.as_deref().and_then(|e| e.split('@').next()).map(str::to_string)).unwrap_or_default();
    let first = name.split_whitespace().next().unwrap_or_default().to_string();
    #[derive(Deserialize, Default)]
    struct Ctx {
        role: Option<String>,
        #[serde(default)]
        tenants: Vec<crate::settings::TenantRef>,
    }
    // Banco sem a migração de equipe: o login é dono da própria loja
    let ctx: Ctx = db.rpc("my_team_context", &serde_json::json!({})).await.unwrap_or_default();
    let p = p.as_ref();
    Ok(Me {
        name: first,
        store: p.and_then(|p| p.store_name.clone()).unwrap_or_default(),
        logo: p.and_then(|p| p.logo_url.clone()).filter(|l| l.starts_with("https://")),
        color: theme_or_default(p.and_then(|p| p.primary_color.as_deref()).unwrap_or_default()).into(),
        dark: p.and_then(|p| p.theme_preference.as_deref()) == Some("dark"),
        admin: p.and_then(|p| p.role.as_deref()) == Some("ADMIN"),
        role: ctx.role.unwrap_or_else(|| "owner".into()),
        stores: ctx.tenants.into_iter().map(|t| (t.tenant_id, t.name.unwrap_or_else(|| "Minha loja".into()), t.role.unwrap_or_default())).collect(),
        tenant,
        person: name.trim().to_string(),
    })
}

#[server]
pub async fn save_theme(color: String, dark: bool) -> Result<(), ServerFnError> {
    let db = crate::api::db::Db::new().await?;
    let tenant = db.tenant().await?;
    db.patch_by("profiles", "user_id", &tenant, &serde_json::json!({
        "primary_color": theme_or_default(&color), "theme_preference": if dark { "dark" } else { "light" },
    }))
    .await
}

/// Aplica o tema no <html> e guarda no navegador (o script do <head> usa no próximo load, sem piscar).
pub fn apply_theme(color: &str, dark: bool) {
    let c = theme_or_default(color);
    document::eval(&format!(
        "const r=document.documentElement; r.dataset.theme='{c}'; r.classList.toggle('dark',{dark}); localStorage.setItem('fx_theme','{c}'); localStorage.setItem('fx_dark','{dark}');"
    ));
}

/// Roda antes do app desenhar: evita o clarão do tema errado.
pub const EARLY_THEME_JS: &str = "(function(){var r=document.documentElement;r.dataset.theme=localStorage.getItem('fx_theme')||'purple';var d=localStorage.getItem('fx_dark');if(d==='true'||(d===null&&matchMedia('(prefers-color-scheme: dark)').matches))r.classList.add('dark');
var m=navigator.deviceMemory,c=navigator.hardwareConcurrency||4,mob=/Android|iPhone|iPad|iPod/.test(navigator.userAgent),w;
if(typeof m==='number')w=m<4||c<4||(mob&&m<=4);else if(/iPad|iPhone|iPod/.test(navigator.userAgent)||(navigator.platform==='MacIntel'&&navigator.maxTouchPoints>1)){var v=navigator.userAgent.match(/OS (\\d+)_/);w=c<=4||(v&&+v[1]<=14);}else w=c<4;
var n=navigator.connection;w=!!(w||(n&&(n.saveData||['slow-2g','2g','3g'].indexOf(n.effectiveType)>=0)));window.__fxWeak=w;
var p=localStorage.getItem('fx_perf')||'auto';r.classList.toggle('low-end',p==='on'||(p==='auto'&&w));
var hp=history.pushState;history.pushState=function(){r.dataset.nav='forward';return hp.apply(this,arguments)};addEventListener('popstate',function(){r.dataset.nav='back'});
var sc=+localStorage.getItem('fixio_theme_scale');if(sc>=70&&sc<=130&&sc!==100)r.style.fontSize=sc+'%';
if(localStorage.getItem('fixio_theme_font')==='system')r.classList.add('font-system');})();";

/// Ripple do Material: onda a partir do ponto do toque. Um único ouvinte no documento.
pub const RIPPLE_JS: &str = r#"(function(){if(window.__fxRipple)return;window.__fxRipple=1;
var sel='button,a.btn,.chip,.nav-item,.quick-btn,.tile-card,.search-btn,[role=tab],.os-tile,.product-card,.board-card';
document.addEventListener('pointerdown',function(e){
if(matchMedia('(prefers-reduced-motion: reduce)').matches||document.documentElement.classList.contains('low-end'))return;
var h=e.target.closest&&e.target.closest(sel);if(!h||h.disabled)return;
// Barra inferior: a onda fica só dentro da pílula do ícone (Material 3), não no item retangular
if(h.closest('.bottom-nav')){var pi=h.querySelector('.icon');if(pi)h=pi;}
if(getComputedStyle(h).position==='static')h.style.position='relative';
var r=h.getBoundingClientRect(),s=Math.max(r.width,r.height)*2.2;
var w=document.createElement('span');w.className='ripple-box';
var c=document.createElement('span');c.className='ripple';
c.style.cssText='width:'+s+'px;height:'+s+'px;left:'+(e.clientX-r.left-s/2)+'px;top:'+(e.clientY-r.top-s/2)+'px';
w.appendChild(c);h.appendChild(w);
var done=function(){c.classList.add('out');setTimeout(function(){w.remove()},400)};
var up=function(){document.removeEventListener('pointerup',up);document.removeEventListener('pointercancel',up);setTimeout(done,120)};
document.addEventListener('pointerup',up);document.addEventListener('pointercancel',up);
},{passive:true});})();"#;

/// Cards entram em cascata ao abrir uma página e quando os dados chegam logo depois
/// (até 2,5 s), como o usePageReveal do TS. Só transform/opacity; nada fora da tela.
/// O que substitui um esqueleto não anima: o esqueleto já ocupava o lugar.
pub const REVEAL_JS: &str = r#"(function(){if(window.__fxReveal)return;window.__fxReveal=1;
var SEL='.card',step=0,last=0,opened=0,r=document.documentElement;
function off(){return r.classList.contains('low-end')||matchMedia('(prefers-reduced-motion: reduce)').matches}
function play(list){if(!list.length)return;var now=performance.now();if(now-last>120)step=0;last=now;var vb=innerHeight+40;
list.filter(function(el){var b=el.getBoundingClientRect();return b.height>0&&b.top<vb&&b.bottom>0}).forEach(function(el){
el.style.setProperty('--reveal-delay',Math.min(step++,10)*40+'ms');el.classList.add('reveal-in');
el.addEventListener('animationend',function f(e){if(e.target!==el)return;el.classList.remove('reveal-in');el.style.removeProperty('--reveal-delay');el.removeEventListener('animationend',f)})})}
function collect(n,out){var all=n.matches(SEL)?[n]:[];all=all.concat([].slice.call(n.querySelectorAll(SEL)));
all.forEach(function(el){if(el.dataset.revealDone||out.length>=80)return;el.dataset.revealDone='1';
if(el.closest('[role=dialog]')||el.classList.contains('skeleton'))return;var p=el.parentElement&&el.parentElement.closest('[data-reveal-done]');if(p)return;out.push(el)})}
new MutationObserver(function(ms){if(off())return;var out=[],now=performance.now(),swap=new Set();
ms.forEach(function(m){m.removedNodes.forEach(function(n){if(n instanceof HTMLElement&&(n.matches('.skeleton,.loading-sk')||n.querySelector('.skeleton')))swap.add(m.target)})});
ms.forEach(function(m){m.addedNodes.forEach(function(n){if(!(n instanceof HTMLElement))return;
if(n.classList.contains('page-enter')){opened=now;step=0}
if(swap.has(m.target)){collect(n,[]);return}// no lugar do esqueleto: aparece direto, sem sumir e voltar (era a piscada)
if(now-opened<2500&&n.closest('.page-enter'))collect(n,out)})});play(out)}).observe(document.documentElement,{childList:true,subtree:true});})();"#;

/// Saída animada das janelas (como o AnimatePresence do TS): quando o Dioxus remove uma
/// janela, uma cópia só visual (sem clique, escondida do leitor de tela) anima e some.
pub const EXIT_JS: &str = r#"(function(){if(window.__fxExit)return;window.__fxExit=1;var r=document.documentElement;
var SEL='.sheet,.modal-scrim,.search-modal';
new MutationObserver(function(ms){if(r.classList.contains('low-end')||matchMedia('(prefers-reduced-motion: reduce)').matches)return;
ms.forEach(function(m){m.removedNodes.forEach(function(n){if(!(n instanceof HTMLElement)||!n.matches(SEL)||n.classList.contains('leaving'))return;
var g=n.cloneNode(true);g.classList.add('leaving');g.setAttribute('aria-hidden','true');g.removeAttribute('id');g.inert=true;
var src=n.querySelectorAll('input,textarea,select'),dst=g.querySelectorAll('input,textarea,select');for(var i=0;i<src.length;i++)if(dst[i])dst[i].value=src[i].value;
g.querySelectorAll('[id]').forEach(function(x){x.removeAttribute('id')});
document.body.appendChild(g);var done=function(){g.remove()};g.addEventListener('animationend',done);setTimeout(done,400)})})
}).observe(document.documentElement,{childList:true,subtree:true});
addEventListener('beforeunload',function(e){if(window.__fxDirty){e.preventDefault();e.returnValue=''}});
// Esc fecha a janela de cima (igual clicar fora); a Pesquisa e as fotos tratam o próprio Esc
document.addEventListener('keydown',function(e){if(e.key!=='Escape'||e.defaultPrevented)return;
var s=[].slice.call(document.querySelectorAll('.modal-scrim:not(.leaving)'));var top=s[s.length-1];if(!top||document.querySelector('.search-modal:not(.leaving),.viewer'))return;
e.preventDefault();top.click()});
// Ao abrir uma janela, o cursor vai para o primeiro campo (só com mouse, para não abrir o teclado do celular)
new MutationObserver(function(ms){if(!matchMedia('(pointer: fine)').matches)return;ms.forEach(function(m){m.addedNodes.forEach(function(n){
if(n instanceof HTMLElement&&n.matches('.sheet:not(.leaving)')&&!n.contains(document.activeElement)){var f=n.querySelector('[autofocus],input:not([type=hidden]):not([disabled]),textarea,select');if(f)f.focus({preventScroll:true})}})})}).observe(document.documentElement,{childList:true,subtree:true});
})();"#;

/// Valores em R$ que sobem até o número (mola como o useSpring do TS: rigidez 120,
/// amortecimento 24). Marcar com data-count="<número>". Mexe só no texto já existente
/// e termina exatamente no texto que o Rust escreveu.
pub const COUNT_JS: &str = r#"(function(){if(window.__fxCount)return;window.__fxCount=1;var r=document.documentElement;
var fmt=new Intl.NumberFormat('pt-BR',{style:'currency',currency:'BRL'});
function run(el,from){var to=parseFloat(el.dataset.count);var t=el.firstChild;if(isNaN(to)||!t||t.nodeType!==3||el.childNodes.length!==1)return;
var fin=t.nodeValue,i=fin.indexOf('R$');if(i<0)return;var pre=fin.slice(0,i);
if(r.classList.contains('low-end')||matchMedia('(prefers-reduced-motion: reduce)').matches||from===to)return;
if(el.__raf)cancelAnimationFrame(el.__raf);var x=from,v=0,last=performance.now(),k=120,c=24;
function tick(now){var dt=Math.min((now-last)/1000,0.05);last=now;var a=-k*(x-to)-c*v;v+=a*dt;x+=v*dt;
if(Math.abs(x-to)<Math.max(0.01,Math.abs(to)*0.002)){t.nodeValue=fin;el.__raf=0;return}
t.nodeValue=pre+fmt.format(Math.abs(x)).replace(/\u00a0/g,' ');el.__raf=requestAnimationFrame(tick)}
el.__raf=requestAnimationFrame(tick)}
new MutationObserver(function(ms){ms.forEach(function(m){
if(m.type==='attributes'){var o=parseFloat(m.oldValue);run(m.target,isNaN(o)?0:o);return}
m.addedNodes.forEach(function(n){if(!(n instanceof HTMLElement))return;(n.matches('[data-count]')?[n]:[]).concat([].slice.call(n.querySelectorAll('[data-count]'))).forEach(function(el){run(el,0)})})})
}).observe(document.documentElement,{childList:true,subtree:true,attributes:true,attributeFilter:['data-count'],attributeOldValue:true});})();"#;

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Hoje,
    Atendimento,
    Vendas,
    Cadastros,
    Gestao,
}

fn group_of(r: &Route) -> Group {
    use Route::*;
    match r {
        Dashboard {} | Board {} | Notices {} => Group::Hoje,
        Quotes {} | OsList {} | OsNew {} | OsDetail { .. } | OsEdit { .. } | Parts {} | Agenda {} | Contracts {} | ContractNew {} | ContractView { .. } | ContractEdit { .. } => Group::Atendimento,
        Pdv {} | Cash {} | OnlineStore {} => Group::Vendas,
        Inventory {} | Services {} | Clients {} | Suppliers {} | Films {} => Group::Cadastros,
        _ => Group::Gestao,
    }
}

/// Páginas do menu, por seção: a barra lateral e a folha "Mais" do celular usam a mesma lista.
fn nav_sections(admin: bool) -> Vec<(Group, &'static str, Vec<(Route, &'static str, &'static str)>)> {
    let mut gestao = vec![
        (Route::Financial {}, "account_balance_wallet", "Financeiro"),
        (Route::Assistant {}, "smart_toy", "Assistente IA"),
    ];
    if admin {
        gestao.push((Route::Admin {}, "admin_panel_settings", "Admin da Plataforma"));
    }
    gestao.push((Route::SettingsPage {}, "tune", "Configurações"));
    vec![
        (Group::Hoje, "Hoje", vec![
            (Route::Dashboard {}, "space_dashboard", "Visão Geral"),
            (Route::Board {}, "view_kanban", "Mesa de Reparo"),
            (Route::Notices {}, "notifications", "Avisos"),
        ]),
        (Group::Atendimento, "Atendimento", vec![
            (Route::Quotes {}, "request_quote", "Orçamentos"),
            (Route::OsList {}, "build", "Ordens de Serviço"),
            (Route::Parts {}, "local_shipping", "Encomendas"),
            (Route::Agenda {}, "calendar_month", "Agenda"),
            (Route::Contracts {}, "history_edu", "Contratos"),
        ]),
        (Group::Vendas, "Vendas", vec![
            (Route::Pdv {}, "qr_code_scanner", "Frente de Caixa"),
            (Route::Cash {}, "point_of_sale", "Caixa"),
            (Route::OnlineStore {}, "storefront", "Vitrine Online"),
        ]),
        (Group::Cadastros, "Cadastros", vec![
            (Route::Inventory {}, "inventory_2", "Estoque"),
            (Route::Services {}, "devices", "Serviços"),
            (Route::Clients {}, "people", "Clientes e Fornecedores"),
            (Route::Films {}, "layers", "Películas"),
        ]),
        (Group::Gestao, "Gestão", gestao),
    ]
}

fn is_active(cur: &Route, to: &Route) -> bool {
    // Rotas filhas (OS > detalhe) acendem o item do pai
    cur == to || (cur.to_string().starts_with(&format!("{to}/")) && *to != (Route::Dashboard {}))
}

#[component]
fn Item(to: Route, icon: &'static str, label: &'static str) -> Element {
    let cur = use_route::<Route>();
    let active = is_active(&cur, &to);
    rsx! {
        Link { to, class: if active { "nav-item active" } else { "nav-item" }, aria_current: if active { "page" } else { "false" },
            span { class: "icon", aria_hidden: "true", "{icon}" }
            span { "{label}" }
        }
    }
}

#[component]
fn NavGroup(id: Group, label: &'static str, children: Element) -> Element {
    let cur = use_route::<Route>();
    let here = group_of(&cur) == id;
    let mut open = use_signal(|| here);
    // Ao chegar numa página deste grupo (busca, link), ele abre
    use_effect(use_reactive!(|here| if here { open.set(true); }));
    let aria = format!("{} seção {label}", if open() { "Recolher" } else { "Expandir" });
    rsx! {
        div { class: "nav-group",
            button { r#type: "button", class: if here && !open() { "group-btn here" } else { "group-btn" },
                aria_expanded: "{open()}", aria_label: "{aria}", onclick: move |_| open.toggle(),
                span { class: "icon", aria_hidden: "true", "chevron_right" } "{label}"
            }
            // Altura animada (grid 0fr -> 1fr), como o AnimatePresence do TS
            div { class: if open() { "group-items open" } else { "group-items" },
                div { class: "group-inner", {children} }
            }
        }
    }
}

fn initials(s: &str) -> String {
    let mut w = s.split_whitespace();
    match (w.next(), w.next()) {
        (Some(a), Some(b)) => a.chars().take(1).chain(b.chars().take(1)).collect::<String>().to_uppercase(),
        (Some(a), None) => a.chars().take(2).collect::<String>().to_uppercase(),
        _ => "FX".into(),
    }
}

#[component]
pub fn Shell(on_logout: EventHandler<()>) -> Element {
    let mut me = use_resource(me);
    let mut open = use_signal(|| false);
    let mut search = use_signal(|| false);
    let cur = use_route::<Route>();
    // Fecha o menu do celular ao trocar de página
    use_effect(use_reactive!(|cur| { let _ = cur; open.set(false); }));
    use_effect(move || {
        if let Some(Ok(m)) = &*me.read() {
            apply_theme(&m.color, m.dark);
        }
    });
    let m = me.read().as_ref().and_then(|r| r.as_ref().ok()).cloned().unwrap_or_default();
    let mut account = use_signal(|| false);
    let page_key = cur.to_string();
    let role_label = |r: &str| if r == "owner" { "Dono" } else { "Funcionário" };
    let can_switch = m.stores.len() > 1;
    let person_initial = m.person.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| initials(&m.store));
    let sub = format!("{} · {}", if m.store.is_empty() { "Minha loja" } else { &m.store }, role_label(&m.role));
    rsx! {
        div { class: "shell",
            nav { class: "bottom-nav", aria_label: "Atalhos",
                Item { to: Route::Dashboard {}, icon: "space_dashboard", label: "Visão Geral" }
                Item { to: Route::Board {}, icon: "view_kanban", label: "Mesa de Reparo" }
                Item { to: Route::Notices {}, icon: "notifications", label: "Avisos" }
                Item { to: Route::Pdv {}, icon: "qr_code_scanner", label: "Frente de Caixa" }
                button { class: if search() { "nav-item active" } else { "nav-item" }, onclick: move |_| search.set(true),
                    span { class: "icon", aria_hidden: "true", "search" } span { "Buscar" } }
                button { class: if open() { "nav-item active" } else { "nav-item" }, aria_expanded: "{open()}", onclick: move |_| open.toggle(),
                    span { class: "icon", aria_hidden: "true", "menu" } span { "Mais" } }
            }
            div { class: "status-bar-scrim material-bar", aria_hidden: "true" }
            aside { class: "sidebar", aria_label: "Menu",
                button { class: "store-card", aria_haspopup: "dialog", onclick: move |_| account.set(true),
                    span { class: "avatar", "{person_initial}" }
                    span { class: "who",
                        strong { if m.person.is_empty() { "Minha conta" } else { "{m.person}" } }
                        small { "{sub}" }
                    }
                    span { class: "icon", aria_hidden: "true", if can_switch { "unfold_more" } else { "chevron_right" } }
                }
        button { class: "search-btn", onclick: move |_| search.set(true), aria_haspopup: "dialog",
            span { class: "icon", aria_hidden: "true", "search" }
            span { class: "who", strong { "Pesquisa Inteligente" } small { "Buscar clientes, OS, peças…" } }
            kbd { "⌘K" }
        }
                nav {
                    for (g, label, items) in nav_sections(m.admin) {
                        NavGroup { key: "{label}", id: g, label,
                            for (to, icon, l) in items { Item { key: "{l}", to, icon, label: l } }
                        }
                    }
                }
                button { class: "nav-item logout", onclick: move |_| on_logout.call(()),
                    span { class: "icon", aria_hidden: "true", "logout" }
                    span { "Sair da Conta" }
                }
            }
            div { class: "content",
                // A chave muda a cada rota: o bloco é recriado e a animação de entrada roda
                for k in std::iter::once(page_key) {
                    div { key: "{k}", class: "page-enter", Outlet::<Route> {} }
                }
            }
            if open() {
                MoreSheet { admin: m.admin, person: if m.person.is_empty() { "Minha conta".to_string() } else { m.person.clone() }, initial: person_initial.clone(), sub: sub.clone(),
                    on_close: move |_| open.set(false), on_account: move |_| { open.set(false); account.set(true); } }
            }
            if account() {
                AccountSheet { me: m.clone(), on_close: move |_| account.set(false), on_saved: move |_| me.restart() }
            }
            crate::search::SmartSearch { open: search }
        }
    }
}

/// Folha "Mais Opções" do celular, como a do TS: conta no topo e todas as páginas por seção.
#[component]
fn MoreSheet(admin: bool, person: String, initial: String, sub: String, on_close: EventHandler<()>, on_account: EventHandler<()>) -> Element {
    let cur = use_route::<Route>();
    rsx! {
        div { class: "modal-scrim", onclick: move |_| on_close.call(()) }
        div { class: "card sheet more-sheet", role: "dialog", aria_modal: "true", aria_label: "Mais opções",
            div { class: "sheet-handle", aria_hidden: "true" }
            div { class: "more-head",
                h2 { "Mais Opções" }
                button { r#type: "button", class: "icon-btn round", aria_label: "Fechar", onclick: move |_| on_close.call(()),
                    span { class: "icon", aria_hidden: "true", "close" } }
            }
            button { r#type: "button", class: "store-card more-account", onclick: move |_| on_account.call(()),
                span { class: "avatar", "{initial}" }
                span { class: "who", strong { "{person}" } small { "{sub}" } }
                span { class: "icon", aria_hidden: "true", "chevron_right" }
            }
            for (_, label, items) in nav_sections(admin) {
                section { key: "{label}", class: "more-group",
                    h3 { "{label}" }
                    for (to, icon, l) in items {
                        Link { key: "{l}", class: if is_active(&cur, &to) { "more-row active" } else { "more-row" }, to,
                            onclick: move |_| on_close.call(()),
                            span { class: "icon tile", aria_hidden: "true", "{icon}" }
                            span { class: "grow", "{l}" }
                            span { class: "icon chev", aria_hidden: "true", "chevron_right" }
                        }
                    }
                }
            }
        }
    }
}

/// Seletor de cor e modo (Configurações > Aparência).
#[component]
pub fn ThemePicker() -> Element {
    let me = use_resource(me);
    let mut color = use_signal(|| None::<String>);
    let mut dark = use_signal(|| None::<bool>);
    let mut msg = use_signal(|| None::<String>);
    let m = me.read().as_ref().and_then(|r| r.as_ref().ok()).cloned().unwrap_or_default();
    let c = color().unwrap_or(m.color.clone());
    let d = dark().unwrap_or(m.dark);
    let save = move |c: String, d: bool| async move {
        apply_theme(&c, d);
        msg.set(save_theme(c, d).await.err().map(|e| crate::ui::clean_err(&e)));
    };
    rsx! {
        section { class: "card",
            h2 { "Aparência" }
            div { class: "chips", role: "radiogroup", aria_label: "Modo",
                button { role: "radio", aria_checked: "{!d}", class: if !d { "chip active" } else { "chip" }, onclick: { let c = c.clone(); move |_| { dark.set(Some(false)); spawn(save(c.clone(), false)); } }, "Claro" }
                button { role: "radio", aria_checked: "{d}", class: if d { "chip active" } else { "chip" }, onclick: { let c = c.clone(); move |_| { dark.set(Some(true)); spawn(save(c.clone(), true)); } }, "Escuro" }
            }
            div { class: "swatches", role: "radiogroup", aria_label: "Cor do tema",
                for (v, name) in THEMES {
                    button { key: "{v}", role: "radio", aria_checked: "{c == v}", aria_label: "{name}", title: "{name}",
                        class: if c == v { "swatch active" } else { "swatch" }, "data-theme": "{v}",
                        onclick: move |_| { color.set(Some(v.into())); spawn(save(v.into(), d)); } }
                }
            }
            crate::ui::ErrorMsg { error: msg() }
        }
        InterfaceSettings {}
        PerformanceMode {}
    }
}

/// Fonte e escala da interface (DesignSettingsTab do TS). Salvo só neste aparelho.
/// shortcut: só a fonte embutida e a do sistema; o TS também baixava Roboto/Inter/Playfair do Google Fonts (embutir se pedirem).
#[component]
fn InterfaceSettings() -> Element {
    let mut font = use_signal(|| "plus-jakarta".to_string());
    let mut scale = use_signal(|| 100);
    use_future(move || async move {
        if let Ok(v) = document::eval("return [localStorage.getItem('fixio_theme_font')||'plus-jakarta', +localStorage.getItem('fixio_theme_scale')||100];").await {
            font.set(v[0].as_str().unwrap_or("plus-jakarta").into());
            scale.set(v[1].as_i64().unwrap_or(100));
        }
    });
    let mut set_font = move |f: &'static str| {
        font.set(f.into());
        document::eval(&format!("localStorage.setItem('fixio_theme_font','{f}');document.documentElement.classList.toggle('font-system','{f}'==='system');"));
    };
    let mut set_scale = move |s: i64| {
        scale.set(s);
        document::eval(&format!("localStorage.setItem('fixio_theme_scale','{s}');document.documentElement.style.fontSize={};", if s == 100 { "''".to_string() } else { format!("'{s}%'") }));
    };
    rsx! {
        section { class: "card",
            h2 { "Fonte do Sistema" }
            div { class: "chips", role: "radiogroup", aria_label: "Fonte",
                for (k, l) in [("plus-jakarta", "Plus Jakarta Sans"), ("system", "Fonte do aparelho")] {
                    button { role: "radio", aria_checked: "{font() == k}", class: if font() == k { "chip active" } else { "chip" }, onclick: move |_| set_font(k), "{l}" }
                }
            }
            h2 { "Escala da Interface" }
            div { class: "chips", role: "radiogroup", aria_label: "Escala da interface",
                for (k, l) in [(90, "Compacto (90%)"), (100, "Padrão (100%)"), (110, "Confortável (110%)")] {
                    button { role: "radio", aria_checked: "{scale() == k}", class: if scale() == k { "chip active" } else { "chip" }, onclick: move |_| set_scale(k), "{l}" }
                }
            }
            small { class: "muted", "Salvo apenas neste aparelho." }
        }
    }
}

/// Modo desempenho (igual ao TS): menos desfoque e animação em aparelho simples. Salvo só neste aparelho.
#[component]
fn PerformanceMode() -> Element {
    let mut mode = use_signal(|| "auto".to_string());
    let mut weak = use_signal(|| false);
    use_future(move || async move {
        if let Ok(v) = document::eval("return [localStorage.getItem('fx_perf')||'auto', !!window.__fxWeak];").await {
            mode.set(v[0].as_str().unwrap_or("auto").into());
            weak.set(v[1].as_bool().unwrap_or(false));
        }
    });
    let mut set = move |m: &'static str| {
        mode.set(m.into());
        document::eval(&format!("localStorage.setItem('fx_perf','{m}');document.documentElement.classList.toggle('low-end','{m}'==='on'||('{m}'==='auto'&&!!window.__fxWeak));"));
    };
    rsx! {
        section { class: "card",
            h2 { "Modo Desempenho" }
            p { class: "muted small", "Reduz desfoques e animações para deixar o app mais fluido em aparelhos mais simples" }
            div { class: "chips", role: "radiogroup", aria_label: "Modo desempenho",
                for (k, l) in [("auto", "Automático"), ("on", "Ativado"), ("off", "Desativado")] {
                    button { role: "radio", aria_checked: "{mode() == k}", class: if mode() == k { "chip active" } else { "chip" }, onclick: move |_| set(k), "{l}" }
                }
            }
            small { class: "muted",
                if mode() != "auto" { "Salvo apenas neste aparelho." }
                else if weak() { "Detectamos um aparelho mais simples: modo desempenho ativo." }
                else { "Seu aparelho está com os efeitos completos." }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tema() {
        assert_eq!(super::theme_or_default("orange"), "orange");
        assert_eq!(super::theme_or_default("#65558F"), "purple");
        assert_eq!(super::initials("Loja Exemplo"), "LE");
    }
}

/// Nome que a própria pessoa escolheu: fica no login e vale em todas as lojas.
#[server]
pub async fn update_display_name(name: String) -> Result<(), ServerFnError> {
    use crate::api::sb::*;
    let name = name.trim().to_string();
    if name.is_empty() || !crate::api::db::text_ok(&name, 60) {
        return Err(fail("Informe um nome de até 60 caracteres."));
    }
    let db = crate::api::db::Db::new().await?;
    send(req(reqwest::Method::PUT, "/auth/v1/user", Some(&db.token))?.json(&serde_json::json!({ "data": { "display_name": name } }))).await?;
    Ok(())
}

/// "Sua conta": loja e papel atuais e, com mais de uma loja, a troca de loja (como no TS).
#[component]
fn AccountSheet(me: Me, on_close: EventHandler<()>, on_saved: EventHandler<()>) -> Element {
    let mut switching = use_signal(|| None::<String>);
    let mut error = use_signal(|| None::<String>);
    let mut name = use_signal(|| me.person.clone());
    let mut saving = use_signal(|| false);
    let mut saved = use_signal(|| None::<String>);
    let save_name = move |e: FormEvent| async move {
        e.prevent_default();
        saving.set(true);
        error.set(None);
        match update_display_name(name()).await {
            Ok(()) => {
                saved.set(Some("Nome atualizado.".into()));
                on_saved.call(());
            }
            Err(e) => error.set(Some(crate::ui::clean_err(&e))),
        }
        saving.set(false);
    };
    let select = move |id: String, current: bool| async move {
        if current {
            on_close.call(());
            return;
        }
        error.set(None);
        switching.set(Some(id.clone()));
        match crate::settings::switch_store(id).await {
            // Recarrega do zero para não misturar dados das duas lojas
            Ok(()) => { let _ = document::eval("location.assign('/painel')"); }
            Err(e) => {
                error.set(Some(crate::ui::clean_err(&e)));
                switching.set(None);
            }
        }
    };
    rsx! {
        div { class: "modal-scrim", onclick: move |_| if switching().is_none() { on_close.call(()) } }
        div { class: "card form sheet account-sheet", role: "dialog", aria_modal: "true", aria_label: "Sua conta",
            div { class: "sheet-head",
                h2 { "Sua conta" }
                button { r#type: "button", class: "round", aria_label: "Fechar", disabled: switching().is_some(), onclick: move |_| on_close.call(()),
                    span { class: "icon", aria_hidden: "true", "close" } }
            }
            form { class: "name-row", onsubmit: save_name,
                crate::ui::Field { label: "Seu nome", value: name(), on_input: move |v| name.set(v) }
                button { r#type: "submit", disabled: saving() || name().trim().is_empty() || name().trim() == me.person, if saving() { "Salvando…" } else { "Salvar" } }
            }
            p { class: "muted", small { "É como você aparece no menu e na saudação, em todas as lojas." } }
            if let Some(m) = saved() { p { class: "ok", role: "status", "{m}" } }
            if me.stores.len() > 1 {
                h3 { class: "eyebrow", "Trocar de loja" }
                for (id, name, role) in me.stores.clone() {
                    {
                        let current = id == me.tenant;
                        let busy = switching().as_deref() == Some(id.as_str());
                        let letter = name.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
                        let role_txt = if role == "owner" { "Dono" } else { "Funcionário" };
                        let id2 = id.clone();
                        rsx! {
                            button { key: "{id}", r#type: "button", class: if current { "store-option current" } else { "store-option" },
                                disabled: switching().is_some(), aria_current: if current { "true" } else { "false" },
                                onclick: move |_| select(id2.clone(), current),
                                span { class: "letter", "{letter}" }
                                span { class: "who", strong { "{name}" } small { "{role_txt}" } }
                                span { class: if busy { "icon spin" } else { "icon" }, aria_hidden: "true",
                                    if busy { "progress_activity" } else if current { "check_circle" } else { "chevron_right" } }
                            }
                        }
                    }
                }
                crate::ui::ErrorMsg { error: error() }
                p { class: "muted", small { "Cada loja tem os próprios dados e equipe. Ao trocar, o app recarrega na loja escolhida." } }
            }
        }
    }
}
