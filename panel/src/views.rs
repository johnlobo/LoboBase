//! HTML del panel, sin JavaScript; identidad gráfica servida por branding.
use crate::docker::App;
use crate::{escape, Config};
use axum::response::Html;

const STYLE: &str = r#"
:root{--bg:#f5f6f8;--card:#fff;--text:#1b1f27;--muted:#667085;--line:#e4e7ec;--accent:#3b5bdb;--on-accent:#fff;--ok:#12805c;--danger:#c4314b;--code:#f0f2f5}
@media(prefers-color-scheme:dark){:root{--bg:#0f1218;--card:#181c25;--text:#e8eaf0;--muted:#98a1b3;--line:#2a303c;--accent:#7c95ff;--on-accent:#0f1218;--ok:#45c99a;--danger:#ff7b8f;--code:#10141b}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--text);font:15px/1.5 system-ui,sans-serif}
main,header{max-width:46rem;margin:0 auto;padding:0 1rem}
header{display:flex;flex-wrap:wrap;gap:.5rem 1rem;align-items:center;justify-content:space-between;padding-top:1.5rem;padding-bottom:1rem}
header>a{font-size:1.35rem;font-weight:700;color:var(--text);text-decoration:none}
.brand{display:inline-flex;align-items:center;gap:.75rem;min-width:0}
.brand img{width:48px;height:48px;display:block;border-radius:14px;flex-shrink:0}
.brand-copy{display:flex;flex-direction:column;gap:.1rem;line-height:1.25}
.brand-copy strong{font-size:1.4rem;letter-spacing:-.04em}
.brand-copy small{font-size:.76rem;font-weight:400;color:var(--muted);letter-spacing:0}
header{border-bottom:1px solid var(--line);margin-bottom:1.25rem;padding-bottom:1.25rem}
nav{display:flex;flex-wrap:wrap;gap:.9rem;align-items:center;color:var(--muted);font-size:.9rem}
h2{font-size:1.05rem;margin:1.5rem 0 .6rem}
a{color:var(--accent)}
.card{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:1rem 1.1rem;margin-bottom:.8rem;overflow-wrap:anywhere}
.title{display:flex;gap:.6rem;align-items:center;justify-content:space-between}
.title strong{font-size:1.1rem}
.pill{font-size:.78rem;color:var(--muted);white-space:nowrap}
.pill::before{content:"";display:inline-block;width:.55rem;height:.55rem;border-radius:50%;background:var(--danger);margin-right:.35rem}
.pill.up::before{background:var(--ok)}
.url{color:var(--muted);font-size:.9rem}
.actions{display:flex;flex-wrap:wrap;gap:.5rem;margin-top:.8rem;align-items:center}
.btn,button{font:inherit;font-size:.88rem;padding:.35rem .85rem;border-radius:8px;border:1px solid var(--line);background:var(--card);color:var(--text);cursor:pointer;text-decoration:none;white-space:nowrap}
.btn:hover,button:hover{border-color:var(--accent)}
.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent);font-weight:600}
.danger{color:var(--danger)}
.push{margin-left:auto}
input[type=text],input:not([type]){font:inherit;width:100%;padding:.45rem .7rem;border-radius:8px;border:1px solid var(--line);background:var(--bg);color:var(--text)}
.row{display:flex;gap:.5rem}
.hint{color:var(--muted);font-size:.82rem;margin:.45rem 0 0}
summary{cursor:pointer;color:var(--muted);font-size:.88rem;margin-top:.8rem}
pre,code{background:var(--code);border-radius:6px;font-size:.84rem}
code{padding:.1rem .35rem}
pre{padding:.8rem;overflow-x:auto;white-space:pre}
form{margin:0}
"#;

fn layout(nav: &str, body: &str) -> Html<String> {
    Html(format!(
        "<!doctype html><html lang=es><meta charset=utf-8>\
         <meta name=viewport content=\"width=device-width,initial-scale=1\">\
         <meta name=color-scheme content=\"light dark\"><title>LoboBase</title>\
         <link rel=icon type=image/png sizes=32x32 href=/assets/favicon-32.png>\
         <link rel=\"shortcut icon\" href=/favicon.ico><style>{STYLE}</style>\
         <header><a class=brand href=/ aria-label=\"LoboBase, inicio\">\
         <img src=/assets/lobobase-192.png alt=\"\" width=48 height=48>\
         <span class=brand-copy><strong>LoboBase</strong><small>Identidad y datos, bajo tu control</small></span>\
         </a>{nav}</header><main>{body}</main></html>"
    ))
}

/// Página sencilla: un mensaje o un formulario suelto.
pub fn page(body: &str) -> Html<String> {
    layout("", &format!("<div class=card>{body}</div>"))
}

/// Cómo conectar una web con la base de datos de una app.
pub fn snippet(url: &str) -> String {
    let code = format!(
        "// npm install pocketbase\n\
         import PocketBase from 'pocketbase';\n\n\
         const pb = new PocketBase('{url}');\n\
         await pb.collection('users').authWithOAuth2({{ provider: 'oidc' }});"
    );
    format!("<pre>{}</pre>", escape(&code))
}

fn app_card(cfg: &Config, app: &App, csrf: &str) -> String {
    let url = cfg.app_url(&app.name, app.port);
    let (class, state) = if app.status.starts_with("Up") { ("pill up", "En marcha") } else { ("pill", "Parada") };
    format!(
        "<article class=card><div class=title><strong>{name}</strong>\
         <span class=\"{class}\" title=\"{status}\">{state}</span></div>\
         <div class=url>{url}</div>\
         <div class=actions>\
         <a class=\"btn primary\" href=\"{url}/_/\" target=_blank rel=noopener>Datos</a>\
         <a class=btn href=\"{url}/\" target=_blank rel=noopener>Probar login</a>\
         <a class=\"btn danger push\" href=\"/apps/{name}/delete\">Borrar</a></div>\
         <details><summary>Clave de gestión</summary>\
         <p class=hint>Permite configurar solo esta app. Generar otra revoca la anterior.</p>\
         <form method=post action=/apps/{name}/key>\
         <input name=csrf type=hidden value={csrf}>\
         <button name=action value=issue>Generar clave</button> <button name=action value=revoke>Revocar clave</button></form></details>\
         <details><summary>Conectar tu web</summary>{snippet}\
         <p class=hint>Cliente en Rauthy: <code>app-{name}</code></p></details></article>",
        name = escape(&app.name),
        status = escape(&app.status),
        snippet = snippet(&url),
        url = escape(&url),
    )
}

pub fn index(cfg: &Config, apps: Result<Vec<App>, String>, email: &str, csrf: &str) -> Html<String> {
    let admin = format!("{}/admin", escape(&cfg.rauthy_public));
    let nav = format!(
        "<nav><a href=\"{admin}/users\" target=_blank rel=noopener>Usuarios</a>\
         <a href=\"{admin}/groups\" target=_blank rel=noopener>Grupos</a>\
         <a href=\"{admin}/clients\" target=_blank rel=noopener>Clientes</a>\
         <span>{}</span>\
         <form method=post action=/logout><input name=csrf type=hidden value={csrf}><button>Salir</button></form></nav>",
        escape(email)
    );
    let list = match apps {
        Ok(apps) if apps.is_empty() => "<div class=card>Todavía no hay apps. Crea la primera abajo.</div>".into(),
        Ok(mut apps) => {
            apps.sort_by(|a, b| a.name.cmp(&b.name));
            apps.iter().map(|a| app_card(cfg, a, csrf)).collect::<String>()
        }
        Err(e) => format!("<div class=\"card danger\">{}</div>", escape(&e)),
    };
    layout(
        &nav,
        &format!(
            "<h2>Apps</h2>{list}<h2>Crear app</h2><form class=card method=post action=/apps>\
             <div class=row><input name=name required autocapitalize=none placeholder=\"nombre de la app\" \
             aria-label=\"Nombre de la app\" pattern=\"[A-Za-z][A-Za-z0-9\\-]{{1,29}}\" \
             title=\"De 2 a 30 letras sin acentos, números o guiones; empieza por letra\">\
             <input name=csrf type=hidden value={csrf}><button class=primary>Crear</button></div>\
             <p class=hint>De 2 a 30 letras sin acentos, números o guiones, empezando por letra. \
             Se guarda en minúsculas y tarda unos segundos.</p></form>"
        ),
    )
}
