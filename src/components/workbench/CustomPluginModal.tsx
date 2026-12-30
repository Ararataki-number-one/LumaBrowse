import { useRequests } from '../../runtime/useRequests';
import React, { useEffect, useMemo, useState } from 'react';
import {
  Blocks,
  Cloud,
  Film,
  Globe,
  Sparkles,
  Terminal,
  Wrench,
} from 'lucide-react';
import type { WorkbenchPluginView } from '../../api/types';
import { cn } from '../../lib/cn';
import { useAppStore } from '../../store/useAppStore';
import { useWorkbenchStore } from '../../store/useWorkbenchStore';
import { useWorkbenchCanvasStore } from '../../store/useWorkbenchCanvasStore';
import { formatProfileCode } from '../../theme/tokens';
import { Button, Dialog, Input, Select, Switch, toast } from '../ui';

const ICON_OPTIONS = [
  { id: 'sparkles', label: '灵感', Icon: Sparkles },
  { id: 'globe', label: '网页', Icon: Globe },
  { id: 'wrench', label: '工具', Icon: Wrench },
  { id: 'terminal', label: '终端', Icon: Terminal },
  { id: 'blocks', label: '模块', Icon: Blocks },
  { id: 'video', label: '媒体', Icon: Film },
  { id: 'cloud', label: '网盘', Icon: Cloud },
];

export interface CustomPluginModalProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  editing?: WorkbenchPluginView | null;
  defaultAddToCanvas?: boolean;
}

