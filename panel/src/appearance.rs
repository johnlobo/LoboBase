//! Pestaña «Apariencia»: nombre, enlace, logo, favicon y colores de la pantalla de login de cada
//! app. Todo se guarda en su cliente de Rauthy; el panel no conserva ninguna copia.
use crate::{appearanceviews, auth, create, docker::App, find_app, key_form_error, page, rauthy, same_origin, views, Config, Failure};
use axum::{
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Json,
};
use reqwest::Method;
use serde_json::{json, Value};
use std::sync::Arc;

/// Tamaño máximo de una imagen subida (Rauthy admite más, pero un logo no lo necesita).
pub const MAX_IMAGE: usize = 2 * 1024 * 1024;
/// Contraste mínimo de WCAG AA para texto normal, y el reforzado para los títulos.
const READABLE: f64 = 4.5;
const STRONG: f64 = 7.0;

/// Tono (0-360), saturación y luminosidad (0-100), como los guarda Rauthy.
pub type Hsl = [u16; 3];

/// Valores CSS de Rauthy, con los mismos nombres de variable que usa su login.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Palette {
    pub text: Hsl,
    pub text_high: Hsl,
    pub bg: Hsl,
    pub bg_high: Hsl,
    pub action: Hsl,
    pub accent: Hsl,
    pub error: Hsl,
    pub btn_text: String,
    pub theme_sun: String,
    pub theme_moon: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Theme {
    pub client_id: String,
    pub light: Palette,
    pub dark: Palette,
    pub border_radius: String,
}

impl Palette {
    /// Declaraciones CSS para la vista previa. Quien las ponga en HTML debe escaparlas.
    pub fn css(&self) -> String {
        let v = |c: Hsl| format!("{} {}% {}%", c[0], c[1], c[2]);
        format!(
            "--text:{};--text-high:{};--bg:{};--bg-high:{};--action:{};--btn-text:{}",
            v(self.text), v(self.text_high), v(self.bg), v(self.bg_high), v(self.action), self.btn_text
        )
    }
}

/// Lo que elige el administrador; el resto del tema se calcula.
#[derive(Debug, PartialEq, serde::Deserialize)]
pub struct Colors {
    pub primary: String,
    pub light: String,
    pub dark: String,
}

pub struct Appearance {
    pub name: String,
    pub uri: String,
    pub logo: bool,
    pub favicon: bool,
    pub theme: Theme,
    /// La app tiene tema propio y no el que Rauthy trae por defecto.
    pub custom: bool,
}

#[derive(Clone, Copy)]
pub enum Asset {
    Logo,
    Favicon,
}

impl Asset {
    pub fn parse(s: &str) -> Option<Asset> {
        match s {
            "logo" => Some(Asset::Logo),
            "favicon" => Some(Asset::Favicon),
            _ => None,
        }
    }

    fn path(self, app: &str) -> String {
        format!("/clients/app-{app}/{}", match self { Asset::Logo => "logo", Asset::Favicon => "favicon" })
    }
}

// ---- Color ----

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let digits = s.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(digits, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

pub fn to_hsl(rgb: [u8; 3]) -> Hsl {
    let [r, g, b] = rgb.map(|c| f64::from(c) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d == 0.0 {
        return [0, 0, (l * 100.0).round() as u16];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [(h * 60.0).round() as u16 % 360, (s * 100.0).round() as u16, (l * 100.0).round() as u16]
}

pub fn to_rgb(hsl: Hsl) -> [u8; 3] {
    let (h, s, l) = (f64::from(hsl[0] % 360) / 30.0, f64::from(hsl[1]) / 100.0, f64::from(hsl[2]) / 100.0);
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + h) % 12.0;
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    })
}

