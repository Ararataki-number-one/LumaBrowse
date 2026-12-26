export type WidgetSize = 'S' | 'M' | 'L' | 'XL';

export type WidgetType =
  | 'video-downloader'
  | 'cloud-drive'
  | 'transfer-queue'
  | 'ai-quota'
  | 'phone-link'
  | 'sticky-note'
  | 'web-tool'
  | 'local-plugin'
  | 'profile-launcher'
  | 'clock-actions';

export type WidgetTone = 'neutral' | 'cobalt' | 'emerald' | 'amber' | 'violet' | 'rose';
export type CanvasWallpaper = 'paper' | 'dots' | 'grid';

export interface CanvasWidgetItem {
  id: string;
  type: WidgetType;
  title: string;
  size: WidgetSize;
  tone: WidgetTone;
  noteContent?: string;
  toolUrl?: string;
  toolIcon?: string;
  toolDesc?: string;
  pluginId?: string;
  profileId?: number;
}

export interface CanvasBoard {
  id: string;
  name: string;
  wallpaper: CanvasWallpaper;
  widgets: CanvasWidgetItem[];
}

export interface WorkbenchCanvasLayout {
  version: number;
  activeBoardId: string;
  boards: CanvasBoard[];
}

export interface WidgetCatalogEntry {
  type: WidgetType;
  title: string;
  subtitle: string;
  defaultSize: WidgetSize;
  defaultTone: WidgetTone;
  badge: string;
  allowMultiple: boolean;
}

export const WIDGET_SIZE_META: Record<
  WidgetSize,
  { label: string; gridHint: string; spanClass: string }
> = {
  S: {
    label: 'S',
    gridHint: '1×1 小砖',
    spanClass: 'col-span-1 row-span-1 min-h-[146px]',
  },
  M: {
    label: 'M',
    gridHint: '2×1 横条',
    spanClass: 'col-span-1 md:col-span-2 row-span-1 min-h-[146px]',
  },
  L: {
    label: 'L',
    gridHint: '2×2 卡片',
    spanClass: 'col-span-1 md:col-span-2 row-span-2 min-h-[296px]',
  },
  XL: {
    label: 'XL',
    gridHint: '4×2 宽幅',
    spanClass: 'col-span-1 md:col-span-2 xl:col-span-4 row-span-2 min-h-[296px]',
  },
};

export const WIDGET_CATALOG: WidgetCatalogEntry[] = [
  {
    type: 'video-downloader',
    title: '视频下载',
    subtitle: '粘贴链接即刻解析画质/音频/字幕，复用隔离环境 Cookie 与代理',
    defaultSize: 'L',
    defaultTone: 'cobalt',
    badge: '旗舰模块',
    allowMultiple: false,
  },
  {
    type: 'cloud-drive',
    title: '网盘下载',
    subtitle: '17 家主流网盘口令识别 + 提取码提取 + 原生断点续传直链下载',
    defaultSize: 'L',
    defaultTone: 'emerald',
    badge: '旗舰模块',
    allowMultiple: false,
  },
  {
    type: 'transfer-queue',
    title: '传输队列',
    subtitle: '实时聚合视频与网盘下载进度、速率、取消/重试与打开目录',
    defaultSize: 'M',
    defaultTone: 'neutral',
    badge: '实时监控',
    allowMultiple: false,
  },
  {
    type: 'phone-link',
    title: '手机互联与快传',
    subtitle: '拖放文件隔空发手机 · 同步便签收藏 · 查收手机代下与定向收件箱',
    defaultSize: 'M',
    defaultTone: 'emerald',
    badge: '跨端互通',
    allowMultiple: false,
  },
  {
    type:'ai-quota',title:'AI 额度与切号',subtitle:'查看主账号、剩余配额和冷却时间，切换到可用的独立上游',defaultSize:'M',defaultTone:'violet',badge:'按需添加',allowMultiple:false,
  },{
    type: 'sticky-note',
    title: '自由便签',
    subtitle: '可添加多张桌面便利贴，随时记录灵感、待办、提取码与流程备忘',
    defaultSize: 'S',
    defaultTone: 'amber',
    badge: '可多开',
    allowMultiple: true,
  },
  {
    type: 'web-tool',
    title: '自定义工具卡片',
    subtitle: '将任意高频效率网站、AI 工具或内部面板做成可绑定环境的桌面砖块',
    defaultSize: 'S',
    defaultTone: 'violet',
    badge: '无限扩展',
    allowMultiple: true,
  },
  {
    type: 'local-plugin',
    title: '本地插件模块',
    subtitle: '导入本地 luma-plugin.json 清单，以原生小组件形态驻留工作台桌面',
    defaultSize: 'S',
    defaultTone: 'cobalt',
    badge: 'luma-plugin.json',
    allowMultiple: true,
  },
  {
    type: 'profile-launcher',
    title: '隔离环境快启',
    subtitle: '可选桥接小组件：将收藏的浏览器环境一键启动（不用时随时移除）',
    defaultSize: 'M',
    defaultTone: 'neutral',
    badge: '可选桥接',
    allowMultiple: false,
  },
  {
    type: 'clock-actions',
    title: '时钟与快捷指令',
    subtitle: '极简数字桌面时钟 + 一键直达命令面板、新建便签、导入插件与下载目录',
    defaultSize: 'S',
    defaultTone: 'neutral',
    badge: '桌面实用',
    allowMultiple: false,
  },
];

