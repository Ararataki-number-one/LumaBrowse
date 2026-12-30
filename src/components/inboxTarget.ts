import type { InboxItem, ProfileView } from '../api/types';

// Only general clipboard items may use the default profile. A directed URL
// requires a live association with the original sync UUID and local profile.
export function inboxTarget(item: InboxItem, profiles: ProfileView[]) {
  if (item.scope === 'clipboard') return 0;
  if (!item.scope) return;
  return profiles.find((profile) =>
    !profile.archived && !profile.trashed && profile.syncToPhone &&
    profile.syncUuid === item.scope && (item.profileId == null || item.profileId === profile.id)
  )?.id;
}
