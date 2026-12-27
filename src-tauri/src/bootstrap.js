// Start the one UI bootstrap before parsing the module graph. Never embed
// application state in an HTML response, URL or initialization script.
if (
  window === top &&
  location.origin === 'http://tauri.localhost' &&
  (location.pathname === '/' || location.pathname === '/index.html') &&
  window.__TAURI_INTERNALS__?.invoke
) {
  performance.mark('boot-send');
  window.__lumaBoot = window.__TAURI_INTERNALS__
    .invoke('get_bootstrap_state', { compact: true })
    .then((data) => {
      performance.mark('boot-reply');
      return data;
    });
  window.__lumaBoot.catch(() => {});
}
