import React from 'react';
import { useAppStore } from '../../store/useAppStore';

import { AdvancedSettings } from './AdvancedSettings';
import { BasicSettings } from './BasicSettings';
import { EditorActions } from './EditorActions';
import { HealthSummary } from './HealthSummary';
import { useProfileEditorPageModel } from './useProfileEditorPageModel';
export const ProfileEditorPage: React.FC = () => {
  const id = useAppStore((s) => s.editingProfileId);
  return <Editor key={id} />;
};
function Editor() {
  const model = useProfileEditorPageModel();
  return (
    <div className="flex h-full flex-col overflow-hidden">
      <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
        <div className="mx-auto grid max-w-[1260px] grid-cols-1 lg:grid-cols-[minmax(0,1fr)_328px] gap-4 items-start">
          {/* Left Main Editor Column */}
          <div className="flex flex-col gap-3.5 min-w-0">
            <BasicSettings model={model} />
            <AdvancedSettings model={model} />
          </div>

          <HealthSummary model={model} />
        </div>
      </div>

      <EditorActions model={model} />
    </div>
  );
}
