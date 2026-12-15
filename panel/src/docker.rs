//! Las pocas órdenes de Docker que necesita el panel.
use tokio::process::Command;

/// Ejecuta `docker <args>`. El error nunca incluye los argumentos: pueden llevar contraseñas.
pub async fn docker(args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("docker");
    command.args(args).kill_on_drop(true);
    let out = tokio::time::timeout(std::time::Duration::from_secs(30), command.output())
        .await
        .map_err(|_| "Docker no respondió a tiempo".to_string())?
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
    pub id: String,
    pub name: String,
    pub port: u16,
    pub status: String,
}

/// Apps de esta instalación: las etiquetadas por el panel y conectadas a su red.
pub async fn list_apps(network: &str) -> Result<Vec<App>, String> {
    let in_network = format!("network={network}");
    let out = docker(&[
        "ps",
        "-a",
        "--no-trunc",
        "--filter",
        "label=suite.app",
        "--filter",
        &in_network,
        "--format",
        "{{.ID}}|{{.Label \"suite.app\"}}|{{.Label \"suite.port\"}}|{{.Status}}",
    ])
    .await?;
    Ok(out
        .lines()
        .filter_map(|line| {
            let mut p = line.splitn(4, '|');
            let id = p.next()?.to_string();
            let name = p.next()?.to_string();
            if !crate::keys::hex64(&id) || !crate::create::valid_name(&name) {
                return None;
            }
            Some(App {
                id,
                name,
                port: p.next()?.parse().ok()?,
                status: p.next()?.to_string(),
            })
        })
        .collect())
}
