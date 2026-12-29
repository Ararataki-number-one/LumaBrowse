export interface PageScreenshot {
  profileId: number;
  targetId: string;
  url: string;
  title: string;
  format: string;
  dataBase64: string;
}

export interface AiActivityEvent {
  id: number;
  timestamp: number;
  kind: 'mcp' | 'navigation' | 'alert' | 'takeover' | 'recovery' | 'system';
  summary: string;
  detail: string | null;
  url: string | null;
  durationMs: number | null;
  ok: boolean;
  severity: 'info' | 'warn' | 'error';
}

export interface AiProfileSummary {
  profileId: number;
  status: 'idle' | 'ai_working' | 'needs_human' | 'human_takeover';
  lastAction: string | null;
  lastActionAt: number | null;
  alertReason: string | null;
  humanTakeover: boolean;
  takeoverUntil: number | null;
  takeoverRemainingSecs: number;
  takeoverReason: string | null;
  recentEvents: AiActivityEvent[];
}

export interface SnapshotArgs {
  selector?: string;
  maxElements?: number;
  maxChars?: number;
  targetId?: string;
}

export interface WaitIdleArgs {
  quietMs?: number;
  timeoutMs?: number;
  targetId?: string;
}

export interface PageSnapshot {
  url: string;
  title: string;
  readyState: string;
  scrollY: number;
  scrollHeight: number;
  viewport: { width: number; height: number };
  compactTree: string;
  excerpt: string;
  elements: Array<{
    ref: string;
    tag: string;
    role: string;
    type: string;
    text: string;
    value: string;
    href: string;
    disabled: boolean;
    checked: boolean;
  }>;
}

export interface PageIdle {
  idle: boolean;
  timedOut?: boolean;
  elapsedMs: number;
  url: string | null;
  title: string | null;
  readyState: string | null;
}

export interface PageDiagnostics {
  responsive: boolean;
  healthy: boolean;
  readyState: string | null;
  url: string | null;
  title: string | null;
  interactiveCount: number;
  attentionCue: string | null;
  needsHuman: boolean;
  activity: AiProfileSummary;
}

export interface PageRecovery {
  recovered: boolean;
  action: 'navigate' | 'reload' | 'newTab';
  targetId: string;
  url: string;
}

type ElementAddress = { selector: string } | { ref: string } | { refId: string };

export type ClickArgs = { targetId?: string } & (ElementAddress | { text: string } | { x: number; y: number });

export type TypeArgs = ElementAddress & { text: string; clear?: boolean; pressEnter?: boolean; targetId?: string };

export interface ScreencastSessionInfo {
  profileId: number;
  targetId: string;
  url: string;
  title: string;
  format?: string;
  initialFrame?: string | null;
}

export interface ScreencastFrameEvent {
  profileId: number;
  targetId: string;
  format?: string;
  dataBase64: string;
  deviceWidth: number;
  deviceHeight: number;
  timestamp: number;
  url: string;
  title: string;
}

export type ScreencastInput =
  | {
      type: 'mouse';
      eventType: 'mousePressed' | 'mouseReleased' | 'mouseMoved' | 'mouseWheel';
      x: number;
      y: number;
      button?: 'none' | 'left' | 'middle' | 'right';
      clickCount?: number;
      deltaX?: number;
      deltaY?: number;
      modifiers?: number;
    }
  | {
      type: 'key';
      eventType: 'keyDown' | 'keyUp' | 'rawKeyDown' | 'char';
      key: string;
      code?: string;
      text?: string;
      modifiers?: number;
    }
  | { type: 'insertText'; text: string }
  | { type: 'navigate'; url: string }
  | { type: 'reload' }
  | { type: 'history'; delta: number }
  | { type: 'stop' };
