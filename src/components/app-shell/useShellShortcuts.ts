import { useEffect, useMemo } from 'react';
import { api } from '../../api/client';
import { useAppStore } from '../../store/useAppStore';
import { isEditableElement, matchesShortcut, resolveShortcuts } from '../../utils/shortcuts';
import { toast } from '../ui';

export function useShellShortcuts() {
  const prefsShortcuts = useAppStore((s) => s.bootstrap?.prefs.shortcuts);
  const shortcuts = useMemo(() => resolveShortcuts(prefsShortcuts), [prefsShortcuts]);

  useEffect(() => {
    let focusTimer: number | undefined;
    const onKeyDown = (e: KeyboardEvent) => {
      if (document.body.dataset.lumaRecordingShortcut === '1') return;
      const editable = isEditableElement(e.target);
      const {
        page, resolvedDark, openQuickCreate, setCommandPaletteOpen,
        setPage, setShortcutsHelpOpen, setThemeMode,
      } = useAppStore.getState();

      if (matchesShortcut(e, shortcuts.commandPalette)) {
        e.preventDefault();
        setCommandPaletteOpen(true);
        return;
      }
      if (matchesShortcut(e, shortcuts.toggleTheme)) {
        e.preventDefault();
        void setThemeMode(resolvedDark ? 'light' : 'dark');
        return;
      }
      if (editable) return;
      if (document.querySelector('.luma-solid-dialog') !== null) return;

      if (matchesShortcut(e, shortcuts.newProfile)) {
        e.preventDefault();
        openQuickCreate();
      } else if (matchesShortcut(e, shortcuts.focusSearch)) {
        e.preventDefault();
        if (page !== 'windows') setPage('windows');
        window.clearTimeout(focusTimer);
        focusTimer = window.setTimeout(() => {
          const el = document.querySelector<HTMLInputElement>('[data-testid="windows-search-input"]');
          if (el) {
            el.focus();
            el.select();
          }
        }, 40);
      } else if (matchesShortcut(e, shortcuts.arrangeGrid)) {
        e.preventDefault();
        void api
          .arrangeWindows('grid')
          .then((moved) => {
            if (moved > 0) {
              toast.success(`已按网格排布 ${moved} 个运行中的独立窗口`);
            } else {
              toast.info('当前暂无运行中的浏览器窗口');
            }
          })
          .catch((err) => toast.error(String(err)));
      } else if (matchesShortcut(e, shortcuts.shortcutsHelp)) {
        e.preventDefault();
        setShortcutsHelpOpen(true);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.clearTimeout(focusTimer);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [shortcuts]);

  return shortcuts;
}
