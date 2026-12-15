//! Vistas del panel; los formularios conservan las rutas y campos de gestión.
use crate::docker::App;
use crate::{escape, Config};
use axum::response::Html;

const STYLE: &str = include_str!("panel.css");
const SCRIPT: &str = include_str!("panel.js");

fn layout(sidebar: &str, account: &str, body: &str) -> Html<String> {
    Html(format!(r##"<!doctype html><html lang="es"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>LoboBase</title><link rel="icon" type="image/png" sizes="32x32" href="/assets/favicon-32.png"><link rel="shortcut icon" href="/favicon.ico"><style>{STYLE}</style></head><body><a class="skip" href="#contenido">Saltar al contenido</a><div class="shell"><aside><a class="brand" href="/"><img src="/assets/lobobase-192.png" width="40" height="40" alt="">LoboBase</a><p class="eyebrow">Workspace</p><nav aria-label="Administración"><a class="selected" href="/">Aplicaciones</a>{sidebar}</nav><p class="aside-foot">LoboBase<br><span class="muted">Administración de la suite</span></p></aside><div class="workspace"><header><a href="/">Workspace / Aplicaciones</a>{account}</header><main id="contenido">{body}</main></div></div><script>{SCRIPT}</script></body></html>"##))
}

fn authenticated(cfg: &Config, email: &str, csrf: &str, body: &str) -> Html<String> {
    let admin = format!("{}/admin", escape(&cfg.rauthy_public));
    let sidebar = format!(r#"<a href="{admin}/users" target="_blank" rel="noopener">Usuarios ↗</a><a href="{admin}/groups" target="_blank" rel="noopener">Grupos ↗</a><a href="{admin}/clients" target="_blank" rel="noopener">Clientes OIDC ↗</a>"#);
    let account = format!(r#"<div class="account"><span>{}</span><form method="post" action="/logout"><input name="csrf" type="hidden" value="{}"><button>Salir</button></form></div>"#, escape(email), escape(csrf));
    layout(&sidebar, &account, body)
}

pub fn page(body: &str) -> Html<String> {
    layout("", "", &format!("<div class=message><div class=card>{body}</div></div>"))
}

pub fn snippet(url: &str) -> String {
    let code = format!("// npm install pocketbase\nimport PocketBase from 'pocketbase';\n\nconst pb = new PocketBase('{url}');\n\nawait pb.collection('users').authWithOAuth2({{ provider: 'oidc' }});");
    format!("<pre>{}</pre>", escape(&code))
}

fn badge(app: &App) -> String {
    let (class, state) = if app.status.starts_with("Up") { ("up", "En marcha") } else { ("down", "Parada") };
    format!(r#"<span class="badge {class}" title="{}">{state}</span>"#, escape(&app.status))
}

pub fn index(cfg: &Config, apps: Result<Vec<App>, String>, email: &str, csrf: &str) -> Html<String> {
    let heading = r##"<div class="heading"><div><h1>Aplicaciones</h1><p class="muted">Todas tus apps, en una vista de trabajo.</p></div><a class="btn primary" href="#crear">+ Nueva app</a></div>"##;
    let list = match apps {
        Ok(mut apps) => {
            apps.sort_by(|a, b| a.name.cmp(&b.name));
            let total = apps.len();
            let up = apps.iter().filter(|a| a.status.starts_with("Up")).count();
            let rows = apps.iter().map(|app| {
                let name = escape(&app.name);
                let url = escape(&cfg.app_url(&app.name, app.port));
                let state = if app.status.starts_with("Up") { "up" } else { "down" };
                format!(r#"<tr data-app="{name}" data-state="{state}"><td><div class="app-identity"><span class="app-icon" aria-hidden="true">{initial}</span><div><a class="app-name" href="/apps/{name}">{name}</a><div class="url">{url}</div></div></div></td><td>{badge}</td><td><div class="actions"><a class="btn" href="{url}/_/" target="_blank" rel="noopener">Datos ↗</a><a class="btn" href="/apps/{name}">Administrar</a></div></td></tr>"#, initial=escape(&app.name.chars().take(2).collect::<String>().to_uppercase()), badge=badge(app))
            }).collect::<String>();
            let empty = if total == 0 { "Todavía no hay apps. Crea la primera abajo." } else { "No hay aplicaciones con estos filtros." };
            format!(r#"<div class="stats"><div class="card"><span>Aplicaciones</span><strong>{total}</strong></div><div class="card"><span>En marcha</span><strong>{up}</strong></div><div class="card"><span>Paradas</span><strong>{down}</strong></div></div><div class="toolbar" id="list-controls" hidden><label class="search"><span class="sr-only">Buscar aplicaciones</span><input id="search" type="search" placeholder="Buscar por nombre…"></label><label><span class="sr-only">Estado</span><select id="status"><option value="all">Todos los estados</option><option value="up">En marcha</option><option value="down">Paradas</option></select></label><button id="sort" type="button">Nombre A–Z</button></div><div class="panel"><div class="table-scroll"><table><caption class="sr-only">Aplicaciones de LoboBase</caption><thead><tr><th scope="col">Aplicación</th><th scope="col">Estado</th><th scope="col">Acciones</th></tr></thead><tbody id="app-rows">{rows}</tbody></table></div><p id="empty" class="empty" {empty_hidden}>{empty}</p><div class="pagination" id="pagination" hidden><span id="count" role="status" aria-live="polite"></span><div><button id="prev" type="button">Anterior</button><button id="next" type="button">Siguiente</button></div></div></div>"#, down=total-up, empty_hidden=if total == 0 { "" } else { "hidden" })
        }
        Err(e) => format!(r#"<div class="card danger" role="alert">{}</div>"#, escape(&e)),
    };
    let create = format!(r#"<section class="card create" id="crear"><h2>Nueva aplicación</h2><p class="muted">Crea una base de datos independiente con su propio acceso.</p><form method="post" action="/apps"><label for="app-name">Nombre de la aplicación</label><div class="row"><input id="app-name" name="name" required autocapitalize="none" placeholder="mi-aplicacion" pattern="[A-Za-z][A-Za-z0-9\-]{{1,29}}" aria-describedby="name-help" title="De 2 a 30 letras sin acentos, números o guiones; empieza por letra"><input name="csrf" type="hidden" value="{}"><button class="primary">Crear aplicación</button></div><p class="hint" id="name-help">De 2 a 30 letras sin acentos, números o guiones, empezando por letra. Se guarda en minúsculas y tarda unos segundos.</p></form></section>"#, escape(csrf));
    authenticated(cfg, email, csrf, &format!("{heading}{list}{create}"))
}

pub fn detail(cfg: &Config, app: &App, email: &str, csrf: &str) -> Html<String> {
    let name = escape(&app.name);
    let url = escape(&cfg.app_url(&app.name, app.port));
    let body = format!(r##"<a class="back" href="/">‹ Volver a aplicaciones</a><div class="heading"><div><h1>{name}</h1><p class="muted">PocketBase · Aplicación</p></div><div class="actions">{badge}<a class="btn primary" href="{url}/_/" target="_blank" rel="noopener">Abrir datos ↗</a></div></div><nav class="tabs" aria-label="Secciones de la aplicación"><a href="#conexion">Conexión</a><a href="#claves">Claves y acceso</a></nav><div class="detail-grid"><div><section class="card" id="conexion"><h2>Conectar tu aplicación</h2><p class="muted">Usa esta URL con el SDK de PocketBase o la API REST.</p><label>URL pública</label><div class="endpoint"><code>{url}</code><button type="button" data-copy="endpoint" hidden>Copiar URL</button></div><span id="endpoint" hidden>{url}</span>{snippet}<button type="button" data-copy="example" hidden>Copiar ejemplo</button><span id="example" hidden>{example}</span></section><section class="card" id="claves"><h2>Clave de gestión</h2><p class="muted">Permite configurar solo esta app. Guarda la clave en <code>LOBOBASE_KEY</code> en el entorno de tu proyecto.</p><p class="notice">Por seguridad, las claves generadas no se pueden volver a consultar.</p><form method="post" action="/apps/{name}/key"><input name="csrf" type="hidden" value="{csrf}"><div class="actions"><button class="primary" name="action" value="issue">Generar clave</button><button name="action" value="revoke">Revocar clave</button></div></form><p class="hint">Generar otra clave revoca la anterior.</p></section></div><div><section class="card"><h2>Información de la app</h2><dl><dt>Nombre</dt><dd>{name}</dd><dt>Estado</dt><dd>{badge}</dd><dt>Motor</dt><dd>PocketBase</dd><dt>Cliente OIDC</dt><dd><code>app-{name}</code></dd></dl></section><section class="card"><h2>Accesos rápidos</h2><p class="muted">Administra los datos y comprueba el acceso de tus usuarios.</p><div class="quick-links"><a class="btn" href="{url}/_/" target="_blank" rel="noopener">Abrir PocketBase ↗</a><a class="btn" href="{url}/" target="_blank" rel="noopener">Probar login ↗</a></div></section><section class="card danger-zone"><h2>Eliminar aplicación</h2><p class="muted">Elimina la aplicación, todos sus datos y ficheros y su login en Rauthy. No se puede deshacer.</p><a class="btn danger" href="/apps/{name}/delete">Borrar {name}</a></section></div></div><p id="copy-status" class="sr-only" role="status" aria-live="polite"></p>"##,
        badge=badge(app), snippet=snippet(&cfg.app_url(&app.name, app.port)), csrf=escape(csrf),
        example=escape(&format!("import PocketBase from 'pocketbase';\n\nconst pb = new PocketBase('{}');\n\nawait pb.collection('users').authWithOAuth2({{ provider: 'oidc' }});", cfg.app_url(&app.name, app.port)))
    );
    authenticated(cfg, email, csrf, &body)
}
