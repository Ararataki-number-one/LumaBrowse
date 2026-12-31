import type { FC } from 'react';
import { Check, Minus } from 'lucide-react';
import { cn } from '../../lib/cn';

export interface CheckboxProps {
  checked?: boolean;
  indeterminate?: boolean;
  disabled?: boolean;
  onCheckedChange?: (checked: boolean) => void;
  className?: string;
  'aria-label'?: string;
  'data-testid'?: string;
  id?: string;
}

export const Checkbox: FC<CheckboxProps> = ({
  checked = false, indeterminate, disabled, onCheckedChange, className, ...rest
}) => {
  const Icon = indeterminate ? Minus : Check;
  const state = {
    'data-checked': checked && !indeterminate ? '' : undefined,
    'data-unchecked': !checked && !indeterminate ? '' : undefined,
    'data-indeterminate': indeterminate ? '' : undefined,
    'data-disabled': disabled ? '' : undefined,
  };
  return <button {...rest} {...state} role="checkbox" type="button" disabled={disabled}
    aria-checked={indeterminate ? 'mixed' : checked} onClick={() => onCheckedChange?.(!checked)}
    className={cn(
      'inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-[5px] border border-[var(--luma-checkbox-border)] bg-canvas',
      'transition-[background-color,border-color,transform] duration-150 cursor-pointer',
      'hover:border-accent focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
      'data-[checked]:bg-accent data-[checked]:border-accent data-[checked]:text-accent-fg',
      'data-[indeterminate]:bg-accent data-[indeterminate]:border-accent data-[indeterminate]:text-accent-fg',
      'disabled:opacity-45 disabled:cursor-not-allowed', className
    )}>
    {(checked || indeterminate) && <span {...state} className="inline-flex items-center justify-center text-current">
      <Icon aria-hidden className="h-3 w-3 stroke-[2.6]" />
    </span>}
  </button>;
};
