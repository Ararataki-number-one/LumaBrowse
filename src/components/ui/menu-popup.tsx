import { Menu as BaseMenu } from '@base-ui/react/menu';
import { cn } from '../../lib/cn';

import type { DropdownMenuProps } from './overlayTypes';

export default function Popup({
  align,
  side,
  sideOffset,
  className,
  items,
}: Pick<DropdownMenuProps, 'align' | 'side' | 'sideOffset' | 'className' | 'items'>) {
  return (
    <BaseMenu.Positioner align={align} side={side} sideOffset={sideOffset} className="z-[1400]">
      <BaseMenu.Popup
        className={cn(
          'luma-glass-popover min-w-[172px] max-h-[calc(100vh-24px)] overflow-y-auto rounded-[11px] border border-strong p-1 text-ink outline-none',
          'transition-[opacity,transform] duration-140 ease-[var(--luma-ease)]',
          'data-[starting-style]:opacity-0 data-[starting-style]:scale-95',
          'data-[ending-style]:opacity-0 data-[ending-style]:scale-95',
          className
        )}
      >
        {items.map((item) => {
          if (item.type === 'divider') {
            return <BaseMenu.Separator key={item.key} className="my-1 h-px bg-hairline mx-1" />;
          }
          if (item.type === 'label') {
            return (
              <div
                key={item.key}
                className="px-2.5 py-1 text-[10.5px] font-semibold uppercase tracking-wider text-ink-muted"
              >
                {item.label}
              </div>
            );
          }
          return (
            <BaseMenu.Item
              key={item.key}
              disabled={item.disabled}
              data-testid={item['data-testid']}
              onClick={() => item.onClick?.()}
              className={cn(
                'flex w-full items-center gap-2 rounded-[7px] px-2.5 py-1.5 text-[12.5px] font-normal select-none outline-none cursor-pointer transition-colors',
                item.danger
                  ? 'text-danger data-[highlighted]:bg-danger-soft'
                  : 'text-ink data-[highlighted]:bg-hover',
                'data-[disabled]:opacity-40 data-[disabled]:pointer-events-none'
              )}
            >
              {item.icon && (
                <span className="inline-flex shrink-0 items-center text-current opacity-80">
                  {item.icon}
                </span>
              )}
              <span className="flex-1 truncate">{item.label}</span>
              {item.shortcut && (
                <span className="ml-2 text-[11px] text-ink-muted font-mono">{item.shortcut}</span>
              )}
            </BaseMenu.Item>
          );
        })}
      </BaseMenu.Popup>
    </BaseMenu.Positioner>
  );
}
