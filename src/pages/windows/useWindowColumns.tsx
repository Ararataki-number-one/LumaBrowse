import { guardAction } from '../../runtime/actions';
import { useCallback, useMemo } from 'react';
import { api } from '../../api/client';
import { cn } from '../../lib/cn';
import { TAG_PALETTE } from '../../theme/tokens';

import { toast, type DropdownMenuItem } from '../../components/ui';
import type { VirtualColumnDef } from '../../components/VirtualWindowsTable';

import { WARM_TAG_PALETTE } from './options';
import { SortField } from './preferences';
import { useWindowActions } from './useWindowActions';
import { useWindowFilters } from './useWindowFilters';
import { useWindowState } from './useWindowState';
export function useWindowColumns(
  {
    resolvedTheme,
    selectedProfileIds,
    setSelectedProfileIds,
    savePreferences,
    viewMode,
    tagFilter,
    kernelFilter,
    colorFilter,
    quickFilter,
    sortField,
    sortDir,
    toggleColumnSort,
    tableWrapWidth,
  }: ReturnType<typeof useWindowState>,
  { prefs, hiddenCols, colWidths, pagedProfiles, selectedIdSet, virtualAllMode }: ReturnType<typeof useWindowFilters>,
  { handleArrange }: ReturnType<typeof useWindowActions>
) {
  const arrangeMenuItems: DropdownMenuItem[] = [
    { key: 'grid', label: '智能网格平铺', onClick: () => void handleArrange('grid') },
    { key: 'cascade', label: '层叠阶梯排列', onClick: () => void handleArrange('cascade') },
    { key: 'split', label: '左右分屏排列', onClick: () => void handleArrange('split') },
    { key: 'div-1', type: 'divider' },
    {
      key: 'close-all',
      danger: true,
      label: '一键关闭全部运行窗口',
      onClick: guardAction(async () => {
        const n = await api.closeAllProfiles();
        toast.success(`已关闭 ${n} 个窗口`);
      }),
    },
  ];

  const toggleableColumns = [
    { key: 'kernel', label: '内核与指纹' },
    { key: 'note', label: '备注' },
    { key: 'tags', label: '标签' },
    { key: 'project', label: '项目' },
    { key: 'lastUsed', label: '最后打开' },
  ];

  const toggleColumnVisibility = (colKey: string) => {
    const next = new Set(hiddenCols);
    if (next.has(colKey)) next.delete(colKey);
    else next.add(colKey);
    void savePreferences({ hiddenColumns: Array.from(next) });
  };

  const compactView = viewMode === 'compact';
  const showKernel = !compactView && !hiddenCols.has('kernel');
  const showNote = !compactView && !hiddenCols.has('note') && !prefs?.hideNotes;
  const showTags = !compactView && !hiddenCols.has('tags');
  const showProject = !compactView && !hiddenCols.has('project');
  const showLastUsed = !compactView && !hiddenCols.has('lastUsed');

  const popoverFilterCount =
    (tagFilter ? 1 : 0) +
    (kernelFilter ? 1 : 0) +
    (colorFilter !== null ? 1 : 0) +
    (quickFilter ? 1 : 0);

  const rawColsTotalWidth = useMemo(() => {
    let sum = 38 + colWidths.code + colWidths.name + colWidths.action + colWidths.other;
    if (compactView) {
      sum += 276;
    } else {
      if (showKernel) sum += colWidths.kernel;
      if (showNote) sum += colWidths.note;
      if (showTags) sum += colWidths.tags;
      if (showProject) sum += colWidths.project;
      if (showLastUsed) sum += colWidths.lastUsed;
    }
    return sum;
  }, [colWidths, compactView, showKernel, showLastUsed, showNote, showProject, showTags]);

  const needsHorizontalScroll = rawColsTotalWidth > tableWrapWidth + 2;

  const renderSortTitle = useCallback(
    (field: Exclude<SortField, 'default'>, label: string) => {
      const active = sortField === field;
      const arrow = active ? (sortDir === 'asc' ? '↑' : '↓') : '↕';
      return (
        <button
          type="button"
          data-testid={`sort-col-${field}`}
          data-sort-dir={active ? sortDir : ''}
          title={`按「${label}」排序（点击切换升序/降序/默认拖拽序）`}
          onClick={(e) => {
            e.stopPropagation();
            toggleColumnSort(field);
          }}
          className={cn(
            'inline-flex items-center gap-1 font-semibold transition-colors cursor-pointer select-none',
            active ? 'text-accent' : 'text-ink-secondary hover:text-ink'
          )}
        >
          <span>{label}</span>
          <span className="text-[10.5px] opacity-75">{arrow}</span>
        </button>
      );
    },
    [sortDir, sortField, toggleColumnSort]
  );

  const virtualColumns = useMemo<VirtualColumnDef[]>(() => {
    if (!virtualAllMode) return [];
    const list: VirtualColumnDef[] = [
      { key: 'code', title: renderSortTitle('id', '编号 / 环境链'), width: colWidths.code },
      { key: 'name', title: renderSortTitle('name', '窗口名称'), width: colWidths.name },
      { key: 'action', title: '操作', width: colWidths.action },
    ];
    if (compactView) {
      list.push({ key: 'proxy', title: '代理与地区', width: 276 });
    } else {
      if (showKernel) list.push({ key: 'kernel', title: '内核与指纹', width: colWidths.kernel });
      if (showNote) list.push({ key: 'note', title: '备注', width: colWidths.note });
      if (showTags) list.push({ key: 'tags', title: '标签', width: colWidths.tags });
      if (showProject) list.push({ key: 'project', title: '项目', width: colWidths.project });
      if (showLastUsed) {
        list.push({
          key: 'lastUsed',
          title: renderSortTitle('lastUsed', '最后打开'),
          width: colWidths.lastUsed,
        });
      }
    }
    list.push({ key: 'other', title: '其他', width: colWidths.other });
    return list;
  }, [
    colWidths,
    compactView,
    renderSortTitle,
    virtualAllMode,
    showKernel,
    showLastUsed,
    showNote,
    showProject,
    showTags,
  ]);

  const allPagedSelected =
    pagedProfiles.length > 0 && selectedIdSet.size >= pagedProfiles.length &&
    pagedProfiles.every((p) => selectedIdSet.has(p.id));
  const somePagedSelected = !virtualAllMode && selectedIdSet.size > 0 &&
    !allPagedSelected && pagedProfiles.some((p) => selectedIdSet.has(p.id));

  const toggleAllPaged = (checked: boolean) => {
    if (checked) {
      const next = new Set(selectedProfileIds);
      for (const p of pagedProfiles) next.add(p.id);
      setSelectedProfileIds(Array.from(next));
    } else {
      const pageSet = new Set(pagedProfiles.map((p) => p.id));
      setSelectedProfileIds(selectedProfileIds.filter((id) => !pageSet.has(id)));
    }
  };

  const getTagStyle = useCallback(
    (tagName: string) => {
      const idx = (prefs?.tags?.[tagName] ?? 1) % 7;
      if (resolvedTheme === 'warm') {
        const wp = WARM_TAG_PALETTE[idx] || WARM_TAG_PALETTE[1];
        return { bg: wp.bg, color: wp.text };
      }
      const pal = TAG_PALETTE[idx] || TAG_PALETTE[1];
      return {
        bg: resolvedTheme === 'dark' ? pal.darkBg : pal.bg,
        color: resolvedTheme === 'dark' ? pal.darkText : pal.text,
      };
    },
    [prefs?.tags, resolvedTheme]
  );

  return {
    arrangeMenuItems,
    toggleableColumns,
    toggleColumnVisibility,
    compactView,
    showKernel,
    showNote,
    showTags,
    showProject,
    showLastUsed,
    popoverFilterCount,
    rawColsTotalWidth,
    needsHorizontalScroll,
    renderSortTitle,
    virtualColumns,
    allPagedSelected,
    somePagedSelected,
    toggleAllPaged,
    getTagStyle,
  };
}
