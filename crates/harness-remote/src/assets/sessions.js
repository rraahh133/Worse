import { bottomNav } from '/assets/settings.js';
import { agentAvatar } from '/assets/avatar.js';
import { openNewChat } from '/assets/newchat.js';

let root = null;
let api = null;
let listNode = null;
let connDot = null;
let connText = null;
let searchInput = null;
let tabsNode = null;

let model = { sessions: [], groups: [], activity: new Map(), subCounts: new Map(), statusText: '', live: false, remote: null, host: '' };
let query = '';
let filter = { kind: 'all', value: '' };
let tabsKey = '';

const PR_ICON =
  '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="6" cy="6" r="3"/><circle cx="18" cy="18" r="3"/><path d="M6 9v12M13 6h3a2 2 0 0 1 2 2v7M15 4l-2 2 2 2"/></svg>';

function projectLabel(session) {
  const name = api.baseName(session.workspacePath);
  return name || 'Other';
}

function actOf(session) {
  const live = model.activity instanceof Map ? model.activity.get(session.id) : null;
  return {
    running: Boolean((live && live.running) || session.running),
    needsApproval: Boolean(live && live.needsApproval),
    queued: Number((live && live.queued) || 0),
    subs: Number((model.subCounts instanceof Map && model.subCounts.get(session.id)) || 0),
  };
}

function fmtShortWhen(ms) {
  if (!ms) return '';
  const diff = Math.max(0, Date.now() - ms);
  const mins = Math.floor(diff / 60000);
  if (mins < 1) return 'now';
  if (mins < 60) return mins + 'm';
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return hrs + 'h';
  const days = Math.floor(hrs / 24);
  if (days < 30) return days + 'd';
  return api.fmtWhen(ms);
}

function matches(session) {
  const act = actOf(session);
  if (filter.kind === 'project' && projectLabel(session) !== filter.value) return false;
  if (filter.kind === 'running' && !act.running && !act.needsApproval) return false;
  if (!query) return true;
  const hay = [session.title, session.workspacePath, api.agentName(session.activeAgent)]
    .join('\n')
    .toLowerCase();
  return hay.includes(query);
}

function row(session) {
  const act = actOf(session);
  const a = api.el('a', 'sx-row' + (session.unread ? ' is-unread' : ''));
  a.href = api.sessionHash(session.id);
  a.appendChild(agentAvatar(session.activeAgent, api.agentName(session.activeAgent)));

  const main = api.el('span', 'sx-main');
  const top = api.el('span', 'sx-row-top');
  top.appendChild(
    api.el('span', 'sx-title', session.title || projectLabel(session) || 'Untitled'),
  );
  const metaR = api.el('span', 'sx-row-time');
  if (session.unread) metaR.appendChild(api.el('i', 'sx-unread-dot'));
  metaR.appendChild(api.el('span', 'sx-when', fmtShortWhen(session.updatedAt)));
  top.appendChild(metaR);
  main.appendChild(top);

  const sub = api.el('span', 'sx-subline');
  const parts = [projectLabel(session), api.agentName(session.activeAgent)];
  const hasBadges = act.running || act.needsApproval || act.queued > 0 || act.subs > 0;
  if (!hasBadges && session.turnCount > 0) {
    parts.push(session.turnCount + (session.turnCount === 1 ? ' turn' : ' turns'));
  }
  sub.appendChild(api.el('span', 'sx-sub', parts.filter(Boolean).join(' · ')));

  if (act.needsApproval) {
    const p = api.el('span', 'sx-pill is-warn');
    p.append(api.el('i', 'sx-pdot'), api.el('span', null, 'Approval'));
    sub.appendChild(p);
  } else if (act.running) {
    const p = api.el('span', 'sx-pill is-run');
    p.append(api.el('i', 'sx-pdot'), api.el('span', null, 'Running'));
    sub.appendChild(p);
  }
  if (act.queued > 0) {
    sub.appendChild(api.el('span', 'sx-pill is-q', act.queued + ' queued'));
  }
  if (act.subs > 0) {
    sub.appendChild(api.el('span', 'sx-pill is-subs', act.subs + (act.subs === 1 ? ' sub' : ' subs')));
  }
  main.appendChild(sub);
  a.appendChild(main);

  const li = api.el('li');
  li.appendChild(a);
  return li;
}

// 修复：重新设计后项目分类变成了顶部筛选标签，来回切换很麻烦；恢复为列表里按项目分组（可折叠，带新建按钮）。
const collapsed = new Set();
const PLUS =
  '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true"><path d="M12 5v14M5 12h14"/></svg>';

