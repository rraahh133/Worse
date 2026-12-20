// Full-screen document sheet for files and code blocks in the phone chat: slides up from the bottom on
// a spring over a dimmed chat, a top bar with close, the name and a ⋮ menu (Copy, Download, Share, Open
// in app, Wrap long lines), and the text with line numbers. Drag the top bar down to close it.

import { fetchFileBlob, saveFile, openFile, shareFile } from '/assets/media_files.js';

const TEXT_MAX = 2 * 1024 * 1024;
const LINE_MAX = 20000;
const ICON = {
  close: '<path d="M6 6l12 12M18 6 6 18"/>',
  more: '<circle cx="12" cy="5" r="1.6" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.6" fill="currentColor" stroke="none"/><circle cx="12" cy="19" r="1.6" fill="currentColor" stroke="none"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2.2"/><path d="M15.5 8.5V6.7a2.2 2.2 0 0 0-2.2-2.2H6.7a2.2 2.2 0 0 0-2.2 2.2v6.6a2.2 2.2 0 0 0 2.2 2.2h1.8"/>',
  download: '<path d="M12 4v11M7 10.5l5 5 5-5M5 19.5h14"/>',
  share: '<path d="M12 15V4M7.5 8.5 12 4l4.5 4.5M5 13v5.5A1.5 1.5 0 0 0 6.5 20h11a1.5 1.5 0 0 0 1.5-1.5V13"/>',
  open: '<path d="M14 4h6v6M20 4l-9 9M18 14v4.5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6H10"/>',
  wrap: '<path d="M4 6h16M4 12h13a3 3 0 0 1 0 6h-4M15 15.5 12.5 18l2.5 2.5M4 18h5"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
};

let api = null;
let wrapLines = false;

export function initDocView(viewApi) {
  api = viewApi;
  try { wrapLines = localStorage.getItem('harness.docWrap') === 'on'; } catch (_) {}
}

export function svg(name, size = 20) {
  return '<svg viewBox="0 0 24 24" width="' + size + '" height="' + size + '" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' + (ICON[name] || '') + '</svg>';
}

function iconBtn(name, label, onClick) {
  const b = api.el('button', 'dv-icon');
  b.type = 'button';
  b.setAttribute('aria-label', label);
  b.innerHTML = svg(name);
  b.addEventListener('click', onClick);
  return b;
}

/** Text files the sheet can show inline; everything else gets an "Open in app" card. */
export function isTextLike(stat, ext) {
  const mime = String((stat && stat.mime) || '');
  if (/^text\/|json|xml|javascript|yaml|toml|x-sh|sql/.test(mime)) return true;
  return CODE_EXT.has(ext) || ['txt', 'csv', 'md', 'log', 'svg', 'html'].includes(ext);
}

export const CODE_EXT = new Set([
  'py', 'js', 'mjs', 'cjs', 'ts', 'tsx', 'jsx', 'rs', 'go', 'java', 'kt', 'kts', 'c', 'h', 'cpp', 'hpp', 'cc',
  'cs', 'rb', 'php', 'sh', 'bash', 'ps1', 'bat', 'json', 'yaml', 'yml', 'toml', 'ini', 'css', 'scss', 'sql',
  'xml', 'swift', 'dart', 'lua', 'vue', 'svelte', 'slint', 'gradle', 'r', 'pl', 'ex', 'exs', 'zig', 'md',
]);

function linesNode(text) {
  const code = api.el('div', 'dv-code' + (wrapLines ? ' is-wrap' : ''));
  const lines = String(text).replace(/\r\n?/g, '\n').split('\n');
  const shown = lines.length > LINE_MAX ? lines.slice(0, LINE_MAX) : lines;
  const nums = api.el('div', 'dv-nums');
  nums.textContent = shown.map((_, i) => i + 1).join('\n');
  const body = api.el('pre', 'dv-text');
  body.textContent = shown.join('\n');
  code.append(nums, body);
  if (lines.length > LINE_MAX) code.appendChild(api.el('p', 'dv-more', 'Showing the first ' + LINE_MAX + ' lines.'));
  return code;
}

function menu(anchor, items) {
  const ov = api.el('div', 'dv-menu-ov');
  const box = api.el('div', 'dv-menu');
  box.setAttribute('role', 'menu');
  const close = () => {
    box.classList.remove('is-open');
    setTimeout(() => ov.remove(), 160);
  };
  for (const it of items) {
    if (it === '-') { box.appendChild(api.el('hr', 'dv-sep')); continue; }
    const b = api.el('button', 'dv-mi');
    b.type = 'button';
    b.setAttribute('role', 'menuitem');
    b.innerHTML = svg(it.icon, 18);
    b.appendChild(api.el('span', null, it.label));
    if (it.on) b.insertAdjacentHTML('beforeend', '<span class="dv-mi-on">' + svg('check', 16) + '</span>');
    b.addEventListener('click', () => { close(); it.run(); });
    box.appendChild(b);
  }
  ov.addEventListener('click', (e) => { if (e.target === ov) close(); });
  ov.appendChild(box);
  const r = anchor.getBoundingClientRect();
  box.style.top = r.bottom + 6 + 'px';
  box.style.right = Math.max(8, window.innerWidth - r.right) + 'px';
  document.body.appendChild(ov);
  requestAnimationFrame(() => box.classList.add('is-open'));
}

