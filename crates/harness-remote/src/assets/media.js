const IMAGE_EXT = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'avif', 'bmp']);
const VIDEO_EXT = new Set(['mp4', 'm4v', 'webm', 'mov']);
const AUDIO_EXT = new Set(['mp3', 'wav', 'ogg', 'm4a']);
const FILE_EXT = new Set([
  'pdf', 'zip', 'tar', 'gz', 'tgz', '7z', 'csv', 'xlsx', 'docx', 'pptx', 'svg', 'apk',
]);
const PATH_RE =
  /(?:[A-Za-z]:\\[^\s"'`<>()[\]{}|]+|\/(?:Users|home|tmp|var|opt|mnt|workspace|app|srv|data|root|private)[^\s"'`<>()[\]{}|]+|(?:[\w.-]+[\\/])+[\w.-]+\.(?:png|jpe?g|gif|webp|avif|bmp|mp4|m4v|webm|mov|mp3|wav|ogg|m4a|pdf|zip|tar|gz|csv|xlsx|docx|pptx|apk))/gi;

const SLICE_BYTES = 6 * 1024 * 1024;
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

function resolvePath(raw, workspacePath) {
  let p = String(raw || '').trim().replace(/^["'`(<]+|["'`>),.;:!?]+$/g, '');
  if (!p || /^https?:\/\//i.test(p) || p.startsWith('data:')) return '';
  const ext = extOf(p);
  if (!IMAGE_EXT.has(ext) && !VIDEO_EXT.has(ext) && !AUDIO_EXT.has(ext) && !FILE_EXT.has(ext)) return '';
  if (/^[A-Za-z]:[\\/]/.test(p) || p.startsWith('/')) return p;
  if (!workspacePath) return '';
  const sep = workspacePath.includes('\\') ? '\\' : '/';
  const base = workspacePath.replace(/[\\/]+$/, '');
  return base + sep + p.replace(/^\.[\\/]/, '').replace(/[\\/]+/g, sep);
}

export function extractMediaPaths(turn, workspacePath) {
  const found = new Set();
  const scan = (text) => {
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
  };
  for (const seg of turn.segments || []) {
    if (seg.type === 'text') scan(seg.text);
  }
  for (const tool of turn.tools ? turn.tools.values() : []) {
    for (const loc of tool.locations || []) {
      const p = resolvePath(loc.path, workspacePath);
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

async function fetchFileBlob(path, stat) {
  const url = '/api/v1/file?path=' + encodeURIComponent(path);
  const size = Number(stat && stat.size) || 0;
  if (!api.relayActive || size <= SLICE_BYTES) {
    const res = await api.apiFetch(url, { credentials: 'same-origin' });
    if (!res.ok) throw new Error('HTTP ' + res.status);
    return res.blob();
  }
  const parts = [];
  let offset = 0;
  while (offset < size) {
    const end = Math.min(size - 1, offset + SLICE_BYTES - 1);
    const res = await api.apiFetch(url, {
      credentials: 'same-origin',
      headers: { range: 'bytes=' + offset + '-' + end },
    });
    if (!res.ok && res.status !== 206) throw new Error('HTTP ' + res.status);
    const buf = await res.arrayBuffer();
    if (!buf.byteLength) break;
    parts.push(buf);
    offset += buf.byteLength;
  }
  return new Blob(parts, { type: (stat && stat.mime) || 'application/octet-stream' });
}

async function mediaUrl(path, stat) {
  if (!api.relayActive) return '/api/v1/file?path=' + encodeURIComponent(path);
  if (blobCache.has(path)) return blobCache.get(path);
  const blob = await fetchFileBlob(path, stat);
  const obj = URL.createObjectURL(blob);
  blobCache.set(path, obj);
  return obj;
}

async function saveFile(item) {
  try {
    const a = document.createElement('a');
    let obj = '';
    if (!api.relayActive) {
      a.href = '/api/v1/file?path=' + encodeURIComponent(item.path) + '&download=1';
    } else {
      const blob = await fetchFileBlob(item.path, item.stat);
      obj = URL.createObjectURL(blob);
      a.href = obj;
    }
    a.download = item.stat.name || 'file';
    document.body.appendChild(a);
    a.click();
    a.remove();
    if (obj) setTimeout(() => URL.revokeObjectURL(obj), 5000);
    api.toast('Saved ' + (item.stat.name || 'file'));
  } catch (err) {
    api.toast('Save failed: ' + (err && err.message ? err.message : 'error'));
  }
}

async function shareFile(item) {
  try {
    const blob = await fetchFileBlob(item.path, item.stat);
    const file = new File([blob], item.stat.name || 'file', { type: item.stat.mime || 'application/octet-stream' });
    if (navigator.share && navigator.canShare && navigator.canShare({ files: [file] })) {
      await navigator.share({ files: [file], title: file.name });
      return;
    }
    if (navigator.share) {
      await navigator.share({ title: file.name, text: item.path });
      return;
    }
  } catch (err) {
    if (err && err.name === 'AbortError') return;
  }
  await saveFile(item);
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

function buildFileRow(item, allItems) {
  const ext = extOf(item.path).toUpperCase() || 'FILE';
  const row = api.el('div', 'md-file-row');
  const badge = api.el('span', 'md-file-badge is-' + (ext === 'PDF' ? 'pdf' : ext === 'ZIP' ? 'zip' : 'other'), ext.slice(0, 4));
  const info = api.el('div', 'md-foot-info');
  info.append(
    api.el('span', 'md-fname', item.stat.name),
    api.el('span', 'md-fsub', fmtSize(item.stat.size)),
  );
  const act = api.el('button', 'md-open-btn', ext === 'PDF' ? 'Open' : 'Save');
  act.type = 'button';
  act.addEventListener('click', () => {
    if (ext === 'PDF') openViewer(allItems, allItems.indexOf(item));
    else saveFile(item);
  });
  row.append(badge, info, act);
  return row;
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
      const box = api.el('div', 'md-card md-files-card');
      for (const f of files) box.appendChild(buildFileRow(f, items));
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
  for (const [cls, lbl, fn] of [['mv-btn is-primary', 'Save', () => saveFile(item)], ['mv-btn', 'Share', () => shareFile(item)], ['mv-btn', 'Copy path', () => api.copyText(item.path)]]) {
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
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && viewerRoot && !viewerRoot.hidden) closeViewer();
  });
}
