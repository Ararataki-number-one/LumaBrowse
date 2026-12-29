import { useState } from 'react';
import { ShieldCheck, Smartphone, Trash2 } from 'lucide-react';
import type { TrustedPeer } from '../../api/types';
import { Badge, Button, toast } from '../../components/ui';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { formatShortTime } from '../../theme/tokens';
import { shortNodeId } from './pairingText';

interface TrustedDevicesProps {
  trustedPeers: TrustedPeer[];
  pairingActive: boolean;
}

export function TrustedDevices({ trustedPeers, pairingActive }: TrustedDevicesProps) {
  const removeTrustedPeer = useSyncUpdaterStore((s) => s.removeTrustedPeer);
  const [removingNodeId, setRemovingNodeId] = useState<string | null>(null);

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

  return (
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
                {pairingActive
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
  );
}
