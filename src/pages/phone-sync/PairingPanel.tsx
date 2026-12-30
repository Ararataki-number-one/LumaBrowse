import { useEffect, useMemo, useState } from 'react';
import { Check, Copy, QrCode, RefreshCw, ShieldCheck, Smartphone, Wifi, X } from 'lucide-react';
import type { SyncStatusView } from '../../api/types';
import { Badge, Button, Tooltip, toast } from '../../components/ui';
import { cn } from '../../lib/cn';
import { visibleInterval } from '../../runtime/visibleInterval';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { Diagnostics } from '../PhaseFive';
import { extractShortCodeHint, formatCountdown, shortNodeId } from './pairingText';
import { usePairingCopy } from './usePairingCopy';

interface PairingPanelProps {
  syncStatus: SyncStatusView | null;
  syncedCount: number;
}

// Keep the one-second clock local to the badge. The QR image and status
// controls only need to re-render when their own state changes.
function PairingCountdown({ expiresAtSec }: { expiresAtSec: number }) {
  const refreshSyncStatus = useSyncUpdaterStore((s) => s.refreshSyncStatus);
  const [pairRemainingSec, setPairRemainingSec] = useState(0);

  useEffect(() => {
    let notified = false;
    const update = () => {
      const rem = Math.max(0, expiresAtSec - Math.floor(Date.now() / 1000));
      setPairRemainingSec(rem);
      if (rem === 0 && !notified) {
        notified = true;
        void refreshSyncStatus();
      }
    };
    update();
    return visibleInterval(update, 1000);
  }, [expiresAtSec, refreshSyncStatus]);

  return (
    <Badge variant={pairRemainingSec <= 60 ? 'warning' : 'accent'} className="tabular-nums">
      剩余 {formatCountdown(pairRemainingSec)}
    </Badge>
  );
}

