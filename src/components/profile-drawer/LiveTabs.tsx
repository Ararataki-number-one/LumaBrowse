import { useRequests } from '../../runtime/useRequests';
import { guardAction } from '../../runtime/actions';
import { useCallback, useEffect, useState } from 'react';
import { ExternalLink, Globe, Layers, Play, Plus, RefreshCw, X } from 'lucide-react';
import { api } from '../../api/client';
import type { CdpTarget } from '../../api/types';
import { useAppStore } from '../../store/useAppStore';
import { useTelemetryStore } from '../../store/useTelemetryStore';
import { LumaEmptyState } from '../LumaEmptyState';
import { Button, Input, Tooltip, toast } from '../ui';
import type { DrawerProps } from './types';

export function LiveTabs({ profile, runningSession, handleOpenOrFocus }: DrawerProps & { handleOpenOrFocus: () => Promise<void> }) {
  const inspectorProfileId = profile.id;
  const setProfileTabs = useAppStore((s) => s.setProfileTabs);
  const liveTabsForProfile = useTelemetryStore((s) =>
    inspectorProfileId ? s.tabsByProfileId[inspectorProfileId] : undefined
  );
  const [freezing, setFreezing] = useState(false);
  const [tabsLoading, setTabsLoading] = useState(false);
  const [newTabUrl, setNewTabUrl] = useState('');

  const requests = useRequests(inspectorProfileId, runningSession?.pid);
  const tabs: CdpTarget[] = liveTabsForProfile || [];

  const loadLiveTabs = useCallback(async () => {
    if (!inspectorProfileId || !runningSession || !requests.active()) return;
    const current = requests.begin();
    const previous = useTelemetryStore.getState().tabsByProfileId[inspectorProfileId];
    setTabsLoading(true);
    try {
      const list = await api.listProfileTabs(inspectorProfileId);
      if (!current() || previous !== useTelemetryStore.getState().tabsByProfileId[inspectorProfileId]) return;
      const sessions = useAppStore.getState().bootstrap?.running;
      if (!sessions?.some((s) => s.profileId === inspectorProfileId && s.pid === runningSession.pid))
        return;
      setProfileTabs(inspectorProfileId, list || []);
    } catch (e) {
      if (current()) toast.error(`拉取实时标签页失败：${String(e)}`);
    } finally {
      if (current()) setTabsLoading(false);
    }
  }, [inspectorProfileId, runningSession, setProfileTabs, requests]);

  useEffect(() => {
    void loadLiveTabs();
  }, [loadLiveTabs]);

  const freeze = async () => {
    setFreezing(true);
    try {
      const result = await api.freezeProfileBackgroundTabs(profile.id);
      toast.success(`已冻结 ${result.frozenCount} 个后台标签`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setFreezing(false);
    }
  };

  const handleCreateTab = async () => {
    const url = newTabUrl.trim() || 'https://browserleaks.com/ip';
    try {
      await api.createProfileTab(profile.id, url);
      setNewTabUrl('');
      await loadLiveTabs();
      toast.success('已在新标签页打开链接');
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    !runningSession ? (
      <LumaEmptyState
        compact
        icon={<Globe className="h-5 w-5" />}
        title="窗口尚未运行"
        description="启动真实独立内核后，可通过持久 CDP 实时查看、切换或关闭该窗口内所有网页标签。"
        ctaLabel="立即启动窗口"
        ctaIcon={<Play className="h-3.5 w-3.5" />}
        onCta={() => void handleOpenOrFocus()}
      />
    ) : (
      <div className="flex flex-col gap-3">
        <div className="flex items-center gap-1.5">
          <Input
            containerClassName="flex-1"
            data-testid="drawer-tab-input"
            placeholder="输入网址打开新标签页，如 https://browserleaks.com/ip"
            value={newTabUrl}
            onChange={(e) => setNewTabUrl(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleCreateTab();
            }}
          />
          <Button
            variant="primary"
            data-testid="drawer-tab-create-btn"
            onClick={() => void handleCreateTab()}
          >
            <Plus className="h-3.5 w-3.5" />
            <span>新建</span>
          </Button>
          {runningSession.cdpPort && tabs.length > 1 && (
            <Button variant="outline" loading={freezing} onClick={freeze}>
              冻结后台标签
            </Button>
          )}
          <Button
            variant="outline"
            size="icon"
            aria-label="刷新标签页"
            loading={tabsLoading}
            onClick={() => void loadLiveTabs()}
          >
            {!tabsLoading && <RefreshCw className="h-3.5 w-3.5" />}
          </Button>
        </div>

        {tabs.length === 0 ? (
          <LumaEmptyState
            compact
            icon={<Layers className="h-5 w-5" />}
            title="暂无可操控的 CDP 页面标签"
            description="新建标签页或点击刷新重新拉取当前窗口打开的页面。"
          />
        ) : (
          <div className="flex flex-col gap-1.5">
            {tabs.map((t) => (
              <div
                key={t.id}
                data-testid="drawer-tab-item"
                className="flex items-center justify-between gap-2.5 rounded-[9px] bg-subtle border border-hairline px-3 py-2"
              >
                <div className="min-w-0 flex-1">
                  <div className="truncate text-[12.5px] font-semibold text-ink">
                    {t.title || '新标签页'}
                  </div>
                  <div className="truncate text-[11.5px] text-ink-muted">{t.url}</div>
                </div>
                <div className="flex items-center gap-1 shrink-0">
                  <Tooltip content="切换到该标签页">
                    <Button
                      size="icon-xs"
                      variant="outline"
                      aria-label="切换到该标签页"
                      data-testid={`drawer-tab-activate-${t.id}`}
                      onClick={guardAction(async () => {
                        await api.activateProfileTab(profile.id, t.id);
                        toast.success('已激活标签页');
                      })}
                    >
                      <ExternalLink className="h-3 w-3" />
                    </Button>
                  </Tooltip>
                  <Tooltip content="关闭该标签页">
                    <Button
                      size="icon-xs"
                      variant="danger-outline"
                      aria-label="关闭该标签页"
                      data-testid={`drawer-tab-close-${t.id}`}
                      onClick={guardAction(async () => {
                        await api.closeProfileTab(profile.id, t.id);
                        await loadLiveTabs();
                      })}
                    >
                      <X className="h-3 w-3" />
                    </Button>
                  </Tooltip>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    )
  );
}
