import { useRequests } from '../runtime/useRequests';
import { observe } from '../runtime/lifecycle';
import { visibleInterval } from '../runtime/visibleInterval';
import { useState, useEffect, useRef, useCallback } from 'react';
import {
  Monitor,
  Smartphone,
  Cloud,
  RefreshCw,
  ArrowUpFromLine,
  ArrowDownToLine,
  ShieldCheck,
  Copy,
  Cable,
  ExternalLink,
  Download,
} from 'lucide-react';
import { api } from '../api/client';
import type { CloudSyncConfigView, CloudDiff, CompanionStatus, AdbDevice } from '../api/types';
import { Button, Input, Switch, Badge, toast } from '../components/ui';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';

const panel =
  'min-w-0 rounded-xl border border-hairline bg-canvas p-3.5 flex flex-col gap-2.5 text-xs text-ink-secondary';
const heading = 'flex flex-wrap items-center gap-2 text-[14px] font-semibold text-ink';
const row = 'flex items-center flex-wrap gap-2';
const icon = 'text-accent bg-accent-soft rounded-lg p-1.5 size-8';
const saved = '已 DPAPI 加密保存';
const report = (e: unknown) => toast.error(String(e));

function Companions() {
  const [status, setStatus] = useState<CompanionStatus>();
  const [devices, setDevices] = useState<AdbDevice[]>([]);
  const [address, setAddress] = useState('');
  const [progress, setProgress] = useState<number>();
  const [busy, setBusy] = useState(false);
  const reads = useRequests();
  const events = useRef(0);
  const refresh = useCallback(async () => {
    const current = reads.begin();
    const version = events.current;
    const s = await api.companionStatus();
    if (!current()) return;
    setStatus((old) => old && events.current !== version
      ? { ...s, recentRemoteControls: old.recentRemoteControls } : s);
    const list = s.scrcpy.adbInstalled ? await api.listAdb() : [];
    if (current()) setDevices(list);
  }, [reads]);
  useEffect(() => {
    void refresh().catch(report);
    const listeners = [
      observe(api.onScrcpy, ({ percent }) => setProgress(percent)),
      observe(api.onRemote, (e) => {
        events.current++;
        setStatus(
          (s) => s && { ...s, recentRemoteControls: [e, ...s.recentRemoteControls.slice(0, 11)] }
        );
      }),
    ];
    const t = visibleInterval(() => {
      if (!document.hidden) void refresh().catch(() => {});
    }, 30000);
    return () => {
      t();
      listeners.forEach((off) => off());
    };
  }, [refresh]);
  async function run(fn: () => Promise<void>) {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
      setProgress(undefined);
    }
  }
  const a = status?.apollo,
    s = status?.scrcpy;
  const addressText = a?.hostAddresses.map((ip) => ip + ':' + a.httpsPort).join(' · ');
  const guidance = [addressText, a?.guidance].filter(Boolean).join(' · ');
  const open = (url: string) => void api.openCompanion(url).catch(report);
  return (
    <section id="companions" className="flex flex-col gap-2.5" data-testid="sync-companions">
      <div className={row}>
        <h2 className={heading}>
          外置开源伴侣
          <span className="text-xs font-normal text-ink-muted">独立运行 · 零许可污染</span>
        </h2>
        <Button
          className="ml-auto"
          size="xs"
          variant="ghost"
          loading={busy && progress === undefined}
          onClick={() => void run(refresh)}
        >
          <RefreshCw size={13} />
          刷新检测
        </Button>
      </div>
      <div className="grid gap-3 lg:grid-cols-2">
        <article className={panel} data-testid="apollo-card">
          <div className={heading}>
            <Monitor className={icon} />
            Apollo 虚拟屏远控
            <Badge className="ml-auto" variant={a?.running ? 'success' : 'default'}>
              {!a
                ? '检测中'
                : a.running
                  ? a.serviceName + ' 运行中'
                  : a.installed
                    ? '已安装 · 未运行'
                    : '未安装'}
            </Badge>
          </div>
          <div className="flex flex-col gap-1.5 leading-relaxed">
            <div className="font-medium text-ink break-all flex gap-2 items-center">
              手机控电脑　
              <span className="font-mono text-ink-secondary">
                {addressText || '局域网待连接 · 47984'}
              </span>
            </div>
            {!!a?.networkEndpoints?.length && <div className={row}>{a.networkEndpoints.map(e=><Button key={e.address+e.kind} size="xs" title="复制地址" onClick={()=>void api.copyToClipboard(e.address).then(()=>toast.success('地址已复制')).catch(report)}>{e.label} · {e.address}<Copy size={11}/></Button>)}</div>}
            <p>
              在 Apollo 启用 SudoVDA 虚拟屏，手机使用{' '}
              <button
                className="text-accent hover:underline cursor-pointer"
                disabled={!a}
                onClick={() => a && open(a.artemisDownloadUrl)}
              >
                Artemis
              </button>{' '}
              或{' '}
              <button
                className="text-accent hover:underline cursor-pointer"
                disabled={!a}
                onClick={() => a && open(a.moonlightDownloadUrl)}
              >
                Moonlight
              </button>{' '}
              配对，电脑熄屏后仍可远控。
            </p>
          </div>
          <div className={row}>
            <Button
              size="sm"
              variant="soft"
              disabled={!a}
              onClick={() => a && open(a.running ? a.webUiUrl : a.downloadUrl)}
            >
              <ExternalLink size={14} />
              {a?.running
                ? '打开 Apollo 控制台 (47990)'
                : a?.installed
                  ? '查看 Apollo 官方版本'
                  : '前往官方下载 Apollo'}
            </Button>
            <Button
              size="sm"
              disabled={!a}
              onClick={() =>
                void api
                  .copyToClipboard(guidance)
                  .then(() => toast.success('已复制配对指引'))
                  .catch(report)
              }
            >
              <Copy size={13} />
              复制配对指引
            </Button>
          </div>
          <div className="mt-auto flex items-center flex-wrap gap-2 border-t border-hairline pt-2.5">
            <Badge variant="success">pc.control 就绪</Badge>
            <span data-testid="remote-activity">
              {status?.recentRemoteControls[0]?.message || '已配对手机可直接管理窗口'}
            </span>
          </div>
        </article>
        <article className={panel} data-testid="scrcpy-card">
          <div className={heading}>
            <Smartphone className={icon} />
            scrcpy 键鼠反控手机<Badge className="ml-auto">Apache-2.0</Badge>
          </div>
          <div className={row}>
            <span>scrcpy.exe　{s?.installed ? s.version : s ? '未安装' : '检测中'}</span>
            <span className="text-ink-muted">·</span>
            <span>adb.exe　{s?.adbInstalled ? s.adbVersion : s ? '未安装' : '检测中'}</span>
          </div>
          {s &&
            (!s.installed || !s.adbInstalled) &&
            (progress === undefined ? (
              <div>
                <Button
                  variant="soft"
                  size="sm"
                  onClick={() =>
                    void run(async () => {
                      setProgress(0);
                      await api.installScrcpy();
                      await refresh();
                    })
                  }
                  disabled={busy}
                >
                  <Download size={14} />
                  一键下载官方 scrcpy
                </Button>
              </div>
            ) : (
              <div className={row}>
                <progress className="flex-1 accent-accent" max={100} value={progress} />
                {progress}%
                <Button size="xs" onClick={() => void api.cancelScrcpy().catch(report)}>
                  取消
                </Button>
              </div>
            ))}
          <div className="flex flex-wrap gap-2 items-center">
            <Cable size={15} />
            无线 ADB
            <Input
              containerClassName="flex-1"
              className="flex-1 min-w-0"
              size="sm"
              aria-label="无线调试地址"
              placeholder="192.168.x.x:5555"
              value={address}
              onChange={(e) => setAddress(e.target.value)}
            />
            <Button
              size="sm"
              disabled={!address || busy || !s?.adbInstalled}
              onClick={() =>
                void run(async () => {
                  await api.connectAdb(address);
                  await refresh();
                })
              }
            >
              连接
            </Button>
          </div>
          <div className="mt-auto border-t border-hairline pt-2.5 space-y-2">
            {devices.length ? (
              devices.map((d) => (
                <div className={row} key={d.serial}>
                  <span className="break-all">
                    {d.model || d.serial} · {d.transport} · {d.state}
                  </span>
                  <Button
                    className="ml-auto"
                    size="xs"
                    variant="soft"
                    disabled={d.state !== 'device' || !s?.installed}
                    onClick={() => void run(() => api.launchScrcpy({ serial: d.serial }))}
                  >
                    启动投屏控制
                  </Button>
                </div>
              ))
            ) : (
              <div className={row}>
                连接 USB 或开启无线调试后刷新
                <Button className="ml-auto" size="xs" disabled variant="soft">
                  启动投屏控制
                </Button>
              </div>
            )}
          </div>
        </article>
      </div>
    </section>
  );
}

