import { tauriListen } from './transport';
import type {
  ActivityEntry,
  InboxItem,
  KernelDownloadProgressEvent,
  KernelMaintenanceReport,
  MemoryTelemetrySnapshot,
  PendingPairView,
  ProfileStatusEvent,
  ProfileTabsEvent,
  ProxyProbeProgressEvent,
  ProxyTrafficEvent,
  RemoteControlEvent,
  ScreencastFrameEvent,
  SyncFileReceivedEvent,
  SyncInboxUpdatedEvent,
  SyncStateChangedEvent,
  SyncWorkbenchUpdatedEvent,
  TransferRecord,
  UpdateDownloadProgress,
  WorkbenchToolProgressEvent,
} from './types';

export const events = {
  onQuota: (cb: (v: { kind: string; payload: { reason?: string; toName?: string } }) => void) =>
    tauriListen('ai-quota-changed', cb),
  onPeerEvent: (cb: (v: { nodeId: string; topic: string; kind: string }) => void) =>
    tauriListen('sync-peer-event', cb),
  onRemote: (cb: (v: RemoteControlEvent) => void) => tauriListen('sync-pc-control-event', cb),
  onScrcpy: (cb: (v: { percent: number }) => void) => tauriListen('companion-scrcpy-progress', cb),
  onStateChanged: (cb: (payload: { reason: string }) => void) =>
    tauriListen<{ reason: string }>('state-changed', cb),
  onProfileStatusChanged: (cb: (payload: ProfileStatusEvent) => void) =>
    tauriListen<ProfileStatusEvent>('profile-status-changed', cb),
  onTrafficBatch: (cb: (payload: ProxyTrafficEvent[]) => void) =>
    tauriListen<ProxyTrafficEvent[]>('proxy-traffic-batch', cb),
  onMemoryTelemetry: (cb: (payload: MemoryTelemetrySnapshot) => void) =>
    tauriListen<MemoryTelemetrySnapshot>('memory-telemetry', cb),
  onAiActivityUpdated: (cb: (payload: { profileId: number }) => void) =>
    tauriListen<{ profileId: number }>('ai-activity-updated', cb),
  onScreencastFrame: (cb: (payload: ScreencastFrameEvent) => void) =>
    tauriListen<ScreencastFrameEvent>('browser-screencast-frame', cb),
  onScreencastEnded: (cb: (payload: { profileId: number; targetId: string }) => void) =>
    tauriListen<{ profileId: number; targetId: string }>('browser-screencast-ended', cb),
  onProxyTraffic: (cb: (payload: ProxyTrafficEvent) => void) =>
    tauriListen<ProxyTrafficEvent>('proxy-traffic', cb),
  onProfileTabsUpdated: (cb: (payload: ProfileTabsEvent) => void) =>
    tauriListen<ProfileTabsEvent>('profile-tabs-updated', cb),
  onProxyProbeProgress: (cb: (payload: ProxyProbeProgressEvent) => void) =>
    tauriListen<ProxyProbeProgressEvent>('proxy-probe-progress', cb),
  onKernelDownloadProgress: (cb: (payload: KernelDownloadProgressEvent) => void) =>
    tauriListen<KernelDownloadProgressEvent>('kernel-download-progress', cb),
  onKernelMaintenanceUpdated: (cb: (payload: KernelMaintenanceReport) => void) =>
    tauriListen<KernelMaintenanceReport>('kernel-maintenance-updated', cb),
  onActivityLogged: (cb: (payload: ActivityEntry) => void) =>
    tauriListen<ActivityEntry>('activity-logged', cb),
  onManagerBackground: (cb: (hidden: boolean) => void) => tauriListen<boolean>('manager-background', cb),
  onWindowMaximizedChanged: (cb: (payload: { maximized: boolean }) => void) =>
    tauriListen<{ maximized: boolean }>('window-maximized-changed', cb),
  onCloseRequestedGuard: (cb: (payload: { runningCount: number }) => void) =>
    tauriListen<{ runningCount: number }>('close-requested-guard', cb),
  onWorkbenchTransferUpdated: (cb: (payload: TransferRecord) => void) =>
    tauriListen<TransferRecord>('workbench-transfer-updated', cb),
  onWorkbenchToolProgress: (cb: (payload: WorkbenchToolProgressEvent) => void) =>
    tauriListen<WorkbenchToolProgressEvent>('workbench-tool-progress', cb),
  onSyncPairRequest: (cb: (payload: PendingPairView) => void) =>
    tauriListen<PendingPairView>('sync-pair-request', cb),
  onSyncStateChanged: (cb: (payload: SyncStateChangedEvent) => void) =>
    tauriListen<SyncStateChangedEvent>('sync-state-changed', cb),
  onSyncInboxReceived: (cb: (payload: InboxItem) => void) =>
    tauriListen<InboxItem>('sync-inbox-received', cb),
  onSyncInboxUpdated: (cb: (payload: SyncInboxUpdatedEvent) => void) =>
    tauriListen<SyncInboxUpdatedEvent>('sync-inbox-updated', cb),
  onSyncWorkbenchUpdated: (cb: (payload: SyncWorkbenchUpdatedEvent) => void) =>
    tauriListen<SyncWorkbenchUpdatedEvent>('sync-workbench-updated', cb),
  onSyncFileReceived: (cb: (payload: SyncFileReceivedEvent) => void) =>
    tauriListen<SyncFileReceivedEvent>('sync-file-received', cb),
  onAppUpdateProgress: (cb: (payload: UpdateDownloadProgress) => void) =>
    tauriListen<UpdateDownloadProgress>('app-update-progress', cb),
};
