import * as React from 'react';
import { Popover as BasePopover } from '@base-ui/react/popover';
import { cn } from '../../lib/cn';

export interface PopoverProps {
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  trigger: React.ReactElement;
  content: React.ReactNode;
  side?: 'top' | 'bottom' | 'left' | 'right';
  align?: 'start' | 'center' | 'end';
  sideOffset?: number;
  className?: string;
  'data-testid'?: string;
}

export const Popover: React.FC<PopoverProps> = ({
  open,
  onOpenChange,
  trigger,
  content,
  side = 'bottom',
  align = 'start',
  sideOffset = 6,
  className,
  'data-testid': testId,
}) => {
  return (
    <BasePopover.Root open={open} onOpenChange={onOpenChange}>
      <BasePopover.Trigger render={trigger} />
      <BasePopover.Portal>
        <BasePopover.Positioner
          side={side}
          align={align}
          sideOffset={sideOffset}
          className="z-[1350]"
        >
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
      </BasePopover.Portal>
    </BasePopover.Root>
  );
};
