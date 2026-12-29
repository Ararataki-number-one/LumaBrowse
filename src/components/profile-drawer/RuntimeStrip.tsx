import { Activity, Eye, EyeOff, Ghost, Monitor } from 'lucide-react';
import { api } from '../../api/client';
import { flagshipApi } from '../../api/flagshipClient';
import { useAppStore } from '../../store/useAppStore';
import { useTelemetryStore } from '../../store/useTelemetryStore';
import { formatBytes } from '../../theme/tokens';
import { Badge, Button, toast } from '../ui';
import type { DrawerProps } from './types';

export function RuntimeStrip({ profile, runningSession }: DrawerProps) {
  const inspectorProfileId = profile.id;
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const setObserverProfileId = useAppStore((s) => s.setObserverProfileId);
  const liveMemory = useTelemetryStore((s) =>
    inspectorProfileId ? s.memoryByProfileId[inspectorProfileId] : undefined
  );

  return (
    <div
      data-testid="drawer-runtime-strip"
      className="rounded-[10px] border border-hairline bg-subtle/50 px-3 py-2.5 flex flex-wrap items-center justify-between gap-2 text-[12px] shrink-0"
    >
      <div className="flex flex-wrap items-center gap-2 min-w-0">
        <Activity className="h-3.5 w-3.5 text-accent shrink-0" />
        {runningSession ? (
          <>
            <Badge
              variant={
                runningSession.launchMode === 'headless'
                  ? 'accent'
                  : runningSession.launchMode === 'stealth'
                    ? 'warning'
                    : 'success'
              }
            >
              {runningSession.launchMode === 'headless'
                ? 'AI 无头后台'
                : runningSession.launchMode === 'stealth'
                  ? '隐形后台'
                  : '可见桌面'}
            </Badge>
            <span className="tabular-nums text-ink-secondary">
              {liveMemory && liveMemory.privateBytes > 0
                ? `内存 ${formatBytes(liveMemory.privateBytes)} · 物理 ${formatBytes(
                    liveMemory.workingSetBytes
                  )} · ${liveMemory.processCount} 进程`
                : `PID ${runningSession.pid} · 采样中...`}
            </span>
          </>
        ) : (
          <span className="text-ink-muted">支持普通可见、AI 无头后台与 0ms 隐形后台启动</span>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-1 shrink-0">
        {runningSession ? (
          <>
            {(runningSession.cdpPort || runningSession.webdriverPort) && (
              <Button
                size="xs"
                variant="soft"
                data-testid="drawer-observe-ai-btn"
                onClick={() => {
                  setInspectorProfileId(null);
                  setObserverProfileId(profile.id);
                }}
              >
                <Eye className="h-3 w-3" />
                <span>实时观察 AI</span>
              </Button>
            )}
            {runningSession.launchMode !== 'visible' ? (
              <Button
                size="xs"
                variant="outline"
                data-testid="drawer-switch-visible-btn"
                onClick={async () => {
                  try {
                    await api.switchProfileMode(profile.id, 'visible');
                    toast.success('已切换为可见桌面窗口');
                  } catch (e) {
                    toast.error(String(e));
                  }
                }}
              >
                <Monitor className="h-3 w-3" />
                <span>切为可见</span>
              </Button>
            ) : (
              <>
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="drawer-switch-stealth-btn"
                  onClick={async () => {
                    try {
                      await api.switchProfileMode(profile.id, 'stealth');
                      toast.success('已 0ms 收起至隐形后台');
                    } catch (e) {
                      toast.error(String(e));
                    }
                  }}
                >
                  <EyeOff className="h-3 w-3" />
                  <span>隐形后台</span>
                </Button>
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="drawer-switch-headless-btn"
                  onClick={async () => {
                    try {
                      await api.switchProfileMode(profile.id, 'headless');
                      toast.success('已切回 AI 无头后台');
                    } catch (e) {
                      toast.error(String(e));
                    }
                  }}
                >
                  <Ghost className="h-3 w-3" />
                  <span>切回无头</span>
                </Button>
              </>
            )}
          </>
        ) : (
          <>
            <Button
              size="xs"
              variant="outline"
              data-testid="drawer-desktop-shortcut-btn"
              onClick={async () => {
                try {
                  const res = await flagshipApi.createDesktopShortcut(profile.id);
                  toast.success(`已创建桌面快捷方式：${res.shortcutPath}`);
                } catch (e) {
                  toast.error(String(e));
                }
              }}
            >
              <Monitor className="h-3 w-3" />
              <span>桌面快捷方式</span>
            </Button>
            <Button
              size="xs"
              variant="outline"
              data-testid="drawer-open-headless-btn"
              onClick={async () => {
                try {
                  await api.openProfile(profile.id, 'headless');
                  toast.success(`已以 AI 无头后台启动「${profile.config.name}」`);
                } catch (e) {
                  toast.error(String(e));
                }
              }}
            >
              <Ghost className="h-3 w-3" />
              <span>AI 无头启动</span>
            </Button>
            <Button
              size="xs"
              variant="outline"
              data-testid="drawer-open-stealth-btn"
              onClick={async () => {
                try {
                  await api.openProfile(profile.id, 'stealth');
                  toast.success(`已以隐形后台启动「${profile.config.name}」`);
                } catch (e) {
                  toast.error(String(e));
                }
              }}
            >
              <EyeOff className="h-3 w-3" />
              <span>隐形后台启动</span>
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
