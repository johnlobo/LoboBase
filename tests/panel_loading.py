"""Pruebas del estado de espera en páginas reales del panel local."""


def submit_loading(page, form, button, message, *, fields, screenshot):
    original = page.content()
    target = page.url
    csrf = form.locator('[name="csrf"]').input_value()
    # Observa el envío después del listener de la aplicación y antes de navegar.
    # FormData utiliza el mismo formulario y submitter que el envío nativo.
    form.evaluate("""(form, button) => {
        window.loadingForm = form;
        window.loadingButton = button;
        window.loadingRequests = [];
        document.addEventListener('submit', event => {
            if (event.target !== form || event.defaultPrevented) return;
            loadingRequests.push([...new FormData(form, event.submitter).entries()]);
            event.preventDefault();
        });
        form.requestSubmit(button);
    }""", button.element_handle())
    page.wait_for_selector("#operation-status:not([hidden])")
    actual_message = page.locator("#operation-label").inner_text()
    assert actual_message == message, f"Esperado {message}; recibido {actual_message}"
    assert form.get_attribute("aria-busy") == "true"
    assert page.locator(".shell").evaluate("node => node.inert")
    sent = page.evaluate("loadingRequests")
    assert len(sent) == 1
    for name, value in {"csrf": csrf, **fields}.items():
        assert [v for k, v in sent[0] if k == name] == [value], "Se alteró el campo " + name
    # Un segundo envío programático también queda bloqueado, incluso sin ratón.
    page.evaluate("loadingForm.requestSubmit(loadingButton)")
    assert len(page.evaluate("loadingRequests")) == 1
    page.screenshot(path=str(screenshot))
    if screenshot.name == "espera-crear.png":
        page.emulate_media(reduced_motion="reduce")
        assert page.locator(".operation-spinner").evaluate("node => getComputedStyle(node).animationName") == "none"
        page.set_viewport_size({"width": 375, "height": 812})
        page.screenshot(path=str(screenshot.with_name("espera-crear-movil.png")))
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        page.set_viewport_size({"width": 1280, "height": 720})
        page.emulate_media(reduced_motion="no-preference")
    # Una nueva respuesta HTTP de error debe recuperar la interacción.
    page.route(target, lambda route: route.fulfill(status=400, content_type="text/html", body=original), times=1)
    response = page.goto(target)
    assert response.status == 400
    assert page.locator("#operation-status").is_hidden()
    assert not page.locator(".shell").evaluate("node => node.inert")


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
    page.goto(panel)
    form = page.locator('form[action="/apps"]')
    form.locator('[name="name"]').fill("loader-test")
    submit_loading(page, form, form.locator('button'), 'Creando aplicación…',
                   fields={"name": "loader-test"}, screenshot=previews / "espera-crear.png")

    # Dos botones con el mismo name: se conserva exactamente la acción elegida.
    for action, message in [("issue", "Generando clave…"), ("revoke", "Revocando clave…")]:
        page.goto(panel + "/apps/" + app)
        form = page.locator('form[action$="/key"]')
        submit_loading(page, form, form.locator('[value="' + action + '"]'), message,
                       fields={"action": action}, screenshot=previews / ("espera-" + action + ".png"))

    # Los formularios con action oculto tampoco deben ocultar la ruta del formulario.
    page.goto(panel + "/apps/" + app + "/colecciones")
    form = page.locator('form:has(input[name="action"][value="plan"])')
    submit_loading(page, form, form.locator('button'), 'Preparando plan de cambios…',
                   fields={"action": "plan"}, screenshot=previews / "espera-plan.png")

    page.goto(panel)
    target = panel + "/apps/" + app
    page.evaluate("""target => {
        window.loadingNavigations = 0;
        document.addEventListener('click', event => {
            if (!event.defaultPrevented && event.target.closest('a')?.href === target) {
                loadingNavigations++;
                event.preventDefault();
            }
        });
    }""", target)
    link = page.locator('a.app-name[href="/apps/' + app + '"]')
    link.evaluate("link => link.click()")
    assert page.locator("#operation-label").inner_text() == "Cargando…"
    assert page.locator("#operation-status").is_visible()
    link.evaluate("link => link.click()")
    assert page.evaluate("loadingNavigations") == 1
    page.goto(target)
    assert page.locator("#operation-status").is_hidden()
    # Al volver al documento que estaba esperando se recupera la interacción.
    page.go_back(wait_until="load")
    assert page.locator("#operation-status").is_hidden()
    assert not page.locator(".shell").evaluate("node => node.inert")
    print("OK: espera en formularios y navegación; acciones y CSRF conservados; sin duplicados")
