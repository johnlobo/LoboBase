// Mejora progresiva: sin JavaScript, todas las apps y acciones siguen accesibles.
(() => {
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
