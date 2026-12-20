// Custom wallpaper on the phone, like the desktop's Settings → Appearance → Wallpaper: an image, animated
// GIF / WebP or a short video picked from the phone, shown behind every page with Blur and Dim. Stored on
// this phone only (IndexedDB for the file, localStorage for blur/dim); nothing is sent to the desktop.
// Loaded once from index.html; appearance.js imports wallpaperSection() from the same module.

const DB = 'harness-wallpaper';
const STORE = 'files';
const PREF = 'harness.wallpaper';
const MAX_BYTES = 80 * 1024 * 1024;

let url = '';
let current = null;

function prefs() {
  try {
    const p = JSON.parse(localStorage.getItem(PREF) || '{}');
    return { blur: clamp(p.blur, 0, 40, 0), dim: clamp(p.dim, 0, 95, 45) };
  } catch (_) {
    return { blur: 0, dim: 45 };
  }
}

function clamp(v, lo, hi, dflt) {
  const n = Number(v);
  return Number.isFinite(n) ? Math.min(hi, Math.max(lo, Math.round(n))) : dflt;
}

function savePrefs(next) {
  try {
    localStorage.setItem(PREF, JSON.stringify({ ...prefs(), ...next }));
  } catch (_) {}
}

function db() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function tx(mode, run) {
  const conn = await db();
  return new Promise((resolve, reject) => {
    const t = conn.transaction(STORE, mode);
    const req = run(t.objectStore(STORE));
    t.oncomplete = () => { conn.close(); resolve(req && req.result); };
    t.onerror = () => { conn.close(); reject(t.error); };
  });
}

const load = () => tx('readonly', (s) => s.get('current')).catch(() => null);
const store = (rec) => tx('readwrite', (s) => s.put(rec, 'current'));
const drop = () => tx('readwrite', (s) => s.delete('current'));

function layer() {
  let node = document.getElementById('wp-layer');
  if (!node) {
    node = document.createElement('div');
    node.id = 'wp-layer';
    node.setAttribute('aria-hidden', 'true');
    document.body.prepend(node);
  }
  return node;
}

/** Shows `rec` ({blob, type, name}) behind the app, or removes the wallpaper when it is null. */
function show(rec) {
  current = rec;
  if (url) URL.revokeObjectURL(url);
  url = '';
  const root = document.documentElement;
  const node = document.getElementById('wp-layer');
  if (!rec || !rec.blob) {
    if (node) node.remove();
    root.classList.remove('has-wp');
    return;
  }
  url = URL.createObjectURL(rec.blob);
  const box = layer();
  box.textContent = '';
  const isVideo = String(rec.type || '').startsWith('video/');
  const media = document.createElement(isVideo ? 'video' : 'img');
  media.className = 'wp-media';
  if (isVideo) {
    Object.assign(media, { muted: true, loop: true, autoplay: true, playsInline: true });
    media.setAttribute('muted', '');
    media.setAttribute('playsinline', '');
  } else {
    media.alt = '';
    media.decoding = 'async';
  }
  media.src = url;
  const veil = document.createElement('div');
  veil.className = 'wp-veil';
  box.append(media, veil);
  if (isVideo) media.play().catch(() => {});
  root.classList.add('has-wp');
  applyPrefs();
}

function applyPrefs() {
  const p = prefs();
  const root = document.documentElement;
  root.style.setProperty('--wp-blur', p.blur + 'px');
  root.style.setProperty('--wp-dim', String(p.dim / 100));
}

function init() {
  applyPrefs();
  load().then((rec) => { if (rec) show(rec); });
  // 视频壁纸在后台会被系统暂停，回到前台时继续播放。
  document.addEventListener('visibilitychange', () => {
    const v = document.querySelector('#wp-layer video');
    if (v && !document.hidden) v.play().catch(() => {});
  });
}

function pick(accept, done) {
  const input = document.createElement('input');
  input.type = 'file';
  input.accept = accept;
  input.addEventListener('change', async () => {
    const file = input.files && input.files[0];
    if (!file) return;
    if (file.size > MAX_BYTES) return done('Too large (max 80 MB)');
    const rec = { blob: file, type: file.type || '', name: file.name || 'Wallpaper' };
    try {
      await store(rec);
    } catch (_) {
      return done('Could not save on this phone');
    }
    show(rec);
    done('');
  });
  input.click();
}

function slider(api, title, detail, key, max, suffix) {
  const line = api.el('div', 'set-line wp-slider');
  const text = api.el('div', 'set-line-text');
  const head = api.el('p', 'set-line-title');
  const val = api.el('span', 'wp-val');
  head.append(document.createTextNode(title), val);
  text.append(head, api.el('p', 'set-line-detail', detail));
  const range = api.el('input', 'wp-range');
  range.type = 'range';
  range.min = '0';
  range.max = String(max);
  range.value = String(prefs()[key]);
  const paint = () => {
    val.textContent = range.value + suffix;
    range.style.setProperty('--wp-fill', (Number(range.value) / max) * 100 + '%');
  };
  range.addEventListener('input', () => {
    savePrefs({ [key]: Number(range.value) });
    applyPrefs();
    paint();
  });
  paint();
  line.append(text, range);
  return line;
}

/** The "Wallpaper" section of Settings → Appearance. */
export function wallpaperSection(api) {
  const sec = api.el('section', 'set-section');
  sec.appendChild(api.el('p', 'set-caps', 'Wallpaper'));
  const card = api.el('div', 'set-card');
  const row = api.el('div', 'wp-row');
  const thumb = api.el('div', 'wp-thumb');
  const info = api.el('div', 'set-line-text');
  const name = api.el('p', 'set-line-title', 'Wallpaper');
  const note = api.el('p', 'set-line-detail');
  info.append(name, note);
  row.append(thumb, info);
  const acts = api.el('div', 'wp-acts');
  const btn = (label, cls, onClick) => {
    const b = api.el('button', 'wp-btn' + (cls ? ' ' + cls : ''), label);
    b.type = 'button';
    b.addEventListener('click', onClick);
    return b;
  };
  const paint = (err) => {
    thumb.textContent = '';
    thumb.style.backgroundImage = '';
    if (current && url) {
      if (String(current.type).startsWith('video/')) {
        const v = document.createElement('video');
        Object.assign(v, { muted: true, loop: true, autoplay: true, playsInline: true, src: url });
        thumb.appendChild(v);
      } else {
        thumb.style.backgroundImage = 'url("' + url + '")';
      }
    }
    note.textContent = err
      ? err
      : current
        ? current.name
        : 'A photo, GIF or video from this phone behind every page.';
    note.classList.toggle('is-err', Boolean(err));
    acts.textContent = '';
    acts.append(
      btn('Choose photo', 'is-primary', () => pick('image/*', paint)),
      btn('Video', '', () => pick('video/*', paint)),
    );
    if (current) {
      acts.appendChild(btn('Remove', 'is-ghost', async () => {
        await drop().catch(() => {});
        show(null);
        paint();
      }));
    }
  };
  paint();
  card.append(row, acts);
  card.appendChild(slider(api, 'Blur', 'Softens the wallpaper.', 'blur', 40, 'px'));
  card.appendChild(slider(api, 'Dim', 'How much of the theme colour covers the wallpaper.', 'dim', 95, '%'));
  sec.appendChild(card);
  return sec;
}

if (typeof document !== 'undefined') {
  if (document.body) init();
  else document.addEventListener('DOMContentLoaded', init, { once: true });
}
