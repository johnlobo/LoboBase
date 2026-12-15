//! «Borrar app»: elimina su cliente en Rauthy, su contenedor y sus datos.
use crate::docker::{docker, list_apps};
use crate::{create::rauthy, Config};
use reqwest::Method;

pub async fn delete_app(cfg: &Config, name: &str) -> Result<(), String> {
    // Solo se borra lo que el panel reconoce como app suya.
    if !list_apps(&cfg.network)
        .await?
        .iter()
        .any(|a| a.name == name)
    {
        return Err(format!("La app «{name}» no existe"));
    }
    // Revoca antes de cualquier eliminación, también si la operación queda a medias.
    cfg.keys.lock().unwrap().revoke(name)?;
    let container = format!("suite-app-{name}");

    // Primero el cliente: si falla, no se ha destruido nada. Un 404 es un reintento.
    if let Err(e) = rauthy(cfg, Method::DELETE, &format!("/clients/app-{name}"), None).await {
        if !e.contains("404 Not Found") {
            return Err(e);
        }
    }
    docker(&["rm", "-f", &container]).await?;
    let volume = format!("{container}-data");
    docker(&["volume", "rm", &volume])
        .await
        .map_err(|e| format!("App quitada, pero sus datos siguen en el volumen {volume}: {e}"))?;
    Ok(())
}
