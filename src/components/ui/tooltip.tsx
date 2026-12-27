import * as React from 'react';
import { Tooltip as BaseTooltip } from '@base-ui/react/tooltip';

const Popup = React.lazy(() => import('./tooltip-popup'));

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
        <React.Suspense fallback={null}>
          <Popup
            side={side}
            align={align}
            sideOffset={sideOffset}
            className={className}
            content={content}
          />
        </React.Suspense>
      </BaseTooltip.Portal>
    </BaseTooltip.Root>
  );
};
