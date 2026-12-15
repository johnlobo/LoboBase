//! Panel de la suite y API de gestión limitada por app.
mod api;
mod auth;
mod branding;
mod keys;
mod pb;
mod schema;
mod create;
mod delete;
mod docker;
mod views;

use axum::{
    extract::{Form, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Router,
};
use std::{sync::Arc, time::Duration};
pub use views::page;

pub struct Config {
    pub keys: std::sync::Mutex<keys::Store>,
    pub limits: std::sync::Mutex<api::Limits>,
    pub rauthy_url: String,
    pub rauthy_public: String,
    pub rauthy_key: String,
    pub panel_url: String,
    pub client_secret: String,
    /// Correos que pueden usar el panel, en minúsculas.
    pub admins: Vec<String>,
    pub store: auth::Store,
    pub network: String,
    pub pb_image: String,
    pub admin_email: String,
    pub first_port: u16,
    /// Dirección pública de cada app, con `{name}`. Sin ella, puertos locales.
    pub app_url_template: Option<String>,
    pub http: reqwest::Client,
    /// Las altas van de una en una para que no compitan por puertos ni nombres.
    pub lock: tokio::sync::Mutex<()>,
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("falta la variable {name}"))
}

#[tokio::main]
async fn main() {
    let key_dir = std::env::var("PANEL_DATA_DIR").unwrap_or_else(|_| "/data".into());
    let cfg = Arc::new(Config {
        keys: std::sync::Mutex::new(keys::Store::open(key_dir.into()).expect("almacenamiento de gestión")),
        limits: Default::default(),
        rauthy_url: var("RAUTHY_URL"),
        rauthy_public: var("RAUTHY_PUBLIC_URL"),
        rauthy_key: format!("panel${}", var("BOOTSTRAP_API_KEY_SECRET")),
        panel_url: var("PANEL_PUBLIC_URL"),
        client_secret: var("PANEL_CLIENT_SECRET"),
        admins: var("PANEL_ADMINS")
            .split(',')
            .map(|a| a.trim().to_lowercase())
            .filter(|a| !a.is_empty())
            .collect(),
        store: Default::default(),
        network: var("APP_NETWORK"),
        pb_image: var("APP_IMAGE"),
        admin_email: var("PB_ADMIN_EMAIL"),
        first_port: var("APP_FIRST_PORT").parse().expect("APP_FIRST_PORT no es un puerto"),
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("cliente HTTP"),
        lock: Default::default(),
        app_url_template: std::env::var("APP_URL_TEMPLATE").ok().filter(|t| t.contains("{name}")),
    });
    if pb::recover(&cfg).await.is_err() {
        eprintln!("gestion accion=recuperar-limpieza resultado=pendiente");
    }
    let app = Router::new()
        .route("/", get(index))
        .route("/assets/lobobase-192.png", get(branding::icon))
        .route("/assets/favicon-32.png", get(branding::favicon_png))
        .route("/favicon.ico", get(branding::favicon_ico))
        .route("/apps", post(new_app))
        .route("/apps/{name}", get(app_detail))
        .route("/apps/{name}/key", post(manage_key))
        .nest("/api/v1", api::secured(cfg.clone()))
        .route("/apps/{name}/delete", get(confirm_delete).post(delete_app))
        .route("/tls-ask", get(tls_ask))
        .route("/login", get(auth::login))
        .route("/callback", get(auth::callback))
        .route("/logout", post(logout))
        .with_state(cfg);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await.expect("puerto 8080");
    println!("panel escuchando en :8080");
    axum::serve(listener, app).await.expect("servidor");
}

impl Config {
    pub fn app_url(&self, name: &str, port: u16) -> String {
        match &self.app_url_template {
            Some(t) => t.replace("{name}", name),
            None => format!("http://localhost:{port}"),
        }
    }
}

#[derive(serde::Deserialize)]
struct Ask {
    domain: String,
}

