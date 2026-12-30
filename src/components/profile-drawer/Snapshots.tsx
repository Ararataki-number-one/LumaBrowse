import { useRequests } from '../../runtime/useRequests';
import { guardAction } from '../../runtime/actions';
import { useCallback, useEffect, useState } from 'react';
import { flagshipApi, type ProfileSnapshotMeta } from '../../api/flagshipClient';
import { useAppStore } from '../../store/useAppStore';
import { Button, Input, toast } from '../ui';
import type { DrawerProps } from './types';

export function Snapshots({ profile }: Pick<DrawerProps, 'profile'>) {
  const inspectorProfileId = profile.id;
  const refreshState = useAppStore((s) => s.refreshState);
  const [snapshots, setSnapshots] = useState<ProfileSnapshotMeta[]>([]);
  const [snapLabel, setSnapLabel] = useState('');
  const [snapBusy, setSnapBusy] = useState(false);

  const reads = useRequests(inspectorProfileId);
  const refresh = useCallback(async () => {
    if (!inspectorProfileId || !reads.active()) return;
    const current = reads.begin();
    try {
      const list = await flagshipApi.listSnapshots(inspectorProfileId);
      if (current()) setSnapshots(list ?? []);
    } catch (e) {
      if (current()) toast.error(String(e));
    }
  }, [inspectorProfileId, reads]);
  useEffect(() => { void refresh(); }, [refresh, profile.syncRevision]);

  return (
    <div
      data-testid="drawer-snapshots-strip"
      className="rounded-[10px] border border-hairline bg-subtle/60 px-3 py-2 flex flex-col gap-2 shrink-0"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[12px] font-semibold text-ink">
          时间机器快照 ({snapshots.length}) · SHA-256 校验防篡改
        </span>
        <div className="flex items-center gap-1.5">
          <Input
            size="sm"
            style={{ width: 148 }}
            data-testid="drawer-snapshot-label-input"
            placeholder="快照备注（可选）"
            value={snapLabel}
            onChange={(e) => setSnapLabel(e.target.value)}
          />
          <Button
            size="xs"
            variant="outline"
            data-testid="drawer-create-snapshot-btn"
            loading={snapBusy}
            onClick={async () => {
              setSnapBusy(true);
              try {
                const meta = await flagshipApi.createSnapshot(
                  profile.id,
                  snapLabel.trim() || '环境基线快照'
                );
                setSnapLabel((value) => value === snapLabel ? '' : value);
                setSnapshots((prev) => [meta, ...prev.filter((x) => x.id !== meta.id)]);
                void refresh();
                toast.success(`已创建快照「${meta.label}」`);
              } catch (e) {
                toast.error(String(e));
              } finally {
                setSnapBusy(false);
              }
            }}
          >
            <span>打快照</span>
          </Button>
        </div>
      </div>
      {snapshots.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {snapshots.slice(0, 4).map((sn) => (
            <div
              key={sn.id}
              data-testid={`snapshot-chip-${sn.id}`}
              className="inline-flex items-center gap-1.5 rounded-[8px] border border-hairline bg-canvas px-2 py-1 text-[11px]"
            >
              <span className="font-medium text-ink">{sn.label}</span>
              <span className="text-ink-muted tabular-nums">
                {sn.cookieCount}C/{sn.tabCount}T
              </span>
              <button
                type="button"
                className="text-accent hover:underline cursor-pointer"
                onClick={async () => {
                  try {
                    await flagshipApi.restoreSnapshot(profile.id, sn.id);
                    await refreshState();
                    toast.success(`已回滚至快照「${sn.label}」`);
                  } catch (e) {
                    toast.error(String(e));
                  }
                }}
              >
                回滚
              </button>
              <button
                type="button"
                aria-label="删除快照"
                className="text-danger hover:underline cursor-pointer"
                onClick={guardAction(async () => {
                  await flagshipApi.deleteSnapshot(profile.id, sn.id);
                  setSnapshots((prev) => prev.filter((x) => x.id !== sn.id));
                  void refresh();
                })}
              >
                ×
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
