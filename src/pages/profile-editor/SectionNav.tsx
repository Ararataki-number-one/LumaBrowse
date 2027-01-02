import { cn } from '../../lib/cn';
import { type ProfileEditorPageModel } from './useProfileEditorPageModel';

export type EditorAnchorId =
  | 'basic'
  | 'engine'
  | 'proxy'
  | 'fp-identity'
  | 'fp-hardware'
  | 'ext-startup'
  | 'prefs-window'
  | 'network-rules';

interface NavItem {
  id: EditorAnchorId;
  label: string;
  group: 'core' | 'advanced';
  dot?: 'accent' | 'success' | 'warning' | 'danger';
  meta?: string;
}

export function SectionNav({
  model,
  activeId,
  onSelect,
}: {
  model: ProfileEditorPageModel;
  activeId: EditorAnchorId;
  onSelect: (id: EditorAnchorId) => void;
}) {
  const { config, fp, fpConflicts, hasErrorConflict, selectedRouteId, customProxyInput } = model;
  const hasProxy = Boolean(selectedRouteId || customProxyInput.trim() || config.proxy);

  const items: NavItem[] = [
    { id: 'basic', label: '基础与场景', group: 'core' },
    { id: 'engine', label: '内核引擎', group: 'core' },
    { id: 'proxy', label: '代理与出口', group: 'core', dot: hasProxy ? 'success' : undefined },
    {
      id: 'fp-identity',
      label: '系统与标识',
      group: 'advanced',
      dot:
        fp.enabled && fpConflicts.length > 0
          ? hasErrorConflict
            ? 'danger'
            : 'warning'
          : undefined,
    },
    { id: 'fp-hardware', label: '硬件与媒体', group: 'advanced' },
    {
      id: 'ext-startup',
      label: '扩展与启动',
      group: 'advanced',
      meta: config.extensionIds.length > 0 ? String(config.extensionIds.length) : undefined,
    },
    { id: 'prefs-window', label: '窗口偏好', group: 'advanced' },
    {
      id: 'network-rules',
      label: '规则引擎',
      group: 'advanced',
      dot: config.networkRules?.enabled ? 'accent' : undefined,
    },
  ];

  const renderGroup = (title: string, group: 'core' | 'advanced') => (
    <div className="flex flex-col gap-0.5">
      <div className="px-2.5 pb-1 text-[11px] font-medium text-ink-muted">{title}</div>
      {items
        .filter((it) => it.group === group)
        .map((it) => {
          const active = activeId === it.id;
          return (
            <button
              key={it.id}
              type="button"
              data-testid={`editor-nav-${it.id}`}
              onClick={() => onSelect(it.id)}
              className={cn(
                'flex w-full items-center justify-between gap-2 rounded-[8px] px-2.5 py-1.5 text-left text-[12.5px] transition-colors cursor-pointer',
                active
                  ? 'bg-accent-soft text-accent font-medium'
                  : 'text-ink-secondary hover:bg-hover hover:text-ink'
              )}
            >
              <span className="truncate">{it.label}</span>
              {it.meta ? (
                <span className="tabular-nums text-[11px] text-ink-muted">{it.meta}</span>
              ) : it.dot ? (
                <span
                  className={cn(
                    'h-1.5 w-1.5 shrink-0 rounded-full',
                    it.dot === 'success' && 'bg-success',
                    it.dot === 'accent' && 'bg-accent',
                    it.dot === 'warning' && 'bg-warning',
                    it.dot === 'danger' && 'bg-danger'
                  )}
                />
              ) : null}
            </button>
          );
        })}
    </div>
  );

  return (
    <>
      {/* Desktop Left Directory Rail */}
      <nav
        aria-label="配置目录"
        data-testid="editor-section-nav"
        style={{ width: 160 }}
        className="hidden lg:flex shrink-0 flex-col gap-4 border-r border-hairline bg-subtle/50 px-2.5 py-4 overflow-y-auto"
      >
        {renderGroup('常用配置', 'core')}
        {renderGroup('深度与进阶', 'advanced')}
      </nav>

      {/* Compact Horizontal Jump Strip for Narrow Viewports */}
      <div className="flex lg:hidden shrink-0 items-center gap-1 overflow-x-auto border-b border-hairline bg-subtle/50 px-4 py-2">
        {items.map((it) => (
          <button
            key={it.id}
            type="button"
            onClick={() => onSelect(it.id)}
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
    </>
  );
}
