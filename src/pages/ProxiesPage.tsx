import { useProxyModel } from './proxies/useProxyModel';
import { ProxyToolbar } from './proxies/ProxyToolbar';
import { ProxyTable } from './proxies/ProxyTable';
import { ProxyBulkActions } from './proxies/ProxyBulkActions';
import { ProxyEditor } from './proxies/ProxyEditor';
import { BatchImport } from './proxies/BatchImport';

export function ProxiesPage() {
  const model = useProxyModel();
  return (
    <div className="flex flex-1 min-h-0 flex-col gap-2.5 px-4 pt-3 pb-3 overflow-hidden">
      <ProxyToolbar model={model} />
      <ProxyTable model={model} />
      <ProxyBulkActions model={model} />
      {model.routeModalOpen && <ProxyEditor model={model} />}
      <BatchImport model={model} />
    </div>
  );
}
