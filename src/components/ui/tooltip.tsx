import * as React from 'react';
import { Tooltip as BaseTooltip } from '@base-ui/react/tooltip';
import { cn } from '../../lib/cn';

export const TooltipProvider: React.FC<{ children: React.ReactNode; delay?: number }> = ({
  children,
  delay = 280,
}) => <BaseTooltip.Provider delay={delay}>{children}</BaseTooltip.Provider>;

export interface TooltipProps {
  content?: React.ReactNode;
  side?: 'top' | 'bottom' | 'left' | 'right';
  align?: 'start' | 'center' | 'end';
  sideOffset?: number;
  disabled?: boolean;
  children: React.ReactElement;
  className?: string;
}

export const Tooltip: React.FC<TooltipProps> = ({
  content,
  side = 'top',
  align = 'center',
  sideOffset = 6,
  disabled,
  children,
  className,
}) => {
  if (!content || disabled) return children;
  return (
    <BaseTooltip.Root>
      <BaseTooltip.Trigger render={children} />
      <BaseTooltip.Portal>
        <BaseTooltip.Positioner side={side} align={align} sideOffset={sideOffset} className="z-[1600]">
          <BaseTooltip.Popup
            className={cn(
              'rounded-[7px] bg-cta px-2 py-1 text-[11.5px] font-medium text-cta-fg shadow-md max-w-[280px]',
              'transition-[opacity,transform] duration-120 ease-[var(--luma-ease)]',
              'data-[starting-style]:opacity-0 data-[starting-style]:scale-95',
              'data-[ending-style]:opacity-0 data-[ending-style]:scale-95',
              className
            )}
          >
            {content}
          </BaseTooltip.Popup>
        </BaseTooltip.Positioner>
      </BaseTooltip.Portal>
    </BaseTooltip.Root>
  );
};
