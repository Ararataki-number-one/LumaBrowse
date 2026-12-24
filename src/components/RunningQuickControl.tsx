import React, { useMemo, useState } from 'react';
import { App as AntApp, Button, Empty, Space, Tag, Tooltip } from 'antd';
import {
  Columns2,
  Eye,
  Focus,
  LayoutGrid,
  Layers,
  Power,
  Square,
} from 'lucide-react';
import { api } from '../api/client';
import type { LayoutMode, ProfileView, RunningSessionView } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { useTelemetryStore } from '../store/useTelemetryStore';
import { formatBytes, formatProfileCode } from '../theme/tokens';
import { OsIcon } from './BrandLogo';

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
        className="luma-quick-run-row"
        data-testid={`quick-run-row-${session.profileId}`}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0, flex: 1 }}>
          <span style={{ display: 'inline-flex', flexShrink: 0 }}>
            <OsIcon os={os} size={15} />
          </span>
          <div style={{ minWidth: 0, flex: 1 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
              <span
                className="tabular-nums"
                style={{ fontSize: 11.5, fontWeight: 650, color: 'var(--luma-accent)', flexShrink: 0 }}
              >
                {formatProfileCode(session.profileId)}
              </span>
              <span
                style={{
                  fontWeight: 600,
                  fontSize: 12.5,
                  color: 'var(--luma-text-primary)',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                }}
              >
                {name}
              </span>
            </div>
            <div
              className="tabular-nums"
              style={{
                fontSize: 11,
                color: 'var(--luma-text-muted)',
                display: 'flex',
                alignItems: 'center',
                gap: 6,
                marginTop: 1,
                flexWrap: 'wrap',
              }}
            >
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

        <Space size={2} style={{ flexShrink: 0 }}>
          <Tooltip title="前置聚焦窗口">
            <Button
              type="text"
              size="small"
              data-testid={`quick-run-focus-${session.profileId}`}
              icon={<Focus size={13} />}
              onClick={() => onFocus(session.profileId)}
            />
          </Tooltip>
          <Tooltip title="查看实时标签与代理详情">
            <Button
              type="text"
              size="small"
              data-testid={`quick-run-inspect-${session.profileId}`}
              icon={<Eye size={13} />}
              onClick={() => onInspect(session.profileId)}
            />
          </Tooltip>
          <Tooltip title="关闭该窗口">
            <Button
              type="text"
              size="small"
              danger
              data-testid={`quick-run-close-${session.profileId}`}
              icon={<Square size={12} />}
              onClick={() => onClose(session.profileId)}
            />
          </Tooltip>
        </Space>
      </div>
    );
  }
);

interface RunningQuickControlProps {
  onDismiss: () => void;
}

export const RunningQuickControl: React.FC<RunningQuickControlProps> = ({ onDismiss }) => {
  const { message } = AntApp.useApp();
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
    if (ok) message.info(`已前置聚焦窗口 ${formatProfileCode(id)}`);
  };

  const handleInspect = (id: number) => {
    onDismiss();
    setInspectorProfileId(id, 'tabs');
  };

  const handleCloseOne = async (id: number) => {
    try {
      await api.closeProfile(id);
      message.success(`已关闭窗口 ${formatProfileCode(id)}`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleArrange = async (mode: LayoutMode) => {
    setBusyAction(mode);
    try {
      const moved = await api.arrangeWindows(mode);
      const label = mode === 'grid' ? '网格平铺' : mode === 'cascade' ? '阶梯层叠' : '左右分屏';
      message.success(`已按「${label}」排布 ${moved} 个运行窗口`);
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleCloseAll = async () => {
    setBusyAction('close-all');
    try {
      const n = await api.closeAllProfiles();
      onDismiss();
      message.success(`已安全关闭全部 ${n} 个运行窗口`);
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusyAction(null);
    }
  };

  return (
    <div className="luma-quick-run-panel" data-testid="running-quick-control-popover">
      <div className="luma-quick-run-head">
        <div>
          <div style={{ fontSize: 13.5, fontWeight: 650, display: 'flex', alignItems: 'center', gap: 6 }}>
            <span className="luma-live-dot" />
            <span>运行中窗口速控</span>
            <Tag color="green" className="tabular-nums" style={{ margin: 0, fontSize: 11 }}>
              {running.length}
            </Tag>
          </div>
          <div style={{ fontSize: 11.5, color: 'var(--luma-text-muted)', marginTop: 1 }}>
            跨页面随时聚焦、排布或安全关闭运行中隔离浏览器
          </div>
        </div>
      </div>

      <div className="luma-quick-run-list">
        {running.length === 0 ? (
          <div style={{ padding: '18px 0' }}>
            <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="当前无运行中浏览器窗口" />
          </div>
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
        <div className="luma-quick-run-foot">
          <Space size={5} wrap>
            <Button
              size="small"
              icon={<LayoutGrid size={12} />}
              data-testid="quick-run-arrange-grid"
              loading={busyAction === 'grid'}
              onClick={() => void handleArrange('grid')}
            >
              网格平铺
            </Button>
            <Button
              size="small"
              icon={<Layers size={12} />}
              data-testid="quick-run-arrange-cascade"
              loading={busyAction === 'cascade'}
              onClick={() => void handleArrange('cascade')}
            >
              层叠
            </Button>
            <Button
              size="small"
              icon={<Columns2 size={12} />}
              data-testid="quick-run-arrange-split"
              loading={busyAction === 'split'}
              onClick={() => void handleArrange('split')}
            >
              分屏
            </Button>
          </Space>
          <Button
            size="small"
            danger
            icon={<Power size={12} />}
            data-testid="quick-run-close-all"
            loading={busyAction === 'close-all'}
            onClick={() => void handleCloseAll()}
          >
            全部关闭
          </Button>
        </div>
      )}
    </div>
  );
};
