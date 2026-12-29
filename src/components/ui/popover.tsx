import * as React from 'react';
import { Popover as BasePopover } from '@base-ui/react/popover';
import type { PopoverProps } from './overlayTypes';

export type { PopoverProps } from './overlayTypes';

const Popup = React.lazy(() => import('./popover-popup'));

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
