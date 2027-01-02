#!/usr/bin/env python3
"""Peticiones reales contra local/. Solo crea y limpia recursos propios de esta ejecución.

Requiere Docker Compose y Playwright con Chromium; ejecutado también por api.yml.
Nunca debe apuntarse a un servidor ni reutilizarse con datos reales.
"""
import copy
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
REGISTRY = ROOT / "local" / ".api-test-resources.json"
PANEL = "http://localhost:8095"
RAUTHY = "http://localhost:8081/auth/v1"


def docker(*args):
    p = subprocess.run(["docker", *args], capture_output=True, text=True)
    if p.returncode:
        raise AssertionError("Falló Docker: " + args[0])  # Nunca imprime argumentos/contraseñas.
    return p.stdout.strip()


def request(url, method="GET", body=None, token=None, raw=None):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = token
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=180) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


def api(path, key=None, method="GET", body=None, status=200, raw=None):
    code, data = request(PANEL + "/api/v1/" + path, method, body, "Bearer " + key if key else None, raw)
    assert code == status, f"{method} /api/v1/{path}: esperado {status}, recibido {code}"
    result = json.loads(data)
    print(f"HTTP {code}: {method} /api/v1/{path}")
    return result


def cleanup():
    if not REGISTRY.exists():
        return
    env = dict(line.split("=", 1) for line in (ROOT / "local" / ".env").read_text().splitlines() if "=" in line)
    key = "API-Key panel$" + env["BOOTSTRAP_API_KEY_SECRET"]
    for app in json.loads(REGISTRY.read_text()):
        inspect = subprocess.run(["docker", "inspect", app["id"]], capture_output=True, text=True)
        if inspect.returncode == 0:
            value = json.loads(inspect.stdout)[0]
            assert value["Id"] == app["id"] and value["Config"]["Labels"]["suite.app"] == app["name"]
            assert "suite-local_default" in value["NetworkSettings"]["Networks"]
            docker("rm", "-f", app["id"])
            docker("volume", "rm", "suite-app-" + app["name"] + "-data")
        # Solo el id del grupo cuya creación registró esta ejecución, nunca por nombre a ciegas.
        if app.get("group"):
            code, raw = request(RAUTHY + "/groups", token=key)
            assert code == 200
            if any(g["id"] == app["group"]["id"] and g["name"] == app["group"]["name"] for g in json.loads(raw)):
                code, _ = request(RAUTHY + "/groups/" + app["group"]["id"], "DELETE", token=key)
                assert code in (200, 204, 404)
    REGISTRY.unlink()


def ready():
    for _ in range(120):
        try:
            code, _ = request(RAUTHY + "/oidc/certs")
            if code == 200 and request(PANEL + "/api/v1/app")[0] == 401:
                return
        except (OSError, urllib.error.URLError):
            pass
        time.sleep(2)
    raise AssertionError("Los servicios locales no están listos")


