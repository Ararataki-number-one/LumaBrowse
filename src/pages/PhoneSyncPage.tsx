import { visibleInterval } from '../runtime/visibleInterval';
import { Diagnostics } from './PhaseFive';
import { PhaseThree } from './PhaseThree';
import React, { useEffect, useMemo, useState } from 'react';
import {
  ArrowRightLeft,
  Check,
  Copy,
  Download,
  ExternalLink,
  FileLock2,
  FileText,
  Globe,
  Inbox,
  LayoutDashboard,
  Link2,
  MonitorSmartphone,
  QrCode,
  RefreshCw,
  Search,
  Send,
  ShieldCheck,
  Smartphone,
  StickyNote,
  Trash2,
  Tv,
  Wifi,
  X,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type { InboxItem, ProfileView } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';
import { formatProfileCode, formatShortTime } from '../theme/tokens';
import { Badge, Button, Input, Select, Switch, Tooltip, toast } from '../components/ui';

function shortNodeId(id: string): string {
  const s = (id || '').trim();
  if (!s) return '正在初始化...';
  if (s.length <= 20) return s;
  return `${s.slice(0, 10)}···${s.slice(-8)}`;
}

function formatCountdown(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`;
}

function extractShortCodeHint(uri: string): string {
  try {
    const u = new URL(uri);
    const code = u.searchParams.get('code') || '';
    if (code.length >= 8) {
      return `${code.slice(0, 4).toUpperCase()} · · · ${code.slice(-4).toUpperCase()}`;
    }
  } catch {
    // ignore
  }
  return '一次性加密配对码';
}

export const PhoneSyncPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const refreshState = useAppStore((s) => s.refreshState);
  const setPage = useAppStore((s) => s.setPage);
  const setSpace = useAppStore((s) => s.setSpace);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);
  const setCommandPaletteOpen = useAppStore((s) => s.setCommandPaletteOpen);

  const syncStatus = useSyncUpdaterStore((s) => s.syncStatus);
  const syncLoading = useSyncUpdaterStore((s) => s.syncLoading);
  const inboxItems = useSyncUpdaterStore((s) => s.inboxItems);
  const syncingWorkbench = useSyncUpdaterStore((s) => s.syncingWorkbench);
  const refreshSyncStatus = useSyncUpdaterStore((s) => s.refreshSyncStatus);
  const refreshInbox = useSyncUpdaterStore((s) => s.refreshInbox);
  const dismissInboxItem = useSyncUpdaterStore((s) => s.dismissInboxItem);
  const sendInboxToPeer = useSyncUpdaterStore((s) => s.sendInboxToPeer);
  const syncWorkbenchWithPeer = useSyncUpdaterStore((s) => s.syncWorkbenchWithPeer);
  const startPairing = useSyncUpdaterStore((s) => s.startPairing);
  const cancelPairing = useSyncUpdaterStore((s) => s.cancelPairing);
  const removeTrustedPeer = useSyncUpdaterStore((s) => s.removeTrustedPeer);
  const setActivePairRequest = useSyncUpdaterStore((s) => s.setActivePairRequest);

  const [pairBusy, setPairBusy] = useState(false);
  const [removingNodeId, setRemovingNodeId] = useState<string | null>(null);
  const [togglingProfileId, setTogglingProfileId] = useState<number | null>(null);
  const [profileSearch, setProfileSearch] = useState('');
  const [copiedNodeId, setCopiedNodeId] = useState(false);
  const [copiedUri, setCopiedUri] = useState(false);
  const [pairRemainingSec, setPairRemainingSec] = useState(0);
  const [inboxSendScope, setInboxSendScope] = useState('clipboard');
  const [inboxSendContent, setInboxSendContent] = useState('');
  const [inboxSending, setInboxSending] = useState(false);

  useEffect(() => {
    void refreshSyncStatus();
    void refreshInbox();
  }, [refreshInbox, refreshSyncStatus]);

  const activePairing = syncStatus?.activePairing ?? null;

  useEffect(() => {
    if (!activePairing) {
      setPairRemainingSec(0);
      return;
    }
    const update = () => {
      const rem = Math.max(0, activePairing.expiresAtSec - Math.floor(Date.now() / 1000));
      setPairRemainingSec(rem);
      if (rem === 0) {
        void refreshSyncStatus();
      }
    };
    update();
    const timer = visibleInterval(update, 1000);
    return () => timer();
  }, [activePairing, refreshSyncStatus]);

  const qrImgSrc = useMemo(() => {
    if (!activePairing?.qrSvg) return '';
    return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(activePairing.qrSvg)}`;
  }, [activePairing?.qrSvg]);

  const activeProfiles = useMemo(
    () => (bootstrap?.profiles ?? []).filter((p) => !p.archived && p.trashed === 0),
    [bootstrap?.profiles]
  );

  const syncedCount = useMemo(
    () => activeProfiles.filter((p) => p.syncToPhone).length,
    [activeProfiles]
  );

  const filteredProfiles = useMemo(() => {
    const q = profileSearch.trim().toLowerCase();
    if (!q) return activeProfiles;
    return activeProfiles.filter(
      (p) =>
        p.config.name.toLowerCase().includes(q) ||
        formatProfileCode(p.id).toLowerCase().includes(q) ||
        (p.config.group || '').toLowerCase().includes(q) ||
        (p.proxyDisplay || '').toLowerCase().includes(q)
    );
  }, [activeProfiles, profileSearch]);

  const handleCopyText = async (text: string, which: 'node' | 'uri', okMsg: string) => {
    if (!text) return;
    try {
      if (isTauriRuntime()) {
        await api.copyToClipboard(text);
      } else if (navigator.clipboard) {
        await navigator.clipboard.writeText(text);
      }
      if (which === 'node') {
        setCopiedNodeId(true);
        window.setTimeout(() => setCopiedNodeId(false), 1600);
      } else {
        setCopiedUri(true);
        window.setTimeout(() => setCopiedUri(false), 1600);
      }
      toast.success(okMsg);
    } catch (e) {
      toast.error(String(e));
    }
  };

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

  const handleRemovePeer = async (nodeId: string, name: string) => {
    setRemovingNodeId(nodeId);
    try {
      await removeTrustedPeer(nodeId);
      toast.success(`已撤销「${name}」的信任授权`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setRemovingNodeId(null);
    }
  };

  const handleToggleProfileSync = async (p: ProfileView, enabled: boolean) => {
    setTogglingProfileId(p.id);
    try {
      await api.syncSetProfileEnabled(p.id, enabled);
      await Promise.all([refreshState(), refreshSyncStatus()]);
      toast.success(
        enabled
          ? `「${p.config.name}」已开启同步至手机「电脑互通」`
          : `「${p.config.name}」已取消手机互通同步`
      );
    } catch (e) {
      toast.error(String(e));
    } finally {
      setTogglingProfileId(null);
    }
  };

  const isRunning = Boolean(syncStatus?.running);
  const directCount = syncStatus?.directAddrs.length ?? 0;
  const hasRelay = Boolean(syncStatus?.relayUrl);
  const trustedPeers = syncStatus?.trustedPeers ?? [];
  const primaryPeer = trustedPeers[0] ?? null;
  const pendingRequests = syncStatus?.pendingPairRequests ?? [];

  const syncedProfiles = useMemo(
    () => activeProfiles.filter((p) => p.syncToPhone),
    [activeProfiles]
  );

  const inboxScopeOptions = useMemo(
    () => [
      { value: 'clipboard', label: '剪贴板雷达（通用）' },
      ...syncedProfiles.map((p) => ({
        value: p.syncUuid,
        label: `定向 · ${p.config.name}`,
      })),
    ],
    [syncedProfiles]
  );

  const handleSyncWorkbenchNow = async () => {
    if (!primaryPeer) {
      toast.info('请先扫码配对一台手机设备后再同步工作台');
      return;
    }
    try {
      const res = await syncWorkbenchWithPeer(primaryPeer.nodeId);
      toast.success(
        `已完成 Bento 工作台双向同步（便签 ${res.stats.memosMerged} · 网盘收藏 ${res.stats.bookmarksMerged} · 工具卡 ${res.stats.toolsMerged}）`
      );
    } catch (e) {
      toast.error(`同步工作台失败：${String(e)}`);
    }
  };

  const handleSendInbox = async () => {
    const clean = inboxSendContent.trim();
    if (!clean) {
      toast.warning('请输入要发送到手机的链接或文本');
      return;
    }
    if (!primaryPeer) {
      toast.info('请先配对手机设备后再投送');
      return;
    }
    const kind = /^https?:\/\//i.test(clean) ? 'url' : 'text';
    setInboxSending(true);
    try {
      await sendInboxToPeer(
        primaryPeer.nodeId,
        inboxSendScope,
        kind,
        clean,
        kind === 'url' ? '电脑定向发来的链接' : '电脑发来的文本'
      );
      setInboxSendContent('');
      toast.success(
        inboxSendScope === 'clipboard'
          ? `已投送至「${primaryPeer.name}」剪贴板雷达`
          : `已定向投送至手机对应隔离环境（防串号隔离）`
      );
    } catch (e) {
      toast.error(`投送失败：${String(e)}`);
    } finally {
      setInboxSending(false);
    }
  };

  const handleOpenInboxItem = async (item: InboxItem) => {
    const targetProfileId =
      item.profileId ??
      activeProfiles.find((p) => p.syncUuid === item.scope)?.id ??
      0;
    try {
      await api.openWorkbenchPluginUrl(item.content, targetProfileId);
      toast.success(
        item.profileName
          ? `已在隔离环境「${item.profileName}」打开链接（未写系统剪贴板）`
          : '已在桌面隔离环境打开链接'
      );
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleCopyInboxItem = async (item: InboxItem) => {
    if (item.scope !== 'clipboard') return;
    try {
      if (isTauriRuntime()) {
        await api.copyToClipboard(item.content);
      } else if (navigator.clipboard) {
        await navigator.clipboard.writeText(item.content);
      }
      toast.success('已复制到系统剪贴板');
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <div data-testid="phone-sync-scroll" className="flex-1 min-h-0 overflow-y-auto px-5 py-3.5">
      <div className="mx-auto flex max-w-[1000px] flex-col gap-3 pb-1">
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
                          isRunning ? 'bg-success' : 'bg-warning animate-pulse'
                        )}
                      />
                      <span>{isRunning ? 'Iroh QUIC · 端到端加密' : '正在启动节点...'}</span>
                    </Badge><Diagnostics/>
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
                  <Badge variant={pairRemainingSec <= 60 ? 'warning' : 'accent'} className="tabular-nums">
                    剩余 {formatCountdown(pairRemainingSec)}
                  </Badge>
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

        {/* Trusted Devices Section */}
        <section
          data-testid="sync-trusted-devices-card"
          className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3"
        >
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <ShieldCheck className="h-4 w-4 text-success shrink-0" />
              <h2 className="m-0 text-[14px] font-semibold text-ink">已信任手机设备</h2>
              <Badge className="tabular-nums">{trustedPeers.length}</Badge>
            </div>
            <span className="text-[11.5px] text-ink-muted">
              本机 DPAPI 加密持久化密钥 · 支持随时一键撤销
            </span>
          </div>

          {trustedPeers.length === 0 ? (
            <div
              data-testid="sync-empty-peers"
              className="flex flex-wrap items-center justify-between gap-2.5 rounded-[9px] border border-dashed border-hairline bg-subtle/45 px-3.5 py-2.5"
            >
              <div className="flex items-center gap-2.5 min-w-0">
                <span className="inline-flex h-7 w-7 items-center justify-center rounded-[7px] bg-canvas border border-hairline text-ink-muted shrink-0">
                  <Smartphone className="h-3.5 w-3.5" />
                </span>
                <div className="min-w-0">
                  <div className="text-[12.5px] font-medium text-ink">尚未配对手机设备</div>
                  <div className="text-[11.5px] text-ink-muted">
                    {activePairing
                      ? '使用上方二维码在手机端 PocketChat 扫码即可建立信任，配对后将显示在此处'
                      : '点击上方「生成配对二维码」，使用 PocketChat 扫码即可在手机端「电脑互通」访问勾选环境与同 IP 出口'}
                  </div>
                </div>
              </div>
            </div>
          ) : (
            <div className="flex flex-col gap-2">
              {trustedPeers.map((peer) => (
                <div
                  key={peer.nodeId}
                  data-testid={`trusted-peer-${peer.nodeId.slice(0, 8)}`}
                  className="flex flex-wrap items-center justify-between gap-3 rounded-[10px] border border-hairline bg-subtle/60 px-3.5 py-2.5"
                >
                  <div className="flex items-center gap-2.5 min-w-0">
                    <span className="inline-flex h-8 w-8 items-center justify-center rounded-[8px] bg-success-soft text-success border border-success/20 shrink-0">
                      <Smartphone className="h-4 w-4" />
                    </span>
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-[13px] font-semibold text-ink truncate">
                          {peer.name}
                        </span>
                        <Badge variant="success" className="text-[10.5px]">
                          <span className="h-1.5 w-1.5 rounded-full bg-success" />
                          <span>已信任</span>
                        </Badge>
                        <Badge className="text-[10.5px]">{peer.platform || 'Android'}</Badge>
                      </div>
                      <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11.5px] text-ink-muted tabular-nums">
                        <code className="font-mono text-[11px]">{shortNodeId(peer.nodeId)}</code>
                        <span>·</span>
                        <span>最近通信 {formatShortTime(Math.floor(peer.lastSeenMs / 1000))}</span>
                      </div>
                    </div>
                  </div>
                  <Button
                    size="xs"
                    variant="danger-outline"
                    loading={removingNodeId === peer.nodeId}
                    onClick={() => void handleRemovePeer(peer.nodeId, peer.name)}
                  >
                    <Trash2 className="h-3 w-3" />
                    <span>撤销信任</span>
                  </Button>
                </div>
              ))}
            </div>
          )}
        </section>

        {/* Workbench Interop & Scoped Anti-Collision Inbox (Phase 2) */}
        <section
          data-testid="phone-sync-workbench-card"
          className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 flex-wrap">
              <Inbox className="h-4 w-4 text-accent shrink-0" />
              <h2 className="m-0 text-[14px] font-semibold text-ink">工作台互通与定向收件箱</h2>
              <Badge variant={inboxItems.length > 0 ? 'accent' : 'default'} className="tabular-nums">
                {inboxItems.length}
              </Badge>
              <span className="text-[11.5px] text-ink-muted">
                内存环形队列 · 防串号定向投送绝不写系统剪贴板
              </span>
            </div>
            <div className="flex items-center gap-1.5 shrink-0">
              {inboxItems.length > 0 && (
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="phone-sync-inbox-clear-btn"
                  onClick={() => void dismissInboxItem('*')}
                >
                  清空全部
                </Button>
              )}
              <Button
                size="xs"
                variant="soft"
                loading={syncingWorkbench}
                data-testid="phone-sync-workbench-btn"
                onClick={() => void handleSyncWorkbenchNow()}
              >
                {!syncingWorkbench && <RefreshCw className="h-3 w-3" />}
                <span>同步工作台便签与收藏</span>
              </Button>
            </div>
          </div>

          {/* Quick Inline Send-to-Phone Bar */}
          <div className="flex flex-wrap items-center gap-2 rounded-[9px] border border-hairline bg-subtle/45 p-2">
            <Select
              size="sm"
              aria-label="选择定向投送范围"
              data-testid="phone-inbox-scope-select"
              className="w-[188px] shrink-0"
              value={inboxSendScope}
              onValueChange={(v) => setInboxSendScope(v || 'clipboard')}
              options={inboxScopeOptions}
            />
            <Input
              size="sm"
              clearable
              containerClassName="flex-1 min-w-[220px]"
              data-testid="phone-inbox-content-input"
              placeholder="定向发送链接（https://...）或短文本到手机..."
              value={inboxSendContent}
              onChange={(e) => setInboxSendContent(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleSendInbox();
              }}
            />
            <Button
              size="sm"
              variant="soft"
              loading={inboxSending}
              disabled={!primaryPeer || !inboxSendContent.trim()}
              data-testid="phone-inbox-send-btn"
              onClick={() => void handleSendInbox()}
            >
              {!inboxSending && <Send className="h-3.5 w-3.5" />}
              <span>发送</span>
            </Button>
          </div>

          {/* Received Inbox List */}
          <div data-testid="phone-sync-inbox-list" className="flex flex-col gap-1.5">
            {inboxItems.length === 0 ? (
              <div className="rounded-[9px] border border-dashed border-hairline bg-subtle/35 px-3.5 py-2.5 text-[12px] text-ink-muted">
                暂未收到手机投送内容 — 手机端发来的定向防串号链接与剪贴板雷达将实时送达此处（仅驻留内存，不落盘）。
              </div>
            ) : (
              inboxItems.map((item) => {
                const isScoped = item.scope !== 'clipboard';
                const isUrl = item.kind === 'url';
                const isTotp = item.kind === 'totp';
                return (
                  <div
                    key={item.id}
                    data-testid={`phone-inbox-item-${item.id}`}
                    data-inbox-scope={isScoped ? 'scoped' : 'clipboard'}
                    className="flex flex-wrap items-center justify-between gap-2.5 rounded-[9px] border border-hairline bg-subtle/50 px-3 py-2"
                  >
                    <div className="flex items-start gap-2 min-w-0 flex-1">
                      <span
                        className={cn(
                          'mt-0.5 inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] border',
                          isScoped
                            ? 'bg-warning-soft/75 border-warning/25 text-warning'
                            : 'bg-canvas border-hairline text-accent'
                        )}
                      >
                        {isUrl ? (
                          <Link2 className="h-3.5 w-3.5" />
                        ) : isTotp ? (
                          <ShieldCheck className="h-3.5 w-3.5" />
                        ) : (
                          <FileText className="h-3.5 w-3.5" />
                        )}
                      </span>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="truncate text-[12.5px] font-semibold text-ink">
                            {item.title}
                          </span>
                          {isScoped ? (
                            <Badge variant="warning" className="text-[10.5px]">
                              防串号定向（未写剪贴板）
                            </Badge>
                          ) : (
                            <Badge variant="default" className="text-[10.5px]">
                              剪贴板雷达
                            </Badge>
                          )}
                          {isScoped && item.profileName && (
                            <Badge variant="accent" className="text-[10.5px]">
                              {item.profileName}
                            </Badge>
                          )}
                        </div>
                        <div className="mt-0.5 truncate text-[11.5px] text-ink-muted font-mono">
                          {isTotp ? '••••••（敏感验证码已掩码保护）' : item.content}
                        </div>
                      </div>
                    </div>

                    <div className="flex items-center gap-1.5 shrink-0">
                      {isUrl && (
                        <Button
                          size="xs"
                          variant="soft"
                          data-testid={`phone-inbox-open-${item.id}`}
                          onClick={() => void handleOpenInboxItem(item)}
                        >
                          <ExternalLink className="h-3 w-3" />
                          <span>{isScoped ? '在对应环境打开' : '打开'}</span>
                        </Button>
                      )}
                      {!isScoped && !isTotp && (
                        <Button
                          size="xs"
                          variant="outline"
                          data-testid={`phone-inbox-copy-${item.id}`}
                          onClick={() => void handleCopyInboxItem(item)}
                        >
                          <Copy className="h-3 w-3" />
                          <span>复制</span>
                        </Button>
                      )}
                      <Button
                        size="xs"
                        variant="ghost"
                        data-testid={`phone-inbox-dismiss-${item.id}`}
                        onClick={() => void dismissInboxItem(item.id)}
                      >
                        <X className="h-3 w-3" />
                        <span>清除</span>
                      </Button>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </section>

        {/* Synced Environments Quick-Toggle List */}
        <section
          data-testid="sync-profiles-card"
          className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <ArrowRightLeft className="h-4 w-4 text-accent shrink-0" />
              <h2 className="m-0 text-[14px] font-semibold text-ink">
                电脑互通环境同步列表
              </h2>
              <Badge variant={syncedCount > 0 ? 'accent' : 'default'} className="tabular-nums">
                已开启 {syncedCount} / {activeProfiles.length}
              </Badge>
            </div>
            <Input
              size="sm"
              clearable
              leading={<Search className="h-3.5 w-3.5" />}
              placeholder="筛选窗口名称或项目..."
              containerClassName="w-[220px]"
              value={profileSearch}
              onChange={(e) => setProfileSearch(e.target.value)}
            />
          </div>

          <p className="m-0 text-[12px] text-ink-muted">
            勾选需要同步到手机端「电脑互通」栏的浏览器环境；手机端仅拉取 Cookie、账号 2FA、书签与代理隧道，绝不修改电脑端 46 项桌面硬件指纹。
          </p>

          {filteredProfiles.length === 0 ? (
            <div className="rounded-[9px] border border-hairline bg-subtle/50 py-6 text-center text-[12.5px] text-ink-muted">
              暂无匹配的浏览器窗口
            </div>
          ) : (
            <div className="divide-y divide-hairline rounded-[10px] border border-hairline overflow-hidden">
              {filteredProfiles.map((p) => (
                <div
                  key={p.id}
                  data-testid={`sync-profile-row-${p.id}`}
                  className="flex items-center justify-between gap-3 bg-canvas px-3.5 py-2.5 hover:bg-subtle/60 transition-colors"
                >
                  <div className="flex items-center gap-2.5 min-w-0 flex-1">
                    <Badge className="tabular-nums shrink-0">{formatProfileCode(p.id)}</Badge>
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="truncate text-[13px] font-medium text-ink">
                          {p.config.name}
                        </span>
                        {p.config.group && (
                          <Badge variant="default" className="text-[10.5px]">
                            {p.config.group}
                          </Badge>
                        )}
                        {p.phoneHandoffPending && (
                          <Badge variant="warning" className="text-[10.5px]">
                            待拉取手机新态
                          </Badge>
                        )}
                      </div>
                      <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11.5px] text-ink-muted">
                        <span className="inline-flex items-center gap-1 truncate max-w-[340px]">
                          <Globe className="h-3 w-3 shrink-0" />
                          <span className="truncate">{p.proxyDisplay || '本机网络（系统代理）'}</span>
                        </span>
                        <span className="tabular-nums opacity-75">
                          · Rev {p.syncRevision || 1}
                        </span>
                      </div>
                    </div>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <span className="text-[11.5px] text-ink-muted">
                      {p.syncToPhone ? '已同步' : '仅本机'}
                    </span>
                    <Switch
                      size="sm"
                      aria-label={`同步 ${p.config.name} 到手机`}
                      data-testid={`sync-profile-switch-${p.id}`}
                      checked={Boolean(p.syncToPhone)}
                      disabled={togglingProfileId === p.id}
                      onCheckedChange={(v) => void handleToggleProfileSync(p, v)}
                    />
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>

        {/* 互联能力 */}
        <section
          data-testid="sync-companion-strip"
          className="grid grid-cols-2 lg:grid-cols-4 gap-2.5"
        >
          <div className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2">
              <Globe className="h-4 w-4 text-success shrink-0" />
              <Badge variant="success" className="text-[10.5px]">
                已就绪
              </Badge>
            </div>
            <div className="text-[12.5px] font-semibold text-ink">同 IP 加密代理隧道</div>
            <div className="text-[11px] text-ink-muted leading-snug">
              经 Iroh 专线复用电脑 ProxyBridge 出口 IP
            </div>
          </div>

          <button
            type="button"
            onClick={() => {
              setSpace('workbench');
              setWorkbenchView('transfers');
            }}
            className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1 text-left hover:border-strong hover:bg-subtle transition-colors cursor-pointer"
          >
            <div className="flex items-center justify-between gap-2 w-full">
              <Download className="h-4 w-4 text-success shrink-0" />
              <Badge variant="success" className="text-[10.5px]">
                已就绪
              </Badge>
            </div>
            <div className="text-[12.5px] font-semibold text-ink">远程代下与隔空快传</div>
            <div className="text-[11px] text-ink-muted leading-snug">
              手机提交直链代下 · 断点隔空快传 →
            </div>
          </button>

          <button
            type="button"
            onClick={() => {
              setSpace('workbench');
              setWorkbenchView('canvas');
            }}
            className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1 text-left hover:border-strong hover:bg-subtle transition-colors cursor-pointer"
          >
            <div className="flex items-center justify-between gap-2 w-full">
              <StickyNote className="h-4 w-4 text-success shrink-0" />
              <Badge variant="success" className="text-[10.5px]">
                已就绪
              </Badge>
            </div>
            <div className="text-[12.5px] font-semibold text-ink">Bento 便签与网盘收藏同步</div>
            <div className="text-[11px] text-ink-muted leading-snug">
              自由便签冲突保护 · 网盘收藏互通 →
            </div>
          </button>

          <div className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2">
              <Inbox className="h-4 w-4 text-success shrink-0" />
              <Badge variant="success" className="text-[10.5px]">
                已就绪
              </Badge>
            </div>
            <div className="text-[12.5px] font-semibold text-ink">定向防串号收件箱</div>
            <div className="text-[11px] text-ink-muted leading-snug">
              按隔离环境定向投送，绝不污染系统剪贴板
            </div>
          </div>

          <button
            type="button"
            onClick={() => setCommandPaletteOpen(true)}
            className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1 text-left hover:border-strong hover:bg-subtle transition-colors cursor-pointer"
          >
            <div className="flex items-center justify-between gap-2 w-full">
              <LayoutDashboard className="h-4 w-4 text-success shrink-0" />
              <Badge variant="success" className="text-[10.5px]">
                已就绪
              </Badge>
            </div>
            <div className="text-[12.5px] font-semibold text-ink">Ctrl+K 手机实时标签</div>
            <div className="text-[11px] text-ink-muted leading-snug">
              聚合手机实时标签 · 一键桌面打开 →
            </div>
          </button>

          <button
            type="button"
            onClick={() => setPage('data')}
            className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1 text-left hover:border-strong hover:bg-subtle transition-colors cursor-pointer"
          >
            <div className="flex items-center justify-between gap-2 w-full">
              <FileLock2 className="h-4 w-4 text-success shrink-0" />
              <Badge variant="success" className="text-[10.5px]">
                已就绪
              </Badge>
            </div>
            <div className="text-[12.5px] font-semibold text-ink">标准 age 跨端加密包</div>
            <div className="text-[11px] text-ink-muted leading-snug">
              离线 .lpenv 无损互导 · 数据管理 →
            </div>
          </button>

          <div className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2">
              <Tv className="h-4 w-4 text-success shrink-0" />
              <Badge variant="success" className="text-[10.5px]">
                已就绪
              </Badge>
            </div>
            <div className="text-[12.5px] font-semibold text-ink">Apollo 虚拟屏</div>
            <div className="text-[11px] text-ink-muted leading-snug">
              外置伴侣联动 · 手机远控虚拟桌面
            </div>
          </div>

          <div className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2">
              <MonitorSmartphone className="h-4 w-4 text-success shrink-0" />
              <Badge variant="success" className="text-[10.5px]">
                已就绪
              </Badge>
            </div>
            <div className="text-[12.5px] font-semibold text-ink">scrcpy 投屏</div>
            <div className="text-[11px] text-ink-muted leading-snug">
              Apache-2.0 伴侣 · 电脑键鼠控手机
            </div>
          </div>
        </section>
        <PhaseThree />
      </div>
    </div>
  );
};
