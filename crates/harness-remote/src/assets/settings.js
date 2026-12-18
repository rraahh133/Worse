import { appearanceBody } from '/assets/appearance.js';
import { renderSettingRow, closeSettingSheet } from '/assets/settings_edit.js';
import { attachLens } from '/assets/motion.js';

let root = null;
let api = null;
let seq = 0;

const GROUPS = [
  { id: 'prefs', label: 'Preferences' },
  { id: 'team', label: 'Agents & team' },
  { id: 'sys', label: 'Connectivity & system' },
];

const PAGES = [
  { id: 'general', title: 'General', sub: 'Default workspace, composer, display', icon: 'gear', group: 'prefs' },
  { id: 'appearance', title: 'Appearance', sub: 'Theme and accent color', icon: 'palette', group: 'prefs' },
  { id: 'notifications', title: 'Notifications', sub: 'Task and build alerts', icon: 'bell', group: 'prefs' },
  { id: 'shortcuts', title: 'Shortcuts', sub: 'Desktop keyboard bindings', icon: 'keyboard', group: 'prefs' },
  { id: 'agents', title: 'Agents', sub: 'Enabled agents and defaults', icon: 'bot', group: 'team' },
  { id: 'orchestra', title: 'Orchestra', sub: 'Leader, helpers, routing rules', icon: 'network', group: 'team', nav: 'orchestra' },
  { id: 'usage', title: 'Usage', sub: 'Plan limits, cost and tokens', icon: 'usage', group: 'team', nav: 'usage' },
  { id: 'memory', title: 'Memory', sub: 'Workspace memory settings', icon: 'chip', group: 'team' },
  { id: 'skill', title: 'Skills', sub: 'Installed agent skills', icon: 'zap', group: 'team' },
  { id: 'remote', title: 'Remote', sub: 'Connection and paired devices', icon: 'monitor', group: 'sys' },
  { id: 'about', title: 'About', sub: 'Version and API info', icon: 'info', group: 'sys' },
];

const ICONS = {
  monitor: '<rect x="2" y="4" width="20" height="13" rx="2"/><path d="M8 21h8M12 17v4"/>',
  bell: '<path d="M6 9a6 6 0 0 1 12 0c0 6 2.5 7.5 2.5 7.5h-17S6 15 6 9z"/><path d="M10 20a2 2 0 0 0 4 0"/>',
  gear: '<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>',
  palette: '<circle cx="12" cy="12" r="9"/><path d="M12 3v18"/>',
  keyboard: '<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>',
  bot: '<rect x="4" y="8" width="16" height="12" rx="2"/><path d="M12 8V4M9 13v2M15 13v2M2 14h2M20 14h2"/><circle cx="12" cy="3" r="1"/>',
  network: '<circle cx="12" cy="5" r="2.5"/><circle cx="5" cy="19" r="2.5"/><circle cx="19" cy="19" r="2.5"/><path d="M12 7.5V12M12 12l-5.4 4.9M12 12l5.4 4.9"/>',
  chip: '<rect x="5" y="5" width="14" height="14" rx="2"/><rect x="9" y="9" width="6" height="6"/><path d="M9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3"/>',
  zap: '<path d="M13 2 3 14h9l-1 8 10-12h-9z"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 16v-4M12 8h.01"/>',
  chat: '<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/><path d="M8 9h8M8 13h5"/>',
  usage: '<rect x="3" y="12" width="4" height="8" rx="1"/><rect x="10" y="5" width="4" height="15" rx="1"/><rect x="17" y="9" width="4" height="11" rx="1"/>',
  chevron: '<path d="m9 6 6 6-6 6"/>',
  back: '<path d="M19 12H5M12 19l-7-7 7-7"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
};

const SVG_OPEN =
  '<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">';

function icon(name, className) {
  const box = document.createElement('span');
  box.className = className;
  box.setAttribute('aria-hidden', 'true');
  box.innerHTML = SVG_OPEN + (ICONS[name] || ICONS.gear) + '</svg>';
  return box;
}

export function bottomNav(viewApi, active, action) {
  const dock = document.createElement('div');
  dock.className = 'app-dock';
  const nav = document.createElement('nav');
  nav.className = 'app-nav';
  nav.setAttribute('aria-label', 'Main');
  const items = [
    { id: 'chats', label: 'Chats', icon: 'chat', go: () => viewApi.closeSettings() },
    { id: 'orchestra', label: 'Orchestra', icon: 'network', go: () => viewApi.openOrchestra() },
    { id: 'usage', label: 'Usage', icon: 'usage', go: () => viewApi.openUsage() },
    { id: 'settings', label: 'Settings', icon: 'gear', go: () => viewApi.openSettings('') },
  ];
  for (const item of items) {
    const on = item.id === active;
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = on ? 'app-nav-item on' : 'app-nav-item';
    btn.dataset.nav = item.id;
    if (on) btn.setAttribute('aria-current', 'page');
    btn.appendChild(icon(item.icon, 'app-nav-icon'));
    const label = document.createElement('span');
    label.className = 'app-nav-label';
    label.textContent = item.label;
    btn.appendChild(label);
    if (!on) btn.addEventListener('click', item.go);
    nav.appendChild(btn);
  }
  dock.appendChild(nav);
  attachLens(nav, items.findIndex((item) => item.id === active));
  if (action) {
    const fab = document.createElement('button');
    fab.type = 'button';
    fab.className = 'app-fab';
    fab.setAttribute('aria-label', action.title);
    fab.innerHTML =
      action.icon === 'plus'
        ? '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true"><path d="M12 5v14M5 12h14"/></svg>'
        : '<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 20h9"/><path d="M16.4 3.6a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>';
    const label = document.createElement('span');
    label.textContent = action.title;
    fab.appendChild(label);
    fab.addEventListener('click', action.onClick);
    dock.appendChild(fab);
  }
  return dock;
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
  if (!engine) return 'Dark theme';
  const pref = engine.get();
  const scheme = document.documentElement.getAttribute('data-scheme') === 'light' ? 'Light theme' : 'Dark theme';
  const t = engine.themes.find((x) => x.id === pref.theme);
  return scheme + (t ? ' · ' + t.name + ' accent' : '');
}

