import { Check, Plus } from 'lucide-react';
import { cn } from '../../../lib/cn';
import { Button, Input, Popover, Textarea } from '../../../components/ui';
import type { RowProps } from './types';

function estimateTagPillWidth(tag: string): number {
  let w = 14;
  for (const ch of tag) w += ch.charCodeAt(0) > 255 ? 11.5 : 6.8;
  return Math.ceil(w);
}

function fitVisibleTags(tags: string[], colWidth: number): { visible: string[]; extra: number } {
  if (tags.length === 0) return { visible: [], extra: 0 };
  const avail = Math.max(48, colWidth - 14);
  const visible: string[] = [];
  let used = 0;
  for (let i = 0; i < tags.length; i++) {
    const pillW = Math.min(estimateTagPillWidth(tags[i]), avail);
    const gap = visible.length > 0 ? 4 : 0;
    const reserveExtra = tags.length - (i + 1) > 0 ? 30 : 0;
    if (visible.length === 0 || used + gap + pillW + reserveExtra <= avail) {
      visible.push(tags[i]);
      used += gap + pillW;
    } else {
      break;
    }
  }
  return { visible, extra: tags.length - visible.length };
}

export function renderNoteAndTags(row: RowProps, pyClass: string) {
  const {
    p,
    editingNoteId,
    setEditingNoteId,
    editingNoteVal,
    setEditingNoteVal,
    tagPopoverId,
    setTagPopoverId,
    newTagInput,
    setNewTagInput,
    colWidths,
    allTagOptions,
    handleSaveInlineNote,
    handleToggleProfileTag,
    handleCreateInlineTag,
    showNote,
    showTags,
    getTagStyle,
  } = row;
  const isNoteOpen = editingNoteId === p.id;
  const isTagOpen = tagPopoverId === p.id;
  const noteLines = p.config.note ? p.config.note.split('\n') : [];
  const { visible: visibleTags, extra: extraTags } = fitVisibleTags(p.config.tags, colWidths.tags);
  return (
    <>
      {/* Multiline Note */}
      {showNote && (
        <td className={cn('px-2 align-middle overflow-hidden', pyClass)}>
          {(() => {
            const cellBody = (
              <div
                data-testid={`inline-note-cell-${p.id}`}
                title={isNoteOpen ? undefined : p.config.note || '点击添加多行备注'}
                onClick={() => {
                  if (!isNoteOpen) {
                    setEditingNoteId(p.id);
                    setEditingNoteVal(p.config.note);
                  }
                }}
                className={cn(
                  'flex items-center gap-1 text-[12px] cursor-pointer min-w-0',
                  p.config.note ? 'text-ink-secondary' : 'text-ink-muted'
                )}
              >
                <span className="truncate flex-1 min-w-0">{noteLines[0] || '添加备注...'}</span>
                {noteLines.length > 1 && (
                  <span
                    data-testid={`note-lines-badge-${p.id}`}
                    className="tabular-nums shrink-0 rounded bg-subtle border border-hairline px-1 text-[10px] text-ink-muted"
                  >
                    {noteLines.length}行
                  </span>
                )}
              </div>
            );
            if (!isNoteOpen) return cellBody;
            return (
              <Popover
                open
                onOpenChange={(open) => {
                  if (!open) setEditingNoteId(null);
                }}
                align="start"
                trigger={cellBody}
                content={
                  <div
                    data-testid="multiline-note-popover"
                    className="w-[296px] flex flex-col gap-2"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <div className="flex items-center justify-between text-[11.5px]">
                      <span className="font-semibold text-ink">运营交接备注（支持多行）</span>
                      <span className="text-ink-muted">Shift+Enter 换行</span>
                    </div>
                    <Textarea
                      autoFocus
                      rows={4}
                      maxLength={400}
                      data-testid={`inline-note-input-${p.id}`}
                      value={editingNoteVal}
                      placeholder="可记录店铺 ID、养号阶段、交接人等..."
                      onChange={(e) => setEditingNoteVal(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Escape') {
                          e.preventDefault();
                          setEditingNoteId(null);
                        } else if (e.key === 'Enter' && (!e.shiftKey || e.ctrlKey || e.metaKey)) {
                          e.preventDefault();
                          void handleSaveInlineNote(p);
                        }
                      }}
                    />
                    <div className="flex items-center justify-between">
                      <span className="tabular-nums text-[11px] text-ink-muted">
                        {editingNoteVal.length} / 400
                      </span>
                      <div className="flex items-center gap-1.5">
                        <Button size="xs" variant="outline" onClick={() => setEditingNoteId(null)}>
                          取消
                        </Button>
                        <Button
                          size="xs"
                          variant="primary"
                          data-testid="inline-note-save-btn"
                          onClick={() => void handleSaveInlineNote(p)}
                        >
                          保存备注
                        </Button>
                      </div>
                    </div>
                  </div>
                }
              />
            );
          })()}
        </td>
      )}

      {/* Inline Tags */}
      {showTags && (
        <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
          {(() => {
            const tagCell = (
              <div
                data-testid={`inline-tags-cell-${p.id}`}
                onClick={() => {
                  if (!isTagOpen) setTagPopoverId(p.id);
                }}
                title="点击快速编辑标签"
                className="flex items-center gap-1 overflow-hidden cursor-pointer min-h-[24px]"
              >
                {visibleTags.map((t) => {
                  const st = getTagStyle(t);
                  return (
                    <span
                      key={t}
                      data-testid="inline-tag-pill"
                      style={{
                        maxWidth: Math.max(48, colWidths.tags - 24),
                        background: st.bg,
                        color: st.color,
                      }}
                      className="inline-block shrink-0 truncate rounded-full px-1.5 py-[1px] text-[10.5px] font-medium"
                    >
                      {t}
                    </span>
                  );
                })}
                {extraTags > 0 && (
                  <span
                    title={p.config.tags.join(' / ')}
                    className="tabular-nums rounded-full bg-subtle border border-hairline px-1.5 py-[1px] text-[10.5px] text-ink-secondary"
                  >
                    +{extraTags}
                  </span>
                )}
                {p.config.tags.length === 0 && (
                  <span className="text-[11.5px] text-ink-muted">+ 标签</span>
                )}
              </div>
            );
            if (!isTagOpen) return tagCell;
            return (
              <Popover
                open
                onOpenChange={(open) => {
                  if (!open) {
                    setTagPopoverId(null);
                    setNewTagInput('');
                  }
                }}
                align="start"
                trigger={tagCell}
                content={
                  <div
                    data-testid="inline-tags-popover"
                    className="w-[238px] flex flex-col gap-2"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <div className="text-[12px] font-semibold text-ink-secondary">
                      行内快速管理标签 ({p.config.tags.length}/8)
                    </div>
                    <div className="flex flex-wrap gap-1.5 max-h-[140px] overflow-y-auto">
                      {allTagOptions.length === 0 ? (
                        <span className="text-[11.5px] text-ink-muted">
                          暂无已有标签，输入新标签回车创建
                        </span>
                      ) : (
                        allTagOptions.map((t) => {
                          const has = p.config.tags.includes(t);
                          const st = getTagStyle(t);
                          return (
                            <button
                              key={t}
                              type="button"
                              data-testid={`inline-tag-opt-${t}`}
                              onClick={() => void handleToggleProfileTag(p, t)}
                              style={
                                has
                                  ? {
                                      background: st.bg,
                                      color: st.color,
                                      borderColor: st.color,
                                    }
                                  : undefined
                              }
                              className={cn(
                                'inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium cursor-pointer transition-colors',
                                !has && 'bg-subtle border-hairline text-ink-secondary hover:bg-hover'
                              )}
                            >
                              {has && <Check className="h-2.5 w-2.5" />}
                              <span>{t}</span>
                            </button>
                          );
                        })
                      )}
                    </div>
                    <Input
                      size="sm"
                      data-testid="inline-tag-create-input"
                      placeholder="输入新标签名回车创建..."
                      value={newTagInput}
                      onChange={(e) => setNewTagInput(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') void handleCreateInlineTag(p);
                      }}
                      trailing={
                        <button
                          type="button"
                          aria-label="添加新标签"
                          onClick={() => void handleCreateInlineTag(p)}
                          className="text-accent hover:opacity-80 cursor-pointer"
                        >
                          <Plus className="h-3.5 w-3.5" />
                        </button>
                      }
                    />
                  </div>
                }
              />
            );
          })()}
        </td>
      )}
    </>
  );
}
