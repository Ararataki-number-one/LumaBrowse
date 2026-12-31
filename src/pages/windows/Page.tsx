import React from 'react';

import { BulkActions } from './BulkActions';
import { ContextMenu } from './ContextMenu';

import { Filters } from './Filters';
import { Notices } from './Notices';
import { Table } from './Table';
import { Toolbar } from './Toolbar';
import { useWindowsPageModel } from './useWindowsPageModel';
const Dialogs = React.lazy(() => import('./Dialogs').then(({ Dialogs }) => ({ default: Dialogs })));

export const WindowsPage: React.FC = () => {
  const model = useWindowsPageModel();
  return (
    <div className="flex flex-1 min-h-0 flex-col gap-2.5 px-4 pt-3 pb-3 overflow-hidden">
      <Notices model={model} />
      <Toolbar model={model} />
      <Filters model={model} />
      <Table model={model} />
      <ContextMenu model={model} />
      {model.selectedProfileIds.length > 0 && <BulkActions model={model} />}
      {model.proxyModalIds?.length ||
      model.batchModalOpen ||
      model.batchCloneSource ||
      model.cookieTransferProfile ||
      model.comparePair ||
      model.bulkBookmarksOpen ||
      model.deleteConfirm ||
      model.emptyTrashOpen ? (
        <React.Suspense fallback={null}>
          <Dialogs model={model} />
        </React.Suspense>
      ) : null}
    </div>
  );
};