/**
 * Opens the sheet. `opts`: {title, text} for a code block, or {title, item} for a chat file
 * (item = {path, stat}); `copyIcon` puts a copy button in the top bar.
 */
export function openDocSheet(opts) {
  const wrap = api.el('div', 'dv-wrap');
  const dim = api.el('div', 'dv-dim');
  const sheet = api.el('div', 'dv-sheet');
  sheet.setAttribute('role', 'dialog');
  sheet.setAttribute('aria-label', opts.title);
  const top = api.el('header', 'dv-top');
  const body = api.el('div', 'dv-body');
  let text = opts.text != null ? String(opts.text) : null;

  const close = () => {
    sheet.style.transform = '';
    wrap.classList.remove('is-open');
    setTimeout(() => wrap.remove(), 420);
  };
  const copy = () => {
    if (text == null) return api.toast('Nothing to copy yet');
    api.copyText(text);
  };
  const paintBody = () => {
    body.textContent = '';
    if (text != null) body.appendChild(linesNode(text));
  };
  const items = () => {
    const list = [];
    if (text != null) list.push({ icon: 'copy', label: 'Copy', run: copy });
    if (opts.item) {
      list.push({ icon: 'download', label: 'Download', run: () => saveFile(opts.item) });
      list.push({ icon: 'share', label: 'Share', run: () => shareFile(opts.item) });
      list.push('-', { icon: 'open', label: 'Open in app', run: () => openFile(opts.item) });
    }
    if (text != null) {
      list.push('-', {
        icon: 'wrap',
        label: 'Wrap long lines',
        on: wrapLines,
        run: () => {
          wrapLines = !wrapLines;
          try { localStorage.setItem('harness.docWrap', wrapLines ? 'on' : 'off'); } catch (_) {}
          const code = body.querySelector('.dv-code');
          if (code) code.classList.toggle('is-wrap', wrapLines);
        },
      });
    }
    return list;
  };

  const title = api.el('h2', 'dv-title', opts.title);
  const right = api.el('div', 'dv-right');
  if (opts.copyIcon) right.appendChild(iconBtn('copy', 'Copy', copy));
  const more = iconBtn('more', 'More', () => menu(more, items()));
  right.appendChild(more);
  top.append(iconBtn('close', 'Close', close), title, right);
  sheet.append(api.el('span', 'dv-grab'), top, body);
  wrap.append(dim, sheet);
  document.body.appendChild(wrap);
  dim.addEventListener('click', close);
  requestAnimationFrame(() => requestAnimationFrame(() => wrap.classList.add('is-open')));

  if (text != null) {
    paintBody();
  } else if (opts.item) {
    const { item } = opts;
    const ext = String(item.path).split('.').pop().toLowerCase();
    if (isTextLike(item.stat, ext) && Number(item.stat.size) <= TEXT_MAX) {
      body.appendChild(api.el('p', 'dv-loading', 'Loading…'));
      fetchFileBlob(item.path, item.stat)
        .then((blob) => blob.text())
        .then((t) => { text = t; paintBody(); })
        .catch(() => { body.textContent = ''; body.appendChild(api.el('p', 'dv-loading', 'Could not load this file.')); });
    } else {
      const card = api.el('div', 'dv-file');
      card.append(
        api.el('span', 'dv-file-ext', ext.toUpperCase().slice(0, 4) || 'FILE'),
        api.el('p', 'dv-file-name', item.stat.name),
        api.el('p', 'dv-file-sub', opts.sub || ''),
      );
      const open = api.el('button', 'dv-file-open', 'Open in app');
      open.type = 'button';
      open.addEventListener('click', () => openFile(item));
      card.appendChild(open);
      body.appendChild(card);
    }
  }

  // 从顶栏往下拖关闭，和 Claude 应用一样。
  let startY = 0;
  let dy = 0;
  let dragging = false;
  top.addEventListener('pointerdown', (e) => {
    if (e.target.closest('button')) return;
    dragging = true;
    startY = e.clientY;
    dy = 0;
    sheet.classList.add('is-drag');
    top.setPointerCapture(e.pointerId);
  });
  top.addEventListener('pointermove', (e) => {
    if (!dragging) return;
    dy = Math.max(0, e.clientY - startY);
    sheet.style.transform = 'translate3d(0,' + dy + 'px,0)';
    dim.style.opacity = String(Math.max(0, 1 - dy / 400));
  });
  const up = () => {
    if (!dragging) return;
    dragging = false;
    sheet.classList.remove('is-drag');
    dim.style.opacity = '';
    if (dy > 110) close();
    else sheet.style.transform = '';
  };
  top.addEventListener('pointerup', up);
  top.addEventListener('pointercancel', up);
  return close;
}
