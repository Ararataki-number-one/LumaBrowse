type Stop = () => void;

// Tauri registration and unregistration may both finish after React cleanup.
// Stop forwarding immediately and release this registration independently of
// other listeners, even if another subscription rejects or never settles.
export function observe<T>(
  register: (callback: (payload: T) => void) => Promise<Stop>,
  receive: (payload: T) => void
): Stop {
  let live = true;
  const ready = register((payload) => {
    if (live) receive(payload);
  }).catch(() => {
    if (live) console.warn('事件订阅失败');
  });
  return () => {
    if (!live) return;
    live = false;
    void ready.then((stop) => stop?.()).catch(() => {});
  };
}

// A ticket only owns the result of its own request and mounted instance.
export function requestScope() {
  let revision = 0;
  let mounted = false;
  return {
    mount() {
      mounted = true;
      return () => {
        mounted = false;
        revision++;
      };
    },
    begin() {
      const ticket = ++revision;
      return () => mounted && ticket === revision;
    },
    invalidate() {
      revision++;
    },
    active: () => mounted,
  };
}
