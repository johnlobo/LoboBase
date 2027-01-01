//! Vistas del panel; los formularios conservan las rutas y campos de gestión.
use crate::docker::App;
use crate::{escape, Config};
use axum::response::Html;

const STYLE: &str = include_str!("panel.css");
const SCRIPT: &str = include_str!("panel.js");

fn layout(sidebar: &str, account: &str, body: &str) -> Html<String> {
    Html(format!(r##"<!doctype html><html lang="es"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>LoboBase</title><link rel="icon" type="image/png" sizes="32x32" href="/assets/favicon-32.png"><link rel="shortcut icon" href="/favicon.ico"><style>{STYLE}</style></head><body><a class="skip" href="#contenido">Saltar al contenido</a><div class="shell"><aside><a class="brand" href="/"><img src="/assets/lobobase-192.png" width="40" height="40" alt="">LoboBase</a><p class="eyebrow">Workspace</p><nav aria-label="Administración"><a class="selected" href="/">Aplicaciones</a>{sidebar}</nav><p class="aside-foot">LoboBase<br><span class="muted">Administración de la suite</span></p></aside><div class="workspace"><header><a href="/">Workspace / Aplicaciones</a>{account}</header><main id="contenido">{body}</main></div></div><div id="operation-status" class="operation-status" role="status" aria-live="polite" aria-atomic="true" tabindex="-1" hidden><div class="operation-card"><span class="operation-spinner" aria-hidden="true"></span><p id="operation-label">Procesando…</p><p class="muted">Espera un momento antes de repetir la acción.</p><a href="/" data-loading-ignore>Ver aplicaciones</a></div></div><script>{SCRIPT}</script></body></html>"##))
}

pub(crate) fn authenticated(cfg: &Config, email: &str, csrf: &str, body: &str) -> Html<String> {
    let admin = format!("{}/admin", escape(&cfg.rauthy_public));
    let sidebar = if cfg.hide_native { String::new() } else { format!(r#"<a href="{admin}/users" target="_blank" rel="noopener">Usuarios ↗</a><a href="{admin}/groups" target="_blank" rel="noopener">Grupos ↗</a><a href="{admin}/clients" target="_blank" rel="noopener">Clientes OIDC ↗</a>"#) };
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

pub fn index(cfg: &Config, apps: Result<Vec<App>, String>, email: &str, csrf: &str, has_key: bool) -> Html<String> {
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
    let create = format!(r#"<section class="card create" id="crear"><h2>Nueva aplicación</h2><p class="muted">Crea una base de datos independiente y su grupo de usuarios, vacío y exigido para entrar.</p><form method="post" action="/apps"><label for="app-name">Nombre de la aplicación</label><div class="row"><input id="app-name" name="name" required autocapitalize="none" placeholder="mi-aplicacion" pattern="[A-Za-z][A-Za-z0-9\-]{{1,29}}" aria-describedby="name-help" title="De 2 a 30 letras sin acentos, números o guiones; empieza por letra"><input name="csrf" type="hidden" value="{}"><button class="primary">Crear aplicación</button></div><p class="hint" id="name-help">De 2 a 30 letras sin acentos, números o guiones, empezando por letra. Se guarda en minúsculas y tarda unos segundos.</p></form></section>"#, escape(csrf));
    let (state, issue, revoke) = if has_key {
        ("Hay una clave activa.", "Generar otra clave", r#"<button name="action" value="revoke">Revocar clave</button>"#)
    } else {
        ("No hay ninguna clave activa.", "Generar clave", "")
    };
    let platform = format!(r#"<section class="card create" id="plataforma"><h2>Clave de plataforma</h2><p class="muted">Permite listar y crear aplicaciones desde una herramienta o una IA. No sirve para borrar apps ni para administrar las que ya existen.</p><p class="notice">{state} Se muestra una sola vez; generar otra revoca la anterior.</p><form method="post" action="/plataforma/key"><input name="csrf" type="hidden" value="{}"><div class="actions"><button name="action" value="issue">{issue}</button>{revoke}</div></form></section>"#, escape(csrf));
    authenticated(cfg, email, csrf, &format!("{heading}{list}{create}{platform}"))
}

pub fn detail(cfg: &Config, app: &App, email: &str, csrf: &str) -> Html<String> {
    let name = escape(&app.name);
    let url = escape(&cfg.app_url(&app.name, app.port));
    let body = format!(r##"<a class="back" href="/">‹ Volver a aplicaciones</a><div class="heading"><div><h1>{name}</h1><p class="muted">PocketBase · Aplicación</p></div><div class="actions">{badge}{open_data}</div></div>{tabs}<div class="detail-grid"><div><section class="card" id="conexion"><h2>Conectar tu aplicación</h2><p class="muted">Usa esta URL con el SDK de PocketBase o la API REST.</p><label>URL pública</label><div class="endpoint"><code>{url}</code><button type="button" data-copy="endpoint" hidden>Copiar URL</button></div><span id="endpoint" hidden>{url}</span>{snippet}<button type="button" data-copy="example" hidden>Copiar ejemplo</button><span id="example" hidden>{example}</span></section><section class="card" id="claves"><h2>Clave de gestión</h2><p class="muted">Permite configurar solo esta app. Guarda la clave en <code>LOBOBASE_KEY</code> en el entorno de tu proyecto.</p><p class="notice">Por seguridad, las claves generadas no se pueden volver a consultar.</p><form method="post" action="/apps/{name}/key"><input name="csrf" type="hidden" value="{csrf}"><div class="actions"><button class="primary" name="action" value="issue">Generar clave</button><button name="action" value="revoke">Revocar clave</button></div></form><p class="hint">Generar otra clave revoca la anterior.</p></section></div><div><section class="card"><h2>Información de la app</h2><dl><dt>Nombre</dt><dd>{name}</dd><dt>Estado</dt><dd>{badge}</dd><dt>Motor</dt><dd>PocketBase</dd><dt>Cliente OIDC</dt><dd><code>app-{name}</code></dd></dl></section><section class="card"><h2>Accesos rápidos</h2><p class="muted">Administra los datos y comprueba el acceso de tus usuarios.</p><div class="quick-links">{open_pb}<a class="btn" href="{url}/" target="_blank" rel="noopener">Probar login ↗</a></div></section><section class="card danger-zone"><h2>Eliminar aplicación</h2><p class="muted">Elimina la aplicación, todos sus datos y ficheros y su login en Rauthy. No se puede deshacer.</p><a class="btn danger" href="/apps/{name}/delete">Borrar {name}</a></section></div></div><p id="copy-status" class="sr-only" role="status" aria-live="polite"></p>"##,
        tabs=tabs(&name, "conexion", cfg.hide_native), open_data=open_data(&url, cfg.hide_native), open_pb=open_pb(&url, cfg.hide_native), badge=badge(app), snippet=snippet(&cfg.app_url(&app.name, app.port)), csrf=escape(csrf),
        example=escape(&format!("import PocketBase from 'pocketbase';\n\nconst pb = new PocketBase('{}');\n\nawait pb.collection('users').authWithOAuth2({{ provider: 'oidc' }});", cfg.app_url(&app.name, app.port)))
    );
    authenticated(cfg, email, csrf, &body)
}

fn open_data(url: &str, hide: bool) -> String {
    if hide { String::new() } else { format!(r#"<a class="btn primary" href="{url}/_/" target="_blank" rel="noopener">Abrir datos ↗</a>"#) }
}

fn open_pb(url: &str, hide: bool) -> String {
    if hide { String::new() } else { format!(r#"<a class="btn" href="{url}/_/" target="_blank" rel="noopener">Abrir PocketBase ↗</a>"#) }
}

fn tabs(name: &str, current: &str, hide_native: bool) -> String {
    let items = [("conexion", "Conexión", ""), ("acceso", "Acceso", "/acceso"), ("usuarios", "Usuarios", "/usuarios"), ("apariencia", "Apariencia", "/apariencia"), ("colecciones", "Colecciones", "/colecciones"), ("registros", "Registros", "/registros"), ("actividad", "Actividad", "/actividad"), ("avanzado", "Avanzado", "/avanzado")];
    let links = items.iter().filter(|(id, ..)| !(hide_native && *id == "avanzado")).map(|(id, label, path)| {
        let aria = if *id == current { r#" aria-current="page""# } else { "" };
        format!(r#"<a href="/apps/{name}{path}"{aria}>{label}</a>"#)
    }).collect::<String>();
    format!(r#"<nav class="tabs" aria-label="Secciones de la aplicación">{links}</nav>"#)
}

pub(crate) fn app_header(cfg: &Config, app: &App, current: &str) -> String {
    let name = escape(&app.name);
    let url = escape(&cfg.app_url(&app.name, app.port));
    format!(r#"<a class="back" href="/">‹ Volver a aplicaciones</a><div class="heading"><div><h1>{name}</h1><p class="muted">PocketBase · Aplicación</p></div><div class="actions">{}{}</div></div>{}"#, badge(app), open_data(&url, cfg.hide_native), tabs(&name, current, cfg.hide_native))
}

/// Mensaje que aparece tras una acción: los éxitos llegan como código en la URL, nunca como texto.
pub fn flash(code: &str) -> Option<&'static str> {
    Some(match code {
        "add" => "Usuario añadido al grupo.",
        "remove" => "Usuario quitado del grupo.",
        "group" => "Restricción de grupo actualizada.",
        "redirects" => "Retornos actualizados.",
        "invited" => "Invitación enviada: el usuario recibirá un correo para fijar su contraseña.",
        "enabled" => "Cuenta reactivada.",
        "disabled" => "Cuenta desactivada.",
        "group-created" => "Grupo creado. Elígelo como grupo exigido o añádelo a quien deba entrar.",
        "group-created-set" => "Grupo creado y fijado como grupo exigido de la app.",
        "created" => "Registro creado.",
        "saved" => "Registro guardado.",
        "deleted" => "Registro borrado.",
        "look-identity" => "Nombre y dirección guardados.",
        "look-image" => "Imagen guardada.",
        "look-image-deleted" => "Imagen quitada.",
        "look-colors" => "Colores guardados.",
        "look-reset" => "Colores por defecto restaurados.",
        "schema" => "Esquema aplicado.",
        "schema-warn" => "Esquema aplicado. Hay reglas públicas: revísalas en la tabla.",
        _ => return None,
    })
}

fn date(seconds: Option<i64>) -> String {
    let Some(s) = seconds else { return "—".into() };
    // Días desde 1970 a fecha civil (algoritmo de Howard Hinnant).
    let z = s.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02}")
}

/// Correo en una sola línea; si no cabe se recorta y el texto completo queda en el título.
fn email_cell(email: &str) -> String {
    format!(r#"<td class="email" title="{0}">{0}</td>"#, escape(email))
}

fn option_users(users: &[Users]) -> String {
    users.iter().map(|u| format!(r#"<option value="{}">{}</option>"#, escape(&u.id), escape(&u.email))).collect()
}

type Users = crate::rauthy::User;

/// Notice: `(es_error, texto)`; el texto se escapa aquí.
pub fn acceso(
    cfg: &Config, app: &App, email: &str, csrf: &str,
    data: &Result<crate::rauthy::Access, String>, notice: Option<(bool, String)>,
) -> Html<String> {
    let name = escape(&app.name);
    let csrf_field = format!(r#"<input name="csrf" type="hidden" value="{}">"#, escape(csrf));
    let note = notice_html(notice);
    let body = match data {
        Err(e) => format!(r#"<div class="card danger" role="alert">{}</div>"#, escape(e)),
        Ok(a) => {
            let who = match &a.prefix {
                None => r#"<p class="notice danger" role="alert"><strong>Esta aplicación no tiene grupo.</strong> Cualquier usuario de Rauthy puede entrar.</p>"#.to_string(),
                Some(prefix) => {
                    let tables = if a.members.is_empty() {
                        format!("<p class=\"notice danger\">No existe ningún grupo que empiece por <code>{}</code>: nadie puede entrar.</p>", escape(prefix))
                    } else {
                        a.members.iter().map(|(group, users)| {
                            let rows = users.iter().map(|u| format!(
                                r#"<tr>{}<td>{}</td><td>{}</td><td><form method="post" action="/apps/{name}/acceso">{csrf_field}<input name="action" type="hidden" value="remove"><input name="group" type="hidden" value="{}"><input name="user" type="hidden" value="{}"><button>Quitar</button></form></td></tr>"#,
                                email_cell(&u.email), escape(&u.name), date(u.last_login), escape(&group.name), escape(&u.id))).collect::<String>();
                            let rows = if rows.is_empty() { r#"<tr><td colspan="4" class="muted">Sin miembros.</td></tr>"#.to_string() } else { rows };
                            format!(r#"<h3><code>{}</code></h3><div class="table-scroll"><table class="compact"><thead><tr><th>Correo</th><th>Nombre</th><th>Último acceso</th><th></th></tr></thead><tbody>{rows}</tbody></table></div>"#, escape(&group.name))
                        }).collect::<String>()
                    };
                    let groups = a.members.iter().map(|(g, _)| format!(r#"<option>{}</option>"#, escape(&g.name))).collect::<String>();
                    let add = if a.members.is_empty() || a.candidates.is_empty() {
                        r#"<p class="hint">No hay usuarios que añadir.</p>"#.to_string()
                    } else {
                        format!(r#"<form method="post" action="/apps/{name}/acceso" class="inline">{csrf_field}<input name="action" type="hidden" value="add"><label for="add-user">Usuario</label><select id="add-user" name="user">{}</select><label for="add-group">Grupo</label><select id="add-group" name="group">{groups}</select><button class="primary">Añadir</button></form>"#, option_users(&a.candidates))
                    };
                    format!(r#"<p class="muted">Grupo exigido: <code>{}</code>. Entran también los usuarios de grupos que empiezan igual.</p>{tables}{add}"#, escape(prefix))
                }
            };
            let current = a.prefix.as_deref().unwrap_or_default();
            let (restrict_checked, restrict_hint) = if a.prefix.is_none() {
                (" checked", "Esta app no tiene grupo exigido: al marcarlo, solo entrarán sus miembros.")
            } else {
                ("", "Marcarlo sustituye el grupo exigido actual.")
            };
            let known = a.groups.iter().map(|g| format!(r#"<option value="{}">"#, escape(&g.name))).collect::<String>();
            let base = cfg.app_url(&app.name, app.port);
            let own = [format!("{base}/"), format!("{base}/api/oauth2-redirect")];
            let extra = a.redirects.iter().filter(|u| !own.contains(u)).map(String::as_str).collect::<Vec<_>>().join("\n");
            format!(r#"<section class="card" id="acceso"><h2>Quién puede entrar</h2>{who}</section><div class="detail-grid even"><div><section class="card"><h2>Grupo exigido</h2><form method="post" action="/apps/{name}/acceso">{csrf_field}<input name="action" type="hidden" value="group"><label for="group">Prefijo de grupo</label><input id="group" name="group" list="known-groups" value="{}" maxlength="64" autocomplete="off"><datalist id="known-groups">{known}</datalist><p class="hint">Vacío quita la restricción: entraría cualquier usuario de Rauthy. Debe existir un grupo que empiece por este valor.</p><button class="primary">Guardar</button></form></section><section class="card"><h2>Crear grupo</h2><form method="post" action="/apps/{name}/acceso">{csrf_field}<input name="action" type="hidden" value="create-group"><label for="new-group">Nombre del grupo</label><input id="new-group" name="group" value="{name}-users" maxlength="64" autocomplete="off" required><label class="check"><input type="checkbox" name="restrict" value="1"{restrict_checked}> Exigirlo en esta app</label><p class="hint">Se crea vacío. Letras minúsculas, números y - _ / , : *. {restrict_hint}</p><button>Crear grupo</button></form></section></div><div><section class="card"><h2>Retornos</h2><form method="post" action="/apps/{name}/acceso">{csrf_field}<input name="action" type="hidden" value="redirects"><label for="redirects">Direcciones adicionales, una por línea</label><textarea id="redirects" name="redirects" rows="5" spellcheck="false">{}</textarea><p class="hint">Guardar <strong>sustituye</strong> esta lista. Siempre se conservan <code>{}</code> y <code>{}</code>. Solo HTTPS o http://localhost, sin comodines.</p><button class="primary">Guardar</button></form></section></div></div>"#, escape(current), escape(&extra), escape(&own[0]), escape(&own[1]))
        }
    };
    let page = format!("{}{note}{body}", app_header(cfg, app, "acceso"));
    authenticated(cfg, email, csrf, &page)
}

/// Entradas que muestra la pestaña Actividad.
pub const ACTIVITY_SHOWN: usize = 100;

fn when(seconds: i64) -> String {
    let (day, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    format!("{} {:02}:{:02}", date(Some(day * 86_400)), rest / 3600, rest % 3600 / 60)
}

pub fn actividad(cfg: &Config, app: &App, email: &str, csrf: &str, entries: &[crate::activity::Entry]) -> Html<String> {
    let rows = entries.iter().map(|e| {
        let result = if e.ok { r#"<span class="badge ok">Hecho</span>"# } else { r#"<span class="badge danger">Falló</span>"# };
        format!(r#"<tr><td>{} UTC</td><td class="email" title="{admin}">{admin}</td><td>{}</td><td class="cell" title="{target}">{target}</td><td>{result}</td></tr>"#,
            when(e.ts), escape(crate::activity::label(&e.action)), admin = escape(&e.admin), target = escape(&e.target))
    }).collect::<String>();
    let table = if rows.is_empty() {
        r#"<p class="muted">Todavía no hay actividad registrada para esta app.</p>"#.to_string()
    } else {
        format!(r#"<div class="table-scroll"><table class="compact"><thead><tr><th>Cuándo</th><th>Quién</th><th>Qué</th><th>Sobre</th><th>Resultado</th></tr></thead><tbody>{rows}</tbody></table></div>"#)
    };
    let body = format!(r#"{}<section class="card"><h2>Actividad</h2><p class="muted">Cambios hechos desde el panel y con la clave de gestión, los últimos {ACTIVITY_SHOWN}. No se guardan contenidos de registros, contraseñas ni claves.</p>{table}</section>"#, app_header(cfg, app, "actividad"));
    authenticated(cfg, email, csrf, &body)
}

/// Contraseña inicial recién creada. Se muestra una sola vez y la página no se guarda en caché.
pub fn credenciales(cfg: &Config, app: &App, admin: &str, csrf: &str, account: &str, password: &str) -> Html<String> {
    let name = escape(&app.name);
    let body = format!(r#"{}<section class="card"><h2>Cuenta creada</h2><p>Correo: <code>{}</code></p><p>Contraseña inicial: <code class="secret">{}</code></p><p class="notice danger" role="alert">Es la única vez que se muestra. Entrégala por un canal seguro y pide que la cambie en su cuenta de Rauthy. No queda guardada en el panel ni en Actividad.</p><div class="actions"><a class="btn primary" href="/apps/{name}/usuarios">Volver a Usuarios</a></div></section>"#,
        app_header(cfg, app, "usuarios"), escape(account), escape(password));
    authenticated(cfg, admin, csrf, &body)
}

pub fn avanzado(cfg: &Config, app: &App, email: &str, csrf: &str) -> Html<String> {
    let url = escape(&cfg.app_url(&app.name, app.port));
    let admin = escape(&cfg.rauthy_public);
    let body = format!(r#"{}<section class="card"><h2>Herramientas nativas</h2><p class="muted">Para depurar. Usan cuentas distintas de la del panel: el superusuario de PocketBase no se muestra y el panel crea uno temporal cuando lo necesita.</p><div class="quick-links"><a class="btn" href="{url}/_/" target="_blank" rel="noopener">PocketBase de esta app ↗</a><a class="btn" href="{admin}/admin/clients" target="_blank" rel="noopener">Clientes de Rauthy ↗</a></div></section>"#, app_header(cfg, app, "avanzado"));
    authenticated(cfg, email, csrf, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fechas_desde_marca_de_tiempo() {
        assert_eq!(date(None), "—");
        assert_eq!(date(Some(0)), "1970-01-01");
        assert_eq!(date(Some(1_797_458_548)), "2026-12-16");
        assert_eq!(date(Some(951_782_400)), "2000-02-29");
    }

    fn dir(truncated: bool) -> crate::rauthy::Directory {
        use crate::rauthy::{Detail, User};
        let d = |email: &str, enabled: bool, groups: &[&str]| Detail {
            user: User { id: email.into(), email: email.into(), name: String::new(), last_login: None },
            enabled, verified: true, roles: vec![], groups: groups.iter().map(|g| g.to_string()).collect(),
        };
        crate::rauthy::Directory {
            prefix: Some("x-users".into()),
            truncated,
            users: vec![d("ok@x.es", true, &["x-users"]), d("off@x.es", false, &["x-users"]), d("fuera@x.es", true, &["otro"])],
        }
    }

    fn app_user(email: &str) -> crate::pb::AppUser {
        crate::pb::AppUser { email: email.into(), created: "2026-12-16 10:00:00.000Z".into() }
    }

    #[test]
    fn cuentas_de_la_app_sin_acceso_con_su_motivo() {
        let list = [app_user("OK@x.es"), app_user("off@x.es"), app_user("fuera@x.es"), app_user("nadie@x.es")];
        let found = orphans(&dir(false), &list);
        let reasons: Vec<_> = found.iter().map(|(e, _, r)| (e.as_str(), *r)).collect();
        assert_eq!(reasons, [
            ("off@x.es", "Cuenta desactivada"),
            ("fuera@x.es", "Sin acceso por grupo"),
            ("nadie@x.es", "Sin cuenta en Rauthy"),
        ]);
        assert_eq!(found[0].1, "2026-12-16");
    }

    #[test]
    fn muchas_cuentas_sin_acceso_se_resumen() {
        let many: Vec<_> = (0..60).map(|i| app_user(&format!("c{i}@x.es"))).collect();
        let html = orphans_section(&dir(false), &Some(many));
        assert_eq!(html.matches("<tr>").count(), ORPHANS_SHOWN + 1, "cabecera más las filas mostradas");
        assert!(html.contains("y 10 más"));
        let few = orphans_section(&dir(false), &Some(vec![app_user("c@x.es")]));
        assert!(!few.contains("más"));
    }

    #[test]
    fn etiquetas_de_reglas() {
        assert_eq!(rule_label(&serde_json::Value::Null), ("bloqueada", ""));
        assert_eq!(rule_label(&serde_json::json!("")), ("pública", "state-off"));
        assert_eq!(rule_label(&serde_json::json!("@request.auth.id != ''")), ("con filtro", ""));
    }

    #[test]
    fn el_plan_escapa_nombres_y_filtros_y_avisa_de_reglas_publicas() {
        use crate::schema::{Change, Plan, RuleChange};
        let plan = Plan {
            unchanged: 1,
            changes: vec![Change {
                name: "<img>".into(), new: false, added: vec!["<b>".into()],
                rules: vec![RuleChange { rule: "listRule".into(), from: Some("a < b".into()), to: Some(String::new()) }],
                ..Default::default()
            }],
        };
        let html = plan_html(&plan, &["Regla <abierta>".to_string()], "demo", "", "{\"a\":\"<x>\"}");
        assert!(!html.contains("<img>") && !html.contains("<b>") && !html.contains("<x>") && !html.contains("<abierta>"));
        assert!(html.contains("&lt;img&gt;") && html.contains("a &lt; b") && html.contains(r#"class="state-off">pública"#));
        assert!(html.contains("1 sin cambios") && html.contains(r#"value="apply""#));
    }

    #[test]
    fn plan_vacio_no_ofrece_aplicar() {
        let html = plan_html(&crate::schema::Plan { changes: vec![], unchanged: 2 }, &[], "demo", "", "[]");
        assert!(html.contains("Sin cambios") && !html.contains("Aplicar"));
    }

    #[test]
    fn app_sin_lectura_avisa() {
        assert!(orphans_section(&dir(false), &None).contains("No se han podido leer"));
    }

    #[test]
    fn con_la_lista_truncada_no_se_acusa_de_falta_de_cuenta() {
        let found = orphans(&dir(true), &[app_user("nadie@x.es"), app_user("off@x.es")]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "off@x.es");
    }

    #[test]
    fn solo_hay_mensajes_para_codigos_conocidos() {
        assert!(flash("add").is_some());
        assert!(flash("<script>").is_none());
    }

    #[test]
    fn exito_en_verde_y_error_en_rojo() {
        let ok = notice_html(Some((false, "Hecho <b>".into())));
        assert!(ok.contains(r#"class="notice ok""#) && ok.contains("&lt;b&gt;"));
        let error = notice_html(Some((true, "Mal".into())));
        assert!(error.contains(r#"class="notice danger""#) && error.contains(r#"role="alert""#));
        assert_eq!(notice_html(None), "");
    }

    #[test]
    fn la_pestana_activa_se_marca() {
        let html = tabs("demo", "acceso", false);
        assert_eq!(html.matches("aria-current").count(), 1);
        assert!(html.contains(r#"href="/apps/demo/acceso" aria-current="page""#));
    }

    #[test]
    fn los_correos_se_escapan_en_el_selector() {
        let u = Users { id: "a1".into(), email: "<b>@x".into(), name: String::new(), last_login: None };
        let html = option_users(&[u]);
        assert!(html.contains("&lt;b&gt;@x") && !html.contains("<b>"));
    }
}

/// Mensaje tras una acción: verde si fue bien, rojo si falló. El texto se escapa aquí.
pub(crate) fn notice_html(notice: Option<(bool, String)>) -> String {
    notice.map(|(error, text)| {
        let (class, role) = if error { ("notice danger", "alert") } else { ("notice ok", "status") };
        format!(r#"<p class="{class}" role="{role}">{}</p>"#, escape(&text))
    }).unwrap_or_default()
}

pub fn usuarios(
    cfg: &Config, app: &App, email: &str, csrf: &str,
    data: &Result<crate::rauthy::Directory, String>, app_users: &Option<Vec<crate::pb::AppUser>>,
    notice: Option<(bool, String)>,
) -> Html<String> {
    use crate::rauthy::{can_disable, has_access, invitation_pending};
    let name = escape(&app.name);
    let csrf_field = format!(r#"<input name="csrf" type="hidden" value="{}">"#, escape(csrf));
    let body = match data {
        Err(e) => format!(r#"<div class="card danger" role="alert">{}</div>"#, escape(e)),
        Ok(d) => {
            let rows = d.users.iter().map(|u| {
                let (state, class) = if !u.enabled {
                    ("Desactivada", "state-off")
                } else if invitation_pending(u) {
                    ("Invitación pendiente", "state-wait")
                } else {
                    ("Activa", "state-ok")
                };
                let access = match (&d.prefix, has_access(&u.groups, d.prefix.as_deref())) {
                    (None, _) => "Todos (la app no tiene grupo)",
                    (_, true) => "Sí",
                    (_, false) => "No",
                };
                let action = if !u.enabled {
                    ("enable", "Reactivar")
                } else {
                    ("disable", "Desactivar")
                };
                let button = if u.enabled && can_disable(u, email).is_err() {
                    r#"<span class="muted">—</span>"#.to_string()
                } else {
                    format!(r#"<form method="post" action="/apps/{name}/usuarios">{csrf_field}<input name="action" type="hidden" value="{}"><input name="user" type="hidden" value="{}"><button>{}</button></form>"#, action.0, escape(&u.user.id), action.1)
                };
                let entered = match app_users {
                    None => "—",
                    Some(list) if list.iter().any(|p| p.email.eq_ignore_ascii_case(&u.user.email)) => "Sí",
                    Some(_) => "No",
                };
                format!(r#"<tr>{}<td>{}</td><td class="{class}">{state}</td><td>{access}</td><td>{entered}</td><td>{}</td><td>{button}</td></tr>"#,
                    email_cell(&u.user.email), escape(&u.user.name), date(u.user.last_login))
            }).collect::<String>();
            let rows = if rows.is_empty() { r#"<tr><td colspan="7" class="muted">Todavía no hay usuarios.</td></tr>"#.to_string() } else { rows };
            let more = if d.truncated { format!(r#"<p class="hint">Se muestran los primeros {} usuarios.</p>"#, crate::rauthy::DIRECTORY_LIMIT) } else { String::new() };
            let orphans = orphans_section(d, app_users);
            let (grant, grant_note) = if d.prefix.is_some() {
                (r#"<label class="check"><input type="checkbox" name="access" value="1" checked> Dar acceso a esta app</label>"#, "")
            } else {
                ("", r#"<p class="hint">Esta app no tiene grupo exigido: el usuario podrá entrar en cuanto fije su contraseña.</p>"#)
            };
            let grant_create = grant;
            format!(r#"<section class="card"><h2>Invitar</h2><form method="post" action="/apps/{name}/usuarios" class="inline">{csrf_field}<input name="action" type="hidden" value="invite"><label for="invite-email">Correo</label><input id="invite-email" name="email" type="email" required maxlength="254" autocomplete="off">{grant}<button class="primary">Invitar</button></form>{grant_note}<p class="hint">Rauthy envía un correo con un enlace para que la persona fije su contraseña.</p></section><section class="card"><h2>Crear con contraseña inicial</h2><p class="muted">Para quien no puede esperar al correo o no tiene acceso a él. El panel genera la contraseña y te la muestra <strong>una sola vez</strong>: entrégasela por un canal seguro.</p><form method="post" action="/apps/{name}/usuarios" class="inline">{csrf_field}<input name="action" type="hidden" value="create"><label for="create-email">Correo</label><input id="create-email" name="email" type="email" required maxlength="254" autocomplete="off">{grant_create}<button>Crear con contraseña</button></form><p class="hint">Con SMTP activo, Rauthy envía igualmente su aviso de alta. La contraseña caduca a los 180 días y la persona puede cambiarla en su cuenta de Rauthy.</p></section><section class="card"><h2>Usuarios de Rauthy</h2><p class="muted">Son los usuarios de todo el servidor, no solo de esta app. La columna Acceso indica si pueden entrar en <strong>{name}</strong>; se cambia en la pestaña <a href="/apps/{name}/acceso">Acceso</a>.</p><div class="table-scroll"><table class="compact"><thead><tr><th>Correo</th><th>Nombre</th><th>Estado</th><th>Acceso</th><th title="Ha entrado alguna vez en la app">En la app</th><th>Último acceso</th><th></th></tr></thead><tbody>{rows}</tbody></table></div>{more}<p class="hint">Desactivar una cuenta le impide entrar en <strong>todas</strong> las apps. No se puede desactivar a los administradores de Rauthy ni a tu propia cuenta.</p></section>{orphans}"#)
        }
    };
    let page = format!("{}{}{body}", app_header(cfg, app, "usuarios"), notice_html(notice));
    authenticated(cfg, email, csrf, &page)
}

/// Cuentas que existen en la app pero ya no deberían poder entrar, con el motivo.
pub fn orphans(d: &crate::rauthy::Directory, app_users: &[crate::pb::AppUser]) -> Vec<(String, String, &'static str)> {
    app_users.iter().filter_map(|p| {
        let reason = match d.users.iter().find(|u| u.user.email.eq_ignore_ascii_case(&p.email)) {
            // Con más usuarios de los que se detallan, no estar en la lista no prueba nada.
            None if d.truncated => return None,
            None => "Sin cuenta en Rauthy",
            Some(u) if !u.enabled => "Cuenta desactivada",
            Some(u) if !crate::rauthy::has_access(&u.groups, d.prefix.as_deref()) => "Sin acceso por grupo",
            Some(_) => return None,
        };
        Some((p.email.clone(), p.created.chars().take(10).collect(), reason))
    }).collect()
}

/// Filas que se muestran de las cuentas sin acceso; el resto se resume.
const ORPHANS_SHOWN: usize = 50;

fn orphans_section(d: &crate::rauthy::Directory, app_users: &Option<Vec<crate::pb::AppUser>>) -> String {
    let Some(list) = app_users else {
        return r#"<section class="card"><h2>Cuentas de la app</h2><p class="hint">No se han podido leer los usuarios de la app. Comprueba que está en marcha.</p></section>"#.to_string();
    };
    let found = orphans(d, list);
    let body = if found.is_empty() {
        r#"<p class="notice ok">Todas las cuentas de la app tienen cuenta activa y acceso en Rauthy.</p>"#.to_string()
    } else {
        let rows = found.iter().take(ORPHANS_SHOWN).map(|(email, created, reason)| format!(r#"<tr>{}<td>{created}</td><td class="state-off">{reason}</td></tr>"#, email_cell(email))).collect::<String>();
        let more = match found.len().saturating_sub(ORPHANS_SHOWN) {
            0 => String::new(),
            n => format!(r#"<p class="hint">Se muestran {ORPHANS_SHOWN}; y {n} más.</p>"#),
        };
        format!(r#"<p class="muted">Estas cuentas existen en la app pero ya no podrían volver a entrar con Rauthy. Sus datos siguen en la app.</p><div class="table-scroll"><table class="compact"><thead><tr><th>Correo</th><th>Creada</th><th>Motivo</th></tr></thead><tbody>{rows}</tbody></table></div>{more}"#)
    };
    format!(r#"<section class="card"><h2>Cuentas de la app</h2>{body}</section>"#)
}

/// Lo que muestra el editor de esquema.
pub struct SchemaState {
    /// Contenido del cuadro de texto.
    pub text: String,
    pub plan: Option<crate::schema::Plan>,
    pub warnings: Vec<String>,
}

/// `null` bloquea (solo superusuarios), `""` abre a cualquiera y un texto es un filtro.
fn rule_label(rule: &serde_json::Value) -> (&'static str, &'static str) {
    match rule {
        serde_json::Value::Null => ("bloqueada", ""),
        serde_json::Value::String(s) if s.is_empty() => ("pública", "state-off"),
        _ => ("con filtro", ""),
    }
}

fn rule_text(rule: &Option<String>) -> String {
    match rule {
        None => "bloqueada".into(),
        Some(s) if s.is_empty() => "<strong class=\"state-off\">pública</strong>".into(),
        Some(s) => format!("<code>{}</code>", escape(s)),
    }
}

fn plan_html(plan: &crate::schema::Plan, warnings: &[String], name: &str, csrf_field: &str, text: &str) -> String {
    let warn = warnings.iter().map(|w| format!(r#"<p class="notice danger" role="alert">{}</p>"#, escape(w))).collect::<String>();
    if plan.changes.is_empty() {
        return format!(r#"<section class="card"><h2>Plan de cambios</h2>{warn}<p class="notice ok">Sin cambios: el esquema ya coincide con el de la app.</p></section>"#);
    }
    let list = |label: &str, items: &[String]| if items.is_empty() { String::new() } else {
        format!("<li>{label}: {}</li>", items.iter().map(|i| format!("<code>{}</code>", escape(i))).collect::<Vec<_>>().join(", "))
    };
    let items = plan.changes.iter().map(|c| {
        let head = if c.new { format!("Colección nueva <strong>{}</strong>", escape(&c.name)) } else { format!("Colección <strong>{}</strong>", escape(&c.name)) };
        let rules = c.rules.iter().map(|r| format!("<li>Regla <code>{}</code>: {} → {}</li>", escape(&r.rule), rule_text(&r.from), rule_text(&r.to))).collect::<String>();
        format!("<li>{head}<ul>{}{}{}{rules}</ul></li>", list(if c.new { "Campos" } else { "Campos nuevos" }, &c.added), list("Campos modificados", &c.changed), list("Otros cambios", &c.other))
    }).collect::<String>();
    let same = if plan.unchanged > 0 { format!(r#"<p class="hint">{} sin cambios.</p>"#, plan.unchanged) } else { String::new() };
    format!(r#"<section class="card"><h2>Plan de cambios</h2>{warn}<ul class="plan">{items}</ul>{same}<form method="post" action="/apps/{name}/colecciones">{csrf_field}<input name="action" type="hidden" value="apply"><input name="schema" type="hidden" value="{}"><p class="hint">Se añade y se modifica lo indicado; las colecciones y campos que omitas se conservan, no se borra nada.</p><button class="primary">Aplicar</button></form></section>"#, escape(text))
}

pub fn colecciones(
    cfg: &Config, app: &App, email: &str, csrf: &str,
    data: &Result<Vec<serde_json::Value>, String>, state: &SchemaState, notice: Option<(bool, String)>,
) -> Html<String> {
    let name = escape(&app.name);
    let csrf_field = format!(r#"<input name="csrf" type="hidden" value="{}">"#, escape(csrf));
    let body = match data {
        Err(e) => format!(r#"<div class="card danger" role="alert">{}</div>"#, escape(e)),
        Ok(list) => {
            let rows = list.iter().map(|c| {
                let cell = |key: &str| { let (t, class) = rule_label(&c[key]); format!(r#"<td class="{class}">{t}</td>"#) };
                format!("<tr><td><strong>{}</strong></td><td>{}</td><td>{}</td>{}{}{}{}{}</tr>",
                    escape(c["name"].as_str().unwrap_or_default()), escape(c["type"].as_str().unwrap_or_default()),
                    c["fields"].as_array().map_or(0, Vec::len),
                    cell("listRule"), cell("viewRule"), cell("createRule"), cell("updateRule"), cell("deleteRule"))
            }).collect::<String>();
            let rows = if rows.is_empty() { r#"<tr><td colspan="8" class="muted">Todavía no hay colecciones.</td></tr>"#.to_string() } else { rows };
            format!(r#"<section class="card"><h2>Colecciones</h2><p class="muted">Reglas de acceso de cada colección: <em>bloqueada</em> solo permite a los superusuarios, <em>pública</em> permite a cualquiera, incluso sin entrar.</p><div class="table-scroll"><table class="compact"><thead><tr><th>Nombre</th><th>Tipo</th><th>Campos</th><th>Listar</th><th>Ver</th><th>Crear</th><th>Editar</th><th>Borrar</th></tr></thead><tbody>{rows}</tbody></table></div><p class="hint">No se muestran las colecciones del sistema ni <code>users</code>.</p></section>"#)
        }
    };
    let plan = state.plan.as_ref().map(|p| plan_html(p, &state.warnings, &name, &csrf_field, &state.text)).unwrap_or_default();
    let editor = format!(r#"<section class="card"><h2>Esquema</h2><form method="post" action="/apps/{name}/colecciones">{csrf_field}<input name="action" type="hidden" value="plan"><label for="schema">Esquema en JSON (formato de PocketBase 0.40.6)</label><textarea id="schema" name="schema" rows="18" spellcheck="false">{}</textarea><p class="hint">Primero se muestra un plan con lo que cambiaría; nada se aplica hasta que pulses Aplicar. No se borran colecciones ni campos.</p><button class="primary">Ver plan</button></form></section>"#, escape(&state.text));
    let page = format!("{}{}{body}{plan}{editor}", app_header(cfg, app, "colecciones"), notice_html(notice));
    authenticated(cfg, email, csrf, &page)
}
