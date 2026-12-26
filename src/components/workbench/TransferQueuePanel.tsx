import React, { useMemo, useState } from 'react';
import {
  Cloud,
  Film,
  FolderOpen,
  HardDrive,
  RefreshCw,
  Smartphone,
  Trash2,
  X,
} from 'lucide-react';
import type { TransferRecord, TrustedPeer } from '../../api/types';
import { cn } from '../../lib/cn';
import { useAppStore } from '../../store/useAppStore';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { useWorkbenchStore } from '../../store/useWorkbenchStore';
import { formatBytes, formatDisplayPath } from '../../utils/pathDisplay';
import { Badge, Button, SegmentedTabs, Tooltip, toast } from '../ui';

export function getTransferCategory(rec: TransferRecord): 'video' | 'cloud' | 'airdrop' {
  if (
    rec.id.startsWith('tr-airdrop-') ||
    rec.quality === '隔空快传' ||
    rec.url.startsWith('iroh-blob://')
  ) {
    return 'airdrop';
  }
  return rec.source === 'cloud' ? 'cloud' : 'video';
}

type TransferFilter = 'all' | ReturnType<typeof getTransferCategory>;

export interface TransferQueuePanelProps {
  defaultFilter?: TransferFilter;
  compact?: boolean;
  hideTitle?: boolean;
  className?: string;
}

const EMPTY_PEERS: TrustedPeer[] = [];

const STATUS_META: Record<
  string,
  { label: string; variant: 'accent' | 'success' | 'danger' | 'warning' | 'default' }
> = {
  queued: { label: '排队中', variant: 'default' },
  running: { label: '下载中', variant: 'accent' },
  completed: { label: '已完成', variant: 'success' },
  failed: { label: '失败', variant: 'danger' },
  cancelled: { label: '已取消', variant: 'warning' },
};

