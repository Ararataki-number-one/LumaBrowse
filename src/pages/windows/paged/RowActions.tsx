import { guardAction } from '../../../runtime/actions';
import {
  Copy,
  CopyPlus,
  Download,
  Edit3,
  Globe,
  Info,
  MoreVertical,
  RotateCcw,
  Send,
  Smartphone,
  Trash2,
} from 'lucide-react';
import { api } from '../../../api/client';
import { DropdownMenu } from '../../../components/WindowControls';
import { cn } from '../../../lib/cn';
import { Button, Tooltip, toast, type DropdownMenuItem } from '../../../components/ui';
import type { RowProps } from './types';

export function renderRowActions(row: RowProps, pyClass: string, matchedRoute: ReturnType<RowProps['lookupRoute']>) {
  const {
    p,
    setInspectorProfileId,
    openEditProfile,
    refreshState,
    optimisticRestoreProfiles,
    statusTab,
    setProxyModalIds,
    setSelectedRouteIds,
    setBatchCloneSource,
    handleTogglePhoneSync,
    handleHandoffToPhone,
    handleExportProfileBackup,
    requestDeleteProfiles,
  } = row;
  const rowMoreItems: DropdownMenuItem[] =
    statusTab === 'trash'
      ? [
          {
            key: 'restore',
            label: '恢复窗口',
            icon: <RotateCcw size={13} />,
            onClick: guardAction(async () => {
              await optimisticRestoreProfiles([p.id]);
              toast.success('已恢复窗口');
            }),
          },
          {
            key: 'purge',
            danger: true,
            label: '彻底删除',
            icon: <Trash2 size={13} />,
            onClick: () => requestDeleteProfiles([p.id], true),
          },
        ]
      : [
          {
            key: 'edit',
            label: '编辑完整指纹配置',
            icon: <Edit3 size={13} />,
            onClick: () => openEditProfile(p.id),
          },
          {
            key: 'clone',
            label: '复制为新窗口',
            icon: <Copy size={13} />,
            onClick: guardAction(async () => {
              const cloned = await api.cloneProfile(p.id);
              await refreshState();
              toast.success(`已复制创建「${cloned.config.name}」`);
            }),
          },
          {
            key: 'batch-clone',
            label: '批量衍生克隆...',
            icon: <CopyPlus size={13} />,
            onClick: () => setBatchCloneSource(p),
          },
          {
            key: 'sync-geo',
            label: '按代理 IP 同步时区/语言',
            icon: <Globe size={13} />,
            onClick: async () => {
              try {
                await api.syncProfileGeoFromProxy(p.id);
                await refreshState();
                toast.success('已同步地理指纹');
              } catch (e) {
                toast.error(String(e));
              }
            },
          },
          {
            key: 'phone-sync-toggle',
            label: p.syncToPhone ? '取消手机同步' : '同步到手机',
            icon: <Smartphone size={13} />,
            onClick: () => void handleTogglePhoneSync(p),
          },
          {
            key: 'phone-handoff',
            label: '接力到手机',
            icon: <Send size={13} />,
            onClick: () => void handleHandoffToPhone(p),
          },
          {
            key: 'backup',
            label: '导出 DPAPI 加密备份',
            icon: <Download size={13} />,
            onClick: () => void handleExportProfileBackup(p),
          },
          { key: 'div-trash', type: 'divider' },
          {
            key: 'trash',
            danger: true,
            label: '移入回收站',
            icon: <Trash2 size={13} />,
            onClick: () => requestDeleteProfiles([p.id], false),
          },
        ];

  return (
    <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
      <div className="inline-flex items-center gap-0.5">
        <Tooltip content="查看实时详情 / 标签页 / Cookie">
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label={`查看 ${p.config.name} 详情`}
            data-testid={`inspect-profile-btn-${p.id}`}
            onClick={() => setInspectorProfileId(p.id)}
          >
            <Info className="h-3.5 w-3.5" />
          </Button>
        </Tooltip>
        <Tooltip content="快速切换代理">
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label={`切换 ${p.config.name} 代理`}
            onClick={() => {
              setProxyModalIds([p.id]);
              setSelectedRouteIds(matchedRoute ? [matchedRoute.id] : []);
            }}
          >
            <Globe className="h-3.5 w-3.5" />
          </Button>
        </Tooltip>
        <DropdownMenu
          items={rowMoreItems}
          trigger={
            <Button variant="ghost" size="icon-xs" aria-label="更多操作">
              <MoreVertical className="h-3.5 w-3.5" />
            </Button>
          }
        />
      </div>
    </td>
  );
}
