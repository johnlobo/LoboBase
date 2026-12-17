//! Acceso administrativo efímero. Nunca se conserva una contraseña de PocketBase.
use crate::{
    api::Error,
    docker::{docker, App},
    keys::{self, Temporary},
    Config,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone)]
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
        // Las sesiones vivas del pool no son restos: las cierra el pool al caducar.
        if cfg.pool.is_live(&p.email) {
            continue;
        }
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

/// Apunta en el diario un superusuario temporal. Se llama bajo el candado de gestión.
fn begin(cfg: &Config, app: &App) -> Result<Temporary, Error> {
    let p = Temporary {
        container_id: app.id.clone(),
        email: format!("lobobase-{}@gestion.invalid", crate::create::random_hex(32)),
    };
    if p.email == cfg.admin_email {
        return Err(Error::upstream());
    }
    let mut store = cfg.keys.lock().unwrap();
    let mut data = store.data.clone();
    data.pending.push(p.clone());
    store.replace(data).map_err(|_| Error::storage())?;
    Ok(p)
}

/// Crea el superusuario en PocketBase con una contraseña aleatoria que no se guarda y entra con él.
async fn login(cfg: &Config, app: &App, p: &Temporary) -> Result<Session, Error> {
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
    let token = auth["token"].as_str().ok_or_else(Error::upstream)?.to_string();
    Ok(Session { api, token })
}

/// Una operación con superusuario propio que se borra al terminar (API de gestión por clave).
pub async fn with_session<F, Fut>(cfg: &Config, app: &App, operation: F) -> Result<Value, Error>
where
    F: FnOnce(Session) -> Fut,
    Fut: Future<Output = Result<Value, Error>>,
{
    recover(cfg).await?;
    let p = begin(cfg, app)?;
    let result = async {
        let session = login(cfg, app, &p).await?;
        operation(session).await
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

// ---------------------------------------------------------------------------------------------
// Sesiones reutilizables para las pestañas del panel.
//
// Cada app tiene como mucho una sesión viva. Se reutiliza entre peticiones y se cierra (borrando el
// superusuario) tras un rato sin uso, al llegar a su edad máxima, si falla una operación o si la
// app se ha recreado. Mientras vive sigue en el diario, de modo que si el panel cae se limpia al
// arrancar. Contrato: usar y cerrar siempre bajo `cfg.lock`, igual que `recover`.
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct Policy {
    pub idle: Duration,
    pub max_age: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Self { idle: Duration::from_secs(45), max_age: Duration::from_secs(300) }
    }
}

struct Live {
    temp: Temporary,
    session: Session,
    opened: Instant,
    used: Instant,
}

impl Live {
    fn expired(&self, policy: Policy, container_id: Option<&str>) -> bool {
        container_id.is_some_and(|id| id != self.temp.container_id)
            || self.used.elapsed() > policy.idle
            || self.opened.elapsed() > policy.max_age
    }
}

type Slot = Arc<tokio::sync::Mutex<Option<Live>>>;

#[derive(Default)]
pub struct Pool {
    slots: std::sync::Mutex<HashMap<String, Slot>>,
    /// Correos de las sesiones vivas, para que `recover` no las tome por restos.
    live: std::sync::Mutex<HashSet<String>>,
}

/// Abre y cierra superusuarios; separado para poder probar el pool sin Docker.
pub trait Opener {
    fn open(&self, app: &App) -> impl Future<Output = Result<(Temporary, Session), Error>> + Send;
    fn close(&self, temp: &Temporary) -> impl Future<Output = Result<(), Error>> + Send;
}

pub struct Real<'a>(pub &'a Config);

impl Opener for Real<'_> {
    async fn open(&self, app: &App) -> Result<(Temporary, Session), Error> {
        recover(self.0).await?;
        let p = begin(self.0, app)?;
        match login(self.0, app, &p).await {
            Ok(session) => Ok((p, session)),
            Err(e) => {
                let _ = remove(self.0, &p).await;
                Err(e)
            }
        }
    }
    async fn close(&self, temp: &Temporary) -> Result<(), Error> {
        remove(self.0, temp).await
    }
}

impl Pool {
    pub fn is_live(&self, email: &str) -> bool {
        self.live.lock().unwrap().contains(email)
    }

