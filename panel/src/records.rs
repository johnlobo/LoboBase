//! Registros de las colecciones de una app: lógica pura (formularios, filtros, valores) y llamadas
//! a PocketBase con la sesión reutilizable. El panel actúa como superusuario: las reglas de acceso
//! de la colección no se aplican a lo que se ve ni a lo que se cambia aquí.
use crate::{api::Error, pb, Config};
use serde_json::{json, Map, Value};

pub const PAGE_SIZE: usize = 25;
/// Columnas de datos (sin contar `id`) que muestra la tabla.
pub const COLUMNS: usize = 5;
const TEXT_LIMIT: usize = 80;

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub kind: String,
    pub required: bool,
    pub system: bool,
    pub hidden: bool,
    /// Valores de un `select`.
    pub values: Vec<String>,
    /// Más de uno en `select`, `relation` o `file`.
    pub multiple: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Col {
    pub name: String,
    pub kind: String,
    pub fields: Vec<Field>,
}

impl Col {
    pub fn parse(c: &Value) -> Col {
        let fields = c["fields"].as_array().into_iter().flatten().map(|f| Field {
            name: f["name"].as_str().unwrap_or_default().to_string(),
            kind: f["type"].as_str().unwrap_or_default().to_string(),
            required: f["required"].as_bool().unwrap_or(false),
            system: f["system"].as_bool().unwrap_or(false),
            hidden: f["hidden"].as_bool().unwrap_or(false),
            values: f["values"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect(),
            multiple: f["maxSelect"].as_u64().unwrap_or(1) > 1,
        });
        Col { name: c["name"].as_str().unwrap_or_default().to_string(), kind: c["type"].as_str().unwrap_or_default().to_string(), fields: fields.collect() }
    }

    /// Solo las colecciones `base` se editan desde el panel; `view` y `auth` son de lectura.
    pub fn writable(&self) -> bool {
        self.kind == "base"
    }

    pub fn has(&self, name: &str) -> bool {
        self.fields.iter().any(|f| f.name == name && f.kind == "autodate")
    }

    /// Campos que el usuario puede editar con un formulario.
    pub fn editable(&self) -> impl Iterator<Item = &Field> {
        self.fields.iter().filter(|f| !f.system && !f.hidden && editable_kind(&f.kind))
    }

    /// Campos que se muestran como columna: `id` primero, y luego los visibles que no son pesados.
    pub fn columns(&self) -> Vec<&Field> {
        self.fields.iter().filter(|f| !f.hidden && f.kind != "password" && f.kind != "editor" && f.name != "id").take(COLUMNS).collect()
    }

    /// Orden por defecto: el más reciente primero, si la colección guarda la fecha de creación.
    pub fn default_sort(&self) -> Option<&'static str> {
        self.has("created").then_some("-created")
    }
}

pub fn editable_kind(kind: &str) -> bool {
    matches!(kind, "text" | "email" | "url" | "editor" | "number" | "bool" | "date" | "select" | "relation" | "json" | "geoPoint")
}

/// Colección con nombre válido de PocketBase (letras, números y `_`).
pub fn valid_collection(name: &str) -> bool {
    (1..=100).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Identificador de registro: PocketBase admite 1 a 100 caracteres alfanuméricos, `_` y `-`.
pub fn valid_record_id(id: &str) -> bool {
    (1..=100).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Nombre del control de formulario de un campo. Solo se aceptan campos que existen en el esquema.
pub fn input_name(field: &str) -> String {
    format!("f_{field}")
}

fn values_of<'a>(form: &'a [(String, String)], key: &str) -> Vec<&'a str> {
    form.iter().filter(|(k, _)| k == key).map(|(_, v)| v.as_str()).collect()
}

