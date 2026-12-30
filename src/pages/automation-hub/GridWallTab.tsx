import { guardAction } from '../../runtime/actions';
import { Eye, Monitor, Moon, RefreshCw, Square } from 'lucide-react';
import { api } from '../../api/client';
import { flagshipApi, type GridWallTile } from '../../api/flagshipClient';
import { Badge, Button, Switch, toast } from '../../components/ui';
import { formatBytes, formatProfileCode } from '../../theme/tokens';

interface GridWallProps {
  tiles: GridWallTile[];
  gridBusy: boolean;
  autoRefreshGrid: boolean;
  setAutoRefreshGrid: (enabled: boolean) => void;
  refreshGrid: () => Promise<void>;
  refreshState: () => Promise<void>;
  setObserverProfileId: (id: number) => void;
}

export function GridWallTab({
  tiles,
  gridBusy,
  autoRefreshGrid,
  setAutoRefreshGrid,
  refreshGrid,
  refreshState,
  setObserverProfileId,
}: GridWallProps) {
  return (
    <section data-testid="ai-grid-wall-panel" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[12.5px] text-ink-secondary">
          同时俯瞰所有运行中的普通、AI 无头与隐形后台窗口（支持 Chromium CDP 与 Servo WebDriver），点击任意画面立即人工接管。
        </span>
        <div className="flex items-center gap-2">
          <label className="flex items-center gap-1.5 text-[12px] text-ink cursor-pointer">
            <Switch
              size="sm"
              aria-label="自动刷新监控墙"
              checked={autoRefreshGrid}
              onCheckedChange={setAutoRefreshGrid}
            />
            <span>3.5s 自动刷新</span>
          </label>
          <Button
            size="xs"
            variant="outline"
            data-testid="grid-wall-refresh-btn"
            loading={gridBusy}
            onClick={() => void refreshGrid()}
          >
            <RefreshCw className="h-3 w-3" />
            <span>刷新全部画面</span>
          </Button>
        </div>
      </div>

      {tiles.length === 0 ? (
        <div className="rounded-[12px] border border-hairline bg-canvas p-8 text-center text-[12.5px] text-ink-muted">
          当前没有运行中的浏览器窗口。先在「浏览器窗口」以普通、AI 无头或隐形后台模式启动任意窗口后，即可在此一屏监控全部实时画面。
        </div>
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          {tiles.map((tile) => {
            const mime = tile.format === 'png' ? 'image/png' : 'image/jpeg';
            return (
              <div
                key={tile.profileId}
                data-testid={`grid-tile-${tile.profileId}`}
                className="rounded-[12px] border border-hairline bg-canvas overflow-hidden flex flex-col"
              >
                <div className="flex items-center justify-between gap-2 border-b border-hairline bg-subtle/60 px-3 py-2">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <span className="tabular-nums text-[11px] font-semibold text-accent">
                      {formatProfileCode(tile.profileId)}
                    </span>
                    <span className="truncate text-[12.5px] font-semibold text-ink">
                      {tile.profileName}
                    </span>
                    <Badge
                      variant={
                        tile.launchMode === 'headless'
                          ? 'accent'
                          : tile.launchMode === 'stealth'
                            ? 'warning'
                            : 'success'
                      }
                    >
                      {tile.launchMode === 'headless'
                        ? 'AI 无头'
                        : tile.launchMode === 'stealth'
                          ? '隐形'
                          : '可见'}
                    </Badge>
                  </div>
                  <span className="tabular-nums text-[11px] text-ink-muted shrink-0">
                    {formatBytes(tile.privateBytes)} · {tile.processCount}P
                  </span>
                </div>

                <div
                  style={{ height: 220, background: '#0c0e14' }}
                  className="relative flex items-center justify-center overflow-hidden cursor-pointer"
                  onClick={() => setObserverProfileId(tile.profileId)}
                >
                  {tile.imageBase64 ? (
                    <img
                      src={`data:${mime};base64,${tile.imageBase64}`}
                      alt={tile.title || tile.profileName}
                      className="max-h-full max-w-full object-contain"
                    />
                  ) : (
                    <span className="text-[11.5px] text-ink-muted px-3 text-center">
                      {tile.error || '等待渲染首帧...'}
                    </span>
                  )}
                </div>

                <div className="flex items-center justify-between gap-2 px-3 py-2 border-t border-hairline">
                  <span className="truncate text-[11px] font-mono text-ink-muted flex-1">
                    {tile.url || tile.title || 'about:blank'}
                  </span>
                  <div className="flex items-center gap-1 shrink-0">
                    <Button
                      size="xs"
                      variant="primary"
                      onClick={() => setObserverProfileId(tile.profileId)}
                    >
                      <Eye className="h-3 w-3" />
                      <span>接管</span>
                    </Button>
                    {tile.launchMode !== 'visible' && (
                      <Button
                        size="icon-xs"
                        variant="outline"
                        aria-label="切为可见"
                        onClick={guardAction(async () => {
                          await api.switchProfileMode(tile.profileId, 'visible');
                          void refreshGrid();
                        })}
                      >
                        <Monitor className="h-3 w-3" />
                      </Button>
                    )}
                    <Button
                      size="icon-xs"
                      variant="outline"
                      aria-label="休眠释放内存"
                      onClick={guardAction(async () => {
                        await flagshipApi.hibernateProfile(tile.profileId, 'grid-wall');
                        await refreshState();
                        void refreshGrid();
                        toast.success(`已休眠「${tile.profileName}」并释放内存`);
                      })}
                    >
                      <Moon className="h-3 w-3" />
                    </Button>
                    <Button
                      size="icon-xs"
                      variant="ghost"
                      aria-label="关闭窗口"
                      className="text-danger"
                      onClick={guardAction(async () => {
                        await api.closeProfile(tile.profileId);
                        void refreshGrid();
                      })}
                    >
                      <Square className="h-3 w-3" />
                    </Button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
