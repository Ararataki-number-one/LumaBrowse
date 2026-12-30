import { delayedPreview } from '../delayedPreview';
import { useRequests } from '../../runtime/useRequests';
import { guardAction } from '../../runtime/actions';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { ArrowRightLeft, Copy, ExternalLink, KeyRound, Layers, RefreshCw, Trash2 } from 'lucide-react';
import { api, isTauriRuntime } from '../../api/client';
import type { CookieParsePreview, ProfileCookiesView } from '../../api/types';
import { cn } from '../../lib/cn';
import { useFields } from '../../store/bootstrap/selectors';
import { useAppStore } from '../../store/useAppStore';
import { useTotp } from '../../runtime/totp';
import { CookieTransferModal } from '../CookieTransferModal';
import { Badge, Button, Dialog, Input, Popover, Textarea, toast } from '../ui';
import type { DrawerProps } from './types';

export function Accounts({ profile, runningSession }: DrawerProps) {
  const inspectorProfileId = profile.id;
  const bootstrap = useFields('accounts', 'profiles', 'running');
  const refreshState = useAppStore((s) => s.refreshState);
  const [cookies, setCookies] = useState<ProfileCookiesView | null>(null);
  const [cookiesLoading, setCookiesLoading] = useState(false);
  const [cookieDomainFilter, setCookieDomainFilter] = useState<string>('');
  const [cookieModalOpen, setCookieModalOpen] = useState(false);
  const [cookieTransferOpen, setCookieTransferOpen] = useState(false);
  const [cookieRawText, setCookieRawText] = useState('');
  const [cookieDomain, setCookieDomain] = useState('');
  const [cookiePreview, setCookiePreview] = useState<CookieParsePreview | null>(null);
  const [cookiePreviewErr, setCookiePreviewErr] = useState<string>('');
  const [clearCookiesConfirmOpen, setClearCookiesConfirmOpen] = useState(false);

  const cookieReads = useRequests(inspectorProfileId, runningSession?.pid);
  const imports = useRequests(cookieModalOpen, inspectorProfileId);
  const [importing, setImporting] = useState(false);
  useEffect(() => {
    setCookiePreview(null);
    setCookiePreviewErr('');
    if (!cookieModalOpen) {
      setCookieRawText('');
      setCookieDomain('');
      setImporting(false);
      return;
    }
    if (!inspectorProfileId || !cookieRawText.trim()) return;
    return delayedPreview(
      180,
      () => api.previewImportCookies(inspectorProfileId, cookieRawText.trim(), cookieDomain.trim()),
      (value) => setCookiePreview(value ?? null),
      (error) => setCookiePreviewErr(String(error))
    );
  }, [cookieDomain, cookieModalOpen, cookieRawText, inspectorProfileId]);

  const linkedAccounts = useMemo(
    () => (bootstrap?.accounts || []).filter((a) => a.profileId === inspectorProfileId),
    [bootstrap?.accounts, inspectorProfileId]
  );

  const loadCookies = useCallback(async () => {
    if (!inspectorProfileId || !cookieReads.active()) return;
    const current = cookieReads.begin();
    setCookiesLoading(true);
    try {
      const res = await api.listProfileCookies(inspectorProfileId);
      if (current()) setCookies(res || null);
    } catch (e) {
      if (current()) toast.error(`读取 Cookie 失败：${String(e)}`);
    } finally {
      if (current()) setCookiesLoading(false);
    }
  }, [inspectorProfileId, cookieReads]);

  useEffect(() => {
    void loadCookies();
  }, [loadCookies]);
  const totpMap = useTotp(linkedAccounts);

  const handleImportCookies = async () => {
    if (!cookieRawText.trim()) {
      toast.warning('请粘贴 JSON、Netscape 或 Cookie Header 文本');
      return;
    }
    if (importing) return;
    const current = imports.begin();
    setImporting(true);
    try {
      const count = await api.importProfileCookies(
        profile.id,
        cookieRawText.trim(),
        cookieDomain.trim()
      );
      if (current()) setCookieModalOpen(false);
      await loadCookies();
      toast.success(
        runningSession
          ? `已向运行中的内核实时写入 ${count} 条 Cookie`
          : `已 DPAPI 加密暂存 ${count} 条 Cookie，下次启动窗口自动注入`
      );
    } catch (e) {
      toast.error(String(e));
    } finally {
      if (current()) setImporting(false);
    }
  };

  const handleExportCookies = async (format: 'json' | 'netscape') => {
    try {
      if (!isTauriRuntime()) {
        toast.info('桌面运行态下将弹出系统文件保存框导出 Cookie');
        return;
      }
      const { save } = await import('@tauri-apps/plugin-dialog');
      const dest = await save({
        title: `导出 Cookie (${format.toUpperCase()})`,
        defaultPath: `${profile.config.name}-cookies.${format === 'json' ? 'json' : 'txt'}`,
      });
      if (!dest) return;
      const n = await api.exportProfileCookies(profile.id, format, dest);
      toast.success(`已导出 ${n} 条 Cookie`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleClearCookies = async () => {
    try {
      await api.clearProfileCookies(profile.id);
      setClearCookiesConfirmOpen(false);
      await loadCookies();
      toast.success('已清理该窗口 Cookie');
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <>
      <div className="flex flex-col gap-4">
        <div className="flex flex-col gap-2">
          <div className="flex items-center gap-1.5 text-[13px] font-semibold text-ink">
            <KeyRound className="h-3.5 w-3.5 text-accent" />
            <span>绑定平台账号 ({linkedAccounts.length})</span>
          </div>
          {linkedAccounts.length === 0 ? (
            <div className="rounded-[9px] bg-subtle border border-hairline p-3 text-[12px] text-ink-muted">
              暂无关联平台账号，可在左侧「平台账号」页绑定该窗口并托管加密密码与 2FA。
            </div>
          ) : (
            <div className="flex flex-col gap-2.5">
              {linkedAccounts.map((acc) => {
                const totp = totpMap[acc.id];
                const rem = totp?.remaining ?? 0;
                const pct = Math.max(0, Math.min(100, (rem / 30) * 100));
                return (
                  <div
                    key={acc.id}
                    data-testid={`drawer-account-card-${acc.id}`}
                    className="rounded-[11px] bg-subtle border border-strong/70 p-3 flex flex-col gap-2.5"
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5">
                          <Badge variant="accent" className="py-0 text-[10.5px]">
                            {acc.platform}
                          </Badge>
                          <span className="truncate text-[13px] font-semibold text-ink">
                            {acc.username}
                          </span>
                        </div>
                        {acc.url && (
                          <div className="mt-0.5 truncate text-[11px] text-ink-muted">
                            {acc.url}
                          </div>
                        )}
                      </div>
                      {acc.url && (
                        <Button
                          size="xs"
                          variant="outline"
                          data-testid={`drawer-acc-open-url-${acc.id}`}
                          onClick={async () => {
                            try {
                              if (runningSession) {
                                await api.createProfileTab(profile.id, acc.url);
                                toast.success(`已在当前运行窗口打开 ${acc.platform} 登录页`);
                              } else {
                                await api.openProfile(profile.id);
                                toast.success(`正在启动窗口以打开 ${acc.platform}`);
                              }
                            } catch (e) {
                              toast.error(String(e));
                            }
                          }}
                        >
                          <ExternalLink className="h-3 w-3" />
                          <span>直开登录页</span>
                        </Button>
                      )}
                    </div>

                    {acc.hasTotp && (
                      <div className="rounded-[9px] bg-canvas border border-hairline px-3 py-2 flex items-center justify-between gap-3">
                        <div className="flex flex-col gap-1 min-w-0 flex-1">
                          <div className="flex items-center justify-between text-[11px] text-ink-muted">
                            <span>动态 2FA 验证码</span>
                            <span
                              className={cn(
                                'tabular-nums font-semibold',
                                rem <= 5 ? 'text-warning' : 'text-ink-secondary'
                              )}
                            >
                              {totp ? `${rem}s 后刷新` : '计算中...'}
                            </span>
                          </div>
                          <div
                            data-testid={`drawer-totp-code-${acc.id}`}
                            className="tabular-nums font-mono text-[22px] font-bold tracking-[0.14em] text-accent leading-tight"
                          >
                            {totp ? `${totp.code.slice(0, 3)} ${totp.code.slice(3)}` : '••• •••'}
                          </div>
                          <div className="h-1 w-full overflow-hidden rounded-full bg-subtle mt-0.5">
                            <div
                              style={{ width: `${pct}%` }}
                              className={cn(
                                'h-full rounded-full transition-[width] duration-700 ease-linear',
                                rem <= 5 ? 'bg-warning' : 'bg-accent'
                              )}
                            />
                          </div>
                        </div>
                        <Button
                          size="sm"
                          variant="primary"
                          data-testid={`drawer-copy-2fa-${acc.id}`}
                          onClick={guardAction(async () => {
                            await api.copyAccountTotp(acc.id);
                            toast.success('2FA 验证码已复制');
                          })}
                        >
                          <Copy className="h-3.5 w-3.5" />
                          <span>复制 2FA</span>
                        </Button>
                      </div>
                    )}

                    <div className="flex flex-wrap items-center gap-1.5">
                      <Button
                        size="xs"
                        variant="outline"
                        onClick={async () => {
                          try {
                            if (isTauriRuntime()) await api.copyToClipboard(acc.username);
                            else if (navigator.clipboard)
                              await navigator.clipboard.writeText(acc.username);
                            toast.success('已复制账号用户名');
                          } catch (e) {
                            toast.error(String(e));
                          }
                        }}
                      >
                        <Copy className="h-3 w-3" />
                        <span>复制账号</span>
                      </Button>
                      {acc.hasPassword && (
                        <Button
                          size="xs"
                          variant="outline"
                          onClick={guardAction(async () => {
                            await api.copyAccountPassword(acc.id);
                            toast.success('密码已通过安全通道复制到剪贴板');
                          })}
                        >
                          <Copy className="h-3 w-3" />
                          <span>复制密码</span>
                        </Button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="flex flex-col gap-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="inline-flex items-center gap-1.5 text-[13px] font-semibold text-ink">
              <Layers className="h-3.5 w-3.5 text-accent" />
              <span>Cookie 管理 ({cookies?.count ?? 0})</span>
              {cookies && (
                <Badge
                  variant={cookies.live ? 'success' : cookies.count > 0 ? 'warning' : 'default'}
                  data-testid="drawer-cookie-mode-badge"
                >
                  {cookies.live
                    ? '● 实时 CDP 读取'
                    : cookies.count > 0
                      ? '○ 离线 DPAPI 暂存待注入'
                      : '离线空闲'}
                </Badge>
              )}
            </div>
            <div className="flex flex-wrap items-center gap-1">
              <Button
                size="xs"
                variant="accent"
                data-testid="drawer-cookie-import-btn"
                onClick={() => setCookieModalOpen(true)}
              >
                导入 Cookie
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="drawer-cookie-transfer-btn"
                onClick={() => setCookieTransferOpen(true)}
              >
                <ArrowRightLeft className="h-3 w-3" />
                <span>跨窗同步</span>
              </Button>
              <Button size="xs" variant="outline" onClick={() => void handleExportCookies('json')}>
                导出 JSON
              </Button>
              <Button
                size="icon-xs"
                variant="outline"
                aria-label="刷新 Cookie 列表"
                loading={cookiesLoading}
                onClick={() => void loadCookies()}
              >
                {!cookiesLoading && <RefreshCw className="h-3 w-3" />}
              </Button>
              <Popover
                open={clearCookiesConfirmOpen}
                onOpenChange={setClearCookiesConfirmOpen}
                align="end"
                trigger={
                  <Button size="icon-xs" variant="danger-outline" aria-label="清空全部 Cookie">
                    <Trash2 className="h-3 w-3" />
                  </Button>
                }
                content={
                  <div className="w-[200px] flex flex-col gap-2">
                    <div className="text-[12.5px] font-semibold text-ink">清空全部 Cookie？</div>
                    <div className="flex justify-end gap-1.5">
                      <Button
                        size="xs"
                        variant="outline"
                        onClick={() => setClearCookiesConfirmOpen(false)}
                      >
                        取消
                      </Button>
                      <Button size="xs" variant="danger" onClick={() => void handleClearCookies()}>
                        确认清空
                      </Button>
                    </div>
                  </div>
                }
              />
            </div>
          </div>

          {!cookies || cookies.count === 0 ? (
            <div className="rounded-[9px] bg-subtle border border-hairline p-3 text-[12px] text-ink-muted leading-relaxed">
              当前无可读 Cookie（支持 JSON / Netscape / Cookie Header 一键导入，离线导入将 DPAPI
              加密暂存并于下次启动自动经持久 CDP 注入）。
            </div>
          ) : (
            <div className="flex flex-col gap-2">
              <div className="flex flex-wrap gap-1">
                <button
                  type="button"
                  onClick={() => setCookieDomainFilter('')}
                  className={cn(
                    'rounded-[6px] px-2 py-0.5 text-[11px] font-medium border cursor-pointer tabular-nums',
                    cookieDomainFilter === ''
                      ? 'bg-accent-soft border-accent/30 text-accent'
                      : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover'
                  )}
                >
                  全部域名 ({cookies.count})
                </button>
                {cookies.domains.slice(0, 10).map(([dom, cnt]) => (
                  <button
                    key={dom}
                    type="button"
                    onClick={() => setCookieDomainFilter(cookieDomainFilter === dom ? '' : dom)}
                    className={cn(
                      'rounded-[6px] px-2 py-0.5 text-[11px] font-medium border cursor-pointer tabular-nums',
                      cookieDomainFilter === dom
                        ? 'bg-accent-soft border-accent/30 text-accent'
                        : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover'
                    )}
                  >
                    {dom} ({cnt})
                  </button>
                ))}
              </div>
              <div className="max-h-[220px] overflow-y-auto flex flex-col gap-1">
                {cookies.items
                  .filter((c) => !cookieDomainFilter || c.domain === cookieDomainFilter)
                  .slice(0, 50)
                  .map((c, idx) => (
                    <div
                      key={`${c.domain}-${c.name}-${idx}`}
                      data-testid="drawer-cookie-item"
                      className="flex items-center justify-between gap-2 rounded-[7px] bg-subtle border border-hairline px-2.5 py-1.5 text-[12px]"
                    >
                      <div className="flex items-center gap-1.5 min-w-0">
                        <span className="font-semibold text-ink truncate">{c.name}</span>
                        {c.httpOnly && <Badge className="text-[10px] py-0">HttpOnly</Badge>}
                        {c.secure && (
                          <Badge variant="success" className="text-[10px] py-0">
                            Secure
                          </Badge>
                        )}
                      </div>
                      <span className="tabular-nums truncate text-[11.5px] text-ink-muted">
                        {c.domain} · {c.maskedValue}
                      </span>
                    </div>
                  ))}
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Cookie Import Dialog */}
      <Dialog
        open={cookieModalOpen}
        onOpenChange={setCookieModalOpen}
        width={540}
        data-testid="cookie-import-modal"
        title="导入 Cookie（支持 JSON / Netscape / Header）"
        footer={
          <>
            <Button variant="outline" onClick={() => setCookieModalOpen(false)}>
              取消
            </Button>
            <Button variant="primary" loading={importing} onClick={() => void handleImportCookies()}>
              {cookiePreview ? `确认导入 (${cookiePreview.count} 条)` : '确认导入'}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3">
          <Input
            data-testid="cookie-import-domain-input"
            placeholder="默认域名（仅导入 Cookie Header 如 a=1; b=2 时需要，例如 .amazon.com）"
            disabled={importing}
            value={cookieDomain}
            onChange={(e) => setCookieDomain(e.target.value)}
          />
          <Textarea
            rows={7}
            data-testid="cookie-import-textarea"
            placeholder="粘贴 JSON 数组、Netscape cookies.txt 或 Cookie Header 字符串..."
            disabled={importing}
            value={cookieRawText}
            onChange={(e) => setCookieRawText(e.target.value)}
          />
          {cookiePreview && (
            <div
              data-testid="cookie-import-preview"
              className="rounded-[9px] bg-subtle border border-hairline p-2.5 flex flex-col gap-1.5 text-[12px]"
            >
              <div className="flex flex-wrap items-center gap-1.5">
                <Badge variant="success">自动识别：{cookiePreview.format.toUpperCase()}</Badge>
                <Badge variant="accent" className="tabular-nums">
                  共 {cookiePreview.count} 条有效 Cookie
                </Badge>
                <Badge>{runningSession ? '实时 CDP 立即写入' : 'DPAPI 加密暂存 · 下次启动注入'}</Badge>
              </div>
              <div className="text-ink-muted">
                涵盖域名：{cookiePreview.domains.map(([d, n]) => `${d}(${n})`).join(' · ')}
              </div>
            </div>
          )}
          {cookiePreviewErr && (
            <div className="text-[12px] text-danger">格式提示：{cookiePreviewErr}</div>
          )}
        </div>
      </Dialog>

      {cookieTransferOpen && (
        <CookieTransferModal
          sourceProfile={profile}
          allProfiles={bootstrap?.profiles ?? []}
          runningMap={new Map((bootstrap?.running ?? []).map((r) => [r.profileId, r]))}
          initialDomainFilter={cookieDomainFilter}
          onClose={() => setCookieTransferOpen(false)}
          onTransferred={() => void refreshState()}
        />
      )}
    </>
  );
}
