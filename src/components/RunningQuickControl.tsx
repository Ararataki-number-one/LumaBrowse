import React, { useMemo, useState } from 'react';
import { Columns2, Eye, Focus, LayoutGrid, Layers, Monitor, Power, Square } from 'lucide-react';
import { api } from '../api/client';
import type { LayoutMode, ProfileView, RunningSessionView } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { useTelemetryStore } from '../store/useTelemetryStore';
import { formatBytes, formatProfileCode } from '../theme/tokens';
import { OsIcon } from './BrandLogo';
import { LumaEmptyState } from './LumaEmptyState';
import { Badge, Button, Tooltip, toast } from './ui';

interface RunningQuickRowProps {
  session: RunningSessionView;
  profile?: ProfileView;
  onFocus: (id: number) => void;
  onInspect: (id: number) => void;
  onClose: (id: number) => void;
}

const RunningQuickRow: React.FC<RunningQuickRowProps> = React.memo(
  ({ session, profile, onFocus, onInspect, onClose }) => {
    const liveTraffic = useTelemetryStore((s) => s.trafficByProfileId[session.profileId]);
    const liveTabsCount = useTelemetryStore((s) => s.tabsCountByProfileId[session.profileId]);
    const bridge = liveTraffic ?? session.bridge;
    const tabsCount = liveTabsCount ?? session.tabsCount ?? 1;
    const os = profile?.config.fingerprint.os ?? 'windows';
    const name = profile?.config.name ?? `窗口 #${session.profileId}`;

    const modeLabel =
      bridge?.mode === 'socks5'
        ? 'SOCKS5'
        : bridge?.mode === 'http'
          ? 'HTTP'
          : '直连';

    return (
      <div
        data-testid={`quick-run-row-${session.profileId}`}
        className="flex items-center justify-between gap-2 rounded-[8px] px-2.5 py-2 hover:bg-hover/70 transition-colors"
      >
        <div className="flex items-center gap-2 min-w-0 flex-1">
          <span className="inline-flex shrink-0">
            <OsIcon os={os} size={15} />
          </span>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5 min-w-0">
              <span className="tabular-nums text-[11px] font-semibold text-accent shrink-0">
                {formatProfileCode(session.profileId)}
              </span>
              <span className="truncate text-[12.5px] font-medium text-ink">{name}</span>
            </div>
            <div className="tabular-nums mt-0.5 flex flex-wrap items-center gap-1.5 text-[11px] text-ink-muted">
              <span>PID {session.pid}</span>
              <span>·</span>
              <span>{tabsCount} 标签</span>
              {bridge && (
                <>
                  <span>·</span>
                  <span>
                    {modeLabel} ↑{formatBytes(bridge.bytesUp)} ↓{formatBytes(bridge.bytesDown)}
                  </span>
                </>
              )}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-0.5 shrink-0">
          <Tooltip content="前置聚焦窗口">
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label="前置聚焦窗口"
              data-testid={`quick-run-focus-${session.profileId}`}
              onClick={() => onFocus(session.profileId)}
            >
              <Focus className="h-3.5 w-3.5" />
            </Button>
          </Tooltip>
          <Tooltip content="查看实时标签与代理详情">
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label="查看实时标签与代理详情"
              data-testid={`quick-run-inspect-${session.profileId}`}
              onClick={() => onInspect(session.profileId)}
            >
              <Eye className="h-3.5 w-3.5" />
            </Button>
          </Tooltip>
          <Tooltip content="关闭该窗口">
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label="关闭该窗口"
              className="text-danger hover:bg-danger-soft hover:text-danger"
              data-testid={`quick-run-close-${session.profileId}`}
              onClick={() => onClose(session.profileId)}
            >
              <Square className="h-3 w-3" />
            </Button>
          </Tooltip>
        </div>
      </div>
    );
  }
);

interface RunningQuickControlProps {
  onDismiss: () => void;
}

