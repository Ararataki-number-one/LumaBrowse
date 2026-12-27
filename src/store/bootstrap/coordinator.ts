// A burst during a read only replaces its trailing task. Stale reads cannot commit.
export function coordinator<T>() {
  let generation = 0;
  let active: Promise<T> | undefined;
  let latest: (valid: () => boolean) => Promise<T>;
  return (read: typeof latest) => {
    generation++;
    latest = read;
    if (!active)
      active = Promise.resolve().then(async () => {
        try {
          for (;;) {
            const ticket = generation;
            const value = await latest(() => ticket === generation);
            if (ticket === generation) return value;
          }
        } finally {
          active = undefined;
        }
      });
    return active;
  };
}

export function singleFlight<T>(read: () => Promise<T>) {
  let task: Promise<T> | undefined;
  const run = () => {
    if (task) return task;
    const current = read().finally(() => {
      if (task === current) task = undefined;
    });
    task = current;
    return current;
  };
  return Object.assign(run, {
    invalidate: () => {
      task = undefined;
    },
  });
}
