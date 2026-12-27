import * as React from 'react';
import { Popover as BasePopover } from '@base-ui/react/popover';

const Popup = React.lazy(() => import('./popover-popup'));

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
        <React.Suspense fallback={null}>
          <Popup
            data-testid={testId}
            side={side}
            align={align}
            sideOffset={sideOffset}
            className={className}
            content={content}
          />
        </React.Suspense>
      </BasePopover.Portal>
    </BasePopover.Root>
  );
};
