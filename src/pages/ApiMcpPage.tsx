import { guardAction } from '../runtime/actions';
import React, { useEffect, useState } from 'react';
import { Copy, KeyRound, RefreshCw, ShieldCheck, Terminal } from 'lucide-react';
import { api } from '../api/client';
import { useAppStore } from '../store/useAppStore';
import { Badge, Button, Input, Switch, toast } from '../components/ui';

const ENDPOINTS = [
  { method: 'GET', path: '/api/v1/health', desc: '检查本地 Control API 存活与版本状态' },
  { method: 'GET', path: '/api/v1/profiles', desc: '获取全部浏览器窗口列表（已自动脱敏代理凭据）' },
  { method: 'POST', path: '/api/v1/profiles', desc: '快速创建新的指纹隔离浏览器窗口' },
  {
    method: 'POST',
    path: '/api/v1/profiles/:id/open',
    desc: '启动隔离窗口（可选 JSON {"mode":"headless"|"stealth"|"visible","urls":[...]}）',
  },
  {
    method: 'POST',
    path: '/api/v1/profiles/:id/mode',
    desc: '无缝切换运行模式（{"mode":"visible"|"headless"|"stealth"}），支持人工观察/接管 AI',
  },
  {
    method: 'GET',
    path: '/api/v1/profiles/:id/screenshot',
    desc: '截取运行中窗口（含 Chromium 无头与 Servo WebDriver）当前页面实时画面',
  },
  {
    method: 'POST',
    path: '/api/v1/profiles/:id/page/open-url',
    desc: '免 Playwright 直控网页：让指定运行中窗口跳转至目标 URL（支持 CDP & Servo WebDriver）',
  },
  {
    method: 'POST',
    path: '/api/v1/profiles/:id/page/read-dom',
    desc: '免 Playwright 直读网页：提取正文摘要与可交互元素 selector/text/href 列表',
  },
  {
    method: 'POST',
    path: '/api/v1/profiles/:id/page/click',
    desc: '免 Playwright 直控网页：按 CSS selector、可见文本或视口坐标点击页面元素',
  },
  {
    method: 'POST',
    path: '/api/v1/profiles/:id/page/type',
    desc: '免 Playwright 直控网页：向目标输入框填入文本（兼容 React/Vue，支持回车提交）',
  },
  {
    method: 'POST',
    path: '/api/v1/profiles/:id/page/wait',
    desc: '免 Playwright 直控网页：轮询等待指定 CSS selector 或页面文本出现（最长 15s）',
  },
  {
    method: 'POST',
    path: '/api/v1/profiles/:id/page/eval',
    desc: '免 Playwright 直控网页：在页面上下文执行 JS 表达式并返回 JSON 结果',
  },
  {
    method: 'GET',
    path: '/api/v1/profiles/:id/audit',
    desc: '对指定窗口执行 100 分制防关联体检打分（含运行态 webdriver/时区实检）',
  },
  {
    method: 'POST',
    path: '/api/v1/profiles/:id/audit/fix',
    desc: '一键自动修复该窗口所有可修复的防关联冲突项并返回修复后评分',
  },
  {
    method: 'GET',
    path: '/api/v1/profiles/:id/network-logs',
    desc: '获取该运行中窗口 ProxyBridge 捕获的最近 100 条请求/屏蔽/Mock/Hosts 日志',
  },
  { method: 'POST', path: '/api/v1/profiles/:id/close', desc: '安全关闭运行中的浏览器窗口' },
  { method: 'POST', path: '/api/v1/profiles/:id/clone', desc: '克隆指定窗口并生成全新噪声指纹' },
  { method: 'GET', path: '/api/v1/profiles/:id/cdp', desc: '获取运行中窗口本机 CDP WebSocket 调试地址' },
  { method: 'POST', path: '/api/v1/profiles/:id/hot-swap-proxy', desc: '运行中零重启热切代理线路或切为直连' },
  { method: 'GET', path: '/api/v1/tabs', desc: '聚合列出全部运行中隔离窗口的实时打开标签页（兼容 /api/tabs）' },
  {
    method: 'GET',
    path: '/api/v1/telemetry/memory',
    desc: '实时读取系统、主控台及每个运行中隔离浏览器完整进程树的内存占用',
  },
  { method: 'GET', path: '/api/v1/system/integrity', desc: '实时核验 redb 事务库与 DPAPI 密文完整性（兼容 /api/system/integrity，零明文）' },
  { method: 'GET', path: '/api/v1/kernels/health', desc: '体检全部已安装内核（含 Servo Rust）PE 文件头完整性、残留分片与上游可更新状态' },
  { method: 'POST', path: '/api/v1/kernels/repair', desc: '一键清理内核下载残留临时文件、剔除损坏清单项并修复失效默认内核指针' },
];