/// Convierte el formulario en el cuerpo del registro. Ignora todo lo que no sea un campo editable del
/// esquema: no se puede enviar `id`, campos del sistema ni campos ocultos.
pub fn to_body(col: &Col, form: &[(String, String)]) -> Result<Value, String> {
    let mut body = Map::new();
    for f in col.editable() {
        let values = values_of(form, &input_name(&f.name));
        let first = values.first().copied().unwrap_or("").trim();
        let value = match f.kind.as_str() {
            "bool" => json!(!values.is_empty()),
            "number" => {
                if first.is_empty() {
                    Value::Null
                } else if let Ok(n) = first.parse::<i64>() {
                    json!(n)
                } else {
                    let n: f64 = first.parse().map_err(|_| format!("{}: número no válido.", f.name))?;
                    serde_json::Number::from_f64(n).map(Value::Number).ok_or_else(|| format!("{}: número no válido.", f.name))?
                }
            }
            "json" | "geoPoint" => {
                if first.is_empty() {
                    Value::Null
                } else {
                    serde_json::from_str(first).map_err(|_| format!("{}: JSON no válido.", f.name))?
                }
            }
            "select" if f.multiple => json!(values.iter().filter(|v| !v.is_empty()).collect::<Vec<_>>()),
            "relation" if f.multiple => json!(first.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>()),
            // Solo el texto largo conserva sus espacios y saltos de línea; el resto se recorta.
            "editor" => json!(values.first().copied().unwrap_or("")),
            _ => json!(first),
        };
        body.insert(f.name.clone(), value);
    }
    Ok(Value::Object(body))
}

