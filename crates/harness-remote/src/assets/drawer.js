// Navigation drawer (318 px), clock-driven glass hero, greeting, step cells, and mascot mark.
import { agentGlyph } from '/assets/avatar.js';
import { openNewChat } from '/assets/newchat.js';

const GLASS_SCHEDULE = [
  [5 * 60 + 40, 'glass_reeded.jpg'],
  [7 * 60, 'glass_frosted.jpg'],
  [8 * 60 + 30, 'glass_hammered.jpg'],
  [10 * 60, 'glass_block.jpg'],
  [12 * 60, 'glass_prism.jpg'],
  [14 * 60, 'glass_fishscale.jpg'],
  [16 * 60, 'glass_bullseye.jpg'],
  [18 * 60 + 20, 'glass_wave.jpg'],
  [20 * 60, 'glass_rain.jpg'],
  [23 * 60 + 50, 'glass_crackle.jpg'],
];

/** Returns `/assets/glass_<pane>.jpg` for the phone's local clock. */
export function glassOfHour(now) {
  const d = now instanceof Date ? now : new Date();
  const mins = d.getHours() * 60 + d.getMinutes();
  let chosen = GLASS_SCHEDULE[GLASS_SCHEDULE.length - 1][1];
  for (const [start, file] of GLASS_SCHEDULE) {
    if (mins >= start) chosen = file;
  }
  return '/assets/' + chosen;
}

/** Greeting matching the phone's local clock. */
export function greetingText(now) {
  const d = now instanceof Date ? now : new Date();
  const h = d.getHours();
  if (h >= 5 && h < 12) return 'Good morning';
  if (h >= 12 && h < 18) return 'Good afternoon';
  if (h >= 18 && h < 22) return 'Good evening';
  return 'Good night';
}

/**
 * Renders real step cells (one cell = one tool step).
 * `tones` is an array of 'mid' | 'run' | 'turn' | 'bad' | 'ok' | 'off'.
 */
export function stepCells(tones, opts = {}) {
  const wrap = document.createElement('span');
  wrap.className = 'cells' + (opts.cls ? ' ' + opts.cls : '');
  wrap.setAttribute('aria-hidden', 'true');
  for (const tone of tones) {
    const c = document.createElement('i');
    c.className = 'cell is-' + (tone || 'off');
    wrap.appendChild(c);
  }
  return wrap;
}

/** Inline Harness mascot SVG with orange collar. */
export function mascotSvg(size = 28) {
  return (
    '<svg viewBox="0 0 512 512" width="' + size + '" height="' + size + '" aria-hidden="true">' +
    '<g transform="translate(36 22) scale(0.86)" stroke="#060708" stroke-width="20" stroke-linejoin="round" stroke-linecap="round">' +
    '<path d="M160 412 C160 480 204 510 256 510 C308 510 352 480 352 412 Z" fill="#ff8f2b"/>' +
    '<path d="M146 262 C124 198 122 112 148 72 C163 48 193 48 208 72 C232 112 234 198 228 262 Z" fill="#f6f1e7"/>' +
    '<path d="M170 246 C158 198 158 132 170 102 C175 90 181 90 186 102 C198 132 204 198 202 246 Z" fill="#ffb596" stroke="none"/>' +
    '<path d="M284 262 C278 212 280 168 292 136 L372 136 C376 178 374 220 366 262 Z" fill="#f6f1e7"/>' +
    '<path d="M308 246 C304 210 306 180 312 160 L348 160 C350 188 348 218 342 246 Z" fill="#ffb596" stroke="none"/>' +
    '<path d="M290 138 C300 96 344 76 392 92 C436 107 462 150 452 196 C446 222 414 226 402 204 C394 180 386 156 372 138 Z" fill="#f6f1e7"/>' +
    '<path d="M256 206 C348 206 406 250 414 320 C422 394 366 458 256 458 C146 458 90 394 98 320 C106 250 164 206 256 206 Z" fill="#f6f1e7"/>' +
    '<path d="M174 322 A23 25 0 0 0 220 322 Z" fill="#15171c" stroke="none"/>' +
    '<path d="M292 322 A23 25 0 0 0 338 322 Z" fill="#15171c" stroke="none"/>' +
    '<path d="M162 320 H232 M280 320 H350" fill="none" stroke-width="16"/>' +
    '<path d="M238 362 H274 L256 383 Z" fill="#ff9a5c" stroke-width="8"/>' +
    '<path d="M256 386 V397 M256 397 C246 409 232 407 226 397 M256 397 C266 409 280 407 286 397" fill="none" stroke-width="11"/>' +
    '<circle cx="256" cy="492" r="16" fill="#f6f1e7" stroke-width="11"/>' +
    '</g></svg>'
  );
}