export const TransferQueuePanel: React.FC<TransferQueuePanelProps> = ({
  defaultFilter = 'all',
  compact = false,
  hideTitle = false,
  className,
}) => {
  const overview = useWorkbenchStore((s) => s.overview);
  const cancelTransfer = useWorkbenchStore((s) => s.cancelTransfer);
  const retryTransfer = useWorkbenchStore((s) => s.retryTransfer);
  const removeTransfer = useWorkbenchStore((s) => s.removeTransfer);
  const clearFinishedTransfers = useWorkbenchStore((s) => s.clearFinishedTransfers);
  const openTransferLocation = useWorkbenchStore((s) => s.openTransferLocation);
  const setSpace = useAppStore((s) => s.setSpace);
  const setPage = useAppStore((s) => s.setPage);
  const trustedPeers = useSyncUpdaterStore((s) => s.syncStatus?.trustedPeers ?? EMPTY_PEERS);
  const sendFileToPeer = useSyncUpdaterStore((s) => s.sendFileToPeer);

  const [filter, setFilter] = useState<TransferFilter>(defaultFilter);
  const [sendingId, setSendingId] = useState<string | null>(null);

  const handleSendToPhone = async (rec: TransferRecord) => {
    if (!rec.outputPath) {
      toast.warning('该传输记录缺少本地文件路径');
      return;
    }
    const primaryPeer = trustedPeers[0];
    if (!primaryPeer) {
      toast.info('尚未配对手机设备，已为您前往「手机互联」扫码连接');
      setSpace('browser');
      setPage('phone-sync');
      return;
    }
    setSendingId(rec.id);
    try {
      const scope = rec.syncUuid?.trim() ? rec.syncUuid.trim() : 'workbench';
      const res = await sendFileToPeer(rec.outputPath, primaryPeer.nodeId, scope);
      toast.success(`已隔空快传至「${primaryPeer.name}」：${res.fileName}`);
    } catch (e) {
      toast.error(`发送到手机失败：${String(e)}`);
    } finally {
      setSendingId(null);
    }
  };

  const transfers = overview?.transfers ?? [];
  const filtered = useMemo(() => {
    if (filter === 'all') return transfers;
    return transfers.filter((t) => getTransferCategory(t) === filter);
  }, [filter, transfers]);

  const counts = useMemo(() => {
    let active = 0;
    let finished = 0;
    const categories = { video: 0, cloud: 0, airdrop: 0 };
    for (const t of transfers) {
      if (t.status === 'running' || t.status === 'queued') active += 1;
      else finished += 1;
      categories[getTransferCategory(t)] += 1;
    }
    return { active, finished, ...categories, total: transfers.length };
  }, [transfers]);

  const handleClearFinished = async () => {
    try {
      const removed = await clearFinishedTransfers();
      if (removed > 0) toast.success(`已清理 ${removed} 条已结束的传输记录`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const renderRow = (rec: TransferRecord) => {
    const category = getTransferCategory(rec);
    const isCloud = category === 'cloud';
    const isAirDrop = category === 'airdrop';
    const isRemoteDownload = !isAirDrop && Boolean(rec.syncUuid && rec.syncUuid.trim().length > 0);
    const isRunning = rec.status === 'running' || rec.status === 'queued';
    const isCompleted = rec.status === 'completed';
    const canRetry = rec.status === 'failed' || rec.status === 'cancelled';
    const st = STATUS_META[rec.status] ?? { label: rec.status, variant: 'default' as const };
    const pct = Math.max(0, Math.min(100, Number.isFinite(rec.percent) ? rec.percent : 0));

    return (
      <div
        key={rec.id}
        data-testid={`transfer-row-${rec.id}`}
        data-transfer-status={rec.status}
        className={cn(
          'rounded-[10px] border border-hairline bg-canvas px-3.5 py-2.5 transition-colors',
          'hover:border-strong flex flex-col gap-2'
        )}
      >
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-start gap-2.5 min-w-0 flex-1">
            <span
              className={cn(
                'mt-0.5 inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] border',
                isCloud
                  ? 'bg-success-soft/80 border-success/25 text-success'
                  : 'bg-accent-soft border-accent/25 text-accent'
              )}
            >
              {isAirDrop ? (
                <Smartphone className="h-3.5 w-3.5" />
              ) : isCloud ? (
                <Cloud className="h-3.5 w-3.5" />
              ) : (
                <Film className="h-3.5 w-3.5" />
              )}
            </span>
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-1.5 flex-wrap">
                <span className="truncate text-[13px] font-medium text-ink max-w-[420px]">
                  {rec.title || rec.fileName || rec.url}
                </span>
                <Badge variant={st.variant}>{st.label}</Badge>
                {isAirDrop && (
                  <Badge variant="accent" data-testid={`transfer-origin-airdrop-${rec.id}`}>
                    <Smartphone className="h-2.5 w-2.5" />
                    <span>隔空快传</span>
                  </Badge>
                )}
                {isRemoteDownload && (
                  <Badge variant="accent" data-testid={`transfer-origin-remote-${rec.id}`}>
                    <Smartphone className="h-2.5 w-2.5" />
                    <span>手机代下</span>
                  </Badge>
                )}
                {rec.quality && rec.quality !== '隔空快传' && (
                  <Badge variant="default">{rec.quality}</Badge>
                )}
              </div>
              <div className="mt-0.5 flex items-center gap-2 text-[11.5px] text-ink-muted flex-wrap tabular-nums">
                <span>{rec.profileName || '本机网络（系统代理）'}</span>
                <span>·</span>
                <span>
                  {formatBytes(rec.downloadedBytes)}
                  {rec.totalBytes ? ` / ${formatBytes(rec.totalBytes)}` : ''}
                </span>
                {isRunning && rec.speedText && (
                  <>
                    <span>·</span>
                    <span className="text-accent font-medium">{rec.speedText}</span>
                  </>
                )}
                {isRunning && rec.etaText && (
                  <>
                    <span>·</span>
                    <span>剩余 {rec.etaText}</span>
                  </>
                )}
                {!compact && rec.saveDir && (
                  <>
                    <span>·</span>
                    <span className="truncate max-w-[220px]">{formatDisplayPath(rec.saveDir)}</span>
                  </>
                )}
              </div>
              {rec.error && rec.status !== 'completed' && (
                <div className="mt-1 text-[11.5px] text-danger break-words">{rec.error}</div>
              )}
            </div>
          </div>

          <div className="flex items-center gap-1 shrink-0">
            {isRunning && (
              <Tooltip content="取消下载">
                <Button
                  size="xs"
                  variant="danger-outline"
                  data-testid={`transfer-cancel-${rec.id}`}
                  onClick={() =>
                    void cancelTransfer(rec.id).catch((e) => toast.error(String(e)))
                  }
                >
                  <X className="h-3 w-3" />
                  <span>取消</span>
                </Button>
              </Tooltip>
            )}
            {canRetry && (
              <Tooltip content="重试下载">
                <Button
                  size="xs"
                  variant="outline"
                  data-testid={`transfer-retry-${rec.id}`}
                  onClick={() =>
                    void retryTransfer(rec.id).catch((e) => toast.error(String(e)))
                  }
                >
                  <RefreshCw className="h-3 w-3" />
                  <span>重试</span>
                </Button>
              </Tooltip>
            )}
            {isCompleted && rec.outputPath && (
              <Tooltip
                content={
                  trustedPeers.length > 0
                    ? `通过 Iroh 隔空快传发往手机「${trustedPeers[0].name}」`
                    : '尚未配对手机 · 点击前往手机互联扫码连接'
                }
              >
                <Button
                  size="xs"
                  variant="soft"
                  loading={sendingId === rec.id}
                  data-testid={`transfer-send-phone-${rec.id}`}
                  onClick={() => void handleSendToPhone(rec)}
                >
                  {sendingId !== rec.id && <Smartphone className="h-3 w-3" />}
                  <span>发到手机</span>
                </Button>
              </Tooltip>
            )}
            {isCompleted && (
              <Tooltip content="打开所在文件夹">
                <Button
                  size="xs"
                  variant="outline"
                  data-testid={`transfer-open-${rec.id}`}
                  onClick={() =>
                    void openTransferLocation(rec.id).catch((e) => toast.error(String(e)))
                  }
                >
                  <FolderOpen className="h-3 w-3" />
                  <span>打开目录</span>
                </Button>
              </Tooltip>
            )}
            {!isRunning && (
              <Tooltip content="移除记录">
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label="移除传输记录"
                  onClick={() =>
                    void removeTransfer(rec.id).catch((e) => toast.error(String(e)))
                  }
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </Button>
              </Tooltip>
            )}
          </div>
        </div>

        {(isRunning || isCompleted) && (
          <div className="flex items-center gap-2.5">
            <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-subtle">
              <div
                className={cn(
                  'h-full rounded-full transition-[width] duration-200',
                  isCompleted ? 'bg-success' : 'bg-accent'
                )}
                style={{ width: `${isCompleted ? 100 : Math.max(pct, 2)}%` }}
              />
            </div>
            <span className="w-[42px] text-right text-[11px] font-medium tabular-nums text-ink-secondary">
              {isCompleted ? '100%' : `${pct.toFixed(0)}%`}
            </span>
          </div>
        )}
      </div>
    );
  };

  return (
    <section
      data-testid="transfer-queue-panel"
      className={cn(
        'rounded-[12px] border border-hairline bg-subtle/45 p-3.5 flex flex-col gap-3',
        className
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2.5 flex-wrap">
          {!hideTitle && (
            <div className="flex items-center gap-1.5">
              <HardDrive className="h-4 w-4 text-accent" />
              <h3 className="m-0 text-[13.5px] font-semibold text-ink">统一传输队列</h3>
            </div>
          )}
          {counts.active > 0 && (
            <Badge variant="accent" className="tabular-nums">
              {counts.active} 进行中
            </Badge>
          )}
          <SegmentedTabs
            aria-label="传输来源筛选"
            value={filter}
            onValueChange={(v) => setFilter(v as TransferFilter)}
            items={[
              { value: 'all', label: '全部传输', badge: counts.total },
              { value: 'video', label: '视频下载', badge: counts.video },
              { value: 'cloud', label: '网盘下载', badge: counts.cloud },
              { value: 'airdrop', label: '手机快传', badge: counts.airdrop },
            ]}
          />
        </div>
        <div className="flex items-center gap-2">
          {overview?.downloadDir && (
            <span className="hidden sm:inline-flex items-center gap-1 rounded-[6px] bg-canvas border border-hairline px-2 py-0.5 text-[11px] text-ink-muted">
              <FolderOpen className="h-3 w-3 shrink-0" />
              <span className="truncate max-w-[180px]">
                {formatDisplayPath(overview.downloadDir)}
              </span>
            </span>
          )}
          {counts.finished > 0 && (
            <Button
              size="xs"
              variant="outline"
              data-testid="transfer-clear-finished-btn"
              onClick={() => void handleClearFinished()}
            >
              <Trash2 className="h-3 w-3" />
              <span>清理已完成</span>
            </Button>
          )}
        </div>
      </div>

      {filtered.length === 0 ? (
        <div className="rounded-[9px] border border-dashed border-strong/50 bg-canvas/70 px-4 py-6 text-center text-[12px] text-ink-muted">
          当前筛选下暂无传输任务 — 可在「视频下载」或「网盘下载」中发起任务，进度与历史将统一在此管理。
        </div>
      ) : (
        <div className="flex flex-col gap-2">{filtered.map(renderRow)}</div>
      )}
    </section>
  );
};