export const RunningQuickControl: React.FC<RunningQuickControlProps> = ({ onDismiss }) => {
  const running = useAppStore((s) => s.bootstrap?.running ?? []);
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const [busyAction, setBusyAction] = useState<string | null>(null);

  const profileMap = useMemo(() => {
    const m = new Map<number, ProfileView>();
    for (const p of profiles) m.set(p.id, p);
    return m;
  }, [profiles]);

  const handleFocus = async (id: number) => {
    const ok = await api.focusProfile(id).catch(() => false);
    if (ok) toast.info(`已前置聚焦窗口 ${formatProfileCode(id)}`);
  };

  const handleInspect = (id: number) => {
    onDismiss();
    setInspectorProfileId(id, 'tabs');
  };

  const handleCloseOne = async (id: number) => {
    try {
      await api.closeProfile(id);
      toast.success(`已关闭窗口 ${formatProfileCode(id)}`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleArrange = async (mode: LayoutMode) => {
    setBusyAction(mode);
    try {
      const moved = await api.arrangeWindows(mode);
      const label = mode === 'grid' ? '网格平铺' : mode === 'cascade' ? '阶梯层叠' : '左右分屏';
      toast.success(`已按「${label}」排布 ${moved} 个运行窗口`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleCloseAll = async () => {
    setBusyAction('close-all');
    try {
      const n = await api.closeAllProfiles();
      onDismiss();
      toast.success(`已安全关闭全部 ${n} 个运行窗口`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusyAction(null);
    }
  };

  return (
    <div data-testid="running-quick-control-popover" className="w-[376px] max-w-[92vw] flex flex-col">
      <div className="px-3.5 py-2.5 border-b border-hairline">
        <div className="flex items-center gap-2 text-[13px] font-semibold text-ink">
          <span className="h-2 w-2 rounded-full bg-success" />
          <span>运行中窗口速控</span>
          <Badge variant="success" className="tabular-nums">
            {running.length}
          </Badge>
        </div>
        <div className="text-[11px] text-ink-muted mt-0.5">
          跨页面随时聚焦、排布或安全关闭运行中隔离浏览器
        </div>
      </div>

      <div className="max-h-[280px] overflow-y-auto p-1.5">
        {running.length === 0 ? (
          <LumaEmptyState
            compact
            icon={<Monitor className="h-4 w-4" />}
            title="当前无运行中窗口"
            description="打开任意隔离环境后即可在此一键聚焦或排布。"
          />
        ) : (
          running.map((sess) => (
            <RunningQuickRow
              key={sess.profileId}
              session={sess}
              profile={profileMap.get(sess.profileId)}
              onFocus={(id) => void handleFocus(id)}
              onInspect={handleInspect}
              onClose={(id) => void handleCloseOne(id)}
            />
          ))
        )}
      </div>

      {running.length > 0 && (
        <div className="flex items-center justify-between gap-2 px-3 py-2.5 border-t border-hairline bg-subtle/50">
          <div className="flex flex-wrap items-center gap-1">
            <Button
              variant="outline"
              size="xs"
              data-testid="quick-run-arrange-grid"
              loading={busyAction === 'grid'}
              onClick={() => void handleArrange('grid')}
            >
              <LayoutGrid className="h-3 w-3" />
              <span>网格平铺</span>
            </Button>
            <Button
              variant="outline"
              size="xs"
              data-testid="quick-run-arrange-cascade"
              loading={busyAction === 'cascade'}
              onClick={() => void handleArrange('cascade')}
            >
              <Layers className="h-3 w-3" />
              <span>层叠</span>
            </Button>
            <Button
              variant="outline"
              size="xs"
              data-testid="quick-run-arrange-split"
              loading={busyAction === 'split'}
              onClick={() => void handleArrange('split')}
            >
              <Columns2 className="h-3 w-3" />
              <span>分屏</span>
            </Button>
          </div>
          <Button
            variant="danger-outline"
            size="xs"
            data-testid="quick-run-close-all"
            loading={busyAction === 'close-all'}
            onClick={() => void handleCloseAll()}
          >
            <Power className="h-3 w-3" />
            <span>全部关闭</span>
          </Button>
        </div>
      )}
    </div>
  );
};
