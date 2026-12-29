import React from 'react';
import { Globe, GripVertical, Wifi } from 'lucide-react';
import { cn } from '../../../lib/cn';
import {
  COUNTRY_NAMES,
  formatProfileCode,
  formatShortTime,
  formatTimestamp,
  inferCountryCode,
} from '../../../theme/tokens';
import { CountryFlagCircle, EnvChainBadge } from '../../../components/BrandLogo';
import { Badge, Checkbox, Tooltip } from '../../../components/ui';
import { LiveKernelTrafficCell, MemoActionCell } from '../../../components/WindowsCells';
import type { RowProps } from './types';
import { useAppStore } from '../../../store/useAppStore';
import { renderNameCell } from './NameCell';
import { renderQuickProxy } from './QuickProxy';
import { renderRowActions } from './RowActions';
import { renderNoteAndTags } from './NoteAndTags';

function bootstrapPerfEnabled() {
  return window.__LUMA_PERF__ !== undefined;
}
function recordPagedRow(id: number) {
  const perf = window.__LUMA_PERF__;
  if (perf) {
    const rows = (perf.pagedRows ??= {});
    rows[id] = (rows[id] ?? 0) + 1;
  }
}

export const PagedProfileRow = React.memo(function PagedProfileRow(row: RowProps) {
  const {
    p,
    session,
    checked,
    focused,
    statusTab,
    sortField,
    draggingProfileId,
    setDraggingProfileId,
    dragOverProfileId,
    setDragOverProfileId,
    prefs,
    lookupRoute,
    handleOpenOrFocus,
    handleCloseProfile,
    handleRestoreSingleProfile,
    handleInspectTab,
    handleToggleRowSelect,
    handleOpenContextMenuAt,
    handleReorderDrop,
    handlePurgeSingleProfile,
    compactView,
    showKernel,
    showProject,
    showLastUsed,
  } = row;
  const detectedEngines = useAppStore((s) => showKernel ? s.bootstrap?.detectedEngines : undefined);
  if (bootstrapPerfEnabled()) recordPagedRow(p.id);
  const running = Boolean(session);
  const matchedRoute = lookupRoute(p);
  const cc = inferCountryCode(p, matchedRoute);
  const healthy: 'ok' | 'warn' | 'err' | 'none' = matchedRoute
    ? matchedRoute.lastError
      ? 'err'
      : matchedRoute.lastLatencyMs && matchedRoute.lastLatencyMs > 600
        ? 'warn'
        : 'ok'
    : running
      ? 'ok'
      : 'none';
  const fp = p.config.fingerprint;
  const pyClass = prefs?.compact ? 'py-1.5' : 'py-2.5';

  return (
    <tr
      key={p.id}
      data-row-key={p.id}
      data-row-profile-id={p.id}
      data-kbd-focused={focused ? 'true' : undefined}
      onDragOver={(e) => {
        if (draggingProfileId === null || draggingProfileId === p.id) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = 'move';
        if (dragOverProfileId !== p.id) setDragOverProfileId(p.id);
      }}
      onDragLeave={() => {
        if (dragOverProfileId === p.id) setDragOverProfileId(null);
      }}
      onDrop={(e) => {
        e.preventDefault();
        const raw = e.dataTransfer.getData('text/plain');
        const srcId = draggingProfileId ?? (raw ? Number(raw) : NaN);
        if (Number.isFinite(srcId)) void handleReorderDrop(srcId, p.id);
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        handleOpenContextMenuAt(p, e.clientX, e.clientY);
      }}
      className={cn(
        'group transition-colors duration-100',
        checked ? 'bg-accent-soft/35' : 'hover:bg-subtle/75',
        focused && 'ring-1 ring-inset ring-accent bg-accent-soft/35',
        draggingProfileId === p.id && 'opacity-45',
        dragOverProfileId === p.id && draggingProfileId !== p.id && 'border-t-2 border-t-accent'
      )}
    >
      <td className={cn('px-1 text-center align-middle', pyClass)}>
        <Checkbox
          data-testid={`row-checkbox-${p.id}`}
          aria-label={`选择 ${p.config.name}`}
          checked={checked}
          onCheckedChange={(v) => handleToggleRowSelect(p.id, v)}
        />
      </td>

      {/* Code + EnvChain */}
      <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
        <div className="flex items-center gap-1 overflow-hidden">
          {statusTab !== 'trash' && (
            <Tooltip
              content={
                sortField === 'default'
                  ? '拖拽调整窗口顺序'
                  : '当前已按列排序，恢复「默认拖拽序」后可拖动'
              }
            >
              <span
                data-testid={`drag-handle-${p.id}`}
                draggable={sortField === 'default'}
                onDragStart={(e) => {
                  if (sortField !== 'default') {
                    e.preventDefault();
                    return;
                  }
                  e.stopPropagation();
                  setDraggingProfileId(p.id);
                  e.dataTransfer.effectAllowed = 'move';
                  e.dataTransfer.setData('text/plain', String(p.id));
                }}
                onDragEnd={() => {
                  setDraggingProfileId(null);
                  setDragOverProfileId(null);
                }}
                onClick={(e) => e.stopPropagation()}
                className={cn(
                  'inline-flex shrink-0 text-ink-muted/60 hover:text-ink-secondary',
                  sortField === 'default'
                    ? 'cursor-grab active:cursor-grabbing'
                    : 'opacity-35 cursor-not-allowed'
                )}
              >
                <GripVertical size={12} />
              </span>
            </Tooltip>
          )}
          <span
            className={cn(
              'tabular-nums text-[11.5px] font-semibold min-w-[38px] shrink-0',
              running ? 'text-accent' : 'text-ink-secondary'
            )}
          >
            {formatProfileCode(p.id)}
          </span>
          <EnvChainBadge
            profileId={p.id}
            os={fp.os}
            osVersion={fp.osVersion}
            countryCode={cc}
            hasProxy={Boolean(p.proxyDisplay)}
            proxyLabel={p.proxyDisplay}
            running={running}
            proxyHealthy={healthy}
            quickProxySlot={renderQuickProxy(row, matchedRoute)}
          />
        </div>
      </td>

      {renderNameCell(row, pyClass)}
      {/* Action */}
      <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
        <MemoActionCell
          profile={p}
          isTrash={statusTab === 'trash'}
          isRunning={running}
          launchMode={session?.launchMode}
          onOpenOrFocus={handleOpenOrFocus}
          onCloseProfile={handleCloseProfile}
          onRestoreProfile={handleRestoreSingleProfile}
          onPurgeProfile={handlePurgeSingleProfile}
        />
      </td>

      {/* Compact Mode: Proxy & Region */}
      {compactView && (
        <td className={cn('px-2 align-middle overflow-hidden', pyClass)}>
          <div className="flex items-center gap-2 min-w-0">
            {p.proxyDisplay ? (
              <>
                {cc ? (
                  <CountryFlagCircle code={cc} size={14} />
                ) : (
                  <Globe className="h-3.5 w-3.5 text-ink-muted shrink-0" />
                )}
                <span className="truncate text-[12px] text-ink-secondary">
                  {matchedRoute?.name || p.proxyDisplay}
                  {cc ? ` · ${COUNTRY_NAMES[cc] || cc}` : ''}
                </span>
                {matchedRoute?.lastError ? (
                  <Badge variant="danger" className="py-0 text-[10px] shrink-0">
                    异常
                  </Badge>
                ) : matchedRoute?.lastLatencyMs ? (
                  <span className="tabular-nums text-[11px] text-success shrink-0">
                    {matchedRoute.lastLatencyMs}ms
                  </span>
                ) : null}
              </>
            ) : (
              <span
                title="未绑定独立代理：自动跟随 Windows 系统代理（若已开启），否则直连本机网络"
                className="inline-flex items-center gap-1.5 text-[12px] text-ink-muted"
              >
                <Wifi className="h-3.5 w-3.5 shrink-0" />
                <span>本机网络</span>
              </span>
            )}
          </div>
        </td>
      )}

      {/* Kernel & Live Traffic */}
      {showKernel && (
        <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
          <LiveKernelTrafficCell
            profileId={p.id}
            runtime={p.config.runtime}
            browserVersion={fp.browserVersion}
            userAgentMode={fp.userAgentMode}
            timezone={fp.timezone}
            screenWidth={fp.screenWidth}
            screenHeight={fp.screenHeight}
            isRunning={running}
            launchMode={session?.launchMode}
            initialTabsCount={session?.tabsCount ?? 0}
            initialBridge={session?.bridge ?? null}
            detectedEngines={detectedEngines}
            onInspect={handleInspectTab}
          />
        </td>
      )}

      {renderNoteAndTags(row, pyClass)}
      {/* Project */}
      {showProject && (
        <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
          <Tooltip content={p.config.group || '默认项目'}>
            <span className="inline-block max-w-full truncate rounded-[6px] bg-subtle border border-hairline px-1.5 py-0.5 text-[11px] text-ink-secondary align-middle">
              {p.config.group || '默认项目'}
            </span>
          </Tooltip>
        </td>
      )}

      {/* Last Used */}
      {showLastUsed && (
        <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
          <Tooltip content={formatTimestamp(p.lastUsed)}>
            <span className="tabular-nums whitespace-nowrap text-[11.5px] text-ink-secondary">
              {formatShortTime(p.lastUsed)}
            </span>
          </Tooltip>
        </td>
      )}

      {renderRowActions(row, pyClass, matchedRoute)}
    </tr>
  );
});
