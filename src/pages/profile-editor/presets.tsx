import type { FingerprintConfig } from '../../api/types';

export interface ScenePreset {
  id: string;
  label: string;
  os: FingerprintConfig['os'];
  timezone: string;
  languages: string[];
  screenWidth: number;
  screenHeight: number;
  tag: string;
  note: string;
  namePrefix: string;
}

export const SCENE_PRESETS: ScenePreset[] = [
  {
    id: 'amazon',
    label: 'Amazon 跨境店铺',
    os: 'windows',
    timezone: 'America/New_York',
    languages: ['en-US', 'en'],
    screenWidth: 1920,
    screenHeight: 1080,
    tag: 'Amazon',
    note: '跨境电商独立运营环境',
    namePrefix: 'Amazon 店铺',
  },
  {
    id: 'tiktok',
    label: 'TikTok 广告投放',
    os: 'macos',
    timezone: 'America/Los_Angeles',
    languages: ['en-US', 'en'],
    screenWidth: 1440,
    screenHeight: 900,
    tag: 'TikTok',
    note: '美区短视频与广告投放',
    namePrefix: 'TikTok 投放',
  },
  {
    id: 'social',
    label: '社媒独立号',
    os: 'windows',
    timezone: 'Asia/Tokyo',
    languages: ['ja-JP', 'ja', 'en-US'],
    screenWidth: 1920,
    screenHeight: 1080,
    tag: 'Social',
    note: '社媒矩阵独立账号',
    namePrefix: '社媒独立号',
  },
  {
    id: 'anon',
    label: '通用匿名防关联',
    os: 'windows',
    timezone: 'Europe/London',
    languages: ['en-GB', 'en'],
    screenWidth: 1536,
    screenHeight: 864,
    tag: 'Private',
    note: '高隔离匿名浏览环境',
    namePrefix: '隐私窗口',
  },
];
