import React from 'react';
import { cn } from '../../lib/cn';
import { PROFILE_COLOR_DOTS, formatProfileCode } from '../../theme/tokens';

import { Tooltip } from '../../components/ui';

import { type WindowsPageModel } from './useWindowsPageModel';

export function ContextMenu({ model }: { model: WindowsPageModel }) {
  const {
    statusTab,
    ctxMenu,
    setCtxMenu,
    ctxActiveIdx,
    setCtxActiveIdx,
    handleSetProfileColor,
    ctxActions,
  } = model;
  return (
    <>
      {/* Commercial Row Context Menu (Viewport-Clamped Frosted Glass) */}
      {ctxMenu && (
        <div
          data-testid="row-context-menu"
          role="menu"
          style={{ left: ctxMenu.x, top: ctxMenu.y }}
          onClick={(e) => e.stopPropagation()}
          className="luma-glass-popover fixed z-[1400] w-[224px] max-h-[calc(100vh-24px)] overflow-y-auto rounded-[11px] border border-strong p-1 text-ink"
        >
          <div className="flex items-center gap-1.5 px-2.5 py-1.5 border-b border-hairline text-[11.5px] mb-1">
            <span className="tabular-nums font-semibold text-accent shrink-0">
              {formatProfileCode(ctxMenu.profile.id)}
            </span>
            <span className="truncate font-medium text-ink">{ctxMenu.profile.config.name}</span>
          </div>
          {statusTab !== 'trash' && (
            <div className="flex items-center justify-between px-2 py-1 pb-1.5 border-b border-hairline mb-1">
              {PROFILE_COLOR_DOTS.map((c) => {
                const active = (ctxMenu.profile.color || 0) === c.id;
                return (
                  <Tooltip key={c.id} content={c.label}>
                    <button
                      type="button"
                      data-testid={`ctx-color-dot-${c.id}`}
                      aria-label={c.label}
                      onClick={() => {
                        const prof = ctxMenu.profile;
                        setCtxMenu(null);
                        void handleSetProfileColor(prof, c.id);
                      }}
                      className={cn(
                        'inline-flex h-5 w-5 items-center justify-center rounded-full border transition-transform hover:scale-110 cursor-pointer',
                        active ? 'border-accent bg-accent-soft' : 'border-transparent hover:bg-hover'
                      )}
                    >
                      <span
                        className="h-2.5 w-2.5 rounded-full"
                        style={{
                          background: c.id === 0 ? 'transparent' : c.hex,
                          border:
                            c.id === 0
                              ? '1.5px dashed var(--luma-text-muted)'
                              : '1.5px solid rgba(255,255,255,0.45)',
                        }}
                      />
                    </button>
                  </Tooltip>
                );
              })}
            </div>
          )}
          {ctxActions.map((act, idx) => (
            <React.Fragment key={act.key}>
              {act.dividerBefore && <div className="my-1 mx-1 h-px bg-hairline" />}
              <button
                type="button"
                role="menuitem"
                data-testid={`ctx-item-${act.key}`}
                onMouseEnter={() => setCtxActiveIdx(idx)}
                onClick={() => {
                  setCtxMenu(null);
                  void act.run();
                }}
                className={cn(
                  'flex w-full items-center gap-2 rounded-[7px] px-2.5 py-1.5 text-left text-[12px] cursor-pointer transition-colors',
                  act.danger
                    ? idx === ctxActiveIdx
                      ? 'bg-danger-soft text-danger'
                      : 'text-danger hover:bg-danger-soft'
                    : idx === ctxActiveIdx
                      ? 'bg-hover text-ink'
                      : 'text-ink hover:bg-hover'
                )}
              >
                <span className="shrink-0 opacity-80">{act.icon}</span>
                <span className="truncate">{act.label}</span>
              </button>
            </React.Fragment>
          ))}
        </div>
      )}
    </>
  );
}