const GROUP_COLORS = {
  gray: '#8b8f98', red: '#f06a6a', orange: '#f0a05a', yellow: '#e8c95a',
  green: '#5fcf8a', blue: '#5aa8f0', purple: '#b07af0',
};

function groupSessions(sessions) {
  const byNewest = (a, b) => (b.updatedAt || 0) - (a.updatedAt || 0);
  const pinned = sessions.filter((s) => s.pinned).sort(byNewest);
  const groups = [];
  if (pinned.length) groups.push({ key: null, label: 'Pinned', path: '', sessions: pinned });
  // 侧边栏分组（桌面上建的组）排在项目前面，按桌面的顺序；空组也显示，和电脑一致。
  const known = Array.isArray(model.groups) ? [...model.groups] : [];
  known.sort((a, b) => (a.position || 0) - (b.position || 0));
  const ids = new Set(known.map((g) => g.id));
  for (const g of known) {
    const items = sessions.filter((s) => !s.pinned && s.groupId === g.id).sort(byNewest);
    if (!items.length && query) continue;
    groups.push({ key: 'g:' + g.id, label: g.name || 'Group', path: '', color: GROUP_COLORS[g.color] || GROUP_COLORS.gray, sessions: items });
  }
  const folders = new Map();
  for (const session of sessions) {
    if (session.pinned || (session.groupId && ids.has(session.groupId))) continue;
    const key = session.workspacePath || '';
    if (!folders.has(key)) folders.set(key, []);
    folders.get(key).push(session);
  }
  for (const items of folders.values()) items.sort(byNewest);
  const ordered = [...folders.entries()].sort((a, b) => {
    if (!a[0] !== !b[0]) return a[0] ? -1 : 1;
    return byNewest(a[1][0], b[1][0]);
  });
  for (const [key, items] of ordered) {
    groups.push({ key, label: projectLabel(items[0]), path: key, sessions: items });
  }
  return groups;
}

function sectionNode(group) {
  const wrap = api.el('section', 'sx-group');
  const pinned = group.key === null;
  const closed = !pinned && !query && collapsed.has(group.key);
  const bar = api.el('div', 'sx-sec-bar');
  const head = api.el(pinned ? 'div' : 'button', 'sx-sec');
  if (!pinned) {
    head.type = 'button';
    head.setAttribute('aria-expanded', closed ? 'false' : 'true');
    head.addEventListener('click', () => {
      if (collapsed.has(group.key)) collapsed.delete(group.key);
      else collapsed.add(group.key);
      paint();
    });
  }
  if (group.color) {
    const dot = api.el('i', 'sx-gdot');
    dot.style.background = group.color;
    head.appendChild(dot);
  }
  head.appendChild(api.el('span', 'sx-cap', group.label));
  head.appendChild(api.el('span', 'sx-count', String(group.sessions.length)));
  if (!pinned) head.appendChild(api.el('span', 'sx-chev' + (closed ? ' is-closed' : ''), '›'));
  bar.appendChild(head);
  if (!pinned && group.path) {
    const add = api.el('button', 'sx-sec-add');
    add.type = 'button';
    add.setAttribute('aria-label', 'New chat in ' + group.label);
    add.innerHTML = PLUS;
    add.addEventListener('click', () => newChat(group.path));
    bar.appendChild(add);
  }
  wrap.appendChild(bar);
  const card = api.el('ul', 'sx-card');
  card.hidden = closed;
  for (const session of group.sessions) card.appendChild(row(session));
  if (!group.sessions.length) card.appendChild(api.el('li', 'sx-gempty', 'No chats in this group'));
  wrap.appendChild(card);
  return wrap;
}

function paint() {
  if (!listNode) return;
  listNode.textContent = '';
  if (model.statusText) listNode.appendChild(api.el('p', 'sx-status', model.statusText));
  const all = Array.isArray(model.sessions) ? model.sessions : [];
  const visible = all.filter(matches);
  if (!visible.length) {
    if (!model.statusText) {
      listNode.appendChild(
        api.el('p', 'sx-empty', query || filter.kind !== 'all' ? 'No matching sessions' : 'No sessions yet'),
      );
    }
    return;
  }
  for (const group of groupSessions(visible)) listNode.appendChild(sectionNode(group));
}

