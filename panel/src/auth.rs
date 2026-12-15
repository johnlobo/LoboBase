//! Login del panel con Rauthy (código de autorización + PKCE). Sesiones en memoria.
use crate::{create::random_hex, Config};
use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{AppendHeaders, IntoResponse, Redirect, Response},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const LOGIN_TTL: Duration = Duration::from_secs(300);
const SESSION_TTL: Duration = Duration::from_secs(8 * 3600);
const MAX_PENDING: usize = 100;

struct Pending {
    state: String,
    verifier: String,
    created: Instant,
}

#[derive(Clone)]
pub struct Session {
    pub email: String,
    /// Debe acompañar a todo formulario que cambie algo.
    pub csrf: String,
    /// Se entrega a Rauthy al salir, para cerrar también su sesión.
    id_token: Option<String>,
    created: Instant,
}

#[derive(Default)]
pub struct Store {
    pending: Mutex<HashMap<String, Pending>>,
    sessions: Mutex<HashMap<String, Session>>,
}

/// Con HTTPS, el prefijo `__Host-` impide que otros subdominios fijen o lean la cookie.
fn cookie_name(cfg: &Config, base: &str) -> String {
    if cfg.panel_url.starts_with("https://") {
        format!("__Host-{base}")
    } else {
        base.to_string()
    }
}

fn set_cookie(cfg: &Config, base: &str, value: &str, max_age: u64) -> String {
    let secure = if cfg.panel_url.starts_with("https://") { "; Secure" } else { "" };
    format!(
        "{}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}",
        cookie_name(cfg, base)
    )
}

fn cookie(cfg: &Config, headers: &HeaderMap, base: &str) -> Option<String> {
    let name = cookie_name(cfg, base);
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

pub fn session(cfg: &Config, headers: &HeaderMap) -> Option<Session> {
    let id = cookie(cfg, headers, "panel_session")?;
    let mut sessions = cfg.store.sessions.lock().unwrap();
    sessions.retain(|_, s| s.created.elapsed() < SESSION_TTL);
    sessions.get(&id).cloned()
}

/// Cierra la sesión del panel y la de Rauthy. Sin ello, Rauthy sigue reconociéndote y el panel
/// vuelve a abrirse solo al recargar.
pub fn end_session(cfg: &Config, headers: &HeaderMap) -> Response {
    let ended = cookie(cfg, headers, "panel_session").and_then(|id| cfg.store.sessions.lock().unwrap().remove(&id));
    let clear = set_cookie(cfg, "panel_session", "", 0);
    let target = ended.and_then(|s| s.id_token).and_then(|hint| {
        reqwest::Url::parse_with_params(
            &format!("{}/oidc/logout", cfg.rauthy_public),
            [("id_token_hint", hint), ("post_logout_redirect_uri", format!("{}/salido", cfg.panel_url))],
        )
        .ok()
    });
    match target {
        Some(url) => (AppendHeaders([(header::SET_COOKIE, clear)]), Redirect::to(url.as_str())).into_response(),
        None => (AppendHeaders([(header::SET_COOKIE, clear)]), signed_out_page()).into_response(),
    }
}

/// Destino al que Rauthy devuelve tras cerrar su sesión.
pub async fn signed_out() -> Response {
    signed_out_page()
}

fn signed_out_page() -> Response {
    crate::page("<p>Sesión cerrada. <a href=/login>Entrar</a></p>").into_response()
}

pub async fn login(State(cfg): State<Arc<Config>>) -> Response {
    let (id, state, verifier) = (random_hex(32), random_hex(16), random_hex(32));
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let url = reqwest::Url::parse_with_params(
        &format!("{}/oidc/authorize", cfg.rauthy_public),
        [
            ("client_id", "panel"),
            ("redirect_uri", &format!("{}/callback", cfg.panel_url)),
            ("response_type", "code"),
            ("scope", "openid email"),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .expect("RAUTHY_PUBLIC_URL no es una URL");

    {
        let mut pending = cfg.store.pending.lock().unwrap();
        pending.retain(|_, p| p.created.elapsed() < LOGIN_TTL);
        if pending.len() >= MAX_PENDING {
            return (StatusCode::TOO_MANY_REQUESTS, "Demasiados intentos; espera unos minutos").into_response();
        }
        pending.insert(id.clone(), Pending { state, verifier, created: Instant::now() });
    }
    let c = set_cookie(&cfg, "panel_login", &id, LOGIN_TTL.as_secs());
    (AppendHeaders([(header::SET_COOKIE, c)]), Redirect::to(url.as_str())).into_response()
}

#[derive(serde::Deserialize)]
pub struct Callback {
    code: Option<String>,
    state: Option<String>,
}

pub async fn callback(
    State(cfg): State<Arc<Config>>,
    headers: HeaderMap,
    Query(q): Query<Callback>,
) -> Response {
    match finish(&cfg, &headers, q).await {
        Ok(session) => {
            let id = random_hex(32);
            cfg.store.sessions.lock().unwrap().insert(id.clone(), session);
            let cookies = [
                (header::SET_COOKIE, set_cookie(&cfg, "panel_session", &id, SESSION_TTL.as_secs())),
                (header::SET_COOKIE, set_cookie(&cfg, "panel_login", "", 0)),
            ];
            (AppendHeaders(cookies), Redirect::to("/")).into_response()
        }
        Err(e) => (
            StatusCode::FORBIDDEN,
            crate::page(&format!("<p>{}</p><p><a href=/login>Reintentar</a></p>", crate::escape(&e))),
        )
            .into_response(),
    }
}

async fn finish(cfg: &Config, headers: &HeaderMap, q: Callback) -> Result<Session, String> {
    // El intento se consume aquí: cada `state` sirve una sola vez y solo en el navegador que lo pidió.
    let pending = cookie(cfg, headers, "panel_login")
        .and_then(|id| cfg.store.pending.lock().unwrap().remove(&id))
        .filter(|p| p.created.elapsed() < LOGIN_TTL)
        .ok_or("El intento de acceso ha caducado")?;
    if q.state.as_deref() != Some(pending.state.as_str()) {
        return Err("El acceso no coincide con el intento iniciado".into());
    }
    let code = q.code.ok_or("Rauthy no devolvió un código")?;

    let token = crate::create::send(cfg.http.post(format!("{}/oidc/token", cfg.rauthy_url)).form(&[
        ("grant_type", "authorization_code"),
        ("client_id", "panel"),
        ("client_secret", &cfg.client_secret),
        ("code", &code),
        ("code_verifier", &pending.verifier),
        ("redirect_uri", &format!("{}/callback", cfg.panel_url)),
    ]))
    .await?;
    let access = token["access_token"].as_str().ok_or("Rauthy no devolvió token")?;
    let id_token = token["id_token"].as_str().map(str::to_string);
    let user = crate::create::send(
        cfg.http.get(format!("{}/oidc/userinfo", cfg.rauthy_url)).bearer_auth(access),
    )
    .await?;

    let email = user["email"].as_str().unwrap_or_default().to_lowercase();
    if user["email_verified"] != Value::Bool(true) || !cfg.admins.contains(&email) {
        return Err("Tu usuario no está autorizado para usar el panel".into());
    }
    Ok(Session { email, csrf: random_hex(32), id_token, created: Instant::now() })
}
