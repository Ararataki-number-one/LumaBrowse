import {
  Download,
  FileLock2,
  Globe,
  Inbox,
  LayoutDashboard,
  MonitorSmartphone,
  StickyNote,
  Tv,
} from 'lucide-react';
import { Badge } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';

export function CompanionTools() {
  const setPage = useAppStore((s) => s.setPage);
  const setSpace = useAppStore((s) => s.setSpace);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);
  const setCommandPaletteOpen = useAppStore((s) => s.setCommandPaletteOpen);

  return (
    <section
      data-testid="sync-companion-strip"
      className="grid grid-cols-2 lg:grid-cols-4 gap-2.5"
    >
      <div className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1">
        <div className="flex items-center justify-between gap-2">
          <Globe className="h-4 w-4 text-success shrink-0" />
          <Badge variant="success" className="text-[10.5px]">
            已就绪
          </Badge>
        </div>
        <div className="text-[12.5px] font-semibold text-ink">同 IP 加密代理隧道</div>
        <div className="text-[11px] text-ink-muted leading-snug">
          经 Iroh 专线复用电脑 ProxyBridge 出口 IP
        </div>
      </div>

      <button
        type="button"
        onClick={() => {
          setSpace('workbench');
          setWorkbenchView('transfers');
        }}
        className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1 text-left hover:border-strong hover:bg-subtle transition-colors cursor-pointer"
      >
        <div className="flex items-center justify-between gap-2 w-full">
          <Download className="h-4 w-4 text-success shrink-0" />
          <Badge variant="success" className="text-[10.5px]">
            已就绪
          </Badge>
        </div>
        <div className="text-[12.5px] font-semibold text-ink">远程代下与隔空快传</div>
        <div className="text-[11px] text-ink-muted leading-snug">
          手机提交直链代下 · 断点隔空快传 →
        </div>
      </button>

      <button
        type="button"
        onClick={() => {
          setSpace('workbench');
          setWorkbenchView('canvas');
        }}
        className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1 text-left hover:border-strong hover:bg-subtle transition-colors cursor-pointer"
      >
        <div className="flex items-center justify-between gap-2 w-full">
          <StickyNote className="h-4 w-4 text-success shrink-0" />
          <Badge variant="success" className="text-[10.5px]">
            已就绪
          </Badge>
        </div>
        <div className="text-[12.5px] font-semibold text-ink">Bento 便签与网盘收藏同步</div>
        <div className="text-[11px] text-ink-muted leading-snug">
          自由便签冲突保护 · 网盘收藏互通 →
        </div>
      </button>

      <div className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1">
        <div className="flex items-center justify-between gap-2">
          <Inbox className="h-4 w-4 text-success shrink-0" />
          <Badge variant="success" className="text-[10.5px]">
            已就绪
          </Badge>
        </div>
        <div className="text-[12.5px] font-semibold text-ink">定向防串号收件箱</div>
        <div className="text-[11px] text-ink-muted leading-snug">
          按隔离环境定向投送，绝不污染系统剪贴板
        </div>
      </div>

      <button
        type="button"
        onClick={() => setCommandPaletteOpen(true)}
        className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1 text-left hover:border-strong hover:bg-subtle transition-colors cursor-pointer"
      >
        <div className="flex items-center justify-between gap-2 w-full">
          <LayoutDashboard className="h-4 w-4 text-success shrink-0" />
          <Badge variant="success" className="text-[10.5px]">
            已就绪
          </Badge>
        </div>
        <div className="text-[12.5px] font-semibold text-ink">Ctrl+K 手机实时标签</div>
        <div className="text-[11px] text-ink-muted leading-snug">
          聚合手机实时标签 · 一键桌面打开 →
        </div>
      </button>

      <button
        type="button"
        onClick={() => setPage('data')}
        className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1 text-left hover:border-strong hover:bg-subtle transition-colors cursor-pointer"
      >
        <div className="flex items-center justify-between gap-2 w-full">
          <FileLock2 className="h-4 w-4 text-success shrink-0" />
          <Badge variant="success" className="text-[10.5px]">
            已就绪
          </Badge>
        </div>
        <div className="text-[12.5px] font-semibold text-ink">标准 age 跨端加密包</div>
        <div className="text-[11px] text-ink-muted leading-snug">
          离线 .lpenv 无损互导 · 数据管理 →
        </div>
      </button>

      <div className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1">
        <div className="flex items-center justify-between gap-2">
          <Tv className="h-4 w-4 text-success shrink-0" />
          <Badge variant="success" className="text-[10.5px]">
            已就绪
          </Badge>
        </div>
        <div className="text-[12.5px] font-semibold text-ink">Apollo 虚拟屏</div>
        <div className="text-[11px] text-ink-muted leading-snug">
          外置伴侣联动 · 手机远控虚拟桌面
        </div>
      </div>

      <div className="rounded-[10px] border border-hairline bg-subtle/55 p-2.5 flex flex-col gap-1">
        <div className="flex items-center justify-between gap-2">
          <MonitorSmartphone className="h-4 w-4 text-success shrink-0" />
          <Badge variant="success" className="text-[10.5px]">
            已就绪
          </Badge>
        </div>
        <div className="text-[12.5px] font-semibold text-ink">scrcpy 投屏</div>
        <div className="text-[11px] text-ink-muted leading-snug">
          Apache-2.0 伴侣 · 电脑键鼠控手机
        </div>
      </div>
    </section>
  );
}
