//! Acceso administrativo efímero. Nunca se conserva una contraseña de PocketBase.
use crate::{
    api::Error,
    docker::{docker, App},
    keys::{self, Temporary},
    Config,
};
use serde_json::{json, Value};
use std::future::Future;

pub struct Session {
    pub api: String,
    pub token: String,
}

/// El diario permite reintentar la limpieza tras un reinicio o un fallo de Docker.
/// Se llama bajo el mismo candado que las operaciones de gestión.
pub async fn recover(cfg: &Config) -> Result<(), Error> {
    let pending = cfg.keys.lock().unwrap().data.pending.clone();
    if pending.is_empty() {
        return Ok(());
    }
    let containers = docker(&["ps", "-aq", "--no-trunc"])
        .await
        .map_err(|_| Error::upstream())?;
    for p in pending {
        if p.email == cfg.admin_email
            || !keys::valid_temporary_email(&p.email)
            || !keys::hex64(&p.container_id)
        {
            return Err(Error::upstream());
        }
        if containers.lines().any(|id| id == p.container_id) {
            remove(cfg, &p).await?;
        } else {
            forget(cfg, &p)?;
        }
    }
    Ok(())
}

fn forget(cfg: &Config, p: &Temporary) -> Result<(), Error> {
    let mut store = cfg.keys.lock().unwrap();
    let mut data = store.data.clone();
    data.pending.retain(|entry| entry != p);
    store.replace(data).map_err(|_| Error::storage())
}

async fn remove(cfg: &Config, p: &Temporary) -> Result<(), Error> {
    // Todos los argumentos proceden del panel o de su estado persistido, nunca del cuerpo HTTP.
    docker(&[
        "exec",
        &p.container_id,
        "/pb/pocketbase",
        "superuser",
        "delete",
        &p.email,
        "--dir=/pb/pb_data",
    ])
    .await
    .map_err(|_| Error::upstream())?;
    forget(cfg, p)
}

pub async fn with_session<F, Fut>(cfg: &Config, app: &App, operation: F) -> Result<Value, Error>
where
    F: FnOnce(Session) -> Fut,
    Fut: Future<Output = Result<Value, Error>>,
{
    recover(cfg).await?;
    let p = Temporary {
        container_id: app.id.clone(),
        email: format!("lobobase-{}@gestion.invalid", crate::create::random_hex(32)),
    };
    if p.email == cfg.admin_email {
        return Err(Error::upstream());
    }
    {
        let mut store = cfg.keys.lock().unwrap();
        let mut data = store.data.clone();
        data.pending.push(p.clone());
        store.replace(data).map_err(|_| Error::storage())?;
    }
    let result = async {
        let password = crate::create::random_hex(32);
        docker(&[
            "exec",
            &app.id,
            "/pb/pocketbase",
            "superuser",
            "upsert",
            &p.email,
            &password,
            "--dir=/pb/pb_data",
        ])
        .await
        .map_err(|_| Error::upstream())?;
        let api = format!("http://suite-app-{}:8090/api", app.name);
        let auth = request(
            cfg.http
                .post(format!("{api}/collections/_superusers/auth-with-password"))
                .json(&json!({"identity": p.email, "password": password})),
        )
        .await?;
        let token = auth["token"]
            .as_str()
            .ok_or_else(Error::upstream)?
            .to_string();
        operation(Session { api, token }).await
    }
    .await;
    // También se ejecuta si upsert, autenticación, validación o importación fallan.
    if remove(cfg, &p).await.is_err() {
        eprintln!(
            "gestion app={} accion=limpiar-superusuario resultado=pendiente",
            app.name
        );
        return Err(Error::upstream());
    }
    result
}

pub async fn request(req: reqwest::RequestBuilder) -> Result<Value, Error> {
    let response = req.send().await.map_err(|_| Error::upstream())?;
    if !response.status().is_success() {
        return Err(Error::upstream());
    }
    let raw = response.bytes().await.map_err(|_| Error::upstream())?;
    if raw.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&raw).map_err(|_| Error::upstream())
}

pub async fn collections(cfg: &Config, session: &Session) -> Result<Vec<Value>, Error> {
    let mut all = Vec::new();
    for page in 1..=100 {
        let value = request(
            cfg.http
                .get(format!(
                    "{}/collections?page={page}&perPage=500",
                    session.api
                ))
                .header("Authorization", &session.token),
        )
        .await?;
        let items = value["items"].as_array().ok_or_else(Error::upstream)?;
        all.extend(items.iter().cloned());
        if page >= value["totalPages"].as_u64().ok_or_else(Error::upstream)? {
            return Ok(all);
        }
    }
    Err(Error::upstream())
}
