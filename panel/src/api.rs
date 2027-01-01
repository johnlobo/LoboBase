//! API de gestión: una clave por app y otra de plataforma que solo lista y crea apps.
//! Errores públicos sin respuestas internas ni credenciales.
use crate::{
    docker::{self, App},
    pb, schema, Config,
};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, put},
    Json, Router,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Error(pub StatusCode, pub &'static str);
impl Error {
    pub fn upstream() -> Self {
        Self(
            StatusCode::BAD_GATEWAY,
            "No se pudo completar la operación con el servicio",
        )
    }
    pub fn storage() -> Self {
        Self(
            StatusCode::SERVICE_UNAVAILABLE,
            "El almacenamiento de gestión no está disponible",
        )
    }
    fn invalid() -> Self {
        Self(StatusCode::UNAUTHORIZED, "Clave no válida")
    }
    fn bad() -> Self {
        Self(StatusCode::BAD_REQUEST, "JSON o parámetros no válidos")
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

struct Window {
    start: Instant,
    count: u32,
}
impl Default for Window {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            count: 0,
        }
    }
}
impl Window {
    fn allow(&mut self, max: u32) -> bool {
        if self.start.elapsed() >= Duration::from_secs(60) {
            *self = Self::default();
        }
        if self.count >= max {
            return false;
        }
        self.count += 1;
        true
    }
}
#[derive(Default)]
pub struct Limits {
    valid: Window,
    invalid: Window,
    keys: HashMap<String, Window>,
}
impl Limits {
    fn allow(&mut self, token: Option<&str>, known: bool) -> bool {
        // Los intentos desconocidos tienen su contador propio y no gastan el de claves válidas.
        if !known {
            return self.invalid.allow(60);
        }
        if !self.valid.allow(600) {
            return false;
        }
        self.keys
            .retain(|_, window| window.start.elapsed() < Duration::from_secs(60));
        if self.keys.len() >= 1000 && !self.keys.contains_key(token.unwrap()) {
            return false;
        }
        self.keys
            .entry(token.unwrap().into())
            .or_default()
            .allow(60)
    }
}

pub fn router() -> Router<Arc<Config>> {
    Router::new()
        .route("/app", get(app))
        .route("/apps", get(list).post(create))
        .route("/schema", get(export).put(apply))
        .route("/redirect-uris", put(redirects))
        .route("/group", put(group))
        .fallback(|| async { Error(StatusCode::NOT_FOUND, "Ruta no disponible") })
        .method_not_allowed_fallback(|| async {
            Error(StatusCode::METHOD_NOT_ALLOWED, "Método no permitido")
        })
        .layer(DefaultBodyLimit::max(1024 * 1024))
}

pub async fn guard(State(cfg): State<Arc<Config>>, request: Request<Body>, next: Next) -> Response {
    let token = bearer(request.headers());
    let found = token.and_then(|t| {
        let store = cfg.keys.lock().unwrap();
        store.find(t).map(|(_, key)| key.hash).or_else(|| store.find_platform(t))
    });
    // El limitador conserva hashes, nunca claves en claro ni direcciones suministradas por el cliente.
    let hash = found.as_deref();
    if !cfg.limits.lock().unwrap().allow(hash, found.is_some()) {
        return (
            [(header::RETRY_AFTER, "60")],
            Error(
                StatusCode::TOO_MANY_REQUESTS,
                "Demasiadas peticiones; espera un minuto",
            ),
        )
            .into_response();
    }
    if found.is_none() {
        return Error::invalid().into_response();
    }
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let (scheme, key) = headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .split_once(' ')?;
    scheme.eq_ignore_ascii_case("Bearer").then_some(key)
}

/// Se repite bajo el candado: una revocación concurrente nunca deja pasar una operación en cola.
async fn target(cfg: &Config, headers: &HeaderMap) -> Result<App, Error> {
    let (name, key) = bearer(headers)
        .and_then(|token| cfg.keys.lock().unwrap().find(token))
        .ok_or_else(Error::invalid)?;
    let apps = docker::list_apps(&cfg.network)
        .await
        .map_err(|_| Error::upstream())?;
    apps.into_iter()
        .find(|app| app.name == name && app.id == key.container_id)
        .ok_or_else(Error::invalid)
}

/// Clave de plataforma. Las de app no valen aquí, ni esta en las rutas de una app.
fn platform(cfg: &Config, headers: &HeaderMap) -> Result<(), Error> {
    bearer(headers)
        .and_then(|token| cfg.keys.lock().unwrap().find_platform(token))
        .map(|_| ())
        .ok_or_else(Error::invalid)
}

async fn list(State(cfg): State<Arc<Config>>, headers: HeaderMap) -> Result<Json<Value>, Error> {
    platform(&cfg, &headers)?;
    let mut apps = docker::list_apps(&cfg.network).await.map_err(|_| Error::upstream())?;
    apps.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Json(json!(apps
        .iter()
        .map(|a| json!({"name": a.name, "url": cfg.app_url(&a.name, a.port), "running": a.status.starts_with("Up")}))
        .collect::<Vec<_>>())))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewApp {
    name: String,
    /// Correos con cuenta en Rauthy que entrarán en el grupo de la app.
    #[serde(default)]
    members: Vec<String>,
}

const MAX_MEMBERS: usize = 20;

/// Identificadores de las cuentas pedidas, sin repetir; `None` si alguna no existe.
fn resolve_members(users: &[crate::rauthy::User], emails: &[String]) -> Option<Vec<String>> {
    let mut ids = Vec::new();
    for email in emails {
        let id = &users.iter().find(|u| u.email.eq_ignore_ascii_case(email.trim()))?.id;
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    Some(ids)
}

async fn create(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    input: Input,
) -> Result<(StatusCode, Json<Value>), Error> {
    platform(&cfg, &headers)?;
    let value: NewApp = serde_json::from_value(body(input)?).map_err(|_| Error::bad())?;
    if !crate::create::valid_name(&value.name) {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "Nombre no válido: de 2 a 30 minúsculas, números o guiones, empezando por letra",
        ));
    }
    if value.members.len() > MAX_MEMBERS {
        return Err(Error(StatusCode::BAD_REQUEST, "Demasiados miembros"));
    }
    // En una tarea aparte: si el cliente se desconecta, el alta (o su deshacer) termina igual.
    tokio::spawn(async move {
        let _guard = cfg.lock.lock().await;
        // Se repite bajo el candado, por si la clave se revocó mientras esperaba.
        platform(&cfg, &headers)?;
        let result = provision(&cfg, &value).await;
        cfg.activity.record(crate::activity::PLATFORM_ACTOR, &value.name, "app-crear", "", result.is_ok());
        result.map(|v| (StatusCode::CREATED, Json(v)))
    })
    .await
    .map_err(|_| Error::upstream())?
}