/// Caddy pregunta aquí antes de pedir un certificado: solo para apps que existen.
async fn tls_ask(State(cfg): State<Arc<Config>>, Query(ask): Query<Ask>) -> StatusCode {
    let Ok(apps) = docker::list_apps(&cfg.network).await else {
        return StatusCode::SERVICE_UNAVAILABLE;
    };
    let exists = apps.iter().any(|a| {
        let url = cfg.app_url(&a.name, a.port);
        reqwest::Url::parse(&url).is_ok_and(|u| u.host_str() == Some(ask.domain.as_str()))
    });
    if exists { StatusCode::OK } else { StatusCode::NOT_FOUND }
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

async fn index(State(cfg): State<Arc<Config>>, headers: HeaderMap) -> Response {
    let Some(session) = auth::session(&cfg, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let apps = docker::list_apps(&cfg.network).await;
    (
        [(header::CACHE_CONTROL, "no-store")],
        views::index(&cfg, apps, &session.email, &session.csrf),
    ).into_response()
}

/// Vista de detalle: usa la misma sesión y el mismo inventario del listado.
async fn app_detail(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Response {
    let Some(session) = auth::session(&cfg, &headers) else {
        return Redirect::to("/login").into_response();
    };
    if !create::valid_name(&name) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let (status, body) = match docker::list_apps(&cfg.network).await {
        Ok(apps) => match apps.iter().find(|app| app.name == name) {
            Some(app) => (StatusCode::OK, views::detail(&cfg, app, &session.email, &session.csrf)),
            None => (StatusCode::NOT_FOUND, page("<p>La aplicación no existe.</p><p><a href=/>Volver a aplicaciones</a></p>")),
        },
        Err(_) => (StatusCode::BAD_GATEWAY, page("<p>No se pudo consultar la app.</p><p><a href=/>Volver a aplicaciones</a></p>")),
    };
    (status, [(header::CACHE_CONTROL, "no-store")], body).into_response()
}

#[derive(serde::Deserialize)]
struct NewApp {
    name: String,
    csrf: String,
}

#[derive(serde::Deserialize)]
struct Logout {
    csrf: String,
}

async fn logout(State(cfg): State<Arc<Config>>, headers: HeaderMap, Form(form): Form<Logout>) -> Response {
    match auth::session(&cfg, &headers) {
        Some(s) if same_origin(&headers) && s.csrf == form.csrf => auth::end_session(&cfg, &headers),
        _ => StatusCode::FORBIDDEN.into_response(),
    }
}

async fn confirm_delete(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Response {
    let Some(session) = auth::session(&cfg, &headers) else {
        return Redirect::to("/login").into_response();
    };
    if !create::valid_name(&name) {
        return StatusCode::NOT_FOUND.into_response();
    }
    page(&format!(
        "<h2>Borrar {name}</h2>\
         <p>Se eliminan la app, <strong>todos sus datos y ficheros</strong> y su login en Rauthy. \
         No se puede deshacer; solo se recuperaría desde una copia de seguridad anterior.</p>\
         <form method=post action=/apps/{name}/delete>\
         <label>Escribe <code>{name}</code> para confirmar <input name=confirm required autocomplete=off></label>\
         <input name=csrf type=hidden value={csrf}>\
         <p><button class=danger>Borrar definitivamente</button> <a href=/>Cancelar</a></p></form>",
        csrf = session.csrf
    ))
    .into_response()
}

#[derive(serde::Deserialize)]
struct Delete {
    csrf: String,
    confirm: String,
}

async fn delete_app(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Form(form): Form<Delete>,
) -> (StatusCode, Html<String>) {
    let back = "<p><a href=/>Volver</a></p>";
    let fail = |code, msg: &str| (code, page(&format!("<p>{}</p>{back}", escape(msg))));
    let allowed = auth::session(&cfg, &headers).is_some_and(|s| s.csrf == form.csrf);
    if !allowed || !same_origin(&headers) {
        return fail(StatusCode::FORBIDDEN, "Sesión no válida: vuelve a entrar");
    }
    if !create::valid_name(&name) || form.confirm.trim() != name {
        return fail(StatusCode::BAD_REQUEST, "El nombre no coincide: no se ha borrado nada");
    }

    let target = name.clone();
    let task = tokio::spawn(async move {
        let _guard = cfg.lock.lock().await;
        delete::delete_app(&cfg, &target).await
    });
    match task.await {
        Ok(Ok(())) => (StatusCode::OK, page(&format!("<p>App {name} borrada.</p>{back}"))),
        Ok(Err(e)) => fail(StatusCode::BAD_GATEWAY, &e),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

fn same_origin(headers: &HeaderMap) -> bool {
    let get = |h| headers.get(h).and_then(|v| v.to_str().ok());
    match (get(header::ORIGIN), get(header::HOST)) {
        (Some(origin), Some(host)) => origin.split("://").nth(1) == Some(host),
        (None, _) => true,
        _ => false,
    }
}

async fn new_app(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Form(form): Form<NewApp>,
) -> (StatusCode, Html<String>) {
    let back = "<p><a href=/>Volver</a></p>";
    let fail = |code, msg: &str| (code, page(&format!("<p>{}</p>{back}", escape(msg))));
    let allowed = auth::session(&cfg, &headers).is_some_and(|s| s.csrf == form.csrf);
    if !allowed || !same_origin(&headers) {
        return fail(StatusCode::FORBIDDEN, "Sesión no válida: vuelve a entrar");
    }
    let name = form.name.trim().to_ascii_lowercase();
    if !create::valid_name(&name) {
        return fail(StatusCode::BAD_REQUEST, "Nombre no válido: minúsculas, números y guiones");
    }

    // En una tarea aparte: si el navegador se cierra, el alta (o su deshacer) termina igual.
    let task = tokio::spawn(async move {
        let _guard = cfg.lock.lock().await;
        create::create_app(&cfg, &name).await
    });
    match task.await {
        Ok(Ok(c)) => (
            StatusCode::OK,
            page(&format!(
                "<p>App creada: <a href=\"{u}/\">{u}</a> · <a href=\"{u}/_/\">Datos</a></p>\
                 <p>Superusuario de PocketBase: <code>{}</code><br>\
                 Contraseña (no se volverá a mostrar): <code>{}</code></p><p>Para conectar tu web:</p>{}{back}",
                escape(&c.admin_email), c.admin_password, views::snippet(&c.url), u = c.url
            )),
        ),
        Ok(Err(e)) => fail(StatusCode::BAD_GATEWAY, &e),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

#[derive(serde::Deserialize)]
struct ManageKey {
    csrf: String,
    action: String,
}

async fn manage_key(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Form(form): Form<ManageKey>,
) -> Response {
    if let Err(message) = key_form_error(
        auth::session(&cfg, &headers).as_ref().map(|s| s.csrf.as_str()),
        &form.csrf,
        same_origin(&headers),
    ) {
        return (
            StatusCode::FORBIDDEN,
            [(header::CACHE_CONTROL, "no-store")],
            page(message),
        ).into_response();
    }
    if !create::valid_name(&name) || !["issue", "revoke"].contains(&form.action.as_str()) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let _guard = cfg.lock.lock().await;
    let app = match docker::list_apps(&cfg.network).await {
        Ok(apps) => apps.into_iter().find(|app| app.name == name),
        Err(_) => {
            return (
                StatusCode::BAD_GATEWAY,
                page("<p>No se pudo consultar la app.</p>"),
            )
                .into_response()
        }
    };
    let Some(app) = app else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let result = {
        let mut store = cfg.keys.lock().unwrap();
        if form.action == "issue" {
            store.issue(&app.name, &app.id).map(|token| format!(
                "<p>Clave de gestión de <strong>{}</strong> (solo se muestra esta vez):</p>\
                 <pre>{token}</pre><p>La clave anterior ha dejado de valer. Guárdala en LOBOBASE_KEY en el entorno de tu proyecto.</p>", escape(&app.name)))
        } else {
            store
                .revoke(&app.name)
                .map(|_| "<p>Clave revocada.</p>".into())
        }
    };
    eprintln!(
        "gestion app={} accion=clave-{} resultado={}",
        app.name,
        form.action,
        if result.is_ok() { "ok" } else { "error" }
    );
    let (status, message) = match result {
        Ok(body) => (StatusCode::OK, body),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "<p>No se pudo guardar el cambio de clave.</p>".into(),
        ),
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        page(&format!("{message}<p><a href=/>Volver</a></p>")),
    )
        .into_response()
}

/// Rechaza formularios antiguos sin dejar al navegador mostrar un 403 vacío.
fn key_form_error(session_csrf: Option<&str>, form_csrf: &str, same_origin: bool) -> Result<(), &'static str> {
    match session_csrf {
        None => Err("<p>Tu sesión ha caducado o el panel se ha reiniciado. <a href=/login>Vuelve a entrar</a> y genera la clave de nuevo.</p>"),
        Some(csrf) if csrf != form_csrf => Err("<p>Este formulario pertenece a una sesión anterior. <a href=/>Recarga el panel</a> y vuelve a intentarlo.</p>"),
        Some(_) if !same_origin => Err("<p>El origen de la petición no coincide con el dominio del panel. Accede desde la URL pública del panel; si persiste, revisa la configuración del proxy inverso.</p><p><a href=/>Volver al panel</a></p>"),
        Some(_) => Ok(()),
    }
}

#[cfg(test)]
mod key_form_tests {
    use super::key_form_error;

    #[test]
    fn expired_session_offers_login() {
        assert!(key_form_error(None, "old", true).unwrap_err().contains("href=/login"));
    }

    #[test]
    fn stale_form_offers_reload() {
        assert!(key_form_error(Some("current"), "old", true).unwrap_err().contains("Recarga"));
    }

    #[test]
    fn foreign_origin_is_rejected_with_valid_csrf() {
        assert!(key_form_error(Some("current"), "current", false).unwrap_err().contains("origen"));
        assert!(key_form_error(Some("current"), "current", true).is_ok());
    }
}
