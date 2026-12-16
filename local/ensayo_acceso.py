"""Comprueba contra el Rauthy local lo que hace la pestaña Acceso del panel: crear usuarios y
cambiar sus grupos con PATCH sin tocar el resto de campos. Solo para el entorno de local/."""
import json, pathlib, secrets, urllib.error, urllib.request

env = dict(l.split("=", 1) for l in (pathlib.Path(__file__).parent / ".env").read_text().splitlines() if "=" in l)
RA = "http://localhost:8081/auth/v1"
KEY = f"API-Key panel${env['BOOTSTRAP_API_KEY_SECRET']}"


def call(method, path, body=None, expect=200):
    req = urllib.request.Request(
        RA + path, json.dumps(body).encode() if body is not None else None,
        {"Content-Type": "application/json", "Authorization": KEY}, method=method)
    try:
        with urllib.request.urlopen(req, timeout=20) as r:
            status, raw = r.status, r.read()
    except urllib.error.HTTPError as e:
        status, raw = e.code, e.read()
    assert status == expect, f"{method} {path} -> {status} (esperado {expect}): {raw[:300]!r}"
    return json.loads(raw) if raw else None


def check(cond, text):
    print(("OK   " if cond else "FALLA"), text)
    if not cond:
        raise SystemExit(1)


tag = secrets.token_hex(3)
group = f"ensayo-{tag}-users"
email = f"ensayo-{tag}@example.test"

g = call("POST", "/groups", {"group": group})
check(g["name"] == group, f"grupo {group} creado")
check(group in [x["name"] for x in call("GET", "/groups")], "el grupo aparece en GET /groups")

u = call("POST", "/users", {"email": email, "given_name": "Ensayo", "family_name": "Prueba",
                            "language": "en", "roles": ["user"], "groups": ["user"]})
uid = u["id"]
check(u["email"] == email, f"usuario {email} creado sin contraseña (Magic Link)")
before = call("GET", f"/users/{uid}")
check(before["groups"] == ["user"], "grupos iniciales: ['user']")

# Añadir al grupo: el panel lee los grupos y envía la lista completa con PATCH.
new = before["groups"] + [group]
call("PATCH", f"/users/{uid}", {"put": [{"key": "groups", "value": new}], "del": []})
after = call("GET", f"/users/{uid}")
check(sorted(after["groups"]) == sorted(new), "PATCH añade el grupo")
for field in ("email", "given_name", "family_name", "roles", "enabled", "email_verified", "language"):
    check(after.get(field) == before.get(field), f"PATCH conserva «{field}»")

members = call("GET", f"/groups/{g['id']}/users")
check([m["id"] for m in members] == [uid], "GET /groups/{id}/users lista al usuario")

# Quitar del grupo.
call("PATCH", f"/users/{uid}", {"put": [{"key": "groups", "value": ["user"]}], "del": []})
check(call("GET", f"/users/{uid}")["groups"] == ["user"], "PATCH quita el grupo")
check(call("GET", f"/groups/{g['id']}/users") == [], "el grupo queda sin miembros")

# Pestaña Usuarios: invitar (sin roles, en español, ya dentro del grupo) y desactivar/reactivar.
inv_email = f"invitado-{tag}@example.test"
inv = call("POST", "/users", {"email": inv_email, "language": "es", "roles": [], "groups": [group]})
d = call("GET", f"/users/{inv['id']}")
check(d["roles"] == [] and d["groups"] == [group], "invitación sin roles y dentro del grupo")
check(d["email_verified"] is False and d.get("last_login") is None, "invitación pendiente: sin verificar y sin acceso")
check(d["language"] in ("es", "Es", "ES"), "idioma es")
dup = call("POST", "/users", {"email": inv_email, "language": "es", "roles": [], "groups": []}, expect=406)
print("     respuesta por correo duplicado:", json.dumps(dup)[:200])
check("UNIQUE constraint" in json.dumps(dup), "el correo duplicado se reconoce por «UNIQUE constraint» (lo usa friendly())")
call("PATCH", f"/users/{inv['id']}", {"put": [{"key": "enabled", "value": False}], "del": []})
check(call("GET", f"/users/{inv['id']}")["enabled"] is False, "PATCH desactiva la cuenta")
call("PATCH", f"/users/{inv['id']}", {"put": [{"key": "enabled", "value": True}], "del": []})
check(call("GET", f"/users/{inv['id']}")["enabled"] is True, "PATCH reactiva la cuenta")
check(call("GET", f"/users/{inv['id']}")["groups"] == [group], "desactivar y reactivar conserva los grupos")

# Una ruta no permitida a la clave del panel (no tiene Users: delete).
call("DELETE", f"/users/{uid}", expect=403)
check(True, "DELETE /users/{id} responde 403 con la clave del panel")

call("PATCH", f"/users/{inv['id']}", {"put": [{"key": "groups", "value": []}], "del": []})
call("DELETE", f"/groups/{g['id']}")
print("\nTodo correcto. El usuario de prueba queda en el Rauthy local (sin Users: delete).")