export type CanvasTemplateId = 'balanced' | 'downloader-hub' | 'notes-studio';

export function buildPresetWidgets(template: CanvasTemplateId): CanvasWidgetItem[] {
  if (template === 'downloader-hub') {
    return [
      {
        id: 'w-video-main',
        type: 'video-downloader',
        title: '视频下载',
        size: 'L',
        tone: 'cobalt',
      },
      {
        id: 'w-cloud-main',
        type: 'cloud-drive',
        title: '网盘下载',
        size: 'L',
        tone: 'emerald',
      },
      {
        id: 'w-transfers-xl',
        type: 'transfer-queue',
        title: '统一传输队列',
        size: 'XL',
        tone: 'neutral',
      },
    ];
  }
  if (template === 'notes-studio') {
    return [
      {
        id: 'w-clock-studio',
        type: 'clock-actions',
        title: '桌面时钟与指令',
        size: 'S',
        tone: 'neutral',
      },
      {
        id: 'w-note-1',
        type: 'sticky-note',
        title: '今日重点清单',
        size: 'M',
        tone: 'amber',
        noteContent: '• 整理本周视频素材与字幕归档\n• 核对 17 家网盘资源提取码\n• 备份常用本地插件配置',
      },
      {
        id: 'w-tool-1',
        type: 'web-tool',
        title: 'DeepSeek 工作台',
        size: 'S',
        tone: 'violet',
        toolUrl: 'https://chat.deepseek.com/',
        toolIcon: 'sparkles',
        toolDesc: '在独立隔离窗中一键直达 AI 助手',
        profileId: 0,
      },
      {
        id: 'w-profile-bridge',
        type: 'profile-launcher',
        title: '常用隔离环境快启',
        size: 'M',
        tone: 'cobalt',
      },
      {
        id: 'w-note-2',
        type: 'sticky-note',
        title: '灵感速记',
        size: 'M',
        tone: 'emerald',
        noteContent: '一切皆可模块化：拖拽排序、自由调整 S/M/L/XL 尺寸，打造专属桌面。',
      },
    ];
  }
  // Default 'balanced' desktop
  return [
    {
      id: 'w-video-main',
      type: 'video-downloader',
      title: '视频下载',
      size: 'L',
      tone: 'cobalt',
    },
    {
      id: 'w-cloud-main',
      type: 'cloud-drive',
      title: '网盘下载',
      size: 'L',
      tone: 'emerald',
    },
    {
      id: 'w-transfers-main',
      type: 'transfer-queue',
      title: '统一传输队列',
      size: 'M',
      tone: 'neutral',
    },
    {
      id: 'w-note-default',
      type: 'sticky-note',
      title: '桌面便签',
      size: 'S',
      tone: 'amber',
      noteContent: '• 点击右上角「自定义布局」可拖拽重排与缩放尺寸\n• 支持添加多张便签、网址卡片与本地插件',
    },
    {
      id: 'w-clock-default',
      type: 'clock-actions',
      title: '时钟与快捷指令',
      size: 'S',
      tone: 'neutral',
    },
  ];
}

export function createDefaultCanvasLayout(): WorkbenchCanvasLayout {
  return {
    version: 1,
    activeBoardId: 'board-main',
    boards: [
      {
        id: 'board-main',
        name: '主桌面',
        wallpaper: 'dots',
        widgets: buildPresetWidgets('balanced'),
      },
      {
        id: 'board-studio',
        name: '效率与便签墙',
        wallpaper: 'grid',
        widgets: buildPresetWidgets('notes-studio'),
      },
    ],
  };
}

export function parseCanvasLayout(raw: unknown): WorkbenchCanvasLayout | null {
  if (!raw || typeof raw !== 'object') return null;
  const obj = raw as Partial<WorkbenchCanvasLayout>;
  if (!Array.isArray(obj.boards) || obj.boards.length === 0) return null;
  const boards: CanvasBoard[] = [];
  for (const b of obj.boards) {
    if (!b || typeof b !== 'object' || typeof b.id !== 'string' || typeof b.name !== 'string') {
      continue;
    }
    const wallpaper: CanvasWallpaper =
      b.wallpaper === 'paper' || b.wallpaper === 'grid' ? b.wallpaper : 'dots';
    const widgets: CanvasWidgetItem[] = Array.isArray(b.widgets)
      ? b.widgets
          .filter((w): w is CanvasWidgetItem => Boolean(w && typeof w.id === 'string' && typeof w.type === 'string'))
          .map((w) => ({
            ...w,
            size: (['S', 'M', 'L', 'XL'].includes(w.size) ? w.size : 'M') as WidgetSize,
            tone: (['neutral', 'cobalt', 'emerald', 'amber', 'violet', 'rose'].includes(w.tone)
              ? w.tone
              : 'neutral') as WidgetTone,
          }))
      : [];
    boards.push({
      id: b.id,
      name: b.name.slice(0, 24) || '未命名画布',
      wallpaper,
      widgets,
    });
  }
  if (boards.length === 0) return null;
  const activeBoardId = boards.some((b) => b.id === obj.activeBoardId)
    ? String(obj.activeBoardId)
    : boards[0].id;
  return {
    version: 1,
    activeBoardId,
    boards,
  };
}
