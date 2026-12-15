//! Validación previa a la importación fusionada de PocketBase.
use serde_json::Value;
use std::collections::HashSet;

pub fn protected(c: &Value) -> bool {
    c["system"] == true
        || ["id", "name"].iter().any(|k| {
            c[*k]
                .as_str()
                .is_some_and(|s| s.starts_with('_') || s.eq_ignore_ascii_case("users"))
        })
}

/// Las colecciones auth propias pueden existir, pero nunca devolvemos sus secretos de tokens/OAuth.
pub fn exportable(mut collection: Value) -> Value {
    if collection["type"] == "auth" {
        if let Some(object) = collection.as_object_mut() {
            object.retain(|key, _| {
                [
                    "id",
                    "name",
                    "type",
                    "fields",
                    "indexes",
                    "listRule",
                    "viewRule",
                    "createRule",
                    "updateRule",
                    "deleteRule",
                    "created",
                    "updated",
                    "system",
                ]
                .contains(&key.as_str())
            });
        }
    }
    collection
}

fn same_name(value: &Value, name: &str) -> bool {
    value["name"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case(name))
}

fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, &'static str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Cada colección y campo necesita id, nombre y tipo")
}

/// Filtro conservador de nombres SQL, no un parser ni un sandbox.
/// Examina también tokens entre comillas simples: SQLite puede usarlos como nombres de tabla.
fn internal_reference(query: &str) -> bool {
    let mut chars = query.chars().peekable();
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$' || !c.is_ascii();
    while let Some(c) = chars.next() {
        let mut name = String::new();
        match c {
            '-' if chars.peek() == Some(&'-') => {
                chars.next();
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '*' && chars.peek() == Some(&'/') {
                        chars.next();
                        break;
                    }
                }
                continue;
            }
            '\'' | '"' | '`' | '[' => {
                let end = if c == '[' { ']' } else { c };
                while let Some(c) = chars.next() {
                    if c == end {
                        if chars.peek() == Some(&end) {
                            chars.next();
                            name.push(end);
                        } else {
                            break;
                        }
                    } else {
                        name.push(c);
                    }
                }
            }
            c if word(c) => {
                name.push(c);
                while chars.peek().is_some_and(|c| word(*c)) {
                    name.push(chars.next().unwrap());
                }
            }
            _ => continue,
        }
        if name.starts_with('_')
            || name.eq_ignore_ascii_case("sqlite_master")
            || name.eq_ignore_ascii_case("sqlite_schema")
        {
            return true;
        }
    }
    false
}

pub fn validate(input: &Value, current: &[Value]) -> Result<Vec<String>, &'static str> {
    let collections = input
        .as_array()
        .ok_or("El esquema debe ser un array de colecciones")?;
    if collections.is_empty() || collections.len() > 200 {
        return Err("El esquema debe contener entre 1 y 200 colecciones".into());
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut warnings = Vec::new();
    for c in collections {
        let (id, name, kind) = (text(c, "id")?, text(c, "name")?, text(c, "type")?);
        if protected(c)
            || current
                .iter()
                .any(|old| protected(old) && (old["id"] == id || same_name(old, name)))
        {
            return Err("No se pueden modificar users ni las colecciones de sistema".into());
        }
        // Los secretos de configuración no forman parte del esquema exportable.
        if !["base", "view", "auth"].contains(&kind) {
            return Err("Tipo de colección no válido".into());
        }
        if !ids.insert(id) || !names.insert(name.to_ascii_lowercase()) {
            return Err("Hay identificadores o nombres de colección duplicados".into());
        }
        let old = current.iter().find(|old| old["id"] == id);
        if current
            .iter()
            .any(|old| same_name(old, name) && old["id"] != id)
            || old.is_some_and(|old| old["type"] != kind)
        {
            return Err("No se puede cambiar el id de una colección existente ni su tipo".into());
        }
        if kind == "view"
            && !c["viewQuery"]
                .as_str()
                .is_some_and(|query| !query.trim().is_empty())
        {
            return Err("Cada vista necesita un viewQuery de texto no vacío");
        }
        if kind == "view" && internal_reference(c["viewQuery"].as_str().unwrap()) {
            return Err(
                "Las vistas no pueden referenciar tablas internas ni el catálogo de SQLite",
            );
        }
        let fields = match c.get("fields") {
            None if kind == "view" => &[][..],
            value => value
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .ok_or("Cada colección necesita un array fields")?,
        };
        let mut field_ids = HashSet::new();
        let mut field_names = HashSet::new();
        for f in fields {
            let (fid, fname, ftype) = (text(f, "id")?, text(f, "name")?, text(f, "type")?);
            if !field_ids.insert(fid) || !field_names.insert(fname.to_ascii_lowercase()) {
                return Err("Hay identificadores o nombres de campo duplicados".into());
            }
            if let Some(old_fields) = old.and_then(|c| c["fields"].as_array()) {
                if old_fields.iter().any(|prev| {
                    (same_name(prev, fname) && (prev["id"] != fid || prev["type"] != ftype))
                        || (prev["id"] == fid && prev["type"] != ftype)
                }) {
                    return Err("No se puede cambiar el id o tipo de un campo existente".into());
                }
            }
        }
        for rule in [
            "listRule",
            "viewRule",
            "createRule",
            "updateRule",
            "deleteRule",
        ] {
            if !c[rule].is_null() && !c[rule].is_string() {
                return Err("Las reglas deben ser texto o null".into());
            }
            if c[rule] == "" {
                warnings.push(format!(
                    "{name}.{rule}: regla vacía; acceso abierto a internet"
                ));
            }
        }
    }
    Ok(warnings)
}

