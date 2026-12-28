"""Pruebas de la pestaña Apariencia contra el panel y el Rauthy locales."""
import re
import struct
import urllib.error
import urllib.parse
import urllib.request
import zlib


def png(width, height, rgb=(72, 85, 223)):
    """PNG liso, para no depender de ficheros ni de bibliotecas de imagen."""
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = (b"\0" + bytes(rgb) * width) * height
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def status_of(url):
    try:
        with urllib.request.urlopen(url, timeout=20) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code


def check_appearance(context, page, panel, rauthy, name, client, previews):
    """`client(nombre)` devuelve el cliente OIDC tal como está en Rauthy."""
    url = f"{panel}/apps/{name}/apariencia"
    page.goto(url)
    csrf = page.locator('input[name="csrf"]').first.input_value()

    def post(fields, status=200, **changes):
        response = context.request.post(url, multipart={"csrf": csrf, **fields}, **changes)
        text = response.text()
        assert response.status == status, f"Apariencia {fields.get('action')}: HTTP {response.status}, esperado {status}"
        return text

    def file(body, mime="image/png", filename="imagen.png"):
        return {"name": filename, "mimeType": mime, "buffer": body}

    # Identidad: solo cambian el nombre y la dirección del cliente.
    before = client(name)
    page.locator("#name").fill("Mi App (pruebas)")
    page.locator("#uri").fill("https://app.example.test/")
    with page.expect_navigation(wait_until="load"):
        page.locator('form:has(#name) button').click()
    assert page.url.endswith("?ok=look-identity") and page.locator(".notice.ok").count() == 1
    after = client(name)
    assert after["name"] == "Mi App (pruebas)" and after["client_uri"] == "https://app.example.test/"
    ignored = {"name", "client_uri"}
    assert {k: v for k, v in after.items() if k not in ignored} == {k: v for k, v in before.items() if k not in ignored}
    post({"action": "identity", "name": "<b>x</b>", "uri": ""}, 400)
    post({"action": "identity", "name": "Correcto", "uri": "javascript:alert(1)"}, 400)
    assert client(name) == after

    # Imágenes: decide el contenido, no el tipo declarado.
    logo, favicon = f"{rauthy}/clients/app-{name}/logo", f"{rauthy}/clients/app-{name}/favicon"
    assert status_of(logo) == 404 and status_of(favicon) == 404
    page.locator("#logo").set_input_files(files=[file(png(336, 100))])
    with page.expect_navigation(wait_until="load"):
        page.locator('form:has(#logo) button').click()
    assert page.url.endswith("?ok=look-image")
    post({"action": "favicon", "file": file(png(64, 64))})
    assert status_of(logo) == 200 and status_of(favicon) == 200
    post({"action": "logo", "file": file(b"GIF89a", "image/png")}, 400)
    assert "84 p" in post({"action": "logo", "file": file(png(20, 20))}, 400)
    post({"action": "logo", "file": file(b"\x89PNG\r\n\x1a\n" + b"0" * (2 * 1024 * 1024))}, 413)
    assert status_of(logo) == 200, "Un archivo rechazado no debe quitar el logo anterior"
    svg = b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><script>alert(1)</script><rect width="9" height="9" fill="#4855df"/></svg>'
    post({"action": "logo", "file": file(svg, "image/svg+xml", "logo.svg")})
    served = context.request.get(url + "/logo")
    assert served.status == 200 and "sandbox" in served.headers["content-security-policy"]
    assert b"<script" not in served.body()

    # Colores: la vista previa no guarda; el botón sí.
    def css_version():
        with urllib.request.urlopen(f"{rauthy}/theme/app-{name}/{css_version.n}", timeout=20) as response:
            css_version.n += 1
            return response.read().decode()
    css_version.n = 1
    default = css_version()
    page.goto(url)
    box = page.locator('[data-preview="light"]')
    old = box.get_attribute("style")
    with page.expect_response(lambda r: "/apariencia/tema?" in r.url):
        page.locator("#primary").evaluate("(e) => { e.value = '#0f766e'; e.dispatchEvent(new Event('input', {bubbles: true})); }")
    page.wait_for_function("old => document.querySelector('[data-preview=light]').getAttribute('style') !== old", arg=old)
    assert css_version() == default
    page.screenshot(path=str(previews / "apariencia.png"), full_page=True)
    with page.expect_navigation(wait_until="load"):
        page.locator('form[data-theme-url] button').click()
    assert page.url.endswith("?ok=look-colors") and css_version() != default
    assert re.fullmatch("#[0-9a-f]{6}", page.locator("#primary").input_value())
    post({"action": "colors", "primary": "#0f766e", "light": "#101010", "dark": "#0b1220"}, 400)

    # El login real de la app muestra la nueva identidad (navegador sin sesión).
    after = client(name)
    query = urllib.parse.urlencode({
        "client_id": "app-" + name, "redirect_uri": after["redirect_uris"][0], "response_type": "code",
        "scope": "openid", "state": "prueba", "code_challenge": "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM", "code_challenge_method": "S256",
    })
    for scheme in ["light", "dark"]:
        guest = page.context.browser.new_context(color_scheme=scheme, locale="es-ES")
        login = guest.new_page()
        login.goto(f"{rauthy}/oidc/authorize?{query}")
        login.locator('input[name="email"]').wait_for()
        assert login.title() == "Login: Mi App (pruebas)"
        assert login.locator("h2", has_text="Mi App (pruebas)").count() == 1
        login.wait_for_function("document.querySelector('.logo img')?.naturalWidth > 0")
        login.screenshot(path=str(previews / f"apariencia-login-{scheme}.png"))
        guest.close()

    page.set_viewport_size({"width": 375, "height": 812})
    page.goto(url)
    page.screenshot(path=str(previews / "apariencia-movil.png"), full_page=True)
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    page.set_viewport_size({"width": 1280, "height": 720})

    # Volver al punto de partida, y sin csrf, sesión ni origen válidos no cambia nada.
    post({"action": "colors-reset"})
    post({"action": "logo-delete"})
    post({"action": "favicon-delete"})
    assert css_version() == default and status_of(logo) == 404 and status_of(favicon) == 404
    post({"action": "identity", "name": "Otro", "uri": "", "csrf": "incorrecto"}, 403)
    post({"action": "identity", "name": "Otro", "uri": ""}, 403, headers={"Origin": "https://otro.example.test"})
    post({"action": "identity", "name": name, "uri": ""})
    assert client(name)["name"] == name and not client(name).get("client_uri")
    for path in ["/logo", "/tema?primary=%23000000&light=%23ffffff&dark=%23000000"]:
        assert status_of(url + path) == 401
    page.goto(f"{panel}/apps/{name}/actividad")
    assert "Cambiar el logo del login" in page.content()
    print("OK: apariencia del login por app")
