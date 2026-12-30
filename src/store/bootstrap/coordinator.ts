// A burst during a read only replaces its trailing task. Stale reads cannot commit.
export function coordinator<T>() {
  let generation = 0;
  let active: Promise<T> | undefined;
  type Task = (valid: () => boolean) => Promise<T>;
  let latest: Task | undefined;
  return (read: Task) => {
    generation++;
    latest = read;
    if (!active)
      active = Promise.resolve().then(async () => {
        try {
          for (;;) {
            const ticket = generation;
            const value = await (latest ?? read)(() => ticket === generation);
            if (ticket === generation) return value;
          }
        } finally {
          latest = undefined;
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

// Unlike reads, writes must all reach native storage in user intent order.
export function serialWrites() {
  let tail = Promise.resolve();
  return <T>(save: () => Promise<T>) => {
    const next = tail.then(save);
    tail = next.then(() => {}, () => {});
    return next;
  };
}
