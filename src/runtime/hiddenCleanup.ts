// Iconifying a native window can precede visibilitychange. Treat both signals
// as one hidden interval, even when an attached debugger keeps the DOM visible.
export function watchHiddenCleanup(prune: () => void) {
  let nativeHidden = false;
  let deadline = 0;
  let timer: number | undefined;
  const flush = () => {
    timer = undefined;
    prune();
  };
  function update() {
    if (nativeHidden || document.hidden) {
      if (deadline) return;
      deadline = Date.now() + 15000;
      timer = window.setTimeout(flush, 15000);
    } else if (deadline) {
      window.clearTimeout(timer);
      // WebView2 may suspend before the timer can run.
      if (timer !== undefined && Date.now() >= deadline) flush();
      deadline = 0;
    }
  }
  document.addEventListener('visibilitychange', update);
  update();
  return {
    background(hidden: boolean) {
      nativeHidden = hidden;
      update();
    },
    dispose() {
      window.clearTimeout(timer);
      document.removeEventListener('visibilitychange', update);
    },
  };
}