const ICONS = {
  panel: '<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M9 4v16"/>',
  close: '<path d="M6 6l12 12M18 6 6 18"/>',
  newChat: '<path d="M12 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-7"/><path d="M18.375 2.625a2.12 2.12 0 0 1 3 3L12 15l-4 1 1-4Z"/>',
  home: '<path d="M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z"/>',
  orchestra: '<circle cx="12" cy="5" r="2.2"/><circle cx="5" cy="19" r="2.2"/><circle cx="19" cy="19" r="2.2"/><path d="M12 7.2V12M12 12l-5.3 5M12 12l5.3 5"/>',
  pulls: '<circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="18" r="2.5"/><path d="M6 8.5V21M13 6h3a2 2 0 0 1 2 2v7.5M15 4l-2 2 2 2"/>',
  usage: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  monitor: '<rect x="2" y="4" width="20" height="13" rx="2"/><path d="M8 21h8M12 17v4"/>',
  settings: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09c-.66 0-1.25.4-1.51 1z"/>',
};

function ic(name, size = 19) {
  return (
    '<svg viewBox="0 0 24 24" width="' + size + '" height="' + size +
    '" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
    (ICONS[name] || '') + '</svg>'
  );
}

let host = null;
let api = null;
let isOpen = false;
let closeTimer = 0;
let data = {
  view: 'list',
  sessionId: null,
  sessions: [],
  activity: new Map(),
  steps: new Map(),
  host: '',
  live: false,
};

/** Reusable 44 px top-bar button that opens the navigation drawer. */
export function drawerButton(extraCls) {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'icon-btn dr-trigger' + (extraCls ? ' ' + extraCls : '');
  btn.setAttribute('aria-label', 'Open sidebar');
  btn.innerHTML = ic('panel', 20);
  btn.addEventListener('click', openDrawer);
  return btn;
}

function drawerCellTones(session) {
  const act = data.activity instanceof Map ? data.activity.get(session.id) : null;
  const info = data.steps instanceof Map ? data.steps.get(session.id) : null;
  const needs = Boolean(act && act.needsApproval);
  const running = Boolean((act && act.running) || session.running);
  if (info && Array.isArray(info.tones) && info.tones.length) {
    const filled = info.tones.filter((t) => t !== 'off');
    if (filled.length) {
      const slice = filled.slice(-4);
      while (slice.length < 4) slice.push('off');
      if (needs) {
        const lastIdx = filled.length >= 4 ? 3 : filled.length - 1;
        slice[lastIdx] = 'turn';
      }
      return slice;
    }
  }
  if (needs) return ['turn'];
  if (running) return ['run'];
  return null;
}

function currentProjectSessions() {
  const list = Array.isArray(data.sessions) ? data.sessions : [];
  if (!list.length) return { project: '', items: [] };
  let targetPath = '';
  if (data.sessionId) {
    const cur = list.find((s) => s.id === data.sessionId);
    if (cur && cur.workspacePath) targetPath = cur.workspacePath;
  }
  if (!targetPath) {
    const first = list.find((s) => s.workspacePath);
    if (first) targetPath = first.workspacePath;
  }
  const project = targetPath ? api.baseName(targetPath) : 'Sessions';
  const filtered = targetPath
    ? list.filter((s) => s.workspacePath === targetPath)
    : list;
  return { project, items: filtered.slice(0, 8) };
}

