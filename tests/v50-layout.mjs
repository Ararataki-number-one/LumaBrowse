// Runs in the actual WebView. Use line fragments, not textContent container
// boxes, so a multi-line label does not collide with its own inline children.
export function inspectLayout({ theme, required }) {
  const issues = new Set();
  const style = el => getComputedStyle(el);
  const boxes = [];
  const pixels = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  const colors = new Map();
  function color(value) {
    if (!colors.has(value)) {
      pixels.clearRect(0, 0, 1, 1);
      pixels.fillStyle = value;
      pixels.fillRect(0, 0, 1, 1);
      colors.set(value, Array.from(pixels.getImageData(0, 0, 1, 1).data, x => x / 255));
    }
    return colors.get(value);
  }
  const over = (fg, bg) => bg.map((c, i) => c + (fg[i] - c) * fg[3]);
  function luminance(rgb) {
    const [r, g, b] = rgb.map(v => v < .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4);
    return .2126 * r + .7152 * g + .0722 * b;
  }
  const backgrounds = new Map();
  function background(el) {
    if (!el) return theme === 'dark' ? [0, 0, 0] : [1, 1, 1];
    if (!backgrounds.has(el)) {
      const fg = color(style(el).backgroundColor);
      backgrounds.set(el, fg[3] === 1 ? fg.slice(0, 3) : over(fg, background(el.parentElement)));
    }
    return backgrounds.get(el);
  }
  const doc = document.documentElement;
  const surface = '[role="dialog"],[data-testid="memory-monitor-popover"],[data-testid="live-ai-viewer-modal"]';
  const badText = /LumaBrowse|\uFFFD|[A-Za-z]:[\\/]Users[\\/]/i;
  if (badText.test(document.body.innerText)) issues.add('Unexpected brand or personal path in visible text');
  if (doc.dataset.theme !== theme) issues.add('Wrong theme: ' + doc.dataset.theme);
  if (innerWidth !== 1440 || innerHeight !== 900 || Math.abs(devicePixelRatio - 2) > .00001)
    issues.add('Wrong viewport: ' + [innerWidth, innerHeight, devicePixelRatio].join('/'));
  if (doc.scrollWidth > innerWidth || document.body.scrollWidth > innerWidth) issues.add('Page overflow');
  for (const id of required) {
    const el = document.querySelector('[data-testid="' + id + '"]');
    const r = el?.getBoundingClientRect();
    if (!r || !r.width || !r.height || r.x < 0 || r.y < 0 || r.right > innerWidth || r.bottom > innerHeight)
      issues.add('Not fully visible: ' + id);
  }
  for (const el of document.querySelectorAll('body *')) {
    if (el.clientWidth && el.scrollWidth > el.clientWidth + 1 && /^(auto|scroll)$/.test(style(el).overflowX))
      issues.add('Horizontal scroll: ' + (el.dataset.testid || el.className));
  }
  const buttons = 'button,[role="button"],[role="switch"],[role="combobox"],input:not([type="hidden"])';
  let contrast = Infinity, textCount = 0;
  function add(el, rect, label, control) {
    const { width, height, left, right } = rect;
    let { top, bottom } = rect;
    if (!width || !height || bottom <= 0 || top >= innerHeight || left >= innerWidth || right <= 0) return;
    const cs = style(el);
    if (cs.visibility !== 'visible') return;
    const parents = [];
    for (let p = el; p; p = p.parentElement) {
      if (Number(style(p).opacity) === 0 || p.inert) return;
      parents.push(p);
    }
    const clipped = [];
    for (const p of parents) {
      const { overflowX, overflowY } = style(p);
      if (overflowX === 'visible' && overflowY === 'visible') continue;
      const bounds = p.getBoundingClientRect();
      if (overflowX !== 'visible' && (left < bounds.left - 1 || right > bounds.right + 1))
        clipped.push('Clipped horizontally: ' + label);
      // Only the visible slice of a scrollable list reaches the outer frame.
      // Still check fixed-height cells *inside* that list for lost content.
      if (overflowY === 'auto' || overflowY === 'scroll') {
        top = Math.max(top, bounds.top);
        bottom = Math.min(bottom, bounds.bottom);
        if (top >= bottom) return;
      }
      if (['hidden', 'clip'].includes(overflowY) && (top < bounds.top - 1 || bottom > bounds.bottom + 1))
        clipped.push('Clipped vertically: ' + label);
    }
    const hit = document.elementFromPoint((left + right) / 2, (top + bottom) / 2);
    // Underlying pages are intentionally covered by popovers and modal backdrops.
    if (!hit) return;
    const layer = el.closest(surface);
    if (!el.contains(hit) && !hit.contains(el) && hit.closest(surface) !== layer) return;
    if (left < -1 || right > innerWidth + 1) issues.add('Outside viewport: ' + label);
    for (const issue of clipped) issues.add(issue);
    for (const box of boxes) {
      if (el.contains(box.el) || box.el.contains(el)) continue;
      const x = Math.min(right, box.right) - Math.max(left, box.left);
      const y = Math.min(bottom, box.bottom) - Math.max(top, box.top);
      if (x <= 1 || y <= 2) continue;
      // A popover can occlude part of an underlying page control.
      if (layer !== box.layer) continue;
      issues.add('Overlap: ' + label + ' / ' + box.label);
    }
    boxes.push({ el, label, left, right, top, bottom, layer });
    if (badText.test(label)) issues.add('Brand/path: ' + label);
    if (control) return;
    textCount++;
    if (el.closest(':disabled,[aria-disabled="true"]')) return;
    const bg = background(el);
    const a = luminance(bg), b = luminance(over(color(cs.color), bg));
    const ratio = (Math.max(a,b) + .05) / (Math.min(a,b) + .05);
    contrast = Math.min(contrast, ratio);
    if (ratio < 4.5) issues.add('Contrast ' + ratio.toFixed(2) + ': ' + label);
  }
  for (const el of document.querySelectorAll(buttons))
    add(el, el.getBoundingClientRect(), el.getAttribute('aria-label') || el.innerText || el.tagName, true);
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  for (let text; (text = walker.nextNode());) {
    if (!text.textContent.trim()) continue;
    range.selectNodeContents(text);
    for (const rect of range.getClientRects()) add(text.parentElement, rect, text.textContent.trim(), false);
  }
  if (textCount < 5) issues.add('No readable screen');
  return { textCount, minContrast: +contrast.toFixed(2), issues: [...issues] };
}
