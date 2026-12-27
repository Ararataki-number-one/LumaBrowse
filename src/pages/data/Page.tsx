import React from 'react';

import { HealthSection } from './HealthSection';
import { ImportDialogs } from './ImportDialogs';
import { Overview } from './Overview';
import { useDataPageModel } from './useDataPageModel';
const BackupSection = React.lazy(() => import('../BackupSection'));
const MigrationSection = React.lazy(() => import('../MigrationSection'));

export const DataPage: React.FC = () => {
  const model = useDataPageModel();
  const { activeTab } = model;
  return (
    <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
      <div className="mx-auto flex max-w-[1040px] flex-col gap-3.5 pb-6">
        <Overview model={model} />
        <HealthSection model={model} />
        {/* TAB 2: Backup, Cross-Platform .lpenv (age v1) & Diff Restore */}
        {activeTab === 'backup' && (
          <React.Suspense fallback={null}>
            <BackupSection {...model} />
          </React.Suspense>
        )}

        {/* TAB 3: Migration & Global Import/Export */}
        {activeTab === 'migrate' && (
          <React.Suspense fallback={null}>
            <MigrationSection {...model} />
          </React.Suspense>
        )}
      </div>

      <ImportDialogs model={model} />
    </div>
  );
};
