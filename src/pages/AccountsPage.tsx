import React, { useDeferredValue, useEffect, useMemo, useState } from 'react';
import {
  App as AntApp,
  Button,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Progress,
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
} from 'lucide-react';
import { api } from '../api/client';
import type { PlatformAccountView, TotpPreview } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { formatProfileCode } from '../theme/tokens';

export const AccountsPage: React.FC = () => {
  const { message } = AntApp.useApp();
  const { bootstrap, setInspectorProfileId, refreshState } = useAppStore();

  const [search, setSearch] = useState('');
  const [profileFilter, setProfileFilter] = useState<number | undefined>(undefined);
  const [totpMap, setTotpMap] = useState<Record<string, TotpPreview>>({});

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

  useEffect(() => {
    const withTotp = accounts.filter((a) => a.hasTotp);
    if (withTotp.length === 0) {
      setTotpMap({});
      return;
    }
    const tick = async () => {
      const next: Record<string, TotpPreview> = {};
      for (const acc of withTotp) {
        try {
          const res = await api.previewAccountTotp(acc.id);
          if (res) next[acc.id] = res;
        } catch {
          // ignore
        }
      }
      setTotpMap(next);
    };
    void tick();
    const timer = window.setInterval(() => void tick(), 1000);
    return () => window.clearInterval(timer);
  }, [accounts]);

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
      await api.saveAccount({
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
      setModalOpen(false);
      await refreshState();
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
                <Progress
                  percent={Math.round((totp.remaining / Math.max(1, totp.period)) * 100)}
                  size="small"
                  showInfo={false}
                  strokeColor={totp.remaining <= 6 ? '#e11d48' : '#1684ff'}
                />
                <div className="tabular-nums" style={{ fontSize: 10.5, color: 'var(--luma-text-muted)', textAlign: 'center' }}>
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
          <Button size="small" type="text" icon={<Edit3 size={13} />} onClick={() => openModal(a)} />
          <Popconfirm
            title={`删除账号「${a.platform} · ${a.username}」？`}
            onConfirm={async () => {
              await api.deleteAccount(a.id);
              await refreshState();
              message.success('已删除平台账号');
            }}
          >
            <Button size="small" type="text" danger icon={<Trash2 size={13} />} />
          </Popconfirm>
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
            placeholder="按绑定窗口筛选"
            style={{ width: 190 }}
            value={profileFilter}
            onChange={setProfileFilter}
            options={profiles.map((p) => ({
              value: p.id,
              label: `${formatProfileCode(p.id)} · ${p.config.name}`,
            }))}
          />
        </div>
      </div>

      <div className="luma-table-wrap">
        <Table<PlatformAccountView>
          rowKey="id"
          dataSource={filtered}
          columns={columns}
          scroll={{
            x: 'max-content',
            y: filtered.length > 8 ? 'calc(100vh - 280px)' : undefined,
          }}
          pagination={{ pageSize: 20, showTotal: (t) => `共 ${t} 条平台账号` }}
          locale={{
            emptyText: (
              <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="暂无平台账号，点击「新增平台账号」托管加密账密与 2FA" />
            ),
          }}
        />
      </div>

      <Modal
        title={
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
            <KeyRound size={15} color="var(--luma-accent)" />
            {editing ? '编辑平台账号' : '新增平台账号'}
          </span>
        }
        open={modalOpen}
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
            placeholder="绑定到指定浏览器窗口"
            value={profileId || undefined}
            onChange={(v) => setProfileId(v || 0)}
            allowClear
            options={profiles.map((p) => ({
              value: p.id,
              label: `${formatProfileCode(p.id)} · ${p.config.name}`,
            }))}
          />
          <Input
            placeholder="备注（可选）"
            value={note}
            onChange={(e) => setNote(e.target.value)}
          />
        </Space>
      </Modal>
    </div>
  );
};