export const CustomPluginModal: React.FC<CustomPluginModalProps> = ({
  open,
  onOpenChange,
  editing,
  defaultAddToCanvas = true,
}) => {
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const saveCustomPlugin = useWorkbenchStore((s) => s.saveCustomPlugin);
  const addWidget = useWorkbenchCanvasStore((s) => s.addWidget);

  const [name, setName] = useState('');
  const [entryUrl, setEntryUrl] = useState('');
  const [description, setDescription] = useState('');
  const [category, setCategory] = useState('tool');
  const [icon, setIcon] = useState('sparkles');
  const [profileId, setProfileId] = useState<string>('0');
  const [addToCanvas, setAddToCanvas] = useState(defaultAddToCanvas);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!open) return;
    if (editing) {
      setName(editing.name);
      setEntryUrl(editing.entryUrl);
      setDescription(editing.description);
      setCategory(editing.category || 'tool');
      setIcon(editing.icon || 'sparkles');
      setProfileId(String(editing.defaultProfileId || 0));
      setAddToCanvas(false);
    } else {
      setName('');
      setEntryUrl('');
      setDescription('');
      setCategory('tool');
      setIcon('sparkles');
      setProfileId('0');
      setAddToCanvas(defaultAddToCanvas);
    }
  }, [defaultAddToCanvas, editing, open]);

  const profileOptions = useMemo(() => {
    const active = profiles.filter((p) => p.trashed === 0 && !p.archived);
    return [
      { value: '0', label: '默认使用首个活动隔离环境' },
      ...active.map((p) => ({
        value: String(p.id),
        label: `${formatProfileCode(p.id)} · ${p.config.name}`,
      })),
    ];
  }, [profiles]);

  const writes = useRequests(open, editing?.id);
  const handleSave = async () => {
    const cleanName = name.trim();
    const cleanUrl = entryUrl.trim();
    if (!cleanName) {
      toast.warning('请填写卡片名称');
      return;
    }
    if (!cleanUrl.startsWith('http://') && !cleanUrl.startsWith('https://')) {
      toast.warning('工具网址需以 http:// 或 https:// 开头');
      return;
    }
    if (saving) return;
    const current = writes.begin();
    const board = useWorkbenchCanvasStore.getState().layout.activeBoardId;
    setSaving(true);
    try {
      const saved = await saveCustomPlugin({
        id: editing?.id,
        name: cleanName,
        description: description.trim(),
        category,
        icon,
        entryUrl: cleanUrl,
        defaultProfileId: Number(profileId) || 0,
        pinToSidebar: editing ? editing.pinned : false,
      });
      if (!current()) return;
      if (addToCanvas && board === useWorkbenchCanvasStore.getState().layout.activeBoardId) {
        addWidget({
          type: 'web-tool',
          title: saved.name,
          size: 'S',
          tone: 'violet',
          toolUrl: saved.entryUrl,
          toolIcon: saved.icon,
          toolDesc: saved.description,
          pluginId: saved.id,
          profileId: saved.defaultProfileId,
        });
      }
      toast.success(editing ? `已更新卡片「${saved.name}」` : `已创建工作台卡片「${saved.name}」`);
      onOpenChange(false);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      width={500}
      data-testid="custom-plugin-modal"
      title={editing ? '编辑自定义工具卡片' : '新建自定义工具卡片'}
      description="将常用 AI 工具、效率站点或团队后台变成独立模块化桌面卡片，并可选绑定专属隔离环境。"
      footer={
        <>
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            取消
          </Button>
          <Button
            variant="primary"
            loading={saving}
            data-testid="custom-plugin-save-btn"
            onClick={() => void handleSave()}
          >
            {editing ? '保存修改' : '创建卡片'}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3.5">
        <div className="flex flex-col gap-1.5">
          <label className="text-[12px] font-medium text-ink">卡片名称</label>
          <Input
            data-testid="custom-plugin-name-input"
            placeholder="例如：DeepSeek 科研助手、Notion 知识库"
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[12px] font-medium text-ink">目标网址（HTTP / HTTPS）</label>
          <Input
            data-testid="custom-plugin-url-input"
            placeholder="https://example.com/app"
            value={entryUrl}
            onChange={(e) => setEntryUrl(e.target.value)}
          />
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[12px] font-medium text-ink">简短说明（可选）</label>
          <Input
            data-testid="custom-plugin-desc-input"
            placeholder="一句话说明用途，展示在卡片或小组件下方"
            value={description}
            onChange={(e) => setDescription(e.target.value)}
          />
        </div>

        <div className="grid grid-cols-2 gap-3">
          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">所属分类</label>
            <Select
              aria-label="所属分类"
              value={category}
              onValueChange={(v) => setCategory(v || 'tool')}
              options={[
                { value: 'tool', label: '自定义工具' },
                { value: 'media', label: '视频与媒体' },
                { value: 'cloud', label: '网盘与传输' },
              ]}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">绑定隔离环境</label>
            <Select
              aria-label="绑定隔离环境"
              value={profileId}
              onValueChange={(v) => setProfileId(v || '0')}
              options={profileOptions}
            />
          </div>
        </div>

        <div className="flex flex-col gap-1.5">
          <label className="text-[12px] font-medium text-ink">卡片图标</label>
          <div className="flex items-center gap-1.5 flex-wrap">
            {ICON_OPTIONS.map(({ id, label, Icon }) => {
              const active = icon === id;
              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => setIcon(id)}
                  className={cn(
                    'inline-flex items-center gap-1.5 rounded-[8px] border px-2.5 py-1.5 text-[12px] cursor-pointer transition-colors',
                    active
                      ? 'border-accent bg-accent-soft text-accent font-medium'
                      : 'border-hairline bg-subtle text-ink-secondary hover:border-strong hover:text-ink'
                  )}
                >
                  <Icon className="h-3.5 w-3.5" />
                  <span>{label}</span>
                </button>
              );
            })}
          </div>
        </div>

        {!editing && (
          <div className="flex items-center justify-between gap-3 rounded-[9px] border border-hairline bg-subtle/60 px-3 py-2.5">
            <div>
              <div className="text-[12.5px] font-medium text-ink">同时放置到当前桌面画布</div>
              <div className="text-[11px] text-ink-muted">
                作为 1×1 小组件卡片直接呈现在你的模块化桌面上
              </div>
            </div>
            <Switch
              aria-label="同时放置到当前桌面画布"
              checked={addToCanvas}
              onCheckedChange={setAddToCanvas}
            />
          </div>
        )}
      </div>
    </Dialog>
  );
};
