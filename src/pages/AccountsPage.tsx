import React, { useDeferredValue, useEffect, useMemo, useState } from 'react';
import {
  App as AntApp,
  Button,
  Input,
  Modal,
  Select,
  Space,
  Table,
  Tag,
  type TableColumnsType,
} from 'antd';
import {
  Copy,
  Edit3,
  ExternalLink,
  KeyRound,
  Plus,
  Search,
  ShieldCheck,
  Trash2,
  Upload,
} from 'lucide-react';
import { api } from '../api/client';
import type { PlatformAccountInput, PlatformAccountView } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { useTelemetryStore } from '../store/useTelemetryStore';
import { formatProfileCode } from '../theme/tokens';
import { LumaEmptyState } from '../components/LumaEmptyState';

export const AccountsPage: React.FC = () => {
  const { message, modal } = AntApp.useApp();
  const {
    bootstrap,
    setInspectorProfileId,
    refreshState,
    optimisticSaveAccount,
    optimisticDeleteAccount,
  } = useAppStore();
  const totpMap = useTelemetryStore((s) => s.totpByAccountId);
  const setTotpBatch = useTelemetryStore((s) => s.setTotpBatch);
  const mergeTotpBatch = useTelemetryStore((s) => s.mergeTotpBatch);

  const [search, setSearch] = useState('');
  const [profileFilter, setProfileFilter] = useState<number | undefined>(undefined);
  const [currentPage, setCurrentPage] = useState(1);
  const [pageSize, setPageSize] = useState(20);

  // Create / Edit modal
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<PlatformAccountView | null>(null);
  const [platform, setPlatform] = useState('');
  const [url, setUrl] = useState('');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [totpSecret, setTotpSecret] = useState('');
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
    const opts: Array<{ value: number; label: string }> = [];
    for (const a of accounts) {
      if (a.profileId > 0 && !seen.has(a.profileId)) {
        seen.add(a.profileId);
        const p = profileByIdMap.get(a.profileId);
        opts.push({
          value: a.profileId,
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
            value: p.id,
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

  const safePage = Math.min(currentPage, Math.max(1, Math.ceil(filtered.length / pageSize)));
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
      message.warning('未识别到可导入的有效账号行');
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
      message.success(
        `单事务批量 DPAPI 加密导入 ${created?.length ?? batchParsed.valid.length} 条账号（耗时 ${elapsed} ms）`
      );
    } catch (e) {
      message.error(String(e));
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
    setTotpSecret('');
    setProfileId(acc?.profileId ?? profiles[0]?.id ?? 0);
    setNote(acc?.note ?? '');
    setModalOpen(true);
  };

  const handleSave = async () => {
    if (!platform.trim() || !username.trim()) {
      message.warning('请填写平台名称与账号用户名');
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
      message.success(editing ? '已更新平台账号' : '已保存平台账号（密码与 2FA 已 DPAPI 加密）');
    } catch (e) {
      message.error(String(e));
    } finally {
      setSaving(false);
    }
  };

  const columns: TableColumnsType<PlatformAccountView> = [
    {
      title: '平台与登录网址',
      key: 'platform',
      width: 210,
      render: (_, a) => (
        <div>
          <div style={{ fontWeight: 600 }}>{a.platform}</div>
          <div
            style={{
              fontSize: 11.5,
              color: 'var(--luma-text-muted)',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
          >
            {a.url || '未填登录地址'}
          </div>
        </div>
      ),
    },
    {
      title: '账号 / 邮箱',
      dataIndex: 'username',
      key: 'username',
      width: 190,
      render: (val: string) => <span className="luma-selectable">{val}</span>,
    },
    {
      title: '绑定浏览器窗口',
      key: 'profile',
      width: 165,
      render: (_, a) => {
        const prof = profileByIdMap.get(a.profileId);
        return prof ? (
          <Tag
            color="blue"
            style={{ cursor: 'pointer', margin: 0 }}
            onClick={() => setInspectorProfileId(prof.id)}
          >
            {formatProfileCode(prof.id)} · {prof.config.name}
          </Tag>
        ) : (
          <Tag style={{ margin: 0 }}>未绑定窗口</Tag>
        );
      },
    },
    {
      title: '实时 2FA 动态验证码 (RFC 6238)',
      key: 'totp',
      width: 225,
      render: (_, a) => {
        if (!a.hasTotp) {
          return <span style={{ color: 'var(--luma-text-muted)', fontSize: 12 }}>未配置 2FA</span>;
        }
        const totp = totpMap[a.id];
        return (
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <span
              className="tabular-nums"
              data-testid={`totp-code-${a.id}`}
              style={{ fontSize: 16, fontWeight: 700, letterSpacing: '0.06em', color: 'var(--luma-accent)' }}
            >
              {totp ? `${totp.code.slice(0, 3)} ${totp.code.slice(3)}` : '--- ---'}
            </span>
            {totp && (
              <div style={{ width: 58 }}>
                <div className="luma-totp-track">
                  <div
                    className="luma-totp-fill"
                    style={{
                      width: `${Math.round((totp.remaining / Math.max(1, totp.period)) * 100)}%`,
                      background: totp.remaining <= 6 ? '#e11d48' : '#1684ff',
                    }}
                  />
                </div>
                <div className="tabular-nums" style={{ fontSize: 10.5, color: 'var(--luma-text-muted)', textAlign: 'center', marginTop: 2 }}>
                  {totp.remaining}s
                </div>
              </div>
            )}
          </div>
        );
      },
    },
    {
      title: '操作',
      key: 'actions',
      width: 240,
      fixed: 'right',
      render: (_, a) => (
        <Space size={4}>
          {a.hasPassword && (
            <Button
              size="small"
              icon={<Copy size={12} />}
              onClick={async () => {
                await api.copyAccountPassword(a.id);
                message.success('密码已通过 Windows DPAPI 安全通道复制到剪贴板');
              }}
            >
              密码
            </Button>
          )}
          {a.hasTotp && (
            <Button
              size="small"
              type="primary"
              ghost
              onClick={async () => {
                const res = await api.copyAccountTotp(a.id);
                message.success(`已复制 2FA 验证码 ${res.code}`);
              }}
            >
              复制 2FA
            </Button>
          )}
          {a.profileId > 0 && (
            <Button
              size="small"
              icon={<ExternalLink size={12} />}
              onClick={async () => {
                try {
                  await api.openAccountInProfile(a.id);
                  message.success('已在关联窗口中打开登录页');
                } catch (e) {
                  message.error(String(e));
                }
              }}
            >
              打开
            </Button>
          )}
          <Button
            size="small"
            type="text"
            aria-label={`编辑账号 ${a.platform} ${a.username}`}
            icon={<Edit3 size={13} />}
            onClick={() => openModal(a)}
          />
          <Button
            size="small"
            type="text"
            danger
            aria-label={`删除账号 ${a.platform} ${a.username}`}
            title={`删除账号「${a.platform} · ${a.username}」`}
            icon={<Trash2 size={13} />}
            onClick={() => {
              modal.confirm({
                title: `删除账号「${a.platform} · ${a.username}」？`,
                okText: '删除',
                okButtonProps: { danger: true },
                onOk: async () => {
                  await optimisticDeleteAccount(a.id);
                  message.success('已删除平台账号');
                },
              });
            }}
          />
        </Space>
      ),
    },
  ];

  return (
    <div className="luma-page">
      <div
        className="luma-subtle-box"
        style={{
          padding: '10px 14px',
          marginBottom: 10,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 10,
          flexShrink: 0,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <ShieldCheck size={16} color="var(--luma-success)" />
          <span style={{ fontSize: 13 }}>
            所有平台账号密码与 TOTP 2FA 密钥均由 Windows DPAPI 硬件级加密存储，明文永不进入前端 DOM、日志或导出文件。
          </span>
        </div>
        <Tag color="green" className="tabular-nums" style={{ margin: 0 }}>
          已保护 {bootstrap?.dpapi.encryptedAccounts ?? accounts.length} 组凭据
        </Tag>
      </div>

      <div className="luma-toolbar-row" style={{ paddingTop: 2 }}>
        <div className="luma-toolbar-group">
          <Button
            type="primary"
            icon={<Plus size={14} />}
            data-testid="account-add-btn"
            onClick={() => openModal()}
          >
            新增平台账号
          </Button>
          <Button
            icon={<Upload size={14} />}
            data-testid="account-batch-import-btn"
            onClick={() => setBatchOpen(true)}
          >
            批量导入账号
          </Button>
          <Input
            allowClear
            prefix={<Search size={14} color="var(--luma-text-muted)" />}
            placeholder="搜索平台、账号或备注"
            style={{ width: 220 }}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          <Select
            allowClear
            showSearch
            optionFilterProp="label"
            placeholder="按绑定窗口筛选"
            style={{ width: 190 }}
            value={profileFilter}
            onChange={(v) => {
              setProfileFilter(v);
              setCurrentPage(1);
            }}
            options={boundProfileFilterOptions}
          />
        </div>
      </div>

      <div className="luma-table-wrap">
        <Table<PlatformAccountView>
          rowKey="id"
          dataSource={pagedAccounts}
          columns={columns}
          scroll={{ x: 'max-content' }}
          pagination={{
            current: safePage,
            pageSize,
            total: filtered.length,
            showSizeChanger: true,
            pageSizeOptions: ['20', '50', '100'],
            showTotal: (t) => `共 ${t} 条平台账号`,
            onChange: (p, sz) => {
              setCurrentPage(p);
              if (sz && sz !== pageSize) setPageSize(sz);
            },
          }}
          locale={{
            emptyText:
              accounts.length === 0 ? (
                <LumaEmptyState
                  testId="accounts-empty-state"
                  compact
                  icon={<KeyRound size={20} />}
                  title="平台账号凭据库为空"
                  description="安全托管各业务平台账密与 RFC 6238 TOTP 动态 2FA，全部凭据仅由本机 DPAPI 硬件加密。"
                  ctaLabel="新增平台账号"
                  ctaIcon={<Plus size={14} />}
                  ctaTestId="accounts-empty-add-btn"
                  onCta={() => openModal()}
                  secondaryLabel="批量导入账号"
                  secondaryIcon={<Upload size={14} />}
                  onSecondary={() => setBatchOpen(true)}
                />
              ) : (
                <LumaEmptyState
                  testId="accounts-empty-filtered"
                  compact
                  icon={<Search size={20} />}
                  title="没有匹配的平台账号"
                  description="请清空搜索关键词或窗口筛选条件查看全部加密凭据。"
                  ctaLabel="清空筛选条件"
                  onCta={() => {
                    setSearch('');
                    setProfileFilter(undefined);
                  }}
                />
              ),
          }}
        />
      </div>

      {modalOpen && (
      <Modal
        title={
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
            <KeyRound size={15} color="var(--luma-accent)" />
            {editing ? '编辑平台账号' : '新增平台账号'}
          </span>
        }
        open
        onCancel={() => setModalOpen(false)}
        onOk={() => void handleSave()}
        confirmLoading={saving}
        okText="安全保存"
      >
        <Space direction="vertical" style={{ width: '100%' }} size={10}>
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
          <Input.Password
            data-testid="account-password-input"
            placeholder={editing?.hasPassword ? '留空保持当前 DPAPI 加密密码，输入新密码则覆盖' : '登录密码（写入后自动 DPAPI 加密）'}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
          />
          <Input.Password
            data-testid="account-totp-input"
            placeholder={
              editing?.hasTotp
                ? '留空保持当前 TOTP 密钥，输入新 Base32 或 otpauth:// 则覆盖'
                : '2FA TOTP 密钥（Base32 如 JBSWY3DPEHPK3PXP 或 otpauth:// URI）'
            }
            value={totpSecret}
            onChange={(e) => setTotpSecret(e.target.value)}
          />
          <Select
            style={{ width: '100%' }}
            showSearch
            optionFilterProp="label"
            placeholder="绑定到指定浏览器窗口"
            value={profileId || undefined}
            onChange={(v) => setProfileId(v || 0)}
            allowClear
            options={modalOpen ? profileSelectOptions : []}
          />
          <Input
            placeholder="备注（可选）"
            value={note}
            onChange={(e) => setNote(e.target.value)}
          />
        </Space>
      </Modal>
      )}

      {batchOpen && (
      <Modal
        title={
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
            <Upload size={15} color="var(--luma-accent)" />
            <span>批量导入平台账号（单事务 DPAPI 硬件加密）</span>
          </span>
        }
        open
        transitionName=""
        width={640}
        onCancel={() => {
          setBatchOpen(false);
          setBatchText('');
        }}
        footer={
          <Space>
            <Button
              onClick={() => {
                setBatchOpen(false);
                setBatchText('');
              }}
            >
              取消
            </Button>
            <Button
              type="primary"
              data-testid="account-batch-submit-btn"
              loading={batchImporting}
              disabled={batchParsed.valid.length === 0}
              onClick={() => void handleBatchImport()}
            >
              安全导入 ({batchParsed.valid.length} 条)
            </Button>
          </Space>
        }
      >
        <div
          data-testid="account-batch-modal"
          style={{ display: 'flex', flexDirection: 'column', gap: 10 }}
        >
          <div style={{ fontSize: 12, color: 'var(--luma-text-secondary)', lineHeight: 1.55 }}>
            每行一条，支持英文逗号 (CSV) 或制表符 (TSV) 分隔：
            <code style={{ marginLeft: 4 }}>平台,网址,账号,密码,2FA密钥,绑定窗口ID,备注</code>
          </div>
          <Input.TextArea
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
            className="luma-subtle-box"
            style={{ padding: '8px 12px', display: 'flex', flexDirection: 'column', gap: 6 }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontSize: 12.5 }}>
              <span style={{ fontWeight: 600 }}>实时解析预览（密码与 2FA 密钥严格脱敏不回显）</span>
              <Space size={6}>
                <Tag color="green" className="tabular-nums" style={{ margin: 0 }}>
                  有效 {batchParsed.valid.length} 条
                </Tag>
                {batchParsed.invalid.length > 0 && (
                  <Tag color="red" className="tabular-nums" style={{ margin: 0 }}>
                    异常 {batchParsed.invalid.length} 行
                  </Tag>
                )}
              </Space>
            </div>
            {batchParsed.valid.length > 0 && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 4, maxHeight: 132, overflowY: 'auto' }}>
                {batchParsed.valid.slice(0, 6).map((item, idx) => (
                  <div
                    key={`${item.platform}-${item.username}-${idx}`}
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 8,
                      fontSize: 12,
                    }}
                  >
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      <strong>{item.platform}</strong> · {item.username}
                      {item.profileId > 0 ? ` · ${formatProfileCode(item.profileId)}` : ''}
                    </span>
                    <Space size={4}>
                      {item.password && (
                        <Tag color="green" style={{ margin: 0, fontSize: 11 }}>
                          密码 ●●●●
                        </Tag>
                      )}
                      {item.totpSecret && (
                        <Tag color="blue" style={{ margin: 0, fontSize: 11 }}>
                          2FA 已识别
                        </Tag>
                      )}
                    </Space>
                  </div>
                ))}
                {batchParsed.valid.length > 6 && (
                  <div style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}>
                    …其余 {batchParsed.valid.length - 6} 条有效账号将在提交后通过单事务 DPAPI 加密落盘
                  </div>
                )}
              </div>
            )}
            {batchParsed.invalid.length > 0 && (
              <div style={{ fontSize: 11.5, color: '#e11d48' }}>
                {batchParsed.invalid
                  .slice(0, 3)
                  .map((e) => `第 ${e.lineNo} 行：${e.reason}`)
                  .join('；')}
              </div>
            )}
          </div>
        </div>
      </Modal>
      )}
    </div>
  );
};
