//! Panel de la suite y API de gestión limitada por app.
mod api;
mod appearance;
mod appearanceviews;
mod auth;
mod branding;
mod keys;
mod pb;
mod rauthy;
mod activity;
mod recordviews;
mod records;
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
    /// Sesiones reutilizables de PocketBase para las pestañas del panel.
    pub pool: pb::Pool,
    /// Registro de quién cambió qué.
    pub activity: activity::Log,
    /// Oculta los enlaces a las interfaces nativas de PocketBase y Rauthy (`PANEL_HIDE_NATIVE`).
    pub hide_native: bool,
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("falta la variable {name}"))
}

#[tokio::main]
async fn main() {
    let key_dir = std::env::var("PANEL_DATA_DIR").unwrap_or_else(|_| "/data".into());
    let activity = activity::Log::open(key_dir.clone().into());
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
        pool: Default::default(),
        activity,
        hide_native: matches!(std::env::var("PANEL_HIDE_NATIVE").as_deref(), Ok("1" | "true")),
        app_url_template: std::env::var("APP_URL_TEMPLATE").ok().filter(|t| t.contains("{name}")),
    });
    if pb::recover(&cfg).await.is_err() {
        eprintln!("gestion accion=recuperar-limpieza resultado=pendiente");
    }
    pb::spawn_reaper(cfg.clone());
    let app = Router::new()
        .route("/", get(index))
        .route("/assets/lobobase-192.png", get(branding::icon))
        .route("/assets/favicon-32.png", get(branding::favicon_png))
        .route("/favicon.ico", get(branding::favicon_ico))
        .route("/apps", post(new_app))
        .route("/plataforma/key", post(platform_key))
        .route("/apps/{name}", get(app_detail))
        .route("/apps/{name}/key", post(manage_key))
        .route("/apps/{name}/acceso", get(app_access).post(change_access))
        .route("/apps/{name}/apariencia", get(appearance::show).post(appearance::change)
            // Margen para los campos y separadores que acompañan a la imagen.
            .layer(axum::extract::DefaultBodyLimit::max(appearance::MAX_IMAGE + 64 * 1024)))
        .route("/apps/{name}/apariencia/tema", get(appearance::preview))
        .route("/apps/{name}/apariencia/{kind}", get(appearance::image))
        .route("/apps/{name}/usuarios", get(app_users).post(change_users))
        .route("/apps/{name}/colecciones", get(app_collections).post(change_collections))
        .route("/apps/{name}/registros", get(records::index))
        .route("/apps/{name}/registros/{col}", get(records::list).post(records::create))
        .route("/apps/{name}/registros/{col}/nuevo", get(records::new_form))
        .route("/apps/{name}/registros/{col}/{id}", get(records::edit_form).post(records::update))
        .route("/apps/{name}/registros/{col}/{id}/borrar", get(records::confirm_delete).post(records::delete))
        .route("/apps/{name}/actividad", get(app_activity))
        .route("/apps/{name}/avanzado", get(app_advanced))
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
    let has_key = cfg.keys.lock().unwrap().data.platform.is_some();
    (
        [(header::CACHE_CONTROL, "no-store")],
        views::index(&cfg, apps, &session.email, &session.csrf, has_key),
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

/// Busca la app o devuelve la respuesta de error que corresponda.
pub(crate) async fn find_app(cfg: &Config, name: &str) -> Result<docker::App, Response> {
    if !create::valid_name(name) {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    match docker::list_apps(&cfg.network).await {
        Ok(apps) => apps.into_iter().find(|app| app.name == name).ok_or_else(|| {
            (StatusCode::NOT_FOUND, page("<p>La aplicación no existe.</p><p><a href=/>Volver a aplicaciones</a></p>")).into_response()
        }),
        Err(_) => Err((StatusCode::BAD_GATEWAY, page("<p>No se pudo consultar la app.</p><p><a href=/>Volver a aplicaciones</a></p>")).into_response()),
    }
}

#[derive(serde::Deserialize)]
struct AccessQuery {
    ok: Option<String>,
}

async fn app_activity(State(cfg): State<Arc<Config>>, headers: HeaderMap, Path(name): Path<String>) -> Response {
    let Some(session) = auth::session(&cfg, &headers) else {
        return Redirect::to("/login").into_response();
    };
    match find_app(&cfg, &name).await {
        Ok(app) => {
            let entries = cfg.activity.recent(&app.name, views::ACTIVITY_SHOWN);
            ([(header::CACHE_CONTROL, "no-store")], views::actividad(&cfg, &app, &session.email, &session.csrf, &entries)).into_response()
        }
        Err(response) => response,
    }
}

async fn app_advanced(State(cfg): State<Arc<Config>>, headers: HeaderMap, Path(name): Path<String>) -> Response {
    let Some(session) = auth::session(&cfg, &headers) else {
        return Redirect::to("/login").into_response();
    };
    if cfg.hide_native {
        return StatusCode::NOT_FOUND.into_response();
    }
    match find_app(&cfg, &name).await {
        Ok(app) => ([(header::CACHE_CONTROL, "no-store")], views::avanzado(&cfg, &app, &session.email, &session.csrf)).into_response(),
        Err(response) => response,
    }
}

async fn app_access(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Query(query): Query<AccessQuery>,
) -> Response {
    let Some(session) = auth::session(&cfg, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let app = match find_app(&cfg, &name).await {
        Ok(app) => app,
        Err(response) => return response,
    };
    let data = rauthy::access(&cfg, &app.name).await.map_err(|e| rauthy::friendly(&e));
    let notice = query.ok.as_deref().and_then(views::flash).map(|m| (false, m.to_string()));
    ([(header::CACHE_CONTROL, "no-store")], views::acceso(&cfg, &app, &session.email, &session.csrf, &data, notice)).into_response()
}

#[derive(serde::Deserialize)]
struct AccessForm {
    csrf: String,
    action: String,
    user: Option<String>,
    group: Option<String>,
    redirects: Option<String>,
    /// Al crear un grupo: usarlo como grupo exigido de la app.
    restrict: Option<String>,
}

/// Cambios de la pestaña Acceso. Éxito: redirección con un código; fallo: la misma página con el motivo.
async fn change_access(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Form(form): Form<AccessForm>,
) -> Response {
    let session = auth::session(&cfg, &headers);
    if let Err(message) = key_form_error(session.as_ref().map(|s| s.csrf.as_str()), &form.csrf, same_origin(&headers)) {
        return (StatusCode::FORBIDDEN, [(header::CACHE_CONTROL, "no-store")], page(message)).into_response();
    }
    let session = session.expect("key_form_error exige sesión");
    let app = match find_app(&cfg, &name).await {
        Ok(app) => app,
        Err(response) => return response,
    };
    let _guard = cfg.lock.lock().await;
    let result = apply_access(&cfg, &app, &form).await;
    let target = form.user.clone().or_else(|| form.group.clone()).unwrap_or_default();
    cfg.activity.record(&session.email, &app.name, &format!("acceso-{}", form.action.chars().take(12).collect::<String>()), &target, result.is_ok());
    match result {
        Ok(code) => Redirect::to(&format!("/apps/{}/acceso?ok={code}", app.name)).into_response(),
        Err((status, message)) => {
            let data = rauthy::access(&cfg, &app.name).await.map_err(|e| rauthy::friendly(&e));
            (status, [(header::CACHE_CONTROL, "no-store")],
                views::acceso(&cfg, &app, &session.email, &session.csrf, &data, Some((true, message)))).into_response()
        }
    }
}

async fn app_users(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Query(query): Query<AccessQuery>,
) -> Response {
    let Some(session) = auth::session(&cfg, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let app = match find_app(&cfg, &name).await {
        Ok(app) => app,
        Err(response) => return response,
    };
    let data = rauthy::directory(&cfg, &app.name).await.map_err(|e| rauthy::friendly(&e));
    let app_users = pb::app_users(&cfg, &app).await.ok();
    let notice = query.ok.as_deref().and_then(views::flash).map(|m| (false, m.to_string()));
    ([(header::CACHE_CONTROL, "no-store")], views::usuarios(&cfg, &app, &session.email, &session.csrf, &data, &app_users, notice)).into_response()
}

#[derive(serde::Deserialize)]
struct UsersForm {
    csrf: String,
    action: String,
    user: Option<String>,
    email: Option<String>,
    access: Option<String>,
}

async fn change_users(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Form(form): Form<UsersForm>,
) -> Response {
    let session = auth::session(&cfg, &headers);
    if let Err(message) = key_form_error(session.as_ref().map(|s| s.csrf.as_str()), &form.csrf, same_origin(&headers)) {
        return (StatusCode::FORBIDDEN, [(header::CACHE_CONTROL, "no-store")], page(message)).into_response();
    }
    let session = session.expect("key_form_error exige sesión");
    let app = match find_app(&cfg, &name).await {
        Ok(app) => app,
        Err(response) => return response,
    };
    let guard = cfg.lock.lock().await;
    // La contraseña inicial solo existe en esta variable: no se registra ni se guarda.
    let mut credentials: Option<(String, String)> = None;
    let result = if form.action == "create" {
        match create_account(&cfg, &app, &form).await {
            Ok(created) => {
                credentials = Some(created);
                Ok("created")
            }
            Err(e) => Err(e),
        }
    } else {
        apply_users(&cfg, &app, &form, &session.email).await
    };
    // `pb::app_users` toma el mismo candado: hay que soltarlo antes de volver a dibujar la página.
    drop(guard);
    let target = form.email.clone().or_else(|| form.user.clone()).unwrap_or_default();
    cfg.activity.record(&session.email, &app.name, &format!("usuarios-{}", form.action.chars().take(12).collect::<String>()), &target, result.is_ok());
    match result {
        Ok(_) if credentials.is_some() => {
            let (account, password) = credentials.take().unwrap_or_default();
            ([(header::CACHE_CONTROL, "no-store")], views::credenciales(&cfg, &app, &session.email, &session.csrf, &account, &password)).into_response()
        }
        Ok(code) => Redirect::to(&format!("/apps/{}/usuarios?ok={code}", app.name)).into_response(),
        Err((status, message)) => {
            let data = rauthy::directory(&cfg, &app.name).await.map_err(|e| rauthy::friendly(&e));
            let app_users = pb::app_users(&cfg, &app).await.ok();
            (status, [(header::CACHE_CONTROL, "no-store")],
                views::usuarios(&cfg, &app, &session.email, &session.csrf, &data, &app_users, Some((true, message)))).into_response()
        }
    }
}

const SAMPLE_SCHEMA: &str = r#"[
  {
    "id": "pbc_notas",
    "name": "notas",
    "type": "base",
    "listRule": null,
    "viewRule": null,
    "createRule": null,
    "updateRule": null,
    "deleteRule": null,
    "fields": [
      {"id": "f_texto", "name": "texto", "type": "text"}
    ]
  }
]"#;

/// Colecciones propias de la app (sin las de sistema ni `users`), tal como las exporta la API de gestión.
async fn read_collections(cfg: &Config, app: &docker::App) -> Result<Vec<serde_json::Value>, String> {
    let value = pb::pooled(cfg, app, |session| async move {
        let all = pb::collections(cfg, &session).await?;
        Ok(serde_json::Value::Array(all.into_iter().filter(|c| !schema::protected(c)).map(schema::exportable).collect()))
    })
    .await
    .map_err(|_| "No se pudo leer la app. Comprueba que está en marcha.".to_string())?;
    Ok(value.as_array().cloned().unwrap_or_default())
}

fn schema_text(list: &[serde_json::Value]) -> String {
    if list.is_empty() {
        SAMPLE_SCHEMA.to_string()
    } else {
        serde_json::to_string_pretty(list).unwrap_or_default()
    }
}

async fn app_collections(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Query(query): Query<AccessQuery>,
) -> Response {
    let Some(session) = auth::session(&cfg, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let app = match find_app(&cfg, &name).await {
        Ok(app) => app,
        Err(response) => return response,
    };
    let data = read_collections(&cfg, &app).await;
    let state = views::SchemaState { text: data.as_ref().map(|l| schema_text(l)).unwrap_or_default(), plan: None, warnings: vec![] };
    let notice = query.ok.as_deref().and_then(views::flash).map(|m| (false, m.to_string()));
    ([(header::CACHE_CONTROL, "no-store")], views::colecciones(&cfg, &app, &session.email, &session.csrf, &data, &state, notice)).into_response()
}

#[derive(serde::Deserialize)]
struct SchemaForm {
    csrf: String,
    action: String,
    schema: String,
}

/// Ver el plan o aplicar el esquema. Las peticiones al servicio no pasan con el candado de gestión
/// tomado: `pb::pooled` lo toma.
async fn change_collections(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Form(form): Form<SchemaForm>,
) -> Response {
    let session = auth::session(&cfg, &headers);
    if let Err(message) = key_form_error(session.as_ref().map(|s| s.csrf.as_str()), &form.csrf, same_origin(&headers)) {
        return (StatusCode::FORBIDDEN, [(header::CACHE_CONTROL, "no-store")], page(message)).into_response();
    }
    let session = session.expect("key_form_error exige sesión");
    let app = match find_app(&cfg, &name).await {
        Ok(app) => app,
        Err(response) => return response,
    };
    let outcome = apply_schema(&cfg, &app, &form).await;
    // Ver el plan no cambia nada: solo se anota el intento de aplicar.
    if form.action == "apply" {
        cfg.activity.record(&session.email, &app.name, "colecciones-apply", "", matches!(outcome, Ok(SchemaOutcome::Applied(_))));
    }
    match outcome {
        Ok(SchemaOutcome::Applied(warnings)) => {
            let code = if warnings.is_empty() { "schema" } else { "schema-warn" };
            Redirect::to(&format!("/apps/{}/colecciones?ok={code}", app.name)).into_response()
        }
        Ok(SchemaOutcome::Plan(plan, warnings)) => {
            render_collections(&cfg, &app, &session, &form.schema, StatusCode::OK, Some(plan), warnings, None).await
        }
        Err((status, message)) => {
            render_collections(&cfg, &app, &session, &form.schema, status, None, vec![], Some((true, message))).await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn render_collections(
    cfg: &Config, app: &docker::App, session: &auth::Session, text: &str, status: StatusCode,
    plan: Option<schema::Plan>, warnings: Vec<String>, notice: Option<(bool, String)>,
) -> Response {
    let data = read_collections(cfg, app).await;
    let state = views::SchemaState { text: text.to_string(), plan, warnings };
    (status, [(header::CACHE_CONTROL, "no-store")], views::colecciones(cfg, app, &session.email, &session.csrf, &data, &state, notice)).into_response()
}

enum SchemaOutcome {
    Plan(schema::Plan, Vec<String>),
    Applied(Vec<String>),
}

async fn apply_schema(cfg: &Config, app: &docker::App, form: &SchemaForm) -> Result<SchemaOutcome, Failure> {
    if form.schema.len() > 1_000_000 {
        return Err(bad("El esquema es demasiado grande (máximo 1 MB)."));
    }
    let input: serde_json::Value = serde_json::from_str(&form.schema)
        .map_err(|e| bad(&format!("JSON no válido (línea {}, columna {}).", e.line(), e.column())))?;
    match form.action.as_str() {
        "plan" => {
            let value = pb::pooled(cfg, app, |session| {
                let input = &input;
                async move {
                    let current = pb::collections(cfg, &session).await?;
                    Ok(match schema::validate(input, &current) {
                        Ok(warnings) => serde_json::json!({"plan": schema::plan(input, &current), "warnings": warnings}),
                        // Un esquema rechazado es un error del usuario, no del servicio: no se cierra la sesión.
                        Err(message) => serde_json::json!({"invalid": message}),
                    })
                }
            })
            .await
            .map_err(unavailable)?;
            if let Some(message) = value["invalid"].as_str() {
                return Err(bad(message));
            }
            let plan = serde_json::from_value(value["plan"].clone()).map_err(unavailable)?;
            let warnings = serde_json::from_value(value["warnings"].clone()).map_err(unavailable)?;
            Ok(SchemaOutcome::Plan(plan, warnings))
        }
        "apply" => {
            let value = pb::pooled(cfg, app, |session| {
                let input = &input;
                async move {
                    Ok(match pb::import_schema(cfg, &session, input).await? {
                        Ok(warnings) => serde_json::json!({"warnings": warnings}),
                        Err(message) => serde_json::json!({"invalid": message}),
                    })
                }
            })
            .await
            .map_err(unavailable)?;
            if let Some(message) = value["invalid"].as_str() {
                return Err(bad(message));
            }
            Ok(SchemaOutcome::Applied(serde_json::from_value(value["warnings"].clone()).map_err(unavailable)?))
        }
        _ => Err(bad("Acción no válida.")),
    }
}

/// Alta con contraseña inicial: devuelve el correo y la contraseña para mostrarlos una vez.
async fn create_account(cfg: &Config, app: &docker::App, form: &UsersForm) -> Result<(String, String), Failure> {
    let email = form.email.as_deref().unwrap_or_default().trim().to_lowercase();
    if !rauthy::valid_email(&email) {
        return Err(bad("Correo no válido."));
    }
    let groups = access_groups(cfg, app, form.access.is_some()).await?;
    match rauthy::create_with_password(cfg, &email, &groups).await {
        Ok((user, password)) => Ok((user.email, password)),
        Err((true, _)) => Err((StatusCode::BAD_GATEWAY, "La cuenta se creó, pero no se pudo fijar la contraseña. La persona puede usar el enlace del correo de alta, o puedes desactivarla desde la lista.".to_string())),
        Err((false, e)) => Err(upstream(e)),
    }
}

/// Grupos con los que se crea una cuenta nueva: el que da acceso a la app, si se pide.
async fn access_groups(cfg: &Config, app: &docker::App, grant: bool) -> Result<Vec<String>, Failure> {
    let mut groups = Vec::new();
    if grant {
        let client = rauthy::client(cfg, &app.name).await.map_err(upstream)?;
        if let Some(prefix) = rauthy::prefix_of(&client) {
            let all = rauthy::groups(cfg).await.map_err(upstream)?;
            match rauthy::invite_group(&all, &prefix) {
                Some(group) => groups.push(group.name.clone()),
                None => return Err(bad("No existe ningún grupo para dar acceso a esta app. Créalo antes en Rauthy.")),
            }
        }
    }
    Ok(groups)
}

async fn apply_users(cfg: &Config, app: &docker::App, form: &UsersForm, admin_email: &str) -> Result<&'static str, Failure> {
    match form.action.as_str() {
        "invite" => {
            let email = form.email.as_deref().unwrap_or_default().trim().to_lowercase();
            if !rauthy::valid_email(&email) {
                return Err(bad("Correo no válido."));
            }
            let groups = access_groups(cfg, app, form.access.is_some()).await?;
            rauthy::invite(cfg, &email, &groups).await.map_err(upstream)?;
            Ok("invited")
        }
        "enable" | "disable" => {
            let enable = form.action == "enable";
            let id = form.user.as_deref().unwrap_or_default();
            if !rauthy::valid_id(id) {
                return Err(bad("Usuario no válido."));
            }
            if !enable {
                let target = rauthy::detail(cfg, id).await.map_err(upstream)?;
                rauthy::can_disable(&target, admin_email).map_err(bad)?;
            }
            rauthy::set_enabled(cfg, id, enable).await.map_err(upstream)?;
            Ok(if enable { "enabled" } else { "disabled" })
        }
        _ => Err(bad("Acción no válida.")),
    }
}

type Failure = (StatusCode, String);
fn unavailable<E>(_: E) -> Failure {
    (StatusCode::BAD_GATEWAY, "No se pudo completar la operación con la app. Comprueba que está en marcha.".to_string())
}
fn bad(message: &str) -> Failure {
    (StatusCode::BAD_REQUEST, message.to_string())
}
fn upstream(error: String) -> Failure {
    (StatusCode::BAD_GATEWAY, rauthy::friendly(&error))
}

async fn apply_access(cfg: &Config, app: &docker::App, form: &AccessForm) -> Result<&'static str, Failure> {
    match form.action.as_str() {
        "add" | "remove" => {
            let add = form.action == "add";
            let user = form.user.as_deref().unwrap_or_default();
            let group = form.group.as_deref().unwrap_or_default();
            if !rauthy::valid_id(user) {
                return Err(bad("Usuario no válido."));
            }
            let client = rauthy::client(cfg, &app.name).await.map_err(upstream)?;
            let Some(prefix) = rauthy::prefix_of(&client) else {
                return Err(bad("La aplicación no tiene grupo exigido."));
            };
            let groups = rauthy::groups(cfg).await.map_err(upstream)?;
            if !rauthy::matching(&groups, &prefix).iter().any(|g| g.name == group) {
                return Err(bad("Ese grupo no cumple la restricción de la aplicación."));
            }
            let current = rauthy::user_groups(cfg, user).await.map_err(upstream)?;
            let new = rauthy::with_group(&current, group, add);
            if new != current {
                rauthy::set_user_groups(cfg, user, &new).await.map_err(upstream)?;
            }
            Ok(if add { "add" } else { "remove" })
        }
        "group" => {
            let value = form.group.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
            if !api::validate_group(&value) {
                return Err(bad("Grupo no válido: de 2 a 64 caracteres, letras, números y - _ / , : *"));
            }
            if let Some(prefix) = &value {
                let groups = rauthy::groups(cfg).await.map_err(upstream)?;
                if rauthy::matching(&groups, prefix).is_empty() {
                    return Err(bad("No existe ningún grupo que empiece por ese valor. Créalo antes en Rauthy."));
                }
            }
            let mut client = rauthy::client(cfg, &app.name).await.map_err(upstream)?;
            client["restrict_group_prefix"] = serde_json::json!(value);
            rauthy::save_client(cfg, &app.name, client).await.map_err(upstream)?;
            Ok("group")
        }
        "create-group" => {
            let name = form.group.as_deref().unwrap_or_default().trim().to_string();
            if !rauthy::valid_new_group(&name) {
                return Err(bad("Nombre de grupo no válido: de 2 a 64 caracteres, letras minúsculas, números y - _ / , : *"));
            }
            let existing = rauthy::groups(cfg).await.map_err(upstream)?;
            if existing.iter().any(|g| g.name == name) {
                return Err(bad("Ya existe un grupo con ese nombre."));
            }
            rauthy::create_group(cfg, &name).await.map_err(|e| {
                if e.contains("UNIQUE constraint") || e.contains("already in use") {
                    bad("Ya existe un grupo con ese nombre.")
                } else {
                    upstream(e)
                }
            })?;
            if form.restrict.is_none() {
                return Ok("group-created");
            }
            let mut client = rauthy::client(cfg, &app.name).await.map_err(upstream)?;
            client["restrict_group_prefix"] = serde_json::json!(name);
            rauthy::save_client(cfg, &app.name, client).await.map_err(upstream)?;
            Ok("group-created-set")
        }
        "redirects" => {
            let lines: Vec<String> = form.redirects.as_deref().unwrap_or_default()
                .lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
            let uris = api::validate_redirects(&lines).map_err(bad)?;
            let mut client = rauthy::client(cfg, &app.name).await.map_err(upstream)?;
            api::set_redirects(&cfg.app_url(&app.name, app.port), &mut client, uris).map_err(bad)?;
            rauthy::save_client(cfg, &app.name, client).await.map_err(upstream)?;
            Ok("redirects")
        }
        _ => Err(bad("Acción no válida.")),
    }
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
    let admin = auth::session(&cfg, &headers).map(|s| s.email).unwrap_or_default();
    let log = cfg.clone();
    let task = tokio::spawn(async move {
        let _guard = cfg.lock.lock().await;
        delete::delete_app(&cfg, &target).await
    });
    let outcome = task.await;
    log.activity.record(&admin, &name, "app-borrar", "", matches!(outcome, Ok(Ok(()))));
    match outcome {
        Ok(Ok(())) => (StatusCode::OK, page(&format!("<p>App {name} borrada.</p>{back}"))),
        Ok(Err(e)) => fail(StatusCode::BAD_GATEWAY, &e),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

pub(crate) fn same_origin(headers: &HeaderMap) -> bool {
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
    let admin = auth::session(&cfg, &headers).map(|s| s.email).unwrap_or_default();
    let log = cfg.clone();
    let logged = name.clone();
    let task = tokio::spawn(async move {
        let _guard = cfg.lock.lock().await;
        create::create_app(&cfg, &name).await
    });
    let outcome = task.await;
    log.activity.record(&admin, &logged, "app-crear", "", matches!(outcome, Ok(Ok(_))));
    match outcome {
        Ok(Ok(c)) => (
            StatusCode::OK,
            page(&format!(
                "<p>App creada: <a href=\"{u}/\">{u}</a> · <a href=\"{u}/_/\">Datos</a></p>\
                 <p>Grupo de acceso creado: <code>{group}</code>. Está vacío: añade a los usuarios desde Acceso.</p>\
                 <p><a href=\"/apps/{name}/acceso\">Configurar acceso</a></p>\
                 <p>Superusuario de PocketBase: <code>{}</code><br>\
                 Contraseña (no se volverá a mostrar): <code>{}</code></p><p>Para conectar tu web:</p>{}{back}",
                escape(&c.admin_email), c.admin_password, views::snippet(&c.url), u = c.url, group = escape(&c.group), name = logged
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

/// Clave de plataforma: permite crear apps desde una herramienta, sin entrar en el panel.
async fn platform_key(State(cfg): State<Arc<Config>>, headers: HeaderMap, Form(form): Form<ManageKey>) -> Response {
    let no_store = [(header::CACHE_CONTROL, "no-store")];
    let session = auth::session(&cfg, &headers);
    if let Err(message) = key_form_error(session.as_ref().map(|s| s.csrf.as_str()), &form.csrf, same_origin(&headers)) {
        return (StatusCode::FORBIDDEN, no_store, page(message)).into_response();
    }
    let session = session.expect("key_form_error exige sesión");
    if !["issue", "revoke"].contains(&form.action.as_str()) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    // Mismo candado que las altas: una revocación no se cruza con una en curso.
    let _guard = cfg.lock.lock().await;
    let result = {
        let mut store = cfg.keys.lock().unwrap();
        if form.action == "issue" {
            store.issue_platform().map(|token| format!(
                "<p>Clave de plataforma (solo se muestra esta vez):</p><pre>{token}</pre>\
                 <p>La anterior ha dejado de valer. Guárdala en LOBOBASE_PLATFORM_KEY, en el equipo desde el que se crearán las apps.</p>"))
        } else {
            store.revoke_platform().map(|_| "<p>Clave de plataforma revocada.</p>".into())
        }
    };
    cfg.activity.record(&session.email, "", &format!("plataforma-{}", form.action), "", result.is_ok());
    let (status, message) = match result {
        Ok(body) => (StatusCode::OK, body),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "<p>No se pudo guardar el cambio de clave.</p>".into()),
    };
    (status, no_store, page(&format!("{message}<p><a href=/>Volver</a></p>"))).into_response()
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
    let admin = auth::session(&cfg, &headers).map(|s| s.email).unwrap_or_default();
    cfg.activity.record(&admin, &app.name, &format!("clave-{}", form.action), "", result.is_ok());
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
pub(crate) fn key_form_error(session_csrf: Option<&str>, form_csrf: &str, same_origin: bool) -> Result<(), &'static str> {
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

/// Vuelca el HTML de las pestañas con datos de ejemplo para revisarlas con un navegador:
/// `UI_DUMP=/ruta cargo test volcar_vistas -- --ignored`
#[cfg(test)]
mod ui_dump {
    use super::*;
    use rauthy::{Access, Detail, Directory, Group, User};

    fn user(id: &str, email: &str, name: &str, login: Option<i64>) -> User {
        User { id: id.into(), email: email.into(), name: name.into(), last_login: login }
    }
    fn detail(u: User, enabled: bool, verified: bool, roles: &[&str], groups: &[&str]) -> Detail {
        Detail {
            user: u, enabled, verified,
            roles: roles.iter().map(|s| s.to_string()).collect(),
            groups: groups.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    #[ignore]
    fn volcar_vistas() {
        let dir = std::path::PathBuf::from(std::env::var("UI_DUMP").expect("UI_DUMP"));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = Config {
            keys: std::sync::Mutex::new(keys::Store::open(dir.join("keys")).unwrap()),
            limits: Default::default(),
            rauthy_url: "http://rauthy".into(),
            rauthy_public: "https://id.example.test/auth/v1".into(),
            rauthy_key: String::new(),
            panel_url: "https://panel.example.test".into(),
            client_secret: String::new(),
            admins: vec![],
            store: Default::default(),
            network: "n".into(),
            pb_image: "i".into(),
            admin_email: "a@example.test".into(),
            first_port: 8100,
            http: reqwest::Client::new(),
            lock: Default::default(),
            pool: Default::default(),
            activity: activity::Log::open(dir.join("act")),
            hide_native: false,
            app_url_template: Some("https://{name}.apps.example.test".into()),
        };
        let app = docker::App { id: "0".repeat(64), name: "ensayo1".into(), port: 8100, status: "Up 2 hours".into() };
        let long = "una.direccion.de.correo.bastante.larga@subdominio.dominio-largo.example.test";
        let access = Access {
            prefix: Some("ensayo1-users".into()),
            redirects: vec!["https://ensayo1.apps.example.test/".into(), "https://otra.example.test/entrada".into()],
            groups: vec![Group { id: "g1".into(), name: "ensayo1-users".into() }],
            members: vec![(
                Group { id: "g1".into(), name: "ensayo1-users".into() },
                vec![user("a1", "ana@example.test", "Ana", Some(1_797_458_548)), user("a2", long, "Nombre Apellido Largo", None)],
            )],
            candidates: vec![user("a3", "luis@example.test", "Luis", None), user("a4", long, "", None)],
        };
        let write = |name: &str, html: axum::response::Html<String>| std::fs::write(dir.join(name), html.0).unwrap();
        write("acceso.html", views::acceso(&cfg, &app, "admin@example.test", "csrf", &Ok(access), Some((false, "Usuario añadido al grupo.".into()))));
        let directory = Directory {
            prefix: Some("ensayo1-users".into()),
            truncated: false,
            users: vec![
                detail(user("a1", "ana@example.test", "Ana", Some(1_797_458_548)), true, true, &[], &["ensayo1-users"]),
                detail(user("a2", long, "Nombre Apellido Largo", None), true, false, &[], &["ensayo1-users"]),
                detail(user("a3", "luis@example.test", "Luis", Some(1_790_000_000)), false, true, &[], &[]),
                detail(user("a4", "admin@example.test", "Admin", Some(1_797_000_000)), true, true, &["rauthy_admin"], &["admin"]),
            ],
        };
        write("usuarios.html", views::usuarios(&cfg, &app, "admin@example.test", "csrf", &Ok(directory), &Some(vec![pb::AppUser { email: "ana@example.test".into(), created: "2026-12-16 10:00:00.000Z".into() }, pb::AppUser { email: "antiguo@example.test".into(), created: "2026-01-02 09:00:00.000Z".into() }]), Some((false, "Invitación enviada: el usuario recibirá un correo para fijar su contraseña.".into()))));
        write("usuarios-error.html", views::usuarios(&cfg, &app, "admin@example.test", "csrf", &Err("Rauthy no responde".into()), &None, Some((true, "Ese correo ya tiene cuenta. Dale acceso desde la pestaña Acceso.".into()))));
    }
}
