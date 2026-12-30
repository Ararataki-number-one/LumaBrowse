import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Loader2, Search } from 'lucide-react';
import { useAppStore } from '../store/useAppStore';
import { useWorkbenchCanvasStore } from '../store/useWorkbenchCanvasStore';
import { CommandResults } from './command-palette/CommandResults';
import { appendLibrary } from './command-palette/library';
import { type QuickCommand, selectCommands } from './command-palette/model';
import { appendQuickActions } from './command-palette/quickActions';
import { appendTabs, usePaletteTabs } from './command-palette/tabs';
import { appendWorkbench } from './command-palette/workbench';
import { Dialog } from './ui';

export const CommandPalette: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const commandPaletteOpen = useAppStore((s) => s.commandPaletteOpen);
  const resolvedDark = useAppStore((s) => s.resolvedDark);
  const setCommandPaletteOpen = useAppStore((s) => s.setCommandPaletteOpen);
  const boards = useWorkbenchCanvasStore((s) => s.layout.boards);

  const [query, setQuery] = useState('');
  const [activeIdx, setActiveIdx] = useState(0);
  const listRef = useRef<HTMLDivElement | null>(null);
  const runningCount = bootstrap?.running.length ?? 0;
  const {
    inputRef, liveTabs, tabsLoading, remoteTabs, remoteTabsLoading, handleCloseLiveTab,
  } = usePaletteTabs(commandPaletteOpen, bootstrap?.running);

  const close = useCallback(() => {
    setCommandPaletteOpen(false);
    setQuery('');
    setActiveIdx(0);
  }, [setCommandPaletteOpen]);

  const commands = useMemo<QuickCommand[]>(() => {
    const items: QuickCommand[] = [];
    appendTabs(items, close, bootstrap, liveTabs, remoteTabs);
    appendWorkbench(items, close, bootstrap, boards);
    appendQuickActions(items, close, resolvedDark, runningCount);
    appendLibrary(items, close, bootstrap);
    return items;
  }, [bootstrap, close, liveTabs, remoteTabs, boards, resolvedDark, runningCount]);

  const { filtered, groupedSections, filteredLiveTabsCount } = useMemo(
    () => selectCommands(commands, query),
    [commands, query]
  );

  useEffect(() => {
    setActiveIdx(0);
  }, [query, commandPaletteOpen]);

  useEffect(() => {
    if (!commandPaletteOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setActiveIdx((i) => (filtered.length ? (i + 1) % filtered.length : 0));
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setActiveIdx((i) => (filtered.length ? (i - 1 + filtered.length) % filtered.length : 0));
      } else if (e.key === 'Enter') {
        if (e.target instanceof Element && e.target.closest('[data-cmd-idx],button')) return;
        const target = filtered[activeIdx] || filtered[0];
        if (target) {
          e.preventDefault();
          void target.run();
        }
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [activeIdx, commandPaletteOpen, filtered]);

  useEffect(() => {
    const container = listRef.current;
    if (!container) return;
    const activeEl = container.querySelector<HTMLElement>(`[data-cmd-idx="${activeIdx}"]`);
    activeEl?.scrollIntoView({ block: 'nearest' });
  }, [activeIdx]);

  return (
    <Dialog
      open={commandPaletteOpen}
      onOpenChange={(open) => {
        if (!open) close();
      }}
      width={630}
      alignTop
      hideHeader
      data-testid="command-palette-dialog"
      bodyClassName="p-0 flex flex-col overflow-hidden"
    >
      {/* Frameless Raycast Search Input Header (zero native blue focus outline) */}
      <div className="flex items-center gap-2.5 px-4 py-3 border-b border-hairline shrink-0">
        <Search className="h-4 w-4 text-ink-muted shrink-0" />
        <input
          ref={inputRef}
          type="text"
          data-no-focus-ring="1"
          data-testid="cmd-palette-input"
          placeholder="搜索工作台、视频下载、网盘下载、运行中网页标签、窗口或命令..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          className="flex-1 min-w-0 bg-transparent text-[14px] text-ink placeholder:text-ink-muted outline-none border-0 shadow-none"
        />
        {(tabsLoading || remoteTabsLoading) && (
          <Loader2 className="h-3.5 w-3.5 animate-spin text-accent shrink-0" />
        )}
        <button
          type="button"
          onClick={close}
          aria-label="关闭命令面板"
          className="rounded-[6px] bg-subtle border border-hairline px-1.5 py-0.5 font-mono text-[10.5px] text-ink-muted hover:text-ink cursor-pointer shrink-0"
        >
          ESC
        </button>
      </div>

      <CommandResults
        listRef={listRef}
        groupedSections={groupedSections}
        activeIdx={activeIdx}
        setActiveIdx={setActiveIdx}
        tabsLoading={tabsLoading}
        filteredLiveTabsCount={filteredLiveTabsCount}
        liveTabCount={liveTabs.length}
        handleCloseLiveTab={handleCloseLiveTab}
      />

      {/* Footer Hints */}
      <div className="flex items-center justify-between gap-3 px-4 py-2 border-t border-hairline bg-subtle/60 text-[11px] text-ink-muted shrink-0">
        <div className="flex items-center gap-3">
          <span>
            <kbd className="rounded bg-canvas border border-hairline px-1 font-mono text-[10px]">↑↓</kbd> 选择
          </span>
          <span>
            <kbd className="rounded bg-canvas border border-hairline px-1 font-mono text-[10px]">Enter</kbd> 执行
          </span>
        </div>
        <span className="tabular-nums">共 {filtered.length} 项匹配</span>
      </div>
    </Dialog>
  );
};
