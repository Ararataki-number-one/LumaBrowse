import * as React from 'react';
import { cn } from '../../lib/cn';
import { useAnchor, useLayer } from './tooltip';
import type { PopoverProps } from './overlayTypes';
export type { PopoverProps } from './overlayTypes';

export const Popover: React.FC<PopoverProps> = props => {
  const { trigger, onOpenChange, content, className } = props;
  const [local, set] = React.useState(false);
  const open = props.open ?? local;
  const { element, anchor, ref } = useAnchor(trigger);
  const p = element.props;
  const custom = typeof element.type === 'string' && !['button', 'input', 'a'].includes(element.type);
  function change(next: boolean) {
    if (props.open === undefined) set(next);
    onOpenChange?.(next);
  }
  const { id, portal } = useLayer(open, anchor, { side: 'bottom', align: 'start', ...props }, escape => {
    change(false);
    if (escape) anchor.current?.focus({ preventScroll: true });
  }, true);
  return <>{React.cloneElement(element, {
    ref, type: element.type === 'button' ? p.type ?? 'button' : p.type, 'aria-haspopup': 'dialog', 'aria-expanded': open,
    'aria-controls': open ? id : undefined, 'data-popup-open': open ? '' : undefined,
    'data-pressed': open ? '' : undefined,
    ...(custom ? { role: p.role ?? 'button', tabIndex: p.tabIndex ?? 0 } : {}),
    onKeyDown(e) {
      p.onKeyDown?.(e);
      if (custom && !e.defaultPrevented && (e.key === 'Enter' || e.key === ' ')) {
        e.preventDefault();
        if (!e.repeat) e.currentTarget.click();
      }
    },
    onClick(e) {
      p.onClick?.(e);
      if (!e.defaultPrevented && !p.disabled) change(!open);
    },
  })}{portal(() => <div data-testid={props['data-testid']} className={cn(
    'luma-glass-popover rounded-[12px] border border-strong p-3 text-ink outline-none',
    'transition-[opacity,transform] duration-150 ease-[var(--luma-ease)]',
    'data-[starting-style]:opacity-0 data-[starting-style]:scale-95',
    'data-[ending-style]:opacity-0 data-[ending-style]:scale-95', className
  )}>{content}</div>)}</>;
};
