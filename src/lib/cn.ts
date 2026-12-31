import type { ClassValue } from 'clsx';

function group(s: string) {
  if (/^text-/.test(s)) {
    if (/^text-(xs|sm|base|lg|[2-9]?xl|\[(length:[^\]]+\]|[.\d]+(px|rem|em)\]))(\/|$)/.test(s)) return 'size';
    if (!/^text-(left|right|center|justify|start|end|wrap|nowrap|balance|pretty|ellipsis|clip|shadow)/.test(s)) return 'color';
  }
  if (/^bg-(?!clip-|origin-|repeat|no-repeat|cover|contain|auto|center|left|right|top|bottom|fixed|scroll|local|blend-|linear-|radial|conic|\[url)/.test(s)) return 'bg';
  if (/^border($|-)/.test(s)) {
    if (/^border(-[xytrblse])?(-\d+|-\[[.\d]+px\])?$/.test(s)) return s.replace(/-(\d+|\[.*\])$/, '');
    if (!/^border-([xytrblse]-|spacing|collapse|separate|solid|dashed|dotted|double|hidden|none)/.test(s)) return 'bc';
  }
  if (/^(inline-)?(flex|grid|block)$|^(inline|hidden|contents)$/.test(s)) return 'display';
  return /^([pm][xytrbl]?|(?:min-|max-)?[wh]|gap(?:-[xy])?|rounded(?:-[trbl]{1,2})?|flex-(?:row|col)(?=-reverse|$)|flex-(?:wrap|nowrap)|flex|grid-(?:cols|rows|flow)|z)(?:-|$)/.exec(s)?.[1]
    ?.replace(/^flex-(row|col)$/, 'dir').replace(/^flex-nowrap$/, 'flex-wrap');
}

const cache = new Map<string, string>();

export function cn(...inputs: ClassValue[]) {
  const a: string[] = [];
  function add(v: ClassValue) {
    if (!v) return;
    if (Array.isArray(v)) v.forEach(add);
    else if (typeof v === 'object') {
      for (const k in v) if (v[k]) a.push(k);
    } else if (typeof v !== 'boolean') a.push(String(v));
  }
  inputs.forEach(add);
  const key = a.join(" ");
  const hit = cache.get(key);
  if (hit !== undefined) return hit;
  const seen = new Set<string>();
  const result = key.split(/\s+/).reverse().filter(s => {
    const i = s.lastIndexOf(":", s.indexOf("[") >= 0 && s.endsWith("]") ? s.lastIndexOf("[") : s.length) + 1;
    const k = s.slice(0, i) + (/^!|!$/.test(s.slice(i)) ? '!' : '');
    const g = group(s.slice(i).replace(/^!?-?|!$/g, ''));
    if (!g) return !!s;
    if (seen.has(k + g)) return false;
    seen.add(k + g);
    if (/^[mp][xy]?$/.test(g))
      for (const d of g[1] === 'x' ? 'lr' : g[1] === 'y' ? 'tb' : 'xylrtb') seen.add(k + g[0] + d);
    if (g === 'gap') for (const d of ['-x','-y']) seen.add(k + g + d);
    return true;
  }).reverse().join(' ');
  if (cache.size >= 512) cache.clear();
  cache.set(key, result);
  return result;
}
