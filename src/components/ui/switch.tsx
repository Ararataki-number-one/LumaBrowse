import type { FC } from 'react';
import { cn } from '../../lib/cn';

export interface SwitchProps {
  checked?: boolean;
  disabled?: boolean;
  size?: 'sm' | 'md';
  onCheckedChange?: (checked: boolean) => void;
  className?: string;
  'aria-label'?: string;
  'data-testid'?: string;
  id?: string;
}

export const Switch: FC<SwitchProps> = ({
  checked = false, disabled, size, onCheckedChange, className, ...rest
}) => {
  const sm = size === 'sm';
  const state = {
    'data-checked': checked ? '' : undefined,
    'data-unchecked': checked ? undefined : '',
    'data-disabled': disabled ? '' : undefined,
  };
  return <button {...rest} {...state} role="switch" type="button" disabled={disabled}
    aria-checked={checked} onClick={() => onCheckedChange?.(!checked)}
    className={cn(
      'relative inline-flex shrink-0 items-center rounded-full border border-transparent bg-strong/60 p-[2px]',
      'transition-colors duration-150 ease-[var(--luma-ease)] cursor-pointer',
      'data-[checked]:bg-accent',
      'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
      'disabled:opacity-45 disabled:cursor-not-allowed',
      sm ? 'h-4 w-7' : 'h-5 w-9', className
    )}>
    <span {...state} className={cn(
      'block rounded-full bg-white shadow-xs transition-transform duration-150 ease-[var(--luma-ease)]',
      sm ? 'h-3 w-3 translate-x-0 data-[checked]:translate-x-3'
        : 'h-4 w-4 translate-x-0 data-[checked]:translate-x-4'
    )} />
  </button>;
};