/// PocketBase regenera los ids de columnas al guardar una vista, incluso sin cambios.
/// Tras validar, omite solo las vistas cuyos valores enviados ya coinciden con los actuales.
pub fn pending_imports(input: &Value, current: &[Value]) -> Vec<Value> {
    input
        .as_array()
        .into_iter()
        .flatten()
        .filter(|collection| {
            !(collection["type"] == "view"
                && current.iter().any(|old| {
                    old["id"] == collection["id"]
                        && collection.as_object().is_some_and(|fields| {
                            fields
                                .iter()
                                .all(|(key, value)| old.get(key) == Some(value))
                        })
                }))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn collection() -> Value {
        json!({"id":"pbc_notas", "name":"notas", "type":"base", "fields":[{"id":"f_texto", "name":"texto", "type":"text"}]})
    }
    #[test]
    fn rechazos_de_esquema() {
        let old = collection();
        let mut cases = vec![json!({}), json!([])];
        for (key, value) in [
            ("name", json!("users")),
            ("name", json!("USERS")),
            ("id", json!("_pb_users_auth_")),
            ("name", json!("_privada")),
            ("id", json!("_privada")),
            ("id", Value::Null),
            ("system", json!(true)),
            ("type", json!("invalido")),
            ("type", json!("view")),
            ("id", json!("otro_id")),
            ("fields", Value::Null),
            ("listRule", json!(true)),
        ] {
            let mut c = old.clone();
            c[key] = value;
            cases.push(json!([c]));
        }
        for (key, value) in [
            ("id", Value::Null),
            ("id", json!("nuevo")),
            ("type", json!("number")),
        ] {
            let mut c = old.clone();
            c["fields"][0][key] = value;
            cases.push(json!([c]));
        }
        let mut renamed = old.clone();
        renamed["fields"][0]["name"] = json!("renombrado");
        renamed["fields"][0]["type"] = json!("number");
        cases.push(json!([renamed]));
        cases.push(json!([old.clone(), old.clone()]));
        let mut c = old.clone();
        let field = c["fields"][0].clone();
        c["fields"].as_array_mut().unwrap().push(field);
        cases.push(json!([c]));
        for case in cases {
            assert!(validate(&case, &[old.clone()]).is_err(), "Aceptado: {case}");
        }
        let mut system = old.clone();
        system["system"] = json!(true);
        assert!(validate(&json!([old.clone()]), &[system]).is_err());
    }
    fn view() -> Value {
        json!({"id": "pbc_vista", "name": "vista", "type": "view", "viewQuery": "SELECT id, texto FROM notas"})
    }
    #[test]
    fn vistas_con_y_sin_fields() {
        let c = view();
        assert!(validate(&json!([c.clone()]), &[]).is_ok());
        let mut with_fields = c.clone();
        with_fields["fields"] = collection()["fields"].clone();
        assert!(validate(&json!([with_fields.clone()]), &[]).is_ok());
        assert!(validate(&json!([c]), &[with_fields.clone()]).is_ok());
        with_fields["fields"][0]["id"] = Value::Null;
        assert!(validate(&json!([with_fields]), &[]).is_err());
        let mut invalid_fields = view();
        invalid_fields["fields"] = Value::Null;
        assert!(validate(&json!([invalid_fields]), &[]).is_err());
    }
    #[test]
    fn vista_necesita_view_query() {
        let mut c = view();
        c.as_object_mut().unwrap().remove("viewQuery");
        assert!(validate(&json!([c]), &[]).is_err());
        for query in [Value::Null, json!(""), json!(" \n\t"), json!(42)] {
            let mut c = view();
            c["viewQuery"] = query;
            assert!(validate(&json!([c]), &[]).is_err());
        }
    }
    #[test]
    fn vistas_rechazan_tablas_internas() {
        for table in [
            "_superusers",
            "_collections",
            "_privada",
            "_SuPeRuSeRs",
            "SQLITE_MASTER",
            "sQlItE_sChEmA",
        ] {
            for quoted in [
                table.to_string(),
                format!("\"{table}\""),
                format!("`{table}`"),
                format!("[{table}]"),
                format!("'{table}'"),
            ] {
                for query in [
                    format!("SELECT id FROM {quoted}"),
                    format!("SELECT id FROM main.{quoted}"),
                    format!("SELECT n.id FROM notas n JOIN {quoted} t ON n.id = t.id"),
                    format!("SELECT n.id FROM notas n, {quoted} t"),
                    format!("SELECT id FROM (SELECT id FROM {quoted})"),
                    format!("WITH datos AS (SELECT id FROM {quoted}) SELECT id FROM datos"),
                    format!("SELECT id FROM/**/{quoted}"),
                    format!("SELECT id FROM -- comentario\n{quoted}"),
                ] {
                    let mut c = view();
                    c["viewQuery"] = json!(query);
                    c["listRule"] = json!("");
                    assert!(validate(&json!([c]), &[]).is_err(), "Aceptada: {query}");
                }
            }
        }
    }
    #[test]
    fn vistas_permiten_tablas_normales_y_comentarios() {
        for query in [
            "SELECT id FROM notas",
            "SELECT id FROM \"notas\"",
            "SELECT id FROM `notas`",
            "SELECT id FROM [notas]",
            "SELECT id FROM 'notas'",
            "SELECT id FROM notas /* _superusers sqlite_master */",
            "SELECT id FROM notas -- _collections sqlite_schema",
            "SELECT id FROM notas_archivadas",
            "SELECT id FROM sqlite_master_copia",
            "SELECT id FROM notas WHERE texto = 'una frase con _superusers'",
        ] {
            let mut c = view();
            c["viewQuery"] = json!(query);
            assert!(validate(&json!([c]), &[]).is_ok(), "Rechazada: {query}");
        }
        // El filtro prefiere rechazar también columnas, alias o literales con estos nombres.
        for query in [
            "SELECT _privado FROM notas",
            "SELECT '_superusers' AS texto FROM notas",
            "SELECT \"_su\"\"perusers\" FROM notas",
        ] {
            assert!(internal_reference(query));
        }
    }
    #[test]
    fn no_reimporta_vistas_sin_cambios() {
        let c = view();
        let mut current = c.clone();
        current["fields"] = collection()["fields"].clone();
        assert!(pending_imports(&json!([c.clone()]), &[current.clone()]).is_empty());
        assert!(pending_imports(&json!([current.clone()]), &[current.clone()]).is_empty());
        let mut changed = c.clone();
        changed["viewQuery"] = json!("SELECT id FROM notas");
        assert_eq!(
            pending_imports(&json!([c, changed.clone(), collection()]), &[current]),
            vec![changed, collection()]
        );
        assert_eq!(pending_imports(&json!([view()]), &[]), vec![view()]);
    }
    #[test]
    fn otros_tipos_siguen_necesitando_fields() {
        for kind in ["base", "auth"] {
            let mut c = collection();
            c["type"] = json!(kind);
            c.as_object_mut().unwrap().remove("fields");
            assert!(validate(&json!([c]), &[]).is_err());
        }
    }
    #[test]
    fn no_exporta_secretos_auth() {
        let mut c = collection();
        c["type"] = json!("auth");
        c["oauth2"] = json!({"providers": [{"clientSecret": "secreto-de-prueba"}]});
        c["authToken"] = json!({"secret": "secreto-de-prueba"});
        let exported = exportable(c);
        assert_eq!(exported["name"], "notas");
        assert!(!exported.to_string().contains("secreto-de-prueba"));
    }
    #[test]
    fn nombres_sin_distinguir_mayusculas() {
        let old = collection();
        let mut c = old.clone();
        c["fields"][0]["name"] = json!("TEXTO");
        c["fields"][0]["id"] = json!("otro_id");
        assert!(validate(&json!([c]), &[old.clone()]).is_err());
        let mut c = old.clone();
        c["name"] = json!("NOTAS");
        c["id"] = json!("otro_id");
        assert!(validate(&json!([c]), &[old]).is_err());
    }
    #[test]
    fn fusion_y_avisos() {
        let old = collection();
        let mut c = old.clone();
        c["fields"] = json!([]);
        c["listRule"] = json!("");
        c["viewRule"] = json!("");
        assert_eq!(validate(&json!([c]), &[old]).unwrap().len(), 2);
    }
}
