import React, { useEffect, useState } from 'react';
import { CheckCircle2, Cookie, KeyRound, Loader2, ShieldCheck, Smartphone, X } from 'lucide-react';
import { rollcallApi, type PendingSmsView } from '../../api/rollcallClient';
import { Button, Input, Textarea, toast } from '../../components/ui';

interface LoginSmsModalProps {
  open: boolean;
  initialUsername: string;
  initialPendingSms: PendingSmsView | null;
  onClose: () => void;
  onAuthenticated: () => void;
}

type AuthTab = 'sso' | 'cookie' | 'token';

export const LoginSmsModal: React.FC<LoginSmsModalProps> = ({
  open,
  initialUsername,
  initialPendingSms,
  onClose,
  onAuthenticated,
}) => {
  const [tab, setTab] = useState<AuthTab>('sso');
  const [username, setUsername] = useState(initialUsername);
  const [password, setPassword] = useState('');
  const [saveCreds, setSaveCreds] = useState(true);
  const [pendingSms, setPendingSms] = useState<PendingSmsView | null>(initialPendingSms);
  const [smsCode, setSmsCode] = useState('');
  const [cooldown, setCooldown] = useState(0);
  const [cookieText, setCookieText] = useState('');
  const [tokenText, setTokenText] = useState('');
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<{ kind: 'ok' | 'err' | 'info'; text: string } | null>(null);

  useEffect(() => {
    if (!open) return;
    setUsername(initialUsername);
    setPendingSms(initialPendingSms);
    setCooldown(initialPendingSms?.resendAfterSecs ?? 0);
    setNotice(null);
  }, [open, initialUsername, initialPendingSms]);

  useEffect(() => {
    if (cooldown <= 0) return;
    const t = window.setInterval(() => setCooldown((c) => Math.max(0, c - 1)), 1000);
    return () => window.clearInterval(t);
  }, [cooldown]);

  if (!open) return null;

  const handleSsoStart = async () => {
    setBusy(true);
    setNotice(null);
    try {
      const res = await rollcallApi.ssoStart(username.trim(), password || undefined, saveCreds);
      if (res.status === 'sms_required' && res.pendingSms) {
        setPendingSms(res.pendingSms);
        setCooldown(res.pendingSms.resendAfterSecs);
        setNotice({ kind: 'info', text: res.message });
      } else {
        setPendingSms(null);
        toast.success(res.message);
        onAuthenticated();
        onClose();
      }
    } catch (e) {
      setNotice({ kind: 'err', text: String(e) });
    } finally {
      setBusy(false);
    }
  };

  const handleSendSms = async () => {
    if (!pendingSms) return;
    setBusy(true);
    setNotice(null);
    try {
      const res = await rollcallApi.smsSend(pendingSms.sessionId);
      setCooldown(res.resendAfterSecs || 120);
      setNotice({ kind: 'ok', text: res.message });
    } catch (e) {
      setNotice({ kind: 'err', text: String(e) });
    } finally {
      setBusy(false);
    }
  };

  const handleVerifySms = async () => {
    if (!pendingSms || !smsCode.trim()) return;
    setBusy(true);
    setNotice(null);
    try {
      const res = await rollcallApi.smsVerify(pendingSms.sessionId, smsCode.trim());
      setPendingSms(null);
      setSmsCode('');
      toast.success(res.message);
      onAuthenticated();
      onClose();
    } catch (e) {
      setNotice({ kind: 'err', text: String(e) });
    } finally {
      setBusy(false);
    }
  };

  const handleCookieExchange = async () => {
    setBusy(true);
    setNotice(null);
    try {
      const res = await rollcallApi.cookieExchange(cookieText.trim(), true);
      toast.success(res.message);
      onAuthenticated();
      onClose();
    } catch (e) {
      setNotice({ kind: 'err', text: String(e) });
    } finally {
      setBusy(false);
    }
  };

  const handleSaveToken = async () => {
    if (!tokenText.trim()) {
      setNotice({ kind: 'err', text: '请先粘贴晚点名 token' });
      return;
    }
    setBusy(true);
    try {
      await rollcallApi.updateConfig({ token: tokenText.trim() });
      toast.success('已加密保存晚点名 Token');
      onAuthenticated();
      onClose();
    } catch (e) {
      setNotice({ kind: 'err', text: String(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center p-4" style={{ background: 'rgba(0,0,0,0.5)' }}>
      <div className="w-full rounded-[12px] border border-hairline bg-canvas overflow-hidden" style={{ maxWidth: 520, boxShadow: '0 20px 50px rgba(0,0,0,0.25)' }}>
        <div className="flex items-center justify-between border-b border-hairline px-4 py-3">
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-4 w-4 text-accent" />
            <span className="text-[14px] font-semibold text-ink">账号登录与凭证获取（校内 / 校外通用）</span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-[6px] p-1 text-ink-secondary hover:bg-hover hover:text-ink cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex gap-1 border-b border-hairline bg-subtle px-4 py-2">
          {[
            { id: 'sso' as AuthTab, label: '统一身份认证 + 短信', icon: Smartphone },
            { id: 'cookie' as AuthTab, label: '浏览器 Cookie', icon: Cookie },
            { id: 'token' as AuthTab, label: '粘贴 Token', icon: KeyRound },
          ].map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => {
                  setTab(item.id);
                  setNotice(null);
                }}
                className={`flex items-center gap-1.5 rounded-[7px] px-2.5 py-1.5 text-[12px] cursor-pointer ${
                  tab === item.id
                    ? 'bg-canvas text-ink font-medium border border-hairline'
                    : 'text-ink-secondary hover:text-ink'
                }`}
              >
                <Icon className="h-3.5 w-3.5" />
                {item.label}
              </button>
            );
          })}
        </div>

        <div className="space-y-3 p-4">
          {notice && (
            <div
              className={`rounded-[8px] border px-3 py-2 text-[12px] leading-relaxed ${
                notice.kind === 'err'
                  ? 'border-danger/30 bg-danger-soft text-danger'
                  : notice.kind === 'ok'
                    ? 'border-success/30 bg-success-soft text-success'
                    : 'border-accent/30 bg-accent-soft text-ink'
              }`}
            >
              {notice.text}
            </div>
          )}

          {tab === 'sso' && (
            <>
              <div className="space-y-2">
                <label className="text-[12px] font-medium text-ink">福州大学学号</label>
                <Input
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                  placeholder="请输入学号（支持统一身份认证）"
                />
              </div>
              <div className="space-y-2">
                <label className="text-[12px] font-medium text-ink">统一身份认证密码（本机 DPAPI 加密）</label>
                <Input
                  type="password"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  placeholder="已保存密码时可留空直接复用"
                />
              </div>
              <label className="flex items-center gap-2 text-[12px] text-ink-secondary select-none cursor-pointer">
                <input
                  type="checkbox"
                  checked={saveCreds}
                  onChange={(e) => setSaveCreds(e.target.checked)}
                />
                保存学号与密码（DPAPI 加密，用于凭证过期时自动续期）
              </label>

              {!pendingSms ? (
                <div className="flex justify-end gap-2 pt-2">
                  <Button variant="secondary" onClick={onClose}>
                    取消
                  </Button>
                  <Button disabled={busy} onClick={handleSsoStart}>
                    {busy && <Loader2 className="h-3.5 w-3.5 mr-1.5 animate-spin" />}
                    登录并获取凭证
                  </Button>
                </div>
              ) : (
                <div className="rounded-[10px] border border-accent/30 bg-accent-soft p-3 space-y-2">
                  <div className="flex items-center justify-between text-[12px]">
                    <span className="font-semibold text-ink">校外网络短信二次验证</span>
                    <span className="font-mono text-ink-secondary">{pendingSms.phoneMasked}</span>
                  </div>
                  {pendingSms.tip && (
                    <div className="text-[11.5px] text-ink-secondary">{pendingSms.tip}</div>
                  )}
                  <div className="flex gap-2">
                    <Input
                      value={smsCode}
                      onChange={(e) => setSmsCode(e.target.value)}
                      placeholder="输入手机收到的 6 位短信验证码"
                    />
                    <Button
                      variant="secondary"
                      disabled={busy || cooldown > 0}
                      onClick={handleSendSms}
                    >
                      {cooldown > 0 ? `${cooldown}s 后重发` : '发送验证码'}
                    </Button>
                  </div>
                  <div className="flex justify-between pt-1">
                    <Button variant="ghost" size="sm" onClick={() => setPendingSms(null)}>
                      重新发起
                    </Button>
                    <Button disabled={busy || smsCode.trim().length < 4} onClick={handleVerifySms}>
                      {busy ? (
                        <Loader2 className="h-3.5 w-3.5 mr-1.5 animate-spin" />
                      ) : (
                        <CheckCircle2 className="h-3.5 w-3.5 mr-1.5" />
                      )}
                      提交验证码并保存 Token
                    </Button>
                  </div>
                </div>
              )}
            </>
          )}

          {tab === 'cookie' && (
            <>
              <div className="text-[12px] text-ink-secondary leading-relaxed">
                支持粘贴 <code>sso.fzu.edu.cn</code> 的 <code>SESSION=...</code> 请求头、<code>cookies.json</code>、Netscape <code>cookies.txt</code> 或裸 SESSION 值。
              </div>
              <Textarea
                rows={4}
                value={cookieText}
                onChange={(e) => setCookieText(e.target.value)}
                placeholder="SESSION=0f1e2d3c-..."
              />
              <div className="flex justify-end gap-2">
                <Button variant="secondary" onClick={onClose}>
                  取消
                </Button>
                <Button disabled={busy} onClick={handleCookieExchange}>
                  {busy && <Loader2 className="h-3.5 w-3.5 mr-1.5 animate-spin" />}
                  验证并换取 Token
                </Button>
              </div>
            </>
          )}

          {tab === 'token' && (
            <>
              <div className="text-[12px] text-ink-secondary leading-relaxed">
                直接粘贴晚点名 H5 地址栏 <code>token=</code> 后的字母数字字符串（长度 ≥ 20）。
              </div>
              <Input
                value={tokenText}
                onChange={(e) => setTokenText(e.target.value)}
                placeholder="粘贴晚点名免登 token"
              />
              <div className="flex justify-end gap-2">
                <Button variant="secondary" onClick={onClose}>
                  取消
                </Button>
                <Button disabled={busy} onClick={handleSaveToken}>
                  加密保存 Token
                </Button>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
};
