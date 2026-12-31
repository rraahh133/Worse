import { appearanceBody } from '/assets/appearance.js';
import { renderSettingRow, closeSettingSheet } from '/assets/settings_edit.js';

let root = null;
let api = null;
let seq = 0;

const GROUPS = [
  { id: 'phone', label: 'This phone' },
  { id: 'host', label: 'Desktop' },
  { id: 'conn', label: 'Connection' },
];

const PAGES = [
  { id: 'appearance', title: 'Appearance', icon: 'palette', group: 'phone' },
  { id: 'notifications', title: 'Notifications', icon: 'inbox', group: 'phone' },
  { id: 'general', title: 'General', icon: 'gear', group: 'phone' },
  { id: 'shortcuts', title: 'Shortcuts', icon: 'keyboard', group: 'phone' },
  { id: 'agents', title: 'Agents', icon: 'terminal', group: 'host' },
  { id: 'usage', title: 'Usage', icon: 'clock', group: 'host', nav: 'usage' },
  { id: 'orchestra', title: 'Orchestra', icon: 'network', group: 'host', nav: 'orchestra' },
  { id: 'memory', title: 'Memory', icon: 'brain', group: 'host' },
  { id: 'skill', title: 'Skills', icon: 'zap', group: 'host' },
  { id: 'remote', title: 'Remote', icon: 'smartphone', group: 'conn' },
  { id: 'about', title: 'About', icon: 'info', group: 'conn' },
];

const ICONS = {
  palette: '<circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 0 0 18h1.5a2.5 2.5 0 0 0 0-5h-.5a2 2 0 0 1 0-4h4.5"/><circle cx="8.5" cy="10" r="1" fill="currentColor" stroke="none"/><circle cx="12" cy="7.5" r="1" fill="currentColor" stroke="none"/><circle cx="15.5" cy="10" r="1" fill="currentColor" stroke="none"/>',
  inbox: '<path d="M4 13h4l2 3h4l2-3h4"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/>',
  gear: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09c-.66 0-1.25.4-1.51 1z"/>',
  keyboard: '<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>',
  terminal: '<rect x="3" y="4" width="18" height="16" rx="3"/><path d="m8 10 3 2.5L8 15M13 15h3"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  network: '<circle cx="12" cy="5" r="2.2"/><circle cx="5" cy="19" r="2.2"/><circle cx="19" cy="19" r="2.2"/><path d="M12 7.2V12M12 12l-5.3 5M12 12l5.3 5"/>',
  brain: '<path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z"/><path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z"/>',
  zap: '<path d="M13 2 3 14h9l-1 8 10-12h-9z"/>',
  smartphone: '<rect x="6" y="2" width="12" height="20" rx="2.5"/><path d="M12 18h.01"/>',
  monitor: '<rect x="2" y="4" width="20" height="13" rx="2"/><path d="M8 21h8M12 17v4"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 16v-4M12 8h.01"/>',
  chevron: '<path d="m9 6 6 6-6 6"/>',
  back: '<path d="m15 18-6-6 6-6"/>',
};

function icon(name, className, size = 19) {
  const box = document.createElement('span');
  box.className = className;
  box.setAttribute('aria-hidden', 'true');
  box.innerHTML =
    '<svg viewBox="0 0 24 24" width="' + size + '" height="' + size +
    '" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">' +
    (ICONS[name] || ICONS.gear) + '</svg>';
  return box;
}

/** Kept exported for compatibility; the drawer replaces the old bottom tab capsule. */
export function bottomNav() {
  const empty = document.createElement('div');
  empty.hidden = true;
  return empty;
}

const TONES = new Set(['default', 'accent', 'success', 'warning', 'danger', 'muted', 'info']);
const KINDS = new Set(['row', 'toggle', 'code', 'stat']);
let hashBound = false;
let overviewPending = null;

export function initSettings(node, viewApi) {
  root = node;
  api = viewApi;
  if (!hashBound) {
    hashBound = true;
    window.addEventListener('hashchange', closeSettingSheet);
  }
}

export function showSettings(page) {
  if (!root) return;
  closeSettingSheet();
  seq += 1;
  const token = seq;
  const id = typeof page === 'string' ? page.trim() : '';
  if (id) openPage(id, token);
  else openIndex(token);
}

function text(value) {
  return typeof value === 'string' ? value : value == null ? '' : String(value);
}