def main():
    if REGISTRY.exists():
        raise AssertionError("Hay una ejecución pendiente; limpia sus recursos antes de repetir")
    env = dict(line.split("=", 1) for line in (ROOT / "local" / ".env").read_text().splitlines() if "=" in line)
    ra_key = "API-Key panel$" + env["BOOTSTRAP_API_KEY_SECRET"]
    ready()
    from playwright.sync_api import sync_playwright
    resources = []
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch()
        context = browser.new_context(locale="en-US")
        page = context.new_page()
        page.goto(PANEL)
        page.locator('input[name="email"]').fill(env["BOOTSTRAP_ADMIN_EMAIL"])
        page.locator('input[name="email"]').press("Enter")
        page.locator('input[name="password"]').fill(env["BOOTSTRAP_ADMIN_PASSWORD_PLAIN"])
        page.locator('input[name="password"]').press("Enter")
        try:
            page.wait_for_url(PANEL + "/", timeout=45000)
        except Exception:
            # Diagnóstico sin valores de inputs, cookies ni URL con códigos OIDC.
            print("Login: textos visibles:", page.locator("main").inner_text()[:1000])
            raise AssertionError("No se completó el login del panel") from None
        csrf = page.locator('input[name="csrf"]').first.input_value()
        print("OK: login OIDC real del panel")
        page.wait_for_function("document.querySelector('.brand img')?.naturalWidth === 192")
        assert page.locator('link[rel="icon"]').get_attribute("href") == "/assets/favicon-32.png"
        for path, mime, signature in [
            ("/assets/lobobase-192.png", "image/png", b"\x89PNG"),
            ("/assets/favicon-32.png", "image/png", b"\x89PNG"),
            ("/favicon.ico", "image/x-icon", b"\x00\x00\x01\x00"),
        ]:
            with urllib.request.urlopen(PANEL + path) as response:
                assert response.status == 200 and response.headers.get_content_type() == mime
                assert response.read().startswith(signature)
        previews = ROOT / "local" / "api-previews"
        previews.mkdir(exist_ok=True)
        page.screenshot(path=str(previews / "panel-claro.png"), full_page=True)
        page.emulate_media(color_scheme="dark")
        page.screenshot(path=str(previews / "panel-oscuro.png"), full_page=True)
        page.set_viewport_size({"width": 375, "height": 812})
        page.screenshot(path=str(previews / "panel-movil.png"), full_page=True)
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        page.set_viewport_size({"width": 1280, "height": 720})
        print("OK: icono y favicons disponibles; cabecera visible en claro, oscuro y móvil")

        def form(path, fields, status=200):
            response = context.request.post(PANEL + path, form={"csrf": csrf, **fields})
            assert response.status == status, f"Formulario {path}: HTTP {response.status}"
            return response.text()

        def groups():
            code, raw = request(RAUTHY + "/groups", token=ra_key)
            assert code == 200
            return json.loads(raw)

        def create(name):
            page.goto(PANEL)
            create_form = page.locator('form[action="/apps"]')
            create_form.locator('[name="name"]').fill(name)
            with page.expect_navigation(wait_until="load") as navigation:
                create_form.locator('button').click()
            response = navigation.value
            assert response.status == 200
            assert page.locator("#operation-status").is_hidden()
            html = response.text()
            password = re.search(r"Contraseña.*?<code>([0-9a-f]+)</code>", html, re.S).group(1)
            ident = docker("inspect", "--format", "{{.Id}}", "suite-app-" + name)
            group = next(g for g in groups() if g["name"] == name + "-users")
            resources.append({"name": name, "id": ident, "group": group})
            REGISTRY.write_text(json.dumps(resources))
            code, raw = request(RAUTHY + "/groups/" + group["id"] + "/users", token=ra_key)
            assert code == 200 and json.loads(raw) == [], "El grupo nuevo debe estar vacío"
            code, raw = request(RAUTHY + "/clients/app-" + name, token=ra_key)
            assert code == 200 and json.loads(raw)["restrict_group_prefix"] == group["name"]
            assert group["name"] in html
            print("OK: app creada con su grupo vacío y exigido")
            return password

        def issue(name):
            html = form("/apps/" + name + "/key", {"action": "issue"})
            token = re.search(r"<pre>([0-9a-f]{64})</pre>", html).group(1)
            return token

        # Una colisión no adopta ni modifica grupos previos, ni crea el cliente.
        for suffix, extra in [("-users", ""), ("-users-editores", ""), ("-users", "-users-new")]:
            collision = "api-col-" + secrets.token_hex(5)
            code, raw = request(RAUTHY + "/groups", "POST", {"group": collision + suffix}, ra_key)
            assert code in (200, 201)
            own_group = json.loads(raw)
            try:
                form("/apps", {"name": collision + extra}, 502)
                assert any(g["id"] == own_group["id"] and g["name"] == own_group["name"] for g in groups())
                assert request(RAUTHY + "/clients/app-" + collision + extra, token=ra_key)[0] == 404
            finally:
                assert request(RAUTHY + "/groups/" + own_group["id"], "DELETE", token=ra_key)[0] in (200, 204)
        # Provoca un fallo posterior a crear grupo y cliente sin tocar un volumen ajeno.
        failed = "api-fail-" + secrets.token_hex(5)
        volume = "suite-app-" + failed + "-data"
        assert subprocess.run(["docker", "volume", "inspect", volume], capture_output=True).returncode != 0
        docker("volume", "create", volume)
        try:
            form("/apps", {"name": failed}, 502)
            assert not any(g["name"].startswith(failed + "-users") for g in groups())
            assert request(RAUTHY + "/clients/app-" + failed, token=ra_key)[0] == 404
            docker("volume", "inspect", volume)  # El rollback no debe borrar el volumen previo.
        finally:
            docker("volume", "rm", volume)
        print("OK: colisiones conservadas y grupo propio retirado tras un fallo del alta")

        names = ["api-test-" + secrets.token_hex(5) for _ in range(2)]
        passwords = [create(name) for name in names]
        keys = [issue(name) for name in names]
        for name in names:
            form("/apps/" + name + "/key", {"action": "revoke", "csrf": "incorrecto"}, 403)
        api("app", status=401)
        api("app", "f" * 64, status=401)
        a, b = [api("app", key) for key in keys]
        assert a["name"] == names[0] and b["name"] == names[1]
        assert a["group"] == names[0] + "-users" and b["group"] == names[1] + "-users"
        assert api("app?app=" + names[1], keys[0])["name"] == names[0]
        api("apps/" + names[1], keys[0], status=404)
        api("group", keys[0], "PUT", {"app": names[1], "group": "otro"}, 400)
        api("app", keys[0], "POST", {}, 405)

        def ra_client(name):
            code, raw = request(RAUTHY + "/clients/app-" + name, token=ra_key)
            assert code == 200
            return json.loads(raw)

        before_b = ra_client(names[1])
        before_a = ra_client(names[0])
        api("redirect-uris", keys[0], "PUT", {"redirect_uris": ["https://example.test/entrada", "http://localhost:3000/entrada"]})
        changed = ra_client(names[0])
        for field, value in before_a.items():
            if field not in ["redirect_uris", "allowed_origins"]:
                assert changed[field] == value, "Se alteró una opción ajena del cliente OIDC"
        assert set(changed["redirect_uris"]) == {a["url"] + "/", a["url"] + "/api/oauth2-redirect", "https://example.test/entrada", "http://localhost:3000/entrada"}
        assert "https://example.test" in changed["allowed_origins"]
        assert "http://localhost:3000" in changed["allowed_origins"]
        api("group", keys[0], "PUT", {"group": "proyecto-users"})
        assert ra_client(names[0])["restrict_group_prefix"] == "proyecto-users"
        assert ra_client(names[1]) == before_b
        api("group", keys[0], "PUT", {"group": None})
        for uri in ["http://example.test/", "https://*.example.test/", "https://example.test/%2a", "https://usuario@example.test/", "https://example.test/#x", "javascript:alert(1)"]:
            api("redirect-uris", keys[0], "PUT", {"redirect_uris": [uri]}, 400)
        api("group", keys[0], "PUT", {"group": ""}, 400)
        api("group", keys[0], "PUT", raw=b"{", status=400)
        api("schema", keys[0], "PUT", raw=b" " * (1024 * 1024 + 1), status=413)

        # Clave de plataforma: crea apps por API y MCP, y no sirve para administrar las existentes.
        api("apps", keys[0], status=401)
        api("apps", keys[0], "POST", {"name": "api-no"}, 401)
        form("/plataforma/key", {"action": "issue", "csrf": "incorrecto"}, 403)
        def platform_key():
            return re.search(r"<pre>([0-9a-f]{64})</pre>", form("/plataforma/key", {"action": "issue"})).group(1)
        old_platform, platform = platform_key(), platform_key()
        api("apps", old_platform, status=401)
        assert {n: True for n in names}.items() <= {x["name"]: x["running"] for x in api("apps", platform)}.items()
        for path in ["app", "schema"]:
            api(path, platform, status=401)
        api("group", platform, "PUT", {"group": None}, 401)
        api("apps", platform, "POST", {"name": "No Vale"}, 400)
        api("apps", platform, "POST", {"name": "api-no", "extra": 1}, 400)
        api("apps", platform, "POST", {"name": names[0]}, 409)
        made = ["api-test-" + secrets.token_hex(5) for _ in range(2)]
        api("apps", platform, "POST", {"name": made[0], "members": ["nadie@example.test"]}, 400)
        assert not any(g["name"].startswith(made[0]) for g in groups()), "Un miembro desconocido no debe crear nada"

        def register(name):
            ident = docker("inspect", "--format", "{{.Id}}", "suite-app-" + name)
            group = next(g for g in groups() if g["name"] == name + "-users")
            resources.append({"name": name, "id": ident, "group": group})
            REGISTRY.write_text(json.dumps(resources))
            code, raw = request(RAUTHY + "/groups/" + group["id"] + "/users", token=ra_key)
            assert code == 200
            return [u["email"] for u in json.loads(raw)]

        born = api("apps", platform, "POST", {"name": made[0], "members": [env["BOOTSTRAP_ADMIN_EMAIL"]]}, 201)
        assert register(made[0]) == [env["BOOTSTRAP_ADMIN_EMAIL"]] and born["warnings"] == []
        assert api("app", born["key"])["group"] == made[0] + "-users"
        with tempfile.TemporaryDirectory() as directory:
            settings = {**os.environ, "LOBOBASE_CONFIG_DIR": directory, "LOBOBASE_URL": PANEL, "LOBOBASE_PLATFORM_KEY": platform}
            def mcp(tool, **arguments):
                message = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": arguments}}
                run = subprocess.run([sys.executable, str(ROOT / "lobo_mcp.py")], input=json.dumps(message) + "\n", capture_output=True, text=True, env=settings)
                result = json.loads(run.stdout)["result"]
                assert not result["isError"], f"Falló la herramienta {tool}"
                return json.loads(result["content"][0]["text"])
            mcp("crear_app", nombre=made[1])
            assert register(made[1]) == []
            assert mcp("ver_app", app=made[1])["name"] == made[1]
            assert made[1] in [x["name"] for x in mcp("listar_apps")]
        form("/plataforma/key", {"action": "revoke"})
        api("apps", platform, status=401)
        api("app", born["key"])
        print("OK: clave de plataforma y MCP crean apps sin acceso a las existentes")

        c = {"id": "pbc_pruebas", "name": "pruebas", "type": "base", "fields": [{"id": "f_texto", "name": "texto", "type": "text"}], "indexes": [], **{r: "" for r in ["listRule", "viewRule", "createRule", "updateRule", "deleteRule"]}}
        other = copy.deepcopy(c)
        other["id"], other["name"] = "pbc_conservar", "conservar"
        result = api("schema", keys[0], "PUT", [c])
        api("schema", keys[0], "PUT", [other])
        assert len(result["warnings"]) == 5
        assert api("schema", keys[1]) == []
        pb_url = a["url"] + "/api"
        code, raw = request(pb_url + "/collections/_superusers/auth-with-password", "POST", {"identity": env["PB_ADMIN_EMAIL"], "password": passwords[0]})
        assert code == 200
        admin_token = json.loads(raw)["token"]
        code, raw = request(pb_url + "/collections/pruebas/records", "POST", {"texto": "dato conservado"}, admin_token)
        assert code == 200
        record = json.loads(raw)
        code, raw = request(pb_url + "/collections/conservar/records", "POST", {"texto": "otra colección"}, admin_token)
        assert code == 200
        other_record = json.loads(raw)

        def no_temporary():
            code, raw = request(pb_url + "/collections/_superusers/records", token=admin_token)
            assert code == 200
            users = json.loads(raw)["items"]
            assert len(users) == 1 and users[0]["email"] == env["PB_ADMIN_EMAIL"]
            print("OK: solo permanece el administrador original")

        no_temporary()
        exported = api("schema", keys[0])
        no_temporary()
        for _ in range(2):
            api("schema", keys[0], "PUT", exported)
            code, raw = request(pb_url + "/collections/pruebas/records/" + record["id"], token=admin_token)
            assert code == 200 and json.loads(raw)["texto"] == "dato conservado"
        again = api("schema", keys[0])
        def stable(values):
            return [{k: v for k, v in obj.items() if k not in ["created", "updated"]} for obj in values]
        assert stable(again) == stable(exported)
        # El rechazo ocurre antes de crear vistas que pudieran publicar datos internos.
        for query in ['SELECT id FROM "_SuPeRuSeRs"', 'SELECT id FROM `_collections`', 'SELECT name AS id FROM [SQLITE_SCHEMA]']:
            blocked = {"id": "pbc_bloqueada", "name": "vista_bloqueada", "type": "view", "viewQuery": query, "listRule": ""}
            api("schema", keys[0], "PUT", [blocked], 400)
            no_temporary()
        # Una vista define sus columnas mediante viewQuery y puede omitir fields.
        view = {"id": "pbc_vista", "name": "vista", "type": "view", "viewQuery": "SELECT id, texto FROM pruebas"}
        api("schema", keys[0], "PUT", [view])
        schema_with_view = api("schema", keys[0])
        code, raw = request(pb_url + "/collections/vista/records", token=admin_token)
        assert code == 200
        view_records = json.loads(raw)
        assert view_records["items"][0]["id"] == record["id"]
        assert view_records["items"][0]["texto"] == "dato conservado"
        api("schema", keys[0], "PUT", [view])
        assert api("schema", keys[0]) == schema_with_view
        code, raw = request(pb_url + "/collections/vista/records", token=admin_token)
        assert code == 200 and json.loads(raw) == view_records
        no_temporary()
        print("OK: vista sin fields aplicada dos veces; esquema y resultados conservados")
        # Fusionar un esquema parcial conserva campos y otras colecciones.
        partial = copy.deepcopy(c)
        partial["fields"] = []
        api("schema", keys[0], "PUT", [partial])
        code, raw = request(pb_url + "/collections/pruebas/records/" + record["id"], token=admin_token)
        assert json.loads(raw)["texto"] == "dato conservado"
        code, raw = request(pb_url + "/collections/conservar/records/" + other_record["id"], token=admin_token)
        assert code == 200 and json.loads(raw)["texto"] == "otra colección"

        cases = [{}, [], [c, c]]
        for field, value in [("name", "users"), ("name", "USERS"), ("id", "_pb_users_auth_"), ("name", "_privada"), ("id", "_privada"), ("id", None), ("id", "pbc_otroid"), ("system", True), ("type", "view"), ("fields", None), ("type", "invalido"), ("name", None), ("listRule", True)]:
            invalid = copy.deepcopy(c); invalid[field] = value; cases.append([invalid])
        for field, value in [("id", None), ("id", "otro_campo"), ("type", "number")]:
            invalid = copy.deepcopy(c); invalid["fields"][0][field] = value; cases.append([invalid])
        invalid = copy.deepcopy(c); invalid["fields"][0]["name"] = "renombrado"; invalid["fields"][0]["type"] = "number"; cases.append([invalid])
        invalid = copy.deepcopy(c); invalid["fields"] *= 2; cases.append([invalid])
        # Rechazo de PocketBase después de pasar nuestra validación; también debe limpiar.
        invalid = copy.deepcopy(c); invalid["indexes"] = ["no es sql"]; cases.append([invalid])
        for invalid in cases:
            api("schema", keys[0], "PUT", invalid, 400)
            no_temporary()
        assert api("schema", keys[1]) == []
        no_temporary()

        # Las pestañas de datos mantienen su sesión reutilizable hasta caducar o reiniciar.
        # Comprueba primero la limpieza de la API; el reinicio siguiente limpia también ese pool.
        from panel_loading import check_loading_controls
        check_loading_controls(page, PANEL, names[0], previews)
        from panel_appearance import check_appearance
        check_appearance(context, page, PANEL, RAUTHY, names[0], ra_client, previews)

        # Las claves sobreviven al reinicio; el fichero no contiene su valor en claro.
        contents = docker("compose", "-f", str(ROOT / "local/compose.yaml"), "exec", "-T", "panel", "cat", "/data/gestion.json")
        assert all(key not in contents and hashlib.sha256(key.encode()).hexdigest() in contents for key in keys)
        # Simula una interrupción tras crear un superusuario: el diario debe limpiarlo al arrancar.
        pending_email = "lobobase-" + secrets.token_hex(32) + "@gestion.invalid"
        docker("compose", "-f", str(ROOT / "local/compose.yaml"), "stop", "panel")
        docker("exec", resources[0]["id"], "/pb/pocketbase", "superuser", "upsert", pending_email, secrets.token_hex(32), "--dir=/pb/pb_data")
        state = json.loads(contents)
        state["pending"].append({"container_id": resources[0]["id"], "email": pending_email})
        # El contenedor está parado; se escribe el diario a través de su volumen, sin claves en claro.
        volume = "suite-local_panel-data"
        write = subprocess.run(["docker", "run", "--rm", "-i", "-v", volume + ":/data", "alpine:3.22", "sh", "-c", "cat > /data/gestion.json"], input=json.dumps(state), capture_output=True, text=True)
        assert write.returncode == 0
        docker("compose", "-f", str(ROOT / "local/compose.yaml"), "start", "panel")
        time.sleep(3)
        no_temporary()
        api("app", keys[0])
        # Nueva sesión web tras perder las sesiones en memoria al reiniciar.
        page.goto(PANEL)
        page.wait_for_url(PANEL + "/", timeout=45000)
        csrf = page.locator('input[name="csrf"]').first.input_value()
        rotated = issue(names[0])
        api("app", keys[0], status=401)
        api("app", rotated)
        form("/apps/" + names[0] + "/key", {"action": "revoke"})
        api("app", rotated, status=401)
        old = issue(names[0])
        form("/apps/" + names[0] + "/delete", {"confirm": names[0]})
        api("app", old, status=401)
        # Borrar una app no borra el grupo; retiramos solo el que creó esta prueba.
        previous_group = resources[0]["group"]
        assert any(g["id"] == previous_group["id"] for g in groups())
        assert request(RAUTHY + "/groups/" + previous_group["id"], "DELETE", token=ra_key)[0] in (200, 204)
        create(names[0])
        api("app", old, status=401)
        new = issue(names[0])
        api("app", new)
        api("app", keys[1])

        # El grupo de la segunda app sigue vacío: damos acceso explícito al usuario de prueba.
        code, raw = request(RAUTHY + "/users", token=ra_key)
        assert code == 200
        admin = next(u for u in json.loads(raw) if u["email"] == env["BOOTSTRAP_ADMIN_EMAIL"])
        code, raw = request(RAUTHY + "/users/" + admin["id"], token=ra_key)
        assert code == 200
        memberships = json.loads(raw).get("groups") or []
        code, _ = request(RAUTHY + "/users/" + admin["id"], "PATCH",
                          {"put": [{"key": "groups", "value": memberships + [names[1] + "-users"]}], "del": []}, ra_key)
        assert code in (200, 204)

        # Login real de una app contra PocketBase y Rauthy, después de los cambios.
        page.goto(b["url"])
        page.locator("#go").click()
        page.wait_for_url(b["url"] + "/**", timeout=45000)
        page.wait_for_function("document.querySelector('#out')?.textContent.includes('Sesión iniciada')", timeout=45000)
        print("OK: login OIDC real de una app")

        # Copia real: el manifiesto debe incluir panel-data. Solo hay recursos de prueba.
        docker("compose", "-f", str(ROOT / "local/compose.yaml"), "stop", "panel")
        backup = ROOT / "local" / "api-backups"
        result = subprocess.run([sys.executable, str(ROOT / "copias.py"), "--destino", str(backup), "crear"], capture_output=True)
        assert result.returncode == 0, "Falló la copia de prueba"
        manifests = list(backup.glob("*/manifiesto.json"))
        assert len(manifests) == 1
        manifest = json.loads(manifests[0].read_text())
        assert any(e["volume"] == "suite-local_panel-data" for e in manifest["volumes"])
        docker("compose", "-f", str(ROOT / "local/compose.yaml"), "start", "panel")
        print("OK: copia real incluye panel-data")
        # Limitador: al menos una petición debe recibir 429 sin detalles internos.
        codes = [request(PANEL + "/api/v1/app", token="Bearer " + "0" * 64)[0] for _ in range(65)]
        assert 429 in codes
        # Las claves desconocidas no consumen el presupuesto global de claves válidas.
        # Supera 600 intentos tras el límite propio de desconocidas y comprueba una clave real.
        for _ in range(600):
            assert request(PANEL + "/api/v1/app", token="Bearer " + "0" * 64)[0] == 429
        api("app", new)
        print("OK: límite de desconocidas devuelve 429 sin bloquear una clave válida")
        browser.close()
    print("OK: pruebas de integración completadas")


if __name__ == "__main__":
    if sys.argv[1:] == ["--cleanup"]:
        cleanup()
    else:
        main()
