import * as React from 'react';
import { Checkbox as BaseCheckbox } from '@base-ui/react/checkbox';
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

export const Checkbox: React.FC<CheckboxProps> = ({
  checked = false,
  indeterminate = false,
  disabled = false,
  onCheckedChange,
  className,
  id,
  ...rest
}) => {
  return (
    <BaseCheckbox.Root
      id={id}
      checked={checked}
      indeterminate={indeterminate}
      disabled={disabled}
      onCheckedChange={(val) => onCheckedChange?.(Boolean(val))}
      className={cn(
        'inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-[5px] border border-[var(--luma-checkbox-border)] bg-canvas',
        'transition-[background-color,border-color,transform] duration-150 cursor-pointer',
        'hover:border-accent focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
        'data-[checked]:bg-accent data-[checked]:border-accent data-[checked]:text-accent-fg',
        'data-[indeterminate]:bg-accent data-[indeterminate]:border-accent data-[indeterminate]:text-accent-fg',
        'disabled:opacity-45 disabled:cursor-not-allowed',
        className
      )}
      {...rest}
    >
      <BaseCheckbox.Indicator className="inline-flex items-center justify-center text-current">
        {indeterminate ? (
          <Minus className="h-3 w-3 stroke-[2.6]" />
        ) : (
          <Check className="h-3 w-3 stroke-[2.6]" />
        )}
      </BaseCheckbox.Indicator>
    </BaseCheckbox.Root>
  );
};
