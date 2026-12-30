// Clearing the timer alone cannot invalidate an IPC request already in progress.
export function delayedPreview<T>(
  delay: number,
  read: () => Promise<T>,
  accept: (result: T) => void,
  fail: (error: unknown) => void,
) {
  let live = true;
  const timer = window.setTimeout(async () => {
    try {
      const result = await read();
      if (live) accept(result);
    } catch (error) {
      if (live) fail(error);
    }
  }, delay);
  return () => {
    live = false;
    window.clearTimeout(timer);
  };
}
