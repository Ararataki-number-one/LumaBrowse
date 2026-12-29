import { visibleInterval } from '../../../runtime/visibleInterval';
import React, { useEffect, useState } from 'react';
import { HardDrive, PackagePlus, Search, StickyNote } from 'lucide-react';
import { useAppStore } from '../../../store/useAppStore';
import { useWorkbenchCanvasStore } from '../../../store/useWorkbenchCanvasStore';
import { toast } from '../../ui';

export const ClockActionsWidget: React.FC<{ onOpenImportModal: () => void }> = ({
  onOpenImportModal,
}) => {
  const [nowDate, setNowDate] = useState(() => new Date());
  const setCommandPaletteOpen = useAppStore((s) => s.setCommandPaletteOpen);
  const addWidget = useWorkbenchCanvasStore((s) => s.addWidget);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);

  useEffect(() => {
    const id = visibleInterval(() => setNowDate(new Date()), 15000);
    return () => id();
  }, []);

  const hh = String(nowDate.getHours()).padStart(2, '0');
  const mm = String(nowDate.getMinutes()).padStart(2, '0');
  const weekdays = ['周日', '周一', '周二', '周三', '周四', '周五', '周六'];
  const dateStr = `${nowDate.getMonth() + 1}月${nowDate.getDate()}日 · ${weekdays[nowDate.getDay()]}`;

  return (
    <div className="flex flex-1 min-h-0 flex-col justify-between gap-2">
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-[26px] font-bold tracking-tight text-ink tabular-nums leading-none">
          {hh}:{mm}
        </span>
        <span className="text-[11px] text-ink-muted tabular-nums">{dateStr}</span>
      </div>

      <div className="grid grid-cols-2 gap-1.5">
        <button
          type="button"
          onClick={() => setCommandPaletteOpen(true)}
          className="flex items-center gap-1.5 rounded-[7px] border border-hairline bg-subtle/60 px-2 py-1.5 text-[11px] font-medium text-ink-secondary hover:border-strong hover:text-ink cursor-pointer transition-colors"
        >
          <Search className="h-3 w-3 text-accent shrink-0" />
          <span className="truncate">命令面板</span>
        </button>
        <button
          type="button"
          onClick={() => {
            addWidget({
              type: 'sticky-note',
              title: '新建便签',
              size: 'S',
              tone: 'amber',
              noteContent: '',
            });
            toast.success('已添加一张新桌面便签');
          }}
          className="flex items-center gap-1.5 rounded-[7px] border border-hairline bg-subtle/60 px-2 py-1.5 text-[11px] font-medium text-ink-secondary hover:border-strong hover:text-ink cursor-pointer transition-colors"
        >
          <StickyNote className="h-3 w-3 text-warning shrink-0" />
          <span className="truncate">新建便签</span>
        </button>
        <button
          type="button"
          onClick={onOpenImportModal}
          className="flex items-center gap-1.5 rounded-[7px] border border-hairline bg-subtle/60 px-2 py-1.5 text-[11px] font-medium text-ink-secondary hover:border-strong hover:text-ink cursor-pointer transition-colors"
        >
          <PackagePlus className="h-3 w-3 text-accent shrink-0" />
          <span className="truncate">导入插件</span>
        </button>
        <button
          type="button"
          onClick={() => setWorkbenchView('transfers')}
          className="flex items-center gap-1.5 rounded-[7px] border border-hairline bg-subtle/60 px-2 py-1.5 text-[11px] font-medium text-ink-secondary hover:border-strong hover:text-ink cursor-pointer transition-colors"
        >
          <HardDrive className="h-3 w-3 text-success shrink-0" />
          <span className="truncate">传输队列</span>
        </button>
      </div>
    </div>
  );
};
