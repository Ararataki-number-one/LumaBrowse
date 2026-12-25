import * as React from 'react';
import { X } from 'lucide-react';
import { cn } from '../../lib/cn';

export interface InputProps extends Omit<React.InputHTMLAttributes<HTMLInputElement>, 'size'> {
  size?: 'sm' | 'md' | 'lg';
  leading?: React.ReactNode;
  trailing?: React.ReactNode;
  clearable?: boolean;
  onClear?: () => void;
  containerClassName?: string;
}

const sizeClasses: Record<'sm' | 'md' | 'lg', string> = {
  sm: 'h-7 text-[12px] px-2.5 rounded-[7px]',
  md: 'h-8 text-[12.5px] px-2.5 rounded-[8px]',
  lg: 'h-9 text-[13px] px-3 rounded-[9px]',
};

export const Input = React.forwardRef<HTMLInputElement, InputProps>(
  (
    {
      className,
      containerClassName,
      size = 'md',
      leading,
      trailing,
      clearable,
      onClear,
      value,
      onChange,
      ...props
    },
    ref
  ) => {
    const showClear = clearable && typeof value === 'string' && value.length > 0;

    if (!leading && !trailing && !clearable) {
      return (
        <input
          ref={ref}
          value={value}
          onChange={onChange}
          className={cn(
            'w-full bg-subtle text-ink placeholder:text-ink-muted border border-hairline',
            'transition-[background-color,border-color,box-shadow] duration-150',
            'hover:border-strong focus:bg-canvas focus:border-accent focus:outline-none focus:ring-2 focus:ring-accent/20',
            'disabled:opacity-50 disabled:cursor-not-allowed',
            sizeClasses[size],
            className
          )}
          {...props}
        />
      );
    }

    return (
      <div
        className={cn(
          'relative inline-flex items-center gap-1.5 bg-subtle border border-hairline',
          'transition-[background-color,border-color,box-shadow] duration-150',
          'hover:border-strong focus-within:bg-canvas focus-within:border-accent focus-within:ring-2 focus-within:ring-accent/20',
          sizeClasses[size],
          containerClassName
        )}
      >
        {leading && (
          <span className="inline-flex items-center text-ink-muted shrink-0">{leading}</span>
        )}
        <input
          ref={ref}
          value={value}
          onChange={onChange}
          className={cn(
            'w-full min-w-0 bg-transparent text-ink placeholder:text-ink-muted border-0 outline-none focus:outline-none text-inherit',
            className
          )}
          {...props}
        />
        {showClear && (
          <button
            type="button"
            tabIndex={-1}
            aria-label="清空输入"
            onClick={() => {
              onClear?.();
              if (!onClear && onChange) {
                const synthetic = {
                  target: { value: '' },
                  currentTarget: { value: '' },
                } as React.ChangeEvent<HTMLInputElement>;
                onChange(synthetic);
              }
            }}
            className="inline-flex h-4 w-4 items-center justify-center rounded-full text-ink-muted hover:bg-hover hover:text-ink shrink-0 cursor-pointer"
          >
            <X className="h-3 w-3" />
          </button>
        )}
        {trailing && (
          <span className="inline-flex items-center text-ink-muted shrink-0">{trailing}</span>
        )}
      </div>
    );
  }
);

Input.displayName = 'Input';
