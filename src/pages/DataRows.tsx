import { useVirtualizer } from '@tanstack/react-virtual';
import React, { useRef, useMemo, useLayoutEffect, useState } from 'react';
import type { ProfileView, ProfileConfig } from '../api/types';
import { formatProfileCode } from '../theme/tokens';
import { Badge } from '../components/ui';
export function ProfileRows({
  profiles,
  render,
}: {
  profiles: ProfileView[];
  render: (p: ProfileView) => React.ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const size = () => setWidth(el.clientWidth);
    size();
    const obs = new ResizeObserver(size);
    obs.observe(el);
    return () => obs.disconnect();
  }, []);
  const groups = useMemo(() => {
    const ctx = document.createElement('canvas').getContext('2d');
    if (ctx) ctx.font = '12px ' + getComputedStyle(document.body).fontFamily;
    const rows: ProfileView[][] = [];
    let space = 0;
    for (const p of profiles) {
      const w =
        38 +
        formatProfileCode(p.id).length * 7 +
        Math.min(140, ctx?.measureText(p.config.name).width ?? 140) +
        (p.syncToPhone ? 18 : 0);
      if (space < w) {
        rows.push([]);
        space = width;
      }
      rows[rows.length - 1].push(p);
      space -= w;
    }
    return rows;
  }, [profiles, width]);
  const virtual = useVirtualizer({
    count: groups.length,
    getScrollElement: () => box.current,
    estimateSize: () => 34,
    overscan: 3,
  });
  return (
    <div
      ref={box}
      className="max-h-[144px] overflow-y-auto rounded-[9px] border border-hairline bg-subtle/45 p-2"
    >
      {profiles.length <= 60 ? (
        <div className="flex flex-wrap gap-1.5">{profiles.map(render)}</div>
      ) : (
        <div className="relative" style={{ height: virtual.getTotalSize() }}>
          {virtual.getVirtualItems().map((v) => (
            <div
              key={v.key}
              className="absolute left-0 top-0 flex gap-1.5 w-full"
              style={{ transform: 'translateY(' + v.start + 'px)' }}
            >
              {groups[v.index].map(render)}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
export default function MigrationPreview({ items }: { items: ProfileConfig[] }) {
  const box = useRef<HTMLDivElement>(null);
  const virtual = useVirtualizer({
    count: items.length,
    getScrollElement: () => box.current,
    estimateSize: () => 26,
    overscan: 3,
  });
  return (
    <div
      ref={box}
      className="max-h-[170px] overflow-y-auto rounded-[9px] bg-subtle border border-hairline p-2.5"
    >
      <div className="relative" style={{ height: virtual.getTotalSize() }}>
        {virtual.getVirtualItems().map((v) => {
          const item = items[v.index];
          return (
            <div
              key={v.key}
              ref={virtual.measureElement}
              data-index={v.index}
              style={{ transform: 'translateY(' + v.start + 'px)' }}
              className="absolute top-0 w-full flex items-center gap-2 pb-1 text-[12px]"
            >
              <Badge variant="accent">{item.runtime}</Badge>
              <strong className="text-ink">{item.name}</strong>
              <span className="text-ink-muted">
                {item.group || '默认项目'} · {item.note || '无备注'}
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
