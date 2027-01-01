// Mejora progresiva: sin JavaScript, todas las apps y acciones siguen accesibles.
(() => {
  const progress = document.querySelector('#operation-status');
  const shell = document.querySelector('.shell');
  let pending = null;

  function startLoading(message, form = null) {
    if (!progress || pending) return;
    pending = { form, controls: [...document.querySelectorAll('button, input[type="submit"]')].map(control => [control, control.getAttribute('aria-disabled')]) };
    // inert y aria-disabled bloquean la interacción sin excluir campos del POST.
    // No se deshabilita el submitter: su name/value debe llegar al servidor.
    pending.controls.forEach(([control]) => control.setAttribute('aria-disabled', 'true'));
    if (form) form.setAttribute('aria-busy', 'true');
    if (shell) shell.inert = true;
    document.querySelector('#operation-label').textContent = message;
    progress.hidden = false;
    progress.focus({ preventScroll: true });
  }

  function resetLoading() {
    if (pending) {
      pending.form?.removeAttribute('aria-busy');
      pending.controls.forEach(([control, value]) => {
        if (value === null) control.removeAttribute('aria-disabled');
        else control.setAttribute('aria-disabled', value);
      });
    }
    pending = null;
    if (shell) shell.inert = false;
    if (progress) progress.hidden = true;
  }
  // Al volver desde el historial, el navegador puede restaurar el documento mientras esperaba.
  window.addEventListener('pageshow', resetLoading);

  function operationLabel(form, submitter) {
    // Un control name=action oculta form.action; lee los atributos, no las propiedades.
    const path = new URL(submitter?.getAttribute('formaction') || form.getAttribute('action') || location.href, location.href).pathname;
    const action = submitter?.name === 'action' ? submitter.value : new FormData(form).get('action');
    const method = submitter?.getAttribute('formmethod') || form.getAttribute('method') || 'get';
    if (method.toLowerCase() === 'get') return 'Cargando resultados…';
    if (path === '/apps') return 'Creando aplicación…';
    if (path === '/plataforma/key') return action === 'revoke' ? 'Revocando clave de plataforma…' : 'Generando clave de plataforma…';
    if (path === '/logout') return 'Cerrando sesión…';
    if (path.endsWith('/delete')) return 'Borrando aplicación…';
    if (path.endsWith('/key')) return action === 'revoke' ? 'Revocando clave…' : 'Generando clave…';
    if (path.endsWith('/colecciones')) return action === 'apply' ? 'Aplicando esquema…' : 'Preparando plan de cambios…';
    if (path.endsWith('/acceso')) return ({
      'create-group': 'Creando grupo…', group: 'Guardando grupo exigido…',
      redirects: 'Guardando retornos…', add: 'Añadiendo acceso…', remove: 'Quitando acceso…',
    })[action] || 'Guardando acceso…';
    if (path.endsWith('/apariencia')) return ({
      identity: 'Guardando identidad…', colors: 'Guardando colores…', 'colors-reset': 'Restaurando colores…',
      logo: 'Subiendo logo…', favicon: 'Subiendo favicon…',
      'logo-delete': 'Quitando logo…', 'favicon-delete': 'Quitando favicon…',
    })[action] || 'Guardando apariencia…';
    if (path.endsWith('/usuarios')) return ({
      create: 'Creando usuario…', invite: 'Enviando invitación…',
      enable: 'Reactivando usuario…', disable: 'Desactivando usuario…',
    })[action] || 'Actualizando usuarios…';
    if (path.includes('/registros/')) return path.endsWith('/borrar') ? 'Borrando registro…' : 'Guardando registro…';
    return 'Procesando…';
  }

  document.addEventListener('submit', event => {
    const form = event.target;
    if (event.defaultPrevented || !(form instanceof HTMLFormElement)) return;
    const target = event.submitter?.getAttribute('formtarget') || form.getAttribute('target');
    if (target && target !== '_self') return;
    if (pending) { event.preventDefault(); return; }
    startLoading(operationLabel(form, event.submitter), form);
  });
  document.addEventListener('click', event => {
    const link = event.target.closest('a[href]');
    if (!link || event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey
        || link.hasAttribute('download') || link.hasAttribute('data-loading-ignore') || link.target && link.target !== '_self') return;
    const url = new URL(link.href, location.href);
    if (url.origin !== location.origin || url.pathname === location.pathname && url.search === location.search && url.hash) return;
    if (pending) { event.preventDefault(); return; }
    startLoading('Cargando…');
  });

  // Vista previa del login: el servidor calcula el tema, con las mismas reglas que al guardar.
  const themeForm = document.querySelector('[data-theme-url]');
  if (themeForm) {
    const note = document.querySelector('#theme-status');
    const initial = note.textContent;
    let timer, request = 0;
    themeForm.addEventListener('input', () => {
      clearTimeout(timer);
      timer = setTimeout(async () => {
        const current = ++request;
        const query = new URLSearchParams(['primary', 'light', 'dark'].map(id => [id, themeForm.elements[id].value]));
        try {
          const response = await fetch(`${themeForm.dataset.themeUrl}?${query}`);
          const theme = await response.json();
          if (current !== request) return;
          note.textContent = response.ok ? 'Colores sin guardar.' : theme.error;
          if (!response.ok) return;
          document.querySelectorAll('[data-preview]').forEach(box => {
            const radius = box.style.getPropertyValue('--radius');
            box.style.cssText = theme[box.dataset.preview];
            box.style.setProperty('--radius', radius);
          });
        } catch {
          if (current === request) note.textContent = initial;
        }
      }, 120);
    });
  }

  const tbody = document.querySelector('#app-rows');
  if (tbody) {
    const rows = [...tbody.rows];
    const search = document.querySelector('#search');
    const status = document.querySelector('#status');
    let page = 0, ascending = true;
    const size = 15;
    function render() {
      const query = search.value.trim().toLowerCase();
      const matches = rows.filter(row => row.dataset.app.includes(query) && (status.value === 'all' || row.dataset.state === status.value));
      matches.sort((a, b) => ascending ? a.dataset.app.localeCompare(b.dataset.app) : b.dataset.app.localeCompare(a.dataset.app));
      page = Math.min(page, Math.max(0, Math.ceil(matches.length / size) - 1));
      rows.forEach(row => row.hidden = true);
      matches.forEach((row, i) => { tbody.append(row); row.hidden = i < page * size || i >= (page + 1) * size; });
      document.querySelector('#empty').hidden = matches.length > 0;
      document.querySelector('#count').textContent = `${matches.length ? page * size + 1 : 0}–${Math.min((page + 1) * size, matches.length)} de ${matches.length} apps`;
      document.querySelector('#prev').disabled = page === 0;
      document.querySelector('#next').disabled = (page + 1) * size >= matches.length;
    }
    search.addEventListener('input', () => { page = 0; render(); });
    status.addEventListener('change', () => { page = 0; render(); });
    document.querySelector('#sort').addEventListener('click', event => { ascending = !ascending; page = 0; event.currentTarget.textContent = ascending ? 'Nombre A–Z' : 'Nombre Z–A'; render(); });
    document.querySelector('#prev').addEventListener('click', () => { page--; render(); });
    document.querySelector('#next').addEventListener('click', () => { page++; render(); });
    document.querySelector('#list-controls').hidden = false;
    document.querySelector('#pagination').hidden = false;
    render();
  }
  if (navigator.clipboard && window.isSecureContext) {
    document.querySelectorAll('[data-copy]').forEach(button => {
      button.hidden = false;
      button.addEventListener('click', async () => {
        try {
          await navigator.clipboard.writeText(document.getElementById(button.dataset.copy).textContent);
          document.querySelector('#copy-status').textContent = 'Copiado al portapapeles';
          button.textContent = 'Copiado';
        } catch {
          document.querySelector('#copy-status').textContent = 'No se pudo copiar. Selecciona el texto y cópialo manualmente.';
        }
      });
    });
  }
})();
