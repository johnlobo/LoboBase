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
    if error.contains("UNIQUE constraint") || error.contains("already in use") {
        return "Ese correo ya tiene cuenta. Dale acceso desde la pestaña Acceso.".into();
    }
    if error.contains("respondió 400") {
        return "Rauthy ha rechazado los datos; revisa el correo.".into();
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

/// Usuario con los datos que necesita la pestaña Usuarios.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub user: User,
    pub enabled: bool,
    pub verified: bool,
    pub roles: Vec<String>,
    pub groups: Vec<String>,
}

pub struct Directory {
    pub prefix: Option<String>,
    pub users: Vec<Detail>,
    /// Hay más usuarios de los que se muestran.
    pub truncated: bool,
}

/// Máximo de usuarios que se detallan (una petición a Rauthy por usuario).
pub const DIRECTORY_LIMIT: usize = 100;

pub fn detail_of(v: &Value) -> Detail {
    let strings = |key: &str| list(v[key].clone()).iter().filter_map(|s| s.as_str().map(String::from)).collect();
    Detail {
        user: user_of(v),
        enabled: v["enabled"].as_bool().unwrap_or(true),
        verified: v["email_verified"].as_bool().unwrap_or(false),
        roles: strings("roles"),
        groups: strings("groups"),
    }
}

pub async fn detail(cfg: &Config, id: &str) -> Result<Detail, String> {
    Ok(detail_of(&rauthy(cfg, Method::GET, &format!("/users/{id}"), None).await?))
}

pub async fn directory(cfg: &Config, app: &str) -> Result<Directory, String> {
    let prefix = prefix_of(&client(cfg, app).await?);
    let all = users(cfg).await?;
    let truncated = all.len() > DIRECTORY_LIMIT;
    let mut users = Vec::new();
    for u in all.iter().take(DIRECTORY_LIMIT) {
        users.push(detail(cfg, &u.id).await?);
    }
    Ok(Directory { prefix, users, truncated })
}

/// ¿Puede entrar en la app? Sin restricción de grupo, entra cualquiera.
pub fn has_access(groups: &[String], prefix: Option<&str>) -> bool {
    prefix.is_none_or(|p| groups.iter().any(|g| g.starts_with(p)))
}

/// Cuenta creada y sin entrar nunca: sigue esperando que el usuario use su correo de alta.
pub fn invitation_pending(d: &Detail) -> bool {
    !d.verified && d.user.last_login.is_none()
}

/// Desactivar es global: se impide dejar fuera a un administrador de Rauthy o a uno mismo.
pub fn can_disable(d: &Detail, admin_email: &str) -> Result<(), &'static str> {
    if d.roles.iter().any(|r| r == "rauthy_admin") {
        return Err("No se puede desactivar a un administrador de Rauthy desde el panel.");
    }
    if d.user.email.eq_ignore_ascii_case(admin_email) {
        return Err("No puedes desactivar tu propia cuenta.");
    }
    Ok(())
}

pub fn valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else { return false };
    email.len() <= 254
        && !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !email.chars().any(|c| c.is_whitespace() || c.is_control() || "<>\",;()".contains(c))
}

/// Crea la cuenta sin contraseña: Rauthy envía por correo el enlace para fijarla.
pub async fn invite(cfg: &Config, email: &str, groups: &[String]) -> Result<User, String> {
    let created = rauthy(
        cfg,
        Method::POST,
        "/users",
        Some(json!({"email": email, "language": "es", "roles": [], "groups": groups})),
    )
    .await?;
    Ok(user_of(&created))
}

/// Contraseña inicial: 16 letras y cifras en cuatro grupos separados por guiones. Cumple las
/// políticas habituales (mayúscula, minúscula, cifra y símbolo) y se sortea sin sesgo.
pub fn generate_password() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    // Se descartan los bytes que no caben en un múltiplo del alfabeto, para no favorecer a unos símbolos.
    let limit = 256 - 256 % ALPHABET.len();
    loop {
        let mut chars = Vec::with_capacity(16);
        while chars.len() < 16 {
            let mut buf = [0u8; 32];
            getrandom::fill(&mut buf).expect("sin fuente de aleatoriedad");
            chars.extend(buf.iter().filter(|b| (**b as usize) < limit).map(|b| ALPHABET[*b as usize % ALPHABET.len()]));
        }
        chars.truncate(16);
        let has = |f: fn(&u8) -> bool| chars.iter().any(f);
        if has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) && has(u8::is_ascii_digit) {
            return chars.chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-");
        }
    }
}

/// Nombre y apellido provisionales: Rauthy exige ambos para fijar una contraseña. Se toma la parte
/// local del correo (solo letras y cifras) y la persona puede cambiarlos en su cuenta.
pub fn placeholder_names(email: &str) -> (String, String) {
    let local: String = email.split('@').next().unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric()).take(32).collect();
    (if local.is_empty() { "Usuario".to_string() } else { local }, "Usuario".to_string())
}

/// Crea la cuenta y le fija una contraseña inicial, que se devuelve una sola vez. El error indica
/// si la cuenta llegó a crearse (`true`): en ese caso la persona aún puede usar el enlace del correo.
pub async fn create_with_password(cfg: &Config, email: &str, groups: &[String]) -> Result<(User, String), (bool, String)> {
    let user = invite(cfg, email, groups).await.map_err(|e| (false, e))?;
    let password = generate_password();
    let (given, family) = placeholder_names(email);
    let body = json!({
        "email": email, "given_name": given, "family_name": family, "language": "es",
        "roles": [], "groups": groups, "enabled": true, "email_verified": false, "password": password,
    });
    rauthy(cfg, Method::PUT, &format!("/users/{}", user.id), Some(body)).await.map_err(|e| (true, e))?;
    Ok((User { name: format!("{given} {family}"), ..user }, password))
}

