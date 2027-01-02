//! Claves por instancia de app y diario de superusuarios pendientes de limpiar.
use crate::create::{random_hex, valid_name};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Key {
    pub container_id: String,
    pub hash: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Temporary {
    pub container_id: String,
    pub email: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Data {
    pub keys: BTreeMap<String, Key>,
    pub pending: Vec<Temporary>,
    /// Hash de la clave de plataforma: solo permite listar y crear apps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
}

pub struct Store {
    path: PathBuf,
    pub data: Data,
}

pub fn hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn digest(key: &str) -> String {
    Sha256::digest(key.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn equal(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

impl Store {
    pub fn open(dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&dir).map_err(|_| "No se pudo abrir el directorio del panel")?;
        let path = dir.join("gestion.json");
        let data: Data = match fs::read(&path) {
            Ok(raw) => serde_json::from_slice(&raw).map_err(|_| "Estado de gestión no válido")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Data::default(),
            Err(_) => return Err("No se pudo leer el estado de gestión".into()),
        };
        if data
            .keys
            .iter()
            .any(|(name, key)| !valid_name(name) || !hex64(&key.container_id) || !hex64(&key.hash))
            || data
                .pending
                .iter()
                .any(|p| !hex64(&p.container_id) || !valid_temporary_email(&p.email))
            || data.platform.as_ref().is_some_and(|hash| !hex64(hash))
        {
            return Err("Estado de gestión no válido".into());
        }
        let mut store = Self {
            path,
            data: Data::default(),
        };
        store.replace(data)?;
        Ok(store)
    }

    /// El estado en memoria solo cambia después de persistirlo.
    pub fn replace(&mut self, data: Data) -> Result<(), String> {
        let temp = self.path.with_extension(format!("{}.tmp", random_hex(8)));
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp)?;
            file.write_all(&serde_json::to_vec(&data)?)?;
            file.sync_all()?;
            fs::rename(&temp, &self.path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
            return Err("No se pudo guardar el estado de gestión".into());
        }
        // Tras rename, la memoria debe reflejar también una revocación aunque falle fsync del directorio.
        self.data = data;
        File::open(self.path.parent().unwrap())
            .and_then(|dir| dir.sync_all())
            .map_err(|_| "No se pudo sincronizar el estado de gestión".to_string())
    }

    pub fn find(&self, token: &str) -> Option<(String, Key)> {
        if !hex64(token) {
            return None;
        }
        let hash = digest(token);
        self.data
            .keys
            .iter()
            .find(|(_, key)| equal(&key.hash, &hash))
            .map(|(name, key)| (name.clone(), key.clone()))
    }

    pub fn issue(&mut self, name: &str, container_id: &str) -> Result<String, String> {
        let token = random_hex(32);
        let mut data = self.data.clone();
        data.keys.insert(
            name.into(),
            Key {
                container_id: container_id.into(),
                hash: digest(&token),
            },
        );
        self.replace(data)?;
        Ok(token)
    }

    /// Hash de la clave de plataforma si `token` es la vigente.
    pub fn find_platform(&self, token: &str) -> Option<String> {
        if !hex64(token) {
            return None;
        }
        let hash = digest(token);
        self.data.platform.clone().filter(|known| equal(known, &hash))
    }

    pub fn issue_platform(&mut self) -> Result<String, String> {
        let token = random_hex(32);
        let mut data = self.data.clone();
        data.platform = Some(digest(&token));
        self.replace(data)?;
        Ok(token)
    }

    pub fn revoke_platform(&mut self) -> Result<(), String> {
        let mut data = self.data.clone();
        data.platform = None;
        self.replace(data)
    }

    pub fn revoke(&mut self, name: &str) -> Result<(), String> {
        let mut data = self.data.clone();
        data.keys.remove(name);
        self.replace(data)
    }
}

pub fn valid_temporary_email(email: &str) -> bool {
    email
        .strip_prefix("lobobase-")
        .and_then(|s| s.strip_suffix("@gestion.invalid"))
        .is_some_and(hex64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persistencia_rotacion_y_revocacion() {
        let dir = std::env::temp_dir().join(format!("lobo-{}", random_hex(8)));
        let mut store = Store::open(dir.clone()).unwrap();
        let token = store.issue("prueba", &"a".repeat(64)).unwrap();
        assert_eq!(token.len(), 64);
        assert!(!fs::read_to_string(dir.join("gestion.json"))
            .unwrap()
            .contains(&token));
        let mut store = Store::open(dir.clone()).unwrap();
        assert!(store.find(&token).is_some());
        let next = store.issue("prueba", &"a".repeat(64)).unwrap();
        assert!(store.find(&token).is_none());
        assert!(store.find(&next).is_some());
        assert!(store.find("falsa").is_none());
        store.revoke("prueba").unwrap();
        assert!(Store::open(dir.clone()).unwrap().find(&next).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn clave_de_plataforma_separada_de_las_de_app() {
        let dir = std::env::temp_dir().join(format!("lobo-{}", random_hex(8)));
        // Un estado anterior, sin el campo nuevo, sigue abriendo.
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("gestion.json"), r#"{"keys":{},"pending":[]}"#).unwrap();
        let mut store = Store::open(dir.clone()).unwrap();
        let app = store.issue("prueba", &"a".repeat(64)).unwrap();
        let platform = store.issue_platform().unwrap();
        assert!(!fs::read_to_string(dir.join("gestion.json")).unwrap().contains(&platform));
        let mut store = Store::open(dir.clone()).unwrap();
        assert!(store.find_platform(&platform).is_some() && store.find(&platform).is_none());
        assert!(store.find(&app).is_some() && store.find_platform(&app).is_none());
        let next = store.issue_platform().unwrap();
        assert!(store.find_platform(&platform).is_none() && store.find_platform(&next).is_some());
        store.revoke_platform().unwrap();
        let store = Store::open(dir.clone()).unwrap();
        assert!(store.find_platform(&next).is_none() && store.find(&app).is_some());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn fallo_de_escritura_no_publica_la_clave() {
        let dir = std::env::temp_dir().join(format!("lobo-{}", random_hex(8)));
        let mut store = Store::open(dir.clone()).unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert!(store.issue("prueba", &"a".repeat(64)).is_err());
        assert!(store.data.keys.is_empty());
    }
}
