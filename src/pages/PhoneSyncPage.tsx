import { useEffect, useMemo, type FC } from 'react';
import { useAppStore } from '../store/useAppStore';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';
import { PhaseThree } from './PhaseThree';
import { CompanionTools } from './phone-sync/CompanionTools';
import { PairingPanel } from './phone-sync/PairingPanel';
import { ProfileSyncList } from './phone-sync/ProfileSyncList';
import { TrustedDevices } from './phone-sync/TrustedDevices';
import { WorkbenchInbox } from './phone-sync/WorkbenchInbox';

export const PhoneSyncPage: FC = () => {
  const profiles = useAppStore((s) => s.bootstrap?.profiles);
  const syncStatus = useSyncUpdaterStore((s) => s.syncStatus);
  const refreshSyncStatus = useSyncUpdaterStore((s) => s.refreshSyncStatus);
  const refreshInbox = useSyncUpdaterStore((s) => s.refreshInbox);

  useEffect(() => {
    void refreshSyncStatus();
    void refreshInbox();
  }, [refreshInbox, refreshSyncStatus]);

  const activeProfiles = useMemo(
    () => (profiles ?? []).filter((p) => !p.archived && p.trashed === 0),
    [profiles]
  );
  const syncedProfiles = useMemo(
    () => activeProfiles.filter((p) => p.syncToPhone),
    [activeProfiles]
  );
  const trustedPeers = syncStatus?.trustedPeers ?? [];
  const primaryPeer = trustedPeers[0] ?? null;

  return (
    <div data-testid="phone-sync-scroll" className="flex-1 min-h-0 overflow-y-auto px-5 py-3.5">
      <div className="mx-auto flex max-w-[1000px] flex-col gap-3 pb-1">
        <PairingPanel syncStatus={syncStatus} syncedCount={syncedProfiles.length} />
        <TrustedDevices trustedPeers={trustedPeers} pairingActive={Boolean(syncStatus?.activePairing)} />
        <WorkbenchInbox
          primaryPeer={primaryPeer}
          activeProfiles={activeProfiles}
          syncedProfiles={syncedProfiles}
        />
        <ProfileSyncList activeProfiles={activeProfiles} syncedCount={syncedProfiles.length} />
        <CompanionTools />
        <PhaseThree />
      </div>
    </div>
  );
};