async fn provision(cfg: &Config, input: &NewApp) -> Result<Value, Error> {
    let apps = docker::list_apps(&cfg.network).await.map_err(|_| Error::upstream())?;
    if apps.iter().any(|a| a.name == input.name) {
        return Err(Error(StatusCode::CONFLICT, "Ya existe una app con ese nombre"));
    }
    let groups = crate::rauthy::groups(cfg).await.map_err(|_| Error::upstream())?;
    if crate::create::new_group_name(&input.name, &groups).is_err() {
        return Err(Error(
            StatusCode::CONFLICT,
            "Ya existe un grupo que se solapa con el de esa app; usa otro nombre",
        ));
    }
    // Antes de crear nada: un correo equivocado no debe dejar una app a medias.
    let members = if input.members.is_empty() {
        Vec::new()
    } else {
        let users = crate::rauthy::users(cfg).await.map_err(|_| Error::upstream())?;
        resolve_members(&users, &input.members)
            .filter(|ids| ids.iter().all(|id| crate::rauthy::valid_id(id)))
            .ok_or(Error(StatusCode::BAD_REQUEST, "Algún miembro no tiene cuenta en LoboBase"))?
    };
    let created = crate::create::create_app(cfg, &input.name).await.map_err(|e| {
        eprintln!("gestion app={} accion=app-crear detalle={e}", input.name);
        Error::upstream()
    })?;

    // La app ya existe: desde aquí los fallos son avisos, no se destruye lo creado.
    let mut warnings: Vec<&str> = Vec::new();
    for id in &members {
        let added = async {
            let current = crate::rauthy::user_groups(cfg, id).await?;
            let new = crate::rauthy::with_group(&current, &created.group, true);
            crate::rauthy::set_user_groups(cfg, id, &new).await
        }
        .await;
        cfg.activity.record(crate::activity::PLATFORM_ACTOR, &input.name, "acceso-add", id, added.is_ok());
        if added.is_err() && warnings.is_empty() {
            warnings.push("No se pudo dar acceso a todos los miembros: revísalo en el panel, pestaña Acceso");
        }
    }
    let key = match docker::list_apps(&cfg.network).await {
        Ok(apps) => apps
            .iter()
            .find(|a| a.name == input.name)
            .and_then(|a| cfg.keys.lock().unwrap().issue(&a.name, &a.id).ok()),
        Err(_) => None,
    };
    if key.is_none() {
        warnings.push("No se pudo emitir la clave de gestión: genérala en el panel");
    }
    Ok(json!({
        "name": input.name, "url": created.url, "oidc_client": format!("app-{}", input.name),
        "group": created.group, "key": key,
        "admin_email": created.admin_email, "admin_password": created.admin_password,
        "warnings": warnings,
    }))
}

