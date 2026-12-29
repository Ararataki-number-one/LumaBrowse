import { visibleInterval } from '../runtime/visibleInterval';
import { useEffect, useState, useRef, useCallback } from 'react';
import {
  Activity,
  ArrowRightLeft,
  CircleGauge,
  Clock3,
  Copy,
  Globe,
  KeyRound,
  Network,
  Plus,
  Radar,
  RefreshCw,
  X,
} from 'lucide-react';
import { Guide } from './PhaseFive';
import { api } from '../api/client';
import { useAppStore } from '../store/useAppStore';
import { Button, Badge, toast } from '../components/ui';
import type { RadarAccount as Account, RadarView } from '../api/types';
export type { RadarView } from '../api/types';

const platforms: Record<string, string> = {
  openai: 'OpenAI',
  anthropic: 'Anthropic',
  gemini: 'Gemini',
  deepseek: 'DeepSeek',
  openrouter: 'OpenRouter',
  siliconflow: 'SiliconFlow',
  new_api: 'New API / One API',
  openai_compatible: 'OpenAI 兼容',
};
const links: Record<string, string> = {
  openai: 'https://chatgpt.com/',
  anthropic: 'https://claude.ai/',
  gemini: 'https://gemini.google.com/',
  deepseek: 'https://chat.deepseek.com/',
};
const isProviderBlocked = (a: Account, now: number) =>
  (a.providerRetryUntilMs ?? 0) > now || (a.lastError === '仍需等待服务商重置' && a.resetAtMs > now);
const labels = { ready: '就绪', low: '低额', exhausted: '已用尽', cooldown: '冷却中', error: '异常' };
const styles = {
  ready: 'success',
  low: 'warning',
  cooldown: 'accent',
  error: 'danger',
  exhausted: 'danger',
} as const;
const panel = 'bg-canvas rounded-xl border border-hairline p-4 min-w-0';
const control =
  'h-8 bg-subtle rounded-lg border border-strong px-2.5 w-full min-w-0 text-ink text-[12.5px]';
const line = 'flex flex-wrap items-center gap-2';
const time = (n: number) =>
  n ? new Date(n).toLocaleTimeString('zh-CN', { hour12: false }) : '尚未检测';
