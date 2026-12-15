//! Icono y favicon embebidos: no necesitan un directorio estático en producción.
use axum::{http::header, response::IntoResponse};

fn asset(bytes: &'static [u8], mime: &'static str) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        bytes,
    )
}

pub async fn icon() -> impl IntoResponse {
    asset(include_bytes!("../assets/lobobase-192.png"), "image/png")
}

pub async fn favicon_png() -> impl IntoResponse {
    asset(include_bytes!("../assets/favicon-32.png"), "image/png")
}

pub async fn favicon_ico() -> impl IntoResponse {
    asset(include_bytes!("../assets/favicon.ico"), "image/x-icon")
}
