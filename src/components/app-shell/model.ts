import type { AppStoreState, NavPage, WorkbenchView } from '../../store/useAppStore';
import type { ShortcutActionId } from '../../utils/shortcuts';

export interface ShellProps extends Pick<AppStoreState, 'space' | 'page' | 'workbenchView' | 'sidebarCollapsed'> {
  shortcuts: Record<ShortcutActionId, string>;
  runningCount: number;
  kernelReady: boolean;
  readyKernelLabel: string;
}

export const PAGE_TITLES: Record<NavPage, string> = {
  windows: '浏览器窗口',
  create: '创建 / 编辑窗口',
  'control-hub': '群控与自动化',
  projects: '项目管理',
  proxies: '代理 IP',
  accounts: '平台账号',
  extensions: '扩展库',
  'ai-quota': 'AI 额度与切号',
  'roll-call': '晚点名签到',
  'phone-sync': '手机互联',
  kernels: '内核中心',
  api: 'API & AI MCP',
  data: '数据管理',
  settings: '软件设置',
};

export const WORKBENCH_TITLES: Record<WorkbenchView, string> = {
  canvas: '桌面画布',
  'video-downloader': '视频下载',
  'cloud-drive': '网盘下载',
  transfers: '统一传输队列',
  plugins: '插件与模块管理',
};
