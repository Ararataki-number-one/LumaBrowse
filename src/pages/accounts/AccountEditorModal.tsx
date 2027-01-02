import { useRequests } from '../../runtime/useRequests';
import { useImperativeHandle, useMemo, useState, type Ref } from 'react';
import { Eye, EyeOff, KeyRound } from 'lucide-react';
import type { PlatformAccountView, ProfileView } from '../../api/types';
import { Button, Dialog, Input, Select, toast } from '../../components/ui';
import { prewarmTotpCache } from '../../runtime/totp';
import { useAppStore } from '../../store/useAppStore';
import { formatProfileCode } from '../../theme/tokens';

// Callers supply account metadata only. The draft and its secrets stay in this dialog.
export interface AccountEditorHandle {
  open: (account?: PlatformAccountView) => void;
}

interface EditorProps {
  ref: Ref<AccountEditorHandle>;
  profiles: ProfileView[];
}

export function AccountEditorModal({ ref, profiles }: EditorProps) {
  const optimisticSaveAccount = useAppStore((s) => s.optimisticSaveAccount);
  const [modalOpen, setVisible] = useState(false);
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

  const saves = useRequests();
  const setModalOpen = (next: boolean) => {
    if (!next) {
      saves.invalidate();
      setPassword('');
      setTotpSecret('');
      setShowPassword(false);
      setShowTotpSecret(false);
      setSaving(false);
    }
    setVisible(next);
  };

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

  useImperativeHandle(
    ref,
    () => ({
      open(acc?: PlatformAccountView) {
        saves.invalidate();
        setSaving(false);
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
      },
    }),
    [profiles, saves]
  );

  const handleSave = async () => {
    if (!platform.trim() || !username.trim()) {
      toast.warning('请填写平台名称与账号用户名');
      return;
    }
    if (saving) return;
    const current = saves.begin();
    setSaving(true);
    try {
      await optimisticSaveAccount({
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
      prewarmTotpCache(useAppStore.getState().bootstrap?.accounts ?? [], true);
      if (current()) setModalOpen(false);
      toast.success(editing ? '已更新平台账号' : '已保存平台账号（密码与 2FA 已 DPAPI 加密）');
    } catch (e) {
      toast.error(String(e));
    } finally {
      if (current()) setSaving(false);
    }
  };

  return (
    <Dialog
      open={modalOpen}
      onOpenChange={setModalOpen}
      width={520}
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
      <div className="flex flex-col gap-3.5">
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">平台名称</label>
            <Input
              data-testid="account-platform-input"
              placeholder="如 Amazon JP / TikTok Shop"
              value={platform}
              onChange={(e) => setPlatform(e.target.value)}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">绑定浏览器窗口</label>
            <Select
              allowClear
              aria-label="绑定浏览器窗口"
              className="w-full"
              placeholder="选择绑定的隔离窗口"
              value={profileId ? String(profileId) : null}
              onValueChange={(v) => setProfileId(v ? Number(v) : 0)}
              options={profileSelectOptions}
            />
          </div>
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[12px] font-medium text-ink">登录网址（可选）</label>
          <Input
            placeholder="例如：https://sellercentral.amazon.co.jp/"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
          />
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">账号 / 登录邮箱</label>
            <Input
              data-testid="account-username-input"
              placeholder="输入用户名或邮箱"
              value={username}
              onChange={(e) => setUsername(e.target.value)}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">登录密码（DPAPI 加密）</label>
            <Input
              type={showPassword ? 'text' : 'password'}
              data-testid="account-password-input"
              placeholder={
                editing?.hasPassword
                  ? '留空保持当前加密密码'
                  : '写入后自动 DPAPI 加密'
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
          </div>
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[12px] font-medium text-ink">2FA TOTP 密钥（可选）</label>
          <Input
            type={showTotpSecret ? 'text' : 'password'}
            data-testid="account-totp-input"
            placeholder={
              editing?.hasTotp
                ? '留空保持当前 TOTP 密钥，输入新 Base32 或 otpauth:// 则覆盖'
                : 'Base32（如 JBSWY3DPEHPK3PXP）或 otpauth:// URI'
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
                {showTotpSecret ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
              </button>
            }
          />
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[12px] font-medium text-ink">业务备注（可选）</label>
          <Input placeholder="店铺归属或交接说明" value={note} onChange={(e) => setNote(e.target.value)} />
        </div>
      </div>
    </Dialog>
  );
}