pub fn hex(hsl: Hsl) -> String {
    let [r, g, b] = to_rgb(hsl);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn luminance(hsl: Hsl) -> f64 {
    let [r, g, b] = to_rgb(hsl).map(|c| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Contraste de WCAG entre dos colores, de 1 a 21.
pub fn contrast(a: Hsl, b: Hsl) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Oscurece (o aclara) un color lo justo para que se lea sobre todos esos fondos.
fn readable(mut color: Hsl, on: &[Hsl], darken: bool, min: f64) -> Hsl {
    while on.iter().any(|bg| contrast(color, *bg) < min) {
        match (darken, color[2]) {
            (true, 0) | (false, 100) => break,
            (true, _) => color[2] -= 1,
            (false, _) => color[2] += 1,
        }
    }
    color
}

/// Fondo de campos y zonas resaltadas.
fn raised(bg: Hsl, light: bool) -> Hsl {
    [bg[0], bg[1], if light { bg[2].saturating_sub(7) } else { (bg[2] + 9).min(100) }]
}

fn palette(primary: Hsl, bg: Hsl, light: bool) -> Palette {
    let bg_high = raised(bg, light);
    let on = [bg, bg_high];
    let grey = |l| [bg[0], bg[1].min(15), l];
    let action = readable(primary, &on, light, READABLE);
    let (white, black) = ([0, 0, 100], [0, 0, 7]);
    Palette {
        text: readable(grey(if light { 37 } else { 75 }), &on, light, READABLE),
        text_high: readable(grey(if light { 20 } else { 92 }), &on, light, STRONG),
        bg,
        bg_high,
        action,
        accent: action,
        error: readable([15, 100, if light { 37 } else { 60 }], &on, light, READABLE),
        btn_text: if contrast(white, action) >= contrast(black, action) { "#ffffff" } else { "#121212" }.into(),
        theme_sun: "hsla(var(--action) / .7)".into(),
        theme_moon: "hsla(var(--accent) / .85)".into(),
    }
}

/// Tema completo a partir de los tres colores elegidos.
pub fn theme(app: &str, colors: &Colors, border_radius: String) -> Result<Theme, &'static str> {
    let parse = |s: &str| parse_hex(s).map(to_hsl).ok_or("Color no válido: usa el formato #rrggbb.");
    let (primary, light, dark) = (parse(&colors.primary)?, parse(&colors.light)?, parse(&colors.dark)?);
    // El fondo resaltado es el más difícil: si admite un título legible, el resto también.
    if contrast(raised(light, true), [0, 0, 0]) < STRONG {
        return Err("El fondo del tema claro es demasiado oscuro para leer texto encima.");
    }
    if contrast(raised(dark, false), [0, 0, 100]) < STRONG {
        return Err("El fondo del tema oscuro es demasiado claro para leer texto encima.");
    }
    Ok(Theme {
        client_id: format!("app-{app}"),
        light: palette(primary, light, true),
        dark: palette(primary, dark, false),
        border_radius,
    })
}

// ---- Validación ----

pub fn valid_display_name(s: &str) -> bool {
    (2..=64).contains(&s.chars().count()) && s.chars().all(|c| c.is_alphanumeric() || " ()._-".contains(c))
}

/// Dirección de la app para el enlace del login. Vacía la quita.
pub fn valid_uri(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    // Rauthy admite solo estos caracteres; así el rechazo llega con un mensaje claro.
    let plain = s.len() <= 256 && s.chars().all(|c| c.is_ascii_alphanumeric() || ".:/_-&?=~!$'()*+%".contains(c));
    plain && reqwest::Url::parse(s).is_ok_and(|u| match u.scheme() {
        "https" => u.host_str().is_some(),
        "http" => u.host_str() == Some("localhost"),
        _ => false,
    })
}

/// Tipo real de la imagen según su contenido: ni el nombre ni el tipo declarado son de fiar.
pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }
    let text = std::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}').trim_start();
    (text.starts_with("<svg") || (text.starts_with("<?xml") || text.starts_with("<!")) && text.contains("<svg"))
        .then_some("image/svg+xml")
}

// ---- Rauthy ----