function paintTabs() {
  if (!tabsNode || !api) return;
  const all = Array.isArray(model.sessions) ? model.sessions : [];
  const projects = new Map();
  let runningCount = 0;
  for (const s of all) {
    const p = projectLabel(s);
    projects.set(p, (projects.get(p) || 0) + 1);
    const act = actOf(s);
    if (act.running || act.needsApproval) runningCount += 1;
  }
  if (filter.kind === 'project' && !projects.has(filter.value)) filter = { kind: 'all', value: '' };
  if (filter.kind === 'running' && runningCount === 0) filter = { kind: 'all', value: '' };

  const key = [all.length, runningCount, [...projects.keys()].join(','), filter.kind, filter.value].join('|');
  if (key === tabsKey) return;
  tabsKey = key;
  tabsNode.textContent = '';

  const chip = (kind, value, label, cls) => {
    const on = filter.kind === kind && filter.value === value;
    const btn = api.el('button', 'sx-tab' + (cls ? ' ' + cls : '') + (on ? ' on' : ''), label);
    btn.type = 'button';
    btn.setAttribute('aria-pressed', on ? 'true' : 'false');
    btn.addEventListener('click', () => {
      filter = { kind, value };
      paintTabs();
      paint();
    });
    tabsNode.appendChild(btn);
  };

  tabsNode.hidden = runningCount === 0;
  if (runningCount === 0) return;
  chip('all', '', 'All (' + all.length + ')', '');
  if (runningCount > 0) chip('running', '', 'Running (' + runningCount + ')', 'is-live');
}

function setConnection() {
  if (!connDot || !connText) return;
  const live = Boolean(model.live);
  connDot.classList.toggle('is-off', !live);
  const host = (model.host || '').trim().toUpperCase();
  const via = api.relayActive ? 'Relay' : 'Direct';
  if (!live) {
    connText.textContent = host ? host + ' · Reconnecting…' : 'Reconnecting…';
  } else {
    connText.textContent = host ? host + ' · ' + via : 'Connected · ' + via;
  }
}

function newChat(workspacePath) {
  openNewChat(api, { workspacePath, sessions: model.sessions });
}

function build(node) {
  node.textContent = '';

  const head = api.el('header', 'sx-head');
  const left = api.el('div', 'sx-head-l');
  left.appendChild(api.el('h1', 'sx-h1', 'Chats'));
  const pill = api.el('div', 'sx-host-pill');
  connDot = api.el('span', 'sx-conn-dot');
  connDot.setAttribute('aria-hidden', 'true');
  connText = api.el('span', 'sx-conn-text', 'Connecting…');
  pill.append(connDot, connText);
  left.appendChild(pill);
  head.appendChild(left);

  const pullsBtn = api.el('button', 'sx-pulls-btn');
  pullsBtn.type = 'button';
  pullsBtn.setAttribute('aria-label', 'Pull requests');
  pullsBtn.innerHTML = PR_ICON;
  pullsBtn.addEventListener('click', () => api.openPulls());
  head.appendChild(pullsBtn);
  node.appendChild(head);

  const search = api.el('label', 'sx-search');
  search.innerHTML =
    '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>';
  searchInput = api.el('input', 'sx-input');
  searchInput.type = 'search';
  searchInput.placeholder = 'Search sessions or projects';
  searchInput.setAttribute('aria-label', 'Search sessions or projects');
  searchInput.autocomplete = 'off';
  searchInput.spellcheck = false;
  const onSearch = () => {
    query = searchInput.value.trim().toLowerCase();
    paint();
  };
  searchInput.addEventListener('input', onSearch);
  searchInput.addEventListener('search', onSearch);
  search.appendChild(searchInput);
  node.appendChild(search);

  tabsNode = api.el('div', 'sx-tabs');
  tabsNode.setAttribute('role', 'toolbar');
  tabsNode.setAttribute('aria-label', 'Filter sessions');
  node.appendChild(tabsNode);

  listNode = api.el('div', 'sx-list');
  node.appendChild(listNode);

  node.appendChild(bottomNav(api, 'chats', { title: 'New chat', icon: 'plus', onClick: () => newChat('') }));
}

export function initSessions(node, viewApi) {
  if (!node || !viewApi) return;
  root = node;
  api = viewApi;
  build(node);
  setConnection();
}

export function renderSessions(next) {
  if (!root || !api) return;
  model = next || { sessions: [], activity: new Map(), subCounts: new Map(), statusText: '', live: false, remote: null, host: '' };
  if (!Array.isArray(model.sessions)) model.sessions = [];
  setConnection();
  paintTabs();
  paint();
}
