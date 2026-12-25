import { create } from 'zustand';

export interface BatchTaskState {
  id: string;
  title: string;
  total: number;
  done: number;
  ok: number;
  failed: number;
  status: 'running' | 'done' | 'cancelled';
  cancellable: boolean;
  hidden: boolean;
  detail?: string;
}

interface BatchTaskStore {
  task: BatchTaskState | null;
  hoverPaused: boolean;
  bulkBarCount: number;
  cancelHandler: (() => void) | null;
  startTask: (params: {
    id: string;
    title: string;
    total: number;
    cancellable?: boolean;
    detail?: string;
    onCancel?: () => void;
  }) => void;
  updateTask: (
    id: string,
    patch: Partial<Pick<BatchTaskState, 'done' | 'ok' | 'failed' | 'detail' | 'total' | 'title'>>
  ) => void;
  finishTask: (
    id: string,
    summary?: { ok?: number; failed?: number; detail?: string; cancelled?: boolean }
  ) => void;
  cancelActiveTask: () => void;
  pauseAutoClear: () => void;
  resumeAutoClear: () => void;
  setBulkBarCount: (count: number) => void;
  hideTask: () => void;
  clearTask: () => void;
}

let autoClearTimer: number | null = null;

function clearPendingTimer() {
  if (autoClearTimer !== null) {
    window.clearTimeout(autoClearTimer);
    autoClearTimer = null;
  }
}

function scheduleAutoClear(taskId: string) {
  clearPendingTimer();
  if (useBatchTaskStore.getState().hoverPaused) return;
  autoClearTimer = window.setTimeout(() => {
    autoClearTimer = null;
    useBatchTaskStore.setState((s) =>
      s.task && s.task.id === taskId && s.task.status !== 'running' && !s.hoverPaused
        ? { task: null, cancelHandler: null, hoverPaused: false }
        : s
    );
  }, 4200);
}

export const useBatchTaskStore = create<BatchTaskStore>((set, get) => ({
  task: null,
  hoverPaused: false,
  bulkBarCount: 0,
  cancelHandler: null,

  startTask: ({ id, title, total, cancellable = false, detail, onCancel }) => {
    clearPendingTimer();
    set({
      task: {
        id,
        title,
        total: Math.max(1, total),
        done: 0,
        ok: 0,
        failed: 0,
        status: 'running',
        cancellable,
        hidden: false,
        detail,
      },
      hoverPaused: false,
      cancelHandler: onCancel ?? null,
    });
  },

  updateTask: (id, patch) =>
    set((state) => {
      if (!state.task || state.task.id !== id) return state;
      return {
        task: {
          ...state.task,
          ...patch,
        },
      };
    }),

  finishTask: (id, summary) => {
    const cur = get().task;
    if (!cur || cur.id !== id) return;
    set({
      task: {
        ...cur,
        done: summary?.cancelled ? cur.done : cur.total,
        ok: summary?.ok ?? cur.ok,
        failed: summary?.failed ?? cur.failed,
        detail: summary?.detail ?? cur.detail,
        status: summary?.cancelled ? 'cancelled' : 'done',
      },
      cancelHandler: null,
    });
    scheduleAutoClear(id);
  },

  cancelActiveTask: () => {
    const { task, cancelHandler } = get();
    if (!task || task.status !== 'running') return;
    cancelHandler?.();
    set({
      task: {
        ...task,
        status: 'cancelled',
        detail: '已请求中止剩余任务',
      },
      cancelHandler: null,
    });
    scheduleAutoClear(task.id);
  },

  pauseAutoClear: () => {
    clearPendingTimer();
    set({ hoverPaused: true });
  },

  resumeAutoClear: () => {
    set({ hoverPaused: false });
    const cur = get().task;
    if (cur && cur.status !== 'running') {
      scheduleAutoClear(cur.id);
    }
  },

  setBulkBarCount: (count) => set({ bulkBarCount: count }),

  hideTask: () =>
    set((state) => (state.task ? { task: { ...state.task, hidden: true } } : state)),

  clearTask: () => {
    clearPendingTimer();
    set({ task: null, cancelHandler: null, hoverPaused: false });
  },
}));