    fn slot(&self, app: &str) -> Slot {
        self.slots.lock().unwrap().entry(app.to_string()).or_default().clone()
    }

    /// Cierra una sesión. Si Docker falla, el diario conserva la entrada y `recover` la limpia.
    async fn discard<O: Opener>(&self, opener: &O, live: Live) {
        self.live.lock().unwrap().remove(&live.temp.email);
        if opener.close(&live.temp).await.is_err() {
            eprintln!("gestion accion=cerrar-sesion-pb resultado=pendiente");
        }
    }

    /// Ejecuta `operation` con la sesión viva de la app, abriéndola si hace falta.
    /// Si la operación falla se cierra la sesión: la siguiente petición empieza limpia.
    pub async fn with<O, F, Fut>(&self, opener: &O, app: &App, policy: Policy, operation: F) -> Result<Value, Error>
    where
        O: Opener,
        F: FnOnce(Session) -> Fut,
        Fut: Future<Output = Result<Value, Error>>,
    {
        let slot = self.slot(&app.name);
        let mut guard = slot.lock().await;
        if guard.as_ref().is_some_and(|l| l.expired(policy, Some(&app.id))) {
            if let Some(old) = guard.take() {
                self.discard(opener, old).await;
            }
        }
        if guard.is_none() {
            let (temp, session) = opener.open(app).await?;
            self.live.lock().unwrap().insert(temp.email.clone());
            let now = Instant::now();
            *guard = Some(Live { temp, session, opened: now, used: now });
        }
        let session = guard.as_ref().expect("sesión abierta").session.clone();
        let result = operation(session).await;
        match (&result, guard.take()) {
            (Ok(_), Some(mut live)) => {
                live.used = Instant::now();
                *guard = Some(live);
            }
            (Err(_), Some(live)) => self.discard(opener, live).await,
            _ => {}
        }
        result
    }

    /// Cierra las sesiones que llevan demasiado sin usarse. Bajo `lock` (el candado de gestión),
    /// que se toma antes que el de cada sesión, igual que en las peticiones.
    pub async fn reap<O: Opener>(&self, opener: &O, lock: &tokio::sync::Mutex<()>, policy: Policy) -> usize {
        let slots: Vec<Slot> = self.slots.lock().unwrap().values().cloned().collect();
        let due = |slot: &Slot| slot.try_lock().is_ok_and(|g| g.as_ref().is_some_and(|l| l.expired(policy, None)));
        if !slots.iter().any(due) {
            return 0;
        }
        let _guard = lock.lock().await;
        let mut closed = 0;
        for slot in &slots {
            let Ok(mut g) = slot.try_lock() else { continue };
            if g.as_ref().is_some_and(|l| l.expired(policy, None)) {
                if let Some(live) = g.take() {
                    self.discard(opener, live).await;
                    closed += 1;
                }
            }
        }
        closed
    }
}

/// Revisa cada pocos segundos las sesiones inactivas.
pub fn spawn_reaper(cfg: Arc<Config>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            cfg.pool.reap(&Real(&cfg), &cfg.lock, Policy::default()).await;
        }
    });
}

/// Valida e importa un esquema sin borrar nada (`deleteMissing=false`). El error exterior es un fallo
/// del servicio; el interior, un rechazo del esquema por parte del usuario.
pub async fn import_schema(cfg: &Config, session: &Session, input: &Value) -> Result<Result<Vec<String>, &'static str>, Error> {
    let current = collections(cfg, session).await?;
    let warnings = match crate::schema::validate(input, &current) {
        Ok(w) => w,
        Err(message) => return Ok(Err(message)),
    };
    let pending = crate::schema::pending_imports(input, &current);
    if pending.is_empty() {
        return Ok(Ok(warnings));
    }
    let response = cfg
        .http
        .put(format!("{}/collections/import", session.api))
        .header("Authorization", &session.token)
        .json(&json!({"collections": pending, "deleteMissing": false}))
        .send()
        .await
        .map_err(|_| Error::upstream())?;
    if response.status() == reqwest::StatusCode::BAD_REQUEST {
        return Ok(Err("PocketBase ha rechazado el esquema; revisa campos, reglas e índices"));
    }
    if !response.status().is_success() {
        return Err(Error::upstream());
    }
    Ok(Ok(warnings))
}