pub async fn load(cfg: &Config, app: &str) -> Result<Appearance, String> {
    let theme_path = format!("/theme/app-{app}");
    let (client, theme, logo, favicon) = tokio::join!(
        rauthy::client(cfg, app),
        create::rauthy(cfg, Method::POST, &theme_path, None),
        asset(cfg, app, Asset::Logo),
        asset(cfg, app, Asset::Favicon),
    );
    let client = client?;
    let theme: Theme = serde_json::from_value(theme?).map_err(|e| e.to_string())?;
    let text = |key: &str| client[key].as_str().unwrap_or_default().to_string();
    Ok(Appearance {
        name: text("name"),
        uri: text("client_uri"),
        logo: logo?.is_some(),
        favicon: favicon?.is_some(),
        custom: theme.client_id == format!("app-{app}"),
        theme,
    })
}

/// Imagen guardada en Rauthy, con su tipo; `None` si la app no tiene.
pub async fn asset(cfg: &Config, app: &str, asset: Asset) -> Result<Option<(String, Vec<u8>)>, String> {
    let res = cfg.http.get(format!("{}{}", cfg.rauthy_url, asset.path(app))).send().await.map_err(|e| e.to_string())?;
    if res.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !res.status().is_success() {
        return Err(format!("{} respondió {}", asset.path(app), res.status()));
    }
    let mime = res.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("application/octet-stream").to_string();
    Ok(Some((mime, res.bytes().await.map_err(|e| e.to_string())?.to_vec())))
}

#[derive(Default)]
pub struct Form {
    pub csrf: String,
    pub action: String,
    pub name: String,
    pub uri: String,
    pub primary: String,
    pub light: String,
    pub dark: String,
    pub file: Vec<u8>,
}

/// Acciones conocidas: solo estas llegan al registro de actividad.
pub const ACTIONS: [&str; 7] = ["identity", "logo", "logo-delete", "favicon", "favicon-delete", "colors", "colors-reset"];

fn bad(message: &str) -> Failure {
    (StatusCode::BAD_REQUEST, message.to_string())
}

fn upstream(error: String) -> Failure {
    (StatusCode::BAD_GATEWAY, friendly(&error))
}

/// Como `rauthy::friendly`, sin sus mensajes sobre cuentas de usuario.
pub fn friendly(error: &str) -> String {
    if error.contains("respondió 400") {
        return "Rauthy ha rechazado los datos.".into();
    }
    if error.contains("respondió 404") {
        return "Rauthy no encuentra el cliente de esta app.".into();
    }
    rauthy::friendly(error)
}

async fn upload(cfg: &Config, app: &str, asset: Asset, bytes: Vec<u8>) -> Result<(), Failure> {
    if bytes.is_empty() {
        return Err(bad("Elige una imagen."));
    }
    let mime = image_type(&bytes).ok_or_else(|| bad("Formato no admitido: usa PNG, JPEG o SVG."))?;
    let part = reqwest::multipart::Part::bytes(bytes).file_name("imagen").mime_str(mime).map_err(|e| upstream(e.to_string()))?;
    let req = cfg.http.put(format!("{}{}", cfg.rauthy_url, asset.path(app)))
        .header("Authorization", format!("API-Key {}", cfg.rauthy_key))
        .multipart(reqwest::multipart::Form::new().part("file", part));
    create::send(req).await.map(|_| ()).map_err(|e| {
        if e.contains("size must be at least") {
            bad(match asset {
                Asset::Logo => "La imagen es demasiado pequeña: el logo necesita al menos 84 píxeles de alto.",
                Asset::Favicon => "La imagen es demasiado pequeña: el favicon necesita al menos 32 píxeles de lado.",
            })
        } else if e.contains("respondió 4") && !e.contains("Needed: ") {
            bad("Rauthy no ha podido leer la imagen. Prueba con otro archivo.")
        } else {
            upstream(e)
        }
    })
}

