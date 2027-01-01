import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../api/client';
import type { AiProfileSummary } from '../api/types';

// Only mounted by the viewer or the running profiles popover. Collapse bursts
// (navigation + alert + action), and re-read after the tray suppressed events.
export function useAiActivity(profileId?: number | null) {
  const [profiles, setProfiles] = useState(() => new Map<number, AiProfileSummary>());
  const [hidden, setHidden] = useState(false);
  const revision = useRef(0);
  const refreshNow = useRef<() => void>(() => {});
  const replace = useCallback((summary: AiProfileSummary) => {
    revision.current++;
    setProfiles(new Map([[summary.profileId, summary]]));
  }, []);

  useEffect(() => {
    if (profileId === null) return;
    let closed = false;
    let paused = false;
    let timer: number | undefined;
    const refresh = async () => {
      if (closed || paused) return;
      const current = ++revision.current;
      try {
        const list = profileId
          ? [await api.getProfileAiTimeline(profileId)]
          : await api.getAiActivityOverview();
        if (closed || current !== revision.current) return;
        setProfiles(new Map(list.map((p) => [p.profileId, p])));
      } catch {
        if (!closed && current === revision.current) setProfiles(new Map());
      }
    };
    refreshNow.current = refresh;
    const listeners = [
      api.onAiActivityUpdated((ev) => {
        if (closed || paused || (profileId && ev.profileId !== profileId) || timer) return;
        timer = window.setTimeout(() => {
          timer = undefined;
          void refresh();
        }, 80);
      }),
      api.onManagerBackground((background) => {
        if (closed) return;
        paused = background;
        setHidden(background);
        if (!background) void refresh();
      }),
    ];
    void Promise.allSettled(listeners).then(refresh);
    return () => {
      closed = true;
      window.clearTimeout(timer);
      for (const listener of listeners) void listener.then((off) => off()).catch(() => {});
    };
  }, [profileId]);
  useEffect(() => {
    if (hidden) return;
    let next = Infinity;
    for (const p of profiles.values()) {
      if (p.takeoverUntil) next = Math.min(next, p.takeoverUntil);
    }
    if (!Number.isFinite(next)) return;
    const timer = window.setTimeout(() => refreshNow.current(), Math.max(100, next * 1000 - Date.now() + 50));
    return () => window.clearTimeout(timer);
  }, [profiles, hidden]);

  return { profiles, replace, hidden };
}
