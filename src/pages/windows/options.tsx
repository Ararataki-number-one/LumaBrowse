import React from 'react';
import type { ProfileView } from '../../api/types';
import { PROFILE_COLOR_DOTS } from '../../theme/tokens';

export const WARM_TAG_PALETTE = [
  { bg: '#EFE7D8', text: '#5C4D3C' },
  { bg: '#F4E5CE', text: '#8C4A0B' },
  { bg: '#E6EDE3', text: '#355A3B' },
  { bg: '#F7E7CA', text: '#9A5A0A' },
  { bg: '#EFE4DF', text: '#7C443B' },
  { bg: '#F6E1DC', text: '#9F342A' },
  { bg: '#E7ECE7', text: '#345E52' },
];

export const DEFAULT_COL_WIDTHS: Record<string, number> = {
  code: 188,
  name: 134,
  action: 102,
  kernel: 150,
  note: 140,
  tags: 114,
  project: 78,
  lastUsed: 78,
  other: 88,
};

export const KERNEL_SELECT_OPTIONS = [
  { value: 'chromium', label: 'Chromium' },
  { value: 'camoucat', label: 'Camoucat' },
  { value: 'servo', label: 'Servo (Rust)' },
];

export const COLOR_SELECT_OPTIONS = PROFILE_COLOR_DOTS.filter((c) => c.id > 0).map((c) => ({
  value: String(c.id),
  label: (
    <span className="inline-flex items-center gap-1.5">
      <span className="h-2.5 w-2.5 rounded-full shrink-0" style={{ background: c.hex }} />
      <span>{c.label}</span>
    </span>
  ),
}));

export interface ContextMenuState {
  profile: ProfileView;
  x: number;
  y: number;
}

export interface ContextActionItem {
  key: string;
  label: string;
  icon: React.ReactNode;
  danger?: boolean;
  dividerBefore?: boolean;
  run: () => void | Promise<void>;
}