function paint() {
  if (!host || !api) return;
  host.textContent = '';

  const scrim = api.el('div', 'dr-scrim');
  scrim.addEventListener('click', closeDrawer);

  const panel = api.el('aside', 'dr-panel');
  panel.setAttribute('role', 'dialog');
  panel.setAttribute('aria-modal', 'true');
  panel.setAttribute('aria-label', 'Navigation');

  const head = api.el('div', 'dr-head');
  const brand = api.el('span', 'dr-brand');
  brand.innerHTML = mascotSvg(28);
  head.append(brand, api.el('span', 'dr-title', 'Harness'));
  const x = api.el('button', 'icon-btn dr-close');
  x.type = 'button';
  x.setAttribute('aria-label', 'Close sidebar');
  x.innerHTML = ic('close', 20);
  x.addEventListener('click', closeDrawer);
  head.appendChild(x);
  panel.appendChild(head);

  const newBtn = api.el('button', 'dr-new');
  newBtn.type = 'button';
  newBtn.innerHTML = ic('newChat', 18);
  newBtn.appendChild(api.el('span', null, 'New session'));
  newBtn.addEventListener('click', () => {
    closeDrawer();
    openNewChat(api, { workspacePath: '', sessions: data.sessions });
  });
  panel.appendChild(newBtn);

  let approvalCount = 0;
  if (data.activity instanceof Map) {
    for (const act of data.activity.values()) {
      if (act && act.needsApproval) approvalCount += 1;
    }
  }

  const nav = api.el('nav', 'dr-nav');
  nav.setAttribute('aria-label', 'Views');
  const items = [
    { id: 'list', label: 'Home', icon: 'home', badge: approvalCount > 0 ? String(approvalCount) : '', tone: 'turn', go: () => api.closeSettings() },
    { id: 'orchestra', label: 'Orchestra', icon: 'orchestra', badge: '', tone: '', go: () => api.openOrchestra() },
    { id: 'pulls', label: 'Pulls', icon: 'pulls', badge: '', tone: '', go: () => api.openPulls() },
    { id: 'usage', label: 'Usage', icon: 'usage', badge: '', tone: '', go: () => api.openUsage() },
  ];
  for (const item of items) {
    const active = data.view === item.id;
    const row = api.el('button', 'dr-nav-row' + (active ? ' on' : ''));
    row.type = 'button';
    if (active) row.setAttribute('aria-current', 'page');
    row.innerHTML = ic(item.icon, 19);
    row.appendChild(api.el('span', 'dr-nav-lbl', item.label));
    if (item.badge) {
      row.appendChild(api.el('span', 'dr-badge' + (item.tone ? ' is-' + item.tone : ''), item.badge));
    }
    row.addEventListener('click', () => {
      closeDrawer();
      item.go();
    });
    nav.appendChild(row);
  }
  panel.appendChild(nav);

  const { project, items: projSessions } = currentProjectSessions();
  const scroll = api.el('div', 'dr-sessions');
  if (projSessions.length) {
    scroll.appendChild(api.el('p', 'dr-proj', project));
    for (const s of projSessions) {
      const active = data.view === 'session' && data.sessionId === s.id;
      const a = api.el('a', 'dr-sess' + (active ? ' on' : ''));
      a.href = api.sessionHash(s.id);
      a.appendChild(agentGlyph(s.activeAgent, 17));
      a.appendChild(api.el('span', 'dr-sess-title', s.title || api.baseName(s.workspacePath) || 'Untitled'));
      const tones = drawerCellTones(s);
      if (tones) a.appendChild(stepCells(tones, { cls: 'dr-cells' }));
      a.addEventListener('click', () => closeDrawer());
      scroll.appendChild(a);
    }
  }
  panel.appendChild(scroll);

  const foot = api.el('div', 'dr-foot');
  const mon = api.el('span', 'dr-mon');
  mon.innerHTML = ic('monitor', 18);
  const meta = api.el('div', 'dr-foot-meta');
  const hostName = (data.host || '').trim() || 'Desktop';
  const statusText = !data.live
    ? 'No connection'
    : api.relayActive
      ? 'Connected, encrypted'
      : 'Connected';
  meta.append(
    api.el('span', 'dr-host', hostName),
    api.el('span', 'dr-conn' + (data.live ? '' : ' is-off'), statusText),
  );
  const gear = api.el('button', 'icon-btn dr-gear');
  gear.type = 'button';
  gear.setAttribute('aria-label', 'Settings');
  gear.innerHTML = ic('settings', 19);
  gear.addEventListener('click', () => {
    closeDrawer();
    api.openSettings('');
  });
  foot.append(mon, meta, gear);
  panel.appendChild(foot);

  host.append(scrim, panel);
}

export function openDrawer() {
  if (!host || !api) return;
  clearTimeout(closeTimer);
  paint();
  host.hidden = false;
  isOpen = true;
  requestAnimationFrame(() => requestAnimationFrame(() => {
    if (host && isOpen) host.classList.add('is-open');
  }));
}

export function closeDrawer() {
  if (!host || !isOpen) return;
  isOpen = false;
  host.classList.remove('is-open');
  clearTimeout(closeTimer);
  closeTimer = setTimeout(() => {
    if (host && !isOpen) host.hidden = true;
  }, 430);
}

export function updateDrawer(next) {
  data = { ...data, ...(next || {}) };
  if (isOpen) paint();
}

export function initDrawer(node, viewApi) {
  host = node;
  api = viewApi;
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && isOpen) closeDrawer();
  });
  window.addEventListener('hashchange', () => {
    if (isOpen) closeDrawer();
  });
}
