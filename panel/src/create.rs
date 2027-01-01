//! «Crear app»: cliente OIDC en Rauthy + PocketBase propio + conexión entre ambos.
use crate::docker::{docker, list_apps};
use crate::Config;
use reqwest::Method;
use serde_json::{json, Value};
use std::time::Duration;

pub struct Created {
    pub group: String,
    pub url: String,
    pub admin_email: String,
    pub admin_password: String,
}

/// Lo que se ha creado hasta ahora, para deshacerlo si algo falla.
#[derive(Default)]
struct Done {
    group: Option<String>,
    client: bool,
    volume: bool,
    container: bool,
}

pub fn valid_name(name: &str) -> bool {
    (2..=30).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("sin fuente de aleatoriedad");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Rauthy restringe por prefijo: evita heredar miembros o solapar el grupo de otra app.
pub(crate) fn new_group_name(name: &str, groups: &[crate::rauthy::Group]) -> Result<String, String> {
    let group = format!("{name}-users");
    if groups.iter().any(|g| g.name.starts_with(&group) || group.starts_with(&g.name)) {
        return Err(format!("Ya existe un grupo cuyo nombre se solapa con «{group}». No se reutiliza para evitar accesos cruzados; revisa esos grupos o usa otro nombre de app."));
    }
    Ok(group)
}

pub async fn create_app(cfg: &Config, name: &str) -> Result<Created, String> {
    let apps = list_apps(&cfg.network).await?;
    if apps.iter().any(|a| a.name == name) {
        return Err(format!("La app «{name}» ya existe"));
    }
    let port = (cfg.first_port..cfg.first_port + 100)
        .find(|p| apps.iter().all(|a| a.port != *p))
        .ok_or("No quedan puertos libres")?;

    let mut done = Done::default();
    let result = steps(cfg, name, port, &mut done).await;
    if result.is_err() {
        rollback(cfg, name, &done).await;
    }
    result
}

async fn steps(cfg: &Config, name: &str, port: u16, done: &mut Done) -> Result<Created, String> {
    let client_id = format!("app-{name}");
    let container = format!("suite-app-{name}");
    let volume = format!("{container}-data");
    let url = cfg.app_url(name, port);
    let redirects = [format!("{url}/"), format!("{url}/api/oauth2-redirect")];

    // 1. Grupo propio vacío. No reutilizar grupos existentes ni heredar sus miembros.
    let groups = crate::rauthy::groups(cfg).await.map_err(|e| crate::rauthy::friendly(&e))?;
    let group = new_group_name(name, &groups)?;
    let created = crate::rauthy::create_group(cfg, &group).await
        .map_err(|e| format!("No se pudo crear el grupo de la app: {}", crate::rauthy::friendly(&e)))?;
    done.group = Some(created.id);

    // 2. Cliente OIDC en Rauthy, limitado al grupo desde su primera configuración.
    rauthy(cfg, Method::POST, "/clients", Some(json!({
        "id": client_id, "name": name, "confidential": true, "redirect_uris": redirects,
    })))
    .await?;
    done.client = true;

    let client_secret = random_hex(32);
    rauthy(cfg, Method::PUT, &format!("/clients/{client_id}/secret"),
        Some(json!({ "secret": client_secret })))
    .await?;

    let scopes = ["openid", "profile", "email"];
    rauthy(cfg, Method::PUT, &format!("/clients/{client_id}"), Some(json!({
        "name": name, "confidential": true, "redirect_uris": redirects, "enabled": true,
        "flows_enabled": ["authorization_code", "refresh_token"],
        "access_token_alg": "EdDSA", "id_token_alg": "EdDSA",
        "auth_code_lifetime": 60, "access_token_lifetime": 3600,
        "scopes": scopes, "default_scopes": scopes,
        "challenges": ["S256"], "force_mfa": false,
        "restrict_group_prefix": group,
    })))
    .await?;

    // 3. PocketBase propio
    if docker(&["volume", "inspect", &volume]).await.is_ok() {
        return Err(format!("Ya hay datos en el volumen {volume}; no los reutilizo"));
    }
    docker(&["volume", "create", &volume]).await?;
    done.volume = true;

    // `create` y `start` separados: si el puerto está ocupado, el contenedor ya consta.
    let publish = format!("127.0.0.1:{port}:8090");
    let labels = [format!("suite.app={name}"), format!("suite.port={port}")];
    let mount = format!("{volume}:/pb/pb_data");
    let mut args = vec![
        "create", "--name", &container, "--restart", "unless-stopped",
        "--memory", "256m", "--pids-limit", "200",
        "--network", &cfg.network,
        "--label", &labels[0], "--label", &labels[1], "-v", &mount,
    ];
    // Con dominio propio las apps solo se ven a través del proxy.
    if cfg.app_url_template.is_none() {
        args.extend(["-p", &publish]);
    }
    args.push(&cfg.pb_image);
    docker(&args).await?;
    done.container = true;
    docker(&["start", &container]).await?;

    let api = format!("http://{container}:8090/api");
    wait_healthy(cfg, &api).await?;

    // 4. Superusuario y login OIDC
    let admin_password = random_hex(12);
    docker(&[
        "exec", &container, "/pb/pocketbase", "superuser", "upsert",
        &cfg.admin_email, &admin_password, "--dir=/pb/pb_data",
    ])
    .await?;

    let auth = send(cfg.http.post(format!("{api}/collections/_superusers/auth-with-password"))
        .json(&json!({ "identity": cfg.admin_email, "password": admin_password })))
    .await?;
    let token = auth["token"].as_str().ok_or("PocketBase no devolvió token")?;

    send(cfg.http.patch(format!("{api}/collections/users"))
        .header("Authorization", token)
        // Solo se entra con Rauthy: sin contraseña y sin registro público (PocketBase lo trae abierto).
        .json(&json!({
            "createRule": "@request.context = 'oauth2'",
            "passwordAuth": { "enabled": false },
            "oauth2": { "enabled": true, "providers": [{
            "name": "oidc", "displayName": "Rauthy", "pkce": true,
            "clientId": client_id, "clientSecret": client_secret,
            "authURL": format!("{}/oidc/authorize", cfg.rauthy_public),
            "tokenURL": format!("{}/oidc/token", cfg.rauthy_url),
            "userInfoURL": format!("{}/oidc/userinfo", cfg.rauthy_url),
        }]}
        })))
    .await?;

    Ok(Created { group, url, admin_email: cfg.admin_email.clone(), admin_password })
}

async fn rollback(cfg: &Config, name: &str, done: &Done) {
    let container = format!("suite-app-{name}");
    if done.container {
        if let Err(e) = docker(&["rm", "-f", &container]).await {
            eprintln!("deshacer: {e}");
        }
    }
    if done.volume {
        if let Err(e) = docker(&["volume", "rm", &format!("{container}-data")]).await {
            eprintln!("deshacer: {e}");
        }
    }
    if done.client {
        if let Err(e) = rauthy(cfg, Method::DELETE, &format!("/clients/app-{name}"), None).await {
            eprintln!("deshacer: {e}");
        }
    }
    if let Some(id) = &done.group {
        if let Err(e) = rauthy(cfg, Method::DELETE, &format!("/groups/{id}"), None).await {
            eprintln!("deshacer grupo de {name}: {}", crate::rauthy::friendly(&e));
        }
    }
}

pub async fn rauthy(cfg: &Config, method: Method, path: &str, body: Option<Value>) -> Result<Value, String> {
    let mut req = cfg.http
        .request(method, format!("{}{path}", cfg.rauthy_url))
        .header("Authorization", format!("API-Key {}", cfg.rauthy_key));
    if let Some(body) = body {
        req = req.json(&body);
    }
    send(req).await
}

pub async fn send(req: reqwest::RequestBuilder) -> Result<Value, String> {
    let res = req.send().await.map_err(|e| e.to_string())?;
    let status = res.status();
    let path = res.url().path().to_string();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("{path} respondió {status}: {}", text.chars().take(300).collect::<String>()));
    }
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

async fn wait_healthy(cfg: &Config, api: &str) -> Result<(), String> {
    for _ in 0..60 {
        if send(cfg.http.get(format!("{api}/health"))).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err("PocketBase no arrancó a tiempo".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grupo_propio_valido_para_nombres_de_app() {
        for name in ["ab".to_string(), "mi-app".into(), "a".repeat(30)] {
            assert!(valid_name(&name));
            assert!(crate::rauthy::valid_new_group(&new_group_name(&name, &[]).unwrap()));
        }
    }

    #[test]
    fn no_reutilizar_grupos_ni_subgrupos_previos() {
        for name in ["app-users", "app-users-editores"] {
            let groups = [crate::rauthy::Group { id: "previo".into(), name: name.into() }];
            assert!(new_group_name("app", &groups).is_err());
        }
        // La nueva app tampoco debe crear un subgrupo que dé acceso a otra app previa.
        let groups = [crate::rauthy::Group { id: "previo".into(), name: "app-users".into() }];
        assert!(new_group_name("app-users-otra", &groups).is_err());
        let groups = [crate::rauthy::Group { id: "otro".into(), name: "otra-app-users".into() }];
        assert_eq!(new_group_name("app", &groups).unwrap(), "app-users");
    }
}
