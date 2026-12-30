import { api } from '../../api/client';
import type { BootstrapState } from '../../api/types';
import { revisions } from '../bootstrap/revisions';
import { bumpRollbackCounter, markSelfMutation } from './mutations';
import type { AppStoreState, GetApp, SetApp } from './types';

type OptimisticActions = Pick<AppStoreState, Extract<keyof AppStoreState, `optimistic${string}`>>;

function upsert<T extends { id: string }>(items: T[], saved: T) {
  return items.some((item) => item.id === saved.id)
    ? items.map((item) => (item.id === saved.id ? saved : item))
    : [...items, saved];
}

export function optimisticActions(set: SetApp, get: GetApp): OptimisticActions {
  const mutation = revisions<number>();
  function update(transform: (bootstrap: BootstrapState) => BootstrapState) {
    set((state) => state.bootstrap ? { bootstrap: transform(state.bootstrap) } : state);
  }

  // A later edit or event may already have replaced this collection.
  // Never roll unrelated rows back to the snapshot of a failed operation.
  function rollback<K extends 'profiles' | 'routes' | 'accounts'>(
    key: K, before: BootstrapState[K] | undefined, selected?: number[]
  ) {
    const applied = get().bootstrap?.[key];
    const selection = get().selectedProfileIds;
    return () => {
      bumpRollbackCounter();
      if (!before) return;
      if (get().bootstrap?.[key] !== applied) {
        void get().refreshState();
        return;
      }
      update((b) => ({ ...b, [key]: before }));
      if (selected && get().selectedProfileIds === selection) set({ selectedProfileIds: selected });
    };
  }

  async function archive(ids: number[], trash: boolean) {
    const targets = new Set(ids);
    const { bootstrap, selectedProfileIds } = get();
    const before = bootstrap?.profiles;
    if (bootstrap) {
      const now = Math.floor(Date.now() / 1000);
      const profiles = bootstrap.profiles.map((profile) => {
        if (!targets.has(profile.id)) return profile;
        return trash
          ? { ...profile, archived: true, trashed: now, pinned: false }
          : { ...profile, archived: false, trashed: 0, modified: now };
      });
      set({
        bootstrap: { ...bootstrap, profiles },
        selectedProfileIds: selectedProfileIds.filter((id) => !targets.has(id)),
      });
    }
    const undo = rollback('profiles', before, selectedProfileIds);
    markSelfMutation(trash ? 'delete_profiles' : 'restore_profiles');
    try {
      if (trash) await api.deleteProfiles(ids, false);
      else await api.restoreProfiles(ids);
    } catch (error) {
      undo();
      throw error;
    }
  }

  async function changeRoutes<T>(
    reason: string,
    transform: (routes: BootstrapState['routes']) => BootstrapState['routes'],
    save: () => Promise<T>
  ) {
    const before = get().bootstrap?.routes;
    update((b) => ({ ...b, routes: transform(b.routes) }));
    const undo = rollback('routes', before);
    markSelfMutation(reason);
    try {
      return await save();
    } catch (error) {
      undo();
      throw error;
    }
  }

  return {
    optimisticInlineUpdate: async (payload) => {
      const current = mutation(payload.id);
      const prevBoot = get().bootstrap;
      const prevProfiles = prevBoot?.profiles;
      const prevTags = prevBoot?.prefs.tags;
      if (prevBoot) {
        const nowSec = Math.floor(Date.now() / 1000);
        const nextTagsMap = payload.tags ? { ...prevBoot.prefs.tags } : prevBoot.prefs.tags;
        if (payload.tags) {
          for (const t of payload.tags) {
            const clean = t.trim();
            if (clean && !(clean in nextTagsMap)) {
              nextTagsMap[clean] = (Object.keys(nextTagsMap).length % 6) + 1;
            }
          }
        }
        const nextProfiles = prevBoot.profiles.map((p) => {
          if (p.id !== payload.id) return p;
          return {
            ...p,
            favorite: payload.favorite ?? p.favorite,
            pinned: payload.pinned ?? p.pinned,
            color: payload.color ?? p.color,
            modified: nowSec,
            config: {
              ...p.config,
              name: payload.name ?? p.config.name,
              note: payload.note ?? p.config.note,
              group: payload.group === '默认项目' ? '' : payload.group ?? p.config.group,
              tags: payload.tags ?? p.config.tags,
            },
          };
        });
        set({
          bootstrap: {
            ...prevBoot,
            profiles: nextProfiles,
            prefs: payload.tags ? { ...prevBoot.prefs, tags: nextTagsMap } : prevBoot.prefs,
          },
        });
      }
      const appliedTags = get().bootstrap?.prefs.tags;
      markSelfMutation('inline_update');
      try {
        const updated = await api.inlineUpdateProfile(payload);
        if (current() && updated)
          update((b) => ({
            ...b,
            profiles: b.profiles.map((p) => (p.id === updated.id ? updated : p)),
          }));
        return updated;
      } catch (err) {
        bumpRollbackCounter();
        if (current() && prevProfiles) {
          const previous = prevProfiles.find((p) => p.id === payload.id);
          update((b) => ({
            ...b,
            profiles: b.profiles.map((p) => (p.id === payload.id ? previous ?? p : p)),
            prefs: prevTags && appliedTags === b.prefs.tags ? { ...b.prefs, tags: prevTags } : b.prefs,
          }));
        }
        throw err;
      }
    },

    optimisticReorderProfiles: async (orderedIds) => {
      const prevBoot = get().bootstrap;
      const prevProfiles = prevBoot?.profiles;
      if (prevBoot) {
        const order = new Map<number, number>();
        orderedIds.forEach((id, idx) => order.set(id, idx));
        const nextProfiles = [...prevBoot.profiles].sort(
          (a, b) =>
            (order.get(a.id) ?? Number.MAX_SAFE_INTEGER) - (order.get(b.id) ?? Number.MAX_SAFE_INTEGER)
        );
        set({ bootstrap: { ...prevBoot, profiles: nextProfiles } });
      }
      const undo = rollback('profiles', prevProfiles);
      markSelfMutation('reorder_profiles');
      try {
        await api.reorderProfiles(orderedIds);
      } catch (err) {
        undo();
        throw err;
      }
    },

    optimisticTrashProfiles: (ids) => archive(ids, true),
    optimisticRestoreProfiles: (ids) => archive(ids, false),

    optimisticSaveRoute: async (input) => {
      markSelfMutation('save_route');
      const saved = await api.saveRoute(input);
      if (saved) update((b) => ({ ...b, routes: upsert(b.routes, saved) }));
      return saved;
    },

    optimisticDeleteRoutes: async (ids) => {
      const targets = new Set(ids);
      await changeRoutes(
        'delete_routes',
        (routes) => routes.filter((r) => !targets.has(r.id)),
        () => api.deleteRoutes(ids)
      );
    },

    optimisticBatchUpdateRouteGroup: (ids, group) => {
      const targets = new Set(ids);
      return changeRoutes(
        'batch_update_route_group',
        (routes) => routes.map((r) => targets.has(r.id) ? { ...r, group } : r),
        () => api.batchUpdateRouteGroup(ids, group)
      );
    },

    optimisticSaveAccount: async (input) => {
      markSelfMutation('save_account');
      const saved = await api.saveAccount(input);
      if (saved) update((b) => ({ ...b, accounts: upsert(b.accounts, saved) }));
      return saved;
    },

    optimisticDeleteAccount: async (id) => {
      const before = get().bootstrap?.accounts;
      update((b) => ({ ...b, accounts: b.accounts.filter((account) => account.id !== id) }));
      const undo = rollback('accounts', before);
      markSelfMutation('delete_account');
      try {
        await api.deleteAccount(id);
      } catch (error) {
        undo();
        throw error;
      }
    },
  };
}
