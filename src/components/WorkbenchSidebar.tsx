import React, { useState } from 'react';
import {
  ArrowLeft,
  Blocks,
  Check,
  Cloud,
  Film,
  FolderOpen,
  HardDrive,
  LayoutDashboard,
  Plus,
  Trash2,
} from 'lucide-react';
import { cn } from '../lib/cn';
import type { WorkbenchView } from '../store/useAppStore';
import { useWorkbenchCanvasStore } from '../store/useWorkbenchCanvasStore';
import { useWorkbenchStore } from '../store/useWorkbenchStore';
import { formatDisplayPath } from '../utils/pathDisplay';
import { Tooltip, toast } from './ui';

interface WorkbenchSidebarProps {
  sidebarCollapsed: boolean;
  workbenchView: WorkbenchView;
  version: string;
  setWorkbenchView: (view: WorkbenchView) => void;
  setSpace: (space: 'browser' | 'workbench') => void;
}

export const WorkbenchSidebar: React.FC<WorkbenchSidebarProps> = ({
  sidebarCollapsed,
  workbenchView,
  version,
  setWorkbenchView,
  setSpace,
}) => {
  const [creatingBoard, setCreatingBoard] = useState(false);
  const [newBoardName, setNewBoardName] = useState('');

  const transferCount = useWorkbenchStore((s) => s.overview?.transfers.length ?? 0);
  const pluginCount = useWorkbenchStore((s) => s.overview?.plugins.length);
  const downloadDir = useWorkbenchStore((s) => s.overview?.downloadDir);
  const wbLayout = useWorkbenchCanvasStore((s) => s.layout);
  const setActiveBoard = useWorkbenchCanvasStore((s) => s.setActiveBoard);
  const createBoard = useWorkbenchCanvasStore((s) => s.createBoard);
  const deleteBoard = useWorkbenchCanvasStore((s) => s.deleteBoard);

  const activeTransfersCount = useWorkbenchStore(
    (s) =>
      s.overview?.transfers.reduce(
        (n, t) => n + Number(t.status === 'running' || t.status === 'queued'),
        0
      ) ?? 0
  );

  const wbModuleNav: Array<{
    key: WorkbenchView;
    label: string;
    icon: React.ReactNode;
    badge?: number;
    badgeActive?: boolean;
  }> = [
    {
      key: 'video-downloader',
      label: '视频下载',
      icon: <Film size={15} strokeWidth={1.75} />,
    },
    {
      key: 'cloud-drive',
      label: '网盘下载',
      icon: <Cloud size={15} strokeWidth={1.75} />,
    },
    {
      key: 'transfers',
      label: '传输队列',
      icon: <HardDrive size={15} strokeWidth={1.75} />,
      badge:
        activeTransfersCount > 0
          ? activeTransfersCount
          : (transferCount || 0) > 0
            ? transferCount
            : undefined,
      badgeActive: activeTransfersCount > 0,
    },
    {
      key: 'plugins',
      label: '插件与模块',
      icon: <Blocks size={15} strokeWidth={1.75} />,
      badge: pluginCount,
    },
  ];

  const handleConfirmNewBoard = () => {
    const clean = newBoardName.trim();
    if (!clean) {
      setCreatingBoard(false);
      return;
    }
    const created = createBoard(clean);
    setWorkbenchView('canvas');
    setNewBoardName('');
    setCreatingBoard(false);
    toast.success(`已创建工作台画布「${created.name}」`);
  };

  return (
    <>
      <nav
        aria-label="工作台导航"
        className={cn(
          'flex-1 min-h-0 overflow-y-auto flex flex-col gap-0.5 pt-0.5',
          sidebarCollapsed ? 'px-2' : 'px-2.5'
        )}
      >
        {sidebarCollapsed && (
          <Tooltip content="桌面画布" side="right">
            <button
              type="button"
              data-wb-nav="canvas"
              aria-label="桌面画布"
              onClick={() => setWorkbenchView('canvas')}
              className={cn(
                'flex h-9 w-full items-center justify-center rounded-[8px] transition-colors cursor-pointer',
                workbenchView === 'canvas'
                  ? 'bg-canvas text-accent shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
                  : 'text-ink-muted border border-transparent hover:bg-hover/70 hover:text-ink'
              )}
            >
              <LayoutDashboard size={15} strokeWidth={1.75} />
            </button>
          </Tooltip>
        )}

        {!sidebarCollapsed && (
          <div className="flex flex-col gap-0.5 pb-1">
            <div className="flex items-center justify-between px-2 py-1 text-[11px] font-semibold tracking-wide text-ink-muted">
              <span>我的画布桌面</span>
              <button
                type="button"
                data-testid="wb-new-board-btn"
                aria-label="新建画布"
                onClick={() => setCreatingBoard((v) => !v)}
                className="inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
              >
                <Plus size={12.5} />
              </button>
            </div>

            {creatingBoard && (
              <div className="px-1 pb-1 flex items-center gap-1">
                <input
                  type="text"
                  autoFocus
                  data-testid="wb-new-board-input"
                  placeholder="画布名称..."
                  value={newBoardName}
                  onChange={(e) => setNewBoardName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') handleConfirmNewBoard();
                    if (e.key === 'Escape') {
                      setCreatingBoard(false);
                      setNewBoardName('');
                    }
                  }}
                  className="h-7 flex-1 min-w-0 rounded-[7px] border border-accent bg-canvas px-2 text-[12px] text-ink outline-none"
                />
                <button
                  type="button"
                  onClick={handleConfirmNewBoard}
                  className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] bg-accent text-accent-fg cursor-pointer"
                >
                  <Check size={13} />
                </button>
              </div>
            )}

            {wbLayout.boards.map((board) => {
              const active = workbenchView === 'canvas' && wbLayout.activeBoardId === board.id;
              return (
                <div
                  key={board.id}
                  className={cn(
                    'group relative flex items-center gap-1 rounded-[8px] pr-1 transition-colors',
                    active
                      ? 'bg-canvas text-ink shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
                      : 'text-ink-secondary border border-transparent hover:bg-hover/70 hover:text-ink'
                  )}
                >
                  {active && (
                    <span
                      aria-hidden="true"
                      className="absolute left-0 top-1.5 bottom-1.5 w-[2.5px] rounded-full bg-accent"
                    />
                  )}
                  <button
                    type="button"
                    data-testid={`sidebar-board-${board.id}`}
                    onClick={() => {
                      setActiveBoard(board.id);
                      setWorkbenchView('canvas');
                    }}
                    className="flex h-8 flex-1 min-w-0 items-center gap-2 px-2.5 text-[12.5px] font-medium cursor-pointer"
                  >
                    <LayoutDashboard
                      size={14}
                      className={active ? 'text-accent shrink-0' : 'text-ink-muted shrink-0'}
                    />
                    <span className="flex-1 truncate text-left">{board.name}</span>
                    <span className="tabular-nums rounded-[5px] bg-subtle px-1.5 py-[1px] text-[10.5px] font-semibold text-ink-muted">
                      {board.widgets.length}
                    </span>
                  </button>
                  {wbLayout.boards.length > 1 && (
                    <button
                      type="button"
                      aria-label={`删除画布${board.name}`}
                      onClick={() => {
                        deleteBoard(board.id);
                        toast.info(`已删除画布「${board.name}」`);
                      }}
                      className="hidden group-hover:inline-flex h-5 w-5 items-center justify-center rounded text-ink-muted hover:bg-danger-soft hover:text-danger cursor-pointer"
                    >
                      <Trash2 size={11.5} />
                    </button>
                  )}
                </div>
              );
            })}

            <div className="my-2 mx-1 h-px bg-hairline" />
            <div className="px-2 py-1 text-[11px] font-semibold tracking-wide text-ink-muted">
              独立专业模块
            </div>
          </div>
        )}

        {wbModuleNav.map((item) => {
          const active = workbenchView === item.key;
          const btn = (
            <button
              key={item.key}
              type="button"
              data-wb-nav={item.key}
              aria-label={item.label}
              aria-current={active ? 'page' : undefined}
              onClick={() => setWorkbenchView(item.key)}
              className={cn(
                'group relative flex w-full items-center gap-2.5 rounded-[8px] text-[12.5px] font-medium',
                'transition-[background-color,color] duration-140 ease-[var(--luma-ease)] cursor-pointer select-none',
                sidebarCollapsed ? 'h-9 justify-center px-0' : 'h-8 px-2.5',
                active
                  ? 'bg-canvas text-ink shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
                  : 'text-ink-secondary border border-transparent hover:bg-hover/70 hover:text-ink'
              )}
            >
              {active && !sidebarCollapsed && (
                <span
                  aria-hidden="true"
                  className="absolute left-0 top-1.5 bottom-1.5 w-[2.5px] rounded-full bg-accent"
                />
              )}
              <span
                className={cn(
                  'inline-flex shrink-0 items-center transition-colors',
                  active ? 'text-accent' : 'text-ink-muted group-hover:text-ink-secondary'
                )}
              >
                {item.icon}
              </span>
              {!sidebarCollapsed && (
                <>
                  <span className="flex-1 truncate text-left">{item.label}</span>
                  {item.badge !== undefined && (
                    <span
                      className={cn(
                        'tabular-nums rounded-[5px] px-1.5 py-[1px] text-[10.5px] font-semibold',
                        item.badgeActive ? 'bg-accent-soft text-accent' : 'bg-subtle text-ink-muted'
                      )}
                    >
                      {item.badge}
                    </span>
                  )}
                </>
              )}
            </button>
          );
          return sidebarCollapsed ? (
            <Tooltip key={item.key} content={item.label} side="right">
              {btn}
            </Tooltip>
          ) : (
            btn
          );
        })}
      </nav>

      {!sidebarCollapsed && (
        <div className="shrink-0 py-2.5 px-2.5 flex flex-col gap-1.5">
          <div className="rounded-[10px] bg-canvas/80 border border-hairline px-2.5 py-2 flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2 text-[11px]">
              <span className="inline-flex items-center gap-1.5 font-medium text-ink-secondary">
                <FolderOpen size={12} className="text-accent shrink-0" />
                <span>默认保存目录</span>
              </span>
              <span className="tabular-nums text-ink-muted font-mono text-[10.5px]">v{version}</span>
            </div>
            <div className="truncate text-[11px] font-mono text-ink-muted">
              {formatDisplayPath(downloadDir)}
            </div>
          </div>
          <button
            type="button"
            data-testid="wb-back-to-browser-btn"
            onClick={() => setSpace('browser')}
            className="flex h-7 w-full items-center justify-center gap-1.5 rounded-[8px] border border-hairline bg-subtle/60 text-[11.5px] font-medium text-ink-secondary hover:border-strong hover:bg-canvas hover:text-ink transition-colors cursor-pointer"
          >
            <ArrowLeft size={12.5} />
            <span>切回浏览器空间</span>
          </button>
        </div>
      )}
    </>
  );
};