pub async fn apply(cfg: &Config, app: &App, form: Form) -> Result<&'static str, Failure> {
    let name = app.name.as_str();
    match form.action.as_str() {
        "identity" => {
            let (display, uri) = (form.name.trim(), form.uri.trim());
            if !valid_display_name(display) {
                return Err(bad("Nombre no válido: de 2 a 64 caracteres; letras, números, espacios y ( ) . _ -"));
            }
            if !valid_uri(uri) {
                return Err(bad("Dirección no válida: usa https:// (o http://localhost), sin espacios ni #."));
            }
            let mut client = rauthy::client(cfg, name).await.map_err(upstream)?;
            client["name"] = json!(display);
            client["client_uri"] = if uri.is_empty() { Value::Null } else { json!(uri) };
            rauthy::save_client(cfg, name, client).await.map_err(upstream)?;
            Ok("look-identity")
        }
        "logo" | "favicon" => {
            let asset = Asset::parse(&form.action).expect("acción comprobada");
            upload(cfg, name, asset, form.file).await?;
            Ok("look-image")
        }
        "logo-delete" | "favicon-delete" => {
            let asset = Asset::parse(form.action.trim_end_matches("-delete")).expect("acción comprobada");
            create::rauthy(cfg, Method::DELETE, &asset.path(name), None).await.map_err(upstream)?;
            Ok("look-image-deleted")
        }
        "colors" => {
            let path = format!("/theme/app-{name}");
            let current: Theme = create::rauthy(cfg, Method::POST, &path, None).await
                .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())).map_err(upstream)?;
            let colors = Colors { primary: form.primary, light: form.light, dark: form.dark };
            let new = theme(name, &colors, current.border_radius).map_err(bad)?;
            create::rauthy(cfg, Method::PUT, &path, Some(json!(new))).await.map_err(upstream)?;
            Ok("look-colors")
        }
        "colors-reset" => {
            create::rauthy(cfg, Method::DELETE, &format!("/theme/app-{name}"), None).await.map_err(upstream)?;
            Ok("look-reset")
        }
        _ => Err(bad("Acción no válida.")),
    }
}

// ---- Rutas ----

#[derive(serde::Deserialize)]
pub struct Notice {
    ok: Option<String>,
}

