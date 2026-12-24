import React, { useEffect, useMemo, useState } from 'react';
import { App as AntApp, Empty, Input, Modal, Tag } from 'antd';
import {
  Cpu,
  Database,
  FolderKanban,
  Globe,
  KeyRound,
  LayoutGrid,
  Moon,
  Play,
  Plus,
  Puzzle,
  Search,
  Settings,
  Sun,
  Terminal,
} from 'lucide-react';
import { api } from '../api/client';
import { useAppStore, type NavPage } from '../store/useAppStore';
import { formatProfileCode } from '../theme/tokens';

interface QuickCommand {
  id: string;
  group: string;
  title: string;
  subtitle: string;
  badge?: string;
  icon: React.ReactNode;
  run: () => void | Promise<void>;
}

export const CommandPalette: React.FC = () => {
  const { message } = AntApp.useApp();
  const {
    bootstrap,
    commandPaletteOpen,
    resolvedDark,
    setCommandPaletteOpen,
    setPage,
    openCreateProfile,
    openEditProfile,
    setThemeMode,
  } = useAppStore();
  const [query, setQuery] = useState('');

  const close = () => {
    setCommandPaletteOpen(false);
    setQuery('');
  };

  useEffect(() => {
    if (!commandPaletteOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        setCommandPaletteOpen(false);
        setQuery('');
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [commandPaletteOpen, setCommandPaletteOpen]);

  const commands = useMemo<QuickCommand[]>(() => {
    const items: QuickCommand[] = [];
    const runningSet = new Set((bootstrap?.running || []).map((r) => r.profileId));

    const navTargets: Array<{ page: NavPage; title: string; subtitle: string; icon: React.ReactNode }> = [
      { page: 'windows', title: '前往：浏览器窗口', subtitle: '查看并管理所有指纹隔离环境', icon: <LayoutGrid size={15} /> },
      { page: 'projects', title: '前往：项目管理', subtitle: '项目分组、默认排列布局与一键启动', icon: <FolderKanban size={15} /> },
      { page: 'proxies', title: '前往：代理 IP', subtitle: '批量智能粘贴、高并发测速与地理同步', icon: <Globe size={15} /> },
      { page: 'accounts', title: '前往：平台账号', subtitle: 'DPAPI 加密账密与 RFC 6238 TOTP 动态验证码', icon: <KeyRound size={15} /> },
      { page: 'extensions', title: '前往：扩展库', subtitle: '目录导入与 CRX2/CRX3 纯 Rust 解包', icon: <Puzzle size={15} /> },
      { page: 'kernels', title: '前往：内核中心', subtitle: 'Fingerprint-Chromium 与 Camoucat 在线安装', icon: <Cpu size={15} /> },
      { page: 'api', title: '前往：API & AI MCP', subtitle: '本地 Control API 与 lumactl MCP 接入', icon: <Terminal size={15} /> },
      { page: 'data', title: '前往：数据管理', subtitle: 'v1.2 一键迁移、加密备份与差异对比', icon: <Database size={15} /> },
      { page: 'settings', title: '前往：软件设置', subtitle: '主题外观、表格密度与全局行为偏好', icon: <Settings size={15} /> },
    ];

    items.push({
      id: 'act-create',
      group: '快捷动作',
      title: '创建新的浏览器窗口',
      subtitle: '打开 3 秒极速创建与 46 项指纹配置页',
      badge: 'Ctrl+N',
      icon: <Plus size={15} />,
      run: () => {
        close();
        openCreateProfile();
      },
    });

    items.push({
      id: 'act-theme',
      group: '快捷动作',
      title: resolvedDark ? '切换到浅色模式' : '切换到深色模式',
      subtitle: '同步切换工作台与 Windows 11 DWM 窗口主题',
      icon: resolvedDark ? <Sun size={15} /> : <Moon size={15} />,
      run: async () => {
        close();
        await setThemeMode(resolvedDark ? 'light' : 'dark');
      },
    });

    items.push({
      id: 'act-arrange-grid',
      group: '快捷动作',
      title: '网格排列所有运行中窗口',
      subtitle: '按显示器 DPI 工作区自动平铺外部真实内核窗口',
      icon: <LayoutGrid size={15} />,
      run: async () => {
        close();
        try {
          const n = await api.arrangeWindows('grid');
          message.success(`已网格排列 ${n} 个运行窗口`);
        } catch (e) {
          message.error(String(e));
        }
      },
    });

    for (const p of (bootstrap?.profiles || []).filter((x) => x.trashed === 0)) {
      const running = runningSet.has(p.id);
      items.push({
        id: `prof-open-${p.id}`,
        group: '浏览器窗口',
        title: `${p.config.name} (${formatProfileCode(p.id)})`,
        subtitle: `${p.config.group || '默认项目'} · ${p.proxyDisplay || '直连网络'} · ${p.config.note || '无备注'}`,
        badge: running ? '运行中 · 定位' : '打开窗口',
        icon: <Play size={14} />,
        run: async () => {
          close();
          try {
            if (running) {
              await api.focusProfile(p.id);
              message.success(`已定位窗口 ${p.config.name}`);
            } else {
              await api.openProfile(p.id);
              message.success(`正在启动 ${p.config.name}`);
            }
          } catch (e) {
            message.error(String(e));
          }
        },
      });
      items.push({
        id: `prof-edit-${p.id}`,
        group: '编辑窗口',
        title: `编辑配置：${p.config.name}`,
        subtitle: `内核 ${p.config.runtime} · ${p.config.fingerprint.os.toUpperCase()} · ${p.config.fingerprint.timezone}`,
        icon: <Settings size={14} />,
        run: () => {
          close();
          openEditProfile(p.id);
        },
      });
    }

    for (const nav of navTargets) {
      items.push({
        id: `nav-${nav.page}`,
        group: '导航页面',
        title: nav.title,
        subtitle: nav.subtitle,
        icon: nav.icon,
        run: () => {
          close();
          setPage(nav.page);
        },
      });
    }

    return items;
  }, [bootstrap, message, openCreateProfile, openEditProfile, resolvedDark, setPage, setThemeMode]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return commands.slice(0, 14);
    return commands
      .filter(
        (c) =>
          c.title.toLowerCase().includes(q) ||
          c.subtitle.toLowerCase().includes(q) ||
          c.group.toLowerCase().includes(q)
      )
      .slice(0, 18);
  }, [commands, query]);

  return (
    <Modal
      open={commandPaletteOpen}
      onCancel={close}
      footer={null}
      closable={false}
      keyboard
      maskClosable
      width={580}
      destroyOnHidden
      styles={{ body: { padding: 0 } }}
    >
      <div
        style={{
          padding: '10px 14px',
          borderBottom: '1px solid var(--luma-border)',
          display: 'flex',
          alignItems: 'center',
          gap: 8,
        }}
      >
        <Input
          autoFocus
          variant="borderless"
          size="large"
          prefix={<Search size={16} color="var(--luma-text-muted)" />}
          placeholder="搜索窗口名称、编号、代理、页面或快捷动作..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Escape') {
              e.preventDefault();
              close();
            }
          }}
          onPressEnter={() => {
            if (filtered[0]) void filtered[0].run();
          }}
        />
        <button
          type="button"
          onClick={close}
          style={{
            border: '1px solid var(--luma-border)',
            background: 'var(--luma-bg-subtle)',
            color: 'var(--luma-text-muted)',
            borderRadius: 6,
            padding: '2px 7px',
            fontSize: 11,
            cursor: 'pointer',
            flexShrink: 0,
          }}
        >
          ESC
        </button>
      </div>

      <div style={{ maxHeight: 380, overflowY: 'auto', padding: '8px' }}>
        {filtered.length === 0 ? (
          <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="没有匹配的窗口或命令" />
        ) : (
          filtered.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => void item.run()}
              style={{
                width: '100%',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 12,
                padding: '9px 11px',
                borderRadius: 8,
                border: 'none',
                background: 'transparent',
                cursor: 'pointer',
                textAlign: 'left',
              }}
              onMouseEnter={(e) => {
                e.currentTarget.style.background = 'var(--luma-accent-soft)';
              }}
              onMouseLeave={(e) => {
                e.currentTarget.style.background = 'transparent';
              }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0 }}>
                <span
                  style={{
                    width: 28,
                    height: 28,
                    borderRadius: 7,
                    background: 'var(--luma-bg-subtle)',
                    border: '1px solid var(--luma-border)',
                    display: 'inline-flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    color: 'var(--luma-accent)',
                    flexShrink: 0,
                  }}
                >
                  {item.icon}
                </span>
                <div style={{ minWidth: 0 }}>
                  <div
                    style={{
                      fontSize: 13.5,
                      fontWeight: 600,
                      color: 'var(--luma-text-primary)',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {item.title}
                  </div>
                  <div
                    style={{
                      fontSize: 12,
                      color: 'var(--luma-text-muted)',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {item.subtitle}
                  </div>
                </div>
              </div>
              <div style={{ flexShrink: 0, display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                {item.badge && (
                  <Tag color={item.badge.includes('运行中') ? 'green' : 'blue'} style={{ margin: 0 }}>
                    {item.badge}
                  </Tag>
                )}
                <span style={{ fontSize: 11, color: 'var(--luma-text-muted)' }}>{item.group}</span>
              </div>
            </button>
          ))
        )}
      </div>
    </Modal>
  );
};
