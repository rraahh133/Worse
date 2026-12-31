import { agentAvatar } from '/assets/avatar.js';
import { openNewChat } from '/assets/newchat.js';
import { drawerButton, glassOfHour, greetingText, stepCells } from '/assets/drawer.js';

let root = null;
let api = null;
let scrollNode = null;
let glassNode = null;
let greetNode = null;
let approvalsNode = null;
let listNode = null;
let searchWrap = null;
let searchInput = null;
let searchToggle = null;
let pullIndicator = null;
let compInput = null;
let compSend = null;

let model = { sessions: [], groups: [], activity: new Map(), subCounts: new Map(), statusText: '', live: false, remote: null, host: '' };
let query = '';
let searchOpen = false;
let filterRunning = false;
let starting = false;

// Real snapshots fetched via `open_session { tail: 1 }` for running / approval-waiting sessions.
const detailCache = new Map();
const detailPending = new Set();
const collapsed = new Set();

const SEARCH_SVG =
  '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>';
const CLOSE_SVG =
  '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"/></svg>';
const PLUS_SVG =
  '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" aria-hidden="true"><path d="M12 5v14M5 12h14"/></svg>';
const UP_SVG =
  '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 19V5M5 12l7-7 7 7"/></svg>';

const GROUP_COLORS = {
  gray: '#8b8f98', red: '#ff827c', orange: '#ff8f2b', yellow: '#e8c95a',
  green: '#5fd3a2', blue: '#5b7cff', purple: '#b07af0',
};

function projectLabel(session) {
  return api.baseName(session.workspacePath) || 'Other';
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
  if (mins < 1) return 'just now';
  if (mins < 60) return mins + (mins === 1 ? ' minute ago' : ' minutes ago');
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return hrs + (hrs === 1 ? ' hour ago' : ' hours ago');
  const days = Math.floor(hrs / 24);
  if (days < 30) return days + (days === 1 ? ' day ago' : ' days ago');
  return api.fmtWhen(ms);
}

