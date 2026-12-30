import { useRequests } from '../runtime/useRequests';
import { guardAction } from '../runtime/actions';
import { useState } from 'react';
import { Plus, RefreshCw, ShieldCheck, Trash2 } from 'lucide-react';
import { api } from '../api/client';
import type { NetworkLogEntry, NetworkRulesConfig } from '../api/types';
import { Badge, Button, Input, Separator, Switch, toast } from '../components/ui';
import type { ProfileEditorPageModel } from './profile-editor/useProfileEditorPageModel';

const DEFAULT_RULES: NetworkRulesConfig = {
  enabled: false,
  blockTrackers: false,
  blockDomains: [],
  hosts: [],
  mocks: [],
  captureRequests: false,
};

export default function NetworkRulesSection(model: ProfileEditorPageModel) {
  const { config, setConfig, editingProfileId } = model;
  const logReads = useRequests(editingProfileId);
  const rules: NetworkRulesConfig = config.networkRules ?? DEFAULT_RULES;

  const [domainInput, setDomainInput] = useState('');
  const [hostDomain, setHostDomain] = useState('');
  const [hostTarget, setHostTarget] = useState('127.0.0.1');
  const [mockPattern, setMockPattern] = useState('');
  const [mockStatus, setMockStatus] = useState('200');
  const [mockBody, setMockBody] = useState('{"ok":true}');
  const [logs, setLogs] = useState<NetworkLogEntry[]>([]);
  const [hotBusy, setHotBusy] = useState(false);

  const patchRules = (patch: Partial<NetworkRulesConfig>) => {
    setConfig((prev) => ({
      ...prev,
      networkRules: { ...(prev.networkRules ?? DEFAULT_RULES), ...patch },
    }));
  };

  const addBlockDomain = () => {
    const clean = domainInput.trim().toLowerCase();
    if (!clean) return;
    if (!rules.blockDomains.includes(clean)) {
      patchRules({ enabled: true, blockDomains: [...rules.blockDomains, clean] });
    }
    setDomainInput('');
  };

  const addHostRule = () => {
    const h = hostDomain.trim().toLowerCase();
    const t = hostTarget.trim();
    if (!h || !t) return;
    patchRules({
      enabled: true,
      hosts: [...rules.hosts, { host: h, target: t, enabled: true }],
    });
    setHostDomain('');
  };

  const addMockRule = () => {
    const pat = mockPattern.trim();
    if (!pat) return;
    const st = Number(mockStatus) || 200;
    patchRules({
      enabled: true,
      mocks: [
        ...rules.mocks,
        {
          urlPattern: pat,
          status: st,
          contentType: 'application/json; charset=utf-8',
          body: mockBody,
          enabled: true,
        },
      ],
    });
    setMockPattern('');
  };

  const handleHotApply = async () => {
    if (editingProfileId <= 0) return;
    setHotBusy(true);
    try {
      const saved = await api.updateProfileNetworkRules(editingProfileId, rules);
      setConfig((prev) => (prev.networkRules ?? DEFAULT_RULES) === rules
        ? { ...prev, networkRules: saved } : prev);
      toast.success('已热更新窗口级网络规则（运行中 ProxyBridge 立即生效）');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setHotBusy(false);
    }
  };

  const handleFetchLogs = async () => {
    if (editingProfileId <= 0) return;
    const current = logReads.begin();
    try {
      const list = await api.getProfileNetworkLogs(editingProfileId);
      if (current()) setLogs(list || []);
    } catch (e) {
      if (current()) toast.error(String(e));
    }
  };

  return (
    <div
      data-testid="network-rules-section"
      className="border-t border-hairline px-4 py-3.5 flex flex-col gap-3.5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-3">
          <label className="flex items-center gap-2 text-[12px] font-medium text-ink cursor-pointer">
            <Switch
              size="sm"
              aria-label="启用窗口级网络规则引擎"
              data-testid="rules-enabled-switch"
              checked={rules.enabled}
              onCheckedChange={(v) => patchRules({ enabled: v })}
            />
            <span>启用规则引擎（经独立 ProxyBridge，零污染系统 hosts）</span>
          </label>
          <label className="flex items-center gap-2 text-[12px] text-ink-secondary cursor-pointer">
            <Switch
              size="sm"
              aria-label="屏蔽广告与风控追踪域名"
              data-testid="rules-trackers-switch"
              checked={rules.blockTrackers}
              onCheckedChange={(v) => patchRules({ enabled: v || rules.enabled, blockTrackers: v })}
            />
            <span>屏蔽常见广告与追踪器</span>
          </label>
          <label className="flex items-center gap-2 text-[12px] text-ink-secondary cursor-pointer">
            <Switch
              size="sm"
              aria-label="开启实时请求抓包日志"
              data-testid="rules-capture-switch"
              checked={rules.captureRequests}
              onCheckedChange={(v) =>
                patchRules({ enabled: v || rules.enabled, captureRequests: v })
              }
            />
            <span>实时抓包日志（内存 100 条）</span>
          </label>
        </div>
        {editingProfileId > 0 && (
          <Button
            size="xs"
            variant="outline"
            data-testid="rules-hot-apply-btn"
            loading={hotBusy}
            onClick={() => void handleHotApply()}
          >
            <ShieldCheck className="h-3 w-3" />
            <span>热生效规则</span>
          </Button>
        )}
      </div>

      <Separator />

      {/* 1. Custom Domain Blocklist */}
      <div className="flex flex-col gap-2">
        <div className="text-[12px] font-semibold text-ink">
          域名拦截黑名单（同时拦截 HTTP 与 HTTPS CONNECT）
        </div>
        <div className="flex items-center gap-1.5">
          <Input
            size="sm"
            containerClassName="flex-1"
            data-testid="rules-block-domain-input"
            placeholder="例如 doubleclick.net 或 *.tracker.example"
            value={domainInput}
            onChange={(e) => setDomainInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                addBlockDomain();
              }
            }}
          />
          <Button size="xs" variant="outline" onClick={addBlockDomain}>
            <Plus className="h-3 w-3" />
            <span>添加拦截</span>
          </Button>
        </div>
        {rules.blockDomains.length > 0 && (
          <div className="flex flex-wrap gap-1.5">
            {rules.blockDomains.map((d) => (
              <span
                key={d}
                className="inline-flex items-center gap-1 rounded-full border border-danger/35 bg-danger-soft px-2 py-0.5 text-[11px] text-danger"
              >
                <span>{d}</span>
                <button
                  type="button"
                  aria-label={`移除拦截域名 ${d}`}
                  className="cursor-pointer hover:opacity-75"
                  onClick={() =>
                    patchRules({ blockDomains: rules.blockDomains.filter((x) => x !== d) })
                  }
                >
                  ×
                </button>
              </span>
            ))}
          </div>
        )}
      </div>

      <Separator />

      {/* 2. Per-Profile Custom Hosts */}
      <div className="flex flex-col gap-2">
        <div className="text-[12px] font-semibold text-ink">
          窗口独立 Hosts 映射（仅对该窗口生效，不修改 Windows 系统 hosts）
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <Input
            size="sm"
            containerClassName="flex-1"
            data-testid="rules-host-domain-input"
            placeholder="域名（如 api.staging.test）"
            value={hostDomain}
            onChange={(e) => setHostDomain(e.target.value)}
          />
          <Input
            size="sm"
            style={{ width: 150 }}
            data-testid="rules-host-target-input"
            placeholder="目标 IP（如 127.0.0.1）"
            value={hostTarget}
            onChange={(e) => setHostTarget(e.target.value)}
          />
          <Button size="xs" variant="outline" onClick={addHostRule}>
            <Plus className="h-3 w-3" />
            <span>添加 Hosts</span>
          </Button>
        </div>
        {rules.hosts.length > 0 && (
          <div className="flex flex-col gap-1.5">
            {rules.hosts.map((h, idx) => (
              <div
                key={`${h.host}-${idx}`}
                className="flex items-center justify-between gap-2 rounded-[8px] border border-hairline bg-subtle/60 px-2.5 py-1.5 text-[11.5px]"
              >
                <span className="font-mono text-ink">
                  {h.host} → {h.target}
                </span>
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label="删除 Hosts 规则"
                  onClick={() =>
                    patchRules({ hosts: rules.hosts.filter((_, i) => i !== idx) })
                  }
                >
                  <Trash2 className="h-3 w-3" />
                </Button>
              </div>
            ))}
          </div>
        )}
      </div>

      <Separator />

      {/* 3. HTTP Mock Rules */}
      <div className="flex flex-col gap-2">
        <div className="text-[12px] font-semibold text-ink">HTTP 接口 Mock 响应规则</div>
        <div className="flex flex-wrap items-center gap-1.5">
          <Input
            size="sm"
            containerClassName="flex-1"
            data-testid="rules-mock-pattern-input"
            placeholder="URL 关键字（如 api.example.com/v1/flags）"
            value={mockPattern}
            onChange={(e) => setMockPattern(e.target.value)}
          />
          <Input
            size="sm"
            style={{ width: 72 }}
            type="number"
            value={mockStatus}
            onChange={(e) => setMockStatus(e.target.value)}
          />
          <Input
            size="sm"
            containerClassName="flex-1"
            placeholder='返回正文（如 {"ok":true}）'
            value={mockBody}
            onChange={(e) => setMockBody(e.target.value)}
          />
          <Button size="xs" variant="outline" onClick={addMockRule}>
            <Plus className="h-3 w-3" />
            <span>添加 Mock</span>
          </Button>
        </div>
        {rules.mocks.length > 0 && (
          <div className="flex flex-col gap-1.5">
            {rules.mocks.map((m, idx) => (
              <div
                key={`${m.urlPattern}-${idx}`}
                className="flex items-center justify-between gap-2 rounded-[8px] border border-hairline bg-subtle/60 px-2.5 py-1.5 text-[11.5px]"
              >
                <div className="flex items-center gap-1.5 min-w-0">
                  <Badge variant="accent">{m.status}</Badge>
                  <span className="font-mono truncate text-ink">{m.urlPattern}</span>
                </div>
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label="删除 Mock 规则"
                  onClick={() =>
                    patchRules({ mocks: rules.mocks.filter((_, i) => i !== idx) })
                  }
                >
                  <Trash2 className="h-3 w-3" />
                </Button>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* 4. Live Capture Log Viewer (when editing existing profile) */}
      {editingProfileId > 0 && (
        <>
          <Separator />
          <div className="flex flex-col gap-2">
            <div className="flex items-center justify-between gap-2">
              <span className="text-[12px] font-semibold text-ink">
                运行中 ProxyBridge 抓包日志 ({logs.length})
              </span>
              <div className="flex items-center gap-1.5">
                <Button size="xs" variant="outline" onClick={() => void handleFetchLogs()}>
                  <RefreshCw className="h-3 w-3" />
                  <span>刷新日志</span>
                </Button>
                {logs.length > 0 && (
                  <Button
                    size="xs"
                    variant="ghost"
                    onClick={guardAction(async () => {
                      await api.clearProfileNetworkLogs(editingProfileId);
                      logReads.invalidate();
                      setLogs([]);
                    })}
                  >
                    清空
                  </Button>
                )}
              </div>
            </div>
            {logs.length > 0 && (
              <div
                style={{ maxHeight: 160 }}
                className="overflow-y-auto rounded-[8px] border border-hairline bg-subtle/60 p-2 flex flex-col gap-1"
              >
                {logs.slice(0, 30).map((entry) => (
                  <div
                    key={entry.id}
                    className="flex items-center justify-between gap-2 text-[11px] font-mono text-ink-secondary"
                  >
                    <span className="truncate">
                      {entry.method} {entry.host}:{entry.port}
                      {entry.path}
                    </span>
                    <Badge
                      variant={
                        entry.action === 'blocked'
                          ? 'danger'
                          : entry.action === 'mocked'
                            ? 'accent'
                            : entry.action === 'host_mapped'
                              ? 'warning'
                              : 'default'
                      }
                    >
                      {entry.action}
                    </Badge>
                  </div>
                ))}
              </div>
            )}
          </div>
        </>
      )}
    </div>
  );
}
