//! Registro de actividad del panel: quién cambió qué en qué app. Un fichero de líneas JSON en el
//! volumen del panel, con rotación. Nunca guarda contenidos de registros, contraseñas ni claves.
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

/// Al superar este tamaño el fichero pasa a `.1` (que sustituye al anterior): se conservan dos.
const MAX_BYTES: u64 = 1024 * 1024;
const FIELD_LIMIT: usize = 200;
/// Quien actúa cuando el cambio llega por la API de gestión con su clave y no por el panel.
pub const API_ACTOR: &str = "clave de gestión";
/// Lo mismo para la clave de plataforma, que solo lista y crea apps.
pub const PLATFORM_ACTOR: &str = "clave de plataforma";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Segundos desde 1970 (UTC).
    pub ts: i64,
    pub admin: String,
    pub app: String,
    /// Código corto de la acción, p. ej. `acceso-add`; `label` lo traduce para mostrarlo.
    pub action: String,
    /// A qué se aplicó (usuario, colección, grupo…). Sin contenidos.
    pub target: String,
    pub ok: bool,
}

pub struct Log {
    path: PathBuf,
    lock: Mutex<()>,
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(FIELD_LIMIT).collect()
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Log {
    pub fn open(dir: PathBuf) -> Log {
        Log { path: dir.join("actividad.jsonl"), lock: Mutex::new(()) }
    }

    fn rotated(&self) -> PathBuf {
        self.path.with_extension("jsonl.1")
    }

    /// Anota una acción. También sale por el log del servicio, que es lo que lee `docker logs`.
    pub fn record(&self, admin: &str, app: &str, action: &str, target: &str, ok: bool) {
        let entry = Entry { ts: now(), admin: clean(admin), app: clean(app), action: clean(action), target: clean(target), ok };
        eprintln!(
            "gestion app={} accion={} admin={} objetivo={} resultado={}",
            entry.app, entry.action, entry.admin, entry.target, if ok { "ok" } else { "error" }
        );
        if let Err(e) = self.append(&entry) {
            eprintln!("gestion accion=registrar-actividad resultado=error detalle={e}");
        }
    }

    fn append(&self, entry: &Entry) -> std::io::Result<()> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if fs::metadata(&self.path).is_ok_and(|m| m.len() > MAX_BYTES) {
            fs::rename(&self.path, self.rotated())?;
        }
        let mut file = OpenOptions::new().create(true).append(true).mode(0o600).open(&self.path)?;
        // serde_json escapa los saltos de línea: cada entrada ocupa exactamente una línea.
        let line = serde_json::to_string(entry).map_err(std::io::Error::other)?;
        writeln!(file, "{line}")
    }

    /// Las últimas `limit` entradas de una app, la más reciente primero.
    pub fn recent(&self, app: &str, limit: usize) -> Vec<Entry> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut all: Vec<Entry> = Vec::new();
        for path in [self.rotated(), self.path.clone()] {
            let Ok(text) = fs::read_to_string(path) else { continue };
            all.extend(text.lines().filter_map(|l| serde_json::from_str::<Entry>(l).ok()).filter(|e| e.app == app));
        }
        all.reverse();
        all.truncate(limit);
        all
    }
}

