import { useEffect, type FC } from 'react';
import { useAppStore } from '../store/useAppStore';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';
import { ActivityLogCard } from './settings/ActivityLogCard';
import { AppearanceCard } from './settings/AppearanceCard';
import { DefaultEngineCard } from './settings/DefaultEngineCard';
import { PerformanceCard } from './settings/PerformanceCard';
import { ShortcutsCard } from './settings/ShortcutsCard';
import { StartupCard } from './settings/StartupCard';
import { UpdateCard } from './settings/UpdateCard';

export const SettingsPage: FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const savePreferences = useAppStore((s) => s.savePreferences);
  const refreshUpdateStatus = useSyncUpdaterStore((s) => s.refreshUpdateStatus);

  useEffect(() => {
    void refreshUpdateStatus();
  }, [refreshUpdateStatus]);

  const prefs = bootstrap?.prefs;
  const activities = bootstrap?.activities ?? [];
  if (!prefs) return null;
  const section = { prefs, savePreferences };

  return (
    <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
      <div className="mx-auto flex max-w-[880px] flex-col gap-2.5 pb-6">
        <UpdateCard
          {...section}
          appVersion={bootstrap?.version}
          runningCount={bootstrap?.running.length ?? 0}
          refreshUpdateStatus={refreshUpdateStatus}
        />
        <PerformanceCard {...section} />
        <AppearanceCard {...section} />
        <StartupCard {...section} />
        <DefaultEngineCard {...section} />
        <ShortcutsCard {...section} />
        <ActivityLogCard activities={activities} />
      </div>
    </div>
  );
};
