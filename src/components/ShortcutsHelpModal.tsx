import React from 'react';
import { Button, Divider, Modal, Tag } from 'antd';
import { Keyboard, Settings } from 'lucide-react';
import { useAppStore } from '../store/useAppStore';
import { SHORTCUT_DEFINITIONS, resolveShortcuts } from '../utils/shortcuts';

const TABLE_KEYBOARD_TIPS = [
  { keys: '↑ / ↓', label: '在窗口行间移动键盘焦点高亮框' },
  { keys: 'Space', label: '勾选 / 取消勾选当前焦点窗口（批量选择）' },
  { keys: 'Enter', label: '打开或前置聚焦当前焦点窗口' },
  { keys: 'E', label: '进入当前焦点窗口的完整 46 项指纹编辑页' },
  { keys: 'Delete', label: '将当前焦点窗口移入回收站（弹窗二次确认）' },
  { keys: 'Esc', label: '清除键盘行焦点或关闭当前弹出层' },
];

export const ShortcutsHelpModal: React.FC = () => {
  const { bootstrap, shortcutsHelpOpen, setShortcutsHelpOpen, setPage } = useAppStore();
  const shortcuts = resolveShortcuts(bootstrap?.prefs.shortcuts);

  return (
    <Modal
      open={shortcutsHelpOpen}
      onCancel={() => setShortcutsHelpOpen(false)}
      transitionName=""
      width={600}
      title={
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
          <Keyboard size={16} color="var(--luma-accent)" />
          <span>键盘快捷键与表格全键盘操控速查卡</span>
        </span>
      }
      footer={
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <Button
            size="small"
            icon={<Settings size={13} />}
            onClick={() => {
              setShortcutsHelpOpen(false);
              setPage('settings');
            }}
          >
            自定义全局快捷键
          </Button>
          <Button type="primary" onClick={() => setShortcutsHelpOpen(false)}>
            知道了
          </Button>
        </div>
      }
    >
      <div
        data-testid="shortcuts-help-modal"
        style={{ display: 'flex', flexDirection: 'column', gap: 12, paddingTop: 4 }}
      >
        <div>
          <div
            style={{
              fontSize: 12,
              fontWeight: 600,
              color: 'var(--luma-text-muted)',
              marginBottom: 8,
            }}
          >
            全局工作台快捷键（支持在「软件设置」自由录制自定义）
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            {SHORTCUT_DEFINITIONS.map((def) => (
              <div
                key={def.id}
                className="luma-subtle-box"
                style={{
                  padding: '8px 12px',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 12,
                }}
              >
                <div style={{ minWidth: 0 }}>
                  <div style={{ fontWeight: 550, fontSize: 13 }}>{def.label}</div>
                  <div style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}>{def.desc}</div>
                </div>
                <Tag
                  color="blue"
                  data-testid={`help-shortcut-${def.id}`}
                  className="tabular-nums"
                  style={{
                    margin: 0,
                    fontFamily: 'ui-monospace, Consolas, monospace',
                    fontWeight: 600,
                    fontSize: 12,
                    padding: '2px 8px',
                  }}
                >
                  {shortcuts[def.id]}
                </Tag>
              </div>
            ))}
          </div>
        </div>

        <Divider style={{ margin: '2px 0' }} />

        <div>
          <div
            style={{
              fontSize: 12,
              fontWeight: 600,
              color: 'var(--luma-text-muted)',
              marginBottom: 8,
            }}
          >
            浏览器窗口列表 · 全键盘操控（非输入聚焦状态下生效）
          </div>
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fit, minmax(250px, 1fr))',
              gap: 6,
            }}
          >
            {TABLE_KEYBOARD_TIPS.map((tip) => (
              <div
                key={tip.keys}
                className="luma-subtle-box"
                style={{
                  padding: '7px 10px',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 8,
                }}
              >
                <span style={{ fontSize: 12, color: 'var(--luma-text-secondary)' }}>
                  {tip.label}
                </span>
                <Tag
                  className="tabular-nums"
                  style={{
                    margin: 0,
                    fontFamily: 'ui-monospace, Consolas, monospace',
                    fontWeight: 600,
                    fontSize: 11.5,
                  }}
                >
                  {tip.keys}
                </Tag>
              </div>
            ))}
          </div>
        </div>
      </div>
    </Modal>
  );
};