function toneOf(value) {
  return TONES.has(value) ? value : 'default';
}

function labelOf(pageId) {
  const hit = PAGES.find((p) => p.id === pageId);
  if (hit) return hit.title;
  const words = pageId.replace(/[-_]+/g, ' ').trim();
  return words ? words.charAt(0).toUpperCase() + words.slice(1) : 'Settings';
}

function themeSummary() {
  const engine = window.HarnessTheme;
  if (!engine) return 'Dark';
  const pref = engine.get();
  if (pref.scheme === 'system') return 'System';
  return pref.scheme === 'light' ? 'Light' : 'Dark';
}

function emptyNote() {
  const box = api.el('div', 'empty-box');
  box.appendChild(icon('monitor', 'empty-box-ico', 22));
  box.appendChild(api.el('p', 'empty-box-title', 'Not available on this phone'));
  box.appendChild(api.el('p', 'empty-box-sub', 'Change this setting in Harness on your computer.'));
  return box;
}

function confirmUnpair() {
  const ov = api.el('div', 'set-dlg-ov');
  const box = api.el('div', 'set-dlg');
  box.setAttribute('role', 'alertdialog');
  box.setAttribute('aria-modal', 'true');
  box.setAttribute('aria-label', 'Unpair this phone');
  box.append(
    api.el('h2', 'set-dlg-title', 'Unpair this phone?'),
    api.el('p', 'set-dlg-sub', 'Your sessions stay on the computer. You can pair again any time.'),
  );
  const acts = api.el('div', 'set-dlg-acts');
  const keep = api.el('button', 'btn', 'Keep it');
  keep.type = 'button';
  keep.addEventListener('click', () => ov.remove());
  const drop = api.el('button', 'btn danger', 'Unpair');
  drop.type = 'button';
  drop.addEventListener('click', () => {
    ov.remove();
    api.disconnectDevice();
  });
  acts.append(keep, drop);
  box.appendChild(acts);
  ov.addEventListener('click', (e) => { if (e.target === ov) ov.remove(); });
  ov.appendChild(box);
  document.body.appendChild(ov);
  keep.focus();
}

function openIndex(token) {
  root.textContent = '';
  const page = api.el('div', 'set-page');

  const head = api.el('header', 'set-head');
  const back = api.el('button', 'icon-btn set-back');
  back.type = 'button';
  back.setAttribute('aria-label', 'Back to home');
  back.appendChild(icon('back', 'set-back-icon', 20));
  back.addEventListener('click', () => api.closeSettings());
  head.append(back, api.el('h1', 'set-title', 'Settings'));
  page.appendChild(head);

  const body = api.el('div', 'set-body');
  const subs = new Map();
  let hostLabelNode = null;

  for (const group of GROUPS) {
    const wrap = api.el('section', 'set-section');
    const lbl = group.id === 'host' && api.host && api.host() ? api.host() : group.label;
    const cap = api.el('p', 'set-caps', lbl);
    if (group.id === 'host') hostLabelNode = cap;
    wrap.appendChild(cap);

    const list = api.el('div', 'set-list');
    for (const entry of PAGES) {
      if (entry.group !== group.id) continue;
      const row = api.el('button', 'set-row');
      row.type = 'button';
      row.dataset.page = entry.id;
      row.appendChild(icon(entry.icon, 'set-glyph', 19));
      row.appendChild(api.el('span', 'set-label', entry.title));
      const initialVal =
        entry.id === 'appearance'
          ? themeSummary()
          : entry.id === 'remote'
            ? (api.relayActive ? 'Encrypted' : 'Direct')
            : '';
      const val = api.el('span', 'set-side', initialVal);
      subs.set(entry.id, val);
      row.appendChild(val);
      row.appendChild(icon('chevron', 'set-chev', 15));
      row.addEventListener('click', () => {
        if (entry.nav === 'orchestra') api.openOrchestra();
        else if (entry.nav === 'usage') api.openUsage();
        else api.openSettings(entry.id);
      });
      list.appendChild(row);
    }
    wrap.appendChild(list);
    body.appendChild(wrap);
  }

  const unpair = api.el('button', 'btn danger set-unpair', 'Unpair this phone');
  unpair.type = 'button';
  unpair.addEventListener('click', confirmUnpair);
  body.appendChild(unpair);

  page.appendChild(body);
  root.appendChild(page);

  if (!overviewPending) overviewPending = loadOverview();
  overviewPending.then((overview) => {
    if (token !== seq || !overview) return;
    const host = text(overview.host).trim();
    if (hostLabelNode && host) hostLabelNode.textContent = host;
    const items = overview.items && typeof overview.items === 'object' ? overview.items : {};
    for (const [pageId, val] of subs) {
      if (pageId === 'appearance') {
        val.textContent = themeSummary();
        continue;
      }
      const shown = text(items[pageId]).trim();
      if (pageId === 'remote') {
        val.textContent = api.relayActive ? 'Encrypted' : (shown || 'Direct');
      } else if (shown) {
        val.textContent = shown;
      }
    }
  });
}

