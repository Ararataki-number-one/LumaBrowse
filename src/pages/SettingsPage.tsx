import React, { useEffect, useMemo, useState } from 'react';
import {
  Alert,
  App as AntApp,
  Button,
  Divider,
  Input,
  Radio,
  Select,
  Space,
  Switch,
  Table,
  Tag,
} from 'antd';
import {
  HelpCircle,
  Keyboard,
  Palette,
  RotateCcw,
  ShieldAlert,
  SlidersHorizontal,
  Trash2,
} from 'lucide-react';
import { api } from '../api/client';
import type { CloseBehavior, EngineFamily, ThemeMode } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { formatTimestamp } from '../theme/tokens';
import {
  DEFAULT_SHORTCUTS,
  SHORTCUT_DEFINITIONS,
  recordShortcutFromEvent,
  resolveShortcuts,
  type ShortcutActionId,
} from '../utils/shortcuts';

export const SettingsPage: React.FC = () => {
  const { message } = AntApp.useApp();
  const {
    bootstrap,
    setThemeMode,
    savePreferences,
    setShortcutsHelpOpen,
    refreshState,
  } = useAppStore();

  const [recordingId, setRecordingId] = useState<ShortcutActionId | null>(null);
  const [recorderError, setRecorderError] = useState<string>('');

  const prefs = bootstrap?.prefs;
  const activities = bootstrap?.activities ?? [];

  const shortcuts = useMemo(
    () => resolveShortcuts(prefs?.shortcuts),
    [prefs?.shortcuts]
  );

  useEffect(() => {
    if (!recordingId) {
      delete document.body.dataset.lumaRecordingShortcut;
      return;
    }
    document.body.dataset.lumaRecordingShortcut = '1';

    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
        setRecordingId(null);
        setRecorderError('');
        return;
      }

      const result = recordShortcutFromEvent(e);
      if (result.ignore) return;
      if (result.error || !result.combo) {
        const msg = result.error || '无效的快捷键组合';
        setRecorderError(msg);
        message.warning(msg);
        return;
      }

      const nextCombo = result.combo;
      const conflictDef = SHORTCUT_DEFINITIONS.find(
        (d) =>
          d.id !== recordingId &&
          shortcuts[d.id].toLowerCase() === nextCombo.toLowerCase()
      );
      if (conflictDef) {
        const msg = `快捷键冲突：${nextCombo} 已被「${conflictDef.label}」占用，请改用其他组合键`;
        setRecorderError(msg);
        message.error(msg);
        return;
      }

      const nextMap = { ...shortcuts, [recordingId]: nextCombo };
      const targetDef = SHORTCUT_DEFINITIONS.find((d) => d.id === recordingId);
      setRecordingId(null);
      setRecorderError('');
      void savePreferences({ shortcuts: nextMap }).then(() => {
        message.success(`已将「${targetDef?.label || recordingId}」快捷键更新为 ${nextCombo}`);
      });
    };

    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
      delete document.body.dataset.lumaRecordingShortcut;
    };
  }, [message, recordingId, savePreferences, shortcuts]);

  if (!prefs) return null;

  const isDefaultShortcuts = SHORTCUT_DEFINITIONS.every(
    (d) => shortcuts[d.id].toLowerCase() === DEFAULT_SHORTCUTS[d.id].toLowerCase()
  );

  return (
    <div className="luma-page-scroll">
      <div style={{ maxWidth: 880, display: 'flex', flexDirection: 'column', gap: 14 }}>
        {/* Appearance */}
        <div className="luma-surface-card" style={{ padding: '16px 18px' }}>
          <div
            style={{
              fontSize: 15,
              fontWeight: 650,
              display: 'flex',
              alignItems: 'center',
              gap: 8,
              marginBottom: 12,
            }}
          >
            <Palette size={16} color="var(--luma-accent)" />
            <span>外观主题与工作区展示</span>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>界面主题</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  同步切换控制台与 Windows 11 DWM 原生深浅边框色
                </div>
              </div>
              <Radio.Group
                optionType="button"
                buttonStyle="solid"
                value={prefs.theme}
                onChange={(e) => void setThemeMode(e.target.value as ThemeMode)}
                options={[
                  { label: '浅色', value: 'light' },
                  { label: '深色', value: 'dark' },
                  { label: '跟随系统', value: 'system' },
                ]}
              />
            </div>

            <Divider style={{ margin: '4px 0' }} />

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>本地工作区名称</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  仅保存在本机，无云端账号强制绑定
                </div>
              </div>
              <Input
                style={{ width: 220 }}
                defaultValue={prefs.workspace}
                onBlur={(e) => {
                  const val = e.target.value.trim();
                  if (val && val !== prefs.workspace) {
                    void savePreferences({ workspace: val });
                    message.success('已更新工作区名称');
                  }
                }}
              />
            </div>

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>表格紧凑模式</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  适合同时管理大量窗口时提高单屏密度
                </div>
              </div>
              <Switch
                checked={prefs.compact}
                onChange={(v) => void savePreferences({ compact: v })}
              />
            </div>

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>隐藏窗口备注列</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  录屏或共享屏幕时可一键隐藏敏感备注文本
                </div>
              </div>
              <Switch
                checked={prefs.hideNotes}
                onChange={(v) => void savePreferences({ hideNotes: v })}
              />
            </div>
          </div>
        </div>

        {/* System Tray & Close Guard Behavior */}
        <div className="luma-surface-card" style={{ padding: '16px 18px' }}>
          <div
            style={{
              fontSize: 15,
              fontWeight: 650,
              display: 'flex',
              alignItems: 'center',
              gap: 8,
              marginBottom: 12,
            }}
          >
            <ShieldAlert size={16} color="var(--luma-accent)" />
            <span>系统托盘与关闭主窗口护栏</span>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12, flexWrap: 'wrap' }}>
            <div>
              <div style={{ fontWeight: 500 }}>点击右上角 × 关闭主控台时</div>
              <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                保护正在运行的独立隔离浏览器窗口，防止误触主窗导致多开店铺会话中断
              </div>
            </div>
            <Radio.Group
              data-testid="close-behavior-group"
              optionType="button"
              buttonStyle="solid"
              value={prefs.closeBehavior || 'ask'}
              onChange={(e) => {
                const next = e.target.value as CloseBehavior;
                void savePreferences({ closeBehavior: next });
                message.success('已更新主窗口关闭行为策略');
              }}
              options={[
                { label: '有运行窗口时询问', value: 'ask' },
                { label: '最小化到托盘', value: 'tray' },
                { label: '直接退出', value: 'exit' },
              ]}
            />
          </div>
        </div>

        {/* Engine & Launch Behavior */}
        <div className="luma-surface-card" style={{ padding: '16px 18px' }}>
          <div
            style={{
              fontSize: 15,
              fontWeight: 650,
              display: 'flex',
              alignItems: 'center',
              gap: 8,
              marginBottom: 12,
            }}
          >
            <SlidersHorizontal size={16} color="var(--luma-accent)" />
            <span>默认内核与启动策略</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>新建窗口默认内核</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  100% 真实独立外部内核进程，绝不使用 WebView2 假浏览壳
                </div>
              </div>
              <Select
                style={{ width: 250 }}
                value={prefs.defaultEngine}
                onChange={(v) => void savePreferences({ defaultEngine: v as EngineFamily })}
                options={[
                  { value: 'chromium', label: 'Fingerprint-Chromium / Chrome' },
                  { value: 'camoucat', label: 'Camoucat (Gecko C++ 高风控)' },
                ]}
              />
            </div>

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>打开窗口前先检测代理连通性</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  若绑定代理不可达则提前拦截启动，防止意外暴露或登录失败
                </div>
              </div>
              <Switch
                checked={prefs.checkProxyBeforeOpen}
                onChange={(v) => void savePreferences({ checkProxyBeforeOpen: v })}
              />
            </div>
          </div>
        </div>

        {/* Interactive Custom Shortcuts Recorder */}
        <div
          className="luma-surface-card"
          data-testid="shortcuts-settings-card"
          style={{ padding: '16px 18px' }}
        >
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 10,
              flexWrap: 'wrap',
              marginBottom: 10,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Keyboard size={16} color="var(--luma-accent)" />
              <span style={{ fontSize: 15, fontWeight: 650 }}>自定义全局快捷键</span>
            </div>
            <Space size={8}>
              <Button
                size="small"
                icon={<HelpCircle size={13} />}
                onClick={() => setShortcutsHelpOpen(true)}
              >
                打开速查卡
              </Button>
              <Button
                size="small"
                icon={<RotateCcw size={13} />}
                data-testid="reset-shortcuts-btn"
                disabled={isDefaultShortcuts}
                onClick={() => {
                  setRecordingId(null);
                  setRecorderError('');
                  void savePreferences({ shortcuts: { ...DEFAULT_SHORTCUTS } });
                  message.success('已恢复全部默认快捷键');
                }}
              >
                恢复默认快捷键
              </Button>
            </Space>
          </div>

          <div style={{ fontSize: 12, color: 'var(--luma-text-muted)', marginBottom: 10 }}>
            点击任意快捷键槽位后按下新组合键即可实时录制，内置冲突校验与防单键误触保护，持久化保存跨重启生效。
          </div>

          {recorderError && (
            <Alert
              type="warning"
              showIcon
              closable
              data-testid="shortcut-recorder-error"
              onClose={() => setRecorderError('')}
              message={recorderError}
              style={{ marginBottom: 10 }}
            />
          )}

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {SHORTCUT_DEFINITIONS.map((def) => {
              const isRec = recordingId === def.id;
              return (
                <div
                  key={def.id}
                  className="luma-subtle-box"
                  style={{
                    padding: '9px 12px',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 12,
                  }}
                >
                  <div style={{ minWidth: 0 }}>
                    <div style={{ fontWeight: 550, fontSize: 13 }}>{def.label}</div>
                    <div style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}>
                      {def.desc}
                    </div>
                  </div>
                  <button
                    type="button"
                    data-testid={`shortcut-slot-${def.id}`}
                    data-recording={isRec ? 'true' : 'false'}
                    className={`luma-shortcut-recorder${isRec ? ' recording' : ''}`}
                    onClick={() => {
                      setRecorderError('');
                      setRecordingId((cur) => (cur === def.id ? null : def.id));
                    }}
                  >
                    {isRec ? '请按下新组合键 (Esc 取消)...' : shortcuts[def.id]}
                  </button>
                </div>
              );
            })}
          </div>
        </div>

        {/* Activity Log History */}
        <div className="luma-surface-card" style={{ padding: '16px 18px' }}>
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              marginBottom: 10,
            }}
          >
            <span style={{ fontSize: 15, fontWeight: 650 }}>
              最近操作与系统日志 ({activities.length})
            </span>
            <Button
              size="small"
              icon={<Trash2 size={13} />}
              disabled={activities.length === 0}
              onClick={async () => {
                await api.clearActivities();
                await refreshState();
                message.success('已清空系统日志');
              }}
            >
              清空日志
            </Button>
          </div>
          <Table
            rowKey="id"
            size="small"
            pagination={{ pageSize: 8 }}
            dataSource={activities}
            columns={[
              {
                title: '时间',
                dataIndex: 'at',
                width: 155,
                render: (t: number) => <span className="tabular-nums">{formatTimestamp(t)}</span>,
              },
              {
                title: '级别',
                dataIndex: 'level',
                width: 80,
                render: (lv: string) => (
                  <Tag
                    color={
                      lv === 'error'
                        ? 'red'
                        : lv === 'warn'
                          ? 'orange'
                          : lv === 'success'
                            ? 'green'
                            : 'blue'
                    }
                    style={{ margin: 0 }}
                  >
                    {lv}
                  </Tag>
                ),
              },
              { title: '事件内容', dataIndex: 'message' },
            ]}
          />
        </div>
      </div>
    </div>
  );
};
