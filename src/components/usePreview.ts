import { useEffect, useState } from 'react';
import { api } from '../api/client';
import type { ParsedCloudLink, ParsedMediaInfo } from '../api/types';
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
export function useMediaPreview(widget = false) {
  const [url, updateUrl] = useState('');
  const [profileId, updateProfile] = useState('0');
  const [parsing, setParsing] = useState(false);
  const [parsed, setParsed] = useState<ParsedMediaInfo | null>(null);
  const [selectedFormat, setSelectedFormat] = useState('best');
  const reads = useRequests();

  function reset() {
    reads.invalidate();
    setParsing(false);
    if (parsed) {
      setParsed(null);
      setSelectedFormat('best');
    }
  }

  async function handleParse() {
    const clean = url.trim();
    if (!clean) {
      toast.warning('请先粘贴视频或音频链接');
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
      if (current()) toast.error(String(error));
    } finally {
      if (current()) setParsing(false);
    }
  }

  return {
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
