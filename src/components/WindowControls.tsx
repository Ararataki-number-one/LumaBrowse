import React, { useState } from 'react';
import type { SelectProps, DropdownMenuProps } from './ui';
import { ChevronDown, X } from 'lucide-react';
import { cn } from '../lib/cn';

// The Windows toolbar needs only the closed trigger at startup. Keep that
// trigger mounted until all popup dependencies are ready, then hand off
// keyboard navigation and focus restoration to the standard Base UI control.
function useActivation<T>(loader: () => Promise<React.ComponentType<T>>) {
  const [Control, setControl] = useState<React.ComponentType<T>>();
  const activate = (button: HTMLElement) => {
    void loader()
      .then((C) => {
        if (
          button.isConnected &&
          (document.activeElement === button || document.activeElement === document.body)
        )
          setControl(() => C);
      })
      .catch(() => {
        /* retry on the next intent */
      });
  };
  return {
    Control,
    events: {
      onClick: (event: React.MouseEvent<HTMLElement>) => activate(event.currentTarget),
      onKeyDown: (event: React.KeyboardEvent<HTMLElement>) => {
        if (['ArrowUp', 'ArrowDown', 'Enter', ' '].includes(event.key)) {
          event.preventDefault();
          activate(event.currentTarget);
        }
      },
    },
  };
}
export function DropdownMenu(props: DropdownMenuProps) {
  const { Control, events } = useActivation<DropdownMenuProps>(() =>
    import('./ui/menu').then((m) => m.DropdownMenu)
  );
  if (Control) return <Control {...props} defaultOpen />;
  return React.cloneElement(
    props.trigger as React.ReactElement<React.ButtonHTMLAttributes<HTMLButtonElement>>,
    {
      ...events,
      'aria-haspopup': 'menu',
      'aria-expanded': false,
    }
  );
}
export const Select: React.FC<SelectProps> = (props) => {
  const { Control, events } = useActivation<SelectProps>(() =>
    import('./ui/select').then((m) => m.Select)
  );
  if (Control) return <Control {...props} defaultOpen />;
  const {
    value,
    onValueChange,
    options,
    placeholder = '请选择',
    size = 'md',
    allowClear = false,
    disabled = false,
    className,
    'aria-label': ariaLabel,
    'data-testid': testId,
  } = props;
  const currentOption = options.find((o) => o.value === value);
  const showClear = allowClear && value !== null && value !== undefined && value !== '';

  return (
    <div className={cn('relative inline-flex items-center', className)}>
      <button
        {...events}
        type="button"
        role="combobox"
        aria-expanded={false}
        aria-haspopup="listbox"
        disabled={disabled}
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
        <span className={cn('truncate text-left', !currentOption && 'text-ink-muted')}>
          {currentOption ? currentOption.label : placeholder}
        </span>
        {!showClear && (
          <span className="inline-flex shrink-0 items-center text-ink-muted">
            <ChevronDown className="h-3.5 w-3.5" />
          </span>
        )}
      </button>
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
