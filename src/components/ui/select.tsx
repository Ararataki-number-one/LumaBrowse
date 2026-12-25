import * as React from 'react';
import { Select as BaseSelect } from '@base-ui/react/select';
import { Check, ChevronDown, X } from 'lucide-react';
import { cn } from '../../lib/cn';

export interface SelectOption {
  value: string;
  label: React.ReactNode;
  textLabel?: string;
  disabled?: boolean;
}

export interface SelectProps {
  value?: string | null;
  onValueChange: (value: string | null) => void;
  options: SelectOption[];
  placeholder?: string;
  size?: 'sm' | 'md';
  allowClear?: boolean;
  disabled?: boolean;
  className?: string;
  popupClassName?: string;
  'aria-label'?: string;
  'data-testid'?: string;
}

export const Select: React.FC<SelectProps> = ({
  value,
  onValueChange,
  options,
  placeholder = '请选择',
  size = 'md',
  allowClear = false,
  disabled = false,
  className,
  popupClassName,
  'aria-label': ariaLabel,
  'data-testid': testId,
}) => {
  const currentOption = options.find((o) => o.value === value);
  const showClear = allowClear && value !== null && value !== undefined && value !== '';

  return (
    <div className={cn('relative inline-flex items-center', className)}>
      <BaseSelect.Root
        value={value ?? null}
        onValueChange={(next) => onValueChange(next === null ? null : String(next))}
        disabled={disabled}
      >
        <BaseSelect.Trigger
          aria-label={ariaLabel || placeholder}
          data-testid={testId}
          className={cn(
            'inline-flex w-full items-center justify-between gap-1.5 bg-subtle border border-hairline text-ink',
            'transition-[background-color,border-color] duration-150 cursor-pointer select-none',
            'hover:border-strong hover:bg-hover/60',
            'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
            'disabled:opacity-45 disabled:cursor-not-allowed',
            size === 'sm'
              ? 'h-7 rounded-[7px] px-2.5 text-[12px]'
              : 'h-8 rounded-[8px] px-2.5 text-[12.5px]',
            showClear && 'pr-7'
          )}
        >
          <span
            className={cn(
              'truncate text-left',
              !currentOption && 'text-ink-muted'
            )}
          >
            {currentOption ? currentOption.label : placeholder}
          </span>
          {!showClear && (
            <BaseSelect.Icon className="inline-flex shrink-0 items-center text-ink-muted">
              <ChevronDown className="h-3.5 w-3.5" />
            </BaseSelect.Icon>
          )}
        </BaseSelect.Trigger>
        <BaseSelect.Portal>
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
        </BaseSelect.Portal>
      </BaseSelect.Root>
      {showClear && (
        <button
          type="button"
          aria-label={`清空${ariaLabel || placeholder}`}
          onClick={(e) => {
            e.stopPropagation();
            onValueChange(null);
          }}
          className="absolute right-1.5 inline-flex h-4 w-4 items-center justify-center rounded-full text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
        >
          <X className="h-3 w-3" />
        </button>
      )}
    </div>
  );
};
