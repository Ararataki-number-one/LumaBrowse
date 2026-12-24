export type ShortcutActionId =
  | 'commandPalette'
  | 'newProfile'
  | 'toggleTheme'
  | 'focusSearch'
  | 'arrangeGrid'
  | 'shortcutsHelp';

export interface ShortcutMeta {
  id: ShortcutActionId;
  label: string;
  desc: string;
  defaultCombo: string;
}

export const SHORTCUT_DEFINITIONS: ShortcutMeta[] = [
  {
    id: 'commandPalette',
    label: '打开全局命令面板',
    desc: '快速搜索窗口、页面、代理并执行常用操作',
    defaultCombo: 'Ctrl+K',
  },
  {
    id: 'newProfile',
    label: '创建新浏览器窗口',
    desc: '进入创建窗口与 46 项底层指纹配置页',
    defaultCombo: 'Ctrl+N',
  },
  {
    id: 'toggleTheme',
    label: '切换浅色 / 深色主题',
    desc: '同步切换工作台与 Windows 11 DWM 原生深浅边框',
    defaultCombo: 'Ctrl+Shift+D',
  },
  {
    id: 'focusSearch',
    label: '聚焦窗口实时搜索',
    desc: '在浏览器窗口列表页立即定位至搜索输入框',
    defaultCombo: '/',
  },
  {
    id: 'arrangeGrid',
    label: '一键网格排布运行窗口',
    desc: '将所有运行中的独立隔离浏览器窗口自动平铺对齐',
    defaultCombo: 'Ctrl+Shift+G',
  },
  {
    id: 'shortcutsHelp',
    label: '打开键盘快捷键速查卡',
    desc: '随时查看全部全局快捷键与表格键盘流操控说明',
    defaultCombo: 'Shift+?',
  },
];

export const DEFAULT_SHORTCUTS: Record<ShortcutActionId, string> = {
  commandPalette: 'Ctrl+K',
  newProfile: 'Ctrl+N',
  toggleTheme: 'Ctrl+Shift+D',
  focusSearch: '/',
  arrangeGrid: 'Ctrl+Shift+G',
  shortcutsHelp: 'Shift+?',
};

export function resolveShortcuts(
  raw?: Record<string, string>
): Record<ShortcutActionId, string> {
  const out: Record<ShortcutActionId, string> = { ...DEFAULT_SHORTCUTS };
  if (!raw) return out;
  for (const def of SHORTCUT_DEFINITIONS) {
    const val = raw[def.id] || (def.id === 'newProfile' ? raw.quickCreate : undefined);
    if (typeof val === 'string' && val.trim()) {
      out[def.id] = normalizeComboString(val);
    }
  }
  return out;
}

export function normalizeComboString(raw: string): string {
  const trimmed = raw.trim();
  if (trimmed === '/' || trimmed === '?') return trimmed;
  const parts = trimmed
    .split('+')
    .map((p) => p.trim())
    .filter(Boolean);
  if (parts.length === 0) return '';
  let hasCtrl = false;
  let hasAlt = false;
  let hasShift = false;
  let mainKey = '';
  for (const p of parts) {
    const low = p.toLowerCase();
    if (low === 'ctrl' || low === 'control' || low === 'cmd' || low === 'meta') {
      hasCtrl = true;
    } else if (low === 'alt' || low === 'option') {
      hasAlt = true;
    } else if (low === 'shift') {
      hasShift = true;
    } else {
      mainKey = p.length === 1 ? p.toUpperCase() : p;
    }
  }
  const mods: string[] = [];
  if (hasCtrl) mods.push('Ctrl');
  if (hasAlt) mods.push('Alt');
  if (hasShift) mods.push('Shift');
  if (mainKey) mods.push(mainKey);
  return mods.join('+');
}

const MODIFIER_KEYS = new Set(['Control', 'Shift', 'Alt', 'Meta', 'OS']);

function normalizeKeyFromEvent(e: KeyboardEvent): string {
  const k = e.key;
  if (k === ' ') return 'Space';
  if (k === '?' || (e.code === 'Slash' && e.shiftKey)) return '?';
  if (k === '/' || (e.code === 'Slash' && !e.shiftKey)) return '/';
  if (k.length === 1) return k.toUpperCase();
  if (k.startsWith('Arrow')) return k;
  if (/^F([1-9]|1[0-2])$/i.test(k)) return k.toUpperCase();
  return k;
}

export function isEditableElement(target: EventTarget | null): boolean {
  if (!target || !(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
  if (target.isContentEditable) return true;
  if (target.closest('[contenteditable="true"]')) return true;
  return false;
}

/**
 * Converts a KeyboardEvent during shortcut recording into a validated combo string.
 * Rejects bare single printable keys (a-z, 0-9, Space, etc.) to prevent accidental typing triggers.
 */
export function recordShortcutFromEvent(
  e: KeyboardEvent
): { combo: string | null; ignore?: boolean; error?: string } {
  if (MODIFIER_KEYS.has(e.key)) {
    return { combo: null, ignore: true };
  }
  if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
    return { combo: null, ignore: true };
  }
  const hasCtrl = e.ctrlKey || e.metaKey;
  const hasAlt = e.altKey;
  const hasShift = e.shiftKey;
  const key = normalizeKeyFromEvent(e);

  // Explicit allowlist for ergonomic single/shift-symbol triggers
  if (!hasCtrl && !hasAlt && !hasShift && key === '/') {
    return { combo: '/' };
  }
  if (!hasCtrl && !hasAlt && hasShift && key === '?') {
    return { combo: 'Shift+?' };
  }
  if (!hasCtrl && !hasAlt && !hasShift && /^F([1-9]|1[0-2])$/.test(key)) {
    return { combo: key };
  }

  // Disallow bare single keys or Shift+single-letter (would hijack typing!)
  if (!hasCtrl && !hasAlt) {
    return {
      combo: null,
      error: '请使用 Ctrl / Alt 组合键（或功能键 F1-F12、/、Shift+?），避免单键误触输入',
    };
  }

  const parts: string[] = [];
  if (hasCtrl) parts.push('Ctrl');
  if (hasAlt) parts.push('Alt');
  if (hasShift) parts.push('Shift');
  parts.push(key);
  return { combo: parts.join('+') };
}

export function matchesShortcut(e: KeyboardEvent, combo: string): boolean {
  const norm = normalizeComboString(combo);
  if (!norm) return false;

  const hasCtrl = e.ctrlKey || e.metaKey;
  const hasAlt = e.altKey;
  const hasShift = e.shiftKey;
  const key = normalizeKeyFromEvent(e);

  if (norm === '/') {
    return !hasCtrl && !hasAlt && !hasShift && key === '/';
  }
  if (norm === 'Shift+?' || norm === '?') {
    return !hasCtrl && !hasAlt && (e.key === '?' || (hasShift && e.code === 'Slash'));
  }

  const parts = norm.split('+');
  const wantCtrl = parts.includes('Ctrl');
  const wantAlt = parts.includes('Alt');
  const wantShift = parts.includes('Shift');
  const wantKey = parts[parts.length - 1];

  return (
    hasCtrl === wantCtrl &&
    hasAlt === wantAlt &&
    hasShift === wantShift &&
    key.toLowerCase() === wantKey.toLowerCase()
  );
}
