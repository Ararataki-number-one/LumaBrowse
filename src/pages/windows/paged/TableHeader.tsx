import React, { useRef, useState } from 'react';
import { cn } from '../../../lib/cn';
import { Checkbox } from '../../../components/ui';
import type { Props } from './types';

interface ResizableThProps {
  colKey: string;
  width: number;
  flexGrow?: boolean;
  onColResize: (key: string, width: number, commit: boolean) => void;
  onColReset: (key: string) => void;
  onGuideChange: (clientX: number | null) => void;
  children: React.ReactNode;
}

const ResizableTh: React.FC<ResizableThProps> = ({
  colKey,
  width,
  flexGrow,
  onColResize,
  onColReset,
  onGuideChange,
  children,
}) => {
  const startX = useRef(0);
  const startW = useRef(0);
  const dragCleanup = useRef<(() => void) | null>(null);
  React.useEffect(() => () => dragCleanup.current?.(), []);
  const [dragging, setDragging] = useState(false);

  const onMouseDown = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    dragCleanup.current?.();
    const cursor = document.body.style.cursor;
    startX.current = e.clientX;
    startW.current = width;
    let latestW = width;
    setDragging(true);
    onGuideChange(e.clientX);
    document.body.style.cursor = 'col-resize';

    const onMove = (ev: MouseEvent) => {
      latestW = Math.round(Math.max(80, Math.min(480, startW.current + (ev.clientX - startX.current))));
      onColResize(colKey, latestW, false);
      onGuideChange(ev.clientX);
    };
    const endDrag = () => {
      dragCleanup.current = null;
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
      window.removeEventListener('blur', onUp);
      document.body.style.cursor = cursor;
      onGuideChange(null);
    };
    const onUp = () => {
      endDrag();
      setDragging(false);
      if (latestW !== startW.current) {
        onColResize(colKey, latestW, true);
      }
    };
    dragCleanup.current = endDrag;
    window.addEventListener('blur', onUp);
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  return (
    <th
      data-col-key={colKey}
      style={flexGrow ? undefined : { width }}
      className="relative select-none px-2 py-2 text-left text-[11.5px] font-semibold text-ink-secondary whitespace-nowrap"
    >
      {children}
      <span
        data-testid={`col-resize-${colKey}`}
        title="拖拽调整列宽，双击恢复默认宽度"
        onMouseDown={onMouseDown}
        onDoubleClick={(e) => {
          e.preventDefault();
          e.stopPropagation();
          onColReset(colKey);
        }}
        role="separator"
        aria-orientation="vertical"
        className={cn(
          'absolute top-1.5 bottom-1.5 right-0 w-1.5 cursor-col-resize rounded-full transition-colors',
          dragging ? 'bg-accent' : 'hover:bg-accent/50'
        )}
      />
    </th>
  );
};

const fixedHeaderClass =
  'px-2 py-2 text-left text-[11.5px] font-semibold text-ink-secondary whitespace-nowrap';

export function TableHeader({ model }: { model: Props }) {
  const {
    colWidths,
    handleGuideChange,
    handleColResize,
    handleColReset,
    compactView,
    showKernel,
    showNote,
    showTags,
    showProject,
    showLastUsed,
    needsHorizontalScroll,
    renderSortTitle,
    allPagedSelected,
    somePagedSelected,
    toggleAllPaged,
  } = model;
  return (
    <thead className="sticky top-0 z-[5] bg-subtle border-b border-hairline">
      <tr>
        <th className="w-[38px] px-1 py-2 text-center">
          <Checkbox
            data-testid="table-select-all"
            aria-label="全选当前页窗口"
            checked={allPagedSelected}
            indeterminate={somePagedSelected}
            onCheckedChange={toggleAllPaged}
          />
        </th>
        <ResizableTh
          colKey="code"
          width={colWidths.code}
          onColResize={handleColResize}
          onColReset={handleColReset}
          onGuideChange={handleGuideChange}
        >
          {renderSortTitle('id', '编号 / 环境链')}
        </ResizableTh>
        <ResizableTh
          colKey="name"
          width={colWidths.name}
          flexGrow={!needsHorizontalScroll}
          onColResize={handleColResize}
          onColReset={handleColReset}
          onGuideChange={handleGuideChange}
        >
          {renderSortTitle('name', '窗口名称')}
        </ResizableTh>
        <ResizableTh
          colKey="action"
          width={colWidths.action}
          onColResize={handleColResize}
          onColReset={handleColReset}
          onGuideChange={handleGuideChange}
        >
          操作
        </ResizableTh>
        {compactView && (
          <th
            style={{ width: 276 }}
            className={fixedHeaderClass}
          >
            代理与地区
          </th>
        )}
        {showKernel && (
          <ResizableTh
            colKey="kernel"
            width={colWidths.kernel}
            onColResize={handleColResize}
            onColReset={handleColReset}
            onGuideChange={handleGuideChange}
          >
            内核与指纹
          </ResizableTh>
        )}
        {showNote && (
          <ResizableTh
            colKey="note"
            width={colWidths.note}
            onColResize={handleColResize}
            onColReset={handleColReset}
            onGuideChange={handleGuideChange}
          >
            备注
          </ResizableTh>
        )}
        {showTags && (
          <ResizableTh
            colKey="tags"
            width={colWidths.tags}
            onColResize={handleColResize}
            onColReset={handleColReset}
            onGuideChange={handleGuideChange}
          >
            标签
          </ResizableTh>
        )}
        {showProject && (
          <ResizableTh
            colKey="project"
            width={colWidths.project}
            onColResize={handleColResize}
            onColReset={handleColReset}
            onGuideChange={handleGuideChange}
          >
            项目
          </ResizableTh>
        )}
        {showLastUsed && (
          <ResizableTh
            colKey="lastUsed"
            width={colWidths.lastUsed}
            onColResize={handleColResize}
            onColReset={handleColReset}
            onGuideChange={handleGuideChange}
          >
            {renderSortTitle('lastUsed', '最后打开')}
          </ResizableTh>
        )}
        <th
          style={{ width: colWidths.other }}
          className={fixedHeaderClass}
        >
          其他
        </th>
      </tr>
    </thead>
  );
}