async fn client(cfg: &Config, app: &App) -> Result<Value, Error> {
    crate::create::rauthy(
        cfg,
        Method::GET,
        &format!("/clients/app-{}", app.name),
        None,
    )
    .await
    .map_err(|_| Error::upstream())
}
async fn save_client(cfg: &Config, app: &App, value: Value) -> Result<(), Error> {
    crate::create::rauthy(
        cfg,
        Method::PUT,
        &format!("/clients/app-{}", app.name),
        Some(value),
    )
    .await
    .map_err(|_| Error::upstream())?;
    Ok(())
}
fn public_app(cfg: &Config, app: &App, client: &Value) -> Value {
    json!({"name": app.name, "url": cfg.app_url(&app.name, app.port), "oidc_client": format!("app-{}", app.name), "redirect_uris": client["redirect_uris"], "group": client["restrict_group_prefix"]})
}

async fn app(State(cfg): State<Arc<Config>>, headers: HeaderMap) -> Result<Json<Value>, Error> {
    let _guard = cfg.lock.lock().await;
    let app = target(&cfg, &headers).await?;
    Ok(Json(public_app(&cfg, &app, &client(&cfg, &app).await?)))
}

async fn export(State(cfg): State<Arc<Config>>, headers: HeaderMap) -> Result<Json<Value>, Error> {
    // La tarea termina y limpia aunque el cliente cierre su conexión.
    tokio::spawn(async move {
        let _guard = cfg.lock.lock().await;
        let app = target(&cfg, &headers).await?;
        let result = pb::with_session(&cfg, &app, |session| {
            let cfg = &cfg;
            async move {
                let collections = pb::collections(&cfg, &session).await?;
                // Solo se devuelve el esquema, sin secretos de las colecciones auth propias.
                Ok(Value::Array(
                    collections
                        .into_iter()
                        .filter(|c| !schema::protected(c))
                        .map(schema::exportable)
                        .collect(),
                ))
            }
        })
        .await?;
        Ok(Json(result))
    })
    .await
    .map_err(|_| Error::upstream())?
}

type Input = Result<Json<Value>, axum::extract::rejection::JsonRejection>;
fn body(input: Input) -> Result<Value, Error> {
    input.map(|Json(v)| v).map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Error(StatusCode::PAYLOAD_TOO_LARGE, "Cuerpo demasiado grande")
        } else {
            Error::bad()
        }
    })
}

