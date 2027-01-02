import React from 'react';
import { ArrowLeft, BookmarkPlus, Play, Save } from 'lucide-react';
import { Button } from '../../components/ui';

import { type ProfileEditorPageModel } from './useProfileEditorPageModel';

const EditorDialogs = React.lazy(() => import('./EditorDialogs'));

export function EditorActions({ model }: { model: ProfileEditorPageModel }) {
  const {
    editingProfileId,
    setPage,
    batchCount,
    saving,
    tplModalOpen,
    setTplModalOpen,
    presetModalMode,
    handleSave,
  } = model;

  const hasOpenDialog = tplModalOpen || presetModalMode !== null;

  return (
    <>
      <footer className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-hairline bg-canvas px-5 py-2.5">
        <div className="flex items-center gap-2">
          <Button size="sm" variant="ghost" onClick={() => setPage('windows')}>
            <ArrowLeft className="h-3.5 w-3.5" />
            <span>返回列表</span>
          </Button>
          <Button size="sm" variant="outline" onClick={() => setTplModalOpen(true)}>
            <BookmarkPlus className="h-3.5 w-3.5" />
            <span>存为模板</span>
          </Button>
        </div>
        <div className="flex items-center gap-2">
          {batchCount === 1 && (
            <Button
              size="sm"
              variant="outline"
              loading={saving}
              onClick={() => void handleSave(true)}
            >
              <Play className="h-3.5 w-3.5 text-accent" />
              <span>保存并打开</span>
            </Button>
          )}
          <Button
            size="sm"
            variant="primary"
            loading={saving}
            data-testid="editor-save-btn"
            onClick={() => void handleSave(false)}
          >
            <Save className="h-3.5 w-3.5" />
            <span>
              {editingProfileId > 0
                ? '保存修改'
                : batchCount > 1
                  ? `批量创建 (${batchCount})`
                  : '保存窗口'}
            </span>
          </Button>
        </div>
      </footer>

      {hasOpenDialog && (
        <React.Suspense fallback={null}>
          <EditorDialogs model={model} />
        </React.Suspense>
      )}
    </>
  );
}
