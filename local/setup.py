"""Genera .env y bootstrap/clients.json con valores de PRUEBA aleatorios."""
import base64, json, pathlib, secrets, sys

here = pathlib.Path(__file__).parent
if (here / ".env").exists():
    sys.exit(".env ya existe")

key = {"name": "panel", "access": [
    {"group": "Users", "access_rights": ["read"]},
    {"group": "Clients", "access_rights": ["read", "create", "update", "delete"]},
    {"group": "Secrets", "access_rights": ["update"]},
    {"group": "Groups", "access_rights": ["read", "create", "delete"]},
]}
enc_id = secrets.token_hex(4)
client_secret = secrets.token_hex(32)
panel_secret = secrets.token_hex(32)
env = {
    "PUB_URL": "localhost:8081",
    "PROXY_MODE": "false",
    "COOKIE_MODE": "danger-insecure",
    "ADMIN_FORCE_MFA": "false",
    "RP_ID": "localhost",
    "RP_ORIGIN": "http://localhost:8081",
    "BOOTSTRAP_DIR": "/app/bootstrap",
    "BOOTSTRAP_ADMIN_EMAIL": "admin@example.test",
    "BOOTSTRAP_ADMIN_PASSWORD_PLAIN": "Test-" + secrets.token_hex(12),
    "BOOTSTRAP_API_KEY": base64.b64encode(json.dumps(key).encode()).decode(),
    "BOOTSTRAP_API_KEY_SECRET": secrets.token_hex(32),
    "HQL_SECRET_RAFT": secrets.token_hex(24),
    "HQL_SECRET_API": secrets.token_hex(24),
    "ENC_KEYS": f"{enc_id}/{base64.b64encode(secrets.token_bytes(32)).decode()}",
    "ENC_KEY_ACTIVE": enc_id,
    # No las lee Rauthy; las usa probe.py
    "PB_ADMIN_EMAIL": "admin@example.test",
    "PB_ADMIN_PASSWORD": "Test-" + secrets.token_hex(12),
    "OIDC_CLIENT_SECRET": client_secret,
    "PANEL_CLIENT_SECRET": panel_secret,
}
(here / ".env").write_text("".join(f"{k}={v}\n" for k, v in env.items()), newline="\n")
(here / "bootstrap").mkdir(exist_ok=True)
(here / "bootstrap" / "clients.json").write_text(json.dumps([{
    "id": "pocketbase-test", "name": "PocketBase test",
    "secret": {"Plain": client_secret},
    "redirect_uris": ["http://localhost:8090/", "http://localhost:8090/api/oauth2-redirect"],
    "enabled": True,
    "flows_enabled": ["authorization_code", "refresh_token"],
    "access_token_alg": "EdDSA", "id_token_alg": "EdDSA",
    "auth_code_lifetime": 60, "access_token_lifetime": 3600,
    "scopes": ["openid", "profile", "email"],
    "default_scopes": ["openid", "profile", "email"],
    "challenges": ["S256"], "force_mfa": False,
}, {
    "id": "panel", "name": "Panel",
    "secret": {"Plain": panel_secret},
    "redirect_uris": ["http://localhost:8095/callback"],
    "post_logout_redirect_uris": ["http://localhost:8095/salido"],
    "enabled": True,
    "flows_enabled": ["authorization_code"],
    "access_token_alg": "EdDSA", "id_token_alg": "EdDSA",
    "auth_code_lifetime": 60, "access_token_lifetime": 600,
    "scopes": ["openid", "email"],
    "default_scopes": ["openid", "email"],
    "challenges": ["S256"], "force_mfa": False,
}], indent=2))
print("Creados .env y bootstrap/clients.json")
