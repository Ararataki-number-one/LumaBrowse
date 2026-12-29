import React from 'react';
import { cn } from '../../../lib/cn';
import { useWorkbenchCanvasStore } from '../../../store/useWorkbenchCanvasStore';
import type { CanvasWidgetItem } from '../../../types/workbenchCanvas';

export const StickyNoteWidget: React.FC<{ widget: CanvasWidgetItem }> = ({ widget }) => {
  const updateWidget = useWorkbenchCanvasStore((s) => s.updateWidget);

  return (
    <textarea
      data-testid={`sticky-note-body-${widget.id}`}
      value={widget.noteContent ?? ''}
      onChange={(e) => updateWidget(widget.id, { noteContent: e.target.value })}
      placeholder="在此自由写下便签、待办清单、灵感或提取码..."
      className={cn(
        'flex-1 min-h-[96px] w-full resize-none rounded-[8px] border border-hairline/70 bg-canvas/65 px-2.5 py-2',
        'text-[12px] leading-relaxed text-ink placeholder:text-ink-muted outline-none',
        'focus:border-accent/50 focus:bg-canvas transition-colors'
      )}
    />
  );
};
