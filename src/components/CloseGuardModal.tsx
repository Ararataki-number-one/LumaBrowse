import React, { useState } from 'react';
import { App as AntApp, Button, Checkbox, Modal, Space, Tag } from 'antd';
import { Minimize2, Power, ShieldAlert } from 'lucide-react';
import { api } from '../api/client';
import { useAppStore } from '../store/useAppStore';
import { formatProfileCode } from '../theme/tokens';

export const CloseGuardModal: React.FC = () => {
  const { message } = AntApp.useApp();
  const { bootstrap, closeGuardOpen, setCloseGuardOpen, savePreferences } = useAppStore();
  const [remember, setRemember] = useState(false);
  const [busy, setBusy] = useState<'tray' | 'exit' | null>(null);

  const running = bootstrap?.running ?? [];
  const profileMap = new Map((bootstrap?.profiles ?? []).map((p) => [p.id, p]));
  const runningNames = running.slice(0, 4).map((r) => {
    const p = profileMap.get(r.profileId);
    return p ? `${formatProfileCode(p.id)} · ${p.config.name}` : `窗口 #${r.profileId}`;
  });

  const handleMinimizeToTray = async () => {
    setBusy('tray');
    try {
      if (remember) {
        await savePreferences({ closeBehavior: 'tray' });
      }
      await api.windowHideToTray();
      setCloseGuardOpen(false);
      setRemember(false);
      message.info('主控台已收起至系统托盘，隔离浏览器窗口继续运行');
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusy(null);
    }
  };

  const handleExitAll = async () => {
    setBusy('exit');
    try {
      if (remember) {
        await savePreferences({ closeBehavior: 'exit' });
      }
      setCloseGuardOpen(false);
      setRemember(false);
      await api.windowClose();
    } catch (e) {
      message.error(String(e));
      setBusy(null);
    }
  };

  return (
    <Modal
      open={closeGuardOpen}
      onCancel={() => {
        setCloseGuardOpen(false);
        setRemember(false);
      }}
      transitionName=""
      width={480}
      title={
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
          <ShieldAlert size={18} color="#d97706" />
          <span>当前仍有 {running.length} 个隔离窗口正在运行</span>
        </span>
      }
      footer={null}
    >
      <div
        data-testid="close-guard-modal"
        style={{ display: 'flex', flexDirection: 'column', gap: 14, paddingTop: 4 }}
      >
        <div style={{ fontSize: 13, color: 'var(--luma-text-secondary)', lineHeight: 1.6 }}>
          直接退出主控台将安全终止所有正在运行的独立 Chromium / Camoucat 隔离窗口与本地代理桥接。请选择本次关闭方式：
        </div>

        {runningNames.length > 0 && (
          <div
            className="luma-subtle-box"
            style={{ padding: '8px 10px', display: 'flex', flexWrap: 'wrap', gap: 6 }}
          >
            {runningNames.map((name) => (
              <Tag key={name} color="green" style={{ margin: 0 }}>
                {name}
              </Tag>
            ))}
            {running.length > 4 && (
              <Tag style={{ margin: 0 }}>等共 {running.length} 个窗口</Tag>
            )}
          </div>
        )}

        <Checkbox
          data-testid="close-guard-remember"
          checked={remember}
          onChange={(e) => setRemember(e.target.checked)}
        >
          <span style={{ fontSize: 12.5, color: 'var(--luma-text-secondary)' }}>
            记住我的选择（可在「软件设置」随时更改关闭策略）
          </span>
        </Checkbox>

        <div style={{ display: 'flex', flexDirection: 'column', gap: 8, marginTop: 2 }}>
          <Button
            type="primary"
            block
            icon={<Minimize2 size={14} />}
            loading={busy === 'tray'}
            data-testid="close-guard-tray-btn"
            onClick={() => void handleMinimizeToTray()}
          >
            最小化到系统托盘继续运行（推荐）
          </Button>
          <Space style={{ width: '100%', justifyContent: 'space-between' }} size={8}>
            <Button
              danger
              icon={<Power size={14} />}
              loading={busy === 'exit'}
              data-testid="close-guard-exit-btn"
              onClick={() => void handleExitAll()}
            >
              安全关闭全部窗口并退出
            </Button>
            <Button
              data-testid="close-guard-cancel-btn"
              onClick={() => {
                setCloseGuardOpen(false);
                setRemember(false);
              }}
            >
              取消
            </Button>
          </Space>
        </div>
      </div>
    </Modal>
  );
};