/// Nombre de un grupo nuevo: lo mismo que acepta Rauthy (`^[a-z0-9-_/,:*]{2,64}$`).
pub fn valid_new_group(name: &str) -> bool {
    (2..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_/,:*".contains(&b))
}

/// Crea un grupo vacío. Necesita el derecho `Groups: create` en la clave del panel.
pub async fn create_group(cfg: &Config, name: &str) -> Result<Group, String> {
    let created = rauthy(cfg, Method::POST, "/groups", Some(json!({"group": name}))).await?;
    Ok(Group { id: text(&created, "id"), name: text(&created, "name") })
}

pub async fn set_enabled(cfg: &Config, id: &str, enabled: bool) -> Result<(), String> {
    rauthy(
        cfg,
        Method::PATCH,
        &format!("/users/{id}"),
        Some(json!({"put": [{"key": "enabled", "value": enabled}], "del": []})),
    )
    .await
    .map(|_| ())
}

/// Grupo al que se añade a un usuario invitado: el que se llama igual que el prefijo o, si no
/// existe, el primero que lo cumple.
pub fn invite_group<'a>(groups: &'a [Group], prefix: &str) -> Option<&'a Group> {
    let found = matching(groups, prefix);
    found.iter().find(|g| g.name == prefix).or(found.first()).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_contrasena_inicial_cumple_las_politicas_y_no_se_repite() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..200 {
            let p = generate_password();
            assert_eq!(p.len(), 19, "{p}");
            assert_eq!(p.matches('-').count(), 3);
            assert!(p.chars().any(|c| c.is_ascii_uppercase()) && p.chars().any(|c| c.is_ascii_lowercase()) && p.chars().any(|c| c.is_ascii_digit()));
            assert!(p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
            assert!(!p.contains(['0', 'O', '1', 'l', 'I']), "sin caracteres ambiguos: {p}");
            assert!(seen.insert(p));
        }
    }

    #[test]
    fn nombres_de_grupo_nuevo() {
        assert!(valid_new_group("miapp-users") && valid_new_group("a/b:c*") && valid_new_group("ab"));
        for bad in ["", "a", "Mal", "con espacio", "tilde-ñ", "punto.punto", &"x".repeat(65)] {
            assert!(!valid_new_group(bad), "{bad}");
        }
    }

    #[test]
    fn nombres_provisionales_validos() {
        assert_eq!(placeholder_names("ana@example.test"), ("ana".into(), "Usuario".into()));
        assert_eq!(placeholder_names("Ana.López+x@example.test").0, "AnaLpezx");
        assert_eq!(placeholder_names("+++@example.test").0, "Usuario");
        assert_eq!(placeholder_names(&format!("{}@x.es", "a".repeat(80))).0.len(), 32);
    }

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

    fn detail(email: &str, roles: &[&str], enabled: bool, verified: bool, login: Option<i64>) -> Detail {
        Detail {
            user: User { id: "u1".into(), email: email.into(), name: String::new(), last_login: login },
            enabled, verified,
            roles: roles.iter().map(|r| r.to_string()).collect(),
            groups: vec![],
        }
    }

    #[test]
    fn acceso_a_la_app_segun_el_prefijo() {
        let groups = vec!["user".to_string(), "x-users".to_string()];
        assert!(has_access(&groups, None));
        assert!(has_access(&groups, Some("x-users")));
        assert!(has_access(&groups, Some("x-")));
        assert!(!has_access(&groups, Some("y-users")));
        assert!(!has_access(&[], Some("x-users")));
    }

    #[test]
    fn invitacion_pendiente_solo_si_nunca_entro_ni_verifico() {
        assert!(invitation_pending(&detail("a@x.es", &[], true, false, None)));
        assert!(!invitation_pending(&detail("a@x.es", &[], true, true, None)));
        assert!(!invitation_pending(&detail("a@x.es", &[], true, false, Some(5))));
    }

    #[test]
    fn no_se_desactiva_a_admins_ni_a_uno_mismo() {
        assert!(can_disable(&detail("a@x.es", &[], true, true, None), "yo@x.es").is_ok());
        assert!(can_disable(&detail("a@x.es", &["admin", "rauthy_admin"], true, true, None), "yo@x.es").is_err());
        assert!(can_disable(&detail("Yo@X.es", &[], true, true, None), "yo@x.es").is_err());
    }

    #[test]
    fn correos_validos_e_invalidos() {
        for ok in ["a@b.es", "nombre.apellido+x@dominio.com"] {
            assert!(valid_email(ok), "{ok}");
        }
        for bad in ["", "a", "a@", "@b.es", "a@b", "a b@c.es", "a@b..", "a@@b.es", "a@b.es,c@d.es", "<a>@b.es", "a@.es"] {
            assert!(!valid_email(bad), "{bad}");
        }
    }

    #[test]
    fn grupo_de_invitacion_prefiere_el_nombre_exacto() {
        let groups = [g("x-users-extra"), g("x-users"), g("otro")];
        assert_eq!(invite_group(&groups, "x-users").map(|g| g.name.as_str()), Some("x-users"));
        assert_eq!(invite_group(&groups, "x-").map(|g| g.name.as_str()), Some("x-users-extra"));
        assert!(invite_group(&groups, "zz").is_none());
    }

    #[test]
    fn correo_duplicado_tiene_mensaje_propio() {
        assert!(friendly(r#"/auth/v1/users respondió 406 Not Acceptable: {"error":"NotAccepted","message":"UNIQUE constraint on: 'email'"}"#).contains("ya tiene cuenta"));
        assert!(friendly("E-Mail is already in use").contains("ya tiene cuenta"));
    }
}
