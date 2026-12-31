import * as React from 'react';
import { createPortal } from 'react-dom';
import { cn } from '../../lib/cn';
import type { TooltipProps } from './overlayTypes';
export type { TooltipProps } from './overlayTypes';

const Delay = React.createContext(280);
export const TooltipProvider: React.FC<{ children: React.ReactNode; delay?: number }> =
  ({ children, delay = 280 }) => <Delay.Provider value={delay}>{children}</Delay.Provider>;

type Props = React.ComponentPropsWithRef<'button'> & { 'data-popup-open'?: string; 'data-pressed'?: string };
export function useAnchor(child: React.ReactElement) {
  const element = child as React.ReactElement<Props>;
  const anchor = React.useRef<HTMLElement | null>(null);
  const original = element.props.ref;
  const ref = React.useCallback((node: HTMLButtonElement | null) => {
    anchor.current = node;
    if (typeof original === 'function') return original(node);
    if (original) original.current = node;
  }, [original]);
  return { element, anchor, ref };
}

export function useLayer(open: boolean, anchor: React.RefObject<HTMLElement | null>,
  { side = 'top', align = 'center', sideOffset = 6 }: TooltipProps | import('./overlayTypes').PopoverProps,
  dismiss: (escape: boolean) => void, dialog = false) {
  const id = React.useId();
  const box = React.useRef<HTMLDivElement>(null);
  const close = React.useRef(dismiss);
  const [mounted, mount] = React.useState(false);
  const [ready, setReady] = React.useState(false);
  React.useLayoutEffect(() => { close.current = dismiss; });
  React.useLayoutEffect(() => {
    if (!open) {
      if (!mounted) return;
      const timer = setTimeout(() => { mount(false); setReady(false); }, dialog ? 150 : 120);
      return () => clearTimeout(timer);
    }
    if (!mounted) { mount(true); return; }
    const node = box.current!;
    const target = anchor.current;
    if (!target) return;
    let live = true, serial = 0, first = true;
    let stop: (() => void) | undefined;
    function escape(e: KeyboardEvent) {
      if (e.key === 'Escape' && !e.defaultPrevented) {
        e.preventDefault();
        close.current(true);
      }
    }
    let closing = false;
    function outside(e: Event) {
      if (!closing && !node.contains(e.target as Node) && !target?.contains(e.target as Node)) {
        closing = true;
        close.current(false);
        queueMicrotask(() => { closing = false; });
      }
    }
    document.addEventListener('keydown', escape);
    if (dialog) document.addEventListener('pointerdown', outside, true);
    if (dialog) document.addEventListener('focusin', outside);
    import('@floating-ui/dom').then(({ autoUpdate, computePosition, offset, flip, shift }) => {
      if (!live) return;
      stop = autoUpdate(target, node, async () => {
        const n = ++serial;
        const pos = await computePosition(target, node, {
          strategy: 'fixed', placement: align === 'center' ? side : `${side}-${align}`,
          middleware: [offset(sideOffset), flip(), shift({ padding: 4 })],
        });
        if (!live || n !== serial) return;
        node.style.left = pos.x + 'px';
        node.style.top = pos.y + 'px';
        node.dataset.side = pos.placement.split('-')[0];
        node.style.visibility = 'visible';
        if (first) {
          first = false;
          setReady(true);
          if (dialog) (node.querySelector<HTMLElement>('input:enabled,button:enabled,select:enabled,textarea:enabled,a[href],[tabindex="0"]') ?? node).focus({ preventScroll: true });
        }
      });
    });
    return () => {
      live = false;
      stop?.();
      document.removeEventListener('keydown', escape);
      document.removeEventListener('pointerdown', outside, true);
      document.removeEventListener('focusin', outside);
    };
  }, [open, mounted, dialog, anchor, side, align, sideOffset]);
  function portal(body: () => React.ReactElement) {
    return (mounted || open) && createPortal(
      <div ref={box} tabIndex={dialog ? -1 : undefined} className={dialog ? 'z-[1350]' : 'z-[1600]'}
        style={{ position: 'fixed', visibility: 'hidden', width: 'max-content', outline: 'none', pointerEvents: open ? undefined : 'none' }}>
        {React.cloneElement(body() as React.ReactElement<Record<string, unknown>>, {
          id, role: dialog ? 'dialog' : 'tooltip', 'data-starting-style': ready ? undefined : '',
          'data-ending-style': open ? undefined : '', 'data-open': open ? '' : undefined,
        })}
      </div>, document.body);
  }
  return { id, portal };
}

export const Tooltip: React.FC<TooltipProps> = props => {
  const { children, disabled, content, className } = props;
  const { element, anchor, ref } = useAnchor(children);
  const delay = React.useContext(Delay);
  const [visible, show] = React.useState(false);
  const timer = React.useRef<number | undefined>(undefined);
  const enabled = !!content && !disabled;
  const open = visible && enabled;
  function change(next: boolean, ms = 0) {
    window.clearTimeout(timer.current);
    if (ms > 0) timer.current = window.setTimeout(() => show(next), ms);
    else show(next);
  }
  React.useEffect(() => {
    if (!enabled) show(false);
    return () => window.clearTimeout(timer.current);
  }, [enabled]);
  const { id, portal } = useLayer(open, anchor, props, () => change(false));
  if (!enabled) return children;
  const p = element.props;
  return <>{React.cloneElement(element, {
    ref, 'data-popup-open': open ? '' : undefined,
    'aria-describedby': open ? [p['aria-describedby'], id].filter(Boolean).join(' ') : p['aria-describedby'],
    onPointerEnter(e) { p.onPointerEnter?.(e); if (e.pointerType !== 'touch') change(true, delay); },
    onPointerLeave(e) { p.onPointerLeave?.(e); change(false, open ? 100 : 0); },
    onFocus(e) { p.onFocus?.(e); if (e.currentTarget.matches(':focus-visible')) change(true); },
    onBlur(e) { p.onBlur?.(e); change(false); },
    onClick(e) { change(false); p.onClick?.(e); },
  })}{portal(() => <div onPointerEnter={() => change(true)} onPointerLeave={() => change(false)}
    className={cn(
      'rounded-[7px] bg-cta px-2 py-1 text-[11.5px] font-medium text-cta-fg shadow-md max-w-[280px]',
      'transition-[opacity,transform] duration-120 ease-[var(--luma-ease)]',
      'data-[starting-style]:opacity-0 data-[starting-style]:scale-95',
      'data-[ending-style]:opacity-0 data-[ending-style]:scale-95', className
    )}>{content}</div>)}</>;
};
