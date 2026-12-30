import type { MouseEvent, RefObject } from 'react';
import { Smartphone, X } from 'lucide-react';
import type { RunningTabItem } from '../../api/types';
import { cn } from '../../lib/cn';
import { Badge, Tooltip } from '../ui';
import type { CommandSection } from './model';

interface ResultsProps {
  listRef: RefObject<HTMLDivElement | null>;
  groupedSections: CommandSection[];
  activeIdx: number;
  setActiveIdx: (index: number) => void;
  tabsLoading: boolean;
  filteredLiveTabsCount: number;
  liveTabCount: number;
  handleCloseLiveTab: (tab: RunningTabItem, e: MouseEvent) => Promise<void>;
}

export function CommandResults({
  listRef, groupedSections, activeIdx, setActiveIdx,
  tabsLoading, filteredLiveTabsCount, liveTabCount, handleCloseLiveTab,
}: ResultsProps) {
  return (
    <div className="relative overflow-hidden">
      <div ref={listRef} className="max-h-[416px] overflow-y-auto p-2 pb-5 flex flex-col gap-2">
        {groupedSections.length === 0 ? (
          <div className="py-10 text-center text-[12.5px] text-ink-muted">
            没有匹配的打开标签、窗口或命令
          </div>
        ) : (
          groupedSections.map((section) => {
            const isLiveTabsGroup = section.group === '运行中跨窗标签页';
            const isRemoteTabsGroup = section.group === '手机实时标签（电脑互通）';
            return (
              <div key={section.group} className="flex flex-col gap-0.5">
                <div
                  data-testid={
                    isLiveTabsGroup
                      ? 'cmd-live-tabs-header'
                      : isRemoteTabsGroup
                        ? 'cmd-remote-tabs-header'
                        : `cmd-group-${section.group}`
                  }
                  className="flex items-center justify-between gap-2 px-2.5 pt-1 pb-0.5 text-[10.5px] font-semibold tracking-wider text-ink-muted select-none"
                >
                  <span
                    data-testid={
                      isLiveTabsGroup || isRemoteTabsGroup ? `cmd-group-${section.group}` : undefined
                    }
                    className="inline-flex items-center gap-1.5"
                  >
                    {(isLiveTabsGroup || isRemoteTabsGroup) && (
                      <span className="h-1.5 w-1.5 rounded-full bg-success" />
                    )}
                    <span>
                      {section.group}
                      {isLiveTabsGroup
                        ? `（${tabsLoading ? '同步中...' : `${filteredLiveTabsCount}/${liveTabCount}`}）`
                        : isRemoteTabsGroup
                          ? `（${section.entries.length}）`
                          : ''}
                    </span>
                  </span>
                  {isLiveTabsGroup && (
                    <span className="font-normal tracking-normal text-[10.5px] text-ink-muted">
                      Enter 秒切标签 · 点击 × 关闭
                    </span>
                  )}
                  {isRemoteTabsGroup && (
                    <span className="font-normal tracking-normal text-[10.5px] text-ink-muted">
                      Enter 在桌面对应环境打开
                    </span>
                  )}
                </div>
                {section.entries.map(({ item, flatIdx }) => {
                  const isActive = flatIdx === activeIdx;
                  const lt = item.liveTab;
                  const rt = item.remoteTab;
                  return (
                    <div
                      key={item.id}
                      role="button"
                      tabIndex={0}
                      data-cmd-idx={flatIdx}
                      data-testid={
                        lt
                          ? `cmd-live-tab-${lt.targetId}`
                          : rt
                            ? `cmd-remote-tab-${item.remoteTabIndex ?? flatIdx}`
                            : undefined
                      }
                      data-remote-sync-uuid={rt ? rt.syncUuid : undefined}
                      onClick={() => void item.run()}
                      onKeyDown={(e) => {
                        if (e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) {
                          e.preventDefault();
                          void item.run();
                        }
                      }}
                      onMouseEnter={() => setActiveIdx(flatIdx)}
                      className={cn(
                        'flex items-center justify-between gap-3 rounded-[9px] px-2.5 py-2 cursor-pointer transition-colors outline-none',
                        isActive ? 'bg-accent-soft/85 text-ink' : 'hover:bg-hover/70 text-ink'
                      )}
                    >
                      <div className="flex items-center gap-2.5 min-w-0 flex-1">
                        <span
                          className={cn(
                            'inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] border',
                            isActive
                              ? 'bg-canvas border-accent/35 text-accent'
                              : 'bg-subtle border-hairline text-ink-secondary'
                          )}
                        >
                          {item.icon}
                        </span>
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-[13px] font-medium text-ink leading-snug">
                            {item.title}
                          </div>
                          <div className="truncate text-[11.5px] text-ink-muted leading-snug mt-0.5">
                            {item.subtitle}
                          </div>
                        </div>
                      </div>
                      <div className="flex items-center gap-1.5 shrink-0">
                        {item.shortcut && (
                          <kbd className="rounded-[5px] bg-subtle border border-hairline px-1.5 py-0.5 font-mono text-[10.5px] font-medium text-ink-secondary">
                            {item.shortcut}
                          </kbd>
                        )}
                        {item.badge && (
                          <Badge variant={item.badgeVariant ?? 'default'} className="tabular-nums">
                            {rt && <Smartphone className="h-3 w-3 shrink-0" />}
                            <span>{item.badge}</span>
                          </Badge>
                        )}
                        {lt && (
                          <Tooltip content="关闭该标签页">
                            <button
                              type="button"
                              data-testid={`cmd-close-tab-${lt.targetId}`}
                              aria-label="关闭标签页"
                              onClick={(e) => void handleCloseLiveTab(lt, e)}
                              className="inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-ink-muted hover:bg-danger-soft hover:text-danger cursor-pointer"
                            >
                              <X className="h-3 w-3" />
                            </button>
                          </Tooltip>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            );
          })
        )}
      </div>
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-x-0 bottom-0 h-6 bg-gradient-to-t from-[var(--luma-bg-modal-solid)] via-[var(--luma-bg-modal-solid)]/65 to-transparent"
      />
    </div>
  );
}
