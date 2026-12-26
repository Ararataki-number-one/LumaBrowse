import { useState, useEffect, useRef } from 'react';
import {
  Network,
  Activity,
  ShieldCheck,
  RefreshCw,
  Copy,
  X,
  CheckCircle2,
  AlertTriangle,
} from 'lucide-react';
import { api } from '../api/client';
import { Button, toast } from '../components/ui';
import './PhaseFive.css';

type Channel = {
  alpn: string;
  ok: boolean;
  path: string;
  rttMs: number | null;
  durationMs: number;
  error: string;
};
export type LinkReport = {
  nodeRunning: boolean;
  nodeSummary: string;
  localOnly: boolean;
  relayStatus: 'disabled' | 'connected' | 'unavailable';
  relayRttMs: number | null;
  paired: boolean;
  path: string;
  rttMs: number | null;
  channels: Channel[];
  systemProxy: boolean;
  tunDetected: boolean;
  reset: boolean;
};
function Dialog({
  title,
  id,
  close,
  children,
}: {
  title: string;
  id: string;
  close: () => void;
  children: React.ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current;
    el?.showModal();
    return () => {
      el?.close();
    };
  }, []);
  return (
    <dialog
      ref={ref}
      aria-label={title}
      onCancel={close}
      data-testid={id}
      className="p5-readable m-auto max-h-[88vh] w-[570px] max-w-[92vw] rounded-2xl border border-strong bg-canvas text-ink shadow-2xl backdrop:bg-black/35 p-5 text-[13px]"
    >
      <header className="flex items-center gap-2 pb-4 border-b border-hairline mb-4">
        <Network size={17} className="text-accent" />
        <h2 className="text-[16px] font-semibold">{title}</h2>
        <Button variant="ghost" size="icon-sm" className="ml-auto" onClick={close} aria-label="关闭弹窗">
          <X size={15} />
        </Button>
      </header>
      {children}
    </dialog>
  );
}
export function Diagnostics() {
  const [open, setOpen] = useState(false),
    [busy, setBusy] = useState(false),
    [report, set] = useState<LinkReport>();
  async function check(reset: boolean) {
    setBusy(true);
    try {
      set(await api.diagnostics(reset));
    } catch {
      toast.error('暂时无法诊断，请稍后再试');
    } finally {
      setBusy(false);
    }
  }
  const route =
    ({ lan: 'LAN 局域网直连', wan: 'WAN 打洞直连', relay: 'N0 中继' } as Record<string, string>)[
      report?.path ?? ''
    ] || '尚未建立';
  const delay = (n: number | null) => (n == null ? '暂无实测延迟' : n + ' ms');
  return (
    <>
      <Button
        variant="outline"
        size="xs"
        data-testid="run-diagnostics"
        onClick={() => {
          setOpen(true);
          void check(false);
        }}
      >
        <Activity size={12} />
        连接诊断
      </Button>
      {open && (
        <Dialog id="link-diagnostics" title="连接诊断" close={() => setOpen(false)}>
          {report ? (
            <div className="space-y-4" data-testid="diagnostic-result">
              <section className="grid grid-cols-3 gap-2 text-xs">
                {[
                  ['本机节点', report.nodeRunning ? '已启动' : '未启动', report.nodeSummary],
                  [
                    'N0 中继',
                    ({ connected: '已连接', unavailable: '不可用', disabled: '未启用' } as const)[
                      report.relayStatus
                    ],
                    report.localOnly ? '本机测试模式' : delay(report.relayRttMs),
                  ],
                  ['当前路径', route, delay(report.rttMs)],
                ].map(([label, value, n]) => (
                  <div key={label} className="p-3 bg-subtle rounded-xl space-y-1.5">
                    <p className="text-ink-secondary">{label}</p>
                    <strong className="block">{value}</strong>
                    <span className="block text-ink-secondary">{n}</span>
                  </div>
                ))}
              </section>
              <div>
                <h3 className="font-semibold mb-1">加密通道实测</h3>
                {report.channels.map((ch) => (
                  <div
                    className="flex gap-2 items-center py-2.5 text-xs border-b border-hairline"
                    key={ch.alpn}
                  >
                    {ch.ok ? (
                      <CheckCircle2 size={15} className="text-success" />
                    ) : (
                      <AlertTriangle size={15} className="text-warning" />
                    )}
                    <code>{ch.alpn}</code>
                    <span className="ml-auto">{ch.ok ? '已验证 · ' + delay(ch.rttMs) : ch.error}</span>
                  </div>
                ))}
              </div>
              <div className="rounded-lg border border-hairline px-3 py-2.5 leading-relaxed text-xs">
                <p>
                  系统代理{report.systemProxy ? '已启用' : '未检测到'} ·{' '}
                  {report.tunDetected ? '检测到代理虚拟网卡，请检查直连规则' : '未发现代理虚拟网卡冲突'}
                </p>
                <p className="text-ink-secondary">
                  {report.paired
                    ? '重置会重建事件订阅和备用连接，并刷新本机网络地址。'
                    : '请先配对手机并保持在线，再检测四条通道。'}
                </p>
              </div>
            </div>
          ) : (
            <p className="my-4">{busy ? '正在尝试连接…' : '未能取得诊断结果'}</p>
          )}
          <footer className="flex items-center gap-2 mt-4">
            <span className="text-xs">{report?.reset ? '已重置并复测' : ''}</span>
            <Button size="sm" className="ml-auto" loading={busy} onClick={() => void check(false)}>
              重新检测
            </Button>
            <Button
              variant="primary"
              size="sm"
              data-testid="reset-diagnostics"
              disabled={busy}
              onClick={() => void check(true)}
            >
              <RefreshCw size={13} />
              重置连接池并刷新地址
            </Button>
          </footer>
        </Dialog>
      )}
    </>
  );
}
export function Guide({ port, running }: { port: number; running: boolean }) {
  const [open, setOpen] = useState(false);
  const host = 'http://127.0.0.1:' + port;
  const examples = [
    ['openai', 'OpenAI · PowerShell', 'OPENAI_BASE_URL = ' + host + '/v1'],
    ['anthropic', 'Anthropic · PowerShell', 'ANTHROPIC_BASE_URL = ' + host],
    ['codex', 'Codex CLI · TOML', 'model_providers.luma_local · wire_api = "responses"'],
    ['curl', 'cURL 验证 · PowerShell', 'GET ' + host + '/v1/models'],
  ];
  return (
    <>
      <Button
        variant="outline"
        size="xs"
        className="ml-auto"
        data-testid="ai-guide"
        onClick={() => setOpen(true)}
      >
        接入指南
      </Button>
      {open && (
        <Dialog title="接入本机网关" id="quota-guide" close={() => setOpen(false)}>
          <p className="flex items-center gap-2 text-xs text-ink-secondary mb-2">
            <ShieldCheck size={15} className="text-success" />
            仅按需复制，不写入外部配置文件。
          </p>
          {examples.map(([id, label, sample]) => (
            <article className="flex items-center gap-3 py-3 border-b border-hairline" key={id}>
              <div className="flex-1 min-w-0 space-y-1">
                <h3 className="font-semibold">{label}</h3>
                <pre className="text-xs text-ink-secondary whitespace-pre-wrap break-all">{sample}</pre>
              </div>
              <Button
                variant="soft"
                size="sm"
                disabled={!running}
                onClick={() =>
                  void api
                    .copyGuide(id)
                    .then(() => toast.success('配置已复制，请妥善保管'))
                    .catch((e) => toast.error(String(e)))
                }
              >
                <Copy size={13} />
                复制配置
              </Button>
            </article>
          ))}
          <p className="mt-4 p-3 rounded-xl bg-subtle text-xs leading-relaxed">
            {running
              ? '环境变量和 cURL 片段包含本机令牌，请勿分享或存入共享历史。Codex 配置引用 OPENAI_API_KEY，请先在同一终端设置 OpenAI 环境变量。'
              : '请先启用网关，再使用复制功能。'}
          </p>
        </Dialog>
      )}
    </>
  );
}