export function PairingPanel({ syncStatus, syncedCount }: PairingPanelProps) {
  const syncLoading = useSyncUpdaterStore((s) => s.syncLoading);
  const refreshSyncStatus = useSyncUpdaterStore((s) => s.refreshSyncStatus);
  const startPairing = useSyncUpdaterStore((s) => s.startPairing);
  const cancelPairing = useSyncUpdaterStore((s) => s.cancelPairing);
  const setActivePairRequest = useSyncUpdaterStore((s) => s.setActivePairRequest);
  const [pairBusy, setPairBusy] = useState(false);
  const { copiedNodeId, copiedUri, handleCopyText } = usePairingCopy();
  const activePairing = syncStatus?.activePairing ?? null;

  const qrImgSrc = useMemo(() => {
    if (!activePairing?.qrSvg) return '';
    return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(activePairing.qrSvg)}`;
  }, [activePairing?.qrSvg]);

  const handleStartPairing = async () => {
    setPairBusy(true);
    try {
      await startPairing();
      toast.success('已生成 5 分钟有效配对二维码，请使用 PocketChat 扫码连接');
    } catch (e) {
      toast.error(`生成配对二维码失败：${String(e)}`);
    } finally {
      setPairBusy(false);
    }
  };

  const handleCancelPairing = async () => {
    setPairBusy(true);
    try {
      await cancelPairing();
      toast.info('已取消当前配对会话');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setPairBusy(false);
    }
  };

  const isRunning = Boolean(syncStatus?.running);
  const directCount = syncStatus?.directAddrs.length ?? 0;
  const hasRelay = Boolean(syncStatus?.relayUrl);
  const trustedPeers = syncStatus?.trustedPeers ?? [];
  const pendingRequests = syncStatus?.pendingPairRequests ?? [];

  return (
    <>
      {/* Top Status Hero Card (Single Primary CTA) */}
      <section
        data-testid="phone-sync-hero"
        className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3"
      >
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0 flex-1 flex flex-col gap-1.5">
            <div className="flex flex-wrap items-center gap-2">
              <span className="inline-flex h-8 w-8 items-center justify-center rounded-[9px] bg-accent-soft text-accent border border-accent/20 shrink-0">
                <Smartphone className="h-4 w-4" />
              </span>
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <h1 className="m-0 text-[15.5px] font-semibold text-ink tracking-[-0.015em]">
                    手机互联 · LumaPocket Sync v2.0
                  </h1>
                  <Badge variant={isRunning ? 'success' : 'warning'} data-testid="sync-node-status-badge">
                    <span
                      className={cn(
                        'h-1.5 w-1.5 rounded-full',
                        isRunning ? 'bg-success' : 'bg-warning'
                      )}
                    />
                    <span>{isRunning ? 'Iroh QUIC · 端到端加密' : '正在启动节点...'}</span>
                  </Badge>
                  <Diagnostics />
                </div>
                <p className="m-0 mt-0.5 text-[12px] text-ink-muted">
                  与 Android 端 PocketChat「电脑互通」栏建立 Ed25519 公钥直连，支持同 IP 加密代理隧道与防撞号无缝接力。
                </p>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2 pt-1">
              <Tooltip content="点击复制本机 Ed25519 NodeId 公钥标识">
                <button
                  type="button"
                  data-testid="sync-node-id"
                  disabled={!syncStatus?.nodeId}
                  onClick={() =>
                    syncStatus?.nodeId &&
                    void handleCopyText(syncStatus.nodeId, 'node', '已复制本机 NodeId 公钥标识')
                  }
                  className="inline-flex items-center gap-1.5 rounded-[7px] border border-hairline bg-subtle px-2.5 py-1 text-[11.5px] text-ink-secondary hover:border-strong hover:text-ink transition-colors cursor-pointer"
                >
                  <ShieldCheck className="h-3.5 w-3.5 text-success shrink-0" />
                  <span className="text-ink-muted">设备 ID</span>
                  <code className="font-mono text-[11px] font-medium text-ink tabular-nums">
                    {shortNodeId(syncStatus?.nodeId || '')}
                  </code>
                  {copiedNodeId ? (
                    <Check className="h-3 w-3 text-success shrink-0" />
                  ) : (
                    <Copy className="h-3 w-3 text-ink-muted shrink-0" />
                  )}
                </button>
              </Tooltip>

              <Badge variant="default" className="tabular-nums py-1">
                <Wifi className="h-3 w-3 text-accent" />
                <span>
                  {directCount > 0 ? `局域网直连 ${directCount} 端点` : '局域网 mDNS 待命'}
                  {hasRelay ? ' · 外网 Relay 打洞就绪' : ' · 本地隔离模式'}
                </span>
              </Badge>

              <Badge variant="default" className="tabular-nums py-1">
                <span>已配对 {trustedPeers.length} 台</span>
                <span className="opacity-40">·</span>
                <span>已同步环境 {syncedCount} 个</span>
              </Badge>
            </div>
          </div>

          <div className="flex items-center gap-1.5 shrink-0">
            <Tooltip content="刷新互联节点状态">
              <Button
                size="icon-sm"
                variant="outline"
                aria-label="刷新互联状态"
                loading={syncLoading}
                onClick={() => void refreshSyncStatus()}
              >
                {!syncLoading && <RefreshCw className="h-3.5 w-3.5" />}
              </Button>
            </Tooltip>
            {activePairing ? (
              <Button
                size="sm"
                variant="outline"
                data-testid="sync-cancel-pair-btn"
                loading={pairBusy}
                onClick={() => void handleCancelPairing()}
              >
                <X className="h-3.5 w-3.5" />
                <span>取消配对</span>
              </Button>
            ) : (
              <Button
                size="sm"
                variant="primary"
                data-testid="sync-start-pair-btn"
                loading={pairBusy}
                onClick={() => void handleStartPairing()}
              >
                <QrCode className="h-3.5 w-3.5" />
                <span>生成配对二维码</span>
              </Button>
            )}
          </div>
        </div>

        {syncStatus?.lastError && (
          <div className="rounded-[9px] border border-danger/30 bg-danger-soft px-3 py-2 text-[12px] text-danger">
            互联节点提示：{syncStatus.lastError}
          </div>
        )}

        {pendingRequests.length > 0 && (
          <div
            data-testid="sync-pending-request-banner"
            className="flex flex-wrap items-center justify-between gap-2 rounded-[9px] border border-accent/35 bg-accent-soft/65 px-3 py-2 text-[12.5px]"
          >
            <span className="font-medium text-ink">
              收到来自「{pendingRequests[0].deviceName}」的配对确认请求，请核对公钥指纹
            </span>
            <Button
              size="xs"
              variant="soft"
              onClick={() => setActivePairRequest(pendingRequests[0])}
            >
              立即确认
            </Button>
          </div>
        )}
      </section>

      {/* Active QR Pairing Panel (White Quiet-Zone Guaranteed across Dark/Warm/Solid themes) */}
      {activePairing && (
        <section
          data-testid="sync-qr-panel"
          className="rounded-[12px] border border-accent/30 bg-canvas p-3.5 grid grid-cols-1 md:grid-cols-[204px_1fr] gap-4 items-center"
        >
          <div className="flex flex-col items-center gap-1.5">
            <div
              data-testid="sync-qr-quiet-zone"
              className="rounded-[11px] bg-white p-3 border border-black/10 shadow-[0_2px_10px_rgba(0,0,0,0.08)]"
            >
              {qrImgSrc ? (
                <img
                  src={qrImgSrc}
                  alt="LumaPocket 手机互联配对二维码"
                  data-testid="sync-qr-svg-img"
                  width={168}
                  height={168}
                  className="block h-[168px] w-[168px] select-none"
                />
              ) : (
                <div className="flex h-[168px] w-[168px] items-center justify-center text-[12px] text-slate-500">
                  二维码生成中...
                </div>
              )}
            </div>
            <span className="text-[11px] text-ink-muted tabular-nums">
              纯本地矢量生成 · 零外部服务器
            </span>
          </div>

          <div className="flex flex-col gap-2.5 min-w-0">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <span className="text-[14.5px] font-semibold text-ink">
                  使用 PocketChat 扫码建立端到端信任
                </span>
                <PairingCountdown expiresAtSec={activePairing.expiresAtSec} />
              </div>
              <Button
                size="xs"
                variant="outline"
                data-testid="sync-copy-uri-btn"
                onClick={() =>
                  void handleCopyText(
                    activePairing.uri,
                    'uri',
                    '已复制 lumapocket://pair/v2 配对链接'
                  )
                }
              >
                {copiedUri ? <Check className="h-3 w-3 text-success" /> : <Copy className="h-3 w-3" />}
                <span>{copiedUri ? '已复制链接' : '复制配对链接'}</span>
              </Button>
            </div>

            <div className="rounded-[9px] border border-hairline bg-subtle/75 px-3 py-2 flex flex-wrap items-center justify-between gap-2 text-[12px]">
              <span className="text-ink-muted">一次性配对校验码</span>
              <code
                data-testid="sync-pair-code-hint"
                className="font-mono text-[12px] font-semibold tracking-wider text-ink tabular-nums"
              >
                {extractShortCodeHint(activePairing.uri)}
              </code>
            </div>

            <ol className="m-0 p-0 list-none flex flex-col gap-1.5 text-[12.5px] text-ink-secondary leading-relaxed">
              <li className="flex items-start gap-2">
                <span className="mt-0.5 inline-flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-full bg-accent-soft text-[11px] font-semibold text-accent tabular-nums">
                  1
                </span>
                <span>
                  打开手机端 <strong className="text-ink">PocketChat → 环境 → 电脑互通</strong>
                </span>
              </li>
              <li className="flex items-start gap-2">
                <span className="mt-0.5 inline-flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-full bg-accent-soft text-[11px] font-semibold text-accent tabular-nums">
                  2
                </span>
                <span>
                  点击<strong className="text-ink">「扫码连接电脑」</strong>对准左侧二维码扫描
                </span>
              </li>
              <li className="flex items-start gap-2">
                <span className="mt-0.5 inline-flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-full bg-accent-soft text-[11px] font-semibold text-accent tabular-nums">
                  3
                </span>
                <span>
                  本机将弹出 <strong className="text-ink">Ed25519 公钥确认弹窗</strong>，点击「信任并配对」即永久完成授权
                </span>
              </li>
            </ol>

            <div className="text-[11.5px] text-ink-muted">
              安全机制：未配对设备仅可触达 <code>/lumapocket/pair/1</code>，其余 RPC 与代理隧道通道均在握手层按公钥严格拦截。
            </div>
          </div>
        </section>
      )}
    </>
  );
}
