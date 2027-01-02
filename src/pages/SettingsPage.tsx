import { useCallback, useEffect, useRef, useState, type FC } from 'react';
import { Separator } from '../components/ui';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';
import { ActivityLogCard } from './settings/ActivityLogCard';
import { AppearanceCard } from './settings/AppearanceCard';
import { DefaultEngineCard } from './settings/DefaultEngineCard';
import { PerformanceCard } from './settings/PerformanceCard';
import { ShortcutsCard } from './settings/ShortcutsCard';
import { StartupCard } from './settings/StartupCard';
import { UpdateCard } from './settings/UpdateCard';

type SettingsSectionId =
  | 'update'
  | 'performance'
  | 'appearance'
  | 'startup'
  | 'engine'
  | 'shortcuts'
  | 'logs';

const NAV_ITEMS: Array<{
  id: SettingsSectionId;
  label: string;
  group: 'core' | 'system';
}> = [
  { id: 'update', label: '软件更新', group: 'core' },
  { id: 'performance', label: '性能与内存', group: 'core' },
  { id: 'appearance', label: '外观与主题', group: 'core' },
  { id: 'startup', label: '启动与护栏', group: 'system' },
  { id: 'engine', label: '默认内核', group: 'system' },
  { id: 'shortcuts', label: '全局快捷键', group: 'system' },
  { id: 'logs', label: '系统日志', group: 'system' },
];

export const SettingsPage: FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const savePreferences = useAppStore((s) => s.savePreferences);
  const refreshUpdateStatus = useSyncUpdaterStore((s) => s.refreshUpdateStatus);
  const updateAvailable = useSyncUpdaterStore((s) => Boolean(s.updateStatus?.updateAvailable));

  const scrollRef = useRef<HTMLDivElement>(null);
  const [activeId, setActiveId] = useState<SettingsSectionId>('update');
  const lockUntilRef = useRef(0);

  useEffect(() => {
    void refreshUpdateStatus();
  }, [refreshUpdateStatus]);

  const handleJump = useCallback((id: SettingsSectionId) => {
    setActiveId(id);
    const container = scrollRef.current;
    const target = container?.querySelector<HTMLElement>(`#set-sec-${id}`);
    if (!container || !target) return;
    const top =
      target.getBoundingClientRect().top -
      container.getBoundingClientRect().top +
      container.scrollTop -
      18;
    lockUntilRef.current = Date.now() + 650;
    container.scrollTo({ top: Math.max(0, top), behavior: 'smooth' });
  }, []);

  const handleScroll = useCallback(() => {
    const container = scrollRef.current;
    if (!container || Date.now() < lockUntilRef.current) return;
    const baseTop = container.getBoundingClientRect().top + 96;
    let current: SettingsSectionId = 'update';
    for (const item of NAV_ITEMS) {
      const el = container.querySelector<HTMLElement>(`#set-sec-${item.id}`);
      if (el && el.getBoundingClientRect().top <= baseTop) {
        current = item.id;
      }
    }
    setActiveId((prev) => (prev === current ? prev : current));
  }, []);

  const prefs = bootstrap?.prefs;
  const activities = bootstrap?.activities ?? [];
  if (!prefs) return null;
  const section = { prefs, savePreferences };

  const renderGroup = (title: string, group: 'core' | 'system') => (
    <div className="flex flex-col gap-0.5">
      <div className="px-2.5 pb-1 text-[11px] font-medium text-ink-muted">{title}</div>
      {NAV_ITEMS.filter((it) => it.group === group).map((it) => {
        const active = activeId === it.id;
        return (
          <button
            key={it.id}
            type="button"
            data-testid={`settings-nav-${it.id}`}
            onClick={() => handleJump(it.id)}
            className={cn(
              'flex w-full items-center justify-between gap-2 rounded-[8px] px-2.5 py-1.5 text-left text-[12.5px] transition-colors cursor-pointer',
              active
                ? 'bg-accent-soft text-accent font-medium'
                : 'text-ink-secondary hover:bg-hover hover:text-ink'
            )}
          >
            <span className="truncate">{it.label}</span>
            {it.id === 'update' && updateAvailable && (
              <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" />
            )}
            {it.id === 'logs' && activities.length > 0 && (
              <span className="tabular-nums text-[11px] text-ink-muted">{activities.length}</span>
            )}
          </button>
        );
      })}
    </div>
  );

  return (
    <div className="flex flex-1 min-h-0 flex-col lg:flex-row overflow-hidden bg-canvas">
      {/* Desktop Left Directory Rail */}
      <nav
        aria-label="设置目录"
        data-testid="settings-section-nav"
        style={{ width: 172 }}
        className="hidden lg:flex shrink-0 flex-col gap-4 border-r border-hairline bg-subtle/50 px-2.5 py-4 overflow-y-auto"
      >
        {renderGroup('常规与外观', 'core')}
        {renderGroup('系统与高级', 'system')}
      </nav>

      {/* Narrow Horizontal Jump Strip */}
      <div className="flex lg:hidden shrink-0 items-center gap-1 overflow-x-auto border-b border-hairline bg-subtle/50 px-4 py-2">
        {NAV_ITEMS.map((it) => (
          <button
            key={it.id}
            type="button"
            onClick={() => handleJump(it.id)}
            className={cn(
              'shrink-0 rounded-full px-2.5 py-1 text-[12px] transition-colors cursor-pointer',
              activeId === it.id
                ? 'bg-accent-soft text-accent font-medium'
                : 'text-ink-secondary hover:bg-hover hover:text-ink'
            )}
          >
            {it.label}
          </button>
        ))}
      </div>

      {/* Main Scrollable Settings Canvas */}
      <div ref={scrollRef} onScroll={handleScroll} className="flex-1 min-w-0 overflow-y-auto px-6 py-5">
        <div style={{ maxWidth: 760 }} className="mx-auto flex flex-col gap-6 pb-8">
          <div id="set-sec-update">
            <UpdateCard
              {...section}
              appVersion={bootstrap?.version}
              runningCount={bootstrap?.running.length ?? 0}
              refreshUpdateStatus={refreshUpdateStatus}
            />
          </div>
          <Separator />
          <div id="set-sec-performance">
            <PerformanceCard {...section} />
          </div>
          <Separator />
          <div id="set-sec-appearance">
            <AppearanceCard {...section} />
          </div>
          <Separator />
          <div id="set-sec-startup">
            <StartupCard {...section} />
          </div>
          <Separator />
          <div id="set-sec-engine">
            <DefaultEngineCard {...section} />
          </div>
          <Separator />
          <div id="set-sec-shortcuts">
            <ShortcutsCard {...section} />
          </div>
          <Separator />
          <div id="set-sec-logs">
            <ActivityLogCard activities={activities} />
          </div>
        </div>
      </div>
    </div>
  );
};
