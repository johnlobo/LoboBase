//! Panel de la suite. De momento: listar, crear y borrar apps.
mod auth;
mod create;
mod delete;
mod docker;

use axum::{
    extract::{Form, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Router,
};
use std::{sync::Arc, time::Duration};

pub struct Config {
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
    let cfg = Arc::new(Config {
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
    let app = Router::new()
        .route("/", get(index))
        .route("/apps", post(new_app))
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

pub fn page(body: &str) -> Html<String> {
    Html(format!(
        "<!doctype html><html lang=es><meta charset=utf-8><title>LoboBase</title>\
         <style>body{{font:16px system-ui;max-width:40rem;margin:2rem auto;padding:0 1rem}}\
         td,th{{text-align:left;padding:.3rem 1rem .3rem 0}}label{{display:block;margin:.6rem 0}}</style>\
         <h1>LoboBase</h1>{body}</html>"
    ))
}

async fn index(State(cfg): State<Arc<Config>>, headers: HeaderMap) -> Response {
    let Some(session) = auth::session(&cfg, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let table = match docker::list_apps(&cfg.network).await {
        Ok(apps) if apps.is_empty() => "<p>Todavía no hay apps.</p>".to_string(),
        Ok(apps) => {
            let rows: String = apps
                .iter()
                .map(|a| format!(
                    "<tr><td>{n}<td><a href=\"{u}/\">{u}</a><td>{}\
                     <td><a href=\"/apps/{n}/delete\">Borrar</a>",
                    escape(&a.status), n = escape(&a.name), u = escape(&cfg.app_url(&a.name, a.port))
                ))
                .collect();
            format!("<table><tr><th>App<th>Dirección<th>Estado<th>{rows}</table>")
        }
        Err(e) => format!("<p>{}</p>", escape(&e)),
    };
    page(&format!(
        "{table}<h2>Crear app</h2><form method=post action=/apps>\
         <label>Nombre <input name=name required autocapitalize=none pattern=\"[A-Za-z][A-Za-z0-9\\-]{{1,29}}\" \
         title=\"De 2 a 30 letras sin acentos, números o guiones; empieza por letra\"></label>\
         <small>De 2 a 30 letras sin acentos, números o guiones, empezando por letra. Se guarda en minúsculas.</small>\
         <input name=csrf type=hidden value={csrf}>\
         <button>Crear</button></form>\
         <form method=post action=/logout><input name=csrf type=hidden value={csrf}>\
         <p>{email} <button>Salir</button></p></form>",
        csrf = session.csrf,
        email = escape(&session.email)
    ))
    .into_response()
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
         No se puede deshacer y no hay copia de seguridad.</p>\
         <form method=post action=/apps/{name}/delete>\
         <label>Escribe <code>{name}</code> para confirmar <input name=confirm required autocomplete=off></label>\
         <input name=csrf type=hidden value={csrf}>\
         <button>Borrar definitivamente</button></form><p><a href=/>Cancelar</a></p>",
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
                "<p>App creada: <a href=\"{u}/\">{u}</a></p>\
                 <p>Superusuario de PocketBase: <code>{}</code><br>\
                 Contraseña (no se volverá a mostrar): <code>{}</code></p>{back}",
                escape(&c.admin_email), c.admin_password, u = c.url
            )),
        ),
        Ok(Err(e)) => fail(StatusCode::BAD_GATEWAY, &e),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}