async fn apply(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    input: Input,
) -> Result<Json<Value>, Error> {
    let input = body(input)?;
    tokio::spawn(async move {
        let _guard = cfg.lock.lock().await;
        let app = target(&cfg, &headers).await?;
        let result = pb::with_session(&cfg, &app, |session| {
            let cfg = &cfg;
            async move {
                match pb::import_schema(cfg, &session, &input).await? {
                    Ok(warnings) => Ok(json!({"ok": true, "warnings": warnings})),
                    Err(message) => Err(Error(StatusCode::BAD_REQUEST, message)),
                }
            }
        })
        .await;
        audit(&cfg, &app, "schema", result.is_ok());
        result.map(Json)
    })
    .await
    .map_err(|_| Error::upstream())?
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Redirects {
    redirect_uris: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    group: Option<String>,
}

pub fn validate_redirects(values: &[String]) -> Result<Vec<String>, &'static str> {
    if values.len() > 32 {
        return Err("Demasiadas direcciones de retorno");
    }
    let mut unique = Vec::new();
    for value in values {
        let url = reqwest::Url::parse(value).map_err(|_| "Dirección no válida")?;
        if value.len() > 2048
            || !(value.starts_with("https://") || value.starts_with("http://"))
            || value.contains('\\')
            || value.chars().any(|c| c.is_whitespace() || c.is_control())
            || value.contains('*')
            || value.contains(',')
            || value.to_ascii_lowercase().contains("%2a")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || !(url.scheme() == "https"
                || (url.scheme() == "http" && url.host_str() == Some("localhost")))
        {
            return Err("Usa HTTPS o http://localhost, sin comodines, credenciales ni fragmentos");
        }
        if !unique.contains(value) {
            unique.push(value.clone());
        }
    }
    Ok(unique)
}

pub fn validate_group(group: &Option<String>) -> bool {
    group.as_ref().is_none_or(|s| {
        (2..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_/,:* ".contains(&b))
    })
}

async fn redirects(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    input: Input,
) -> Result<Json<Value>, Error> {
    let value: Redirects = serde_json::from_value(body(input)?).map_err(|_| Error::bad())?;
    let uris = validate_redirects(&value.redirect_uris)
        .map_err(|message| Error(StatusCode::BAD_REQUEST, message))?;
    change(cfg, headers, "redirect-uris", move |cfg, app, client| {
        set_redirects(&cfg.app_url(&app.name, app.port), client, uris).map_err(|_| Error::upstream())
    })
    .await
}

/// Sustituye los retornos propios del proyecto y conserva los de la app y sus orígenes previos.
pub fn set_redirects(base: &str, client: &mut Value, mut uris: Vec<String>) -> Result<(), &'static str> {
    for own in [format!("{base}/"), format!("{base}/api/oauth2-redirect")] {
        if !uris.contains(&own) {
            uris.push(own);
        }
    }
    // Conserva también los orígenes previamente configurados a mano.
    let mut origins = client["allowed_origins"].as_array().cloned().unwrap_or_default();
    for uri in &uris {
        let origin = Value::String(
            reqwest::Url::parse(uri).map_err(|_| "Dirección no válida")?.origin().ascii_serialization(),
        );
        if !origins.contains(&origin) {
            origins.push(origin);
        }
    }
    client["redirect_uris"] = json!(uris);
    client["allowed_origins"] = json!(origins);
    Ok(())
}

async fn group(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    input: Input,
) -> Result<Json<Value>, Error> {
    let value: Group = serde_json::from_value(body(input)?).map_err(|_| Error::bad())?;
    if !validate_group(&value.group) {
        return Err(Error::bad());
    }
    change(cfg, headers, "group", move |_, _, client| {
        client["restrict_group_prefix"] = json!(value.group);
        Ok(())
    })
    .await
}

