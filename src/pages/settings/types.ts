import type { Preferences } from '../../api/types';
import type { AppStoreState } from '../../store/useAppStore';

export interface SettingsSectionProps {
  prefs: Preferences;
  savePreferences: AppStoreState['savePreferences'];
}
