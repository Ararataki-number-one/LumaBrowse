import * as React from 'react';
import { createPortal } from 'react-dom';
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from 'lucide-react';
import { cn } from '../../lib/cn';
import type { Notice } from './overlayTypes';

type Remove = (id: string) => void;
function Card({ item, remove, paused }: { item: Notice; remove: Remove; paused: boolean }) {
  const { id, title, description, type, timeout } = item;
  const left = React.useRef(timeout);
  const [phase, set] = React.useState('start');
  const x = React.useRef<number | null>(null);
  React.useEffect(() => {
    if (phase === 'start') {
      const frame = requestAnimationFrame(() => set('open'));
      return () => cancelAnimationFrame(frame);
    }
    if (phase === 'end') {
      const timer = setTimeout(() => remove(id), 180);
      return () => clearTimeout(timer);
    }
    if (paused || !timeout) return;
    const start = performance.now();
    const timer = setTimeout(() => set('end'), Math.max(0, left.current));
    return () => {
      clearTimeout(timer);
      left.current -= performance.now() - start;
    };
  }, [phase, paused, timeout, id, remove]);
  return <div role="dialog" aria-modal="false" tabIndex={-1} data-type={type}
    aria-labelledby={title ? id : undefined} aria-describedby={description ? id + '-desc' : undefined}
    data-starting-style={phase === 'start' ? '' : undefined}
    data-ending-style={phase === 'end' ? '' : undefined}
    onKeyDown={e => { if (e.key === 'Escape') { e.stopPropagation(); set('end'); } }}
    onPointerDown={e => {
      if (e.button || (e.target as Element).closest('button')) return;
      x.current = e.clientX;
      e.currentTarget.setPointerCapture(e.pointerId);
    }}
    onPointerCancel={() => { x.current = null; }}
    onPointerUp={e => {
      if (x.current !== null && Math.abs(e.clientX - x.current) > 50) set('end');
      x.current = null;
    }}
    className={cn(
      'luma-glass-popover pointer-events-auto flex items-center gap-2.5 rounded-[10px] border border-strong px-3.5 py-2 text-[12.5px] font-medium text-ink',
      'transition-[opacity,transform] duration-180 ease-[var(--luma-ease)]',
      'data-[starting-style]:opacity-0 data-[starting-style]:-translate-y-2 data-[starting-style]:scale-95',
      'data-[ending-style]:opacity-0 data-[ending-style]:-translate-y-1 data-[ending-style]:scale-95'
    )}>
    {type === 'success' ? <CheckCircle2 className="h-4 w-4 text-success shrink-0" />
      : type === 'warning' ? <AlertTriangle className="h-4 w-4 text-warning shrink-0" />
      : type === 'error' ? <XCircle className="h-4 w-4 text-danger shrink-0" />
      : <Info className="h-4 w-4 text-accent shrink-0" />}
    <div className="min-w-0">
      {title && <div id={id} className="leading-snug">{title}</div>}
      {description && <div id={id + '-desc'} className="text-[11.5px] font-normal text-ink-secondary mt-0.5">{description}</div>}
    </div>
    <button type="button" aria-label="关闭通知" onClick={() => set('end')}
      className="ml-1 inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-ink-muted hover:bg-hover hover:text-ink cursor-pointer">
      <X className="h-3 w-3" />
    </button>
  </div>;
}

export default function ToastList({ items, remove }: { items: Notice[]; remove: Remove }) {
  const [hover, setHover] = React.useState(false);
  const [focus, setFocus] = React.useState(false);
  const region = React.useRef<HTMLDivElement>(null);
  React.useLayoutEffect(() => {
    if (!region.current?.contains(document.activeElement)) setFocus(false);
    if (!region.current?.matches(':hover')) setHover(false);
  }, [items]);
  return createPortal(<div ref={region} role="region" aria-live="polite" aria-atomic="false"
    aria-relevant="additions text" aria-label="Notifications"
    onPointerEnter={() => setHover(true)} onPointerLeave={() => setHover(false)}
    onFocus={() => setFocus(true)} onBlur={() => setFocus(false)}
    className="fixed top-12 left-1/2 z-[1800] flex -translate-x-1/2 flex-col items-center gap-2 pointer-events-none w-max max-w-[92vw]">
    {items.map(item => <Card key={item.id} item={item} remove={remove} paused={hover || focus} />)}
  </div>, document.body);
}
