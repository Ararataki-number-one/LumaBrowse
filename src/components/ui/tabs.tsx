import * as React from 'react';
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
  value, onValueChange, items, variant = 'segmented', className, 'aria-label': label
}) => {
  const list = React.useRef<HTMLDivElement>(null);
  const bar = React.useRef<HTMLSpanElement>(null);
  const id = React.useId();
  const selected = items.findIndex(t => t.value === value);
  const start = selected >= 0 && !items[selected].disabled ? selected : items.findIndex(t => !t.disabled);
  const segmented = variant === 'segmented';
  React.useLayoutEffect(() => {
    const root = list.current!;
    const node = bar.current!;
    const tabs = root.querySelectorAll<HTMLElement>(':scope > [role=tab]');
    const active = tabs[selected];
    if (!active) return;
    function measure() {
      const rect = active.getBoundingClientRect();
      const left = rect.left - root.getBoundingClientRect().left - root.clientLeft + root.scrollLeft;
      node.style.setProperty('--active-tab-left', left + 'px');
      node.style.setProperty('--active-tab-width', rect.width + 'px');
    }
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(root);
    tabs.forEach(t => observer.observe(t));
    return () => observer.disconnect();
  }, [selected, items, variant, className]);

  function move(e: React.KeyboardEvent<HTMLDivElement>) {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key) || e.defaultPrevented) return;
    const tabs = Array.from(e.currentTarget.querySelectorAll<HTMLButtonElement>(':scope > button:enabled'));
    const i = tabs.indexOf(document.activeElement as HTMLButtonElement);
    if (i < 0) return;
    e.preventDefault();
    const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
    const step = (e.key === 'ArrowRight') !== rtl ? 1 : -1;
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? tabs.length - 1 : (i + step + tabs.length) % tabs.length;
    tabs[next].focus();
  }

  return <div data-orientation="horizontal" className={cn('inline-flex', className)}>
    <div ref={list} role="tablist" aria-label={label} aria-orientation="horizontal"
      data-orientation="horizontal" onKeyDown={move} className={cn(
        'relative inline-flex items-center',
        segmented ? 'rounded-[9px] bg-subtle p-[3px] border border-hairline gap-0.5' : 'border-b border-hairline gap-4'
      )}>
      {items.map((item, i) => <button key={item.value} id={id + '-' + i} type="button" role="tab"
        aria-selected={i === selected} disabled={item.disabled} tabIndex={i === start ? 0 : -1}
        data-active={i === selected ? '' : undefined} data-orientation="horizontal"
        data-disabled={item.disabled ? '' : undefined} data-testid={item['data-testid']}
        onClick={() => { if (i !== selected) onValueChange(item.value); }}
        className={cn(
          'relative z-[1] inline-flex items-center gap-1.5 whitespace-nowrap select-none cursor-pointer transition-colors duration-150 outline-none',
          'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
          segmented
            ? 'h-[26px] rounded-[6px] px-2.5 text-[12px] font-medium text-ink-secondary hover:text-ink data-[active]:text-ink'
            : 'pb-2 text-[13px] font-medium text-ink-secondary hover:text-ink data-[active]:text-accent'
        )}>
        {item.icon && <span className="inline-flex shrink-0 items-center">{item.icon}</span>}
        <span>{item.label}</span>
        {item.badge != null && <span className="tabular-nums text-[11px] font-medium text-ink-muted">{item.badge}</span>}
      </button>)}
      <span ref={bar} hidden={selected < 0} aria-hidden className={cn(
        'pointer-events-none absolute transition-[transform,width,left] duration-200 ease-[var(--luma-ease)]',
        segmented
          ? 'top-[3px] bottom-[3px] left-[var(--active-tab-left)] w-[var(--active-tab-width)] rounded-[6px] bg-canvas shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
          : 'bottom-0 left-[var(--active-tab-left)] w-[var(--active-tab-width)] h-[2px] rounded-full bg-accent'
      )} />
    </div>
  </div>;
};