pub async fn show(
    State(cfg): State<Arc<Config>>, headers: HeaderMap, Path(name): Path<String>, Query(query): Query<Notice>,
) -> Response {
    let Some(session) = auth::session(&cfg, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let app = match find_app(&cfg, &name).await {
        Ok(app) => app,
        Err(response) => return response,
    };
    let data = load(&cfg, &app.name).await.map_err(|e| friendly(&e));
    let notice = query.ok.as_deref().and_then(views::flash).map(|m| (false, m.to_string()));
    ([(header::CACHE_CONTROL, "no-store")], appearanceviews::page(&cfg, &app, &session.email, &session.csrf, &data, notice)).into_response()
}

/// Tema calculado para la vista previa, sin guardar nada.
pub async fn preview(
    State(cfg): State<Arc<Config>>, headers: HeaderMap, Path(name): Path<String>, Query(colors): Query<Colors>,
) -> Response {
    if auth::session(&cfg, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let result = theme(&name, &colors, String::new());
    let (status, body) = match result {
        Ok(t) => (StatusCode::OK, json!({ "light": t.light.css(), "dark": t.dark.css() })),
        Err(e) => (StatusCode::BAD_REQUEST, json!({ "error": e })),
    };
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

/// Sirve la imagen desde el panel. Un SVG abierto directamente no puede ejecutar nada aquí.
pub async fn image(
    State(cfg): State<Arc<Config>>, headers: HeaderMap, Path((name, kind)): Path<(String, String)>,
) -> Response {
    if auth::session(&cfg, &headers).is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(kind) = Asset::parse(&kind).filter(|_| create::valid_name(&name)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match asset(&cfg, &name, kind).await {
        Ok(Some((mime, bytes))) if mime.starts_with("image/") => (
            [
                (header::CONTENT_TYPE, mime.as_str()),
                (header::CACHE_CONTROL, "no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (header::CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'; style-src 'unsafe-inline'"),
            ],
            bytes,
        ).into_response(),
        Ok(_) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::BAD_GATEWAY.into_response(),
    }
}

async fn read_form(mut multipart: Multipart) -> Result<Form, Failure> {
    let unreadable = |e: axum::extract::multipart::MultipartError| match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => too_large(),
        _ => bad("No se pudo leer el formulario."),
    };
    let mut form = Form::default();
    while let Some(field) = multipart.next_field().await.map_err(unreadable)? {
        let name = field.name().unwrap_or_default().to_string();
        if name == "file" {
            form.file = field.bytes().await.map_err(unreadable)?.to_vec();
            if form.file.len() > MAX_IMAGE {
                return Err(too_large());
            }
            continue;
        }
        let value = field.text().await.map_err(unreadable)?;
        match name.as_str() {
            "csrf" => form.csrf = value,
            "action" => form.action = value,
            "name" => form.name = value,
            "uri" => form.uri = value,
            "primary" => form.primary = value,
            "light" => form.light = value,
            "dark" => form.dark = value,
            _ => {}
        }
    }
    Ok(form)
}

fn too_large() -> Failure {
    (StatusCode::PAYLOAD_TOO_LARGE, "La imagen supera los 2 MB.".into())
}

pub async fn change(
    State(cfg): State<Arc<Config>>, headers: HeaderMap, Path(name): Path<String>, multipart: Multipart,
) -> Response {
    // La sesión y el origen se miran antes de leer el archivo; el csrf viaja dentro del formulario.
    let session = auth::session(&cfg, &headers);
    let expected = session.as_ref().map(|s| s.csrf.as_str());
    let forbidden = |message: &str| (StatusCode::FORBIDDEN, [(header::CACHE_CONTROL, "no-store")], page(message)).into_response();
    if let Err(message) = key_form_error(expected, expected.unwrap_or_default(), same_origin(&headers)) {
        return forbidden(message);
    }
    let form = read_form(multipart).await;
    if let Ok(form) = &form {
        if let Err(message) = key_form_error(expected, &form.csrf, true) {
            return forbidden(message);
        }
    }
    let session = session.expect("key_form_error exige sesión");
    let app = match find_app(&cfg, &name).await {
        Ok(app) => app,
        Err(response) => return response,
    };
    let result = match form {
        Ok(form) => {
            let action = form.action.clone();
            let _guard = cfg.lock.lock().await;
            let result = apply(&cfg, &app, form).await;
            if ACTIONS.contains(&action.as_str()) {
                cfg.activity.record(&session.email, &app.name, &format!("apariencia-{action}"), "", result.is_ok());
            }
            result
        }
        Err(failure) => Err(failure),
    };
    match result {
        Ok(code) => Redirect::to(&format!("/apps/{}/apariencia?ok={code}", app.name)).into_response(),
        Err((status, message)) => {
            let data = load(&cfg, &app.name).await.map_err(|e| friendly(&e));
            (status, [(header::CACHE_CONTROL, "no-store")],
                appearanceviews::page(&cfg, &app, &session.email, &session.csrf, &data, Some((true, message)))).into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors(primary: &str, light: &str, dark: &str) -> Colors {
        Colors { primary: primary.into(), light: light.into(), dark: dark.into() }
    }

    #[test]
    fn convierte_entre_hex_y_hsl() {
        for (text, hsl) in [("#ff0000", [0, 100, 50]), ("#00ff00", [120, 100, 50]), ("#0000ff", [240, 100, 50]), ("#ffffff", [0, 0, 100]), ("#000000", [0, 0, 0])] {
            assert_eq!(to_hsl(parse_hex(text).unwrap()), hsl);
            assert_eq!(hex(hsl), text);
        }
        for text in ["", "ff0000", "#fff", "#gg0000", "#ff00000", "#ñ0000", "#+f0000"] {
            assert_eq!(parse_hex(text), None, "{text}");
        }
    }

    #[test]
    fn contraste_de_referencia() {
        assert!((contrast([0, 0, 0], [0, 0, 100]) - 21.0).abs() < 0.01);
        assert!((contrast([0, 0, 50], [0, 0, 50]) - 1.0).abs() < 0.01);
    }

    /// Cualquier color principal, incluso amarillo, blanco o negro, deja textos y botones legibles.
    #[test]
    fn todo_tema_aceptado_es_legible() {
        let mut accepted = 0;
        for r in (0..=255).step_by(51) {
            for g in (0..=255).step_by(51) {
                for b in (0..=255).step_by(51) {
                    let any = format!("#{r:02x}{g:02x}{b:02x}");
                    for c in [colors(&any, "#ffffff", "#000000"), colors("#4855df", &any, "#101418"), colors("#ffd400", "#faf7f2", &any)] {
                        let Ok(t) = theme("demo", &c, "5px".into()) else { continue };
                        accepted += 1;
                        for p in [&t.light, &t.dark] {
                            for bg in [p.bg, p.bg_high] {
                                assert!(contrast(p.text, bg) >= READABLE, "{c:?} {p:?}");
                                assert!(contrast(p.text_high, bg) >= STRONG, "{c:?} {p:?}");
                                assert!(contrast(p.action, bg) >= READABLE, "{c:?} {p:?}");
                                assert!(contrast(p.error, bg) >= READABLE, "{c:?} {p:?}");
                            }
                            let button = to_hsl(parse_hex(&p.btn_text).unwrap());
                            assert!(contrast(button, p.action) >= READABLE, "{c:?} {p:?}");
                        }
                    }
                }
            }
        }
        assert!(accepted > 250);
    }

    #[test]
    fn conserva_los_colores_elegidos_si_ya_se_leen() {
        let t = theme("demo", &colors("#1d4ed8", "#ffffff", "#0b1220"), "8px".into()).unwrap();
        assert_eq!(t.client_id, "app-demo");
        assert_eq!(t.light.action, to_hsl(parse_hex("#1d4ed8").unwrap()));
        assert_eq!(t.light.bg, [0, 0, 100]);
        assert_eq!(t.border_radius, "8px");
    }

    #[test]
    fn rechaza_fondos_cambiados_de_tema() {
        assert!(theme("demo", &colors("#1d4ed8", "#111111", "#0b1220"), "5px".into()).is_err());
        assert!(theme("demo", &colors("#1d4ed8", "#ffffff", "#eeeeee"), "5px".into()).is_err());
        assert!(theme("demo", &colors("azul", "#ffffff", "#000000"), "5px".into()).is_err());
    }

    #[test]
    fn valida_nombre_y_direccion() {
        for ok in ["CRTrainer", "Alemán (sprechen)", "app_1.0-b"] { assert!(valid_display_name(ok), "{ok}"); }
        for no in ["", "a", "<b>x</b>", "a\nb", "uno & dos"] { assert!(!valid_display_name(no), "{no}"); }
        assert!(!valid_display_name(&"a".repeat(65)));
        for ok in ["", "https://x.example.test/", "https://x.test/a?b=1", "http://localhost:3000"] { assert!(valid_uri(ok), "{ok}"); }
        for no in ["http://x.test", "javascript:alert(1)", "https://u@x.test", "https://x.test/#a", "https://x.test/\"", "x.test"] { assert!(!valid_uri(no), "{no}"); }
    }

    #[test]
    fn reconoce_la_imagen_por_su_contenido() {
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\nresto"), Some("image/png"));
        assert_eq!(image_type(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_type(b"<?xml version=\"1.0\"?>\n<svg/>"), Some("image/svg+xml"));
        assert_eq!(image_type(b"  <svg xmlns=\"\"/>"), Some("image/svg+xml"));
        for no in [&b"GIF89a"[..], b"<html><svg/></html>", b"", b"hola"] { assert_eq!(image_type(no), None); }
    }
}
