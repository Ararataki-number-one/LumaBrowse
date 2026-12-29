import { Edit3, Smartphone, Star } from 'lucide-react';
import { cn } from '../../../lib/cn';
import { PROFILE_COLOR_DOTS, getProfileColorDot } from '../../../theme/tokens';
import { Input, Popover, Tooltip } from '../../../components/ui';
import { LivePageCountPill } from '../../../components/WindowsCells';
import type { RowProps } from './types';

export function renderNameCell(row: RowProps, pyClass: string) {
  const {
    p,
    session,
    setInspectorProfileId,
    colorPopoverId,
    setColorPopoverId,
    editingNameId,
    setEditingNameId,
    editingNameVal,
    setEditingNameVal,
    handleSaveInlineName,
    handleToggleFavorite,
    handleSetProfileColor,
    compactView,
    showKernel,
  } = row;
  const dotMeta = getProfileColorDot(p.color);
  const isEditingName = editingNameId === p.id;
  const running = Boolean(session);
  return (
    <td className={cn('px-2 align-middle overflow-hidden', pyClass)}>
      <div className="flex items-center gap-1.5 min-w-0">
        <button
          type="button"
          data-testid={`fav-star-btn-${p.id}`}
          data-fav={p.favorite ? '1' : '0'}
          aria-label={p.favorite ? '取消收藏' : '收藏窗口'}
          onClick={(e) => {
            e.stopPropagation();
            void handleToggleFavorite(p);
          }}
          className={cn(
            'inline-flex shrink-0 p-0.5 cursor-pointer transition-colors',
            p.favorite ? 'text-warning' : 'text-ink-muted/70 hover:text-warning'
          )}
        >
          <Star size={13.5} fill={p.favorite ? 'currentColor' : 'none'} />
        </button>

        <Popover
          open={colorPopoverId === p.id}
          onOpenChange={(open) => setColorPopoverId(open ? p.id : null)}
          align="start"
          className="p-2"
          trigger={
            <button
              type="button"
              data-testid={`color-dot-btn-${p.id}`}
              data-color-id={p.color || 0}
              title={`色彩标记：${dotMeta.label}（点击切换）`}
              aria-label="色彩标记"
              className={cn('luma-color-dot-trigger', p.color > 0 && 'has-color')}
              onClick={(e) => e.stopPropagation()}
            >
              <span
                className="luma-color-dot"
                style={{
                  background: p.color > 0 ? dotMeta.hex : 'transparent',
                  border:
                    p.color > 0 ? `2px solid ${dotMeta.soft}` : '1.5px dashed var(--luma-text-muted)',
                }}
              />
            </button>
          }
          content={
            <div
              data-testid="color-dot-popover"
              className="flex items-center gap-1.5"
              onClick={(e) => e.stopPropagation()}
            >
              {PROFILE_COLOR_DOTS.map((c) => {
                const active = (p.color || 0) === c.id;
                return (
                  <button
                    key={c.id}
                    type="button"
                    title={c.label}
                    data-testid={`color-dot-opt-${c.id}`}
                    aria-label={c.label}
                    onClick={() => void handleSetProfileColor(p, c.id)}
                    className={cn(
                      'inline-flex h-6 w-6 items-center justify-center rounded-full border transition-transform hover:scale-110 cursor-pointer',
                      active ? 'border-accent bg-accent-soft' : 'border-transparent hover:bg-hover'
                    )}
                  >
                    <span
                      className="h-3 w-3 rounded-full"
                      style={{
                        background: c.id === 0 ? 'transparent' : c.hex,
                        border:
                          c.id === 0
                            ? '1.5px dashed var(--luma-text-muted)'
                            : '1.5px solid rgba(255,255,255,0.45)',
                      }}
                    />
                  </button>
                );
              })}
            </div>
          }
        />

        {isEditingName ? (
          <Input
            size="sm"
            autoFocus
            data-testid={`inline-name-input-${p.id}`}
            value={editingNameVal}
            onChange={(e) => setEditingNameVal(e.target.value)}
            onBlur={() => void handleSaveInlineName(p)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleSaveInlineName(p);
              if (e.key === 'Escape') setEditingNameId(null);
            }}
          />
        ) : (
          <div
            className="flex items-center gap-1 min-w-0 flex-1"
            onDoubleClick={() => {
              setEditingNameId(p.id);
              setEditingNameVal(p.config.name);
            }}
          >
            <Tooltip content={`${p.config.name}（双击可快速改名）`}>
              <span
                data-preload="drawer"
                onClick={() => setInspectorProfileId(p.id)}
                className="truncate text-[13px] font-medium text-ink hover:text-accent cursor-pointer transition-colors"
              >
                {p.config.name}
              </span>
            </Tooltip>
            {p.syncToPhone && (
              <Tooltip
                content={
                  p.phoneHandoffPending
                    ? '该环境刚在手机端使用，建议先拉取最新 Cookie 与标签'
                    : '已开启同步到手机「电脑互通」'
                }
              >
                <span
                  data-testid={`phone-sync-badge-${p.id}`}
                  className={cn(
                    'inline-flex shrink-0 items-center',
                    p.phoneHandoffPending ? 'text-warning' : 'text-ink-muted'
                  )}
                >
                  <Smartphone size={12.5} />
                </span>
              </Tooltip>
            )}
            {running && (compactView || !showKernel) && (
              <LivePageCountPill
                profileId={p.id}
                initialTabsCount={session?.tabsCount ?? 1}
                onClick={(e) => {
                  e.stopPropagation();
                  setInspectorProfileId(p.id, 'tabs');
                }}
              />
            )}
            <button
              type="button"
              aria-label="行内改名"
              data-testid={`inline-name-btn-${p.id}`}
              onClick={() => {
                setEditingNameId(p.id);
                setEditingNameVal(p.config.name);
              }}
              className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100 inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-[5px] text-ink-muted hover:bg-hover hover:text-ink transition-opacity cursor-pointer"
            >
              <Edit3 size={11.5} />
            </button>
          </div>
        )}
      </div>
    </td>
  );
}