function CloudCard({ initial }: { initial: CloudSyncConfigView }) {
  const [cfg, set] = useState(initial);
  const [dirty, change] = useState(false);
  const [busy, working] = useState('');
  const [notice, show] = useState(initial.lastError);
  const [diff, preview] = useState<CloudDiff>();
  const [ids, select] = useState<string[]>([]);
  const [wb, include] = useState(true);
  const secret = useRef<HTMLInputElement>(null);
  const pass = useRef<HTMLInputElement>(null);
  const s3 = cfg.provider === 's3';
  const pending = !!busy;
  const disabled = pending || dirty || !cfg.enabled;
  function update(p: Partial<CloudSyncConfigView>) {
    const destinationChanged =
      p.endpoint !== undefined ||
      p.bucket !== undefined ||
      p.pathStyle !== undefined ||
      p.provider !== undefined;
    set({
      ...cfg,
      ...(destinationChanged
        ? { hasPassword: false, hasSecretAccessKey: false, lastSyncAtMs: 0 }
        : {}),
      ...p,
    });
    change(true);
    preview(undefined);
    show('');
  }
  function field(
    key: 'endpoint' | 'username' | 'prefix' | 'accessKeyId' | 'bucket' | 'region',
    label: string,
    placeholder = ''
  ) {
    return (
      <label className="flex flex-col gap-1">
        {label}
        <Input
          data-testid={'cloud-' + key}
          placeholder={placeholder}
          value={cfg[key]}
          onChange={(e) => update({ [key]: e.target.value })}
        />
      </label>
    );
  }
  async function perform(task: string, fn: () => Promise<unknown>) {
    working(task);
    show('');
    try {
      await fn();
      set(await api.cloudConfig());
      change(false);
      show(task);
    } catch (e) {
      show(String(e));
      toast.error(String(e));
    } finally {
      working('');
    }
  }
  const save = () =>
    perform('配置已保存', async () => {
      const input = {
        ...cfg,
        [s3 ? 'secretAccessKey' : 'password']: secret.current?.value,
        passphrase: pass.current?.value,
      };
      if (secret.current) secret.current.value = '';
      if (pass.current) pass.current.value = '';
      await api.saveCloud(input);
    });
  return (
    <section className={panel} id="cloud" data-testid="cloud-sync-card">
      <div className={row}>
        <Cloud className={icon} />
        <h2 className={heading}>零知识云同步</h2>
        <span>BYO WebDAV / S3 · age v1 加密</span>
        <div className="ml-auto flex gap-2 items-center">
          {cfg.lastSyncAtMs > 0 && (
            <Badge variant="success" data-testid="cloud-last">
              {cfg.lastDirection === 'push' ? '已上传' : '已恢复'} ·{' '}
              {new Date(cfg.lastSyncAtMs).toLocaleString('zh-CN', { hour12: false })} ·{' '}
              {cfg.lastSnapshotSha256.slice(0, 12)}
            </Badge>
          )}
          <span className="text-ink-secondary">{cfg.enabled ? '已启用' : '未启用'}</span>
          <Switch
            aria-label="启用云同步"
            data-testid="cloud-enabled"
            size="sm"
            checked={cfg.enabled}
            disabled={pending}
            onCheckedChange={(enabled) => update({ enabled,autoSyncEnabled:enabled&&cfg.autoSyncEnabled })}
          />
        </div>
      </div>
      <fieldset disabled={pending} className="flex flex-col gap-2.5 min-w-0">
        <div className={row}>
          <div className="inline-flex rounded-lg gap-0.5 bg-subtle p-0.5">
            {(['webdav', 's3'] as const).map((provider) => (
              <button
                type="button"
                key={provider}
                aria-pressed={cfg.provider === provider}
                className="cursor-pointer rounded-md px-3 py-1.5 font-medium aria-pressed:bg-canvas aria-pressed:shadow-sm aria-pressed:text-accent"
                onClick={() => {
                  if (provider !== cfg.provider) {
                    if (secret.current) secret.current.value = '';
                    update({ provider, hasPassword: false, hasSecretAccessKey: false });
                  }
                }}
              >
                {provider === 's3' ? 'S3 / R2' : 'WebDAV'}
              </button>
            ))}
          </div>
          <label className="flex items-center gap-1.5">
            <input
              type="checkbox"
              checked={s3 ? cfg.pathStyle : cfg.bearer}
              onChange={(e) =>
                update(s3 ? { pathStyle: e.target.checked } : { bearer: e.target.checked })
              }
            />
            {s3 ? '路径式访问' : 'Bearer 认证'}
          </label>
          <label className="flex items-center gap-1.5" title="仅 HTTPS。环境、全局账号和工作台变更 15 秒后自动加密上传">
          <input type="checkbox" data-testid="auto-sync" disabled={!cfg.enabled} checked={!!cfg.autoSyncEnabled} onChange={e=>update({autoSyncEnabled:e.target.checked})}/>自动备份 · 15 秒</label>
          <label className="flex items-center gap-1.5" title="仅勾选时备份和恢复。密钥在 age 快照内另行加密，不含网关令牌。新恢复的账号默认停用。"><input data-testid="cloud-ai-pool" type="checkbox" checked={!!cfg.includeAiPool} onChange={e=>update({includeAiPool:e.target.checked})}/>加密备份 AI 账号池</label>
          <span className="ml-auto flex items-center gap-1 text-ink-muted">
            <ShieldCheck size={14} />
            凭据由 Windows DPAPI 保护，恢复时需使用相同口令
          </span>
        </div>
        <div className="grid grid-cols-2 gap-x-4 gap-y-2">
          {field(
            'endpoint',
            '服务地址 Endpoint',
            s3 ? 'https://s3.example.com' : 'https://dav.example.com'
          )}
          {field('prefix', '远端路径前缀', '/lumapocket-sync/')}
          {s3 && field('bucket', 'Bucket')}
          {s3 && field('region', 'Region', 'auto')}
          {s3
            ? field('accessKeyId', 'AccessKey ID')
            : field('username', cfg.bearer ? '账号（可留空）' : '账号')}
          <label className="flex flex-col gap-1">
            {s3 ? '密钥 Secret Access Key' : cfg.bearer ? 'Bearer Token' : '密钥 Password'}
            <Input
              ref={secret}
              type="password"
              data-testid="cloud-password"
              autoComplete="new-password"
              onChange={() => update({})}
              placeholder={(s3 ? cfg.hasSecretAccessKey : cfg.hasPassword) ? saved : '输入访问密钥'}
            />
          </label>
          <label className="flex flex-col gap-1">
            端到端加密口令 (age v1)
            <Input
              ref={pass}
              type="password"
              data-testid="cloud-passphrase"
              autoComplete="new-password"
              onChange={() => update({})}
              placeholder={cfg.hasPassphrase ? saved : '设置独立口令并妥善保管'}
            />
          </label>
          <div className="self-end flex flex-wrap min-h-8 items-center gap-2">
            <Button variant="outline" onClick={() => void save()}>
              保存配置
            </Button>
            <Button
              variant="outline"
              disabled={disabled}
              onClick={() => void perform('连接成功', api.testCloud)}
            >
              测试连接
            </Button>
            <span role="status" className="text-ink-secondary">
              {pending ? '处理中…' : dirty ? '请先保存配置' : notice}
            </span>
          </div>
        </div>
      </fieldset>
      <div className={row + ' border-t border-hairline pt-3'}>
        <Button
          disabled={disabled}
          variant="soft"
          loading={busy === '已加密上传'}
          onClick={() => {
            preview(undefined);
            void perform('已加密上传', api.pushCloud);
          }}
        >
          <ArrowUpFromLine size={14} />
          立即加密上传
        </Button>
        <Button
          disabled={disabled}
          variant="outline"
          loading={busy === '校验通过'}
          onClick={() =>
            void perform('校验通过', async () => {
              preview(undefined);
              const d = await api.previewCloud();
              select(d.profiles.environments.map((e) => e.syncUuid));
              include(true);
              preview(d);
            })
          }
        >
          <ArrowDownToLine size={14} />
          预览并从云端恢复
        </Button>
        <span className="ml-auto text-ink-muted">
          已同步环境、全局账号和工作台 · 上传保留历史快照
        </span>
      </div>
      {diff && (
        <div
          className="rounded-lg border border-hairline bg-subtle/60 p-3 flex flex-col gap-2.5"
          data-testid="cloud-diff"
        >
          <div className={row}>
            <strong className="text-ink">{diff.fallback ? "当前快照不可用，正在预览上一份备份" : "恢复预览"}</strong>
            <Badge variant="success">SHA-256 已验证</Badge>
            <span>
              新增 {diff.profiles.newCount} · 更新 {diff.profiles.updateCount} · 保留本机指纹
            </span>
            <Button
              className="ml-auto"
              size="sm"
              variant="ghost"
              disabled={pending}
              onClick={() => preview(undefined)}
            >
              取消
            </Button>
            <Button
              size="sm"
              variant="soft"
              disabled={disabled || (!wb && !ids.length && !diff.vaultCount && !diff.aiPoolCount)}
              onClick={() =>
                void perform('恢复完成', async () => {
                  const result = await api.restoreCloud(ids, wb);
                  if (result.status === "RolledBack") throw new Error("恢复已回滚，可重试");
                  if (result.status === "RetryRequired") throw new Error("请重启应用完成恢复检查");
                  preview(undefined);
                  if (result.status === "Partial") throw new Error("本地恢复已提交，部分 Cookie 将在下次启动窗口时重试");
                })
              }
            >
              确认恢复
            </Button>
          </div>
          <div className="grid grid-cols-2 gap-3 rounded-lg border border-hairline bg-canvas px-3 py-2">
            <div className="space-y-1">
              <div className="text-ink-muted">快照时间</div>
              <div className="text-ink tabular-nums">
                {new Date(diff.profiles.exportedAtMs).toLocaleString('zh-CN', { hour12: false })}
              </div>
            </div>
            <div className="space-y-1">
              <div className="text-ink-muted">已选内容</div>
              <div className="text-ink">
                {ids.length} 个环境 · 合并全局账号及删除标记 {diff.vaultCount??0} 条 · {wb ? '包含工作台' : '不含工作台'}
              </div>
            </div>
          </div>
          {diff.hasAiPool&&<p className="text-xs">{cfg.includeAiPool?'含 '+(diff.aiPoolCount??0)+' 个 AI 配置。仅添加可绑定的新账号，默认停用，请核对上游后启用。':'已跳过 AI 账号池，保存启用此选项后可重新预览。'}</p>}
          {diff.profiles.environments.map((e) => (
            <label key={e.syncUuid} className={row}>
              <input
                type="checkbox"
                disabled={pending}
                checked={ids.includes(e.syncUuid)}
                onChange={(ev) =>
                  select(
                    ev.target.checked ? [...ids, e.syncUuid] : ids.filter((id) => id !== e.syncUuid)
                  )
                }
              />
              {e.name} · {e.action === 'new' ? '新增' : '更新'} · Cookie {e.cookieCount} · 账号{' '}
              {e.vaultCount} · 书签 {e.bookmarkCount}
            </label>
          ))}
          <label className={row}>
            <input
              type="checkbox"
              disabled={pending}
              checked={wb}
              onChange={(e) => include(e.target.checked)}
            />
            <span>合并工作台（变更 / 总数）</span>
            <span>便签 {diff.changes.memosMerged} / {diff.workbench.memos}</span>
            <span>网盘收藏 {diff.changes.bookmarksMerged} / {diff.workbench.cloudBookmarks}</span>
            <span>工具 {diff.changes.toolsMerged} / {diff.workbench.webTools}</span>
          </label>
          <div className="flex items-center gap-1.5 text-ink-muted border-t border-hairline pt-2">
            <ShieldCheck size={14} />
            账号和便签发生冲突时保留副本。确认前会重新下载并核对快照，内容变化时需再次预览。
          </div>
        </div>
      )}
    </section>
  );
}

export function PhaseThree() {
  const [config, set] = useState<CloudSyncConfigView>();
  const section = useSyncUpdaterStore((s) => s.phoneSection);
  useEffect(() => {
    let live = true;
    void api.cloudConfig().then((value) => { if (live) set(value); })
      .catch((error) => { if (live) report(error); });
    return () => { live = false; };
  }, []);
  useEffect(() => {
    if (section && config) {
      document.getElementById(section)?.scrollIntoView({ block: 'start' });
      useSyncUpdaterStore.getState().setPhoneSection('');
    }
  }, [config, section]);
  return (
    <>
      <Companions />
      {config && <CloudCard initial={config} />}
    </>
  );
}
