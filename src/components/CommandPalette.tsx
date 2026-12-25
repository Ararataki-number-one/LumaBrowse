import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { App as AntApp, Empty, Input, Modal, Tag, Tooltip } from 'antd';
import {
  Cpu,
  Database,
  FolderKanban,
  Globe,
  KeyRound,
  LayoutGrid,
  Loader2,
  Moon,
  Play,
  Plus,
  Puzzle,
  Search,
  Settings,
  Sun,
  Terminal,
  X,
} from 'lucide-react';
import { api } from '../api/client';
import type { RunningTabItem } from '../api/types';
import { useAppStore, type NavPage } from '../store/useAppStore';
import { formatProfileCode } from '../theme/tokens';

interface QuickCommand {
  id: string;
  group: string;
  title: string;
  subtitle: string;
  badge?: string;
  liveTab?: RunningTabItem;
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
    setActiveProjectFilter,
    openCreateProfile,
    openEditProfile,
    setThemeMode,
  } = useAppStore();
  const [query, setQuery] = useState('');
  const [activeIdx, setActiveIdx] = useState(0);
  const [liveTabs, setLiveTabs] = useState<RunningTabItem[]>([]);
  const [tabsLoading, setTabsLoading] = useState(false);
  const listRef = useRef<HTMLDivElement | null>(null);

  const runningCount = bootstrap?.running.length ?? 0;

  const close = useCallback(() => {
    setCommandPaletteOpen(false);
    setQuery('');
    setActiveIdx(0);
  }, [setCommandPaletteOpen]);

  const fetchLiveTabs = useCallback(async () => {
    if (runningCount === 0) {
      setLiveTabs([]);
      setTabsLoading(false);
      return;
    }
    setTabsLoading(true);
    try {
      const list = await api.listAllRunningTabs();
      setLiveTabs(list || []);
    } catch {
      setLiveTabs([]);
    } finally {
      setTabsLoading(false);
    }
  }, [runningCount]);

  useEffect(() => {
    if (!commandPaletteOpen) {
      setLiveTabs([]);
      setTabsLoading(false);
      return;
    }
    void fetchLiveTabs();
  }, [commandPaletteOpen, fetchLiveTabs]);

  const handleCloseLiveTab = useCallback(
    async (tab: RunningTabItem, e: React.MouseEvent) => {
      e.stopPropagation();
      try {
        await api.closeProfileTab(tab.profileId, tab.targetId);
        setLiveTabs((prev) =>
          prev.filter((t) => !(t.profileId === tab.profileId && t.targetId === tab.targetId))
        );
        message.success(`已关闭标签页：${tab.title || tab.url}`);
        void fetchLiveTabs();
      } catch (err) {
        message.error(String(err));
      }
    },
    [fetchLiveTabs, message]
  );

  const commands = useMemo<QuickCommand[]>(() => {
    const items: QuickCommand[] = [];
    const runningSet = new Set((bootstrap?.running || []).map((r) => r.profileId));

    // Priority 0: Real-time open tabs across all running Chromium instances
    for (const tab of liveTabs) {
      items.push({
        id: `live-tab-${tab.profileId}-${tab.targetId}`,
        group: '运行中标签页',
        title: tab.title || tab.url || '新标签页',
        subtitle: `${tab.serial} · ${tab.profileName} · ${tab.url}`,
        badge: tab.serial,
        liveTab: tab,
        icon: <Globe size={14} color="var(--luma-success)" />,
        run: async () => {
          close();
          try {
            await api.activateProfileTab(tab.profileId, tab.targetId);
            message.success(`已切换至「${tab.profileName}」标签页`);
          } catch (e) {
            message.error(String(e));
          }
        },
      });
    }

    const navTargets: Array<{ page: NavPage; title: string; subtitle: string; icon: React.ReactNode }> = [
      { page: 'windows', title: '前往：浏览器窗口', subtitle: '查看并管理所有指纹隔离环境', icon: <LayoutGrid size={15} /> },
      { page: 'projects', title: '前往：项目管理', subtitle: '项目分组、默认排列布局与一键启动', icon: <FolderKanban size={15} /> },
      { page: 'proxies', title: '前往：代理 IP', subtitle: '批量智能粘贴、高并发测速与地理同步', icon: <Globe size={15} /> },
      { page: 'accounts', title: '前往：平台账号', subtitle: 'DPAPI 加密账密与 RFC 6238 TOTP 动态验证码', icon: <KeyRound size={15} /> },
      { page: 'extensions', title: '前往：扩展库', subtitle: '目录导入与 CRX2/CRX3 纯 Rust 解包', icon: <Puzzle size={15} /> },
      { page: 'kernels', title: '前往：内核中心', subtitle: 'Fingerprint-Chromium 与 Camoucat 在线安装', icon: <Cpu size={15} /> },
      { page: 'api', title: '前往：API & AI MCP', subtitle: '本地 Control API 与 lumactl MCP 接入', icon: <Terminal size={15} /> },
      { page: 'data', title: '前往：数据管理', subtitle: 'v1.2 一键迁移、加密备份与完整性自愈', icon: <Database size={15} /> },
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
      badge: 'Ctrl+Shift+D',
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

    for (const pr of bootstrap?.projects || []) {
      items.push({
        id: `proj-${pr.name || '__default'}`,
        group: '项目分组',
        title: `筛选项目：${pr.label}`,
        subtitle: `共 ${pr.count} 个窗口 · ${pr.running} 运行中 · 默认布局 ${pr.layout}`,
        badge: pr.favorite ? '★ 星标' : '项目',
        icon: <FolderKanban size={14} />,
        run: () => {
          close();
          setActiveProjectFilter(pr.name);
          setPage('windows');
        },
      });
    }

    for (const r of bootstrap?.routes || []) {
      items.push({
        id: `route-${r.id}`,
        group: '代理 IP',
        title: `代理线路：${r.name}`,
        subtitle: `${r.addressDisplay}${r.countryCode ? ` · ${r.countryCode}` : ''}${r.lastLatencyMs ? ` · ${r.lastLatencyMs}ms` : ''}`,
        badge: r.scheme.toUpperCase(),
        icon: <Globe size={14} />,
        run: () => {
          close();
          setPage('proxies');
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
  }, [
    bootstrap,
    close,
    liveTabs,
    message,
    openCreateProfile,
    openEditProfile,
    resolvedDark,
    setActiveProjectFilter,
    setPage,
    setThemeMode,
  ]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return commands.slice(0, 16);
    return commands
      .filter(
        (c) =>
          c.title.toLowerCase().includes(q) ||
          c.subtitle.toLowerCase().includes(q) ||
          c.group.toLowerCase().includes(q)
      )
      .slice(0, 22);
  }, [commands, query]);

  const filteredLiveTabsCount = useMemo(
    () => filtered.filter((c) => Boolean(c.liveTab)).length,
    [filtered]
  );

  useEffect(() => {
    setActiveIdx(0);
  }, [query, commandPaletteOpen]);

  useEffect(() => {
    if (!commandPaletteOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        close();
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        setActiveIdx((i) => (filtered.length ? (i + 1) % filtered.length : 0));
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setActiveIdx((i) => (filtered.length ? (i - 1 + filtered.length) % filtered.length : 0));
      } else if (e.key === 'Enter') {
        const target = filtered[activeIdx] || filtered[0];
        if (target) {
          e.preventDefault();
          void target.run();
        }
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [activeIdx, close, commandPaletteOpen, filtered]);

  useEffect(() => {
    const container = listRef.current;
    if (!container) return;
    const activeEl = container.querySelector<HTMLElement>(`[data-cmd-idx="${activeIdx}"]`);
    activeEl?.scrollIntoView({ block: 'nearest' });
  }, [activeIdx]);

  return (
    <Modal
      open={commandPaletteOpen}
      onCancel={close}
      footer={null}
      closable={false}
      keyboard
      maskClosable
      width={620}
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
          data-testid="cmd-palette-input"
          prefix={<Search size={16} color="var(--luma-text-muted)" />}
          placeholder="搜索打开中的网页标签、窗口、代理 IP、项目或动作（↑↓ 选择，Enter 秒切）..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        {tabsLoading && <Loader2 size={14} className="luma-spin" color="var(--luma-accent)" />}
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

      {runningCount > 0 && (
        <div
          data-testid="cmd-live-tabs-header"
          style={{
            padding: '6px 14px',
            borderBottom: '1px solid var(--luma-border)',
            background: 'var(--luma-bg-subtle)',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            fontSize: 11.5,
            color: 'var(--luma-text-secondary)',
          }}
        >
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontWeight: 600 }}>
            <span className="luma-live-dot" />
            <span>
              运行中跨窗标签页（{tabsLoading ? '同步中...' : `${filteredLiveTabsCount}/${liveTabs.length}`}）
            </span>
          </span>
          <span style={{ color: 'var(--luma-text-muted)' }}>Enter 秒切目标标签 · 点击 × 直接关闭</span>
        </div>
      )}

      <div ref={listRef} style={{ maxHeight: 400, overflowY: 'auto', padding: '8px' }}>
        {filtered.length === 0 ? (
          <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="没有匹配的打开标签、窗口或命令" />
        ) : (
          filtered.map((item, idx) => {
            const isActive = idx === activeIdx;
            const lt = item.liveTab;
            return (
              <div
                key={item.id}
                role="button"
                tabIndex={0}
                data-cmd-idx={idx}
                data-testid={lt ? `cmd-live-tab-${lt.targetId}` : undefined}
                className={`luma-cmd-item${isActive ? ' active' : ''}`}
                onClick={() => void item.run()}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    void item.run();
                  }
                }}
                onMouseEnter={() => setActiveIdx(idx)}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0, flex: 1 }}>
                  <span className="luma-cmd-icon">{item.icon}</span>
                  <div style={{ minWidth: 0, flex: 1 }}>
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
                        fontSize: 11.5,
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
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexShrink: 0 }}>
                  <span style={{ fontSize: 11, color: 'var(--luma-text-muted)' }}>{item.group}</span>
                  {item.badge && (
                    <Tag
                      color={lt ? 'green' : undefined}
                      style={{ margin: 0, fontSize: 11 }}
                      className="tabular-nums"
                    >
                      {item.badge}
                    </Tag>
                  )}
                  {lt && (
                    <Tooltip title="关闭该标签页">
                      <button
                        type="button"
                        data-testid={`cmd-close-tab-${lt.targetId}`}
                        aria-label="关闭标签页"
                        className="luma-vicon-btn"
                        style={{ width: 22, height: 22 }}
                        onClick={(e) => void handleCloseLiveTab(lt, e)}
                      >
                        <X size={13} />
                      </button>
                    </Tooltip>
                  )}
                </div>
              </div>
            );
          })
        )}
      </div>
    </Modal>
  );
};
