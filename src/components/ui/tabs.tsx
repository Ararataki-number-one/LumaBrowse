import * as React from 'react';
import { Tabs as BaseTabs } from '@base-ui/react/tabs';
import { cn } from '../../lib/cn';

export interface TabItem {
  value: string;
  label: React.ReactNode;
  badge?: React.ReactNode;
  icon?: React.ReactNode;
  disabled?: boolean;
  'data-testid'?: string;
}

export interface SegmentedTabsProps {
  value: string;
  onValueChange: (value: string) => void;
  items: TabItem[];
  variant?: 'segmented' | 'underline';
  className?: string;
  'aria-label'?: string;
}

export const SegmentedTabs: React.FC<SegmentedTabsProps> = ({
  value,
  onValueChange,
  items,
  variant = 'segmented',
  className,
  'aria-label': ariaLabel,
}) => {
  return (
    <BaseTabs.Root
      value={value}
      onValueChange={(next) => onValueChange(String(next))}
      className={cn('inline-flex', className)}
    >
      <BaseTabs.List
        aria-label={ariaLabel}
        className={cn(
          'relative inline-flex items-center',
          variant === 'segmented'
            ? 'rounded-[9px] bg-subtle p-[3px] border border-hairline gap-0.5'
            : 'border-b border-hairline gap-4'
        )}
      >
        {items.map((item) => (
          <BaseTabs.Tab
            key={item.value}
            value={item.value}
            disabled={item.disabled}
            data-testid={item['data-testid']}
            className={cn(
              'relative z-[1] inline-flex items-center gap-1.5 whitespace-nowrap select-none cursor-pointer transition-colors duration-150 outline-none',
              'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
              variant === 'segmented'
                ? 'h-[26px] rounded-[6px] px-2.5 text-[12px] font-medium text-ink-secondary hover:text-ink data-[active]:text-ink'
                : 'pb-2 text-[13px] font-medium text-ink-secondary hover:text-ink data-[active]:text-accent'
            )}
          >
            {item.icon && <span className="inline-flex shrink-0 items-center">{item.icon}</span>}
            <span>{item.label}</span>
            {item.badge !== undefined && item.badge !== null && (
              <span className="tabular-nums text-[11px] font-medium text-ink-muted">
                {item.badge}
              </span>
            )}
          </BaseTabs.Tab>
        ))}
        <BaseTabs.Indicator
          className={cn(
            'pointer-events-none absolute transition-[transform,width,left] duration-200 ease-[var(--luma-ease)]',
            variant === 'segmented'
              ? 'top-[3px] bottom-[3px] left-[var(--active-tab-left)] w-[var(--active-tab-width)] rounded-[6px] bg-canvas shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
              : 'bottom-0 left-[var(--active-tab-left)] w-[var(--active-tab-width)] h-[2px] rounded-full bg-accent'
          )}
        />
      </BaseTabs.List>
    </BaseTabs.Root>
  );
};
