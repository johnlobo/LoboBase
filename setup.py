#!/usr/bin/env python3
"""Genera la configuración de un servidor: .env, bootstrap/clients.json y caddy/.

  python3 setup.py midominio.com yo@midominio.com

Por defecto usa auth.DOMINIO, panel.DOMINIO y <app>.apps.DOMINIO; los nombres se cambian con
--auth, --panel y --apps (por ejemplo, --auth id si `auth` ya está ocupado).
--ensayo: lo mismo en local, sin HTTPS ni segundo factor (nunca en un servidor).
"""
import argparse, base64, json, pathlib, secrets

p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
p.add_argument("dominio")
p.add_argument("email", help="administrador de Rauthy y del panel")
p.add_argument("--ensayo", action="store_true")
p.add_argument("--auth", default="auth", help="subdominio del login")
p.add_argument("--panel", default="panel", help="subdominio del panel")
p.add_argument("--apps", default="apps", help="las apps serán <app>.APPS.DOMINIO")
args = p.parse_args()

root = pathlib.Path(__file__).resolve().parent
out = root / "ensayo" if args.ensayo else root
if (out / ".env").exists():
    raise SystemExit(f"{out / '.env'} ya existe; no lo sobrescribo (perderías las claves de cifrado).")

domain, email = args.dominio.lower(), args.email.lower()
scheme, port = ("http", ":8880") if args.ensayo else ("https", "")
auth_host, panel_host = f"{args.auth}.{domain}", f"{args.panel}.{domain}"
auth, panel = auth_host + port, panel_host + port
apps = f"{args.apps}.{domain}"

key = {"name": "panel", "access": [
    {"group": "Clients", "access_rights": ["read", "create", "update", "delete"]},
    {"group": "Secrets", "access_rights": ["update"]},
    # Pestañas Acceso y Usuarios del panel. Sin "delete": borrar usuarios no se delega al panel.
    {"group": "Users", "access_rights": ["read", "create", "update"]},
    {"group": "Groups", "access_rights": ["read", "create", "delete"]},
]}
enc_id, client_secret = secrets.token_hex(4), secrets.token_hex(32)
env = {
    # Rauthy
    "PUB_URL": auth,
    "RP_ID": auth_host,
    "RP_ORIGIN": f"{scheme}://{auth_host}{port or ':443'}",
    "BOOTSTRAP_DIR": "/app/bootstrap",
    "BOOTSTRAP_ADMIN_EMAIL": email,
    "BOOTSTRAP_API_KEY": base64.b64encode(json.dumps(key).encode()).decode(),
    "BOOTSTRAP_API_KEY_SECRET": secrets.token_hex(32),
    "HQL_SECRET_RAFT": secrets.token_hex(24),
    "HQL_SECRET_API": secrets.token_hex(24),
    "ENC_KEYS": f"{enc_id}/{base64.b64encode(secrets.token_bytes(32)).decode()}",
    "ENC_KEY_ACTIVE": enc_id,
    # Panel
    "RAUTHY_PUBLIC_URL": f"{scheme}://{auth}/auth/v1",
    "PANEL_PUBLIC_URL": f"{scheme}://{panel}",
    "APP_URL_TEMPLATE": f"{scheme}://{{name}}.{apps}{port}",
    "PANEL_ADMINS": email,
    "PANEL_CLIENT_SECRET": client_secret,
    "PB_ADMIN_EMAIL": email,
}
if args.ensayo:
    env.update({"COOKIE_MODE": "danger-insecure", "ADMIN_FORCE_MFA": "false",
                "PROXY_MODE": "false",  # en modo proxy Rauthy exige https
                "BOOTSTRAP_ADMIN_PASSWORD_PLAIN": "Test-" + secrets.token_hex(12),
                "ENV_FILE": "ensayo/.env", "BOOTSTRAP_PATH": "./ensayo/bootstrap"})

site = "http://" if args.ensayo else ""
tls_block = "" if args.ensayo else "\ttls {\n\t\ton_demand\n\t}\n"
caddy = f"""# Generado por setup.py. Impórtalo desde tu Caddyfile.
{site}{auth_host} {{
\treverse_proxy rauthy:8080
}}

{site}{panel_host} {{
\trespond /tls-ask 404
\treverse_proxy panel:8080
}}

# Todas las apps: el subdominio decide el contenedor.
{site}*.{apps} {{
{tls_block}\t@app header_regexp app Host ^([a-z][a-z0-9-]+)\\.{apps.replace('.', chr(92) + '.')}(:[0-9]+)?$
\thandle @app {{
\t\treverse_proxy suite-app-{{re.app.1}}:8090
\t}}
\thandle {{
\t\trespond 404
\t}}
}}
"""
global_block = "{\n\ton_demand_tls {\n\t\task http://panel:8080/tls-ask\n\t}\n}\n"

(out / "bootstrap").mkdir(parents=True, exist_ok=True)
(out / "caddy").mkdir(exist_ok=True)
(out / "caddy" / "lobobase.caddy").write_text(caddy, newline="\n")
(out / "caddy" / "global.caddy").write_text(global_block, newline="\n")
(out / "bootstrap" / "clients.json").write_text(json.dumps([{
    "id": "panel", "name": "Panel",
    "secret": {"Plain": client_secret},
    "redirect_uris": [f"{scheme}://{panel}/callback"],
    "enabled": True,
    "flows_enabled": ["authorization_code"],
    "access_token_alg": "EdDSA", "id_token_alg": "EdDSA",
    "auth_code_lifetime": 60, "access_token_lifetime": 600,
    "scopes": ["openid", "email"], "default_scopes": ["openid", "email"],
    "challenges": ["S256"], "force_mfa": not args.ensayo,
}], indent=2))
(out / ".env").write_text("".join(f"{k}={v}\n" for k, v in env.items()), newline="\n")
(out / ".env").chmod(0o600)
for path, mode in ((out / "bootstrap", 0o755), (out / "bootstrap" / "clients.json", 0o644)):
    path.chmod(mode)

print(f"Creado en {out}: .env, bootstrap/ y caddy/")
