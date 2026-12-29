import { Blocks, Cloud, Film, Globe, HardDrive, LayoutDashboard, Plus, Sparkles } from 'lucide-react';
import { api } from '../../api/client';
import type { BootstrapState } from '../../api/types';
import { useAppStore } from '../../store/useAppStore';
import { useWorkbenchCanvasStore } from '../../store/useWorkbenchCanvasStore';
import type { CanvasBoard } from '../../types/workbenchCanvas';
import { toast } from '../ui';
import type { QuickCommand } from './model';

export function appendWorkbench(
  items: QuickCommand[],
  close: () => void,
  bootstrap: BootstrapState | null,
  boards: CanvasBoard[]
) {
  const { setSpace, setWorkbenchView } = useAppStore.getState();
  const { setActiveBoard, setLibraryDrawerOpen } = useWorkbenchCanvasStore.getState();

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

  for (const board of boards) {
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
}
