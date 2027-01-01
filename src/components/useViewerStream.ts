import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api } from '../api/client';
import type { LaunchMode } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { useTelemetryStore } from '../store/useTelemetryStore';
import { toast } from './ui';
import { createViewerSession } from './viewerSession';

const image = (data: string, format?: string) =>
  `data:image/${format === 'png' ? 'png' : 'jpeg'};base64,${data}`;

export function useViewerStream(profileId: number) {
  const imgRef = useRef<HTMLImageElement>(null);
  const [frameSrc, setFrameSrc] = useState('');
  const [frameCount, setFrameCount] = useState(0);
  const [deviceSize, setDeviceSize] = useState({ w: 1280, h: 800 });
  const [activeTargetId, setActiveTargetId] = useState('');
  const [urlInput, setUrlInput] = useState('');
  const [pageTitle, setPageTitle] = useState('');
  const [error, setError] = useState('');
  const [connecting, setConnecting] = useState(true);
  const [switchingMode, setSwitchingMode] = useState<LaunchMode | null>(null);
  const tabs = useTelemetryStore((s) => s.tabsByProfileId[profileId]) ?? [];

  const viewer = useMemo(() => createViewerSession(profileId, {
    selected: () => useAppStore.getState().observerProfileId === profileId,
    clearFrame: () => {
      imgRef.current?.removeAttribute('src');
      setFrameSrc('');
    },
    paint: (ev, received) => {
      setFrameSrc(image(ev.dataBase64, ev.format));
      const { deviceWidth: w, deviceHeight: h } = ev;
      if (w > 0 && h > 0) setDeviceSize((size) => size.w === w && size.h === h ? size : { w, h });
      if (ev.url) setUrlInput(ev.url);
      if (ev.title) setPageTitle(ev.title);
      setFrameCount(received);
    },
    start: (targetId) => api.startProfileScreencast(profileId, targetId),
    stop: () => api.stopProfileScreencast(profileId),
  }), [profileId]);
  const { current } = viewer;

  const closeViewer = useCallback(() => {
    if (!current()) return;
    viewer.dispose();
    useAppStore.getState().setObserverProfileId(null);
  }, [current, viewer]);

  const startStream = useCallback(async (targetId?: string) => {
    if (!current()) return;
    const ticket = viewer.invalidate();
    setConnecting(true);
    setError('');
    setFrameCount(0);
    // Do not keep a frame in Promise.all while waiting for a slow tab list.
    const previous = useTelemetryStore.getState().tabsByProfileId[profileId];
    void api.listProfileTabs(profileId).then((rows) => {
      const store = useTelemetryStore.getState();
      if (current(ticket) && store.tabsByProfileId[profileId] === previous && rows)
        store.setTabs(profileId, rows);
    }).catch(() => {});
    try {
      await viewer.start(ticket, targetId, (info) => {
        setActiveTargetId(info.targetId);
        setUrlInput(info.url);
        setPageTitle(info.title || info.url);
        if (info.initialFrame) setFrameSrc(image(info.initialFrame, info.format));
      });
    } catch (e) {
      if (current(ticket)) setError(String(e));
    } finally {
      if (current(ticket)) setConnecting(false);
    }
  }, [current, profileId, viewer]);

  useEffect(() => {
    const ticket = viewer.mount();
    let closed = false;
    const listeners = [
      api.onScreencastFrame((ev) => {
        if (!closed) viewer.queueFrame(ev);
      }),
      api.onScreencastEnded((ev) => {
        if (closed || !viewer.matches(ev)) return;
        viewer.invalidate();
        setConnecting(false);
        setError('观察流已结束');
      }),
    ];
    void Promise.all(listeners).then(() => {
      if (!closed && current(ticket)) void startStream();
    }).catch((e) => {
      if (!closed && current(ticket)) {
        setError(String(e));
        setConnecting(false);
      }
    });
    return () => {
      closed = true;
      viewer.dispose();
      for (const listener of listeners) void listener.then((off) => off()).catch(() => {});
    };
  }, [current, startStream, viewer]);

  const handleSwitchMode = async (mode: LaunchMode) => {
    if (!current() || switchingMode) return;
    const ticket = viewer.invalidate();
    setSwitchingMode(mode);
    setConnecting(true);
    setError('');
    try {
      await viewer.stop();
      if (!current(ticket)) return;
      await api.switchProfileMode(profileId, mode);
      if (!current(ticket)) return;
      const label = mode === 'visible' ? '可见桌面窗口' : mode === 'headless' ? 'AI 无头后台' : '隐形后台';
      toast.success(`已切换为「${label}」`);
      if (mode === 'visible') closeViewer();
      else viewer.restartAfterSwitch(ticket, () => void startStream());
    } catch (e) {
      if (current(ticket)) {
        setConnecting(false);
        setError(String(e));
      }
    } finally {
      if (current(ticket)) setSwitchingMode(null);
    }
  };

  return {
    imgRef, frameSrc, frameCount, deviceSize, activeTargetId, urlInput, setUrlInput,
    pageTitle, error, connecting, switchingMode, tabs, current, closeViewer, startStream, handleSwitchMode,
  };
}