function emptyNote() {
  const box = api.el('div', 'set-empty-box');
  box.appendChild(icon('monitor', 'set-empty-ico'));
  box.appendChild(api.el('p', 'set-empty-title', "This page isn't available on the phone yet"));
  box.appendChild(api.el('p', 'set-empty-sub', 'Manage this setting on the Harness desktop app.'));
  return box;
}

function openIndex(token) {
  root.textContent = '';
  const page = api.el('div', 'set-page');

  const head = api.el('header', 'set-head');
  head.appendChild(api.el('h1', 'set-title', 'Settings'));
  const pill = api.el('span', 'set-host-pill');
  pill.append(api.el('i', 'set-hdot'), api.el('span', 'set-htxt', 'Live'));
  head.appendChild(pill);
  page.appendChild(head);

  const body = api.el('div', 'set-body');
  const subs = new Map();

  for (const group of GROUPS) {
    const wrap = api.el('section', 'set-section');
    wrap.appendChild(api.el('p', 'set-caps', group.label));
    const card = api.el('div', 'set-card');
    for (const entry of PAGES) {
      if (entry.group !== group.id) continue;
      const row = api.el('button', 'set-row');
      row.type = 'button';
      row.dataset.page = entry.id;
      const tile = icon(entry.icon, 'set-tile is-' + entry.id);
      row.appendChild(tile);
      const lines = api.el('span', 'set-lines');
      lines.appendChild(api.el('span', 'set-label', entry.title));
      const initialSub = entry.id === 'appearance' ? themeSummary() : entry.sub;
      const sub = api.el('span', 'set-value', initialSub);
      subs.set(entry.id, sub);
      lines.appendChild(sub);
      row.appendChild(lines);
      row.appendChild(icon('chevron', 'set-chev'));
      row.addEventListener('click', () => {
        if (entry.nav === 'orchestra') api.openOrchestra();
        else if (entry.nav === 'usage') api.openUsage();
        else api.openSettings(entry.id);
      });
      card.appendChild(row);
    }
    wrap.appendChild(card);
    body.appendChild(wrap);
  }

  page.appendChild(body);
  page.appendChild(bottomNav(api, 'settings'));
  root.appendChild(page);

  if (!overviewPending) overviewPending = loadOverview();
  overviewPending.then((overview) => {
    if (token !== seq || !overview) return;
    const host = text(overview.host).trim().toUpperCase();
    const htxt = pill.querySelector('.set-htxt');
    if (htxt && host) htxt.textContent = host + ' · Live';
    const items = overview.items && typeof overview.items === 'object' ? overview.items : {};
    for (const [pageId, sub] of subs) {
      if (pageId === 'appearance') {
        sub.textContent = themeSummary();
        continue;
      }
      const shown = text(items[pageId]).trim();
      if (pageId === 'remote') {
        const mode = api.relayActive ? 'Relay E2E' : 'Direct';
        sub.textContent = shown ? mode + ' · ' + shown : mode;
      } else if (shown) {
        sub.textContent = shown;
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
  const back = api.el('button', 'set-back');
  back.type = 'button';
  back.setAttribute('aria-label', 'Back to Settings');
  back.appendChild(icon('back', 'set-back-icon'));
  back.addEventListener('click', () => api.openSettings(''));
  head.appendChild(back);
  const titleWrap = api.el('div', 'set-head-col');
  const title = api.el('h1', 'set-title', labelOf(pageId));
  const crumb = api.el('p', 'set-crumb', 'Settings / ' + labelOf(pageId));
  titleWrap.append(title, crumb);
  head.appendChild(titleWrap);
  if (pageId === 'remote') {
    const conn = api.el('span', 'set-conn-pill');
    conn.append(api.el('i', 'set-hdot'), api.el('span', null, 'Connected'));
    head.appendChild(conn);
  }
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
          { title: 'Transport', value: api.relayActive ? 'Cloudflare Relay (E2E)' : 'Direct / Tunnel' },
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
  const subtitle = text(data.subtitle).trim();
  if (subtitle) crumb.textContent = 'Settings / ' + subtitle;

  const list = Array.isArray(data.sections) ? data.sections : [];
  let written = 0;
  for (const section of list) {
    if (!section || typeof section !== 'object') continue;
    written += 1;
    body.appendChild(sectionNode(section));
  }
  if (pageId === 'remote') {
    const btn = api.el('button', 'set-disconnect', 'Disconnect this device');
    btn.type = 'button';
    btn.addEventListener('click', () => api.disconnectDevice());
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
