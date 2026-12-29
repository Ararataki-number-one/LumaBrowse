import { Tooltip as BaseTooltip } from '@base-ui/react/tooltip';
import { cn } from '../../lib/cn';

import type { TooltipProps } from './overlayTypes';

export default function Popup({
  side,
  align,
  sideOffset,
  className,
  content,
}: Pick<TooltipProps, 'side' | 'align' | 'sideOffset' | 'className' | 'content'>) {
  return (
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
  );
}
