import { coordinator } from './bootstrap/coordinator';
import { create } from 'zustand';
import { api } from '../api/client';
import {
  buildPresetWidgets,
  createDefaultCanvasLayout,
  parseCanvasLayout,
  type CanvasBoard,
  type CanvasTemplateId,
  type CanvasWallpaper,
  type CanvasWidgetItem,
  type WidgetSize,
  type WidgetTone,
  type WorkbenchCanvasLayout,
} from '../types/workbenchCanvas';

const CANVAS_LOCAL_STORAGE_KEY = 'luma_workbench_canvas_v1';

function loadLocalCanvas(): WorkbenchCanvasLayout {
  if (typeof window === 'undefined') return createDefaultCanvasLayout();
  try {
    const raw = localStorage.getItem(CANVAS_LOCAL_STORAGE_KEY);
    if (raw) {
      const parsed = parseCanvasLayout(JSON.parse(raw));
      if (parsed) return parsed;
    }
  } catch {
    // ignore
  }
  return createDefaultCanvasLayout();
}

let persistTimer: number | null = null;
const write = coordinator<void>();
let writing = false;

function saveCanvas(layout: WorkbenchCanvasLayout) {
  writing = true;
  void write(async (valid) => {
    try {
      await api.saveWorkbenchCanvasLayout(layout);
    } catch {
      // Keep the local draft. A later edit retries the complete layout.
    } finally {
      if (valid()) writing = false;
    }
  });
}

function applyLayout(layout: WorkbenchCanvasLayout) {
  useWorkbenchCanvasStore.setState({ layout });
  persistCanvas(layout);
}

function persistCanvas(layout: WorkbenchCanvasLayout) {
  if (typeof window !== 'undefined') {
    try {
      localStorage.setItem(CANVAS_LOCAL_STORAGE_KEY, JSON.stringify(layout));
    } catch {
      // ignore
    }
    if (persistTimer !== null) window.clearTimeout(persistTimer);
    persistTimer = window.setTimeout(() => {
      persistTimer = null;
      saveCanvas(layout);
    }, 260);
  }
}