/// Texto de una acción para mostrar.
pub fn label(action: &str) -> &str {
    match action {
        "app-crear" => "Crear la app",
        "app-borrar" => "Borrar la app",
        "clave-issue" => "Generar clave de gestión",
        "clave-revoke" => "Revocar clave de gestión",
        "plataforma-issue" => "Generar clave de plataforma",
        "plataforma-revoke" => "Revocar clave de plataforma",
        "acceso-add" => "Dar acceso a un usuario",
        "acceso-remove" => "Quitar acceso a un usuario",
        "acceso-group" => "Cambiar el grupo exigido",
        "acceso-create-group" => "Crear un grupo",
        "acceso-redirects" => "Cambiar los retornos",
        "apariencia-identity" => "Cambiar el nombre o la dirección del login",
        "apariencia-logo" => "Cambiar el logo del login",
        "apariencia-logo-delete" => "Quitar el logo del login",
        "apariencia-favicon" => "Cambiar el favicon del login",
        "apariencia-favicon-delete" => "Quitar el favicon del login",
        "apariencia-colors" => "Cambiar los colores del login",
        "apariencia-colors-reset" => "Restaurar los colores del login",
        "usuarios-invite" => "Invitar a un usuario",
        "usuarios-create" => "Crear un usuario con contraseña inicial",
        "usuarios-enable" => "Reactivar una cuenta",
        "usuarios-disable" => "Desactivar una cuenta",
        "colecciones-apply" => "Aplicar el esquema",
        "registro-crear" => "Crear un registro",
        "registro-editar" => "Editar un registro",
        "registro-borrar" => "Borrar un registro",
        "schema" => "Aplicar el esquema (API)",
        "redirect-uris" => "Cambiar los retornos (API)",
        "group" => "Cambiar el grupo exigido (API)",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lobo-act-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn guarda_y_lee_lo_mas_reciente_primero_y_por_app() {
        let log = Log::open(temp("basico"));
        log.record("a@x.es", "uno", "acceso-add", "u1", true);
        log.record("a@x.es", "dos", "acceso-add", "u2", true);
        log.record("b@x.es", "uno", "registro-borrar", "notas/abc", false);
        let uno = log.recent("uno", 10);
        assert_eq!(uno.len(), 2);
        assert_eq!((uno[0].action.as_str(), uno[0].ok, uno[0].admin.as_str()), ("registro-borrar", false, "b@x.es"));
        assert_eq!(uno[1].target, "u1");
        assert_eq!(log.recent("dos", 10).len(), 1);
        assert!(log.recent("ninguna", 10).is_empty());
    }

    #[test]
    fn limita_el_numero_de_entradas() {
        let log = Log::open(temp("limite"));
        for i in 0..30 {
            log.record("a", "x", "acceso-add", &format!("u{i}"), true);
        }
        let recent = log.recent("x", 5);
        assert_eq!(recent.len(), 5);
        assert_eq!(recent[0].target, "u29");
    }

    #[test]
    fn una_entrada_ocupa_una_linea_aunque_traiga_saltos_o_comillas() {
        let dir = temp("lineas");
        let log = Log::open(dir.clone());
        log.record("a\nb", "x", "acceso-add", "linea1\nlinea2\r\"{x}\"", true);
        let text = fs::read_to_string(dir.join("actividad.jsonl")).unwrap();
        assert_eq!(text.lines().count(), 1);
        let e = &log.recent("x", 1)[0];
        assert_eq!((e.admin.as_str(), e.target.as_str()), ("ab", "linea1linea2\"{x}\""));
    }

    #[test]
    fn recorta_campos_largos() {
        let log = Log::open(temp("largo"));
        log.record("a", "x", "acceso-add", &"y".repeat(1000), true);
        assert_eq!(log.recent("x", 1)[0].target.chars().count(), FIELD_LIMIT);
    }

    #[test]
    fn ignora_lineas_corruptas_y_el_fichero_ausente() {
        let dir = temp("corrupto");
        let log = Log::open(dir.clone());
        assert!(log.recent("x", 10).is_empty());
        log.record("a", "x", "acceso-add", "ok1", true);
        let mut f = OpenOptions::new().append(true).open(dir.join("actividad.jsonl")).unwrap();
        writeln!(f, "esto no es json").unwrap();
        writeln!(f, "{{\"ts\":1}}").unwrap();
        drop(f);
        log.record("a", "x", "acceso-add", "ok2", true);
        let targets: Vec<_> = log.recent("x", 10).into_iter().map(|e| e.target).collect();
        assert_eq!(targets, ["ok2", "ok1"]);
    }

    #[test]
    fn rota_al_superar_el_tamano_y_conserva_lo_anterior() {
        let dir = temp("rotacion");
        let log = Log::open(dir.clone());
        log.record("a", "x", "acceso-add", "antiguo", true);
        let mut f = OpenOptions::new().append(true).open(dir.join("actividad.jsonl")).unwrap();
        f.write_all(&vec![b' '; MAX_BYTES as usize]).unwrap();
        drop(f);
        log.record("a", "x", "acceso-add", "nuevo", true);
        assert!(dir.join("actividad.jsonl.1").exists());
        let targets: Vec<_> = log.recent("x", 10).into_iter().map(|e| e.target).collect();
        assert_eq!(targets, ["nuevo", "antiguo"], "lo rotado sigue siendo visible");
        assert!(fs::metadata(dir.join("actividad.jsonl")).unwrap().len() < 1000);
    }

    #[test]
    fn el_fichero_es_privado() {
        let dir = temp("permisos");
        Log::open(dir.clone()).record("a", "x", "acceso-add", "u", true);
        let mode = fs::metadata(dir.join("actividad.jsonl")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn etiquetas_conocidas_y_desconocidas() {
        assert_eq!(label("registro-borrar"), "Borrar un registro");
        assert_eq!(label("algo-nuevo"), "algo-nuevo");
    }
}
