//! Las pocas órdenes de Docker que necesita el panel.
use tokio::process::Command;

/// Ejecuta `docker <args>`. El error nunca incluye los argumentos: pueden llevar contraseñas.
pub async fn docker(args: &[&str]) -> Result<String, String> {
    let out = Command::new("docker")
        .args(args)
        .output()
        .await
        .map_err(|e| format!("no se pudo ejecutar docker: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!(
            "docker {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

pub struct App {
    pub name: String,
    pub port: u16,
    pub status: String,
}

/// Apps creadas por el panel, identificadas por sus etiquetas.
pub async fn list_apps() -> Result<Vec<App>, String> {
    let out = docker(&[
        "ps", "-a", "--filter", "label=suite.app",
        "--format", "{{.Label \"suite.app\"}}|{{.Label \"suite.port\"}}|{{.Status}}",
    ])
    .await?;
    Ok(out
        .lines()
        .filter_map(|line| {
            let mut p = line.splitn(3, '|');
            Some(App {
                name: p.next()?.to_string(),
                port: p.next()?.parse().ok()?,
                status: p.next()?.to_string(),
            })
        })
        .collect())
}
