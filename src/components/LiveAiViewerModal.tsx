import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowLeft,
  ArrowRight,
  Eye,
  EyeOff,
  Ghost,
  Hand,
  Monitor,
  RefreshCw,
  Send,
  X,
} from 'lucide-react';
import { api } from '../api/client';
import { useAiActivity } from './useAiActivity';
import type { CdpTarget, LaunchMode } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useTelemetryStore } from '../store/useTelemetryStore';
import { formatBytes, formatProfileCode } from '../theme/tokens';
import { Badge, Button, Input, Switch, Tooltip, toast } from './ui';

export const LiveAiViewerModal: React.FC = () => {
  const observerProfileId = useAppStore((s) => s.observerProfileId);
  const setObserverProfileId = useAppStore((s) => s.setObserverProfileId);
  const profile = useAppStore((s) =>
    s.bootstrap?.profiles.find((p) => p.id === observerProfileId) ?? null
  );
  const session = useAppStore((s) =>
    s.bootstrap?.running.find((r) => r.profileId === observerProfileId) ?? null
  );
  const liveTabs = useTelemetryStore((s) =>
    observerProfileId ? s.tabsByProfileId[observerProfileId] : undefined
  );
  const liveMem = useTelemetryStore((s) =>
    observerProfileId ? s.memoryByProfileId[observerProfileId] : undefined
  );

  const [frameSrc, setFrameSrc] = useState<string>('');
  const [deviceSize, setDeviceSize] = useState<{ w: number; h: number }>({ w: 1280, h: 800 });
  const [activeTargetId, setActiveTargetId] = useState<string>('');
  const [urlInput, setUrlInput] = useState<string>('');
  const [pageTitle, setPageTitle] = useState<string>('');
  const [interactive, setInteractive] = useState<boolean>(true);
  const [frameCount, setFrameCount] = useState<number>(0);
  const [connecting, setConnecting] = useState<boolean>(false);
  const [switchingMode, setSwitchingMode] = useState<LaunchMode | null>(null);
  const [error, setError] = useState<string>('');
  const [tabs, setTabs] = useState<CdpTarget[]>([]);
  const [pasteText, setPasteText] = useState<string>('');

  const { profiles, replace, hidden } = useAiActivity(observerProfileId);
  const activity = observerProfileId ? profiles.get(observerProfileId) : undefined;
  const until = activity?.takeoverUntil;
  const [seconds, setSeconds] = useState<number>();
  const [pending, setPending] = useState(false);

  useEffect(() => {
    if (!until || hidden) return;
    const tick = () => setSeconds(Math.max(0, until - Math.floor(Date.now() / 1000)));
    tick();
    const timer = window.setInterval(tick, 1000);
    return () => window.clearInterval(timer);
  }, [until, hidden]);

  const imgRef = useRef<HTMLImageElement | null>(null);
  const lastMoveAt = useRef<number>(0);

  const closeViewer = useCallback(() => {
    if (observerProfileId) {
      void api.stopProfileScreencast(observerProfileId).catch(() => {});
    }
    setObserverProfileId(null);
  }, [observerProfileId, setObserverProfileId]);

  const startStream = useCallback(
    async (profileId: number, targetId?: string | null) => {
      setConnecting(true);
      setError('');
      try {
        const [info, tabList] = await Promise.all([
          api.startProfileScreencast(profileId, targetId ?? null, 1280, 800, 72),
          api.listProfileTabs(profileId).catch(() => []),
        ]);
        setActiveTargetId(info.targetId);
        setUrlInput(info.url);
        setPageTitle(info.title || info.url);
        if (info.initialFrame) {
          const mime = info.format === 'png' ? 'image/png' : 'image/jpeg';
          setFrameSrc(`data:${mime};base64,${info.initialFrame}`);
        }
        if (tabList && tabList.length > 0) {
          setTabs(tabList);
        }
      } catch (e) {
        setError(String(e));
      } finally {
        setConnecting(false);
      }
    },
    []
  );

  useEffect(() => {
    if (!observerProfileId) return;
    let alive = true;
    setFrameSrc('');
    setFrameCount(0);

    let offFrame: (() => void) | undefined;
    let offEnded: (() => void) | undefined;

    void api
      .onScreencastFrame((ev) => {
        if (!alive || ev.profileId !== observerProfileId) return;
        const mime = ev.format === 'png' ? 'image/png' : 'image/jpeg';
        setFrameSrc(`data:${mime};base64,${ev.dataBase64}`);
        if (ev.deviceWidth > 0 && ev.deviceHeight > 0) {
          setDeviceSize({ w: ev.deviceWidth, h: ev.deviceHeight });
        }
        if (ev.url) setUrlInput(ev.url);
        if (ev.title) setPageTitle(ev.title);
        setFrameCount((c) => c + 1);
      })
      .then((fn) => {
        if (!alive) fn();
        else offFrame = fn;
      });

    void api
      .onScreencastEnded((ev) => {
        if (!alive || ev.profileId !== observerProfileId) return;
        setConnecting(false);
      })
      .then((fn) => {
        if (!alive) fn();
        else offEnded = fn;
      });

    void startStream(observerProfileId, null);

    return () => {
      alive = false;
      offFrame?.();
      offEnded?.();
      void api.stopProfileScreencast(observerProfileId).catch(() => {});
    };
  }, [observerProfileId, startStream]);

  useEffect(() => {
    if (liveTabs && liveTabs.length > 0) {
      setTabs(liveTabs);
    }
  }, [liveTabs]);

  useEffect(() => {
    if (!observerProfileId) return;
    const onEsc = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && document.activeElement?.tagName !== 'INPUT') {
        closeViewer();
      }
    };
    window.addEventListener('keydown', onEsc);
    return () => window.removeEventListener('keydown', onEsc);
  }, [closeViewer, observerProfileId]);

  const mapCoords = (e: React.MouseEvent<HTMLImageElement>): { x: number; y: number } | null => {
    const img = imgRef.current;
    if (!img) return null;
    const rect = img.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    const rx = (e.clientX - rect.left) / rect.width;
    const ry = (e.clientY - rect.top) / rect.height;
    return {
      x: Math.round(Math.max(0, Math.min(1, rx)) * deviceSize.w),
      y: Math.round(Math.max(0, Math.min(1, ry)) * deviceSize.h),
    };
  };

  const mapButton = (btn: number): 'left' | 'middle' | 'right' =>
    btn === 2 ? 'right' : btn === 1 ? 'middle' : 'left';

  const modifiersFrom = (e: {
    altKey: boolean;
    ctrlKey: boolean;
    metaKey: boolean;
    shiftKey: boolean;
  }) => (e.altKey ? 1 : 0) | (e.ctrlKey ? 2 : 0) | (e.metaKey ? 4 : 0) | (e.shiftKey ? 8 : 0);

  const handleMouseEvent = (
    eventType: 'mousePressed' | 'mouseReleased' | 'mouseMoved',
    e: React.MouseEvent<HTMLImageElement>
  ) => {
    if (!interactive || !observerProfileId) return;
    if (eventType === 'mouseMoved') {
      const now = performance.now();
      if (now - lastMoveAt.current < 50) return;
      lastMoveAt.current = now;
    }
    const pos = mapCoords(e);
    if (!pos) return;
    if (eventType === 'mousePressed') {
      e.currentTarget.focus();
    }
    void api
      .sendScreencastInput(observerProfileId, {
        type: 'mouse',
        eventType,
        x: pos.x,
        y: pos.y,
        button: eventType === 'mouseMoved' ? 'none' : mapButton(e.button),
        clickCount: eventType === 'mouseMoved' ? 0 : Math.max(1, e.detail || 1),
        modifiers: modifiersFrom(e),
      })
      .catch(() => {});
  };

  const handleWheel = (e: React.WheelEvent<HTMLImageElement>) => {
    if (!interactive || !observerProfileId) return;
    const pos = mapCoords(e);
    if (!pos) return;
    void api
      .sendScreencastInput(observerProfileId, {
        type: 'mouse',
        eventType: 'mouseWheel',
        x: pos.x,
        y: pos.y,
        deltaX: e.deltaX,
        deltaY: e.deltaY,
        modifiers: modifiersFrom(e),
      })
      .catch(() => {});
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (!interactive || !observerProfileId) return;
    if (e.key === 'Escape') return;
    e.preventDefault();
    const text = e.key.length === 1 && !e.ctrlKey && !e.metaKey ? e.key : undefined;
    void api
      .sendScreencastInput(observerProfileId, {
        type: 'key',
        eventType: 'keyDown',
        key: e.key,
        code: e.code,
        text,
        modifiers: modifiersFrom(e),
      })
      .catch(() => {});
  };

  const handleKeyUp = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (!interactive || !observerProfileId) return;
    e.preventDefault();
    void api
      .sendScreencastInput(observerProfileId, {
        type: 'key',
        eventType: 'keyUp',
        key: e.key,
        code: e.code,
        modifiers: modifiersFrom(e),
      })
      .catch(() => {});
  };

  const handleNavigate = () => {
    if (!observerProfileId) return;
    const clean = urlInput.trim();
    if (!clean) return;
    const target =
      clean === 'about:blank' || /^https?:\/\//i.test(clean) ? clean : `https://${clean}`;
    void api
      .sendScreencastInput(observerProfileId, { type: 'navigate', url: target })
      .catch((err) => toast.error(String(err)));
  };

  const handleSendText = () => {
    if (!observerProfileId || !pasteText) return;
    const txt = pasteText;
    setPasteText('');
    void api
      .sendScreencastInput(observerProfileId, { type: 'insertText', text: txt })
      .catch((err) => toast.error(String(err)));
  };

  const handleSwitchMode = async (targetMode: LaunchMode) => {
    if (!observerProfileId) return;
    setSwitchingMode(targetMode);
    try {
      await api.stopProfileScreencast(observerProfileId).catch(() => {});
      await api.switchProfileMode(observerProfileId, targetMode);
      const label =
        targetMode === 'visible'
          ? '可见桌面窗口'
          : targetMode === 'headless'
            ? 'AI 无头后台'
            : '隐形后台';
      toast.success(`已切换为「${label}」`);
      if (targetMode === 'visible') {
        setObserverProfileId(null);
      } else {
        window.setTimeout(() => {
          void startStream(observerProfileId, null);
        }, 450);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSwitchingMode(null);
    }
  };

  const control = async (action: 'recover' | 'lock' | 'release') => {
    if (!observerProfileId || pending) return;
    setPending(true);
    try {
      if (action === 'recover') {
        const result = await api.recoverProfilePage(observerProfileId, undefined, activeTargetId || undefined);
        if (useAppStore.getState().observerProfileId === observerProfileId) {
          await startStream(observerProfileId, result.targetId);
        }
      } else {
        const next = await api.setProfileHumanTakeover(observerProfileId, action === 'lock');
        replace(next);
        setSeconds(next.takeoverRemainingSecs);
        if (next.humanTakeover) setInteractive(true);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setPending(false);
    }
  };

  const curMode: LaunchMode = session?.launchMode ?? 'visible';
  const modeBadge = useMemo(() => {
    if (curMode === 'headless') return { label: 'AI 无头后台', variant: 'accent' as const };
    if (curMode === 'stealth') return { label: '隐形后台', variant: 'warning' as const };
    return { label: '可见窗口', variant: 'success' as const };
  }, [curMode]);

  if (!observerProfileId) return null;

  return (
    <div
      data-testid="live-ai-viewer-modal"
      style={{ background: 'rgba(0,0,0,0.55)' }}
      className="luma-solid-dialog fixed inset-0 z-50 flex items-center justify-center p-4"
      onClick={(e) => {
        if (e.target === e.currentTarget) closeViewer();
      }}
    >
      <div
        style={{ height: '88vh', width: 1140, maxWidth: '96vw' }}
        className="flex flex-col overflow-hidden rounded-[12px] border border-strong bg-canvas shadow-lg"
      >
        {/* Header Bar */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-hairline bg-subtle/60 px-4 py-2.5">
          <div className="flex items-center gap-2 min-w-0">
            <span className="inline-flex h-7 w-7 items-center justify-center rounded-[8px] bg-accent-soft text-accent shrink-0">
              <Eye className="h-4 w-4" />
            </span>
            <div className="min-w-0">
              <div className="flex items-center gap-1.5 min-w-0">
                <span className="tabular-nums text-[11.5px] font-semibold text-accent">
                  {formatProfileCode(observerProfileId)}
                </span>
                <span className="truncate text-[13.5px] font-semibold text-ink">
                  {profile?.config.name ?? `窗口 #${observerProfileId}`}
                </span>
                <Badge variant={modeBadge.variant}>{modeBadge.label}</Badge>
                {liveMem && liveMem.privateBytes > 0 && (
                  <Badge variant="default" className="tabular-nums">
                    RAM {formatBytes(liveMem.privateBytes)} · {liveMem.processCount} 进程
                  </Badge>
                )}
              </div>
              <div className="text-[11px] text-ink-muted truncate">
                {session?.engineFamily === 'servo'
                  ? `Servo Rust WebDriver 实时观察流（支持 W3C Actions 人工接管）· 已接收 ${frameCount} 帧`
                  : `零重启实时 CDP 观察流（AI 自动化进程不断开）· 已接收 ${frameCount} 帧`}
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            {curMode !== 'visible' && (
              <Button
                size="xs"
                variant="primary"
                data-testid="viewer-switch-visible-btn"
                loading={switchingMode === 'visible'}
                onClick={() => void handleSwitchMode('visible')}
              >
                <Monitor className="h-3.5 w-3.5" />
                <span>{curMode === 'stealth' ? '0ms 切为可见窗口' : '切为可见桌面窗口'}</span>
              </Button>
            )}
            {curMode !== 'headless' && (
              <Button
                size="xs"
                variant="outline"
                data-testid="viewer-switch-headless-btn"
                loading={switchingMode === 'headless'}
                onClick={() => void handleSwitchMode('headless')}
              >
                <Ghost className="h-3.5 w-3.5" />
                <span>切回 AI 无头</span>
              </Button>
            )}
            {curMode !== 'stealth' && (
              <Button
                size="xs"
                variant="outline"
                data-testid="viewer-switch-stealth-btn"
                loading={switchingMode === 'stealth'}
                onClick={() => void handleSwitchMode('stealth')}
              >
                <EyeOff className="h-3.5 w-3.5" />
                <span>切为隐形后台</span>
              </Button>
            )}
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label="关闭实时观察器"
              data-testid="viewer-close-btn"
              onClick={closeViewer}
            >
              <X className="h-4 w-4" />
            </Button>
          </div>
        </div>

        {/* Tab Strip & Navigation Controls */}
        <div className="flex flex-wrap items-center gap-2 border-b border-hairline bg-canvas px-3 py-2">
          <div className="flex items-center gap-1">
            <Tooltip content="后退">
              <Button
                size="icon-xs"
                variant="outline"
                aria-label="后退"
                onClick={() =>
                  void api.sendScreencastInput(observerProfileId, { type: 'history', delta: -1 })
                }
              >
                <ArrowLeft className="h-3.5 w-3.5" />
              </Button>
            </Tooltip>
            <Tooltip content="前进">
              <Button
                size="icon-xs"
                variant="outline"
                aria-label="前进"
                onClick={() =>
                  void api.sendScreencastInput(observerProfileId, { type: 'history', delta: 1 })
                }
              >
                <ArrowRight className="h-3.5 w-3.5" />
              </Button>
            </Tooltip>
            <Tooltip content="刷新网页">
              <Button
                size="icon-xs"
                variant="outline"
                aria-label="刷新网页"
                onClick={() =>
                  void api.sendScreencastInput(observerProfileId, { type: 'reload' })
                }
              >
                <RefreshCw className="h-3.5 w-3.5" />
              </Button>
            </Tooltip>
          </div>

          <Input
            size="sm"
            data-testid="viewer-url-input"
            style={{ minWidth: 220 }}
            className="flex-1 font-mono text-[12px]"
            value={urlInput}
            placeholder="输入网址并按 Enter 跳转..."
            onChange={(e) => setUrlInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') handleNavigate();
            }}
          />

          <div className="flex items-center gap-1.5 rounded-[8px] border border-hairline bg-subtle/60 px-2 py-1">
            <Hand className={cn('h-3.5 w-3.5', interactive ? 'text-accent' : 'text-ink-muted')} />
            <span className="text-[11.5px] text-ink-secondary">键鼠交互</span>
            <Switch
              size="sm"
              aria-label="开启人工接管鼠标键盘"
              data-testid="viewer-interactive-switch"
              checked={interactive}
              onCheckedChange={setInteractive}
            />
          </div>

          <div className="flex items-center gap-1">
            <Input
              size="sm"
              style={{ width: 155 }}
              className="text-[11.5px]"
              placeholder="输入/粘贴中文文本..."
              value={pasteText}
              onChange={(e) => setPasteText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') handleSendText();
              }}
            />
            <Tooltip content="发送文本到页面当前焦点输入框">
              <Button size="icon-xs" variant="outline" aria-label="发送文本" onClick={handleSendText}>
                <Send className="h-3 w-3" />
              </Button>
            </Tooltip>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 border-b border-hairline bg-subtle/50 px-3 py-1.5">
          {activity?.humanTakeover ? (
            <>
              <Badge variant="warning" className="tabular-nums">
                人工接管中 · 剩余 {seconds ?? activity.takeoverRemainingSecs}s
              </Badge>
              <Button size="xs" variant="primary" disabled={pending} data-testid="viewer-release"
                onClick={() => void control('release')}>交还 AI</Button>
              <Button size="xs" variant="outline" disabled={pending}
                onClick={() => void control('lock')}>延长</Button>
            </>
          ) : (
            <Button size="xs" variant="primary" disabled={pending} data-testid="viewer-takeover"
              onClick={() => void control('lock')}>
              <Hand className="h-3.5 w-3.5" />接管并暂停 AI
            </Button>
          )}
          <Button size="xs" variant="outline" disabled={pending || connecting} data-testid="viewer-recover"
            onClick={() => void control('recover')}>页面自愈</Button>
          {activity?.alertReason ? (
            <Badge variant="warning">{activity.alertReason}</Badge>
          ) : (
            <span className="truncate text-[11.5px] text-ink-muted">
              {activity?.humanTakeover ? 'AI 仅可观察，到期自动交还' : '接管后暂停外部 AI 写入 120 秒'}
            </span>
          )}
        </div>

        {/* Multi-Tab Switcher Bar */}
        {tabs.length > 1 && (
          <div className="flex items-center gap-1 overflow-x-auto border-b border-hairline bg-subtle/50 px-3 py-1.5">
            {tabs.map((t) => {
              const active = t.id === activeTargetId;
              return (
                <button
                  key={t.id}
                  type="button"
                  style={{ maxWidth: 210 }}
                  onClick={() => void startStream(observerProfileId, t.id)}
                  className={cn(
                    'inline-flex items-center gap-1.5 rounded-[6px] border px-2 py-1 text-[11.5px] transition-colors cursor-pointer shrink-0',
                    active
                      ? 'border-accent/40 bg-canvas text-ink font-medium'
                      : 'border-transparent text-ink-secondary hover:bg-hover/70'
                  )}
                >
                  <span className="truncate">{t.title || t.url || '未命名标签'}</span>
                </button>
              );
            })}
          </div>
        )}

        {/* Live Screencast Viewport */}
        <div
          tabIndex={0}
          onKeyDown={handleKeyDown}
          onKeyUp={handleKeyUp}
          style={{ background: '#0c0e14' }}
          className="relative flex flex-1 min-h-0 items-center justify-center overflow-hidden outline-none select-none"
        >
          {error ? (
            <div className="max-w-md rounded-[10px] border border-danger/40 bg-danger-soft p-4 text-center">
              <div className="text-[13px] font-semibold text-ink">无法连接实时观察画面</div>
              <div className="mt-1 text-[12px] text-ink-secondary break-words">{error}</div>
              <Button
                size="xs"
                variant="outline"
                className="mt-3"
                onClick={() => void startStream(observerProfileId, null)}
              >
                重试连接
              </Button>
            </div>
          ) : frameSrc ? (
            <img
              ref={imgRef}
              src={frameSrc}
              alt={pageTitle || '实时 AI 浏览器画面'}
              draggable={false}
              data-testid="viewer-screencast-img"
              onContextMenu={(e) => e.preventDefault()}
              onMouseDown={(e) => handleMouseEvent('mousePressed', e)}
              onMouseUp={(e) => handleMouseEvent('mouseReleased', e)}
              onMouseMove={(e) => handleMouseEvent('mouseMoved', e)}
              onWheel={handleWheel}
              style={{ cursor: interactive ? 'crosshair' : 'default' }}
              className="max-h-full max-w-full object-contain shadow-lg"
            />
          ) : (
            <div style={{ color: 'rgba(255,255,255,0.75)' }} className="text-[12.5px]">
              {connecting ? '正在连接本机 CDP 实时画面流...' : '等待页面首帧渲染...'}
            </div>
          )}
        </div>
        <details className="shrink-0 border-t border-hairline bg-subtle/50 px-3 py-1.5 text-[11.5px]">
          <summary className="cursor-pointer text-ink-secondary" data-testid="viewer-timeline">
            AI 动作时间线
            <span className="text-ink-muted"> · {activity?.lastAction || '暂无动作'}</span>
          </summary>
          <div style={{ maxHeight: '20vh' }} className="overflow-y-auto">
            {activity?.recentEvents.slice(0, 8).map((event) => (
              <div key={event.id} className="flex items-center gap-2 py-1 tabular-nums">
                <span className="text-ink-muted">
                  {new Date(event.timestamp * 1000).toLocaleTimeString('zh-CN', { hour12: false })}
                </span>
                <span title={event.detail ?? event.url ?? event.summary}
                  className={cn('truncate flex-1', event.ok ? 'text-ink' : 'text-danger')}>
                  {event.summary}
                </span>
                {event.durationMs != null && <span className="text-ink-muted">{event.durationMs} ms</span>}
              </div>
            ))}
          </div>
        </details>
      </div>
    </div>
  );
};
