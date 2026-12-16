//! Usuarios y grupos de Rauthy para la pestaña Acceso. Usa la API key del panel.
//!
//! Los cambios de grupos van con `PATCH /users/{id}`: Rauthy lee el usuario y reescribe solo la
//! clave indicada, así que el panel nunca reenvía roles, contraseñas ni datos personales.
use crate::{create::rauthy, Config};
use reqwest::Method;
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct User {
    pub id: String,
    pub email: String,
    pub name: String,
    pub last_login: Option<i64>,
}

/// Lo que muestra la pestaña Acceso de una app.
pub struct Access {
    /// Prefijo de grupo exigido por el cliente OIDC; `None` si entra cualquiera.
    pub prefix: Option<String>,
    pub redirects: Vec<String>,
    pub groups: Vec<Group>,
    /// Grupos que cumplen el prefijo, con sus miembros.
    pub members: Vec<(Group, Vec<User>)>,
    /// Usuarios que todavía no están en ningún grupo que cumpla el prefijo.
    pub candidates: Vec<User>,
}

/// Traduce el error de Rauthy a un mensaje para el administrador, sin volcar la respuesta cruda.
pub fn friendly(error: &str) -> String {
    if let Some(i) = error.find("Needed: ") {
        let needed: String = error[i + 8..].chars().take_while(|c| !matches!(c, '"' | '}' | '\\')).collect();
        return format!("La clave del panel en Rauthy no tiene permiso: necesita {}.", needed.trim());
    }
    if error.contains("respondió 404") {
        return "Rauthy no encuentra ese usuario, grupo o cliente.".into();
    }
    "No se pudo consultar Rauthy.".into()
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn user_of(v: &Value) -> User {
    let name = format!("{} {}", text(v, "given_name"), text(v, "family_name"));
    User { id: text(v, "id"), email: text(v, "email"), name: name.trim().to_string(), last_login: v["last_login"].as_i64() }
}

fn list(v: Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

pub async fn groups(cfg: &Config) -> Result<Vec<Group>, String> {
    let all = rauthy(cfg, Method::GET, "/groups", None).await?;
    Ok(list(all).iter().map(|g| Group { id: text(g, "id"), name: text(g, "name") }).collect())
}

/// Con muchos usuarios Rauthy pagina (206) y esto solo devuelve la primera página.
pub async fn users(cfg: &Config) -> Result<Vec<User>, String> {
    let all = rauthy(cfg, Method::GET, "/users", None).await?;
    Ok(list(all).iter().map(user_of).collect())
}

async fn members(cfg: &Config, group: &Group) -> Result<Vec<User>, String> {
    let all = rauthy(cfg, Method::GET, &format!("/groups/{}/users", group.id), None).await?;
    Ok(list(all).iter().map(user_of).collect())
}

pub async fn user_groups(cfg: &Config, user_id: &str) -> Result<Vec<String>, String> {
    let user = rauthy(cfg, Method::GET, &format!("/users/{user_id}"), None).await?;
    Ok(list(user["groups"].clone()).iter().filter_map(|g| g.as_str().map(String::from)).collect())
}

pub async fn set_user_groups(cfg: &Config, user_id: &str, groups: &[String]) -> Result<(), String> {
    rauthy(
        cfg,
        Method::PATCH,
        &format!("/users/{user_id}"),
        Some(json!({"put": [{"key": "groups", "value": groups}], "del": []})),
    )
    .await
    .map(|_| ())
}

pub async fn client(cfg: &Config, app: &str) -> Result<Value, String> {
    rauthy(cfg, Method::GET, &format!("/clients/app-{app}"), None).await
}

pub async fn save_client(cfg: &Config, app: &str, client: Value) -> Result<(), String> {
    rauthy(cfg, Method::PUT, &format!("/clients/app-{app}"), Some(client)).await.map(|_| ())
}

pub fn prefix_of(client: &Value) -> Option<String> {
    client["restrict_group_prefix"].as_str().filter(|s| !s.is_empty()).map(String::from)
}

/// Grupos que cumplen el prefijo de restricción (el cliente admite cualquiera que empiece igual).
pub fn matching<'a>(groups: &'a [Group], prefix: &str) -> Vec<&'a Group> {
    groups.iter().filter(|g| g.name.starts_with(prefix)).collect()
}

