import type { ProfileView, RunningSessionView } from '../../api/types';

export interface DrawerProps {
  profile: ProfileView;
  runningSession: RunningSessionView | null;
}
