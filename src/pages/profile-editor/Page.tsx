import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Dices, Download, Upload } from 'lucide-react';
import { Badge, Button, Select, toast } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';
import { formatProfileCode } from '../../theme/tokens';

import { AdvancedSettings } from './AdvancedSettings';
import { BasicSettings } from './BasicSettings';
import { EditorActions } from './EditorActions';
import { HealthSummary } from './HealthSummary';
import { type EditorAnchorId, SectionNav } from './SectionNav';
import { useProfileEditorPageModel } from './useProfileEditorPageModel';

export const ProfileEditorPage: React.FC = () => {
  const id = useAppStore((s) => s.editingProfileId);
  return <Editor key={id} />;
};

const ANCHOR_ORDER: EditorAnchorId[] = [
  'basic',
  'engine',
  'proxy',
  'fp-identity',
  'fp-hardware',
  'ext-startup',
  'prefs-window',
  'network-rules',
];

const ANCHOR_SECTION: Partial<Record<EditorAnchorId, string>> = {
  'fp-identity': 'fp-46',
  'fp-hardware': 'fp-46',
  'ext-startup': 'ext-startup',
  'prefs-window': 'prefs-window',
  'network-rules': 'network-rules',
};

function Editor() {
  const model = useProfileEditorPageModel();
  const {
    bootstrap,
    editingProfileId,
    config,
    setConfig,
    fp,
    openSections,
    toggleSection,
    handleRandomize,
    handleOpenImportPreset,
    handleOpenExportPreset,
  } = model;

  const scrollRef = useRef<HTMLDivElement>(null);
  const [activeId, setActiveId] = useState<EditorAnchorId>('basic');
  const pendingAnchorRef = useRef<EditorAnchorId | null>(null);
  const scrollLockUntilRef = useRef(0);

  const scrollToAnchor = useCallback((id: EditorAnchorId) => {
    const container = scrollRef.current;
    const target = container?.querySelector<HTMLElement>(`#ed-sec-${id}`);
    if (!container || !target) return false;
    const top =
      target.getBoundingClientRect().top -
      container.getBoundingClientRect().top +
      container.scrollTop -
      14;
    scrollLockUntilRef.current = Date.now() + 700;
    container.scrollTo({ top: Math.max(0, top), behavior: 'smooth' });
    return true;
  }, []);

  const handleSelectAnchor = useCallback(
    (id: EditorAnchorId) => {
      setActiveId(id);
      const sectionKey = ANCHOR_SECTION[id];
      if (sectionKey && !openSections[sectionKey]) {
        pendingAnchorRef.current = id;
        toggleSection(sectionKey);
        return;
      }
      scrollToAnchor(id);
    },
    [openSections, scrollToAnchor, toggleSection]
  );

  // When a lazy advanced section expands after anchor click, scroll to it once mounted.
  useEffect(() => {
    const pending = pendingAnchorRef.current;
    if (!pending) return;
    let tries = 0;
    const timer = window.setInterval(() => {
      tries++;
      if (scrollToAnchor(pending) || tries >= 12) {
        pendingAnchorRef.current = null;
        window.clearInterval(timer);
      }
    }, 45);
    return () => window.clearInterval(timer);
  }, [openSections, scrollToAnchor]);

  const handleScroll = useCallback(() => {
    const container = scrollRef.current;
    if (!container || pendingAnchorRef.current || Date.now() < scrollLockUntilRef.current) return;
    const baseTop = container.getBoundingClientRect().top + 88;
    let current: EditorAnchorId = 'basic';
    for (const id of ANCHOR_ORDER) {
      const el = container.querySelector<HTMLElement>(`#ed-sec-${id}`);
      if (el && el.getBoundingClientRect().top <= baseTop) {
        current = id;
      }
    }
    setActiveId((prev) => (prev === current ? prev : current));
  }, []);

  return (
    <div className="flex h-full flex-col overflow-hidden bg-canvas">
      {/* Slim Top Context & Utility Strip */}
      <header className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-hairline px-5 py-2.5">
        <div className="flex items-center gap-2 min-w-0">
          <h2 className="m-0 text-[14px] font-semibold text-ink truncate">
            {editingProfileId > 0 ? config.name || '编辑浏览器窗口' : '新建独立浏览器窗口'}
          </h2>
          <Badge className="tabular-nums shrink-0">
            {editingProfileId > 0 ? formatProfileCode(editingProfileId) : `Seed ${fp.seed}`}
          </Badge>
        </div>
        <div className="flex items-center gap-1.5 shrink-0">
          {(bootstrap?.templates?.length ?? 0) > 0 && (
            <Select
              size="sm"
              placeholder="套用已存模板"
              aria-label="套用已存模板"
              className="w-36"
              value={null}
              onValueChange={(name) => {
                if (!name) return;
                const found = bootstrap?.templates.find((t) => t.name === name);
                if (found) {
                  setConfig(structuredClone({ ...found, name: config.name }));
                  toast.success(`已套用模板「${name}」`);
                }
              }}
              options={(bootstrap?.templates ?? []).map((t) => ({
                value: t.name,
                label: t.name,
              }))}
            />
          )}
          <Button
            size="xs"
            variant="outline"
            data-testid="fp-preset-import-btn"
            onClick={handleOpenImportPreset}
          >
            <Upload className="h-3 w-3" />
            <span>导入预设</span>
          </Button>
          <Button
            size="xs"
            variant="outline"
            data-testid="fp-preset-export-btn"
            onClick={handleOpenExportPreset}
          >
            <Download className="h-3 w-3" />
            <span>导出预设</span>
          </Button>
          <Button size="xs" variant="secondary" onClick={() => void handleRandomize(fp.os, 'all')}>
            <Dices className="h-3.5 w-3.5" />
            <span>随机指纹</span>
          </Button>
        </div>
      </header>

      {/* Three-Column Mature Settings Workspace */}
      <div className="flex flex-1 min-h-0 flex-col lg:flex-row overflow-hidden">
        <SectionNav model={model} activeId={activeId} onSelect={handleSelectAnchor} />

        {/* Center Scrollable Form Canvas */}
        <div
          ref={scrollRef}
          onScroll={handleScroll}
          className="flex-1 min-w-0 overflow-y-auto px-6 py-5"
        >
          <div style={{ maxWidth: 740 }} className="mx-auto flex flex-col gap-6 pb-6">
            <BasicSettings model={model} />
            <AdvancedSettings model={model} />
            {/* Narrow-viewport fallback for HealthSummary */}
            <div className="lg:hidden border-t border-hairline pt-6">
              <HealthSummary model={model} inline />
            </div>
          </div>
        </div>

        {/* Right Fixed Unified Health & Environment Inspector Rail */}
        <aside
          style={{ width: 288 }}
          className="hidden lg:flex shrink-0 flex-col border-l border-hairline bg-subtle/50 overflow-y-auto px-4 py-4"
        >
          <HealthSummary model={model} />
        </aside>
      </div>

      <EditorActions model={model} />
    </div>
  );
}