/// Lista de grupos tras añadir o quitar uno, sin duplicados y conservando el resto.
pub fn with_group(current: &[String], group: &str, add: bool) -> Vec<String> {
    let mut out: Vec<String> = current.iter().filter(|g| g.as_str() != group).cloned().collect();
    if add {
        out.push(group.to_string());
    } else if out.len() == current.len() {
        return current.to_vec();
    }
    out
}

/// Los identificadores de Rauthy son alfanuméricos; evita colar rutas en las URL.
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub async fn access(cfg: &Config, app: &str) -> Result<Access, String> {
    let client = client(cfg, app).await?;
    let prefix = prefix_of(&client);
    let redirects = list(client["redirect_uris"].clone()).iter().filter_map(|u| u.as_str().map(String::from)).collect();
    let groups = groups(cfg).await?;
    let mut members_by_group = Vec::new();
    if let Some(prefix) = &prefix {
        for group in matching(&groups, prefix) {
            members_by_group.push((group.clone(), members(cfg, group).await?));
        }
    }
    let candidates = users(cfg)
        .await?
        .into_iter()
        .filter(|u| !members_by_group.iter().any(|(_, list)| list.iter().any(|m| m.id == u.id)))
        .collect();
    Ok(Access { prefix, redirects, groups, members: members_by_group, candidates })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(name: &str) -> Group {
        Group { id: name.into(), name: name.into() }
    }

    #[test]
    fn mensaje_de_permiso_nombra_el_derecho() {
        let e = r#"/auth/v1/groups respondió 403 Forbidden: {"error":"Forbidden","message":"Bad permissions for given ApiKey. Needed: Groups / Read"}"#;
        assert_eq!(friendly(e), "La clave del panel en Rauthy no tiene permiso: necesita Groups / Read.");
    }

    #[test]
    fn errores_sin_detalle_no_vuelcan_la_respuesta() {
        assert_eq!(friendly("/users respondió 500: secreto interno"), "No se pudo consultar Rauthy.");
        assert!(friendly("/users/x respondió 404 Not Found: {}").contains("no encuentra"));
    }

    #[test]
    fn el_prefijo_admite_grupos_que_empiezan_igual() {
        let groups = [g("crtrainer-users"), g("crtrainer-users-extra"), g("admin"), g("cr")];
        let names: Vec<_> = matching(&groups, "crtrainer-users").iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["crtrainer-users", "crtrainer-users-extra"]);
        assert!(matching(&groups, "nada").is_empty());
    }

    #[test]
    fn anadir_y_quitar_grupos_conserva_el_resto() {
        let now = vec!["user".to_string(), "a".to_string()];
        assert_eq!(with_group(&now, "b", true), ["user", "a", "b"]);
        assert_eq!(with_group(&now, "a", true), ["user", "a"]);
        assert_eq!(with_group(&now, "a", false), ["user"]);
        assert_eq!(with_group(&now, "zz", false), ["user", "a"]);
    }

    #[test]
    fn ids_con_caracteres_de_ruta_se_rechazan() {
        assert!(valid_id("a1B2-c_3"));
        for bad in ["", "../x", "a/b", "a b", "a?b", &"x".repeat(65)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn restriccion_vacia_equivale_a_sin_restriccion() {
        assert_eq!(prefix_of(&json!({"restrict_group_prefix": ""})), None);
        assert_eq!(prefix_of(&json!({"restrict_group_prefix": null})), None);
        assert_eq!(prefix_of(&json!({"restrict_group_prefix": "x-users"})), Some("x-users".into()));
    }
}
