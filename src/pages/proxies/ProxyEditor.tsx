import { useRequests } from '../../runtime/useRequests';
import { useState } from 'react';
import { useAppStore } from '../../store/useAppStore';
import { Button, Dialog, Input, toast } from '../../components/ui';
import type { ProxyModel } from './useProxyModel';

export function ProxyEditor({ model }: { model: ProxyModel }) {
  const {
    routeModalOpen,
    setRouteModalOpen,
    editingRoute,
  } = model;
  const optimisticSaveRoute = useAppStore((s) => s.optimisticSaveRoute);
  const [routeName, setRouteName] = useState(editingRoute?.name ?? '');
  const [routeAddr, setRouteAddr] = useState('');
  const [routeGroup, setRouteGroup] = useState(editingRoute?.group ?? '');
  const [routeNote, setRouteNote] = useState(editingRoute?.note ?? '');
  const writes = useRequests(editingRoute?.id, routeName, routeAddr, routeGroup, routeNote);
  const [saving, setSaving] = useState(false);
  const handleSaveSingle = async () => {
    if (!routeName.trim()) {
      toast.warning('请输入代理名称');
      return;
    }
    if (!editingRoute && !routeAddr.trim()) {
      toast.warning('请输入代理地址');
      return;
    }
    if (saving) return;
    const current = writes.begin();
    setSaving(true);
    try {
      await optimisticSaveRoute({
        id: editingRoute?.id,
        name: routeName.trim(),
        address: routeAddr.trim() || '__LUMA_KEEP_PROXY__',
        group: routeGroup.trim(),
        note: routeNote.trim(),
      });
      if (current()) setRouteModalOpen(false);
      toast.success(editingRoute ? '已更新代理配置' : '已添加代理线路');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog
      open={routeModalOpen}
      onOpenChange={setRouteModalOpen}
      width={480}
      title={editingRoute ? `编辑代理「${editingRoute.name}」` : '添加代理 IP'}
      footer={
        <>
          <Button variant="outline" onClick={() => setRouteModalOpen(false)}>
            取消
          </Button>
          <Button variant="primary" loading={saving} onClick={() => void handleSaveSingle()}>
            保存
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-2.5">
        <Input
          placeholder="线路名称，例如：东京住宅 01"
          value={routeName}
          onChange={(e) => setRouteName(e.target.value)}
        />
        <Input
          placeholder={
            editingRoute
              ? '留空保留当前 DPAPI 加密地址，或输入新代理地址覆盖'
              : '代理地址（http/socks5://user:pass@host:port 或 ip:port:user:pass）'
          }
          value={routeAddr}
          onChange={(e) => setRouteAddr(e.target.value)}
        />
        <Input
          placeholder="分组（可选，例如：日本线路）"
          value={routeGroup}
          onChange={(e) => setRouteGroup(e.target.value)}
        />
        <Input
          placeholder="备注（可选）"
          value={routeNote}
          onChange={(e) => setRouteNote(e.target.value)}
        />
      </div>
    </Dialog>
  );
}