async fn change<F>(
    cfg: Arc<Config>,
    headers: HeaderMap,
    action: &'static str,
    update: F,
) -> Result<Json<Value>, Error>
where
    F: FnOnce(&Config, &App, &mut Value) -> Result<(), Error> + Send + 'static,
{
    tokio::spawn(async move {
        let _guard = cfg.lock.lock().await;
        let app = target(&cfg, &headers).await?;
        let result = async {
            let mut value = client(&cfg, &app).await?;
            update(&cfg, &app, &mut value)?;
            save_client(&cfg, &app, value.clone()).await?;
            Ok(Json(public_app(&cfg, &app, &value)))
        }
        .await;
        audit(&cfg, &app, action, result.is_ok());
        result
    })
    .await
    .map_err(|_| Error::upstream())?
}

fn audit(cfg: &Config, app: &App, action: &str, ok: bool) {
    cfg.activity.record(crate::activity::API_ACTOR, &app.name, action, "", ok);
}

pub fn secured(cfg: Arc<Config>) -> Router<Arc<Config>> {
    router().layer(middleware::from_fn_with_state(cfg, guard))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direcciones() {
        for url in [
            "https://example.test/entrada",
            "http://localhost:3000/entrada",
        ] {
            assert!(validate_redirects(&[url.into()]).is_ok());
        }
        for url in [
            "http://example.test/",
            "http://127.0.0.1/",
            "https://*.example.test/",
            "https://example.test/%2A",
            "https://usuario@example.test/",
            "https://example.test/#x",
            "javascript:alert(1)",
            "https://example.test/a,b",
            " https://example.test",
            "https://example.test/\n",
            "https:example.test",
            "http://localhost.evil/",
            "https://example.test/\\ruta",
        ] {
            assert!(
                validate_redirects(&[url.into()]).is_err(),
                "Aceptada: {url}"
            );
        }
        assert!(validate_redirects(&vec!["https://example.test/".into(); 33]).is_err());
    }
    #[test]
    fn miembros_por_correo() {
        let user = |id: &str, email: &str| crate::rauthy::User {
            id: id.into(), email: email.into(), name: String::new(), last_login: None,
        };
        let users = [user("a1", "ana@example.test"), user("b2", "luis@example.test")];
        let ids = resolve_members(&users, &["ANA@example.test".into(), " ana@example.test ".into()]);
        assert_eq!(ids, Some(vec!["a1".to_string()]));
        assert_eq!(resolve_members(&users, &["ana@example.test".into(), "otra@example.test".into()]), None);
        assert_eq!(resolve_members(&users, &[]), Some(vec![]));
    }
    #[test]
    fn grupos() {
        assert!(validate_group(&None));
        assert!(validate_group(&Some("app-users".into())));
        for s in ["", "a", "grupo\n", "<grupo>"] {
            assert!(!validate_group(&Some(s.into())));
        }
    }
    #[test]
    fn claves_desconocidas_no_agotan_limite_valido() {
        let mut limits = Limits::default();
        for _ in 0..60 {
            assert!(limits.allow(None, false));
        }
        // Ni siquiera los intentos rechazados consumen el cupo de claves válidas.
        for _ in 0..1000 {
            assert!(!limits.allow(None, false));
        }
        for i in 0..10 {
            for _ in 0..60 {
                assert!(limits.allow(Some(&format!("clave-{i}")), true));
            }
        }
        assert!(!limits.allow(Some("otra-clave"), true));
        assert!(!limits.allow(None, false));

        // El contador de desconocidas tampoco depende del agotamiento del de válidas.
        let mut limits = Limits::default();
        for i in 0..10 {
            for _ in 0..60 {
                assert!(limits.allow(Some(&format!("clave-{i}")), true));
            }
        }
        assert!(!limits.allow(Some("otra-clave"), true));
        assert!(limits.allow(None, false));
    }
    #[test]
    fn limites() {
        let mut limits = Limits::default();
        for _ in 0..60 {
            assert!(limits.allow(None, false));
        }
        assert!(!limits.allow(None, false));
        for _ in 0..60 {
            assert!(limits.allow(Some("hash"), true));
        }
        assert!(!limits.allow(Some("hash"), true));
        assert!(limits.allow(Some("otra"), true));
    }
}
