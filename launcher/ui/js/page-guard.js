// Before the page's own modules, as a plain script: an error that keeps the page from drawing
// (a script this web view cannot run, a module that does not load) goes into launcher.log
// instead of leaving an empty window nobody can explain (#2713).

(() => {
  const invoke = window.__TAURI__?.core?.invoke;
  if (!invoke) return;
  let left = 20;
  const report = (what) => {
    if (left-- <= 0) return;
    invoke('page_error', { what: String(what) }).catch(() => {});
  };
  addEventListener(
    'error',
    (e) => {
      // (a script or style that did not load: its error does not bubble, so it is caught here)
      const src = e.target?.src || e.target?.href;
      if (src) report(`could not load ${src}`);
      else report(`${e.message} (${e.filename}:${e.lineno}:${e.colno})`);
    },
    true,
  );
  addEventListener('unhandledrejection', (e) => report(e.reason?.stack || e.reason?.message || e.reason));
})();
