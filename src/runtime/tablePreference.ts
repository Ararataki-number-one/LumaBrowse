export type TableLoader = (perPage: number) => Promise<void>;

// Predict only the table mode. The persisted Rust preference always wins.
const key = 'luma.virtual';
export function rememberTable(perPage: number) {
  try {
    localStorage.setItem(key, perPage === 0 ? '1' : '0');
  } catch {
    /* storage is optional */
  }
}
export function warmTable(loadInitialTable: TableLoader) {
  let mode = 20;
  try {
    if (localStorage.getItem(key) === '1') mode = 0;
  } catch {
    /* default pagination */
  }
  performance.mark('table-request');
  const ready = loadInitialTable(mode);
  void ready.catch(() => {}); // retry on demand if the speculative import failed
  return { mode, ready };
}