/// Ejecuta con la sesión reutilizable de la app. Toma el candado de gestión: no se puede llamar
/// teniéndolo ya.
pub async fn pooled<F, Fut>(cfg: &Config, app: &App, operation: F) -> Result<Value, Error>
where
    F: FnOnce(Session) -> Fut,
    Fut: Future<Output = Result<Value, Error>>,
{
    let _guard = cfg.lock.lock().await;
    cfg.pool.with(&Real(cfg), app, Policy::default(), operation).await
}

/// Usuario de la colección `users` de una app (los que han entrado por Rauthy).
pub struct AppUser {
    pub email: String,
    pub created: String,
}

/// Máximo de usuarios que se leen de una app.
pub const APP_USERS_LIMIT: usize = 1000;

/// Lee los usuarios de la app con la sesión reutilizable. Toma el candado de gestión.
pub async fn app_users(cfg: &Config, app: &App) -> Result<Vec<AppUser>, Error> {
    let value = pooled(cfg, app, |session| async move {
        let mut all = Vec::new();
        for page in 1..=(APP_USERS_LIMIT / 200) {
            let value = request(
                cfg.http
                    .get(format!("{}/collections/users/records?page={page}&perPage=200&fields=email,created", session.api))
                    .header("Authorization", &session.token),
            )
            .await?;
            let items = value["items"].as_array().ok_or_else(Error::upstream)?;
            all.extend(items.iter().cloned());
            if page as u64 >= value["totalPages"].as_u64().unwrap_or(1) {
                break;
            }
        }
        Ok(Value::Array(all))
    })
    .await?;
    Ok(value
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|v| AppUser {
                    email: v["email"].as_str().unwrap_or_default().to_string(),
                    created: v["created"].as_str().unwrap_or_default().to_string(),
                })
                .collect()
        })
        .unwrap_or_default())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

    #[derive(Default)]
    struct Fake {
        opens: AtomicUsize,
        closes: AtomicUsize,
        close_fails: AtomicBool,
    }

    impl Opener for Fake {
        async fn open(&self, app: &App) -> Result<(Temporary, Session), Error> {
            let n = self.opens.fetch_add(1, SeqCst);
            Ok((
                Temporary { container_id: app.id.clone(), email: format!("t{n}@gestion.invalid") },
                Session { api: "api".into(), token: format!("tok{n}") },
            ))
        }
        async fn close(&self, _: &Temporary) -> Result<(), Error> {
            self.closes.fetch_add(1, SeqCst);
            if self.close_fails.load(SeqCst) { Err(Error::upstream()) } else { Ok(()) }
        }
    }

    fn app(name: &str, id: &str) -> App {
        App { id: id.into(), name: name.into(), port: 1, status: "Up".into() }
    }

    fn fast() -> Policy {
        Policy { idle: Duration::from_millis(60), max_age: Duration::from_secs(60) }
    }

    async fn token(pool: &Pool, fake: &Fake, a: &App, policy: Policy) -> String {
        let v = pool.with(fake, a, policy, |s| async move { Ok(json!(s.token)) }).await.ok().expect("operación correcta");
        v.as_str().unwrap().to_string()
    }

    #[tokio::test]
    async fn reutiliza_la_sesion() {
        let (pool, fake, a) = (Pool::default(), Fake::default(), app("x", "c1"));
        let t1 = token(&pool, &fake, &a, fast()).await;
        let t2 = token(&pool, &fake, &a, fast()).await;
        assert_eq!(t1, t2);
        assert_eq!((fake.opens.load(SeqCst), fake.closes.load(SeqCst)), (1, 0));
        assert!(pool.is_live("t0@gestion.invalid"));
    }

    #[tokio::test]
    async fn cada_app_tiene_su_sesion() {
        let (pool, fake) = (Pool::default(), Fake::default());
        let a = token(&pool, &fake, &app("a", "c1"), fast()).await;
        let b = token(&pool, &fake, &app("b", "c2"), fast()).await;
        assert_ne!(a, b);
        assert_eq!(fake.opens.load(SeqCst), 2);
    }

    #[tokio::test]
    async fn una_app_recreada_no_hereda_la_sesion() {
        let (pool, fake) = (Pool::default(), Fake::default());
        token(&pool, &fake, &app("x", "viejo"), fast()).await;
        let t = token(&pool, &fake, &app("x", "nuevo"), fast()).await;
        assert_eq!(t, "tok1");
        assert_eq!((fake.opens.load(SeqCst), fake.closes.load(SeqCst)), (2, 1));
        assert!(!pool.is_live("t0@gestion.invalid") && pool.is_live("t1@gestion.invalid"));
    }

    #[tokio::test]
    async fn caduca_por_inactividad() {
        let (pool, fake, a) = (Pool::default(), Fake::default(), app("x", "c1"));
        token(&pool, &fake, &a, fast()).await;
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert_eq!(token(&pool, &fake, &a, fast()).await, "tok1");
        assert_eq!((fake.opens.load(SeqCst), fake.closes.load(SeqCst)), (2, 1));
    }

    #[tokio::test]
    async fn caduca_por_edad_maxima_aunque_se_use() {
        let (pool, fake, a) = (Pool::default(), Fake::default(), app("x", "c1"));
        let p = Policy { idle: Duration::from_secs(60), max_age: Duration::from_millis(60) };
        token(&pool, &fake, &a, p).await;
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert_eq!(token(&pool, &fake, &a, p).await, "tok1");
    }

    #[tokio::test]
    async fn si_la_operacion_falla_se_cierra_la_sesion() {
        let (pool, fake, a) = (Pool::default(), Fake::default(), app("x", "c1"));
        let r = pool.with(&fake, &a, fast(), |_| async { Err(Error::upstream()) }).await;
        assert!(r.is_err());
        assert_eq!(fake.closes.load(SeqCst), 1);
        assert!(!pool.is_live("t0@gestion.invalid"));
        assert_eq!(token(&pool, &fake, &a, fast()).await, "tok1");
    }

    #[tokio::test]
    async fn un_fallo_al_cerrar_no_impide_abrir_otra() {
        let (pool, fake) = (Pool::default(), Fake::default());
        token(&pool, &fake, &app("x", "viejo"), fast()).await;
        fake.close_fails.store(true, SeqCst);
        assert_eq!(token(&pool, &fake, &app("x", "nuevo"), fast()).await, "tok1");
        assert!(!pool.is_live("t0@gestion.invalid"), "la vieja deja de contarse como viva y la limpiará recover");
    }

    #[tokio::test]
    async fn peticiones_simultaneas_comparten_una_sola_sesion() {
        let (pool, fake, a) = (Pool::default(), Fake::default(), app("x", "c1"));
        let (t1, t2, t3, t4) = tokio::join!(
            token(&pool, &fake, &a, fast()),
            token(&pool, &fake, &a, fast()),
            token(&pool, &fake, &a, fast()),
            token(&pool, &fake, &a, fast()),
        );
        assert!([t1, t2, t3, t4].iter().all(|t| t == "tok0"));
        assert_eq!(fake.opens.load(SeqCst), 1);
    }

    #[tokio::test]
    async fn reap_cierra_solo_las_inactivas() {
        let (pool, fake, lock) = (Pool::default(), Fake::default(), tokio::sync::Mutex::new(()));
        token(&pool, &fake, &app("a", "c1"), fast()).await;
        tokio::time::sleep(Duration::from_millis(120)).await;
        token(&pool, &fake, &app("b", "c2"), fast()).await;
        assert_eq!(pool.reap(&fake, &lock, fast()).await, 1);
        assert!(!pool.is_live("t0@gestion.invalid") && pool.is_live("t1@gestion.invalid"));
        assert_eq!(fake.closes.load(SeqCst), 1);
        assert_eq!(pool.reap(&fake, &lock, fast()).await, 0, "nada más que cerrar");
    }

    #[tokio::test]
    async fn reap_no_toca_una_sesion_en_uso() {
        let (pool, fake, lock) = (Pool::default(), Fake::default(), tokio::sync::Mutex::new(()));
        let a = app("x", "c1");
        token(&pool, &fake, &a, fast()).await;
        tokio::time::sleep(Duration::from_millis(120)).await;
        let slot = pool.slot("x");
        let _busy = slot.lock().await;
        assert_eq!(pool.reap(&fake, &lock, fast()).await, 0);
        assert_eq!(fake.closes.load(SeqCst), 0);
    }
}
