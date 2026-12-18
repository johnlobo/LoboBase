"""Comprobaciones de navegador con peticiones retenidas para observar el estado de espera."""
from urllib.parse import parse_qs
import re


def submit_loading(page, form, button, message, *, fields, screenshot=None, real=False):
    url = form.get_attribute("action")
    origin = page.url.split("/", 3)[:3]
    target = "/".join(origin) + url
    held = []
    original = page.content()
    csrf = form.locator('[name="csrf"]').input_value()
    # Los locators esperan las navegaciones; CDP permite observar el documento aún pendiente.
    cdp = page.context.new_cdp_session(page)

    def read(expression):
        return cdp.send("Runtime.evaluate", {"expression": expression, "returnByValue": True})["result"].get("value")

    def hold(route):
        if route.request.method == "POST":
            held.append(route)
        else:
            route.continue_()

    page.route(target, hold)
    try:
        form.evaluate("(form, button) => { window.loadingForm = form; window.loadingButton = button; form.requestSubmit(button); }", button.element_handle())
        page.wait_for_timeout(200)
        assert read("!document.querySelector('#operation-status').hidden")
        assert read("document.querySelector('.shell').inert")
        assert read("document.querySelector('#operation-label').textContent") == message
        assert read("loadingForm.getAttribute('aria-busy')") == "true"
        assert len(held) == 1
        print("OK: indicador visible antes de enviar al servidor", flush=True)
        data = parse_qs(held[0].request.post_data, keep_blank_values=True)
        for name, value in fields.items():
            assert data[name] == [value], "Se alteró el campo " + name
        assert csrf and data["csrf"] == [csrf]  # Se conserva el token CSRF nativo.
        # Un segundo envío programático también debe quedar bloqueado, incluso sin ratón.
        read("loadingForm.requestSubmit(loadingButton)")
        page.wait_for_timeout(100)
        assert len(held) == 1
        if screenshot:
            # Una captura del documento en navegación puede esperar a que llegue la respuesta.
            # Renderiza una copia sin scripts del DOM observado, sin retener otra navegación.
            markup = re.sub(r"<script>.*?</script>", "", read("document.documentElement.outerHTML"), flags=re.S)
            preview = page.context.new_page()
            try:
                preview.goto("/".join(origin))
                preview.set_content(markup)
                preview.screenshot(path=str(screenshot))
            finally:
                preview.close()
        with page.expect_navigation(wait_until="load") as navigation:
            if real:
                held[0].continue_()
            else:
                held[0].fulfill(status=400, content_type="text/html", body=original)
        assert page.locator("#operation-status").is_hidden()
        assert not page.locator(".shell").evaluate("node => node.inert")
        response = navigation.value
        print("OK: navegación completada y espera retirada", flush=True)
        assert response.status == (200 if real else 400)
        return response.text()
    finally:
        cdp.detach()
        page.unroute(target, hold)
        # Una aserción fallida no debe dejar una navegación detenida en el navegador.
        for route in held:
            try:
                route.abort()
            except Exception:
                pass


def check_loading_controls(page, panel, app, previews):
    page.goto(panel)
    form = page.locator('form[action="/apps"]')
    form.locator('[name="name"]').fill("1")
    form.evaluate("form => form.requestSubmit()")
    assert page.locator("#operation-status").is_hidden(), "Un formulario inválido no debe activar la espera"
    page.locator('a[href="#crear"]').click()
    assert page.locator("#operation-status").is_hidden(), "Un ancla local no debe activar la espera"

    # Un validador de formulario puede cancelar el envío antes del listener global.
    form.locator('[name="name"]').fill("loader-test")
    form.evaluate("form => form.addEventListener('submit', event => event.preventDefault(), { once: true })")
    form.evaluate("form => form.requestSubmit()")
    assert page.locator("#operation-status").is_hidden()

    # Dos botones con el mismo name: el servidor debe recibir exactamente la acción elegida.
    for action, message in [("issue", "Generando clave…"), ("revoke", "Revocando clave…")]:
        page.goto(panel + "/apps/" + app)
        form = page.locator('form[action$="/key"]')
        submit_loading(page, form, form.locator('[value="' + action + '"]'), message,
                       fields={"action": action}, screenshot=previews / ("espera-" + action + ".png"))

    # Navegar a una sección también muestra espera, sin hacer escrituras.
    page.goto(panel)
    target = panel + "/apps/" + app
    held = []
    page.route(target, lambda route: held.append(route))
    cdp = page.context.new_cdp_session(page)
    try:
        page.locator('a.app-name[href="/apps/' + app + '"]').evaluate("link => link.click()")
        page.wait_for_timeout(200)
        observed = cdp.send("Runtime.evaluate", {"expression": "[document.querySelector('#operation-status').hidden, document.querySelector('#operation-label').textContent]", "returnByValue": True})
        assert observed["result"]["value"] == [False, "Cargando…"]
        assert len(held) == 1
        with page.expect_navigation(wait_until="load"):
            held[0].continue_()
        assert page.locator("#operation-status").is_hidden()
        # Volver a la página que estaba esperando debe recuperar la interacción.
        page.go_back(wait_until="load")
        assert page.locator("#operation-status").is_hidden()
        assert not page.locator(".shell").evaluate("node => node.inert")
    finally:
        cdp.detach()
        page.unroute(target)
    print("OK: espera en formularios y navegación; acciones y CSRF conservados; sin duplicados")
