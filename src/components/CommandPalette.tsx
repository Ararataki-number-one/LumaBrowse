import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  ArrowUpCircle,
  Blocks,
  Cloud,
  Cpu,
  Database,
  Film,
  FolderKanban,
  Globe,
  HardDrive,
  KeyRound,
  LayoutDashboard,
  LayoutGrid,
  Loader2,
  Moon,
  Palette,
  Play,
  Plus,
  Puzzle,
  Search,
  Settings,
  ShieldCheck,
  Smartphone,
  Sparkles,
  Sun,
  Terminal,
  X,
  Zap,
} from 'lucide-react';
import { api } from '../api/client';
import { flagshipApi } from '../api/flagshipClient';
import type { RemotePeerTab, RunningTabItem } from '../api/types';
import { useAppStore, type NavPage } from '../store/useAppStore';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';
import { useWorkbenchCanvasStore } from '../store/useWorkbenchCanvasStore';
import { cn } from '../lib/cn';
import { formatProfileCode } from '../theme/tokens';
import { Badge, Dialog, Tooltip, toast } from './ui';

interface QuickCommand {
  id: string;
  group: string;
  title: string;
  subtitle: string;
  shortcut?: string;
  badge?: string;
  badgeVariant?: 'default' | 'accent' | 'success';
  liveTab?: RunningTabItem;
  remoteTab?: RemotePeerTab;
  remoteTabIndex?: number;
  icon: React.ReactNode;
  run: () => void | Promise<void>;
}

const GROUP_ORDER = [
  '运行中跨窗标签页',
  '手机实时标签（电脑互通）',
  '个人工作台',
  '快捷动作',
  '浏览器窗口',
  '项目分组',
  '代理 IP',
  '导航页面',
];

