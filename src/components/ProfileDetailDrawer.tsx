import React, { useEffect, useState } from 'react';
import { LocateFixed, Pencil, Play, Square } from 'lucide-react';
import { api } from '../api/client';
import { useAppStore } from '../store/useAppStore';
import { useTelemetryStore } from '../store/useTelemetryStore';
import { formatProfileCode } from '../theme/tokens';
import { OsIcon } from './BrandLogo';
import { Badge, Button, SegmentedTabs, Sheet, Tooltip, toast } from './ui';
import { Accounts } from './profile-drawer/Accounts';
import { Bookmarks } from './profile-drawer/Bookmarks';
import { HandoffBanner } from './profile-drawer/HandoffBanner';
import { LiveTabs } from './profile-drawer/LiveTabs';
import { Network } from './profile-drawer/Network';
import { Overview } from './profile-drawer/Overview';
import { RuntimeStrip } from './profile-drawer/RuntimeStrip';
import { Snapshots } from './profile-drawer/Snapshots';

export const ProfileDetailDrawer: React.FC = () => {
  const inspectorProfileId = useAppStore((s) => s.inspectorProfileId);
  const inspectorTab = useAppStore((s) => s.inspectorTab);
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const openEditProfile = useAppStore((s) => s.openEditProfile);
  const profile = useAppStore((s) => s.bootstrap?.profiles.find((p) => p.id === inspectorProfileId));
  const runningSession = useAppStore((s) =>
    s.bootstrap?.running.find((r) => r.profileId === inspectorProfileId) ?? null
  );
  const liveCount = useTelemetryStore((s) =>
    inspectorProfileId ? s.tabsCountByProfileId[inspectorProfileId] : undefined
  );

  const [activeTab, setActiveTab] = useState('overview');
  useEffect(() => {
    if (inspectorProfileId) {
      setActiveTab(inspectorTab || 'overview');
    }
  }, [inspectorProfileId, inspectorTab]);

  if (!profile) {
    return null;
  }

  const fp = profile.config.fingerprint;

  const handleOpenOrFocus = async () => {
    try {
      if (runningSession) {
        await api.focusProfile(profile.id);
        toast.success('已前置定位该浏览器窗口');
      } else {
        await api.openProfile(profile.id);
        toast.success(`正在启动 ${profile.config.name}`);
      }
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleCloseProfile = async () => {
    try {
      await api.closeProfile(profile.id);
      toast.success(`已关闭 ${profile.config.name}`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <Sheet
      key={profile.id}
      open={Boolean(inspectorProfileId)}
      onOpenChange={(open) => {
        if (!open) setInspectorProfileId(null);
      }}
      width={604}
      data-testid="profile-detail-drawer"
      title={
        <div className="flex items-center gap-2 min-w-0">
          <span className="inline-flex shrink-0">
            <OsIcon os={fp.os} size={16} />
          </span>
          <Tooltip content={profile.config.name}>
            <span
              data-testid="drawer-profile-title"
              className="truncate font-semibold text-ink min-w-0"
            >
              {profile.config.name}
            </span>
          </Tooltip>
          <Badge className="tabular-nums shrink-0">{formatProfileCode(profile.id)}</Badge>
          {runningSession ? (
            <Badge variant="success" className="tabular-nums shrink-0">
              <span className="h-1.5 w-1.5 rounded-full bg-success" />
              <span>PID {runningSession.pid}</span>
            </Badge>
          ) : (
            <Badge className="shrink-0">未运行</Badge>
          )}
        </div>
      }
      headerExtra={
        <div className="flex items-center gap-1">
          <Button
            size="xs"
            variant={runningSession ? 'outline' : 'primary'}
            onClick={() => void handleOpenOrFocus()}
          >
            {runningSession ? (
              <LocateFixed className="h-3 w-3 text-accent" />
            ) : (
              <Play className="h-3 w-3" />
            )}
            <span>{runningSession ? '定位' : '打开'}</span>
          </Button>
          {runningSession && (
            <Button size="xs" variant="danger-outline" onClick={() => void handleCloseProfile()}>
              <Square className="h-2.5 w-2.5" />
              <span>关闭</span>
            </Button>
          )}
          <Button
            size="xs"
            variant="outline"
            data-preload="create"
            onClick={() => {
              setInspectorProfileId(null);
              openEditProfile(profile.id);
            }}
          >
            <Pencil className="h-3 w-3" />
            <span>编辑</span>
          </Button>
        </div>
      }
      bodyClassName="flex flex-col gap-3.5 pt-3"
    >
      <RuntimeStrip profile={profile} runningSession={runningSession} />
      {profile.phoneHandoffPending && (
        <HandoffBanner profile={profile} handleOpenOrFocus={handleOpenOrFocus} />
      )}
      <Snapshots profile={profile} />
      <div className="shrink-0">
        <SegmentedTabs
          value={activeTab}
          onValueChange={setActiveTab}
          className="w-full"
          items={[
            { value: 'overview', label: '指纹与内核' },
            { value: 'proxy', label: '代理与流量' },
            {
              value: 'tabs',
              label: '实时标签页',
              badge: runningSession ? liveCount ?? runningSession.tabsCount : undefined,
            },
            { value: 'accounts', label: '账号与 Cookie' },
            {
              value: 'bookmarks',
              label: '书签栏',
              badge: profile.bookmarksCount,
              'data-testid': 'drawer-tab-bookmarks',
            },
          ]}
        />
      </div>

      {activeTab === 'overview' && <Overview profile={profile} runningSession={runningSession} />}
      {activeTab === 'proxy' && <Network profile={profile} runningSession={runningSession} />}
      {activeTab === 'tabs' && (
        <LiveTabs
          profile={profile}
          runningSession={runningSession}
          handleOpenOrFocus={handleOpenOrFocus}
        />
      )}
      {activeTab === 'accounts' && <Accounts profile={profile} runningSession={runningSession} />}
      {activeTab === 'bookmarks' && <Bookmarks profile={profile} runningSession={runningSession} />}
    </Sheet>
  );
};
