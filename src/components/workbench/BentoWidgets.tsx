import React from 'react';
import type { CanvasWidgetItem } from '../../types/workbenchCanvas';
import { QuotaWidget } from '../../pages/AiQuotaPage';
import { VideoDownloaderWidget } from './widgets/VideoDownloaderWidget';
import { CloudDriveWidget } from './widgets/CloudDriveWidget';
import { TransferQueueWidget } from './widgets/TransferQueueWidget';
import { StickyNoteWidget } from './widgets/StickyNoteWidget';
import { ToolOrPluginWidget } from './widgets/ToolOrPluginWidget';
import { ProfileLauncherWidget } from './widgets/ProfileLauncherWidget';
import { ClockActionsWidget } from './widgets/ClockActionsWidget';
import { PhoneLinkWidget } from './widgets/PhoneLinkWidget';

export {
  VideoDownloaderWidget,
  CloudDriveWidget,
  TransferQueueWidget,
  StickyNoteWidget,
  ToolOrPluginWidget,
  ProfileLauncherWidget,
  ClockActionsWidget,
  PhoneLinkWidget
};

export interface WidgetRendererProps {
  widget: CanvasWidgetItem;
  onOpenImportModal: () => void;
}

export const BentoWidgetBody: React.FC<WidgetRendererProps> = ({
  widget,
  onOpenImportModal,
}) => {
  switch (widget.type) {
    case 'video-downloader':
      return <VideoDownloaderWidget widget={widget} />;
    case 'cloud-drive':
      return <CloudDriveWidget widget={widget} />;
    case 'transfer-queue':
      return <TransferQueueWidget widget={widget} />;
    case 'ai-quota':
      return <QuotaWidget />;
    case 'phone-link':
      return <PhoneLinkWidget widget={widget} />;
    case 'sticky-note':
      return <StickyNoteWidget widget={widget} />;
    case 'web-tool':
    case 'local-plugin':
      return <ToolOrPluginWidget widget={widget} />;
    case 'profile-launcher':
      return <ProfileLauncherWidget widget={widget} />;
    case 'clock-actions':
      return <ClockActionsWidget onOpenImportModal={onOpenImportModal} />;
  }
};