export const CommandPalette: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const commandPaletteOpen = useAppStore((s) => s.commandPaletteOpen);
  const resolvedDark = useAppStore((s) => s.resolvedDark);
  const setCommandPaletteOpen = useAppStore((s) => s.setCommandPaletteOpen);
  const setSpace = useAppStore((s) => s.setSpace);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);
  const setPage = useAppStore((s) => s.setPage);
  const setActiveProjectFilter = useAppStore((s) => s.setActiveProjectFilter);
  const openQuickCreate = useAppStore((s) => s.openQuickCreate);
  const openEditProfile = useAppStore((s) => s.openEditProfile);
  const setThemeMode = useAppStore((s) => s.setThemeMode);
  const wbLayout = useWorkbenchCanvasStore((s) => s.layout);
  const setActiveBoard = useWorkbenchCanvasStore((s) => s.setActiveBoard);
  const setLibraryDrawerOpen = useWorkbenchCanvasStore((s) => s.setLibraryDrawerOpen);

  const [query, setQuery] = useState('');
  const [activeIdx, setActiveIdx] = useState(0);
  const [liveTabs, setLiveTabs] = useState<RunningTabItem[]>([]);
  const [tabsLoading, setTabsLoading] = useState(false);
  const [remoteTabs, setRemoteTabs] = useState<RemotePeerTab[]>([]);
  const [remoteTabsLoading, setRemoteTabsLoading] = useState(false);
  const listRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  const runningCount = bootstrap?.running.length ?? 0;
  const trustedPeerCount = useSyncUpdaterStore((s) => s.syncStatus?.trustedPeers.length ?? 0);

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
      setRemoteTabs([]);
      setRemoteTabsLoading(false);
      return;
    }
    let cancelled = false;
    void fetchLiveTabs();
    if (trustedPeerCount > 0) {
      setRemoteTabsLoading(true);
      void useSyncUpdaterStore
        .getState()
        .fetchRemoteTabs()
        .then((list) => {
          if (!cancelled) setRemoteTabs(list || []);
        })
        .catch(() => {
          if (!cancelled) setRemoteTabs([]);
        })
        .finally(() => {
          if (!cancelled) setRemoteTabsLoading(false);
        });
    } else {
      setRemoteTabs([]);
      setRemoteTabsLoading(false);
    }
    const t = window.setTimeout(() => inputRef.current?.focus(), 20);
    return () => {
      cancelled = true;
      window.clearTimeout(t);
    };
  }, [commandPaletteOpen, fetchLiveTabs, trustedPeerCount]);

  const handleCloseLiveTab = useCallback(
    async (tab: RunningTabItem, e: React.MouseEvent) => {
      e.stopPropagation();
      try {
        await api.closeProfileTab(tab.profileId, tab.targetId);
        setLiveTabs((prev) =>
          prev.filter((t) => !(t.profileId === tab.profileId && t.targetId === tab.targetId))
        );
        toast.success(`已关闭标签页：${tab.title || tab.url}`);
        void fetchLiveTabs();
      } catch (err) {
        toast.error(String(err));
      }
    },
    [fetchLiveTabs]
  );

  const commands = useMemo<QuickCommand[]>(() => {
    const items: QuickCommand[] = [];
    const runningSet = new Set((bootstrap?.running || []).map((r) => r.profileId));

    for (const tab of liveTabs) {
      items.push({
        id: `live-tab-${tab.profileId}-${tab.targetId}`,
        group: '运行中跨窗标签页',
        title: tab.title || tab.url || '新标签页',
        subtitle: `${tab.serial} · ${tab.profileName} · ${tab.url}`,
        badge: tab.serial,
        badgeVariant: 'success',
        liveTab: tab,
        icon: <Globe size={14} className="text-success" />,
        run: async () => {
          close();
          try {
            await api.activateProfileTab(tab.profileId, tab.targetId);
            toast.success(`已切换至「${tab.profileName}」标签页`);
          } catch (e) {
            toast.error(String(e));
          }
        },
      });
    }

    remoteTabs.forEach((rtab, rIdx) => {
      const matchedProfile = (bootstrap?.profiles || []).find(
        (p) => !p.archived && p.trashed === 0 && p.syncUuid === rtab.syncUuid
      );
      items.push({
        id: `remote-tab-${rtab.peerNodeId}-${rtab.syncUuid}-${rIdx}`,
        group: '手机实时标签（电脑互通）',
        title: rtab.title || rtab.url || '手机网页标签',
        subtitle: rtab.url,
        badge: rtab.envName || matchedProfile?.config.name || rtab.peerName,
        badgeVariant: 'success',
        remoteTab: rtab,
        remoteTabIndex: rIdx,
        icon: <Smartphone size={14} className="text-success" />,
        run: async () => {
          close();
          try {
            await api.openWorkbenchPluginUrl(rtab.url, matchedProfile?.id ?? 0);
            toast.success(
              matchedProfile
                ? `已在「${matchedProfile.config.name}」打开手机标签页`
                : '已在桌面隔离环境打开手机标签页'
            );
          } catch (e) {
            toast.error(String(e));
          }
        },
      });
    });

    // Personal Modular Workbench cross-space commands
    items.push({
      id: 'wb-back-browser',
      group: '个人工作台',
      title: '切换回浏览器主空间',
      subtitle: '返回多窗口指纹浏览器、代理 IP 与项目分组工作区',
      badge: '浏览器',
      icon: <Globe size={14} />,
      run: () => {
        close();
        setSpace('browser');
      },
    });
    items.push({
      id: 'wb-canvas',
      group: '个人工作台',
      title: '工作台 · 桌面小组件画布',
      subtitle: '独立模块化桌面，自由拖拽排序、缩放 S/M/L/XL 尺寸与多画布切换',
      badge: '工作台',
      badgeVariant: 'accent',
      icon: <LayoutDashboard size={14} className="text-accent" />,
      run: () => {
        close();
        setWorkbenchView('canvas');
      },
    });
    items.push({
      id: 'wb-video',
      group: '个人工作台',
      title: '视频下载 — 万能链接解析 · yt-dlp / FFmpeg',
      subtitle: '多站点视频、音频 MP3 与字幕下载，复用隔离环境 Cookie 与代理',
      badge: '视频下载',
      badgeVariant: 'accent',
      icon: <Film size={14} className="text-accent" />,
      run: () => {
        close();
        setWorkbenchView('video-downloader');
      },
    });
    items.push({
      id: 'wb-cloud',
      group: '个人工作台',
      title: '网盘下载 — 17 家网盘解析 · 原生直链下载',
      subtitle: '自动识别网盘分享口令与提取码，断点续传直链下载与环境账号隔离',
      badge: '网盘下载',
      badgeVariant: 'success',
      icon: <Cloud size={14} className="text-success" />,
      run: () => {
        close();
        setWorkbenchView('cloud-drive');
      },
    });
    items.push({
      id: 'wb-transfers',
      group: '个人工作台',
      title: '统一传输队列 — 视频与网盘实时下载',
      subtitle: '查看全部下载进度、速度、取消/重试与打开所在目录',
      badge: '传输队列',
      icon: <HardDrive size={14} />,
      run: () => {
        close();
        setWorkbenchView('transfers');
      },
    });
    items.push({
      id: 'wb-plugins',
      group: '个人工作台',
      title: '工作台插件与模块管理',
      subtitle: '导入本地 luma-plugin.json 清单、管理自定义工具卡片与添加小组件',
      icon: <Blocks size={14} />,
      run: () => {
        close();
        setWorkbenchView('plugins');
      },
    });
    items.push({
      id: 'wb-add-widget',
      group: '个人工作台',
      title: '添加桌面小组件 / 切换画布模板',
      subtitle: '打开模块化小组件库：便签、自定义网址砖、本地插件、时钟等',
      icon: <Plus size={14} />,
      run: () => {
        close();
        setWorkbenchView('canvas');
        setLibraryDrawerOpen(true);
      },
    });

    for (const board of wbLayout.boards) {
      items.push({
        id: `wb-board-${board.id}`,
        group: '个人工作台',
        title: `切换画布：${board.name}`,
        subtitle: `包含 ${board.widgets.length} 个模块化小组件`,
        badge: '画布',
        icon: <LayoutDashboard size={13} />,
        run: () => {
          close();
          setActiveBoard(board.id);
          setWorkbenchView('canvas');
        },
      });
    }

    for (const pl of (bootstrap?.workbenchPlugins || []).filter((p) => !p.builtin && p.enabled)) {
      items.push({
        id: `wb-custom-plugin-${pl.id}`,
        group: '个人工作台',
        title: `工作台模块：${pl.name}`,
        subtitle: pl.description || pl.entryUrl || pl.id,
        badge: pl.kind === 'local_manifest' ? '本地插件' : '工具卡片',
        icon: <Sparkles size={13} className="text-accent" />,
        run: async () => {
          close();
          if (pl.entryUrl) {
            try {
              await api.openWorkbenchPluginUrl(pl.entryUrl, pl.defaultProfileId || 0);
              toast.success(`已在隔离窗打开「${pl.name}」`);
            } catch (e) {
              toast.error(String(e));
            }
          } else {
            setWorkbenchView('plugins');
          }
        },
      });
    }

    items.push({
      id: 'act-create',
      group: '快捷动作',
      title: '创建新的浏览器窗口',
      subtitle: '打开 3 秒极速创建面板或进入 46 项完整指纹配置',
      shortcut: 'Ctrl+N',
      icon: <Plus size={14} />,
      run: () => {
        close();
        openQuickCreate();
      },
    });

    items.push({
      id: 'act-theme',
      group: '快捷动作',
      title: resolvedDark ? '切换到纯净浅色主题' : '切换到曜石深色主题',
      subtitle: '同步切换工作台与 Windows 11 DWM Mica Alt 窗口外观',
      shortcut: 'Ctrl+Shift+D',
      icon: resolvedDark ? <Sun size={14} /> : <Moon size={14} />,
      run: async () => {
        close();
        await setThemeMode(resolvedDark ? 'light' : 'dark');
      },
    });

    items.push({
      id: 'act-theme-warm',
      group: '快捷动作',
      title: '切换到暖砂纸感主题 (Warm Sand)',
      subtitle: '低蓝光温润米瓷画布 + 暖铜高对比点缀',
      icon: <Palette size={14} />,
      run: async () => {
        close();
        await setThemeMode('warm');
      },
    });

    items.push({
      id: 'act-arrange-grid',
      group: '快捷动作',
      title: '网格排列所有运行中窗口',
      subtitle: '按显示器 DPI 工作区自动平铺外部真实内核窗口',
      icon: <LayoutGrid size={14} />,
      run: async () => {
        close();
        try {
          const n = await api.arrangeWindows('grid');
          toast.success(`已网格排列 ${n} 个运行窗口`);
        } catch (e) {
          toast.error(String(e));
        }
      },
    });

    items.push({
      id: 'act-check-updates',
      group: '快捷动作',
      title: '检查软件更新（便携热替换）',
      subtitle: '拉取官方更新清单，支持双重 SHA-256 校验与一键无缝升级',
      icon: <ArrowUpCircle size={14} />,
      run: async () => {
        close();
        setPage('settings');
        try {
          const st = await useSyncUpdaterStore.getState().checkForUpdates(false);
          if (st?.updateAvailable && st.availableUpdate) {
            toast.success(`发现新版本 v${st.availableUpdate.version}，可在软件更新卡片下载`);
          } else {
            toast.info('当前已是最新版本');
          }
        } catch (e) {
          toast.error(`检查更新失败：${String(e)}`);
        }
      },
    });

    items.push({
      id: 'act-optimize-memory',
      group: '快捷动作',
      title: '一键活体内存瘦身（不关网页秒降内存）',
      subtitle: '强制 V8/Blink 深度垃圾回收 + Win32 工作集瘦身 + 后台 EcoQoS 提流畅，不掉登录',
      badge: '降内存',
      badgeVariant: 'success',
      icon: <Zap size={14} className="text-accent" />,
      run: async () => {
        close();
        try {
          const rep = await flagshipApi.optimizeMemory(undefined, true);
          const mb = Math.round(rep.reclaimedWorkingSetBytes / (1024 * 1024));
          toast.success(
            `活体瘦身完成：回收物理内存 ${mb} MB（瘦身 ${rep.trimmedProcesses} 个进程 · GC ${rep.cdpPurgedTargets} 页）`
          );
        } catch (e) {
          toast.error(String(e));
        }
      },
    });

    items.push({
      id: 'act-fleet-audit-fix',
      group: '快捷动作',
      title: '全库 100 分防关联体检与一键修复',
      subtitle: '先为待修窗口自动创建安全快照，再统一消除 WebRTC/UA/字体/端口扫描等指纹冲突',
      badge: '安全保护',
      badgeVariant: 'accent',
      icon: <ShieldCheck size={14} className="text-success" />,
      run: async () => {
        close();
        try {
          const rep = await flagshipApi.fixAllProfiles();
          if (rep.fixedProfiles > 0) {
            toast.success(
              `已自动保护并修复 ${rep.fixedProfiles} 个窗口（均分 ${rep.beforeAverageScore} → ${rep.afterAverageScore}）`
            );
            void useAppStore.getState().refreshState();
          } else {
            toast.info(`全库 ${rep.summary.totalProfiles} 个窗口均已达标（均分 ${rep.afterAverageScore}）`);
          }
        } catch (e) {
          toast.error(String(e));
        }
      },
    });

    if (runningCount > 0) {
      items.push({
        id: 'act-hibernate-all',
        group: '快捷动作',
        title: `一键休眠全部 ${runningCount} 个运行中窗口`,
        subtitle: '自动保存全部标签页并瞬间释放 100% 浏览器内存，后续可秒级恢复',
        badge: '释放内存',
        badgeVariant: 'success',
        icon: <Moon size={14} className="text-accent" />,
        run: async () => {
          close();
          try {
            const list = await flagshipApi.hibernateAll('command-palette');
            toast.success(`已休眠 ${list.length} 个窗口并释放内存`);
            void useAppStore.getState().refreshState();
          } catch (e) {
            toast.error(String(e));
          }
        },
      });
    }

    items.push({
      id: 'act-kernel-repair',
      group: '快捷动作',
      title: '内核 PE 完整性体检与残留修复',
      subtitle: '扫描 Chromium / Camoucat / Servo (Rust) 可执行文件并清理孤立下载分片',
      icon: <Cpu size={14} />,
      run: async () => {
        close();
        try {
          const rep = await api.repairKernelStorage();
          toast.success(
            `内核维护完成：清理 ${rep.removedOrphanEntries} 项残留 · 修复 ${rep.prunedManifestEntries} 项损坏清单`
          );
        } catch (e) {
          toast.error(String(e));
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
        badgeVariant: running ? 'success' : 'default',
        icon: <Play size={13} />,
        run: async () => {
          close();
          try {
            if (running) {
              await api.focusProfile(p.id);
              toast.success(`已定位窗口 ${p.config.name}`);
            } else {
              await api.openProfile(p.id);
              toast.success(`正在启动 ${p.config.name}`);
            }
          } catch (e) {
            toast.error(String(e));
          }
        },
      });
      if (!running) {
        items.push({
          id: `prof-headless-${p.id}`,
          group: '浏览器窗口',
          title: `AI 无头后台启动：${p.config.name}`,
          subtitle: `零弹窗后台运行 · 可随时在监控墙实时画面接管 (${formatProfileCode(p.id)})`,
          badge: 'AI 无头',
          badgeVariant: 'accent',
          icon: <Activity size={13} className="text-accent" />,
          run: async () => {
            close();
            try {
              await api.openProfile(p.id, 'headless');
              toast.success(`已以 AI 无头后台启动 ${p.config.name}`);
            } catch (e) {
              toast.error(String(e));
            }
          },
        });
      }
      items.push({
        id: `prof-edit-${p.id}`,
        group: '浏览器窗口',
        title: `编辑配置：${p.config.name}`,
        subtitle: `内核 ${p.config.runtime} · ${p.config.fingerprint.os.toUpperCase()} · ${p.config.fingerprint.timezone}`,
        icon: <Settings size={13} />,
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
        icon: <FolderKanban size={13} />,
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
        icon: <Globe size={13} />,
        run: () => {
          close();
          setPage('proxies');
        },
      });
    }

    const navTargets: Array<{ page: NavPage; title: string; subtitle: string; icon: React.ReactNode }> = [
      { page: 'windows', title: '前往：浏览器窗口', subtitle: '查看并管理所有指纹隔离环境', icon: <LayoutGrid size={14} /> },
      { page: 'control-hub', title: '前往：群控与监控墙', subtitle: 'AI 监控墙、多窗拟人群控同步器与轻量 RPA 宏中心', icon: <Activity size={14} /> },
      { page: 'projects', title: '前往：项目管理', subtitle: '项目分组、默认排列布局与一键启动', icon: <FolderKanban size={14} /> },
      { page: 'proxies', title: '前往：代理 IP', subtitle: '批量智能粘贴、高并发测速与地理同步', icon: <Globe size={14} /> },
      { page: 'accounts', title: '前往：平台账号', subtitle: 'DPAPI 加密账密与 RFC 6238 TOTP 动态验证码', icon: <KeyRound size={14} /> },
      { page: 'extensions', title: '前往：扩展库', subtitle: '目录导入与 CRX2/CRX3 纯 Rust 解包', icon: <Puzzle size={14} /> },
      { page: 'phone-sync', title: '前往：手机互联', subtitle: 'LumaPocket Sync v2.0 扫码配对、电脑互通同步与同 IP 隧道', icon: <Smartphone size={14} /> },
      { page: 'kernels', title: '前往：内核中心', subtitle: 'Fingerprint-Chromium 与 Camoucat 在线安装', icon: <Cpu size={14} /> },
      { page: 'api', title: '前往：API & AI MCP', subtitle: '本地 Control API 与 lumactl MCP 接入', icon: <Terminal size={14} /> },
      { page: 'data', title: '前往：数据管理', subtitle: '健康体检、加密备份与数据迁移', icon: <Database size={14} /> },
      { page: 'settings', title: '前往：软件设置', subtitle: '主题外观、启动默认页与全局行为偏好', icon: <Settings size={14} /> },
    ];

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
    openEditProfile,
    openQuickCreate,
    remoteTabs,
    resolvedDark,
    setActiveBoard,
    setActiveProjectFilter,
    setLibraryDrawerOpen,
    setPage,
    setSpace,
    setThemeMode,
    setWorkbenchView,
    wbLayout.boards,
  ]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    const matched = !q
      ? commands.slice(0, 16)
      : commands
          .filter(
            (c) =>
              c.title.toLowerCase().includes(q) ||
              c.subtitle.toLowerCase().includes(q) ||
              c.group.toLowerCase().includes(q)
          )
          .slice(0, 22);
    // Keep stable grouped order
    return [...matched].sort(
      (a, b) =>
        (GROUP_ORDER.indexOf(a.group) === -1 ? 99 : GROUP_ORDER.indexOf(a.group)) -
        (GROUP_ORDER.indexOf(b.group) === -1 ? 99 : GROUP_ORDER.indexOf(b.group))
    );
  }, [commands, query]);

  const groupedSections = useMemo(() => {
    const sections: Array<{ group: string; entries: Array<{ item: QuickCommand; flatIdx: number }> }> = [];
    const map = new Map<string, Array<{ item: QuickCommand; flatIdx: number }>>();
    filtered.forEach((item, flatIdx) => {
      let arr = map.get(item.group);
      if (!arr) {
        arr = [];
        map.set(item.group, arr);
        sections.push({ group: item.group, entries: arr });
      }
      arr.push({ item, flatIdx });
    });
    return sections;
  }, [filtered]);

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
      if (e.key === 'ArrowDown') {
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
  }, [activeIdx, commandPaletteOpen, filtered]);

  useEffect(() => {
    const container = listRef.current;
    if (!container) return;
    const activeEl = container.querySelector<HTMLElement>(`[data-cmd-idx="${activeIdx}"]`);
    activeEl?.scrollIntoView({ block: 'nearest' });
  }, [activeIdx]);

  return (
    <Dialog
      open={commandPaletteOpen}
      onOpenChange={(open) => {
        if (!open) close();
      }}
      width={630}
      alignTop
      hideHeader
      data-testid="command-palette-dialog"
      bodyClassName="p-0 flex flex-col overflow-hidden"
    >
      {/* Frameless Raycast Search Input Header (zero native blue focus outline) */}
      <div className="flex items-center gap-2.5 px-4 py-3 border-b border-hairline shrink-0">
        <Search className="h-4 w-4 text-ink-muted shrink-0" />
        <input
          ref={inputRef}
          type="text"
          data-no-focus-ring="1"
          data-testid="cmd-palette-input"
          placeholder="搜索工作台、视频下载、网盘下载、运行中网页标签、窗口或命令..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          className="flex-1 min-w-0 bg-transparent text-[14px] text-ink placeholder:text-ink-muted outline-none border-0 shadow-none"
        />
        {(tabsLoading || remoteTabsLoading) && (
          <Loader2 className="h-3.5 w-3.5 animate-spin text-accent shrink-0" />
        )}
        <button
          type="button"
          onClick={close}
          aria-label="关闭命令面板"
          className="rounded-[6px] bg-subtle border border-hairline px-1.5 py-0.5 font-mono text-[10.5px] text-ink-muted hover:text-ink cursor-pointer shrink-0"
        >
          ESC
        </button>
      </div>

      {/* Grouped Results List with subtle bottom scroll fade (Live Cross-Window Tabs merged into its single section header) */}
      <div className="relative overflow-hidden">
        <div ref={listRef} className="max-h-[416px] overflow-y-auto p-2 pb-5 flex flex-col gap-2">
        {groupedSections.length === 0 ? (
          <div className="py-10 text-center text-[12.5px] text-ink-muted">
            没有匹配的打开标签、窗口或命令
          </div>
        ) : (
          groupedSections.map((section) => {
            const isLiveTabsGroup = section.group === '运行中跨窗标签页';
            const isRemoteTabsGroup = section.group === '手机实时标签（电脑互通）';
            return (
            <div key={section.group} className="flex flex-col gap-0.5">
              <div
                data-testid={
                  isLiveTabsGroup
                    ? 'cmd-live-tabs-header'
                    : isRemoteTabsGroup
                      ? 'cmd-remote-tabs-header'
                      : `cmd-group-${section.group}`
                }
                className="flex items-center justify-between gap-2 px-2.5 pt-1 pb-0.5 text-[10.5px] font-semibold tracking-wider text-ink-muted select-none"
              >
                <span
                  data-testid={
                    isLiveTabsGroup || isRemoteTabsGroup ? `cmd-group-${section.group}` : undefined
                  }
                  className="inline-flex items-center gap-1.5"
                >
                  {(isLiveTabsGroup || isRemoteTabsGroup) && (
                    <span className="h-1.5 w-1.5 rounded-full bg-success" />
                  )}
                  <span>
                    {section.group}
                    {isLiveTabsGroup
                      ? `（${tabsLoading ? '同步中...' : `${filteredLiveTabsCount}/${liveTabs.length}`}）`
                      : isRemoteTabsGroup
                        ? `（${section.entries.length}）`
                        : ''}
                  </span>
                </span>
                {isLiveTabsGroup && (
                  <span className="font-normal tracking-normal text-[10.5px] text-ink-muted">
                    Enter 秒切标签 · 点击 × 关闭
                  </span>
                )}
                {isRemoteTabsGroup && (
                  <span className="font-normal tracking-normal text-[10.5px] text-ink-muted">
                    Enter 在桌面对应环境打开
                  </span>
                )}
              </div>
              {section.entries.map(({ item, flatIdx }) => {
                const isActive = flatIdx === activeIdx;
                const lt = item.liveTab;
                const rt = item.remoteTab;
                return (
                  <div
                    key={item.id}
                    role="button"
                    tabIndex={0}
                    data-cmd-idx={flatIdx}
                    data-testid={
                      lt
                        ? `cmd-live-tab-${lt.targetId}`
                        : rt
                          ? `cmd-remote-tab-${item.remoteTabIndex ?? flatIdx}`
                          : undefined
                    }
                    data-remote-sync-uuid={rt ? rt.syncUuid : undefined}
                    onClick={() => void item.run()}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault();
                        void item.run();
                      }
                    }}
                    onMouseEnter={() => setActiveIdx(flatIdx)}
                    className={cn(
                      'flex items-center justify-between gap-3 rounded-[9px] px-2.5 py-2 cursor-pointer transition-colors outline-none',
                      isActive ? 'bg-accent-soft/85 text-ink' : 'hover:bg-hover/70 text-ink'
                    )}
                  >
                    <div className="flex items-center gap-2.5 min-w-0 flex-1">
                      <span
                        className={cn(
                          'inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] border',
                          isActive
                            ? 'bg-canvas border-accent/35 text-accent'
                            : 'bg-subtle border-hairline text-ink-secondary'
                        )}
                      >
                        {item.icon}
                      </span>
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-[13px] font-medium text-ink leading-snug">
                          {item.title}
                        </div>
                        <div className="truncate text-[11.5px] text-ink-muted leading-snug mt-0.5">
                          {item.subtitle}
                        </div>
                      </div>
                    </div>
                    <div className="flex items-center gap-1.5 shrink-0">
                      {item.shortcut && (
                        <kbd className="rounded-[5px] bg-subtle border border-hairline px-1.5 py-0.5 font-mono text-[10.5px] font-medium text-ink-secondary">
                          {item.shortcut}
                        </kbd>
                      )}
                      {item.badge && (
                        <Badge variant={item.badgeVariant ?? 'default'} className="tabular-nums">
                          {rt && <Smartphone className="h-3 w-3 shrink-0" />}
                          <span>{item.badge}</span>
                        </Badge>
                      )}
                      {lt && (
                        <Tooltip content="关闭该标签页">
                          <button
                            type="button"
                            data-testid={`cmd-close-tab-${lt.targetId}`}
                            aria-label="关闭标签页"
                            onClick={(e) => void handleCloseLiveTab(lt, e)}
                            className="inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-ink-muted hover:bg-danger-soft hover:text-danger cursor-pointer"
                          >
                            <X className="h-3 w-3" />
                          </button>
                        </Tooltip>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
            );
          })
        )}
        </div>
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 bottom-0 h-6 bg-gradient-to-t from-[var(--luma-bg-modal-solid)] via-[var(--luma-bg-modal-solid)]/65 to-transparent"
        />
      </div>

      {/* Footer Hints */}
      <div className="flex items-center justify-between gap-3 px-4 py-2 border-t border-hairline bg-subtle/60 text-[11px] text-ink-muted shrink-0">
        <div className="flex items-center gap-3">
          <span>
            <kbd className="rounded bg-canvas border border-hairline px-1 font-mono text-[10px]">↑↓</kbd> 选择
          </span>
          <span>
            <kbd className="rounded bg-canvas border border-hairline px-1 font-mono text-[10px]">Enter</kbd> 执行
          </span>
        </div>
        <span className="tabular-nums">共 {filtered.length} 项匹配</span>
      </div>
    </Dialog>
  );
};
