"""Prueba las APIs de Rauthy y PocketBase y conecta el login OIDC."""
import json, pathlib, urllib.error, urllib.request

env = dict(l.split("=", 1) for l in (pathlib.Path(__file__).parent / ".env").read_text().splitlines() if "=" in l)
RA, PB = "http://localhost:8081/auth/v1", "http://localhost:8090/api"

def call(method, url, auth=None, body=None):
    headers = {"Content-Type": "application/json"}
    if auth:
        headers["Authorization"] = auth
    req = urllib.request.Request(url, json.dumps(body).encode() if body is not None else None, headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=20) as r:
            raw = r.read()
            return json.loads(raw) if raw else None
    except urllib.error.HTTPError as e:
        raise SystemExit(f"{method} {url} -> {e.code}: {e.read().decode()[:400]}")

key = f"API-Key panel${env['BOOTSTRAP_API_KEY_SECRET']}"
print("Rauthy usuarios:", [u["email"] for u in call("GET", f"{RA}/users", key)])
print("Rauthy clientes:", [c["id"] for c in call("GET", f"{RA}/clients", key)])
group = call("POST", f"{RA}/groups", key, {"group": "panel-test"})
call("DELETE", f"{RA}/groups/{group['id']}", key)
print("Rauthy: grupo de prueba creado y borrado")

token = call("POST", f"{PB}/collections/_superusers/auth-with-password",
             body={"identity": env["PB_ADMIN_EMAIL"], "password": env["PB_ADMIN_PASSWORD"]})["token"]
call("PATCH", f"{PB}/collections/users", token, {"oauth2": {"enabled": True, "providers": [{
    "name": "oidc", "displayName": "Rauthy", "pkce": True,
    "clientId": "pocketbase-test", "clientSecret": env["OIDC_CLIENT_SECRET"],
    "authURL": f"{RA}/oidc/authorize",                        # lo abre el navegador
    "tokenURL": "http://rauthy:8080/auth/v1/oidc/token",       # lo llama PocketBase
    "userInfoURL": "http://rauthy:8080/auth/v1/oidc/userinfo",
}]}})
print("PocketBase: proveedor OIDC configurado")
print("PocketBase colecciones:", [c["name"] for c in call("GET", f"{PB}/collections", token)["items"]])
