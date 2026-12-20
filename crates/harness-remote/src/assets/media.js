import { initFileActions, fetchFileBlob, saveFile, openFile, shareFile } from '/assets/media_files.js';
import { initDocView, openDocSheet, svg, CODE_EXT } from '/assets/docview.js';

const IMAGE_EXT = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'avif', 'bmp']);
const VIDEO_EXT = new Set(['mp4', 'm4v', 'webm', 'mov']);
const AUDIO_EXT = new Set(['mp3', 'wav', 'ogg', 'm4a']);
const FILE_EXT = new Set([
  'pdf', 'zip', 'tar', 'gz', 'tgz', '7z', 'rar', 'csv', 'xlsx', 'xls', 'docx', 'doc', 'pptx', 'ppt',
  'odt', 'ods', 'odp', 'rtf', 'epub', 'txt', 'html', 'svg', 'apk',
]);
const PATH_RE =
  /(?:[A-Za-z]:\\[^\s"'`<>()[\]{}|]+|\/(?:Users|home|tmp|var|opt|mnt|workspace|app|srv|data|root|private)[^\s"'`<>()[\]{}|]+|(?:[\w.-]+[\\/])+[\w.-]+\.(?:png|jpe?g|gif|webp|avif|bmp|mp4|m4v|webm|mov|mp3|wav|ogg|m4a|pdf|zip|tar|gz|7z|rar|csv|xlsx?|docx?|pptx?|od[tsp]|rtf|epub|txt|html|apk))/gi;

const CODE_PATH_RE =
  /(?:[A-Za-z]:\\|\/)?(?:[\w.-]+[\\/])*[\w-][\w.-]*\.(?:py|m?js|cjs|tsx?|jsx|rs|go|java|kts?|c|h|cpp|hpp|cc|cs|rb|php|sh|bash|ps1|bat|json|ya?ml|toml|ini|css|scss|sql|xml|swift|dart|lua|vue|svelte|slint|gradle|zig|md)\b/gi;

const statCache = new Map();
const blobCache = new Map();

let api = null;
let viewerRoot = null;
let viewerItems = [];
let viewerIdx = 0;
let zoom = 1;
let pan = { x: 0, y: 0 };

function extOf(path) {
  const clean = String(path || '').replace(/[?#].*$/, '');
  const dot = clean.lastIndexOf('.');
  return dot >= 0 ? clean.slice(dot + 1).toLowerCase() : '';
}

function kindOf(path, mime) {
  const ext = extOf(path);
  const m = String(mime || '').toLowerCase();
  if (m.startsWith('image/') || IMAGE_EXT.has(ext)) return 'image';
  if (m.startsWith('video/') || VIDEO_EXT.has(ext)) return 'video';
  if (m.startsWith('audio/') || AUDIO_EXT.has(ext)) return 'audio';
  return 'file';
}

function fmtSize(bytes) {
  const n = Number(bytes) || 0;
  if (n >= 1024 * 1024) return (n / 1024 / 1024).toFixed(1) + ' MB';
  if (n >= 1024) return Math.round(n / 1024) + ' KB';
  return n + ' B';
}

function resolvePath(raw, workspacePath, allowCode) {
  let p = String(raw || '').trim().replace(/^["'`(<]+|["'`>),.;:!?]+$/g, '');
  if (!p || /^https?:\/\//i.test(p) || p.startsWith('data:')) return '';
  const ext = extOf(p);
  const known = IMAGE_EXT.has(ext) || VIDEO_EXT.has(ext) || AUDIO_EXT.has(ext) || FILE_EXT.has(ext);
  if (!known && !(allowCode && CODE_EXT.has(ext))) return '';
  if (/^[A-Za-z]:[\\/]/.test(p) || p.startsWith('/')) return p;
  if (!workspacePath) return '';
  const sep = workspacePath.includes('\\') ? '\\' : '/';
  const base = workspacePath.replace(/[\\/]+$/, '');
  return base + sep + p.replace(/^\.[\\/]/, '').replace(/[\\/]+/g, sep);
}

export function extractMediaPaths(turn, workspacePath) {
  const found = new Set();
  const mentioned = new Set();
  const scan = (text, allowCode) => {
    if (!text) return;
    const str = String(text);
    for (const m of str.matchAll(/!\[[^\]\n]*\]\(([^)\n]+)\)/g)) {
      const p = resolvePath(m[1], workspacePath);
      if (p) found.add(p);
    }
    for (const m of str.matchAll(PATH_RE)) {
      const p = resolvePath(m[0], workspacePath);
      if (p) found.add(p);
    }
    if (!allowCode) return;
    for (const m of str.matchAll(CODE_PATH_RE)) {
      const raw = m[0];
      if (/[\\/]/.test(raw)) {
        const p = resolvePath(raw, workspacePath, true);
        if (p) found.add(p);
      }
      mentioned.add(raw.split(/[\\/]/).pop().toLowerCase());
    }
  };
  for (const seg of turn.segments || []) {
    if (seg.type === 'text') scan(seg.text, true);
  }
  for (const tool of turn.tools ? turn.tools.values() : []) {
    for (const loc of tool.locations || []) {
      // 代码文件只有在回复里提到它的名字时才显示成卡片，避免每次编辑的文件都刷屏。
      const base = String(loc.path || '').split(/[\\/]/).pop().toLowerCase();
      const p = resolvePath(loc.path, workspacePath, mentioned.has(base));
      if (p) found.add(p);
    }
    for (const item of tool.content || []) {
      if (item.type === 'text') scan(item.text);
    }
    if (tool.rawOutput) scan(tool.rawOutput);
  }
  return [...found].slice(0, 8);
}

export function clearMediaCache() {
  for (const url of blobCache.values()) {
    try { URL.revokeObjectURL(url); } catch (_) {}
  }
  blobCache.clear();
}

async function fetchStat(path) {
  if (statCache.has(path)) return statCache.get(path);
  const promise = (async () => {
    try {
      const res = await api.apiFetch('/api/v1/file?path=' + encodeURIComponent(path) + '&stat=1', {
        credentials: 'same-origin',
        cache: 'no-store',
      });
      if (!res.ok) return null;
      const data = await res.json();
      return data && data.ok ? data : null;
    } catch (_) {
      return null;
    }
  })();
  statCache.set(path, promise);
  return promise;
}

async function mediaUrl(path, stat) {
  if (!api.relayActive) return '/api/v1/file?path=' + encodeURIComponent(path);
  if (blobCache.has(path)) return blobCache.get(path);
  const blob = await fetchFileBlob(path, stat);
  const obj = URL.createObjectURL(blob);
  blobCache.set(path, obj);
  return obj;
}

function buildImageCard(item, allItems) {
  const card = api.el('div', 'md-card md-img-card');
  const head = api.el('div', 'md-card-head');
  const dims = api.el('span', 'md-meta-mono', extOf(item.path).toUpperCase());
  const zoomBtn = api.el('button', 'md-zoom-pill', 'Zoom');
  zoomBtn.type = 'button';
  zoomBtn.addEventListener('click', () => openViewer(allItems, allItems.indexOf(item)));
  head.append(dims, zoomBtn);
  card.appendChild(head);

  const stage = api.el('div', 'md-img-stage');
  const img = api.el('img', 'md-img');
  img.alt = item.stat.name || '';
  img.loading = 'lazy';
  img.addEventListener('load', () => {
    item.dims = img.naturalWidth + '×' + img.naturalHeight;
    dims.textContent = extOf(item.path).toUpperCase() + ' · ' + item.dims;
  });
  stage.appendChild(img);
  stage.addEventListener('click', () => openViewer(allItems, allItems.indexOf(item)));
  card.appendChild(stage);

  mediaUrl(item.path, item.stat).then((u) => { img.src = u; }).catch(() => { card.remove(); });

  const foot = api.el('div', 'md-card-foot');
  const info = api.el('div', 'md-foot-info');
  info.append(
    api.el('span', 'md-fname', item.stat.name),
    api.el('span', 'md-fsub', fmtSize(item.stat.size) + ' · Tap to view full screen'),
  );
  const save = api.el('button', 'md-save-btn', 'Save');
  save.type = 'button';
  save.addEventListener('click', (e) => { e.stopPropagation(); saveFile(item); });
  foot.append(info, save);
  card.appendChild(foot);
  return card;
}

function buildVideoCard(item, allItems) {
  const card = api.el('div', 'md-card md-vid-card');
  const stage = api.el('div', 'md-vid-stage');
  const vid = api.el('video', 'md-vid');
  vid.controls = true;
  vid.playsInline = true;
  vid.preload = 'metadata';
  stage.appendChild(vid);
  card.appendChild(stage);

  mediaUrl(item.path, item.stat).then((u) => { vid.src = u; }).catch(() => { card.remove(); });

  const foot = api.el('div', 'md-card-foot');
  const info = api.el('div', 'md-foot-info');
  info.append(
    api.el('span', 'md-fname', item.stat.name),
    api.el('span', 'md-fsub', fmtSize(item.stat.size) + ' · ' + extOf(item.path).toUpperCase()),
  );
  const full = api.el('button', 'md-link-btn', 'Full screen');
  full.type = 'button';
  full.addEventListener('click', () => openViewer(allItems, allItems.indexOf(item)));
  foot.append(info, full);
  card.appendChild(foot);
  return card;
}

const KIND_LABEL = { pdf: 'PDF document', zip: 'Archive', '7z': 'Archive', rar: 'Archive', tar: 'Archive', gz: 'Archive',
  tgz: 'Archive', csv: 'Spreadsheet', xlsx: 'Spreadsheet', xls: 'Spreadsheet', ods: 'Spreadsheet', docx: 'Document',
  doc: 'Document', odt: 'Document', rtf: 'Document', txt: 'Text', md: 'Markdown', pptx: 'Presentation', ppt: 'Presentation',
  odp: 'Presentation', epub: 'Book', html: 'Web page', svg: 'Image', apk: 'Android app', mp3: 'Audio', wav: 'Audio',
  ogg: 'Audio', m4a: 'Audio' };

/** Claude-style file card: icon tile, name, "Code · PY · 23 B", share button; tap opens the sheet. */
function buildFileRow(item) {
  const ext = extOf(item.path);
  const EXT = ext.toUpperCase() || 'FILE';
  const isCode = CODE_EXT.has(ext) && ext !== 'md';
  const kind = isCode ? 'Code' : KIND_LABEL[ext] || 'File';
  const sub = [kind, EXT, fmtSize(item.stat.size)].join(' · ');
  const card = api.el('div', 'md-doc-card');
  card.setAttribute('role', 'button');
  card.tabIndex = 0;
  const tile = api.el('span', 'md-doc-tile' + (ext === 'pdf' ? ' is-pdf' : ext === 'zip' || ext === 'rar' || ext === '7z' ? ' is-zip' : ''));
  if (isCode) tile.innerHTML = '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m8.5 8-4 4 4 4M15.5 8l4 4-4 4"/></svg>';
  else tile.textContent = EXT.slice(0, 4);
  const text = api.el('div', 'md-doc-text');
  const name = String(item.stat.name || '');
  const dot = name.lastIndexOf('.');
  text.append(api.el('span', 'md-doc-name', dot > 0 ? name.slice(0, dot) : name), api.el('span', 'md-doc-sub', sub));
  // 修复：手机 App 里文件点了没反应（WebView 不支持下载）；现在点卡片打开文件页，右侧按钮直接分享。
  const share = api.el('button', 'md-doc-share');
  share.type = 'button';
  share.setAttribute('aria-label', 'Share ' + name);
  share.innerHTML = svg('share', 20);
  share.addEventListener('click', (e) => { e.stopPropagation(); shareFile(item); });
  const open = () => openDocSheet({ title: name, item, sub });
  card.addEventListener('click', open);
  card.addEventListener('keydown', (e) => { if (e.key === 'Enter') open(); });
  card.append(tile, text, share);
  return card;
}

export function mediaGalleryNode(paths) {
  const wrap = api.el('div', 'md-gallery');
  if (!paths || !paths.length) return wrap;
  Promise.all(paths.map(async (path) => ({ path, stat: await fetchStat(path) }))).then((results) => {
    const items = results.filter((r) => r.stat).map((r) => ({ ...r, kind: kindOf(r.path, r.stat.mime), dims: '' }));
    if (!items.length) return;
    wrap.textContent = '';
    const files = [];
    for (const item of items) {
      if (item.kind === 'image') wrap.appendChild(buildImageCard(item, items));
      else if (item.kind === 'video') wrap.appendChild(buildVideoCard(item, items));
      else files.push(item);
    }
    if (files.length) {
      const box = api.el('div', 'md-docs');
      for (const f of files) box.appendChild(buildFileRow(f));
      wrap.appendChild(box);
    }
  });
  return wrap;
}

function paintViewer() {
  if (!viewerRoot || !viewerItems.length) return;
  const item = viewerItems[viewerIdx];
  zoom = 1;
  pan = { x: 0, y: 0 };
  viewerRoot.textContent = '';

  const top = api.el('header', 'mv-top');
  const closeBtn = api.el('button', 'mv-close');
  closeBtn.type = 'button';
  closeBtn.setAttribute('aria-label', 'Close viewer');
  closeBtn.innerHTML = '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M6 6l12 12M18 6 6 18"/></svg>';
  closeBtn.addEventListener('click', closeViewer);

  const meta = api.el('div', 'mv-meta');
  meta.appendChild(api.el('div', 'mv-name', item.stat.name));
  const subParts = [item.dims, fmtSize(item.stat.size)];
  if (viewerItems.length > 1) subParts.push((viewerIdx + 1) + ' of ' + viewerItems.length);
  meta.appendChild(api.el('div', 'mv-sub', subParts.filter(Boolean).join(' · ')));

  const zoomBtn = api.el('button', 'mv-zoom', '1.0x');
  zoomBtn.type = 'button';
  zoomBtn.hidden = item.kind !== 'image';
  top.append(closeBtn, meta, zoomBtn);
  viewerRoot.appendChild(top);

  const stage = api.el('div', 'mv-stage');
  let mediaEl = null;
  const applyTransform = () => {
    if (!mediaEl) return;
    mediaEl.style.transform = `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`;
    zoomBtn.textContent = zoom.toFixed(1) + 'x';
  };
  zoomBtn.addEventListener('click', () => {
    zoom = zoom > 1.2 ? 1 : 2;
    pan = { x: 0, y: 0 };
    applyTransform();
  });

  if (item.kind === 'image') {
    mediaEl = api.el('img', 'mv-img');
    mediaEl.alt = item.stat.name;
    let lastTap = 0;
    let drag = null;
    stage.addEventListener('click', () => {
      const now = Date.now();
      if (now - lastTap < 300) { zoom = zoom > 1.2 ? 1 : 2; pan = { x: 0, y: 0 }; applyTransform(); }
      lastTap = now;
    });
    stage.addEventListener('pointerdown', (e) => { if (zoom > 1) drag = { x: e.clientX - pan.x, y: e.clientY - pan.y }; });
    stage.addEventListener('pointermove', (e) => { if (drag) { pan.x = e.clientX - drag.x; pan.y = e.clientY - drag.y; applyTransform(); } });
    stage.addEventListener('pointerup', () => { drag = null; });
    stage.appendChild(mediaEl);
    mediaUrl(item.path, item.stat).then((u) => { mediaEl.src = u; }).catch(() => api.toast('Could not load image'));
  } else if (item.kind === 'video') {
    const vid = api.el('video', 'mv-vid');
    vid.controls = true; vid.autoplay = true; vid.playsInline = true;
    stage.appendChild(vid);
    mediaUrl(item.path, item.stat).then((u) => { vid.src = u; }).catch(() => api.toast('Could not load video'));
  } else {
    const box = api.el('div', 'mv-file-preview');
    box.append(api.el('span', 'mv-file-ext', extOf(item.path).toUpperCase() || 'FILE'), api.el('p', 'mv-file-title', item.stat.name), api.el('p', 'mv-file-size', fmtSize(item.stat.size)));
    stage.appendChild(box);
  }
  viewerRoot.appendChild(stage);
  if (item.kind === 'image') viewerRoot.appendChild(api.el('p', 'mv-hint', 'Double-tap or use zoom button to toggle 2.0x'));
  if (viewerItems.length > 1) {
    const strip = api.el('div', 'mv-strip');
    viewerItems.forEach((it, idx) => {
      const b = api.el('button', 'mv-thumb' + (idx === viewerIdx ? ' on' : ''), extOf(it.path).toUpperCase() || 'FILE');
      b.type = 'button';
      b.addEventListener('click', () => { viewerIdx = idx; paintViewer(); });
      strip.appendChild(b);
    });
    viewerRoot.appendChild(strip);
  }
  const bar = api.el('div', 'mv-bar');
  const actions = [['mv-btn is-primary', 'Save', () => saveFile(item)], ['mv-btn', 'Share', () => shareFile(item)], ['mv-btn', 'Copy path', () => api.copyText(item.path)]];
  if (item.kind !== 'image' && item.kind !== 'video') actions.unshift(['mv-btn is-primary', 'Open', () => openFile(item)]);
  for (const [cls, lbl, fn] of actions) {
    const b = api.el('button', cls, lbl);
    b.type = 'button';
    b.addEventListener('click', fn);
    bar.appendChild(b);
  }
  viewerRoot.appendChild(bar);
}

export function openViewer(items, index) {
  if (!viewerRoot || !items || !items.length) return;
  viewerItems = items;
  viewerIdx = Math.max(0, Math.min(items.length - 1, index || 0));
  viewerRoot.hidden = false;
  paintViewer();
}

export function closeViewer() {
  if (!viewerRoot) return;
  viewerRoot.hidden = true;
  viewerRoot.textContent = '';
  viewerItems = [];
}

export function initMedia(node, viewApi) {
  viewerRoot = node;
  api = viewApi;
  initFileActions(viewApi);
  initDocView(viewApi);
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && viewerRoot && !viewerRoot.hidden) closeViewer();
  });
}
