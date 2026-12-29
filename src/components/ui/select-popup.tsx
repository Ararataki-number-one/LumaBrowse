import { Select as BaseSelect } from '@base-ui/react/select';
import { Check } from 'lucide-react';
import { cn } from '../../lib/cn';

import type { SelectProps } from './overlayTypes';

export default function Popup({
  popupClassName,
  options,
}: Pick<SelectProps, 'popupClassName' | 'options'>) {
  return (
    <BaseSelect.Positioner sideOffset={5} alignItemWithTrigger={false} className="z-[1450]">
      <BaseSelect.Popup
        className={cn(
          'luma-glass-popover min-w-[var(--anchor-width)] max-h-[280px] overflow-y-auto rounded-[10px] border border-strong p-1 text-ink outline-none',
          'transition-[opacity,transform] duration-140 ease-[var(--luma-ease)]',
          'data-[starting-style]:opacity-0 data-[starting-style]:scale-95',
          'data-[ending-style]:opacity-0 data-[ending-style]:scale-95',
          popupClassName
        )}
      >
        <BaseSelect.List>
          {options.map((opt) => (
            <BaseSelect.Item
              key={opt.value}
              value={opt.value}
              disabled={opt.disabled}
              className={cn(
                'flex items-center justify-between gap-2 rounded-[7px] px-2.5 py-1.5 text-[12.5px] select-none outline-none cursor-pointer transition-colors',
                'text-ink data-[highlighted]:bg-hover data-[selected]:bg-accent-soft data-[selected]:text-accent data-[selected]:font-medium',
                'data-[disabled]:opacity-40 data-[disabled]:pointer-events-none'
              )}
            >
              <BaseSelect.ItemText className="truncate">{opt.label}</BaseSelect.ItemText>
              <BaseSelect.ItemIndicator className="inline-flex shrink-0 items-center text-accent">
                <Check className="h-3.5 w-3.5" />
              </BaseSelect.ItemIndicator>
            </BaseSelect.Item>
          ))}
        </BaseSelect.List>
      </BaseSelect.Popup>
    </BaseSelect.Positioner>
  );
}