const duration = (end: number, now: number) => {
  const left = Math.max(0, Math.ceil((end - now) / 1000));
  return [Math.floor(left / 3600), Math.floor(left / 60) % 60, left % 60]
    .map((x) => String(x).padStart(2, '0'))
    .join(':');
};
function useRadar() {
  const [v, set] = useState<RadarView>();
  const [busy, wait] = useState(false);
  const [now, tick] = useState(Date.now);
  const reload = useCallback(
    () =>
      api
        .quota({ action: 'status' })
        .then(set)
        .catch(() => {}),
    [],
  );
  useEffect(() => {
    void reload();
    const ready = api.onQuota(() => void reload());
    let date = new Date().toDateString();
    const timer = visibleInterval(() => {
      tick(Date.now());
      const current = new Date().toDateString();
      if (date !== current) {
        date = current;
        void reload();
      }
    }, 1000);
    return () => {
      timer();
      void ready.then((stop) => stop());
    };
  }, [reload]);
  useEffect(() => {
    if (
      v?.accounts.some(
        (a) =>
          (a.status === 'cooldown' && a.cooldownUntilMs <= now) ||
          ((a.providerRetryUntilMs ?? 0) > 0 && a.providerRetryUntilMs! <= now),
      )
    )
      void reload();
  }, [v, now, reload]);
  async function run(action: string, input: Record<string, unknown> = {}) {
    wait(true);
    try {
      const data = await api.quota({ action, ...input });
      set(data);
      return true;
    } catch (e) {
      toast.error(String(e));
      return false;
    } finally {
      wait(false);
    }
  }
  const list = v?.accounts ?? [];
  const active = list.find((a) => a.id === v?.activeAccountId);
  const ready = list.filter(
    (a) => a.enabled && !isProviderBlocked(a, now) && ['ready', 'low'].includes(a.status),
  ).length;
  return { v, run, now, busy, active, list, ready };
}
function Meter({ account: a, now }: { account: Account; now: number }) {
  const cooldown = a.status === 'cooldown';
  const fraction = cooldown
    ? Math.min(100, Math.max(0, ((a.cooldownUntilMs - now) * 0.1) / a.windowSec))
    : a.remainingPercent;
  return (
    <div className="min-w-0 text-xs space-y-1.5">
      <div className="flex flex-wrap items-center gap-2 tabular-nums">
        <span className="break-all">
          {cooldown
            ? '剩余 ' + duration(a.cooldownUntilMs, now)
            : a.balanceText ||
              (a.mode === 'browser_profile'
                ? '手动计时 · ' + a.windowSec / 3600 + ' 小时'
                : '未获取额度')}
        </span>
        {!cooldown && fraction != null && (
          <b className="ml-auto text-ink">{Number(fraction.toFixed(1))}%</b>
        )}
      </div>
      {fraction != null && (
        <div className="h-1.5 bg-subtle rounded-full overflow-hidden">
          <div
            className={
              'h-full rounded-full ' +
              (cooldown ? 'bg-accent' : a.status === 'low' ? 'bg-warning' : 'bg-success')
            }
            style={{ width: fraction + '%' }}
          />
        </div>
      )}
    </div>
  );
}
export function QuotaWidget() {
  const { active, list, ready, busy, run, now } = useRadar();
  const go = useAppStore((s) => s.setPage);
  return (
    <div
      data-testid="widget-ai-quota"
      className="flex flex-col gap-2 flex-1 min-h-0 overflow-auto text-xs"
    >
      <div className={line}>
        <Badge variant="accent">
          {ready} / {list.length} 可用
        </Badge>
        <span className="font-medium truncate">{active?.name || '尚未添加账号'}</span>
      </div>
      {active && <Meter account={active} now={now} />}
      <div className={line + ' mt-auto'}>
        <Button size="xs" variant="soft" onClick={() => go('ai-quota')}>
          管理账号
        </Button>
        <Button size="xs" disabled={busy || !ready} onClick={() => void run('next_ready')}>
          下一可用账号
        </Button>
      </div>
    </div>
  );
}
export function AiQuotaPage() {
  const { v, run, list, active, busy, ready, now } = useRadar();
  const profiles = useAppStore((s) => s.bootstrap?.profiles);
  const [editing, edit] = useState('');
  const [mode, choose] = useState('api_key');
  const [provider, platform] = useState('openai');
  const web = mode === 'browser_profile';
  const url = 'http://127.0.0.1:' + (v?.gatewayPort ?? 17892);
  const form = useRef<HTMLFormElement>(null);
  async function selfTest() {
    try {
      const health = await api.quotaHealth();
      const name = (id: string | null) => list.find((a) => a.id === id)?.name ?? '无';
      const showResult = health.ok ? toast.success : toast.warning;
      showResult(
        health.ok ? '网关自检通过' : health.gatewayRunning ? '暂无可用 API 账号' : '网关未运行',
        `可用 ${health.readyCount} · 冷却 ${health.cooldownCount} · 异常 ${health.errorCount} · 用尽 ${health.exhaustedCount}。OpenAI 兼容 · ${name(health.selected.openai)}，Anthropic · ${name(health.selected.anthropic)}`,
        5500,
      );
    } catch (e) {
      toast.error(String(e));
    }
  }
  async function submit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const data: Record<string, unknown> = Object.fromEntries(new FormData(e.currentTarget));
    for (const k of ['priority', 'port', 'profileId', 'lowThresholdPercent', 'windowSec', 'cooldownSec'])
      if (data[k]) data[k] = Number(data[k]);
    if (data.resetAtMs) data.resetAtMs = new Date(String(data.resetAtMs)).getTime();
    else delete data.resetAtMs;
    if (editing === 'gateway') {
      data.enabled = true;
      data.independent = data.independent === 'on';
    }
    if (editing === 'add') {
      data.provider = provider;
      data.mode = mode;
    }
    if (await run(editing, data)) {
      edit('');
      form.current?.reset();
    }
  }
  const [selected, pick] = useState<Account>();
  function show(action: string, target?: Account) {
    pick(target);
    edit(action);
    document.getElementById('quota-root')?.scrollTo(0, 0);
  }
  if (!v) return <div className="p-6">读取本机账号池…</div>;
  const running = v.gatewayRunning;
  return (
    <div
      id="quota-root"
      data-testid="ai-quota-page"
      className="p5-readable flex-1 min-h-0 overflow-y-auto px-5 py-5 text-ink-secondary text-[12.5px]"
    >
      <div className="mx-auto max-w-[1120px] space-y-4">
        <header className={line}>
          <Radar className="size-9 rounded-xl bg-accent-soft text-accent p-2" />
          <div>
            <h1 className="text-lg text-ink font-semibold">AI 额度雷达</h1>
            <p>本机账号池 · 配对手机只接收脱敏状态</p>
          </div>
          <Button
            className="ml-auto"
            loading={busy}
            disabled={!list.length}
            data-testid="ai-refresh"
            onClick={() => void run('refresh_all')}
          >
            <RefreshCw size={14} />
            检测全部
          </Button>
          <Button variant="primary" data-testid="ai-add" onClick={() => show('add')}>
            <Plus size={15} />
            添加账号
          </Button>
        </header>
        <section className="grid gap-3 grid-cols-[.85fr_1fr_1.35fr]">
          <article className={panel}>
            <div className={line}>
              <CircleGauge size={16} />
              可用账号
            </div>
            <div className="mt-2 flex items-baseline gap-2">
              <strong className="text-3xl text-ink tabular-nums">{ready}</strong>
              <span>/ {list.length} 个</span>
              <Badge variant="outline" className="ml-auto">
                {list.filter((a) => a.status === 'cooldown' || isProviderBlocked(a, now)).length} 冷却
              </Badge>
            </div>
          </article>
          <article className={panel}>
            <div className={line}>
              <Activity size={16} />
              当前主账号
            </div>
            <div className={line + ' mt-3'}>
              <b className="truncate text-ink text-base">{active?.name || '待选择'}</b>
              {active && <Badge variant="accent">{platforms[active.provider]}</Badge>}
            </div>
          </article>
          <article className={panel}>
            <div className={line}>
              <Network size={16} />
              本机网关
              <Badge variant={running ? 'success' : 'default'}>{running ? '运行中' : '已关闭'}</Badge>
              <Button
                size="xs"
                className="ml-auto"
                variant="soft"
                data-testid="ai-gateway"
                disabled={busy}
                onClick={() => (running ? void run('gateway', { enabled: false }) : show('gateway'))}
              >
                {running ? '关闭网关' : '配置并启用'}
              </Button>
            </div>
            <div className={line + ' mt-2'}>
              <code className="text-ink">{url}</code>
              <Button
                size="icon-xs"
                variant="ghost"
                aria-label="复制网关地址"
                onClick={() => void api.copyToClipboard(url).then(() => toast.success('地址已复制'))}
              >
                <Copy size={13} />
              </Button>
              <Button size="xs" variant="soft" data-testid="ai-self-test" disabled={busy} onClick={() => void selfTest()}>
                网关自检
              </Button>
              <Guide port={v.gatewayPort} running={running} />
            </div>
          </article>
        </section>
        <section
          data-testid="ai-usage"
          className="flex flex-wrap gap-x-6 gap-y-1 items-center rounded-lg border border-hairline bg-subtle px-4 py-3 tabular-nums"
        >
          <strong className="text-ink">今日用量</strong>
          <span>
            请求 <b className="text-ink ml-1">{v.todayRequests ?? 0}</b>
          </span>
          <span>
            自动切换 <b className="text-ink ml-1">{v.todayFailovers ?? 0}</b>
          </span>
          <span>
            Token <b className="text-ink ml-1">{(v.todayTokens ?? 0).toLocaleString()}</b>
          </span>
          <span className="ml-auto text-xs">按本机自然日统计 · 仅计入上游报告的用量</span>
        </section>
        {editing === 'set_filter' && (
          <form ref={form} className={panel + ' space-y-3'} onSubmit={submit}>
            <input type="hidden" name="accountId" value={selected?.id} />
            <label>
              模型前缀 · {selected?.name}
              <input
                name="modelFilter"
                defaultValue={selected?.modelFilter}
                className={control}
                maxLength={256}
                placeholder="gpt-,o3-（留空匹配同协议全部模型）"
              />
            </label>
            <div className={line}>
              <Button type="submit" variant="primary" size="sm">
                保存
              </Button>
              <Button size="sm" onClick={() => edit('')}>
                取消
              </Button>
            </div>
          </form>
        )}
        {editing && editing !== 'set_filter' && (
          <form
            key={editing}
            ref={form}
            onSubmit={submit}
            className={panel + ' space-y-3'}
            data-testid="ai-form"
          >
            <div className={line}>
              <h2 className="text-ink font-semibold text-sm">
                {editing === 'add'
                  ? '添加本机账号'
                  : editing === 'gateway'
                    ? '启用本机网关'
                    : editing === 'delete'
                      ? '移除账号'
                      : '设置冷却时间'}
              </h2>
              <Button
                className="ml-auto"
                variant="ghost"
                size="icon-xs"
                aria-label="取消操作"
                onClick={() => edit('')}
              >
                <X size={14} />
              </Button>
            </div>
            {editing === 'add' ? (
              <>
                <div className="grid grid-cols-4 gap-3">
                  <label>
                    类型
                    <select
                      className={control}
                      value={mode}
                      onChange={(e) => {
                        choose(e.target.value);
                        platform('openai');
                      }}
                    >
                      <option value="api_key">API 密钥</option>
                      <option value="browser_profile">隔离窗口</option>
                    </select>
                  </label>
                  <label>
                    服务商
                    <select
                      className={control}
                      value={provider}
                      onChange={(e) => platform(e.target.value)}
                    >
                      {Object.entries(platforms)
                        .filter(([k]) => !web || links[k])
                        .map(([k, n]) => (
                          <option key={k} value={k}>
                            {n}
                          </option>
                        ))}
                    </select>
                  </label>
                  <label>
                    显示名称
                    <input
                      className={control}
                      name="name"
                      maxLength={32}
                      required
                      placeholder="请勿填写凭据"
                    />
                  </label>
                  <label>
                    分组
                    <input
                      className={control}
                      name="group"
                      defaultValue="默认组"
                      maxLength={24}
                      required
                    />
                  </label>
                  {web ? (
                    <>
                      <label>
                        绑定窗口
                        <select className={control} name="profileId" required>
                          {profiles
                            ?.filter((p) => !p.archived && !p.trashed)
                            .map((p) => (
                              <option key={p.id} value={p.id}>
                                {p.config.name}
                              </option>
                            ))}
                        </select>
                      </label>
                      <label>
                        重置周期
                        <select className={control} name="windowSec">
                          <option value="18000">5 小时</option>
                          <option value="86400">每天</option>
                          <option value="604800">每周</option>
                        </select>
                      </label>
                      <label>
                        打开地址
                        <input
                          key={provider}
                          className={control}
                          name="url"
                          type="url"
                          required
                          defaultValue={links[provider]}
                        />
                      </label>
                    </>
                  ) : (
                    <>
                      <label>
                        API 密钥
                        <input
                          className={control}
                          name="apiKey"
                          type="password"
                          autoComplete="new-password"
                          required
                          minLength={8}
                          placeholder="由 Windows DPAPI 保存"
                        />
                      </label>
                      {['new_api', 'openai_compatible'].includes(provider) && (
                        <label>
                          上游地址
                          <input
                            className={control}
                            name="baseUrl"
                            type="url"
                            required
                            placeholder="https://example.com/v1"
                          />
                        </label>
                      )}
                      <label>
                        模型前缀
                        <input
                          name="modelFilter"
                          className={control}
                          placeholder="gpt-,o3-（留空不限）"
                          maxLength={256}
                        />
                      </label>
                      <label>
                        低额阈值 (%)
                        <input
                          className={control}
                          name="lowThresholdPercent"
                          type="number"
                          min={0}
                          max={100}
                          defaultValue={15}
                        />
                      </label>
                    </>
                  )}
                  <label>
                    优先级 · 数字越小越优先
                    <input
                      className={control}
                      name="priority"
                      type="number"
                      min={1}
                      max={999}
                      defaultValue={list.length + 1}
                    />
                  </label>
                </div>
                <p>
                  {web
                    ? '使用本机已创建的环境。计时器只记录手动标记，不读取第三方登录信息。'
                    : '同组优先。组内无可用账号时，网关会尝试其他组中协议和模型匹配的已启用账号。仅添加有权独立使用的凭据。'}
                </p>
              </>
            ) : editing === 'gateway' ? (
              <>
                <div className="grid grid-cols-[1fr_2fr] gap-3">
                  <label>
                    回环端口
                    <input
                      className={control}
                      type="number"
                      min={1024}
                      max={65535}
                      required
                      name="port"
                      defaultValue={v.gatewayPort}
                    />
                  </label>
                  <label>
                    本机 Bearer 令牌
                    <input
                      className={control}
                      type="password"
                      required
                      minLength={20}
                      autoComplete="new-password"
                      name="token"
                      placeholder="请输入 20 位以上独立随机令牌，供本机客户端使用"
                    />
                  </label>
                </div>
                <label className={line}>
                  <input type="checkbox" required name="independent" />
                  我确认启用的上游均独立授权，允许按协议和模型匹配转发请求，包括同组无可用账号时跨组切换，并遵守服务商的共同限额。
                </label>
              </>
            ) : (
              <>
                <input type="hidden" name="accountId" value={selected?.id} />
                <p>
                  {selected?.name} ·{' '}
                  {editing === 'delete'
                    ? '只从本机雷达移除，保留原隔离窗口和上游账号。'
                    : '优先使用指定重置时刻，留空则按时长计时。'}
                </p>
                {editing === 'mark_cooldown' && (
                  <div className="grid gap-3 grid-cols-2">
                    <label>
                      时长（秒）
                      <input
                        className={control}
                        type="number"
                        name="cooldownSec"
                        min={1}
                        max={2592000}
                        defaultValue={selected?.windowSec}
                      />
                    </label>
                    <label>
                      重置时刻
                      <input type="datetime-local" className={control} name="resetAtMs" />
                    </label>
                  </div>
                )}
              </>
            )}
            <Button
              data-testid="ai-submit"
              loading={busy}
              type="submit"
              variant={editing === 'delete' ? 'danger' : 'primary'}
            >
              {editing === 'delete' ? '确认移除' : editing === 'gateway' ? '确认启用' : '保存'}
            </Button>
          </form>
        )}
        <section className="space-y-3">
          <div className={line}>
            <h2 className="text-sm font-semibold text-ink">账号池</h2>
            <span>按优先级排列</span>
            <Button
              size="sm"
              className="ml-auto"
              disabled={busy || !ready}
              onClick={() => void run('next_ready')}
            >
              <ArrowRightLeft size={14} />
              下一可用账号
            </Button>
          </div>
          {!list.length && (
            <article className={panel + ' py-10 text-center'}>
              <KeyRound className="mx-auto mb-3 text-accent" />
              <h3 className="text-ink text-base font-semibold">添加第一个账号</h3>
              <p className="my-2">接入公开 API 检测可用性，或绑定本机隔离环境并设置手动冷却计时。</p>
            </article>
          )}
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
            {[...list]
              .sort((a, b) => a.priority - b.priority)
              .map((a) => {
                const browser = a.mode === 'browser_profile';
                const blocked = isProviderBlocked(a, now);
                return (
                  <article
                    key={a.id}
                    data-testid="quota-account"
                    className={panel + ' space-y-3 ' + (active?.id === a.id ? 'border-accent/60' : '')}
                  >
                    <div className={line}>
                      {browser ? <Globe size={16} /> : <KeyRound size={16} />}
                      <h3 className="font-semibold text-sm text-ink break-all">{a.name}</h3>
                      <Badge>{platforms[a.provider]}</Badge>
                      <Badge variant="outline">健康 {a.healthScore}</Badge>
                      {a.id === active?.id && <Badge variant="accent">主账号</Badge>}
                      <Badge
                        variant={a.enabled ? (blocked ? 'warning' : styles[a.status]) : 'default'}
                        className="ml-auto"
                      >
                        {a.enabled ? (blocked ? '上游限流' : labels[a.status]) : '已停用'}
                      </Badge>
                    </div>
                    <div className={line + ' text-xs'}>
                      <span className="truncate">
                        {a.group || '默认组'} · 优先级 {a.priority}
                      </span>
                      <code>
                        {browser
                          ? '窗口 ' + a.profileId + ' · ' + (a.running ? '运行中' : '未运行')
                          : a.maskedKey}
                      </code>
                      <span className="ml-auto">{browser ? '手动额度计时' : time(a.lastCheckedMs)}</span>
                    </div>
                    {!browser && (
                      <div className="flex gap-2 items-center flex-wrap text-xs tabular-nums">
                        <button
                          title="编辑模型前缀"
                          onClick={() => show('set_filter', a)}
                          className="max-w-[52%] rounded-md bg-subtle border border-hairline px-2 py-1 cursor-pointer hover:border-accent break-all text-ink"
                        >
                          {a.modelFilter || '全部模型'}
                        </button>
                        <span className="ml-auto">
                          {a.todayRequests ?? 0} 次 · {(a.todayTokens ?? 0).toLocaleString()} Token ·{' '}
                          {a.avgLatencyMs ? '首包 ' + a.avgLatencyMs + ' ms' : '暂无延迟'}
                        </span>
                      </div>
                    )}
                    <Meter account={a} now={now} />
                    {a.lastError && (
                      <p className="text-xs">
                        {a.lastError}
                        {a.status === 'ready' && a.resetAtMs > now
                          ? ' · ' + duration(a.resetAtMs, now)
                          : ''}
                      </p>
                    )}
                    <div className={line}>
                      <Button
                        size="xs"
                        variant="soft"
                        disabled={busy || !a.enabled || !['ready', 'low'].includes(a.status) || blocked}
                        onClick={() => void run('activate', { accountId: a.id })}
                      >
                        {browser ? '打开隔离窗' : '设为主账号'}
                      </Button>
                      <Button
                        size="xs"
                        disabled={busy || !a.enabled || blocked || a.status === 'cooldown'}
                        onClick={() => void run(browser ? 'next_ready' : 'probe', { accountId: a.id })}
                      >
                        {browser ? '切到下一窗口' : '立刻检测'}
                      </Button>
                      {['cooldown', 'error'].includes(a.status) ? (
                        <Button
                          size="xs"
                          disabled={busy}
                          onClick={() => void run('clear_cooldown', { accountId: a.id })}
                        >
                          解除冷却
                        </Button>
                      ) : (
                        <>
                          {' '}
                          <Button
                            size="xs"
                            onClick={() => show('mark_cooldown', a)}
                            disabled={
                              blocked ||
                              a.status === 'cooldown' ||
                              a.status === 'exhausted' ||
                              a.status === 'error'
                            }
                          >
                            <Clock3 size={12} />
                            冷却
                          </Button>
                        </>
                      )}
                      <Button
                        size="xs"
                        className="ml-auto"
                        variant="ghost"
                        onClick={() => void run('toggle', { accountId: a.id })}
                      >
                        {a.enabled ? '停用' : '启用'}
                      </Button>
                      <Button size="xs" variant="ghost" onClick={() => show('delete', a)}>
                        移除
                      </Button>
                    </div>
                  </article>
                );
              })}
          </div>
        </section>
        <section className="grid gap-3 grid-cols-[1fr_1.3fr]">
          <div className={panel + ' space-y-3'}>
            <h2 className="text-sm text-ink font-semibold">切换策略</h2>
            <div className={line}>
              {[
                ['priority', '优先级顺延'],
                ['round_robin', '轮询'],
                ['highest_quota', '最高余量'],
                ['health_weighted', '智能健康加权'],
              ].map(([strategy, title]) => (
                <Button
                  key={strategy}
                  size="sm"
                  aria-pressed={strategy === v.strategy}
                  variant={strategy === v.strategy ? 'soft' : 'outline'}
                  onClick={() => void run('set_strategy', { strategy })}
                >
                  {title}
                </Button>
              ))}
            </div>
            <p className="text-xs leading-relaxed">
              同组优先，组内无可用账号时再跨组匹配协议和模型。健康分综合余量、请求成功率、连续故障和首包延迟。冷却到期后先放行一次请求。
            </p>
          </div>
          <div className={panel + ' space-y-2'}>
            <h2 className="text-sm text-ink font-semibold">近期切换</h2>
            {!v.recentSwitches.length && <p>还没有切换记录。</p>}
            {v.recentSwitches.slice(0, 5).map((log, i) => (
              <p className={line + ' text-xs'} key={log.atMs + '-' + i}>
                <time>{time(log.atMs)}</time>
                <span className="break-all text-ink">
                  {log.fromName || '未选择'} → {log.toName}
                </span>
                <span className="ml-auto">{log.reason}</span>
              </p>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}
