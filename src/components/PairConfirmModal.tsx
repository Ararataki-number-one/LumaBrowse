import { visibleInterval } from '../runtime/visibleInterval';
import React, { useEffect, useState } from 'react';
import { ShieldCheck, Smartphone } from 'lucide-react';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';
import { Badge, Button, Dialog, toast } from './ui';

function formatFingerprint(nodeId: string): string {
  const clean = (nodeId || '').trim();
  if (clean.length <= 20) return clean;
  return `${clean.slice(0, 10)} ··· ${clean.slice(-10)}`;
}

export const PairConfirmModal: React.FC = () => {
  const req = useSyncUpdaterStore((s) => s.activePairRequest);
  const respondPairRequest = useSyncUpdaterStore((s) => s.respondPairRequest);
  const setActivePairRequest = useSyncUpdaterStore((s) => s.setActivePairRequest);

  const [busy, setBusy] = useState<'approve' | 'reject' | null>(null);
  const [remainingSec, setRemainingSec] = useState(60);

  useEffect(() => {
    if (!req) return;
    const calc = () => Math.max(0, req.expiresAtSec - Math.floor(Date.now() / 1000));
    setRemainingSec(calc());
    const timer = visibleInterval(() => {
      const rem = calc();
      setRemainingSec(rem);
      if (rem <= 0 && useSyncUpdaterStore.getState().activePairRequest?.requestId === req.requestId) {
        setActivePairRequest(null);
      }
    }, 1000);
    return () => timer();
  }, [req, setActivePairRequest]);

  if (!req) return null;

  const handleDecision = async (approve: boolean) => {
    if (req.requestId !== useSyncUpdaterStore.getState().activePairRequest?.requestId ||
        Date.now() >= req.expiresAtSec * 1000 || busy) return;
    setBusy(approve ? 'approve' : 'reject');
    try {
      await respondPairRequest(req.requestId, approve);
      if (approve) {
        toast.success(`已信任并配对手机「${req.deviceName}」`);
      } else {
        toast.info(`已拒绝「${req.deviceName}」的配对请求`);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(null);
    }
  };

  return (
    <Dialog
      open={Boolean(req)}
      onOpenChange={(open) => {
        if (!open && !busy) {
          setActivePairRequest(null);
        }
      }}
      width={450}
      data-testid="pair-confirm-modal"
      title={
        <span className="inline-flex items-center gap-2">
          <Smartphone className="h-4 w-4 text-accent" />
          <span>确认手机端配对请求</span>
        </span>
      }
      footer={
        <>
          <Button
            variant="outline"
            data-testid="pair-confirm-reject-btn"
            loading={busy === 'reject'}
            disabled={busy === 'approve'}
            onClick={() => void handleDecision(false)}
          >
            拒绝
          </Button>
          <Button
            variant="primary"
            data-testid="pair-confirm-approve-btn"
            loading={busy === 'approve'}
            disabled={busy === 'reject'}
            onClick={() => void handleDecision(true)}
          >
            <ShieldCheck className="h-3.5 w-3.5" />
            <span>信任并配对</span>
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="m-0 text-[12.5px] leading-relaxed text-ink-secondary">
          有一台新设备通过一次性配对码请求连接本机 lulu浏览器。请核对以下设备名称与 Ed25519 公钥指纹后再决定是否授权。
        </p>

        <div className="rounded-[10px] border border-hairline bg-subtle/75 p-3 flex flex-col gap-2 text-[12.5px]">
          <div className="flex items-center justify-between gap-2">
            <span className="text-ink-muted">设备名称</span>
            <span className="font-semibold text-ink">{req.deviceName || '未知设备'}</span>
          </div>
          <div className="flex items-center justify-between gap-2">
            <span className="text-ink-muted">系统平台</span>
            <Badge variant="accent">{req.platform || 'Android'}</Badge>
          </div>
          <div className="flex items-center justify-between gap-2">
            <span className="text-ink-muted">Ed25519 NodeId</span>
            <code className="rounded-[5px] bg-canvas border border-hairline px-2 py-0.5 font-mono text-[11px] text-ink tabular-nums">
              {formatFingerprint(req.nodeId)}
            </code>
          </div>
          <div className="flex items-center justify-between gap-2">
            <span className="text-ink-muted">确认倒计时</span>
            <Badge variant={remainingSec <= 15 ? 'warning' : 'default'} className="tabular-nums">
              剩余 {remainingSec}s
            </Badge>
          </div>
        </div>

        <div className="text-[11.5px] text-ink-muted leading-snug">
          授权后该设备公钥将写入本机信任白名单，可通过 Iroh QUIC 端到端加密通道同步已勾选的「电脑互通」环境与代理隧道；您可随时在「手机互联」中撤销信任。
        </div>
      </div>
    </Dialog>
  );
};
