//! HTML de la pestaña «Apariencia».
use crate::appearance::{hex, Appearance, Palette};
use crate::{docker::App, escape, views, Config};
use axum::response::Html;

/// Imitación del login de Rauthy con las mismas variables CSS que usa él.
fn preview(name: &str, title: &str, a: &Appearance, palette: &Palette, mode: &str) -> String {
    let logo = if a.logo {
        format!(r#"<img src="/apps/{name}/apariencia/logo" alt="">"#)
    } else {
        r#"<span class="login-nologo">Logo de Rauthy</span>"#.into()
    };
    format!(
        r#"<figure><div class="login-preview" data-preview="{mode}" style="{style};--radius:{radius}">{logo}<strong>{title}</strong><span class="login-field">Correo</span><span class="login-button">Entrar</span><span class="login-link">Passkey</span></div><figcaption>Tema {label}</figcaption></figure>"#,
        style = escape(&palette.css()),
        radius = escape(&a.theme.border_radius),
        title = escape(title),
        label = if mode == "light" { "claro" } else { "oscuro" },
    )
}

fn image_card(name: &str, csrf_field: &str, kind: &str, title: &str, present: bool, hint: &str) -> String {
    let action = format!("/apps/{name}/apariencia");
    let current = if present {
        format!(r#"<div class="current-image current-{kind}"><img src="{action}/{kind}" alt="{title} actual"><form method="post" action="{action}" enctype="multipart/form-data">{csrf_field}<input name="action" type="hidden" value="{kind}-delete"><button>Quitar</button></form></div>"#)
    } else {
        r#"<p class="muted">Se usa el de Rauthy.</p>"#.into()
    };
    format!(r#"<section class="card"><h2>{title}</h2>{current}<form method="post" action="{action}" enctype="multipart/form-data">{csrf_field}<input name="action" type="hidden" value="{kind}"><label for="{kind}">Archivo PNG, JPEG o SVG (máx. 2 MB)</label><input id="{kind}" name="file" type="file" accept="image/png,image/jpeg,image/svg+xml" required><p class="hint">{hint}</p><button class="primary">Subir</button></form></section>"#)
}

pub fn page(
    cfg: &Config, app: &App, email: &str, csrf: &str,
    data: &Result<Appearance, String>, notice: Option<(bool, String)>,
) -> Html<String> {
    let name = escape(&app.name);
    let csrf_field = format!(r#"<input name="csrf" type="hidden" value="{}">"#, escape(csrf));
    let body = match data {
        Err(e) => format!(r#"<div class="card danger" role="alert">{}</div>"#, escape(e)),
        Ok(a) => {
            let action = format!("/apps/{name}/apariencia");
            let title = if a.name.is_empty() { format!("app-{}", app.name) } else { a.name.clone() };
            let color = |id: &str, label: &str, value: String| {
                format!(r#"<label class="color" for="{id}"><input id="{id}" name="{id}" type="color" value="{value}">{label}</label>"#)
            };
            let fields = [
                color("primary", "Color principal", hex(a.theme.light.action)),
                color("light", "Fondo del tema claro", hex(a.theme.light.bg)),
                color("dark", "Fondo del tema oscuro", hex(a.theme.dark.bg)),
            ].concat();
            let state = if a.custom { "Esta app tiene colores propios." } else { "Esta app usa los colores por defecto." };
            let reset = if a.custom {
                format!(r#"<form method="post" action="{action}" enctype="multipart/form-data" class="after">{csrf_field}<input name="action" type="hidden" value="colors-reset"><button>Volver a los colores por defecto</button></form>"#)
            } else {
                String::new()
            };
            let previews = preview(&name, &title, a, &a.theme.light, "light") + &preview(&name, &title, a, &a.theme.dark, "dark");
            let identity = format!(
                r#"<section class="card"><h2>Identidad</h2><form method="post" action="{action}" enctype="multipart/form-data">{csrf_field}<input name="action" type="hidden" value="identity"><label for="name">Nombre visible</label><input id="name" name="name" value="{}" minlength="2" maxlength="64" required autocomplete="off"><p class="hint">Solo cambia el título del login; la app se sigue llamando <code>{name}</code>.</p><label for="uri" class="next">Dirección de la app</label><input id="uri" name="uri" type="url" value="{}" maxlength="256" placeholder="https://…" autocomplete="off"><p class="hint">Opcional. Añade al login un enlace para volver a la app.</p><button class="primary">Guardar</button></form></section>"#,
                escape(&a.name), escape(&a.uri)
            );
            let logo = image_card(&name, &csrf_field, "logo", "Logo", a.logo, "Mínimo 84 píxeles de alto. Puede ser apaisado, hasta 4:1.");
            let favicon = image_card(&name, &csrf_field, "favicon", "Favicon", a.favicon, "Icono de la pestaña del navegador. Mejor cuadrado, de 32 píxeles o más.");
            format!(r#"<p class="muted">Así verán la pantalla de login quienes entren en <strong>{name}</strong>. La cuenta sigue siendo la misma para todas las apps.</p><div class="detail-grid even"><div>{identity}<section class="card"><h2>Colores</h2><p class="muted">{state}</p><form method="post" action="{action}" enctype="multipart/form-data" data-theme-url="{action}/tema">{csrf_field}<input name="action" type="hidden" value="colors">{fields}<p class="hint">El resto del tema se calcula. Si el color principal no se lee bien sobre el fondo, se aclara u oscurece lo justo. Guardar sustituye los colores ajustados a mano en Rauthy.</p><button class="primary">Guardar colores</button></form>{reset}</section></div><div><section class="card"><h2>Vista previa</h2><div class="login-previews">{previews}</div><p class="hint" id="theme-status" role="status">Aproximada. Quien entra ve el tema claro u oscuro según su dispositivo.</p></section>{logo}{favicon}</div></div>"#)
        }
    };
    let page = format!("{}{}{body}", views::app_header(cfg, app, "apariencia"), views::notice_html(notice));
    views::authenticated(cfg, email, csrf, &page)
}
