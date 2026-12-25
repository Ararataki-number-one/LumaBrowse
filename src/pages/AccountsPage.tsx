import React, { useDeferredValue, useEffect, useMemo, useState } from 'react';
import {
  ChevronLeft,
  ChevronRight,
  Copy,
  Edit3,
  ExternalLink,
  Eye,
  EyeOff,
  KeyRound,
  Plus,
  Search,
  ShieldCheck,
  Trash2,
  Upload,
} from 'lucide-react';
import { api } from '../api/client';
import type { PlatformAccountInput, PlatformAccountView } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useTelemetryStore } from '../store/useTelemetryStore';
import { formatProfileCode } from '../theme/tokens';
import { LumaEmptyState } from '../components/LumaEmptyState';
import { Badge, Button, Dialog, Input, Select, Textarea, toast } from '../components/ui';

export const AccountsPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const refreshState = useAppStore((s) => s.refreshState);
  const optimisticSaveAccount = useAppStore((s) => s.optimisticSaveAccount);
  const optimisticDeleteAccount = useAppStore((s) => s.optimisticDeleteAccount);
  const totpMap = useTelemetryStore((s) => s.totpByAccountId);
  const setTotpBatch = useTelemetryStore((s) => s.setTotpBatch);
  const mergeTotpBatch = useTelemetryStore((s) => s.mergeTotpBatch);

  const [search, setSearch] = useState('');
  const [profileFilter, setProfileFilter] = useState<number | undefined>(undefined);
  const [currentPage, setCurrentPage] = useState(1);
  const [pageSize, setPageSize] = useState(20);
  const [deleteTarget, setDeleteTarget] = useState<PlatformAccountView | null>(null);

  // Create / Edit modal
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<PlatformAccountView | null>(null);
  const [platform, setPlatform] = useState('');
  const [url, setUrl] = useState('');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [totpSecret, setTotpSecret] = useState('');
  const [showTotpSecret, setShowTotpSecret] = useState(false);
  const [profileId, setProfileId] = useState<number>(0);
  const [note, setNote] = useState('');
  const [saving, setSaving] = useState(false);

  // Batch CSV/TSV import modal (zero plaintext password display in DOM)
  const [batchOpen, setBatchOpen] = useState(false);
  const [batchText, setBatchText] = useState('');
  const [batchImporting, setBatchImporting] = useState(false);

  const accounts = bootstrap?.accounts ?? [];
  const profiles = useMemo(
    () => (bootstrap?.profiles ?? []).filter((p) => p.trashed === 0),
    [bootstrap?.profiles]
  );
  const profileByIdMap = useMemo(() => {
    const m = new Map<number, (typeof profiles)[number]>();
    for (const p of profiles) m.set(p.id, p);
    return m;
  }, [profiles]);

  const boundProfileFilterOptions = useMemo(() => {
    const seen = new Set<number>();
    const opts: Array<{ value: string; label: string }> = [];
    for (const a of accounts) {
      if (a.profileId > 0 && !seen.has(a.profileId)) {
        seen.add(a.profileId);
        const p = profileByIdMap.get(a.profileId);
        opts.push({
          value: String(a.profileId),
          label: p ? `${formatProfileCode(p.id)} · ${p.config.name}` : formatProfileCode(a.profileId),
        });
      }
    }
    return opts;
  }, [accounts, profileByIdMap]);

  const profileSelectOptions = useMemo(
    () =>
      modalOpen
        ? profiles.map((p) => ({
            value: String(p.id),
            label: `${formatProfileCode(p.id)} · ${p.config.name}`,
          }))
        : [],
    [modalOpen, profiles]
  );

  useEffect(() => {
    const withTotpIds = accounts.filter((a) => a.hasTotp).map((a) => a.id);
    if (withTotpIds.length === 0) {
      setTotpBatch({});
      return;
    }
    let cancelled = false;
    const tick = async () => {
      try {
        const res = await api.batchPreviewTotp(withTotpIds);
        if (!cancelled && res) setTotpBatch(res);
      } catch {
        // ignore
      }
    };
    void tick();
    const timer = window.setInterval(() => void tick(), 1000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [accounts, setTotpBatch]);

  const deferredSearch = useDeferredValue(search);
  const filtered = useMemo(() => {
    const q = deferredSearch.trim().toLowerCase();
    return accounts.filter((a) => {
      if (profileFilter !== undefined && a.profileId !== profileFilter) return false;
      if (q) {
        return [a.platform, a.username, a.url, a.note].join(' ').toLowerCase().includes(q);
      }
      return true;
    });
  }, [accounts, deferredSearch, profileFilter]);

  const maxPage = Math.max(1, Math.ceil(filtered.length / pageSize));
  const safePage = Math.min(currentPage, maxPage);
  const pagedAccounts = useMemo(
    () => filtered.slice((safePage - 1) * pageSize, safePage * pageSize),
    [filtered, pageSize, safePage]
  );

  const batchParsed = useMemo(() => {
    const lines = batchText
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter(Boolean);
    const valid: PlatformAccountInput[] = [];
    const invalid: Array<{ lineNo: number; reason: string }> = [];

    lines.forEach((line, idx) => {
      const sep = line.includes('\t') ? '\t' : ',';
      const cols = line.split(sep).map((c) => c.trim());
      if (
        idx === 0 &&
        cols.length >= 2 &&
        (/^(平台|platform)$/i.test(cols[0]) || /^(账号|username|email)$/i.test(cols[2] || ''))
      ) {
        return;
      }
      const [plat = '', loginUrl = '', user = '', pw = '', totp = '', profRaw = '', memo = ''] =
        cols;
      if (!plat || !user) {
        invalid.push({ lineNo: idx + 1, reason: '缺少平台名称或账号用户名' });
        return;
      }
      if (loginUrl && !/^https?:\/\//i.test(loginUrl)) {
        invalid.push({ lineNo: idx + 1, reason: '登录网址需以 http:// 或 https:// 开头' });
        return;
      }
      const parsedProfId = profRaw ? Number(profRaw.replace(/^LB-0*/i, '')) : 0;
      const safeProfId =
        Number.isFinite(parsedProfId) && parsedProfId > 0 ? Math.floor(parsedProfId) : 0;
      valid.push({
        profileId: safeProfId,
        platform: plat,
        url: loginUrl,
        username: user,
        password: pw || undefined,
        totpSecret: totp || undefined,
        note: memo,
      });
    });

    return { valid, invalid };
  }, [batchText]);

  const handleBatchImport = async () => {
    if (batchParsed.valid.length === 0) {
      toast.warning('未识别到可导入的有效账号行');
      return;
    }
    setBatchImporting(true);
    const t0 = performance.now();
    try {
      const created = await api.batchSaveAccounts(batchParsed.valid);
      const elapsed = Math.round(performance.now() - t0);
      const createdTotpIds = (created ?? []).filter((a) => a.hasTotp).map((a) => a.id);
      if (createdTotpIds.length > 0) {
        const freshTotp = await api.batchPreviewTotp(createdTotpIds).catch(() => null);
        if (freshTotp) {
          mergeTotpBatch(freshTotp);
        }
      }
      setBatchOpen(false);
      setBatchText('');
      await refreshState();
      toast.success(
        `单事务批量 DPAPI 加密导入 ${created?.length ?? batchParsed.valid.length} 条账号（耗时 ${elapsed} ms）`
      );
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBatchImporting(false);
    }
  };

  const openModal = (acc?: PlatformAccountView) => {
    setEditing(acc ?? null);
    setPlatform(acc?.platform ?? '');
    setUrl(acc?.url ?? '');
    setUsername(acc?.username ?? '');
    setPassword('');
    setShowPassword(false);
    setTotpSecret('');
    setShowTotpSecret(false);
    setProfileId(acc?.profileId ?? profiles[0]?.id ?? 0);
    setNote(acc?.note ?? '');
    setModalOpen(true);
  };

  const handleSave = async () => {
    if (!platform.trim() || !username.trim()) {
      toast.warning('请填写平台名称与账号用户名');
      return;
    }
    setSaving(true);
    try {
      const saved = await optimisticSaveAccount({
        id: editing?.id,
        profileId,
        platform: platform.trim(),
        url: url.trim(),
        username: username.trim(),
        password: password || undefined,
        totpSecret: totpSecret.trim() || undefined,
        keepPassword: Boolean(editing && !password),
        keepTotp: Boolean(editing && !totpSecret.trim()),
        note: note.trim(),
      });
      if (saved?.hasTotp) {
        const freshTotp = await api.batchPreviewTotp([saved.id]).catch(() => null);
        if (freshTotp) {
          mergeTotpBatch(freshTotp);
        }
      }
      setModalOpen(false);
      toast.success(editing ? '已更新平台账号' : '已保存平台账号（密码与 2FA 已 DPAPI 加密）');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col gap-2.5 px-4 pt-3 pb-3 overflow-hidden">
      {/* DPAPI Security Banner */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-hairline bg-subtle/60 px-3.5 py-2 shrink-0">
        <div className="flex items-center gap-2 text-[12.5px] text-ink-secondary">
          <ShieldCheck className="h-4 w-4 text-success shrink-0" />
          <span>
            所有平台账号密码与 TOTP 2FA 密钥均由 Windows DPAPI 硬件级加密存储，明文永不进入前端 DOM、日志或导出文件。
          </span>
        </div>
        <Badge variant="success" className="tabular-nums shrink-0">
          已保护 {bootstrap?.dpapi.encryptedAccounts ?? accounts.length} 组凭据
        </Badge>
      </div>

      {/* Toolbar */}
      <div className="flex flex-wrap items-center gap-1.5 shrink-0">
        <Button
          size="sm"
          variant="primary"
          data-testid="account-add-btn"
          onClick={() => openModal()}
        >
          <Plus className="h-3.5 w-3.5" />
          <span>新增平台账号</span>
        </Button>
        <Button
          size="sm"
          variant="outline"
          data-testid="account-batch-import-btn"
          onClick={() => setBatchOpen(true)}
        >
          <Upload className="h-3.5 w-3.5" />
          <span>批量导入账号</span>
        </Button>
        <Input
          size="sm"
          clearable
          leading={<Search className="h-3.5 w-3.5" />}
          placeholder="搜索平台、账号或备注"
          containerClassName="w-[220px]"
          value={search}
          onChange={(e) => {
            setSearch(e.target.value);
            setCurrentPage(1);
          }}
        />
        <Select
          size="sm"
          allowClear
          placeholder="按绑定窗口筛选"
          aria-label="按绑定窗口筛选"
          className="w-[190px]"
          value={profileFilter !== undefined ? String(profileFilter) : null}
          onValueChange={(v) => {
            setProfileFilter(v ? Number(v) : undefined);
            setCurrentPage(1);
          }}
          options={boundProfileFilterOptions}
        />
      </div>

      {/* Ultra-Fast Semantic Accounts Table */}
      <div className="flex flex-1 min-h-0 flex-col overflow-hidden rounded-[10px] border border-hairline bg-canvas">
        <div className="flex-1 min-h-0 overflow-auto">
          <table
            data-testid="accounts-table"
            className="w-full min-w-[920px] border-collapse text-left"
          >
            <thead className="sticky top-0 z-[5] bg-subtle border-b border-hairline text-[11.5px] font-semibold text-ink-secondary">
              <tr>
                <th className="py-2 px-3 w-[186px]">平台与登录网址</th>
                <th className="py-2 px-3 w-[232px]">账号 / 邮箱</th>
                <th className="py-2 px-3 w-[166px]">绑定浏览器窗口</th>
                <th className="py-2 px-3 w-[220px]">实时 2FA 动态验证码 (RFC 6238)</th>
                <th className="py-2 px-3 w-[220px]">操作</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-hairline text-[12.5px]">
              {pagedAccounts.length === 0 ? (
                <tr>
                  <td colSpan={5} className="p-0">
                    {accounts.length === 0 ? (
                      <LumaEmptyState
                        testId="accounts-empty-state"
                        compact
                        icon={<KeyRound className="h-5 w-5" />}
                        title="平台账号凭据库为空"
                        description="安全托管各业务平台账密与 RFC 6238 TOTP 动态 2FA，全部凭据仅由本机 DPAPI 硬件加密。"
                        ctaLabel="新增平台账号"
                        ctaIcon={<Plus className="h-3.5 w-3.5" />}
                        ctaTestId="accounts-empty-add-btn"
                        onCta={() => openModal()}
                        secondaryLabel="批量导入账号"
                        secondaryIcon={<Upload className="h-3.5 w-3.5" />}
                        onSecondary={() => setBatchOpen(true)}
                      />
                    ) : (
                      <LumaEmptyState
                        testId="accounts-empty-filtered"
                        compact
                        icon={<Search className="h-5 w-5" />}
                        title="没有匹配的平台账号"
                        description="请清空搜索关键词或窗口筛选条件查看全部加密凭据。"
                        ctaLabel="清空筛选条件"
                        onCta={() => {
                          setSearch('');
                          setProfileFilter(undefined);
                        }}
                      />
                    )}
                  </td>
                </tr>
              ) : (
                pagedAccounts.map((a) => {
                  const prof = profileByIdMap.get(a.profileId);
                  const totp = a.hasTotp ? totpMap[a.id] : undefined;
                  return (
                    <tr
                      key={a.id}
                      data-row-key={a.id}
                      data-account-row={a.id}
                      className="hover:bg-subtle/70 transition-colors duration-75"
                    >
                      <td className="py-2 px-3 align-middle">
                        <div className="font-semibold text-ink truncate max-w-[185px]">
                          {a.platform}
                        </div>
                        <div className="text-[11px] text-ink-muted truncate max-w-[185px]">
                          {a.url || '未填登录地址'}
                        </div>
                      </td>
                      <td className="py-2 px-3 align-middle">
                        <span
                          title={a.username}
                          className="luma-selectable text-ink truncate block max-w-[222px]"
                        >
                          {a.username}
                        </span>
                      </td>
                      <td className="py-2 px-3 align-middle">
                        {prof ? (
                          <button
                            type="button"
                            onClick={() => setInspectorProfileId(prof.id)}
                            className="inline-flex max-w-[152px] items-center rounded-[6px] bg-accent-soft border border-accent/25 px-1.5 py-0.5 text-[11px] font-medium text-accent truncate cursor-pointer hover:brightness-95"
                          >
                            {formatProfileCode(prof.id)} · {prof.config.name}
                          </button>
                        ) : (
                          <Badge>未绑定窗口</Badge>
                        )}
                      </td>
                      <td className="py-2 px-3 align-middle">
                        {!a.hasTotp ? (
                          <span className="text-[12px] text-ink-muted">未配置 2FA</span>
                        ) : (
                          <div className="flex items-center gap-2.5">
                            <span
                              className="tabular-nums font-mono text-[15.5px] font-bold tracking-[0.06em] text-accent"
                              data-testid={`totp-code-${a.id}`}
                            >
                              {totp ? `${totp.code.slice(0, 3)} ${totp.code.slice(3)}` : '--- ---'}
                            </span>
                            {totp && (
                              <div className="w-[58px]">
                                <div className="h-1.5 overflow-hidden rounded-full bg-subtle">
                                  <div
                                    style={{
                                      width: `${Math.round((totp.remaining / Math.max(1, totp.period)) * 100)}%`,
                                    }}
                                    className={cn(
                                      'h-full rounded-full transition-[width] duration-700 ease-linear',
                                      totp.remaining <= 6
                                        ? 'bg-danger'
                                        : totp.remaining <= 10
                                          ? 'bg-warning'
                                          : 'bg-accent'
                                    )}
                                  />
                                </div>
                                <div
                                  className={cn(
                                    'tabular-nums text-[11px] font-medium text-center mt-0.5',
                                    totp.remaining <= 6
                                      ? 'text-danger font-semibold'
                                      : totp.remaining <= 10
                                        ? 'text-warning font-semibold'
                                        : 'text-ink-secondary'
                                  )}
                                >
                                  {totp.remaining}s
                                </div>
                              </div>
                            )}
                          </div>
                        )}
                      </td>
                      <td className="py-2 px-3 align-middle">
                        <div className="inline-flex items-center gap-1">
                          {a.hasPassword && (
                            <Button
                              size="xs"
                              variant="outline"
                              onClick={async () => {
                                await api.copyAccountPassword(a.id);
                                toast.success('密码已通过 Windows DPAPI 安全通道复制到剪贴板');
                              }}
                            >
                              <Copy className="h-3 w-3" />
                              <span>密码</span>
                            </Button>
                          )}
                          {a.hasTotp && (
                            <Button
                              size="xs"
                              variant="outline"
                              className="border-accent/35 text-accent hover:bg-accent-soft"
                              onClick={async () => {
                                const res = await api.copyAccountTotp(a.id);
                                toast.success(`已复制 2FA 验证码 ${res.code}`);
                              }}
                            >
                              复制 2FA
                            </Button>
                          )}
                          {a.profileId > 0 && (
                            <Button
                              size="xs"
                              variant="outline"
                              onClick={async () => {
                                try {
                                  await api.openAccountInProfile(a.id);
                                  toast.success('已在关联窗口中打开登录页');
                                } catch (e) {
                                  toast.error(String(e));
                                }
                              }}
                            >
                              <ExternalLink className="h-3 w-3" />
                              <span>打开</span>
                            </Button>
                          )}
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            aria-label={`编辑账号 ${a.platform} ${a.username}`}
                            onClick={() => openModal(a)}
                          >
                            <Edit3 className="h-3.5 w-3.5" />
                          </Button>
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            className="text-ink-muted hover:bg-danger-soft hover:text-danger focus-visible:text-danger"
                            aria-label={`删除账号 ${a.platform} ${a.username}`}
                            onClick={() => setDeleteTarget(a)}
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </Button>
                        </div>
                      </td>
                    </tr>
                  );
                })
              )}
            </tbody>
          </table>
        </div>

        {/* Pagination Bar */}
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-hairline bg-subtle/40 px-3 py-1.5 text-[12px] text-ink-secondary">
          <div className="flex items-center gap-2 tabular-nums">
            <span>共 {filtered.length} 条平台账号</span>
            <Select
              size="sm"
              aria-label="每页条数"
              className="w-[88px]"
              value={String(pageSize)}
              onValueChange={(v) => {
                if (!v) return;
                setPageSize(Number(v));
                setCurrentPage(1);
              }}
              options={[
                { value: '20', label: '20 条/页' },
                { value: '50', label: '50 条/页' },
                { value: '100', label: '100 条/页' },
              ]}
            />
          </div>
          <div className="flex items-center gap-1 tabular-nums">
            <Button
              size="icon-xs"
              variant="outline"
              aria-label="上一页"
              disabled={safePage <= 1}
              onClick={() => setCurrentPage((p) => Math.max(1, p - 1))}
            >
              <ChevronLeft className="h-3.5 w-3.5" />
            </Button>
            <span className="px-2 text-[11.5px] font-medium text-ink">
              {safePage} / {maxPage}
            </span>
            <Button
              size="icon-xs"
              variant="outline"
              aria-label="下一页"
              disabled={safePage >= maxPage}
              onClick={() => setCurrentPage((p) => Math.min(maxPage, p + 1))}
            >
              <ChevronRight className="h-3.5 w-3.5" />
            </Button>
          </div>
        </div>
      </div>

      {/* Create / Edit Account Dialog */}
      <Dialog
        open={modalOpen}
        onOpenChange={setModalOpen}
        width={480}
        title={
          <span className="inline-flex items-center gap-2">
            <KeyRound className="h-4 w-4 text-accent" />
            <span>{editing ? '编辑平台账号' : '新增平台账号'}</span>
          </span>
        }
        footer={
          <>
            <Button variant="outline" onClick={() => setModalOpen(false)}>
              取消
            </Button>
            <Button variant="primary" loading={saving} onClick={() => void handleSave()}>
              安全保存
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-2.5">
          <Input
            data-testid="account-platform-input"
            placeholder="平台名称（如 Amazon JP / TikTok Shop / Google Ads）"
            value={platform}
            onChange={(e) => setPlatform(e.target.value)}
          />
          <Input
            placeholder="登录网址（可选，如 https://sellercentral.amazon.co.jp/）"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
          />
          <Input
            data-testid="account-username-input"
            placeholder="账号 / 登录邮箱"
            value={username}
            onChange={(e) => setUsername(e.target.value)}
          />
          <Input
            type={showPassword ? 'text' : 'password'}
            data-testid="account-password-input"
            placeholder={
              editing?.hasPassword
                ? '留空保持当前 DPAPI 加密密码，输入新密码则覆盖'
                : '登录密码（写入后自动 DPAPI 加密）'
            }
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            trailing={
              <button
                type="button"
                aria-label={showPassword ? '隐藏密码' : '显示密码'}
                onClick={() => setShowPassword((v) => !v)}
                className="text-ink-muted hover:text-ink cursor-pointer"
              >
                {showPassword ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
              </button>
            }
          />
          <Input
            type={showTotpSecret ? 'text' : 'password'}
            data-testid="account-totp-input"
            placeholder={
              editing?.hasTotp
                ? '留空保持当前 TOTP 密钥，输入新 Base32 或 otpauth:// 则覆盖'
                : '2FA TOTP 密钥（Base32 如 JBSWY3DPEHPK3PXP 或 otpauth:// URI）'
            }
            value={totpSecret}
            onChange={(e) => setTotpSecret(e.target.value)}
            trailing={
              <button
                type="button"
                aria-label={showTotpSecret ? '隐藏密钥' : '显示密钥'}
                onClick={() => setShowTotpSecret((v) => !v)}
                className="text-ink-muted hover:text-ink cursor-pointer"
              >
                {showTotpSecret ? (
                  <EyeOff className="h-3.5 w-3.5" />
                ) : (
                  <Eye className="h-3.5 w-3.5" />
                )}
              </button>
            }
          />
          <Select
            allowClear
            aria-label="绑定浏览器窗口"
            className="w-full"
            placeholder="绑定到指定浏览器窗口"
            value={profileId ? String(profileId) : null}
            onValueChange={(v) => setProfileId(v ? Number(v) : 0)}
            options={profileSelectOptions}
          />
          <Input
            placeholder="备注（可选）"
            value={note}
            onChange={(e) => setNote(e.target.value)}
          />
        </div>
      </Dialog>

      {/* Batch CSV/TSV Import Dialog */}
      <Dialog
        open={batchOpen}
        onOpenChange={(open) => {
          setBatchOpen(open);
          if (!open) setBatchText('');
        }}
        width={640}
        title={
          <span className="inline-flex items-center gap-2">
            <Upload className="h-4 w-4 text-accent" />
            <span>批量导入平台账号（单事务 DPAPI 硬件加密）</span>
          </span>
        }
        footer={
          <>
            <Button
              variant="outline"
              onClick={() => {
                setBatchOpen(false);
                setBatchText('');
              }}
            >
              取消
            </Button>
            <Button
              variant="primary"
              data-testid="account-batch-submit-btn"
              loading={batchImporting}
              disabled={batchParsed.valid.length === 0}
              onClick={() => void handleBatchImport()}
            >
              安全导入 ({batchParsed.valid.length} 条)
            </Button>
          </>
        }
      >
        <div data-testid="account-batch-modal" className="flex flex-col gap-3">
          <div className="text-[12px] text-ink-secondary leading-relaxed">
            每行一条，支持英文逗号 (CSV) 或制表符 (TSV) 分隔：
            <code className="ml-1 rounded bg-subtle px-1 py-0.5 font-mono text-[11px]">
              平台,网址,账号,密码,2FA密钥,绑定窗口ID,备注
            </code>
          </div>
          <Textarea
            rows={7}
            data-testid="account-batch-textarea"
            placeholder={
              'Amazon JP,https://sellercentral.amazon.co.jp/,shop01@example.com,Pass#2026,JBSWY3DPEHPK3PXP,1,主力店铺\nTikTok Shop,https://seller.tiktok.com/,ads02@example.com,Pass#2026,,2,美区投放'
            }
            value={batchText}
            onChange={(e) => setBatchText(e.target.value)}
          />
          <div
            data-testid="account-batch-preview"
            className="rounded-[9px] bg-subtle border border-hairline px-3 py-2 flex flex-col gap-1.5"
          >
            <div className="flex items-center justify-between text-[12px]">
              <span className="font-semibold text-ink">
                实时解析预览（密码与 2FA 密钥严格脱敏不回显）
              </span>
              <div className="flex items-center gap-1.5">
                <Badge variant="success" className="tabular-nums">
                  有效 {batchParsed.valid.length} 条
                </Badge>
                {batchParsed.invalid.length > 0 && (
                  <Badge variant="danger" className="tabular-nums">
                    异常 {batchParsed.invalid.length} 行
                  </Badge>
                )}
              </div>
            </div>
            {batchParsed.valid.length > 0 && (
              <div className="max-h-[132px] overflow-y-auto flex flex-col gap-1">
                {batchParsed.valid.slice(0, 6).map((item, idx) => (
                  <div
                    key={`${item.platform}-${item.username}-${idx}`}
                    className="flex items-center justify-between gap-2 text-[12px]"
                  >
                    <span className="truncate text-ink">
                      <strong>{item.platform}</strong> · {item.username}
                      {item.profileId > 0 ? ` · ${formatProfileCode(item.profileId)}` : ''}
                    </span>
                    <div className="flex items-center gap-1 shrink-0">
                      {item.password && (
                        <Badge variant="success" className="text-[10.5px] py-0">
                          密码 ●●●●
                        </Badge>
                      )}
                      {item.totpSecret && (
                        <Badge variant="accent" className="text-[10.5px] py-0">
                          2FA 已识别
                        </Badge>
                      )}
                    </div>
                  </div>
                ))}
                {batchParsed.valid.length > 6 && (
                  <div className="text-[11px] text-ink-muted">
                    …其余 {batchParsed.valid.length - 6} 条有效账号将在提交后通过单事务 DPAPI 加密落盘
                  </div>
                )}
              </div>
            )}
            {batchParsed.invalid.length > 0 && (
              <div className="text-[11.5px] text-danger">
                {batchParsed.invalid
                  .slice(0, 3)
                  .map((e) => `第 ${e.lineNo} 行：${e.reason}`)
                  .join('；')}
              </div>
            )}
          </div>
        </div>
      </Dialog>

      {/* Delete Confirm Dialog */}
      <Dialog
        open={Boolean(deleteTarget)}
        onOpenChange={(open) => {
          if (!open) setDeleteTarget(null);
        }}
        width={420}
        title={`删除账号「${deleteTarget?.platform || ''} · ${deleteTarget?.username || ''}」？`}
        footer={
          <>
            <Button variant="outline" onClick={() => setDeleteTarget(null)}>
              取消
            </Button>
            <Button
              variant="danger"
              data-testid="account-delete-confirm-btn"
              onClick={async () => {
                if (!deleteTarget) return;
                const id = deleteTarget.id;
                setDeleteTarget(null);
                await optimisticDeleteAccount(id);
                toast.success('已删除平台账号');
              }}
            >
              确认删除
            </Button>
          </>
        }
      >
        <div className="text-[12.5px] text-ink-secondary">
          将永久移除该条 DPAPI 加密凭据与 2FA 密钥，操作不可撤销。
        </div>
      </Dialog>
    </div>
  );
};