function uid(prefix: string): string {
  return `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
}

export interface WorkbenchCanvasStoreState {
  layout: WorkbenchCanvasLayout;
  hydratedFromBackend: boolean;
  editMode: boolean;
  libraryDrawerOpen: boolean;

  hydrateFromBackend: (raw: unknown, force?: boolean) => void;
  setEditMode: (editing: boolean) => void;
  setLibraryDrawerOpen: (open: boolean) => void;

  setActiveBoard: (boardId: string) => void;
  createBoard: (name: string, template?: CanvasTemplateId) => CanvasBoard;
  renameBoard: (boardId: string, name: string) => void;
  deleteBoard: (boardId: string) => void;
  setBoardWallpaper: (boardId: string, wallpaper: CanvasWallpaper) => void;
  applyTemplateToActiveBoard: (template: CanvasTemplateId) => void;

  addWidget: (widget: Omit<CanvasWidgetItem, 'id'> & { id?: string }) => CanvasWidgetItem;
  updateWidget: (widgetId: string, patch: Partial<CanvasWidgetItem>) => void;
  setWidgetSize: (widgetId: string, size: WidgetSize) => void;
  setWidgetTone: (widgetId: string, tone: WidgetTone) => void;
  removeWidget: (widgetId: string) => void;
  reorderWidgets: (sourceId: string, targetId: string) => void;
  moveWidgetByOffset: (widgetId: string, delta: -1 | 1) => void;
}

export const useWorkbenchCanvasStore = create<WorkbenchCanvasStoreState>((set, get) => ({
  layout: loadLocalCanvas(),
  hydratedFromBackend: false,
  editMode: false,
  libraryDrawerOpen: false,

  hydrateFromBackend: (raw, force = false) => {
    const alreadyHydrated = get().hydratedFromBackend;
    if ((alreadyHydrated && !force) || writing || persistTimer !== null) return;
    const parsed = parseCanvasLayout(raw);
    if (parsed) {
      let nextLayout = parsed;
      // If workbench sync ran on backend before desktop ever persisted its default balanced board,
      // merge the synced sticky-note / web-tool widgets into the default desktop board so built-in
      // flagship widgets are never lost!
      const parsedMain = parsed.boards.find((b) => b.id === 'board-main') ?? parsed.boards[0];
      const hasOnlySyncedWidgets =
        !alreadyHydrated &&
        parsed.boards.length === 1 &&
        parsedMain &&
        parsedMain.widgets.length > 0 &&
        parsedMain.widgets.every((w) => w.type === 'sticky-note' || w.type === 'web-tool');

      if (hasOnlySyncedWidgets) {
        const current = get().layout;
        const targetBoardId = current.activeBoardId || 'board-main';
        nextLayout = {
          ...current,
          boards: current.boards.map((board) => {
            if (board.id !== targetBoardId) return board;
            const merged = [...board.widgets];
            for (const sw of parsedMain.widgets) {
              const idx = merged.findIndex((w) => w.id === sw.id);
              if (idx >= 0) merged[idx] = { ...merged[idx], ...sw };
              else merged.push(sw);
            }
            return { ...board, widgets: merged };
          }),
        };
        persistCanvas(nextLayout);
      }

      set({ layout: nextLayout, hydratedFromBackend: true });
      try {
        localStorage.setItem(CANVAS_LOCAL_STORAGE_KEY, JSON.stringify(nextLayout));
      } catch {
        // ignore
      }
    } else {
      set({ hydratedFromBackend: true });
      // Seed backend with current default layout once so future phone workbench.sync merges cleanly
      if (!force) {
        saveCanvas(get().layout);
      }
    }
  },

  setEditMode: (editMode) => set({ editMode }),
  setLibraryDrawerOpen: (libraryDrawerOpen) => set({ libraryDrawerOpen }),

  setActiveBoard: (boardId) => {
    const cur = get().layout;
    if (!cur.boards.some((b) => b.id === boardId)) return;
    const next: WorkbenchCanvasLayout = { ...cur, activeBoardId: boardId };
    applyLayout(next);
  },

  createBoard: (name, template) => {
    const clean = name.trim().slice(0, 24) || '新工作台画布';
    const board: CanvasBoard = {
      id: uid('board'),
      name: clean,
      wallpaper: 'dots',
      widgets: template ? buildPresetWidgets(template) : [
        {
          id: uid('w-note'),
          type: 'sticky-note',
          title: `${clean} · 备忘`,
          size: 'M',
          tone: 'amber',
          noteContent: '点击上方「+ 添加小组件」自由组合视频下载、网盘下载、自定义工具与本地插件。',
        },
        {
          id: uid('w-clock'),
          type: 'clock-actions',
          title: '时钟与快捷指令',
          size: 'S',
          tone: 'neutral',
        },
      ],
    };
    const cur = get().layout;
    const next: WorkbenchCanvasLayout = {
      ...cur,
      activeBoardId: board.id,
      boards: [...cur.boards, board],
    };
    applyLayout(next);
    return board;
  },

  renameBoard: (boardId, name) => {
    const clean = name.trim().slice(0, 24);
    if (!clean) return;
    const cur = get().layout;
    const next: WorkbenchCanvasLayout = {
      ...cur,
      boards: cur.boards.map((b) => (b.id === boardId ? { ...b, name: clean } : b)),
    };
    applyLayout(next);
  },

  deleteBoard: (boardId) => {
    const cur = get().layout;
    if (cur.boards.length <= 1) return;
    const remaining = cur.boards.filter((b) => b.id !== boardId);
    const next: WorkbenchCanvasLayout = {
      ...cur,
      activeBoardId: cur.activeBoardId === boardId ? remaining[0].id : cur.activeBoardId,
      boards: remaining,
    };
    applyLayout(next);
  },

  setBoardWallpaper: (boardId, wallpaper) => {
    const cur = get().layout;
    const next: WorkbenchCanvasLayout = {
      ...cur,
      boards: cur.boards.map((b) => (b.id === boardId ? { ...b, wallpaper } : b)),
    };
    applyLayout(next);
  },

  applyTemplateToActiveBoard: (template) => {
    const cur = get().layout;
    const next: WorkbenchCanvasLayout = {
      ...cur,
      boards: cur.boards.map((b) =>
        b.id === cur.activeBoardId ? { ...b, widgets: buildPresetWidgets(template) } : b
      ),
    };
    applyLayout(next);
  },

  addWidget: (widgetInput) => {
    const item: CanvasWidgetItem = {
      ...widgetInput,
      id: widgetInput.id || uid('w'),
    };
    const cur = get().layout;
    const next: WorkbenchCanvasLayout = {
      ...cur,
      boards: cur.boards.map((b) =>
        b.id === cur.activeBoardId ? { ...b, widgets: [...b.widgets, item] } : b
      ),
    };
    applyLayout(next);
    return item;
  },

  updateWidget: (widgetId, patch) => {
    const cur = get().layout;
    const next: WorkbenchCanvasLayout = {
      ...cur,
      boards: cur.boards.map((b) =>
        b.id === cur.activeBoardId
          ? {
              ...b,
              widgets: b.widgets.map((w) => (w.id === widgetId ? { ...w, ...patch } : w)),
            }
          : b
      ),
    };
    applyLayout(next);
  },

  setWidgetSize: (widgetId, size) => {
    get().updateWidget(widgetId, { size });
  },

  setWidgetTone: (widgetId, tone) => {
    get().updateWidget(widgetId, { tone });
  },

  removeWidget: (widgetId) => {
    const cur = get().layout;
    const next: WorkbenchCanvasLayout = {
      ...cur,
      boards: cur.boards.map((b) =>
        b.id === cur.activeBoardId
          ? { ...b, widgets: b.widgets.filter((w) => w.id !== widgetId) }
          : b
      ),
    };
    applyLayout(next);
  },

  reorderWidgets: (sourceId, targetId) => {
    if (sourceId === targetId) return;
    const cur = get().layout;
    const next: WorkbenchCanvasLayout = {
      ...cur,
      boards: cur.boards.map((b) => {
        if (b.id !== cur.activeBoardId) return b;
        const fromIdx = b.widgets.findIndex((w) => w.id === sourceId);
        const toIdx = b.widgets.findIndex((w) => w.id === targetId);
        if (fromIdx < 0 || toIdx < 0) return b;
        const arr = [...b.widgets];
        const [moved] = arr.splice(fromIdx, 1);
        arr.splice(toIdx, 0, moved);
        return { ...b, widgets: arr };
      }),
    };
    applyLayout(next);
  },

  moveWidgetByOffset: (widgetId, delta) => {
    const cur = get().layout;
    const next: WorkbenchCanvasLayout = {
      ...cur,
      boards: cur.boards.map((b) => {
        if (b.id !== cur.activeBoardId) return b;
        const idx = b.widgets.findIndex((w) => w.id === widgetId);
        const target = idx + delta;
        if (idx < 0 || target < 0 || target >= b.widgets.length) return b;
        const arr = [...b.widgets];
        const [moved] = arr.splice(idx, 1);
        arr.splice(target, 0, moved);
        return { ...b, widgets: arr };
      }),
    };
    applyLayout(next);
  },
}));
