// UI-only clocks. Resume from wall time instead of replaying missed ticks.
export function visibleInterval(update: () => void, ms: number) {
  let timer: number | undefined;
  function schedule() {
    window.clearInterval(timer);
    if (!document.hidden) timer = window.setInterval(update, ms);
  }
  function changed() {
    schedule();
    if (!document.hidden) update();
  }
  schedule();
  document.addEventListener('visibilitychange', changed);
  return () => {
    window.clearInterval(timer);
    document.removeEventListener('visibilitychange', changed);
  };
}
