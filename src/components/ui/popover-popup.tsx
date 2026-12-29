import { Popover as BasePopover } from '@base-ui/react/popover';
import { cn } from '../../lib/cn';

import type { PopoverProps } from './overlayTypes';

export default function Popup({
  'data-testid': testId,
  side,
  align,
  sideOffset,
  className,
  content,
}: Pick<PopoverProps, 'side' | 'align' | 'sideOffset' | 'className' | 'content' | 'data-testid'>) {
  return (
    <BasePopover.Positioner side={side} align={align} sideOffset={sideOffset} className="z-[1350]">
      <BasePopover.Popup
        data-testid={testId}
        className={cn(
          'luma-glass-popover rounded-[12px] border border-strong p-3 text-ink outline-none',
          'transition-[opacity,transform] duration-150 ease-[var(--luma-ease)]',
          'data-[starting-style]:opacity-0 data-[starting-style]:scale-95',
          'data-[ending-style]:opacity-0 data-[ending-style]:scale-95',
          className
        )}
      >
        {content}
      </BasePopover.Popup>
    </BasePopover.Positioner>
  );
}