fn filter_literal(q: &str) -> String {
    let clean: String = q.chars().filter(|c| !c.is_control()).collect();
    format!("\"{}\"", clean.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Filtro de búsqueda simple sobre los campos de texto de la colección.
pub fn search_filter(col: &Col, q: &str) -> Option<String> {
    let q = q.trim();
    if q.is_empty() {
        return None;
    }
    let lit = filter_literal(q);
    let parts: Vec<String> = col.fields.iter()
        .filter(|f| !f.hidden && matches!(f.kind.as_str(), "text" | "email" | "url"))
        .map(|f| format!("{} ~ {lit}", f.name))
        .collect();
    (!parts.is_empty()).then(|| format!("({})", parts.join(" || ")))
}

/// Valor para mostrar en una celda: una línea, recortada.
pub fn display(value: &Value) -> String {
    let text = match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(a) if a.iter().all(Value::is_string) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    };
    let one_line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if one_line.chars().count() > TEXT_LIMIT {
        format!("{}…", one_line.chars().take(TEXT_LIMIT).collect::<String>())
    } else {
        one_line
    }
}

/// Texto de un campo para precargar un formulario.
pub fn form_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(a) if a.iter().all(Value::is_string) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        Value::Bool(_) | Value::Number(_) => value.to_string(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

/// Mensajes de validación de PocketBase (`data.campo.message`) en una sola línea.
pub fn validation_message(body: &Value) -> String {
    let fields: Vec<String> = body["data"].as_object().into_iter().flatten()
        .filter_map(|(field, v)| v["message"].as_str().map(|m| format!("{field}: {m}")))
        .collect();
    if fields.is_empty() {
        body["message"].as_str().filter(|m| !m.is_empty()).unwrap_or("PocketBase ha rechazado los datos.").to_string()
    } else {
        fields.join("; ")
    }
}

/// Una llamada a PocketBase con el token de la sesión. `Ok(Err(texto))` es un rechazo del usuario
/// (datos no válidos o registro inexistente): no cierra la sesión. El resto de fallos, sí.
pub async fn call(
    cfg: &Config, session: &pb::Session, method: reqwest::Method, path: &str, body: Option<&Value>,
) -> Result<Result<Value, String>, Error> {
    let mut req = cfg.http.request(method, format!("{}{path}", session.api)).header("Authorization", &session.token);
    if let Some(body) = body {
        req = req.json(body);
    }
    let response = req.send().await.map_err(|_| Error::upstream())?;
    let status = response.status();
    let raw = response.bytes().await.map_err(|_| Error::upstream())?;
    let json: Value = if raw.is_empty() { Value::Null } else { serde_json::from_slice(&raw).unwrap_or(Value::Null) };
    match status.as_u16() {
        200..=299 => Ok(Ok(json)),
        400 => Ok(Err(validation_message(&json))),
        404 => Ok(Err("No existe la colección o el registro.".to_string())),
        _ => Err(Error::upstream()),
    }
}

pub fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Lee la colección y comprueba que el panel puede mostrarla.
pub async fn collection(cfg: &Config, session: &pb::Session, name: &str) -> Result<Result<Value, String>, Error> {
    let value = match call(cfg, session, reqwest::Method::GET, &format!("/collections/{name}"), None).await? {
        Ok(v) => v,
        Err(_) => return Ok(Err("No existe la colección.".to_string())),
    };
    if crate::schema::protected(&value) {
        return Ok(Err("Esta colección no se puede ver desde el panel.".to_string()));
    }
    Ok(Ok(value))
}

/// Resultado de una operación para las pantallas: datos o un mensaje para el usuario.
pub fn invalid(message: &str) -> Value {
    json!({"invalid": message})
}


// ---------------------------------------------------------------------------------------------
// Manejadores HTTP. Las operaciones con PocketBase van por `pb::pooled`, que toma el candado de
// gestión: no se llaman teniéndolo ya.
// ---------------------------------------------------------------------------------------------

use crate::{auth, docker, find_app, key_form_error, same_origin, views};
use axum::{
    extract::{Form, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use std::sync::Arc;

type Url = Path<(String, String)>;

#[derive(serde::Deserialize)]
pub struct ListQuery {
    page: Option<u64>,
    q: Option<String>,
    ok: Option<String>,
}

fn no_store() -> [(header::HeaderName, &'static str); 1] {
    [(header::CACHE_CONTROL, "no-store")]
}

async fn context(cfg: &Config, headers: &HeaderMap, name: &str) -> Result<(docker::App, auth::Session), Response> {
    let Some(session) = auth::session(cfg, headers) else {
        return Err(Redirect::to("/login").into_response());
    };
    find_app(cfg, name).await.map(|app| (app, session))
}

fn message_page(status: StatusCode, app: &str, text: &str) -> Response {
    (status, no_store(), crate::page(&format!("<p>{}</p><p><a href=\"/apps/{}/registros\">Volver a registros</a></p>", escape_text(text), escape_text(app)))).into_response()
}

fn escape_text(s: &str) -> String {
    crate::escape(s)
}

/// Nombres de las colecciones que el panel puede mostrar.
async fn collection_names(cfg: &Config, s: &pb::Session) -> Result<Vec<String>, Error> {
    let all = pb::collections(cfg, s).await?;
    Ok(all.iter().filter(|c| !crate::schema::protected(c)).filter_map(|c| c["name"].as_str().map(String::from)).collect())
}

/// Datos de la tabla: colección, una página de registros y la lista de colecciones.
async fn fetch_list(cfg: &Config, s: &pb::Session, col: &str, page: u64, q: &str) -> Result<Value, Error> {
    let raw = match collection(cfg, s, col).await? {
        Ok(v) => v,
        Err(m) => return Ok(invalid(&m)),
    };
    let def = Col::parse(&raw);
    let mut path = format!("/collections/{col}/records?page={page}&perPage={PAGE_SIZE}");
    if let Some(sort) = def.default_sort() {
        path.push_str(&format!("&sort={}", encode(sort)));
    }
    if let Some(filter) = search_filter(&def, q) {
        path.push_str(&format!("&filter={}", encode(&filter)));
    }
    let records = match call(cfg, s, reqwest::Method::GET, &path, None).await? {
        Ok(v) => v,
        Err(m) => return Ok(invalid(&m)),
    };
    Ok(json!({"collection": raw, "records": records, "names": collection_names(cfg, s).await?}))
}

/// Colección, un registro (si se pide) y la lista de colecciones.
async fn fetch_one(cfg: &Config, s: &pb::Session, col: &str, id: Option<&str>) -> Result<Value, Error> {
    let raw = match collection(cfg, s, col).await? {
        Ok(v) => v,
        Err(m) => return Ok(invalid(&m)),
    };
    let record = match id {
        Some(id) => match call(cfg, s, reqwest::Method::GET, &format!("/collections/{col}/records/{id}"), None).await? {
            Ok(v) => v,
            Err(m) => return Ok(invalid(&m)),
        },
        None => Value::Null,
    };
    Ok(json!({"collection": raw, "record": record, "names": collection_names(cfg, s).await?}))
}

fn names_of(v: &Value) -> Vec<String> {
    v["names"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect()
}

pub async fn index(State(cfg): State<Arc<Config>>, headers: HeaderMap, Path(name): Path<String>) -> Response {
    let (app, session) = match context(&cfg, &headers, &name).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let names = pb::pooled(&cfg, &app, |s| {
        let cfg = &*cfg;
        async move { Ok(json!(collection_names(cfg, &s).await?)) }
    }).await;
    match names {
        Err(_) => (StatusCode::BAD_GATEWAY, no_store(), crate::recordviews::empty(&cfg, &app, &session.email, &session.csrf, Some("No se pudo leer la app. Comprueba que está en marcha."))).into_response(),
        Ok(v) => match v.as_array().and_then(|a| a.first()).and_then(Value::as_str) {
            Some(first) => Redirect::to(&format!("/apps/{}/registros/{first}", app.name)).into_response(),
            None => (no_store(), crate::recordviews::empty(&cfg, &app, &session.email, &session.csrf, None)).into_response(),
        },
    }
}

pub async fn list(State(cfg): State<Arc<Config>>, headers: HeaderMap, Path((name, col)): Url, Query(query): Query<ListQuery>) -> Response {
    let (app, session) = match context(&cfg, &headers, &name).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if !valid_collection(&col) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let page = query.page.unwrap_or(1).clamp(1, 100_000);
    let q: String = query.q.unwrap_or_default().chars().take(100).collect();
    let result = pb::pooled(&cfg, &app, |s| {
        let (cfg, col, q) = (&*cfg, &col, &q);
        async move { fetch_list(cfg, &s, col, page, q).await }
    }).await;
    let value = match result {
        Ok(v) => v,
        Err(_) => return message_page(StatusCode::BAD_GATEWAY, &app.name, "No se pudo leer la app. Comprueba que está en marcha."),
    };
    if let Some(m) = value["invalid"].as_str() {
        return message_page(StatusCode::NOT_FOUND, &app.name, m);
    }
    let notice = query.ok.as_deref().and_then(views::flash).map(|m| (false, m.to_string()));
    let def = Col::parse(&value["collection"]);
    (no_store(), crate::recordviews::list(&cfg, &app, &session.email, &session.csrf, &names_of(&value), &def, &value["records"], &q, notice)).into_response()
}

async fn show_form(cfg: &Config, headers: &HeaderMap, name: &str, col: &str, id: Option<&str>) -> Response {
    let (app, session) = match context(cfg, headers, name).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if !valid_collection(col) || id.is_some_and(|i| !valid_record_id(i)) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let result = pb::pooled(cfg, &app, |s| async move { fetch_one(cfg, &s, col, id).await }).await;
    let value = match result {
        Ok(v) => v,
        Err(_) => return message_page(StatusCode::BAD_GATEWAY, &app.name, "No se pudo leer la app. Comprueba que está en marcha."),
    };
    if let Some(m) = value["invalid"].as_str() {
        return message_page(StatusCode::NOT_FOUND, &app.name, m);
    }
    let def = Col::parse(&value["collection"]);
    if !def.writable() && id.is_none() {
        return message_page(StatusCode::BAD_REQUEST, &app.name, "Esta colección es de solo lectura.");
    }
    let record = id.map(|_| &value["record"]);
    (no_store(), crate::recordviews::form(cfg, &app, &session.email, &session.csrf, &names_of(&value), &def, record, None, None)).into_response()
}

pub async fn new_form(State(cfg): State<Arc<Config>>, headers: HeaderMap, Path((name, col)): Url) -> Response {
    show_form(&cfg, &headers, &name, &col, None).await
}

pub async fn edit_form(State(cfg): State<Arc<Config>>, headers: HeaderMap, Path((name, col, id)): Path<(String, String, String)>) -> Response {
    show_form(&cfg, &headers, &name, &col, Some(&id)).await
}

fn take(form: &[(String, String)], key: &str) -> String {
    form.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).unwrap_or_default()
}

/// Comprobación común de los formularios que cambian algo.
fn guard(cfg: &Config, headers: &HeaderMap, form: &[(String, String)]) -> Result<auth::Session, Response> {
    let session = auth::session(cfg, headers);
    match key_form_error(session.as_ref().map(|s| s.csrf.as_str()), &take(form, "csrf"), same_origin(headers)) {
        Ok(()) => Ok(session.expect("key_form_error exige sesión")),
        Err(message) => Err((StatusCode::FORBIDDEN, no_store(), crate::page(message)).into_response()),
    }
}

fn audit(cfg: &Config, app: &str, action: &str, col: &str, id: &str, admin: &str, ok: bool) {
    let target = if id.is_empty() { col.to_string() } else { format!("{col}/{id}") };
    cfg.activity.record(admin, app, &format!("registro-{action}"), &target, ok);
}

/// Vuelve a mostrar el formulario con lo escrito y el motivo del rechazo.
#[allow(clippy::too_many_arguments)]
async fn reject(cfg: &Config, app: &docker::App, session: &auth::Session, col: &str, id: Option<&str>, form: &[(String, String)], message: &str) -> Response {
    let result = pb::pooled(cfg, app, |s| async move { fetch_one(cfg, &s, col, id).await }).await;
    let Ok(value) = result else {
        return message_page(StatusCode::BAD_GATEWAY, &app.name, message);
    };
    if value["invalid"].as_str().is_some() {
        return message_page(StatusCode::BAD_REQUEST, &app.name, message);
    }
    let def = Col::parse(&value["collection"]);
    let record = id.map(|_| &value["record"]);
    (StatusCode::BAD_REQUEST, no_store(), crate::recordviews::form(cfg, app, &session.email, &session.csrf, &names_of(&value), &def, record, Some(form), Some((true, message.to_string())))).into_response()
}

pub async fn create(State(cfg): State<Arc<Config>>, headers: HeaderMap, Path((name, col)): Url, Form(form): Form<Vec<(String, String)>>) -> Response {
    let session = match guard(&cfg, &headers, &form) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let (app, _) = match context(&cfg, &headers, &name).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if !valid_collection(&col) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let result = pb::pooled(&cfg, &app, |s| {
        let (cfg, col, form) = (&*cfg, &col, &form);
        async move {
            let raw = match collection(cfg, &s, col).await? {
                Ok(v) => v,
                Err(m) => return Ok(invalid(&m)),
            };
            let def = Col::parse(&raw);
            if !def.writable() {
                return Ok(invalid("Esta colección es de solo lectura."));
            }
            let body = match to_body(&def, form) {
                Ok(b) => b,
                Err(m) => return Ok(invalid(&m)),
            };
            match call(cfg, &s, reqwest::Method::POST, &format!("/collections/{col}/records"), Some(&body)).await? {
                Ok(r) => Ok(json!({"id": r["id"]})),
                Err(m) => Ok(invalid(&m)),
            }
        }
    }).await;
    match result {
        Err(_) => {
            audit(&cfg, &app.name, "crear", &col, "", &session.email, false);
            message_page(StatusCode::BAD_GATEWAY, &app.name, "No se pudo completar la operación con la app.")
        }
        Ok(v) => match v["invalid"].as_str() {
            Some(m) => {
                audit(&cfg, &app.name, "crear", &col, "", &session.email, false);
                reject(&cfg, &app, &session, &col, None, &form, m).await
            }
            None => {
                audit(&cfg, &app.name, "crear", &col, v["id"].as_str().unwrap_or_default(), &session.email, true);
                Redirect::to(&format!("/apps/{}/registros/{col}?ok=created", app.name)).into_response()
            }
        },
    }
}

pub async fn update(State(cfg): State<Arc<Config>>, headers: HeaderMap, Path((name, col, id)): Path<(String, String, String)>, Form(form): Form<Vec<(String, String)>>) -> Response {
    let session = match guard(&cfg, &headers, &form) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let (app, _) = match context(&cfg, &headers, &name).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if !valid_collection(&col) || !valid_record_id(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let seen = take(&form, "_updated");
    let result = pb::pooled(&cfg, &app, |s| {
        let (cfg, col, id, form, seen) = (&*cfg, &col, &id, &form, &seen);
        async move {
            let raw = match collection(cfg, &s, col).await? {
                Ok(v) => v,
                Err(m) => return Ok(invalid(&m)),
            };
            let def = Col::parse(&raw);
            if !def.writable() {
                return Ok(invalid("Esta colección es de solo lectura."));
            }
            let path = format!("/collections/{col}/records/{id}");
            // Detecta una edición hecha por otra persona desde que se abrió el formulario.
            if def.has("updated") && !seen.is_empty() {
                let current = match call(cfg, &s, reqwest::Method::GET, &path, None).await? {
                    Ok(v) => v,
                    Err(m) => return Ok(invalid(&m)),
                };
                if current["updated"].as_str() != Some(seen.as_str()) {
                    return Ok(invalid("El registro ha cambiado desde que abriste el formulario. Recárgalo para ver los cambios y vuelve a intentarlo."));
                }
            }
            let body = match to_body(&def, form) {
                Ok(b) => b,
                Err(m) => return Ok(invalid(&m)),
            };
            match call(cfg, &s, reqwest::Method::PATCH, &path, Some(&body)).await? {
                Ok(_) => Ok(json!({"ok": true})),
                Err(m) => Ok(invalid(&m)),
            }
        }
    }).await;
    match result {
        Err(_) => {
            audit(&cfg, &app.name, "editar", &col, &id, &session.email, false);
            message_page(StatusCode::BAD_GATEWAY, &app.name, "No se pudo completar la operación con la app.")
        }
        Ok(v) => match v["invalid"].as_str() {
            Some(m) => {
                audit(&cfg, &app.name, "editar", &col, &id, &session.email, false);
                reject(&cfg, &app, &session, &col, Some(&id), &form, m).await
            }
            None => {
                audit(&cfg, &app.name, "editar", &col, &id, &session.email, true);
                Redirect::to(&format!("/apps/{}/registros/{col}?ok=saved", app.name)).into_response()
            }
        },
    }
}

pub async fn confirm_delete(State(cfg): State<Arc<Config>>, headers: HeaderMap, Path((name, col, id)): Path<(String, String, String)>) -> Response {
    let (app, session) = match context(&cfg, &headers, &name).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if !valid_collection(&col) || !valid_record_id(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let result = pb::pooled(&cfg, &app, |s| {
        let (cfg, col, id) = (&*cfg, &col, &id);
        async move { fetch_one(cfg, &s, col, Some(id)).await }
    }).await;
    let value = match result {
        Ok(v) => v,
        Err(_) => return message_page(StatusCode::BAD_GATEWAY, &app.name, "No se pudo leer la app. Comprueba que está en marcha."),
    };
    if let Some(m) = value["invalid"].as_str() {
        return message_page(StatusCode::NOT_FOUND, &app.name, m);
    }
    let def = Col::parse(&value["collection"]);
    if !def.writable() {
        return message_page(StatusCode::BAD_REQUEST, &app.name, "Esta colección es de solo lectura.");
    }
    (no_store(), crate::recordviews::confirm_delete(&cfg, &app, &session.email, &session.csrf, &def, &value["record"])).into_response()
}

pub async fn delete(State(cfg): State<Arc<Config>>, headers: HeaderMap, Path((name, col, id)): Path<(String, String, String)>, Form(form): Form<Vec<(String, String)>>) -> Response {
    let session = match guard(&cfg, &headers, &form) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let (app, _) = match context(&cfg, &headers, &name).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if !valid_collection(&col) || !valid_record_id(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let result = pb::pooled(&cfg, &app, |s| {
        let (cfg, col, id) = (&*cfg, &col, &id);
        async move {
            let raw = match collection(cfg, &s, col).await? {
                Ok(v) => v,
                Err(m) => return Ok(invalid(&m)),
            };
            if !Col::parse(&raw).writable() {
                return Ok(invalid("Esta colección es de solo lectura."));
            }
            match call(cfg, &s, reqwest::Method::DELETE, &format!("/collections/{col}/records/{id}"), None).await? {
                Ok(_) => Ok(json!({"ok": true})),
                Err(m) => Ok(invalid(&m)),
            }
        }
    }).await;
    let ok = matches!(&result, Ok(v) if v["invalid"].is_null());
    audit(&cfg, &app.name, "borrar", &col, &id, &session.email, ok);
    match result {
        Err(_) => message_page(StatusCode::BAD_GATEWAY, &app.name, "No se pudo completar la operación con la app."),
        Ok(v) => match v["invalid"].as_str() {
            Some(m) => message_page(StatusCode::BAD_REQUEST, &app.name, m),
            None => Redirect::to(&format!("/apps/{}/registros/{col}?ok=deleted", app.name)).into_response(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col() -> Col {
        Col::parse(&json!({"name":"notas","type":"base","fields":[
            {"id":"i","name":"id","type":"text","system":true,"primaryKey":true},
            {"name":"titulo","type":"text","required":true},
            {"name":"cuerpo","type":"editor"},
            {"name":"horas","type":"number"},
            {"name":"hecho","type":"bool"},
            {"name":"estado","type":"select","values":["a","b","c"],"maxSelect":1},
            {"name":"etiquetas","type":"select","values":["x","y"],"maxSelect":3},
            {"name":"padre","type":"relation","maxSelect":1},
            {"name":"amigos","type":"relation","maxSelect":9},
            {"name":"extra","type":"json"},
            {"name":"secreto","type":"text","hidden":true},
            {"name":"clave","type":"password"},
            {"name":"adjunto","type":"file"},
            {"name":"created","type":"autodate"}
        ]}))
    }

    fn form(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn el_formulario_solo_envia_campos_editables_del_esquema() {
        let body = to_body(&col(), &form(&[
            ("f_titulo", "Hola"), ("f_id", "robado"), ("f_secreto", "x"), ("f_clave", "x"), ("f_created", "2000"),
            ("f_adjunto", "x"), ("f_inventado", "x"), ("csrf", "x"), ("action", "save"),
        ])).unwrap();
        let keys: Vec<&str> = body.as_object().unwrap().keys().map(String::as_str).collect();
        for k in ["titulo", "cuerpo", "horas", "hecho", "estado", "etiquetas", "padre", "amigos", "extra"] {
            assert!(keys.contains(&k), "{k}");
        }
        for k in ["id", "secreto", "clave", "created", "adjunto", "inventado", "csrf", "action"] {
            assert!(!keys.contains(&k), "{k} no debe viajar");
        }
        assert_eq!(body["titulo"], "Hola");
    }

    #[test]
    fn tipos_de_los_valores() {
        let body = to_body(&col(), &form(&[
            ("f_titulo", "  t  "), ("f_cuerpo", "  a\nb "), ("f_horas", "2.5"), ("f_hecho", "on"),
            ("f_estado", "b"), ("f_etiquetas", "x"), ("f_etiquetas", "y"), ("f_etiquetas", ""),
            ("f_padre", " abc "), ("f_amigos", "a1, b2 ,, c3"), ("f_extra", "{\"k\": [1,2]}"),
        ])).unwrap();
        assert_eq!(body["titulo"], "t");
        assert_eq!(body["cuerpo"], "  a\nb ", "el texto largo conserva espacios y saltos");
        assert_eq!(body["horas"], 2.5);
        assert_eq!(body["hecho"], true);
        assert_eq!(body["estado"], "b");
        assert_eq!(body["etiquetas"], json!(["x", "y"]));
        assert_eq!(body["padre"], "abc");
        assert_eq!(body["amigos"], json!(["a1", "b2", "c3"]));
        assert_eq!(body["extra"], json!({"k": [1, 2]}));
    }

    #[test]
    fn vacios_y_casilla_sin_marcar() {
        let body = to_body(&col(), &form(&[("f_titulo", "t")])).unwrap();
        assert_eq!(body["hecho"], false);
        assert_eq!(body["horas"], Value::Null);
        assert_eq!(body["extra"], Value::Null);
        assert_eq!(body["etiquetas"], json!([]));
        assert_eq!(body["padre"], "");
        assert_eq!(to_body(&col(), &form(&[("f_horas", "7")])).unwrap()["horas"], 7);
    }

    #[test]
    fn errores_de_formulario_dicen_el_campo() {
        assert!(to_body(&col(), &form(&[("f_horas", "abc")])).unwrap_err().starts_with("horas:"));
        assert!(to_body(&col(), &form(&[("f_horas", "NaN")])).is_err());
        assert!(to_body(&col(), &form(&[("f_extra", "{roto")])).unwrap_err().starts_with("extra:"));
    }

    #[test]
    fn solo_las_colecciones_base_se_editan() {
        assert!(col().writable());
        assert!(!Col::parse(&json!({"name":"v","type":"view","fields":[]})).writable());
        assert!(!Col::parse(&json!({"name":"a","type":"auth","fields":[]})).writable());
    }

    #[test]
    fn busqueda_escapa_comillas_y_barras() {
        let f = search_filter(&col(), r#"a"b\c"#).unwrap();
        assert!(f.contains(r#"titulo ~ "a\"b\\c""#), "{f}");
        assert!(f.starts_with('(') && f.ends_with(')'), "{f}");
        assert!(f.contains(r#"id ~ "a\"b\\c""#), "también se busca por id: {f}");
        assert_eq!(search_filter(&col(), "   "), None);
        let sin_texto = Col::parse(&json!({"name":"n","type":"base","fields":[{"name":"x","type":"number"}]}));
        assert_eq!(search_filter(&sin_texto, "a"), None);
    }

    #[test]
    fn la_busqueda_no_incluye_campos_ocultos() {
        assert!(!search_filter(&col(), "x").unwrap().contains("secreto"));
    }

    #[test]
    fn busqueda_descarta_saltos_de_linea() {
        let f = search_filter(&col(), "a\nb\0c").unwrap();
        assert!(f.contains(r#""abc""#));
    }

    #[test]
    fn valores_para_mostrar() {
        assert_eq!(display(&Value::Null), "");
        assert_eq!(display(&json!(["a", "b"])), "a, b");
        assert_eq!(display(&json!("l1\nl2")), "l1 l2");
        assert_eq!(display(&json!({"a": 1})), r#"{"a":1}"#);
        let long = "x".repeat(200);
        assert_eq!(display(&json!(long)).chars().count(), TEXT_LIMIT + 1);
        assert!(display(&json!(long)).ends_with('…'));
    }

    #[test]
    fn valores_para_formularios() {
        assert_eq!(form_value(&json!(["a", "b"])), "a, b");
        assert_eq!(form_value(&json!(3)), "3");
        assert_eq!(form_value(&json!(true)), "true");
        assert!(form_value(&json!({"a": 1})).contains("\"a\": 1"));
    }

    #[test]
    fn columnas_sin_id_ocultos_ni_pesados() {
        let c = col();
        let names: Vec<&str> = c.columns().iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["titulo", "horas", "hecho", "estado", "etiquetas"]);
    }

    #[test]
    fn orden_por_defecto_solo_si_hay_fecha_de_creacion() {
        assert_eq!(col().default_sort(), Some("-created"));
        let sin = Col::parse(&json!({"name":"n","type":"base","fields":[]}));
        assert_eq!(sin.default_sort(), None);
    }

    #[test]
    fn identificadores_validos() {
        assert!(valid_collection("notas_2") && !valid_collection("a-b") && !valid_collection("../x") && !valid_collection(""));
        assert!(valid_record_id("abc123XYZ_-") && !valid_record_id("a/b") && !valid_record_id("a b") && !valid_record_id(&"x".repeat(101)));
    }

    #[test]
    fn mensajes_de_validacion() {
        let body = json!({"message":"Failed","data":{"titulo":{"code":"x","message":"Cannot be blank."}}});
        assert_eq!(validation_message(&body), "titulo: Cannot be blank.");
        assert_eq!(validation_message(&json!({"message":"Algo falló","data":{}})), "Algo falló");
        assert_eq!(validation_message(&Value::Null), "PocketBase ha rechazado los datos.");
    }

    #[test]
    fn codificacion_de_url() {
        assert_eq!(encode("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
        assert_eq!(encode("ok-_.~"), "ok-_.~");
    }
}
