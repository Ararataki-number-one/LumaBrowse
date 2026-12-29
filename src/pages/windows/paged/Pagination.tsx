import { ChevronLeft, ChevronRight } from 'lucide-react';
import { Select } from '../../../components/WindowControls';
import { Button } from '../../../components/ui';
import type { Props } from './types';

export function Pagination({ model }: { model: Props }) {
  const {
    savePreferences,
    setCurrentPage,
    filteredProfiles,
    pageSize,
    maxPage,
    safePage,
  } = model;
  return (
    <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-hairline bg-subtle/40 px-3 py-1.5 text-[12px] text-ink-secondary">
      <div className="flex items-center gap-2 tabular-nums">
        <span>总计 {filteredProfiles.length} 个窗口</span>
        <Select
          size="sm"
          aria-label="每页条数"
          className="w-[88px]"
          value={String(pageSize)}
          onValueChange={(v) => {
            if (!v) return;
            setCurrentPage(1);
            void savePreferences({ perPage: Number(v) });
          }}
          options={[
            { value: '10', label: '10 条/页' },
            { value: '20', label: '20 条/页' },
            { value: '50', label: '50 条/页' },
            { value: '100', label: '100 条/页' },
          ]}
        />
      </div>

      <div className="flex items-center gap-1 tabular-nums">
        <Button
          size="icon-xs"
          variant="outline"
          aria-label="上一页"
          disabled={safePage <= 1}
          onClick={() => setCurrentPage((p) => Math.max(1, p - 1))}
        >
          <ChevronLeft className="h-3.5 w-3.5" />
        </Button>
        <span className="px-2 text-[11.5px] font-medium text-ink">
          {safePage} / {maxPage}
        </span>
        <Button
          size="icon-xs"
          variant="outline"
          aria-label="下一页"
          disabled={safePage >= maxPage}
          onClick={() => setCurrentPage((p) => Math.min(maxPage, p + 1))}
        >
          <ChevronRight className="h-3.5 w-3.5" />
        </Button>
      </div>
    </div>
  );
}