function loadOverview() {
  const pending = (async () => {
    try {
      const data = await api.rpcSoft('settings_overview', {}, null);
      return data && typeof data === 'object' ? data : null;
    } catch (_) {
      return null;
    }
  })().then((data) => {
    if (overviewPending === pending && !data) overviewPending = null;
    return data;
  });
  return pending;
}

async function openPage(pageId, token) {
  root.textContent = '';
  const page = api.el('div', 'set-page');

  const head = api.el('header', 'set-head set-head-page');
  const back = api.el('button', 'icon-btn set-back');
  back.type = 'button';
  back.setAttribute('aria-label', 'Back to Settings');
  back.appendChild(icon('back', 'set-back-icon', 20));
  back.addEventListener('click', () => api.openSettings(''));
  const title = api.el('h1', 'set-title', labelOf(pageId));
  head.append(back, title);
  page.appendChild(head);

  const body = api.el('div', 'set-body');
  if (pageId === 'appearance') {
    body.appendChild(appearanceBody(api));
    page.appendChild(body);
    root.appendChild(page);
    return;
  }
  if (pageId === 'about') {
    const status = await api.getStatus();
    if (token !== seq) return;
    body.appendChild(
      sectionNode({
        title: 'Harness Remote',
        rows: [
          { title: 'Version', value: (status && status.version) || 'Desktop' },
          { title: 'Remote API', value: 'v' + ((status && status.api_version) || 1) },
          { title: 'Connection', value: api.relayActive ? 'Relay, encrypted' : 'Direct' },
        ],
      }),
    );
    page.appendChild(body);
    root.appendChild(page);
    return;
  }

  body.appendChild(api.el('p', 'set-note', 'Loading…'));
  page.appendChild(body);
  root.appendChild(page);

  let data = null;
  try {
    data = await api.rpcSoft('settings_page', { page: pageId }, null);
  } catch (_) {
    data = null;
  }
  if (token !== seq) return;

  body.textContent = '';
  if (!data || typeof data !== 'object') {
    body.appendChild(emptyNote());
    return;
  }

  const heading = text(data.title).trim();
  if (heading) title.textContent = heading;

  const list = Array.isArray(data.sections) ? data.sections : [];
  let written = 0;
  for (const section of list) {
    if (!section || typeof section !== 'object') continue;
    written += 1;
    body.appendChild(sectionNode(section));
  }
  if (pageId === 'remote') {
    const btn = api.el('button', 'btn danger set-unpair', 'Unpair this phone');
    btn.type = 'button';
    btn.addEventListener('click', confirmUnpair);
    body.appendChild(btn);
  }
  if (!written && pageId !== 'remote') body.appendChild(emptyNote());
}

function sectionNode(section) {
  const wrap = api.el('section', 'set-section');
  const heading = text(section.title).trim();
  if (heading) wrap.appendChild(api.el('p', 'set-caps', heading));
  const rows = Array.isArray(section.rows) ? section.rows : [];
  if (!rows.length) {
    wrap.appendChild(emptyNote());
  } else {
    const card = api.el('div', 'set-card');
    const rowCtx = {
      kinds: KINDS,
      toneOf,
      icon,
      onSaved: () => { overviewPending = null; },
    };
    for (const row of rows) {
      if (!row || typeof row !== 'object') continue;
      card.appendChild(renderSettingRow(row, api, rowCtx));
    }
    wrap.appendChild(card);
  }
  const note = text(section.note).trim();
  if (note) wrap.appendChild(api.el('p', 'set-note', note));
  return wrap;
}
