import { useEffect, useState } from 'react';
import { api } from '../api/client';
import type { ParsedCloudLink, ParsedMediaInfo, TransferRecord } from '../api/types';
import { useRequests } from '../runtime/useRequests';
import { toast } from './ui';
import { delayedPreview } from './delayedPreview';

export function useCloudPreview(delay: number) {
  const [rawText, setRawText] = useState('');
  const [parsedLinks, setParsedLinks] = useState<ParsedCloudLink[]>([]);
  const [parsing, setParsing] = useState(false);
  useEffect(() => {
    const text = rawText.trim();
    setParsedLinks([]);
    setParsing(false);
    if (!text) return;
    return delayedPreview(delay, () => {
      setParsing(true);
      return api.parseCloudLinks(text);
    }, (links) => {
      setParsedLinks(links ?? []);
      setParsing(false);
    }, () => setParsing(false));
  }, [delay, rawText]);
  return { rawText, setRawText, parsedLinks, parsing };
}

// A parsed URL and its chosen format belong to the exact input and profile.
export function useMediaPreview(widget = false, transfers?: TransferRecord[]) {
  const [url, updateUrl] = useState('');
  const [profileId, updateProfile] = useState('0');
  const [parsing, setParsing] = useState(false);
  const [parsed, setParsed] = useState<ParsedMediaInfo | null>(null);
  const [selectedFormat, setSelectedFormat] = useState('best');
  const [error, setError] = useState('');
  const [transferId, trackDownload] = useState('');
  const failed = Boolean(transferId) &&
    transfers?.find((t) => t.id === transferId)?.status === 'failed';
  const mediaError = error || (failed ? '下载失败，请检查网络、登录状态和格式，或更新 yt-dlp 后重试。' : '');

  function clearError() {
    setError('');
    trackDownload('');
  }

  function reportMediaError(reason: unknown, action: string) {
    const message = String(reason);
    if (message.includes('尚未安装')) setError('请先安装 yt-dlp 解析引擎。');
    else if (message.includes('分享文案')) setError('未找到有效的公开链接，请检查分享文案或 BV 号。');
    else if (message.includes('超时')) setError('请求超时，请检查所选环境的网络和代理。');
    else setError(action + '失败，请检查链接、网络和登录状态，或更新 yt-dlp 后重试。');
  }

  const reads = useRequests();

  function reset() {
    clearError();
    reads.invalidate();
    setParsing(false);
    if (parsed) {
      setParsed(null);
      setSelectedFormat('best');
    }
  }

  async function handleParse() {
    clearError();
    const clean = url.trim();
    if (!clean) {
      setError('请先粘贴分享文案、媒体链接或 BV 号。');
      return;
    }
    const current = reads.begin();
    setParsing(true);
    try {
      const info = await api.parseMediaUrl(clean, Number(profileId) || 0);
      if (!current()) return;
      setParsed(info);
      setSelectedFormat(info.formatOptions[0]?.id ?? 'best');
      toast.success((widget ? '解析成功：' : '已解析：') + info.title);
    } catch (error) {
      if (current()) reportMediaError(error, '解析');
    } finally {
      if (current()) setParsing(false);
    }
  }

  return {
    mediaError, setError, reportMediaError, clearError, trackDownload,
    url, profileId, parsing, parsed, selectedFormat, setSelectedFormat, handleParse,
    setUrl(value: string) {
      if (url !== value) reset();
      updateUrl(value);
    },
    setProfileId(value: string) {
      if (profileId !== value) reset();
      updateProfile(value);
    },
  };
}
