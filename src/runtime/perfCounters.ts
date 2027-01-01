interface LumaPerfCounters {
  pagedRows?: Record<number, number>;
  sortRuns?: number;
  totpBatches?: number;
  tableRenders: number;
  rowCellRenders: Record<number, number>;
  trafficCellRenders: Record<number, number>;
  bootstrapFetchCalls: number;
  optimisticRollbacks: number;
}

declare global {
  interface Window {
    __LUMA_PERF__?: LumaPerfCounters;
  }
}

function freshCounters(): LumaPerfCounters {
  return {
    tableRenders: 0,
    rowCellRenders: {},
    trafficCellRenders: {},
    bootstrapFetchCalls: 0,
    optimisticRollbacks: 0,
  };
}

export function getPerfCounters(): LumaPerfCounters {
  return typeof window === 'undefined' ? freshCounters() : (window.__LUMA_PERF__ ??= freshCounters());
}
