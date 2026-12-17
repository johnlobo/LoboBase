//! Pantallas de la pestaña Registros.
use crate::docker::App;
use crate::records::{display, form_value, input_name, Col, Field};
use crate::views::{app_header, authenticated, notice_html};
use crate::{escape, Config};
use axum::response::Html;
use serde_json::Value;

const ADMIN_NOTE: &str = r#"<p class="notice">Actúas como administrador: las reglas de acceso de la colección no se aplican a lo que ves ni a lo que cambias aquí.</p>"#;

fn selector(app: &str, names: &[String], current: &str) -> String {
    let links = names.iter().map(|n| {
        let aria = if n == current { r#" aria-current="page""# } else { "" };
        format!(r#"<a href="/apps/{app}/registros/{0}"{aria}>{0}</a>"#, escape(n))
    }).collect::<String>();
    format!(r#"<nav class="pills" aria-label="Colecciones">{links}</nav>"#)
}

fn shell(cfg: &Config, app: &App, email: &str, csrf: &str, body: &str, notice: Option<(bool, String)>) -> Html<String> {
    let page = format!("{}{}{body}", app_header(cfg, app, "registros"), notice_html(notice));
    authenticated(cfg, email, csrf, &page)
}

/// Sin colecciones que mostrar, o error al leer la app.
pub fn empty(cfg: &Config, app: &App, email: &str, csrf: &str, error: Option<&str>) -> Html<String> {
    let name = escape(&app.name);
    let body = match error {
        Some(e) => format!(r#"<div class="card danger" role="alert">{}</div>"#, escape(e)),
        None => format!(r#"<section class="card"><h2>Registros</h2><p class="muted">Todavía no hay colecciones. Créalas en la pestaña <a href="/apps/{name}/colecciones">Colecciones</a>.</p></section>"#),
    };
    shell(cfg, app, email, csrf, &body, None)
}

#[allow(clippy::too_many_arguments)]
pub fn list(
    cfg: &Config, app: &App, email: &str, csrf: &str, names: &[String], col: &Col, page: &Value,
    q: &str, notice: Option<(bool, String)>,
) -> Html<String> {
    let name = escape(&app.name);
    let cname = escape(&col.name);
    let columns = col.columns();
    let head = columns.iter().map(|f| format!("<th>{}</th>", escape(&f.name))).collect::<String>();
    let rows = page["items"].as_array().into_iter().flatten().map(|r| {
        let id = r["id"].as_str().unwrap_or_default();
        let cells = columns.iter().map(|f| {
            let text = display(&r[f.name.as_str()]);
            format!(r#"<td class="cell" title="{0}">{0}</td>"#, escape(&text))
        }).collect::<String>();
        format!(r#"<tr><td><a href="/apps/{name}/registros/{cname}/{0}"><code>{0}</code></a></td>{cells}</tr>"#, escape(id))
    }).collect::<String>();
    let colspan = columns.len() + 1;
    let rows = if rows.is_empty() {
        let why = if q.trim().is_empty() { "Todavía no hay registros." } else { "Ningún registro coincide con la búsqueda." };
        format!(r#"<tr><td colspan="{colspan}" class="muted">{why}</td></tr>"#)
    } else { rows };
    let total = page["totalItems"].as_u64().unwrap_or(0);
    let pages = page["totalPages"].as_u64().unwrap_or(1).max(1);
    let current = page["page"].as_u64().unwrap_or(1);
    let qs = if q.trim().is_empty() { String::new() } else { format!("&q={}", crate::records::encode(q)) };
    let nav = format!(
        r#"<div class="pager"><span class="muted">Página {current} de {pages} · {total} registros</span>{}{}</div>"#,
        if current > 1 { format!(r#"<a class="btn" href="/apps/{name}/registros/{cname}?page={}{qs}">‹ Anterior</a>"#, current - 1) } else { String::new() },
        if current < pages { format!(r#"<a class="btn" href="/apps/{name}/registros/{cname}?page={}{qs}">Siguiente ›</a>"#, current + 1) } else { String::new() },
    );
    let new = if col.writable() { format!(r#"<a class="btn primary" href="/apps/{name}/registros/{cname}/nuevo">Nuevo registro</a>"#) } else { String::new() };
    let kind_note = if col.writable() { String::new() } else { format!(r#"<p class="hint">Colección de tipo <code>{}</code>: solo lectura.</p>"#, escape(&col.kind)) };
    let search = format!(r#"<form method="get" action="/apps/{name}/registros/{cname}" class="inline search"><label for="q">Buscar</label><input id="q" name="q" value="{}" maxlength="100" autocomplete="off"><button>Buscar</button>{}</form>"#,
        escape(q), if q.trim().is_empty() { String::new() } else { format!(r#"<a href="/apps/{name}/registros/{cname}">Quitar filtro</a>"#) });
    let body = format!(r#"{}{ADMIN_NOTE}<section class="card"><div class="heading"><h2>{cname}</h2><div class="actions">{new}</div></div>{search}<div class="table-scroll"><table class="compact"><thead><tr><th>id</th>{head}</tr></thead><tbody>{rows}</tbody></table></div>{nav}{kind_note}</section>"#, selector(&name, names, &col.name));
    shell(cfg, app, email, csrf, &body, notice)
}

fn control(f: &Field, value: &Value, posted: Option<&[(String, String)]>) -> String {
    let n = escape(&input_name(&f.name));
    let id = format!("f-{}", escape(&f.name));
    let req = if f.required { " required" } else { "" };
    let posted_values: Vec<&str> = posted.map(|p| p.iter().filter(|(k, _)| *k == input_name(&f.name)).map(|(_, v)| v.as_str()).collect()).unwrap_or_default();
    let text = || -> String { if posted.is_some() { posted_values.first().copied().unwrap_or("").to_string() } else { form_value(value) } };
    match f.kind.as_str() {
        "bool" => {
            let on = if posted.is_some() { !posted_values.is_empty() } else { value.as_bool().unwrap_or(false) };
            format!(r#"<label class="check"><input id="{id}" type="checkbox" name="{n}" value="on"{}> {}</label>"#, if on { " checked" } else { "" }, escape(&f.name))
        }
        "editor" | "json" | "geoPoint" => format!(r#"<label for="{id}">{}</label><textarea id="{id}" name="{n}" rows="6" spellcheck="false"{req}>{}</textarea>"#, label(f), escape(&text())),
        "select" => {
            let chosen: Vec<String> = if posted.is_some() { posted_values.iter().map(|s| s.to_string()).collect() } else {
                match value { Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(), Value::String(s) if !s.is_empty() => vec![s.clone()], _ => vec![] }
            };
            let options = f.values.iter().map(|v| format!(r#"<option value="{0}"{1}>{0}</option>"#, escape(v), if chosen.contains(v) { " selected" } else { "" })).collect::<String>();
            if f.multiple {
                format!(r#"<label for="{id}">{}</label><select id="{id}" name="{n}" multiple size="{}">{options}</select><p class="hint">Mantén Ctrl o Cmd para elegir varios.</p>"#, label(f), f.values.len().clamp(2, 6))
            } else {
                format!(r#"<label for="{id}">{}</label><select id="{id}" name="{n}"><option value=""></option>{options}</select>"#, label(f))
            }
        }
        "number" => format!(r#"<label for="{id}">{}</label><input id="{id}" type="number" step="any" name="{n}" value="{}"{req}>"#, label(f), escape(&text())),
        "email" | "url" => format!(r#"<label for="{id}">{}</label><input id="{id}" type="{}" name="{n}" value="{}"{req}>"#, label(f), f.kind, escape(&text())),
        "relation" => format!(r#"<label for="{id}">{}</label><input id="{id}" name="{n}" value="{}"{req}><p class="hint">Id del registro relacionado{}.</p>"#, label(f), escape(&text()), if f.multiple { "; varios, separados por comas" } else { "" }),
        "date" => format!(r#"<label for="{id}">{}</label><input id="{id}" name="{n}" value="{}"{req} placeholder="2026-12-31 23:59:59.000Z"><p class="hint">Formato AAAA-MM-DD hh:mm:ss.sssZ (UTC).</p>"#, label(f), escape(&text())),
        _ => format!(r#"<label for="{id}">{}</label><input id="{id}" name="{n}" value="{}"{req}>"#, label(f), escape(&text())),
    }
}

fn label(f: &Field) -> String {
    let star = if f.required { " <span class=\"muted\">(obligatorio)</span>" } else { "" };
    format!("{} <span class=\"muted\">{}</span>{star}", escape(&f.name), escape(&f.kind))
}

/// Formulario de alta (`record` = `None`) o edición. Con `posted` se conserva lo escrito tras un error.
#[allow(clippy::too_many_arguments)]
pub fn form(
    cfg: &Config, app: &App, email: &str, csrf: &str, names: &[String], col: &Col, record: Option<&Value>,
    posted: Option<&[(String, String)]>, notice: Option<(bool, String)>,
) -> Html<String> {
    let name = escape(&app.name);
    let cname = escape(&col.name);
    let csrf_field = format!(r#"<input name="csrf" type="hidden" value="{}">"#, escape(csrf));
    let null = Value::Null;
    let controls = col.editable().map(|f| {
        let value = record.map_or(&null, |r| &r[f.name.as_str()]);
        format!("<div class=\"field\">{}</div>", control(f, value, posted))
    }).collect::<String>();
    let readonly = record.map(|r| {
        let items = col.fields.iter().filter(|f| !f.hidden && f.kind != "password" && !editable_or_system_hidden(f)).map(|f| {
            format!("<dt>{}</dt><dd>{}</dd>", escape(&f.name), escape(&display(&r[f.name.as_str()])))
        }).collect::<String>();
        if items.is_empty() { String::new() } else { format!(r#"<h3>Datos de solo lectura</h3><dl class="info">{items}</dl><p class="hint">Los archivos no se editan desde el panel todavía.</p>"#) }
    }).unwrap_or_default();
    let (title, action, id_field, delete) = match record {
        Some(r) => {
            let id = r["id"].as_str().unwrap_or_default();
            let updated = if col.has("updated") { format!(r#"<input name="_updated" type="hidden" value="{}">"#, escape(r["updated"].as_str().unwrap_or_default())) } else { String::new() };
            (format!("Registro <code>{}</code>", escape(id)), format!("/apps/{name}/registros/{cname}/{}", escape(id)), updated,
             format!(r#"<a class="btn danger" href="/apps/{name}/registros/{cname}/{}/borrar">Borrar</a>"#, escape(id)))
        }
        None => ("Nuevo registro".to_string(), format!("/apps/{name}/registros/{cname}"), String::new(), String::new()),
    };
    let body = if controls.is_empty() {
        r#"<section class="card"><p class="muted">Esta colección no tiene campos que se puedan editar desde el panel.</p></section>"#.to_string()
    } else {
        format!(r#"{ADMIN_NOTE}<section class="card"><h2>{title}</h2><form method="post" action="{action}" class="record">{csrf_field}{id_field}<input name="action" type="hidden" value="save">{controls}<div class="actions"><button class="primary">Guardar</button><a class="btn" href="/apps/{name}/registros/{cname}">Cancelar</a>{delete}</div></form>{readonly}</section>"#)
    };
    let full = format!("{}{body}", selector(&name, names, &col.name));
    shell(cfg, app, email, csrf, &full, notice)
}

/// Campos que el formulario ya cubre y no hace falta repetir como solo lectura.
fn editable_or_system_hidden(f: &Field) -> bool {
    !f.system && crate::records::editable_kind(&f.kind)
}

pub fn confirm_delete(cfg: &Config, app: &App, email: &str, csrf: &str, col: &Col, record: &Value) -> Html<String> {
    let name = escape(&app.name);
    let cname = escape(&col.name);
    let id = escape(record["id"].as_str().unwrap_or_default());
    let summary = col.columns().iter().take(3).map(|f| format!("<dt>{}</dt><dd>{}</dd>", escape(&f.name), escape(&display(&record[f.name.as_str()])))).collect::<String>();
    let body = format!(r#"<section class="card danger-zone"><h2>Borrar el registro <code>{id}</code></h2><dl class="info">{summary}</dl><p class="muted">Se elimina de <strong>{cname}</strong> y no se puede deshacer. Los registros que lo referencian pueden verse afectados.</p><form method="post" action="/apps/{name}/registros/{cname}/{id}/borrar"><input name="csrf" type="hidden" value="{}"><div class="actions"><button class="danger">Borrar definitivamente</button><a class="btn" href="/apps/{name}/registros/{cname}/{id}">Cancelar</a></div></form></section>"#, escape(csrf));
    shell(cfg, app, email, csrf, &body, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn col() -> Col {
        Col::parse(&json!({"name":"notas","type":"base","fields":[
            {"name":"id","type":"text","system":true},
            {"name":"titulo","type":"text","required":true},
            {"name":"hecho","type":"bool"},
            {"name":"estado","type":"select","values":["a","b"],"maxSelect":1},
            {"name":"tags","type":"select","values":["x","y","z"],"maxSelect":3},
            {"name":"extra","type":"json"},
            {"name":"adjunto","type":"file"},
            {"name":"created","type":"autodate"}
        ]}))
    }

    fn field<'a>(c: &'a Col, n: &str) -> &'a Field {
        c.fields.iter().find(|f| f.name == n).unwrap()
    }

    #[test]
    fn los_controles_escapan_valores() {
        let c = col();
        let html = control(field(&c, "titulo"), &json!("\"><script>x</script>"), None);
        assert!(!html.contains("<script>") && html.contains("&quot;&gt;&lt;script&gt;"));
        assert!(html.contains(" required"));
    }

    #[test]
    fn controles_segun_el_tipo() {
        let c = col();
        assert!(control(field(&c, "hecho"), &json!(true), None).contains("type=\"checkbox\"") && control(field(&c, "hecho"), &json!(true), None).contains(" checked"));
        assert!(!control(field(&c, "hecho"), &json!(false), None).contains(" checked"));
        assert!(control(field(&c, "estado"), &json!("b"), None).contains(r#"<option value="b" selected>"#));
        let multi = control(field(&c, "tags"), &json!(["x", "z"]), None);
        assert!(multi.contains(" multiple") && multi.contains(r#"value="x" selected"#) && multi.contains(r#"value="z" selected"#) && !multi.contains(r#"value="y" selected"#));
        assert!(control(field(&c, "extra"), &json!({"a": 1}), None).contains("<textarea"));
    }

    #[test]
    fn tras_un_error_se_conserva_lo_escrito() {
        let c = col();
        let posted = vec![("f_titulo".to_string(), "lo que escribí".to_string()), ("f_tags".to_string(), "y".to_string())];
        assert!(control(field(&c, "titulo"), &json!("viejo"), Some(&posted)).contains("lo que escribí"));
        assert!(control(field(&c, "hecho"), &json!(true), Some(&posted)).contains("type=\"checkbox\"") && !control(field(&c, "hecho"), &json!(true), Some(&posted)).contains(" checked"));
        assert!(control(field(&c, "tags"), &json!(["x"]), Some(&posted)).contains(r#"value="y" selected"#));
    }

    #[test]
    fn el_resumen_de_borrado_solo_muestra_pocos_campos() {
        assert_eq!(col().columns().iter().take(3).count(), 3);
        assert!(!editable_or_system_hidden(field(&col(), "adjunto")) && !editable_or_system_hidden(field(&col(), "created")));
        assert!(editable_or_system_hidden(field(&col(), "titulo")));
        assert!(!editable_or_system_hidden(field(&col(), "id")), "id es del sistema y se muestra como solo lectura");
    }

    #[test]
    fn el_selector_marca_la_coleccion_actual_y_escapa() {
        let html = selector("demo", &["a".to_string(), "<b>".to_string()], "a");
        assert_eq!(html.matches("aria-current").count(), 1);
        assert!(html.contains("&lt;b&gt;") && !html.contains("<b>"));
    }
}
