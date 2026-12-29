export type WorkbenchPluginCategory = 'media' | 'cloud' | 'tool';

export type WorkbenchPluginKind = 'builtin' | 'web_tool' | 'local_manifest';

export type TransferSource = 'video' | 'cloud';

export type TransferStatus = 'queued' | 'running' | 'completed' | 'failed' | 'cancelled';

export interface WorkbenchPlugin {
  id: string;
  name: string;
  version: string;
  description: string;
  category: WorkbenchPluginCategory | string;
  kind: WorkbenchPluginKind | string;
  icon: string;
  author: string;
  permissions: string[];
  entryUrl: string;
  defaultProfileId: number;
  manifestDir: string;
  installedAt: number;
}

export interface WorkbenchPluginView extends WorkbenchPlugin {
  enabled: boolean;
  pinned: boolean;
  builtin: boolean;
}

export interface CustomWebPluginInput {
  id?: string;
  name: string;
  description: string;
  category?: string;
  icon?: string;
  entryUrl: string;
  defaultProfileId?: number;
  pinToSidebar?: boolean;
}

export interface ToolStatus {
  installed: boolean;
  path: string;
  version: string;
  managed: boolean;
}

export interface MediaEngineStatus {
  installed: boolean;
  path: string;
  version: string;
  managed: boolean;
  downloadDir: string;
  installing: boolean;
  ytDlp: ToolStatus;
  ffmpeg: ToolStatus;
  node: ToolStatus;
}

export interface MediaFormatOption {
  id: string;
  label: string;
  formatSpec: string;
  ext: string;
  resolution: string;
  filesizeBytes: number | null;
  audioOnly: boolean;
  withSubtitles: boolean;
}

export interface ParsedMediaInfo {
  url: string;
  title: string;
  uploader: string;
  extractor: string;
  durationSecs: number | null;
  thumbnail: string;
  webpageUrl: string;
  hasSubtitles: boolean;
  subtitleLangs: string[];
  formatOptions: MediaFormatOption[];
}

export interface MediaDownloadInput {
  url: string;
  title?: string;
  profileId: number;
  formatId: string;
  qualityLabel?: string;
  subtitles?: boolean;
  saveDir?: string;
}

export interface CloudWorkspaceDef {
  providerId: string;
  name: string;
  homeUrl: string;
  accent: string;
  desc: string;
}

export interface ParsedCloudLink {
  id: string;
  rawSnippet: string;
  providerId: string;
  providerName: string;
  cleanUrl: string;
  extractCode: string;
  linkKind: 'cloud_share' | 'direct_http' | 'magnet' | string;
  supportsDirectDownload: boolean;
  homeUrl: string;
}

export interface DirectLinkProbe {
  url: string;
  ok: boolean;
  status: number;
  fileName: string;
  contentLength: number | null;
  contentType: string;
  supportsRange: boolean;
  error: string;
}

export interface CloudBookmark {
  id: string;
  title: string;
  providerId: string;
  providerName: string;
  cleanUrl: string;
  extractCode: string;
  note: string;
  tags: string[];
  profileId: number;
  createdAt: number;
}

export interface DirectDownloadInput {
  url: string;
  title?: string;
  fileName?: string;
  profileId: number;
  referer?: string;
  userAgent?: string;
  saveDir?: string;
}

export interface TransferRecord {
  id: string;
  source: TransferSource | string;
  title: string;
  url: string;
  profileId: number;
  profileName: string;
  syncUuid?: string;
  quality: string;
  formatId: string;
  subtitles: boolean;
  fileName: string;
  referer: string;
  saveDir: string;
  outputPath: string;
  status: TransferStatus | string;
  percent: number;
  downloadedBytes: number;
  totalBytes: number | null;
  speedBytesPerSec: number;
  speedText: string;
  etaText: string;
  error: string;
  createdAt: number;
  updatedAt: number;
}

export interface WorkbenchOverview {
  plugins: WorkbenchPluginView[];
  downloadDir: string;
  cloudWorkspaces: CloudWorkspaceDef[];
  cloudBookmarks: CloudBookmark[];
  cloudDriveProfiles: Record<string, number>;
  transfers: TransferRecord[];
  mediaEngine: MediaEngineStatus;
  canvasLayout?: unknown;
}

export interface WorkbenchToolProgressEvent {
  tool: string;
  percent: number;
  downloadedBytes: number;
  totalBytes: number | null;
  speedBytesPerSec: number;
  stage: string;
  done: boolean;
  cancelled: boolean;
  error: string;
}