export const ApiMcpPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const refreshState = useAppStore((s) => s.refreshState);

  const status = bootstrap?.controlApi;
  const [port, setPort] = useState<number>(status?.port || 17890);
  const [busy, setBusy] = useState(false);
  const [mcpSnippet, setMcpSnippet] = useState('');

  useEffect(() => {
    if (status?.port) setPort(status.port);
  }, [status?.port]);

  useEffect(() => {
    let live = true;
    setMcpSnippet('');
    void api.getMcpConfigSnippet().then((s) => {
      if (live && s) setMcpSnippet(s);
    }).catch(() => {});
    return () => { live = false; };
  }, [status?.port, status?.running]);

  const handleToggle = async (enabled: boolean) => {
    setBusy(true);
    try {
      await api.setControlApiEnabled(enabled, port);
      await refreshState();
      toast.success(
        enabled ? `本地 Control API 已监听 127.0.0.1:${port}` : '已关闭本地 Control API'
      );
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
      <div className="mx-auto flex max-w-[960px] flex-col gap-3.5 pb-6">
        {/* Security Baseline Banner */}
        <div className="flex items-start gap-3 rounded-[11px] border border-accent/25 bg-accent-soft/60 px-4 py-3">
          <ShieldCheck className="h-4 w-4 text-accent mt-0.5 shrink-0" />
          <div className="min-w-0">
            <div className="text-[13px] font-semibold text-ink">
              本地自动化安全基线：默认关闭 · 仅绑定 127.0.0.1 · 强制 Bearer Token
            </div>
            <div className="mt-0.5 text-[12px] text-ink-secondary leading-relaxed">
              本地 Control API 仅接受本机回环连接，强制恒定时间 Bearer Token 与 Host/Origin 校验；Bearer Token 由 Windows DPAPI 加密持久化，前端永不展示明文。
            </div>
          </div>
        </div>

        {/* Control API Switch & Token Card */}
        <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3.5">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className="flex items-center gap-2 text-[14.5px] font-semibold text-ink">
                <span>本地 HTTP Control API</span>
                <Badge variant={status?.running ? 'success' : 'default'}>
                  {status?.running ? '运行中' : '已关闭'}
                </Badge>
              </div>
              <div className="mt-1 tabular-nums text-[12px] text-ink-muted">
                接口地址：{status?.endpoint || `http://127.0.0.1:${port}/api/v1`}
              </div>
            </div>

            <div className="flex items-center gap-2.5">
              <div className="flex items-center gap-1.5">
                <span className="text-[12px] text-ink-secondary">端口</span>
                <Input
                  size="sm"
                  type="number"
                  min={1024}
                  max={65535}
                  className="w-[92px] tabular-nums"
                  value={String(port)}
                  onChange={(e) => setPort(Number(e.target.value) || 17890)}
                />
              </div>
              <Switch
                aria-label="开启本地 Control API"
                data-testid="control-api-switch"
                checked={Boolean(status?.enabled)}
                disabled={busy}
                onCheckedChange={(v) => void handleToggle(v)}
              />
            </div>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-[9px] bg-subtle border border-hairline px-3.5 py-2.5">
            <div className="flex items-center gap-2 text-[12.5px] text-ink">
              <KeyRound className="h-3.5 w-3.5 text-accent shrink-0" />
              <span>
                Bearer Token 状态：
                {status?.hasToken ? '••••••••••••••••••••（DPAPI 加密托管）' : '尚未生成'}
              </span>
            </div>
            <div className="flex items-center gap-1.5">
              <Button
                size="xs"
                variant="outline"
                disabled={!status?.hasToken}
                onClick={async () => {
                  try {
                    await api.copyControlApiToken();
                    toast.success('Bearer Token 已通过安全通道复制到剪贴板');
                  } catch (e) {
                    toast.error(String(e));
                  }
                }}
              >
                <Copy className="h-3 w-3" />
                <span>复制 Token</span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="control-api-rotate-btn"
                onClick={guardAction(async () => {
                  await api.rotateControlApiToken();
                  await refreshState();
                  toast.success('已轮换并重新加密生成新的 Bearer Token');
                })}
              >
                <RefreshCw className="h-3 w-3" />
                <span>轮换 Token</span>
              </Button>
            </div>
          </div>
        </section>

        {/* MCP Config Card */}
        <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-[14.5px] font-semibold text-ink">
              <Terminal className="h-4 w-4 text-accent" />
              <span>AI Agent MCP 一键接入（lumactl.exe mcp）</span>
            </div>
            <Button
              size="xs"
              variant="outline"
              onClick={guardAction(async () => {
                const snippet =
                  mcpSnippet ||
                  JSON.stringify(
                    {
                      mcpServers: {
                        lumabrowse: {
                          command: 'lumactl.exe',
                          args: ['mcp'],
                        },
                      },
                    },
                    null,
                    2
                  );
                await api
                  .copyToClipboard(snippet)
                  .catch(() => navigator.clipboard.writeText(snippet));
                toast.success('已复制 MCP 客户端配置 JSON');
              })}
            >
              <Copy className="h-3 w-3" />
              <span>复制 MCP JSON</span>
            </Button>
          </div>
          <pre className="luma-selectable m-0 overflow-x-auto rounded-[9px] bg-subtle border border-hairline px-3.5 py-3 font-mono text-[12px] leading-relaxed text-ink">
            {mcpSnippet ||
              JSON.stringify(
                {
                  mcpServers: {
                    lumabrowse: {
                      command: 'lumactl.exe',
                      args: ['mcp'],
                      env: {
                        LUMA_API_URL: `http://127.0.0.1:${port}/api/v1`,
                        LUMA_API_TOKEN: '<从上方复制 Bearer Token>',
                      },
                    },
                  },
                },
                null,
                2
              )}
          </pre>
        </section>

        {/* REST API Cheat Sheet */}
        <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
          <h2 className="m-0 text-[14.5px] font-semibold text-ink">常用 REST 控制接口</h2>
          <div className="overflow-x-auto rounded-[9px] border border-hairline">
            <table className="w-full border-collapse text-left text-[12px]">
              <thead className="bg-subtle border-b border-hairline text-[11.5px] text-ink-secondary">
                <tr>
                  <th className="py-2 px-3 font-semibold w-[76px]">方法</th>
                  <th className="py-2 px-3 font-semibold w-[264px]">接口路径</th>
                  <th className="py-2 px-3 font-semibold">说明</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-hairline">
                {ENDPOINTS.map((ep) => (
                  <tr key={ep.path} className="hover:bg-subtle/60">
                    <td className="py-2 px-3">
                      <Badge variant={ep.method === 'GET' ? 'success' : 'accent'}>
                        {ep.method}
                      </Badge>
                    </td>
                    <td className="py-2 px-3">
                      <code className="luma-selectable font-mono text-[11.5px] text-ink">
                        {ep.path}
                      </code>
                    </td>
                    <td className="py-2 px-3 text-ink-secondary">{ep.desc}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      </div>
    </div>
  );
};