function fmtCompactWhen(ms) {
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

function extractStepsFromDetail(detail, needsApproval) {
  const turns = detail && Array.isArray(detail.turns) ? detail.turns : [];
  const last = turns[turns.length - 1];
  const calls = (last && Array.isArray(last.toolCalls) ? last.toolCalls : [])
    .filter((c) => !String(c.toolCallId).startsWith('guardian_assessment:') || c.status === 'failed');
  const perm = detail && Array.isArray(detail.pendingPermissions) ? detail.pendingPermissions[0] : null;
  if (!calls.length && !perm) return { tones: null, lastAction: '', perm: null };
  const tones = [];
  const recent = calls.slice(-8);
  for (let i = 0; i < 8; i += 1) {
    const tc = recent[i];
    if (!tc) {
      tones.push('off');
    } else if (tc.status === 'failed') {
      tones.push('bad');
    } else if (tc.status === 'inProgress' || tc.status === 'pending') {
      tones.push(needsApproval ? 'turn' : 'run');
    } else {
      tones.push('mid');
    }
  }
  const latest = calls[calls.length - 1];
  const lastAction = latest ? (latest.title || latest.kind || '') : '';
  return { tones: calls.length ? tones : null, lastAction, perm };
}

function hydrateActiveDetails() {
  const all = Array.isArray(model.sessions) ? model.sessions : [];
  const toFetch = [];
  for (const s of all) {
    const act = actOf(s);
    if (!act.running && !act.needsApproval) continue;
    const key = s.id + ':' + (s.updatedAt || 0) + ':' + (act.needsApproval ? 'a' : 'r');
    const cached = detailCache.get(s.id);
    if (cached && cached.key === key) continue;
    if (detailPending.has(s.id)) continue;
    toFetch.push({ s, act, key });
  }
  for (const item of toFetch.slice(0, 6)) {
    detailPending.add(item.s.id);
    api.rpcSoft('open_session', { sessionId: item.s.id, tail: 1 }, null)
      .then((detail) => {
        detailPending.delete(item.s.id);
        if (!detail) return;
        const parsed = extractStepsFromDetail(detail, item.act.needsApproval);
        detailCache.set(item.s.id, { key: item.key, ...parsed });
        if (api.onStepCache) api.onStepCache(detailCache);
        paintApprovals();
        paintList();
      })
      .catch(() => {
        detailPending.delete(item.s.id);
      });
  }
}

function allowOnceOption(perm) {
  const opts = perm && Array.isArray(perm.options) ? perm.options : [];
  return opts.find((o) => o.kind === 'allow_once' && o.optionId != null) || null;
}

function paintApprovals() {
  if (!approvalsNode) return;
  approvalsNode.textContent = '';
  const waiting = (model.sessions || []).filter((s) => actOf(s).needsApproval);
  approvalsNode.hidden = waiting.length === 0;
  for (const s of waiting) {
    const info = detailCache.get(s.id);
    const key = s.id + ':' + (s.updatedAt || 0) + ':a';
    const perm = info && info.key === key && info.perm;
    const tool = perm && perm.tool ? perm.tool : null;
    const question = (tool && (tool.title || tool.kind)) || 'Waiting for your approval';
    const subText = [s.title || projectLabel(s), fmtShortWhen(s.updatedAt)].filter(Boolean).join(', ');
    const allowOpt = allowOnceOption(perm);

    const card = api.el('div', 'hm-turn');
    const top = api.el('div', 'hm-turn-top');
    top.appendChild(agentAvatar(s.activeAgent, api.agentName(s.activeAgent)));
    const text = api.el('div', 'hm-turn-text');
    text.append(
      api.el('p', 'hm-turn-q', question),
      api.el('p', 'hm-turn-sub', subText),
    );
    top.appendChild(text);
    card.appendChild(top);

    const acts = api.el('div', 'hm-turn-acts');
    const runBtn = api.el('button', 'btn approve hm-turn-btn', (allowOpt && allowOpt.name) || 'Run once');
    runBtn.type = 'button';
    if (perm && perm.requestId != null && allowOpt) {
      acts.appendChild(runBtn);
      runBtn.addEventListener('click', async () => {
        runBtn.disabled = true;
        try {
          await api.rpc('respond_permission', {
            sessionId: s.id,
            requestId: perm.requestId,
            optionId: allowOpt.optionId,
          });
          detailCache.delete(s.id);
          api.reload();
        } catch (err) {
          runBtn.disabled = false;
          api.toast((err && err.message) || 'Could not send approval');
        }
      });
    }
    const lookBtn = api.el('button', 'btn hm-turn-btn', 'Look first');
    lookBtn.type = 'button';
    lookBtn.addEventListener('click', () => {
      location.hash = api.sessionHash(s.id);
    });
    acts.appendChild(lookBtn);
    card.appendChild(acts);
    approvalsNode.appendChild(card);
  }
}

function matches(session) {
  const act = actOf(session);
  if (filterRunning && !act.running && !act.needsApproval) return false;
  if (!query) return true;
  const hay = [session.title, session.workspacePath, api.agentName(session.activeAgent)]
    .join('\n')
    .toLowerCase();
  return hay.includes(query);
}

function sessionRow(session, index, isLast) {
  const act = actOf(session);
  const info = detailCache.get(session.id);
  const a = api.el('a', 'hm-row' + (isLast ? ' is-last' : '') + (session.unread ? ' is-unread' : ''));
  a.href = api.sessionHash(session.id);
  a.style.setProperty('--stagger', Math.min(index, 10) * 30 + 'ms');
  a.appendChild(agentAvatar(session.activeAgent, api.agentName(session.activeAgent)));

  const main = api.el('span', 'hm-row-main');
  main.appendChild(api.el('span', 'hm-row-title', session.title || projectLabel(session) || 'Untitled'));

  const sub = api.el('span', 'hm-row-sub');
  const hasRealCells = info && Array.isArray(info.tones) && info.tones.length > 0;
  if (hasRealCells) {
    sub.appendChild(stepCells(info.tones, { cls: 'hm-cells' }));
    const detail = info.lastAction || (act.running ? 'Working' : fmtCompactWhen(session.updatedAt));
    sub.appendChild(api.el('span', 'hm-row-now', detail));
  } else {
    const parts = [fmtCompactWhen(session.updatedAt)];
    if (act.needsApproval) parts.push('Your turn');
    else if (act.running) parts.push('Working');
    if (act.queued > 0) parts.push(act.queued + ' queued');
    if (act.subs > 0) parts.push(act.subs + (act.subs === 1 ? ' subagent' : ' subagents'));
    const txt = api.el('span', 'hm-row-now' + (act.needsApproval ? ' is-turn' : act.running ? ' is-run' : ''), parts.filter(Boolean).join(' · '));
    sub.appendChild(txt);
  }
  main.appendChild(sub);
  a.appendChild(main);

  const li = api.el('li');
  li.appendChild(a);
  return li;
}

function groupSessions(sessions) {
  const byNewest = (a, b) => (b.updatedAt || 0) - (a.updatedAt || 0);
  const pinned = sessions.filter((s) => s.pinned).sort(byNewest);
  const groups = [];
  if (pinned.length) groups.push({ key: null, label: 'Pinned', path: '', sessions: pinned, isPrimary: false });

  const known = Array.isArray(model.groups) ? [...model.groups] : [];
  known.sort((a, b) => (a.position || 0) - (b.position || 0));
  const ids = new Set(known.map((g) => g.id));
  for (const g of known) {
    const items = sessions.filter((s) => !s.pinned && s.groupId === g.id).sort(byNewest);
    if (!items.length && query) continue;
    groups.push({
      key: 'g:' + g.id,
      label: g.name || 'Group',
      path: '',
      color: GROUP_COLORS[g.color] || GROUP_COLORS.gray,
      sessions: items,
      isPrimary: false,
    });
  }

  const folders = new Map();
  for (const s of sessions) {
    if (s.pinned || (s.groupId && ids.has(s.groupId))) continue;
    const key = s.workspacePath || '';
    if (!folders.has(key)) folders.set(key, []);
    folders.get(key).push(s);
  }
  for (const items of folders.values()) items.sort(byNewest);
  const ordered = [...folders.entries()].sort((a, b) => {
    if (!a[0] !== !b[0]) return a[0] ? -1 : 1;
    return byNewest(a[1][0], b[1][0]);
  });
  ordered.forEach(([key, items], idx) => {
    groups.push({
      key,
      label: projectLabel(items[0]),
      path: key,
      sessions: items,
      isPrimary: idx === 0 && !pinned.length && !known.length,
    });
  });
  return groups;
}

function sectionNode(group) {
  const wrap = api.el('section', 'hm-sec');
  const closed = group.key !== null && !query && collapsed.has(group.key);
  const head = api.el('div', 'hm-sec-head');

  if (group.isPrimary) {
    head.appendChild(api.el('h2', 'hm-sec-title', 'Sessions'));
    const proj = api.el('button', 'hm-sec-proj', group.label);
    proj.type = 'button';
    proj.setAttribute('aria-label', 'New session in ' + group.label);
    proj.addEventListener('click', () => newChat(group.path));
    head.appendChild(proj);
  } else {
    const toggle = api.el(group.key === null ? 'div' : 'button', 'hm-sec-toggle');
    if (group.key !== null) {
      toggle.type = 'button';
      toggle.setAttribute('aria-expanded', closed ? 'false' : 'true');
      toggle.addEventListener('click', () => {
        if (collapsed.has(group.key)) collapsed.delete(group.key);
        else collapsed.add(group.key);
        paintList();
      });
    }
    if (group.color) {
      const dot = api.el('i', 'hm-gdot');
      dot.style.background = group.color;
      toggle.appendChild(dot);
    }
    toggle.appendChild(api.el('span', 'hm-sec-title', group.label));
    if (group.key !== null) toggle.appendChild(api.el('span', 'hm-sec-count', String(group.sessions.length)));
    head.appendChild(toggle);
    if (group.path) {
      const add = api.el('button', 'hm-sec-add');
      add.type = 'button';
      add.setAttribute('aria-label', 'New session in ' + group.label);
      add.innerHTML = PLUS_SVG;
      add.addEventListener('click', () => newChat(group.path));
      head.appendChild(add);
    }
  }
  wrap.appendChild(head);

  const ul = api.el('ul', 'hm-list');
  ul.hidden = closed;
  const list = group.sessions;
  list.forEach((s, i) => ul.appendChild(sessionRow(s, i, i === list.length - 1)));
  if (!list.length) ul.appendChild(api.el('li', 'hm-gempty', 'No sessions in this group'));
  wrap.appendChild(ul);
  return wrap;
}

function paintList() {
  if (!listNode) return;
  listNode.textContent = '';
  if (model.statusText) {
    listNode.appendChild(api.el('p', 'hm-status', model.statusText));
    return;
  }
  // Sessions currently waiting for approval appear in the orange Your Turn card above,
  // unless search is active so every matching session stays findable.
  const all = Array.isArray(model.sessions) ? model.sessions : [];
  const visible = all.filter((s) => matches(s) && (query || !actOf(s).needsApproval));
  if (!visible.length) {
    const waiting = all.some((s) => actOf(s).needsApproval);
    if (!query && !filterRunning && waiting) return;
    const box = api.el('div', 'empty-box hm-empty');
    box.appendChild(api.el('p', 'empty-box-title', query || filterRunning ? 'No matching sessions' : 'No sessions yet'));
    box.appendChild(api.el('p', 'empty-box-sub', query ? 'Try another word or clear search.' : 'Start something new below.'));
    if (query || filterRunning) {
      const clr = api.el('button', 'btn', 'Clear filter');
      clr.type = 'button';
      clr.addEventListener('click', () => {
        query = '';
        filterRunning = false;
        if (searchInput) searchInput.value = '';
        paintList();
      });
      box.appendChild(clr);
    }
    listNode.appendChild(box);
    return;
  }
  for (const group of groupSessions(visible)) listNode.appendChild(sectionNode(group));
}

function primaryWorkspace() {
  const first = (model.sessions || []).find((s) => s && s.workspacePath);
  return first ? first.workspacePath : '';
}

function newChat(workspacePath) {
  openNewChat(api, { workspacePath: workspacePath || primaryWorkspace(), sessions: model.sessions });
}

async function quickStart() {
  if (starting || !compInput) return;
  const text = compInput.value.trim();
  if (!text) {
    newChat('');
    return;
  }
  const ws = primaryWorkspace();
  if (!ws) {
    newChat('');
    return;
  }
  starting = true;
  if (compSend) compSend.disabled = true;
  try {
    const created = await api.rpc('create_session', { workspacePath: ws });
    const id = created && (created.id || (created.summary && created.summary.id));
    if (!id) throw new Error('Desktop did not return a session');
    const clientMessageId = 'phone-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 8);
    await api.rpc('send_message', { sessionId: id, text, agent: null, clientMessageId, context: [] });
    compInput.value = '';
    location.hash = api.sessionHash(id);
  } catch (err) {
    api.toast((err && err.message) || 'Could not start session');
  } finally {
    starting = false;
    if (compSend) compSend.disabled = false;
  }
}

function setSearchOpen(open) {
  searchOpen = Boolean(open);
  if (searchWrap) searchWrap.hidden = !searchOpen;
  if (searchToggle) searchToggle.setAttribute('aria-expanded', searchOpen ? 'true' : 'false');
  if (searchOpen && searchInput) {
    searchInput.focus();
  } else if (!searchOpen) {
    query = '';
    filterRunning = false;
    if (searchInput) searchInput.value = '';
    paintList();
  }
}

function bindPullToRefresh(scroller) {
  let startY = 0;
  let pulling = false;
  let dy = 0;
  scroller.addEventListener('touchstart', (e) => {
    if (scroller.scrollTop <= 0 && e.touches.length === 1) {
      startY = e.touches[0].clientY;
      pulling = true;
      dy = 0;
    }
  }, { passive: true });
  scroller.addEventListener('touchmove', (e) => {
    if (!pulling) return;
    dy = e.touches[0].clientY - startY;
    if (dy > 16 && scroller.scrollTop <= 0 && pullIndicator) {
      pullIndicator.hidden = false;
      pullIndicator.style.opacity = String(Math.min(1, dy / 72));
    }
  }, { passive: true });
  scroller.addEventListener('touchend', () => {
    if (!pulling) return;
    pulling = false;
    if (pullIndicator) {
      pullIndicator.hidden = true;
      pullIndicator.style.opacity = '';
    }
    if (dy > 72) api.reload();
  }, { passive: true });
}

function build(node) {
  node.textContent = '';

  const bar = api.el('div', 'hm-topbar');
  const drBtn = drawerButton('hm-top-btn');
  searchToggle = api.el('button', 'icon-btn hm-top-btn');
  searchToggle.type = 'button';
  searchToggle.setAttribute('aria-label', 'Search sessions');
  searchToggle.setAttribute('aria-expanded', 'false');
  searchToggle.innerHTML = SEARCH_SVG;
  searchToggle.addEventListener('click', () => setSearchOpen(!searchOpen));
  bar.append(drBtn, searchToggle);
  node.appendChild(bar);

  searchWrap = api.el('div', 'hm-search-bar');
  searchWrap.hidden = true;
  const searchBox = api.el('label', 'hm-search-field');
  searchBox.innerHTML = SEARCH_SVG;
  searchInput = api.el('input', 'hm-search-input');
  searchInput.type = 'search';
  searchInput.placeholder = 'Search sessions or projects';
  searchInput.setAttribute('aria-label', 'Search sessions or projects');
  searchInput.autocomplete = 'off';
  searchInput.spellcheck = false;
  const onSearch = () => {
    query = searchInput.value.trim().toLowerCase();
    paintList();
  };
  searchInput.addEventListener('input', onSearch);
  searchInput.addEventListener('search', onSearch);
  searchInput.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') setSearchOpen(false);
  });
  searchBox.appendChild(searchInput);
  const closeSearch = api.el('button', 'icon-btn hm-search-close');
  closeSearch.type = 'button';
  closeSearch.setAttribute('aria-label', 'Close search');
  closeSearch.innerHTML = CLOSE_SVG;
  closeSearch.addEventListener('click', () => setSearchOpen(false));
  searchWrap.append(searchBox, closeSearch);
  node.appendChild(searchWrap);

  scrollNode = api.el('div', 'hm-scroll');
  glassNode = api.el('div', 'glass-hero');
  glassNode.setAttribute('aria-hidden', 'true');
  glassNode.style.backgroundImage = 'url("' + glassOfHour() + '")';
  scrollNode.appendChild(glassNode);

  pullIndicator = api.el('div', 'hm-ptr');
  pullIndicator.hidden = true;
  pullIndicator.appendChild(stepCells(['mid', 'run', 'mid', 'off']));
  scrollNode.appendChild(pullIndicator);

  const body = api.el('div', 'hm-body');
  greetNode = api.el('h1', 'hm-greet', greetingText());
  approvalsNode = api.el('div', 'hm-approvals');
  approvalsNode.hidden = true;
  listNode = api.el('div', 'hm-sections');
  body.append(greetNode, approvalsNode, listNode);
  scrollNode.appendChild(body);
  bindPullToRefresh(scrollNode);
  node.appendChild(scrollNode);

  const compForm = api.el('form', 'hm-composer');
  compForm.autocomplete = 'off';
  const plusBtn = api.el('button', 'icon-btn hm-comp-plus');
  plusBtn.type = 'button';
  plusBtn.setAttribute('aria-label', 'New session');
  plusBtn.innerHTML = PLUS_SVG;
  plusBtn.addEventListener('click', () => newChat(''));

  compInput = api.el('input', 'hm-comp-input');
  compInput.type = 'text';
  compInput.placeholder = 'Start something new';
  compInput.setAttribute('aria-label', 'Start something new');

  compSend = api.el('button', 'hm-comp-send');
  compSend.type = 'submit';
  compSend.setAttribute('aria-label', 'Send');
  compSend.innerHTML = UP_SVG;

  compForm.append(plusBtn, compInput, compSend);
  compForm.addEventListener('submit', (e) => {
    e.preventDefault();
    quickStart();
  });
  node.appendChild(compForm);
}

export function initSessions(node, viewApi) {
  if (!node || !viewApi) return;
  root = node;
  api = viewApi;
  build(node);
}

export function renderSessions(next) {
  if (!root || !api) return;
  model = next || { sessions: [], groups: [], activity: new Map(), subCounts: new Map(), statusText: '', live: false, remote: null, host: '' };
  if (!Array.isArray(model.sessions)) model.sessions = [];
  const active = new Set(model.sessions.filter((s) => {
    const act = actOf(s);
    return act.running || act.needsApproval;
  }).map((s) => s.id));
  for (const id of detailCache.keys()) {
    if (!active.has(id)) detailCache.delete(id);
  }
  if (glassNode) glassNode.style.backgroundImage = 'url("' + glassOfHour() + '")';
  if (greetNode) greetNode.textContent = greetingText();
  hydrateActiveDetails();
  paintApprovals();
  paintList();
}
