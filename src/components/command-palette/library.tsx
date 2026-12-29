import type { ReactNode } from 'react';
import {
  Activity, Cpu, Database, FolderKanban, Globe, KeyRound, LayoutGrid,
  Play, Puzzle, Settings, Smartphone, Terminal,
} from 'lucide-react';
import { api } from '../../api/client';
import type { BootstrapState } from '../../api/types';
import { useAppStore, type NavPage } from '../../store/useAppStore';
import { formatProfileCode } from '../../theme/tokens';
import { toast } from '../ui';
import type { QuickCommand } from './model';

const navTargets: Array<{ page: NavPage; title: string; subtitle: string; icon: ReactNode }> = [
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

export function appendLibrary(
  items: QuickCommand[],
  close: () => void,
  bootstrap: BootstrapState | null
) {
  const { openEditProfile, setActiveProjectFilter, setPage } = useAppStore.getState();
  const runningSet = new Set((bootstrap?.running || []).map((r) => r.profileId));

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
}
