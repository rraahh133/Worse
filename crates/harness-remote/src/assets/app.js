/*
 * Harness phone client. Plain ES module, no build step. All untrusted text goes through
 * textContent / createTextNode; innerHTML is never used.
 *
 * Wire mapping (docs/plans/remote-contract.md + crates/harness-core-api/src/{types,events,chat,options}.rs,
 * every struct is #[serde(rename_all = "camelCase")]):
 *   POST /api/v1/pair    {token} | {code, name}           -> {ok, device_id} + cookie; 401 bad, 429 rate limited
 *   GET  /api/v1/status                                   -> {version, api_version, device_id, hub_ready}
 *   POST /api/v1/rpc     {method, params}                 -> {ok:true, value} | {ok:false, error}
 *   POST /api/v1/upload  raw bytes + X-File-Name          -> {ok:true, path} (saved on the desktop)
 *   WS   /api/v1/events  {type:"hello",seq} | {type:"event",event:HubEvent} | {type:"resync"}
 * RPC params:
 *   list_agents {} -> AgentInfo[] {id, displayName, availability, quota, runtime}
 *   list_sessions {workspaceKey?, query?, limit?} -> SessionSummary[]
 *   open_session / stop / list_modes / list_models {sessionId}
 *   send_message {sessionId, text, agent:null, clientMessageId, context:[ContextItem]}
 * ContextItem (chat.rs, #[serde(tag="type", rename_all="camelCase")]):
 *   {type:"image", path:null, dataBase64, mime}  pasted/picked image, downscaled on the phone
 *   {type:"file", path}                          uploaded first through POST /api/v1/upload
 *   limits (chat.rs): 10 items per turn, 5 MB per image, 20 MB per turn, non-empty text.
 *   cancel_queued {sessionId, turnId}
 *   respond_permission {sessionId, requestId, optionId}
 *   set_mode {sessionId, modeId}   set_model {sessionId, modelId}
 * SessionSummary {id, title, workspacePath, workspaceKey, activeAgent, createdAt, updatedAt, turnCount,
 *   agentsUsed, pinned, unread, parentId?}
 * SessionDetail {summary, turns: TurnView[], queue: TurnId[], pendingPermissions, plan, contextUsage,
 *   eventSeq, subagents: SubagentView[], cost, backgroundTasks}
 * TurnView {id, seq, userText, agent, assistantText, status, stopReason, error, toolCalls: ToolCallView[],
 *   createdAt, finishedAt, segments: ({type:"text",text}|{type:"tool",toolCallId}|{type:"steer",text})[]}
 *   status: queued|running|paused|completed|cancelled|failed|interrupted
 * ToolCallView {toolCallId, title, kind?, status?: pending|inProgress|completed|failed, rawInput?,
 *   content: ({type:"text",text}|{type:"diff",path,oldText?,newText}|{type:"terminal",terminalId})[],
 *   locations: {path, line?}[], rawOutput?}
 * PermissionRequestView {requestId, turnId, agent, tool: ToolCallView,
 *   options: {optionId, name, kind: allow_once|allow_always|reject_once|reject_always}[]}
 * SubagentView {sessionId, parentId, agent, title, status: running|needsApproval|done|failed|cancelled|
 *   interrupted, activity, startedAt, finishedAt?, resultPreview}
 * SessionModes/SessionModels {agent, current?, available: {id, name, description?}[], known}
 * HubEvent {seq, sessionId?, kind}; kind is #[serde(tag = "type", rename_all = "camelCase")]:
 *   sessionCreated|sessionUpdated {summary}  sessionsChanged  turnQueued {turnId, seq, userText, position, background}
 *   turnStarted {turnId, agent, attempt}  messageDelta|thoughtDelta {turnId, agent, text}
 *   toolCall|toolCallUpdated {turnId, agent, tool}  permissionRequested {request}
 *   permissionResolved {turnId, requestId, decision}
 *   turnFinished {turnId, agent?, outcome: {outcome:"completed",stopReason}|{outcome:"cancelled"}|{outcome:"failed",error,class}}
 *   turnPaused {turnId, reason}  turnFailure {turnId, agent, failure: {kind, message, ...}}
 *   agentSwitched {from?, to, reason, message}  sessionOptionsChanged {agent}  turnsRemoved {fromSeq}
 *   queueChanged {queue: {turnId, userText}[]}  steerInjected {turnId, steeredTurnId, text}  subagentUpdated {subagent}
 */

const $ = (sel) => document.querySelector(sel);

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

class Unauthorized extends Error {}

import { initSessions, renderSessions } from '/assets/sessions.js';
import { initSettings, showSettings } from '/assets/settings.js';
import { initUsage, showUsage } from '/assets/usage.js';
import { initPulls, showPulls } from '/assets/pulls.js';
import { initOrchestra, showOrchestra } from '/assets/orchestra.js';
import { initMedia, extractMediaPaths, mediaGalleryNode, clearMediaCache } from '/assets/media.js';
import { openDocSheet, svg as dvIcon } from '/assets/docview.js';
import { thoughtNode, showThinking } from '/assets/thinking.js';
import { initSubagents, openSubagents, updateSubagents, closeSubagents } from '/assets/subagents.js';
import { agentAvatar, agentGlyph } from '/assets/avatar.js';
import { initDrawer, updateDrawer, closeDrawer, glassOfHour } from '/assets/drawer.js';
import { initWidgets, pushWidgets, widgetEvent } from '/assets/widgets.js';
import { initMotion, viewChanged } from '/assets/motion.js';
import { initPicker, openPicker, closePicker, cacheAgentModels, syncPickerIfOpen } from '/assets/picker.js';
import {
  relayActive,
  relayFetch,
  relayForget,
  relayMissingSecret,
  relaySocket,
  takePairToken,
} from '/assets/relay.js';

/** Plain fetch on the desktop's own server, the encrypted relay transport when opened from the relay. */
function apiFetch(path, options) {
  return relayActive ? relayFetch(path, options) : fetch(path, options);
}

function apiSocket(path) {
  if (relayActive) return relaySocket(path);
  return new WebSocket((location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + path);
}

const BACKOFF_MIN = 500;
const BACKOFF_MAX = 15000;
/** The desktop sends {type:"ping"} every 25 s; a socket silent for longer than this is dead. */
const SILENT_MS = 70000;
/** After returning to the app, a "ping" probe must be answered within this long. */
const PROBE_MS = 6000;
const BUSY = new Set(['running', 'paused']);
// 修复：中继页面在 /<device-id> 下，回到 "/" 会丢掉设备路径，刷新后变成中继首页、连不上桌面。
const HOME = relayActive ? location.pathname : '/';

const state = {
  authed: false,
  agents: new Map(),
  fallbackOrder: [],
  sessions: [],
  activity: new Map(),
  subCounts: new Map(),
  host: '',
  view: 'pair',
  sessionId: null,
  summary: null,
  eventSeq: 0,
  opening: null,
  buffer: [],
  turns: new Map(),
  order: [],
  queue: [],
  perms: new Map(),
  subs: new Map(),
  attachments: [],
  openTools: new Set(),
  optimistic: [],
  stack: [],
  socket: null,
  seen: 0,
  backoff: BACKOFF_MIN,
  retryTimer: 0,
  stale: false,
  follow: true,
  hidden: 0,
  omitted: 0,
  reveal: 0,
  tail: 60,
  research: loadResearch(),
  machine: false,
  offline: false,
  offlineSince: 0,
  offlineDismissed: false,
  offlineQueue: [],
  detailCache: new Map(),
  stepCache: new Map(),
};

/* ---------- formatting ---------- */

const timeFmt = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' });
const dateFmt = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' });

function fmtWhen(ms) {
  if (!ms) return '';
  const diff = Date.now() - ms;
  if (diff < 60000) return 'now';
  if (diff < 3600000) return Math.floor(diff / 60000) + 'm ago';
  if (diff < 86400000) return timeFmt.format(new Date(ms));
  return dateFmt.format(new Date(ms));
}

function fmtElapsed(start, end) {
  if (!start) return '';
  const secs = Math.max(0, Math.round(((end || Date.now()) - start) / 1000));
  if (secs < 60) return secs + 's';
  const mins = Math.floor(secs / 60);
  if (mins < 60) return mins + 'm ' + (secs % 60) + 's';
  return Math.floor(mins / 60) + 'h ' + (mins % 60) + 'm';
}

function baseName(path) {
  const parts = String(path || '').split(/[\\/]+/).filter(Boolean);
  return parts.length ? parts[parts.length - 1] : '';
}

function clip(text, max) {
  const value = String(text == null ? '' : text);
  return value.length > max ? value.slice(0, max) + '…' : value;
}

function agentName(id) {
  if (!id) return '—';
  const hit = state.agents.get(id);
  return hit && hit.displayName ? hit.displayName : id;
}

let toastTimer = 0;
function toast(text) {
  const node = $('#toast');
  node.textContent = text;
  node.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    node.hidden = true;
  }, 2800);
}

/* ---------- HTTP / RPC ---------- */

async function postJson(path, body) {
  return apiFetch(path, {
    method: 'POST',
    credentials: 'same-origin',
    cache: 'no-store',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  });
}

async function rpc(method, params) {
  let res;
  try {
    res = await postJson('/api/v1/rpc', { method, params: params || {} });
  } catch (err) {
    throw new Error('network error');
  }
  if (res.status === 401) {
    onUnauthorized();
    throw new Unauthorized('not paired');
  }
  let data = null;
  try {
    data = await res.json();
  } catch (err) {
    data = null;
  }
  if (!data || data.ok !== true) {
    throw new Error(String((data && data.error) || 'HTTP ' + res.status));
  }
  return data.value;
}

async function rpcSoft(method, params, fallback) {
  try {
    return await rpc(method, params);
  } catch (err) {
    if (err instanceof Unauthorized) throw err;
    return fallback;
  }
}

async function getStatus() {
  try {
    const res = await apiFetch('/api/v1/status', { credentials: 'same-origin', cache: 'no-store' });
    if (res.status === 401) return { unauthorized: true };
    if (!res.ok) return null;
    return await res.json();
  } catch (err) {
    return null;
  }
}

function onUnauthorized() {
  state.authed = false;
  relayForget();
  if (state.socket) {
    try {
      state.socket.close();
    } catch (err) {
      /* closed */
    }
  }
  clearTimeout(state.retryTimer);
  setOffline(false);
  show('pair');
}

/* ---------- pairing ---------- */

function deviceName() {
  const ua = navigator.userAgent || '';
  const os = /Android/i.test(ua)
    ? 'Android'
    : /iPhone|iPad|iPod/i.test(ua)
      ? 'iOS'
      : /Windows/i.test(ua)
        ? 'Windows'
        : /Mac OS X/i.test(ua)
          ? 'macOS'
          : /Linux/i.test(ua)
            ? 'Linux'
            : 'Phone';
  const browser = /EdgA?\//.test(ua)
    ? 'Edge'
    : /Firefox\//.test(ua)
      ? 'Firefox'
      : /Chrome\//.test(ua)
        ? 'Chrome'
        : /Safari\//.test(ua)
          ? 'Safari'
          : 'WebView';
  return (os + ' ' + browser).slice(0, 48);
}

async function pair(body) {
  let res;
  try {
    res = await postJson('/api/v1/pair', body);
  } catch (err) {
    // 修复：中继模式下原来的错误原因被吞掉，只显示 "Cannot reach the Harness hub."，无法判断是哪一段断了。
    if (relayActive) {
      throw new Error('Cannot reach the desktop through the relay (' + err.message + '). Try again.');
    }
    throw new Error('Cannot reach the Harness hub.');
  }
  if (res.ok) return;
  if (res.status === 429) throw new Error('Too many attempts. Wait a minute, then try again.');
  if (res.status === 401) throw new Error('That code or link is invalid or has expired.');
  throw new Error('Pairing failed (HTTP ' + res.status + ').');
}

function showPairError(text) {
  const box = $('#pair-error');
  box.textContent = text || '';
  box.hidden = !text;
  $('#pair-retry').hidden = !text;
}

async function afterPaired() {
  const status = await getStatus();
  if (!status) {
    showPairError('Cannot reach the Harness hub.');
    show('pair');
    return;
  }
  if (status.unauthorized) {
    state.authed = false;
    show('pair');
    return;
  }
  state.authed = true;
  showPairError('');
  connect();
  await route();
}

/* ---------- views / routing ---------- */

const VIEWS = {
  pair: '#view-pair',
  list: '#view-list',
  orchestra: '#view-orchestra',
  pulls: '#view-pulls',
  usage: '#view-usage',
  session: '#view-session',
  settings: '#view-settings',
};

function syncDrawer() {
  updateDrawer({
    view: state.view,
    sessionId: state.sessionId,
    sessions: state.sessions,
    activity: state.activity,
    steps: state.stepCache,
    host: state.host,
    live: wsLive() && !state.offline,
  });
}

function show(name) {
  const prev = state.view;
  state.view = name;
  closeDrawer();
  for (const [key, sel] of Object.entries(VIEWS)) $(sel).hidden = key !== name;
  if (name === 'pair') {
    const pg = $('#pair-glass');
    if (pg) pg.style.backgroundImage = 'url("' + glassOfHour() + '")';
  }
  syncDrawer();
  viewChanged(prev, name);
}

function sessionHash(id) {
  return '#/s/' + encodeURIComponent(id);
}

async function route() {
  if (!state.authed) {
    show('pair');
    return;
  }
  const hit = /^#\/s\/(.+)$/.exec(location.hash);
  const settings = /^#\/?settings(?:\/([a-z-]+))?$/.exec(location.hash);
  const orchestra = /^#\/?orchestra(?:\/([a-z-]+))?$/.exec(location.hash);
  const pulls = /^#\/?pulls$/.exec(location.hash);
  const usage = /^#\/?usage(?:\/([a-z-]+))?$/.exec(location.hash);
  if (hit) {
    await openSession(decodeURIComponent(hit[1]));
  } else if (settings) {
    leaveSession();
    show('settings');
    showSettings(settings[1] || '');
  } else if (orchestra) {
    leaveSession();
    show('orchestra');
    if (!state.agents.size) await loadAgents().catch(() => undefined);
    showOrchestra(orchestra[1] || '');
  } else if (pulls) {
    leaveSession();
    show('pulls');
    showPulls();
  } else if (usage) {
    leaveSession();
    show('usage');
    showUsage(usage[1] || '');
  } else {
    leaveSession();
    await loadList();
  }
}

function leaveSession() {
  state.sessionId = null;
  state.summary = null;
  state.opening = null;
  state.buffer = [];
  state.stack = [];
  state.attachments = [];
  renderAttachments();
  closePicker();
  closeAttachMenu();
  closeSubagents();
  clearMediaCache();
}

/* ---------- sessions list ---------- */

let listStatus = '';

function setListStatus(text) {
  listStatus = text || '';
  renderList();
}

async function loadAgents() {
  const [agents, order] = await Promise.all([
    rpcSoft('list_agents', {}, null),
    rpcSoft('get_fallback_order', {}, null),
  ]);
  if (Array.isArray(agents)) state.agents = new Map(agents.map((a) => [a.id, a]));
  if (Array.isArray(order)) state.fallbackOrder = order;
}

async function loadList() {
  show('list');
  if (!state.sessions.length) setListStatus('Loading…');
  try {
    const [sessions, activity, overview, groups] = await Promise.all([
      rpc('list_sessions', {}),
      rpcSoft('session_activity', {}, []),
      state.host ? Promise.resolve(null) : rpcSoft('settings_overview', {}, null),
      rpcSoft('list_groups', {}, []),
      loadAgents(),
    ]);
    state.groups = Array.isArray(groups) ? groups : [];
    const all = Array.isArray(sessions) ? sessions : [];
    const subCounts = new Map();
    for (const s of all) {
      if (s.parentId) subCounts.set(s.parentId, (subCounts.get(s.parentId) || 0) + 1);
    }
    state.subCounts = subCounts;
    state.activity = new Map(
      (Array.isArray(activity) ? activity : [])
        .filter((a) => a && a.sessionId)
        .map((a) => [a.sessionId, a]),
    );
    if (overview && typeof overview.host === 'string' && overview.host.trim()) {
      state.host = overview.host.trim();
    }
    state.sessions = all.filter((s) => !s.parentId);
    state.sessions.sort((a, b) => (b.pinned - a.pinned) || (b.updatedAt || 0) - (a.updatedAt || 0));
    state.remote = (await getStatus()) || state.remote;
    setListStatus('');
  } catch (err) {
    if (err instanceof Unauthorized) return;
    setListStatus('Could not load sessions: ' + err.message);
  }
}

function renderList() {
  renderSessions({
    sessions: state.sessions,
    groups: state.groups || [],
    activity: state.activity,
    subCounts: state.subCounts,
    host: state.host,
    statusText: listStatus,
    live: wsLive(),
    remote: state.remote || null,
  });
  pushWidgets({ sessions: state.sessions, activity: state.activity, host: state.host });
  syncDrawer();
}

function agentTone(id) {
  const key = String(id || '').toLowerCase();
  if (key.includes('claude')) return 'claude';
  if (key.includes('deepseek')) return 'deepseek';
  if (key.includes('codex') || key.includes('gpt')) return 'codex';
  if (key.includes('agy') || key.includes('antigravity') || key.includes('gemini')) return 'agy';
  return '';
}

async function createSession(params) {
  const created = await rpc('create_session', params || {});
  const id = created && (created.id || (created.summary && created.summary.id));
  if (id) location.hash = sessionHash(id);
  return created;
}

async function disconnectDevice() {
  try {
    const status = (await getStatus()) || state.remote;
    if (status && status.device_id) {
      await postJson('/api/v1/devices/revoke', { id: status.device_id });
    }
  } catch (_) {}
  onUnauthorized();
  toast('Device disconnected');
}

function viewApi() {
  return {
    el,
    rpc,
    rpcSoft,
    apiFetch,
    relayActive,
    getStatus,
    toast,
    copyText,
    agentName,
    agents: () => state.agents,
    fmtWhen,
    baseName,
    sessionHash,
    openChild,
    disconnectDevice,
    host: () => state.host,
    live: () => wsLive() && !state.offline,
    onStepCache: (map) => {
      state.stepCache = map;
      syncDrawer();
    },
    reload: () => loadList().catch(() => undefined),
    createSession,
    openOrchestra: (sub) => {
      location.hash = sub ? '#/orchestra/' + sub : '#/orchestra';
    },
    openSettings: (page) => {
      location.hash = page ? '#/settings/' + page : '#/settings';
    },
    openPulls: () => {
      location.hash = '#/pulls';
    },
    openUsage: () => {
      location.hash = '#/usage';
    },
    closeSettings: () => {
      history.replaceState(null, '', HOME);
      route().catch(() => undefined);
    },
  };
}

let listTimer = 0;
function scheduleListRefresh() {
  if (state.view !== 'list') return;
  clearTimeout(listTimer);
  listTimer = setTimeout(() => {
    loadList().catch(() => undefined);
  }, 300);
}

/* ---------- markdown-lite ---------- */

const INLINE_RE =
  /(!\[[^\]\n]*\]\((?:https?:\/\/)[^)\s]+\))|(`[^`\n]+`)|(\*\*[^*\n]+\*\*)|(\[[^\]\n]+\]\((?:https?:\/\/|mailto:)[^)\s]+\))|(\*[^\s*](?:[^*\n]*[^\s*])?\*)|(https?:\/\/[^\s<>()]+[^\s<>().,;:!?'"])/g;

function link(label, href) {
  const a = el('a', null, label);
  a.href = href;
  a.target = '_blank';
  a.rel = 'noopener noreferrer';
  return a;
}

function image(src, alt) {
  const img = el('img');
  img.src = src;
  img.alt = alt || '';
  img.loading = 'lazy';
  img.decoding = 'async';
  return img;
}

function inlineInto(parent, text) {
  let last = 0;
  for (const m of text.matchAll(INLINE_RE)) {
    if (m.index > last) parent.appendChild(document.createTextNode(text.slice(last, m.index)));
    const token = m[0];
    if (m[1]) {
      const cut = token.indexOf('](');
      parent.appendChild(image(token.slice(cut + 2, -1), token.slice(2, cut)));
    } else if (m[2]) {
      parent.appendChild(el('code', null, token.slice(1, -1)));
    } else if (m[3]) {
      parent.appendChild(el('strong', null, token.slice(2, -2)));
    } else if (m[4]) {
      const cut = token.indexOf('](');
      parent.appendChild(link(token.slice(1, cut), token.slice(cut + 2, -1)));
    } else if (m[5]) {
      parent.appendChild(el('em', null, token.slice(1, -1)));
    } else {
      parent.appendChild(link(token, token));
    }
    last = m.index + token.length;
  }
  if (last < text.length) parent.appendChild(document.createTextNode(text.slice(last)));
}

function tableCells(line) {
  return line
    .trim()
    .replace(/^\|/, '')
    .replace(/\|$/, '')
    .split('|')
    .map((cell) => cell.trim());
}

function isDivider(line) {
  return line.includes('-') && /^\s*\|?[\s:|-]+\|[\s:|-]*$/.test(line);
}

/* Wide tables scroll inside their wrapper, never the page. */
function tableInto(parent, rows) {
  const wrap = el('div', 'table-wrap');
  const table = el('table');
  rows.forEach((row, index) => {
    const tr = el('tr');
    for (const cell of row) {
      const td = el(index === 0 ? 'th' : 'td');
      inlineInto(td, cell);
      tr.appendChild(td);
    }
    table.appendChild(tr);
  });
  wrap.appendChild(table);
  parent.appendChild(wrap);
}

function textInto(parent, text) {
  const lines = String(text).replace(/\s+$/, '').split('\n');
  let buf = [];
  const flush = () => {
    if (!buf.length) return;
    const chunk = buf.join('\n').replace(/^\n+|\n+$/g, '');
    buf = [];
    if (chunk.trim()) inlineInto(parent, chunk);
  };
  const block = (cls, body) => {
    flush();
    const node = el('div', cls);
    inlineInto(node, body);
    parent.appendChild(node);
    return node;
  };
  let i = 0;
  while (i < lines.length) {
    if (lines[i].includes('|') && i + 1 < lines.length && isDivider(lines[i + 1])) {
      const rows = [tableCells(lines[i])];
      i += 2;
      while (i < lines.length && lines[i].includes('|') && lines[i].trim()) {
        rows.push(tableCells(lines[i]));
        i += 1;
      }
      flush();
      tableInto(parent, rows);
      continue;
    }
    const line = lines[i];
    i += 1;
    const heading = /^\s{0,3}(#{1,6})\s+(.*?)\s*#*$/.exec(line);
    if (heading) {
      block('md-h md-h' + Math.min(heading[1].length, 3), heading[2]);
      continue;
    }
    if (/^\s*(?:-{3,}|\*{3,}|_{3,})\s*$/.test(line)) {
      flush();
      parent.appendChild(el('hr'));
      continue;
    }
    const item = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/.exec(line);
    if (item) {
      const node = block('md-li', item[3]);
      node.style.marginLeft = Math.min(4, Math.floor(item[1].length / 2)) * 14 + 'px';
      node.dataset.mark = /\d/.test(item[2]) ? item[2] : '•';
      continue;
    }
    const quote = /^\s*>\s?(.*)$/.exec(line);
    if (quote) {
      block('md-quote', quote[1]);
      continue;
    }
    buf.push(line);
  }
  flush();
}

const LANG_NAMES = {
  py: 'Python', python: 'Python', js: 'JavaScript', javascript: 'JavaScript', ts: 'TypeScript', typescript: 'TypeScript',
  tsx: 'TSX', jsx: 'JSX', rs: 'Rust', rust: 'Rust', go: 'Go', java: 'Java', kt: 'Kotlin', kotlin: 'Kotlin', c: 'C',
  cpp: 'C++', 'c++': 'C++', cs: 'C#', csharp: 'C#', rb: 'Ruby', ruby: 'Ruby', php: 'PHP', sh: 'Shell', bash: 'Bash',
  shell: 'Shell', zsh: 'Shell', ps1: 'PowerShell', powershell: 'PowerShell', json: 'JSON', yaml: 'YAML', yml: 'YAML',
  toml: 'TOML', html: 'HTML', css: 'CSS', scss: 'SCSS', sql: 'SQL', xml: 'XML', md: 'Markdown', markdown: 'Markdown',
  swift: 'Swift', dart: 'Dart', lua: 'Lua', diff: 'Diff', text: 'Text', txt: 'Text',
};

function mdInto(parent, text) {
  const parts = String(text == null ? '' : text).split('```');
  parts.forEach((part, i) => {
    if (i % 2 === 1) {
      const nl = part.indexOf('\n');
      const lang = nl >= 0 && /^[\w+#.-]*$/.test(part.slice(0, nl).trim()) ? part.slice(0, nl).trim() : '';
      const code = (nl >= 0 && lang ? part.slice(nl + 1) : nl >= 0 && !part.slice(0, nl).trim() ? part.slice(nl + 1) : part).replace(/\n+$/, '');
      const box = el('div', 'code-box');
      const head = el('div', 'code-head');
      const label = LANG_NAMES[lang.toLowerCase()] || lang || 'Code';
      head.appendChild(el('span', null, label));
      // 代码块顶栏：复制 + 展开成全屏文件页（同 Claude 应用）。
      const acts = el('span', 'code-acts');
      const cpy = el('button', 'code-ic');
      cpy.type = 'button';
      cpy.setAttribute('aria-label', 'Copy code');
      cpy.innerHTML = dvIcon('copy', 17);
      cpy.addEventListener('click', () => copyText(code));
      const exp = el('button', 'code-ic');
      exp.type = 'button';
      exp.setAttribute('aria-label', 'Expand code');
      exp.innerHTML = '<svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 4h6v6M10 20H4v-6M20 4l-6.5 6.5M4 20l6.5-6.5"/></svg>';
      exp.addEventListener('click', () => openDocSheet({ title: label === 'Code' ? 'Code' : label + ' code', text: code, copyIcon: true }));
      acts.append(cpy, exp);
      head.appendChild(acts);
      const pre = el('pre');
      pre.appendChild(el('code', null, code));
      box.append(head, pre);
      parent.appendChild(box);
    } else if (part) {
      textInto(parent, i > 0 ? part.replace(/^\n/, '') : part);
    }
  });
}

/* ---------- transcript model ---------- */

function newTurn(id) {
  return {
    id,
    userText: '',
    status: 'queued',
    error: '',
    createdAt: 0,
    finishedAt: 0,
    notes: [],
    segments: [],
    tools: new Map(),
    article: null,
    blocks: null,
    dirty: false,
  };
}

function turnFromView(view) {
  const turn = newTurn(view.id);
  turn.userText = view.userText || '';
  turn.status = view.status || 'completed';
  turn.error = view.error || '';
  turn.createdAt = view.createdAt || 0;
  turn.finishedAt = view.finishedAt || 0;
  for (const tool of view.toolCalls || []) turn.tools.set(tool.toolCallId, tool);
  // 修复：手机端完全不显示 thinking，用户分不清 AI 是否在工作；按 textOffset 把推理块插回原位置。
  const thoughts = (view.thoughts || []).filter((t) => t && t.text);
  const utf8 = new TextEncoder();
  let textBytes = 0;
  const flushThoughts = (all) => {
    while (thoughts.length && (all || (thoughts[0].textOffset || 0) <= textBytes)) {
      turn.segments.push({ type: 'thought', text: thoughts.shift().text });
    }
  };
  if (Array.isArray(view.segments) && view.segments.length) {
    for (const seg of view.segments) {
      flushThoughts(false);
      if (seg.type === 'text') textBytes += utf8.encode(seg.text || '').length;
      if (seg.type === 'text') turn.segments.push({ type: 'text', text: seg.text || '' });
      else if (seg.type === 'tool') turn.segments.push({ type: 'tool', id: seg.toolCallId });
      else if (seg.type === 'steer') turn.segments.push({ type: 'steer', text: seg.text || '' });
    }
    flushThoughts(true);
    for (const id of turn.tools.keys()) {
      if (!turn.segments.some((s) => s.type === 'tool' && s.id === id)) turn.segments.push({ type: 'tool', id });
    }
  } else {
    flushThoughts(true);
    if (view.assistantText) turn.segments.push({ type: 'text', text: view.assistantText });
    for (const id of turn.tools.keys()) turn.segments.push({ type: 'tool', id });
  }
  return turn;
}

function getTurn(id) {
  let turn = state.turns.get(id);
  if (!turn) {
    turn = newTurn(id);
    state.turns.set(id, turn);
    state.order.push(id);
  }
  return turn;
}

const TURN_PAGE = 30;
const TAIL_FIRST = 60;
const FLUSH_MS = 90;

let renderQueued = false;
let flushedAt = 0;
function markDirty(turn) {
  turn.dirty = true;
  if (renderQueued) return;
  renderQueued = true;
  const wait = Math.max(0, FLUSH_MS - (performance.now() - flushedAt));
  setTimeout(() => {
    requestAnimationFrame(() => {
      renderQueued = false;
      flushedAt = performance.now();
      flushTurns();
    });
  }, wait);
}

// Settings → Appearance → "Show thinking" changed: repaint every turn.
document.addEventListener('harness:thinking', () => {
  for (const turn of state.turns.values()) markDirty(turn);
});

function stickToBottom(box) {
  box.scrollTop = box.scrollHeight;
}

function scrollAnchor(box) {
  for (const node of box.querySelectorAll('article.turn')) {
    if (node.offsetTop + node.offsetHeight > box.scrollTop) {
      return { id: node.dataset.turn, offset: node.offsetTop - box.scrollTop, fromBottom: box.scrollHeight - box.scrollTop };
    }
  }
  return { id: '', offset: 0, fromBottom: box.scrollHeight - box.scrollTop };
}

function restoreAnchor(box, anchor) {
  let node = null;
  for (const article of box.querySelectorAll('article.turn')) {
    if (article.dataset.turn === anchor.id) node = article;
  }
  box.scrollTop = node ? node.offsetTop - anchor.offset : box.scrollHeight - anchor.fromBottom;
}

function earlierButton() {
  let btn = $('#earlier');
  if (state.hidden <= 0 && state.omitted <= 0) {
    if (btn) btn.remove();
    return null;
  }
  if (!btn) {
    btn = el('button', 'earlier', 'Show earlier messages');
    btn.id = 'earlier';
    btn.type = 'button';
    btn.addEventListener('click', () => showEarlier().catch(() => undefined));
  }
  return btn;
}

async function showEarlier() {
  const box = $('#turns');
  const anchor = scrollAnchor(box);
  state.follow = false;
  if (state.hidden > 0) {
    state.hidden = Math.max(0, state.hidden - TURN_PAGE);
    flushTurns();
  } else if (state.omitted > 0 && state.sessionId) {
    state.tail *= 3;
    state.reveal = TURN_PAGE;
    await openSession(state.sessionId);
  }
  restoreAnchor(box, anchor);
}

function flushTurns() {
  const box = $('#turns');
  const more = earlierButton();
  if (more && box.firstChild !== more) box.insertBefore(more, box.firstChild);
  let anchor = more;
  state.order.forEach((id, index) => {
    const turn = state.turns.get(id);
    if (!turn) return;
    const visible = index >= state.hidden && (turn.status !== 'queued' || turn.segments.length > 0);
    if (!visible) {
      if (turn.article) {
        turn.article.remove();
        turn.article = null;
        turn.blocks = null;
      }
      return;
    }
    if (!turn.article || turn.dirty) {
      patchTurn(turn);
      turn.dirty = false;
    }
    const want = anchor ? anchor.nextSibling : box.firstChild;
    if (want !== turn.article) box.insertBefore(turn.article, want);
    anchor = turn.article;
  });
  emptyHero(box);
  for (const pending of state.optimistic) {
    if (pending.node.parentNode !== box || pending.node !== box.lastChild) box.appendChild(pending.node);
  }
  if (state.follow) stickToBottom(box);
  updateBusy();
}

const COPY_SVG =
  '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>';
const clockFmt = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' });

function fmtClock(ms) {
  if (!ms) return '';
  try {
    return clockFmt.format(new Date(ms));
  } catch (_) {
    return '';
  }
}

async function copyText(text) {
  const value = String(text || '');
  if (!value) return;
  try {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      await navigator.clipboard.writeText(value);
      toast('Copied');
      return;
    }
  } catch (_) {
    /* fallback below for non-HTTPS LAN/WebView */
  }
  try {
    const ta = document.createElement('textarea');
    ta.value = value;
    ta.setAttribute('readonly', '');
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    document.execCommand('copy');
    ta.remove();
    toast('Copied');
  } catch (_) {
    toast('Could not copy');
  }
}

async function retryTurn(turnId, btn) {
  if (!state.sessionId || !turnId) return;
  if (btn) btn.disabled = true;
  try {
    await rpc('retry_turn', { sessionId: state.sessionId, turnId });
    toast('Retrying turn…');
  } catch (err) {
    if (!(err instanceof Unauthorized)) toast('Retry failed: ' + err.message);
  } finally {
    if (btn) btn.disabled = false;
  }
}

function msgMeta(text, ts, role, turnId) {
  const row = el('div', 'msg-meta ' + role);
  const timeStr = fmtClock(ts);
  const copyBtn = el('button', 'msg-copy');
  copyBtn.type = 'button';
  copyBtn.setAttribute('aria-label', 'Copy message');
  copyBtn.innerHTML = COPY_SVG;
  copyBtn.addEventListener('click', () => copyText(text));
  if (role === 'user') {
    if (timeStr) row.appendChild(el('span', 'msg-time', timeStr));
    row.appendChild(copyBtn);
  } else {
    row.appendChild(copyBtn);
    if (turnId) {
      const retry = el('button', 'msg-retry', 'Retry');
      retry.type = 'button';
      retry.addEventListener('click', () => retryTurn(turnId, retry));
      row.appendChild(retry);
    }
    if (timeStr) row.appendChild(el('span', 'msg-time', timeStr));
  }
  return row;
}

function userBubble(text, attachments) {
  const bubble = el('div', 'bubble user');
  const body = el('div', 'msg-body');
  mdInto(body, text);
  bubble.appendChild(body);
  if (attachments && attachments.length) {
    const row = el('div', 'msg-attach');
    for (const item of attachments) row.appendChild(el('span', null, clip(item.name, 40)));
    bubble.appendChild(row);
  }
  return bubble;
}

function agentBubble(text) {
  const bubble = el('div', 'bubble agent');
  const body = el('div', 'msg-body');
  mdInto(body, text);
  bubble.appendChild(body);
  return bubble;
}

function turnBlocks(turn) {
  const blocks = [];
  const note = (key, cls, text) => blocks.push({ key, sig: cls + '|' + text, make: () => el('div', cls, text) });
  if (turn.userText) {
    blocks.push({ key: 'user', sig: turn.userText, make: () => userBubble(turn.userText) });
    blocks.push({
      key: 'umeta',
      sig: turn.userText + '|' + (turn.createdAt || 0),
      make: () => msgMeta(turn.userText, turn.createdAt, 'user'),
    });
  }
  let textBuf = '';
  let allAgentText = [];
  let count = 0;
  const flushText = () => {
    if (!textBuf) return;
    const text = textBuf;
    textBuf = '';
    allAgentText.push(text);
    blocks.push({ key: 'text' + count++, sig: text, make: () => agentBubble(text) });
  };
  const lastSeg = turn.segments[turn.segments.length - 1];
  const shown = showThinking();
  let toolRun = [];
  let toolGroupIdx = 0;
  const flushTools = () => {
    if (!toolRun.length) return;
    const tools = toolRun;
    toolRun = [];
    const gKey = turn.id + ':tg:' + toolGroupIdx++;
    const sig = tools.map((t) => t.toolCallId + ':' + (t.status || '') + ':' + (t.title || '') + ':' + ((t.content && t.content.length) || 0)).join('|');
    blocks.push({ key: gKey, sig, make: () => toolGroupCard(gKey, tools) });
  };
  turn.segments.forEach((seg, idx) => {
    if (seg.type === 'thought') {
      flushText();
      flushTools();
      const live = BUSY.has(turn.status) && seg === lastSeg;
      // 关闭显示时只在正在思考时留一行 “Thinking…”。
      if (!shown && !live) return;
      const key = turn.id + ':' + idx;
      const text = seg.text;
      blocks.push({ key: 'thought' + idx, sig: shown + '|' + live + '|' + text, make: () => thoughtNode(el, key, text, live) });
    } else if (seg.type === 'text') {
      flushTools();
      textBuf += seg.text;
    } else if (seg.type === 'tool') {
      const tool = turn.tools.get(seg.id);
      // Codex 的自动审批（Guardian Review）只在拒绝时显示。
      if (isQuietReview(tool)) return;
      flushText();
      if (tool) toolRun.push(tool);
    } else if (seg.type === 'steer') {
      flushText();
      flushTools();
      const text = seg.text;
      blocks.push({ key: 'steer' + count++, sig: text, make: () => userBubble(text) });
    }
  });
  flushText();
  flushTools();
  const agentCombined = allAgentText.join('\n\n').trim();
  const wsPath = (state.summary && state.summary.workspacePath) || '';
  const mediaPaths = extractMediaPaths(turn, wsPath);
  if (mediaPaths.length) {
    blocks.push({
      key: 'media',
      sig: mediaPaths.join('|'),
      make: () => mediaGalleryNode(mediaPaths),
    });
  }
  if (agentCombined && !BUSY.has(turn.status)) {
    const ts = turn.finishedAt || turn.createdAt || 0;
    blocks.push({
      key: 'ameta',
      sig: agentCombined + '|' + ts + '|' + turn.id,
      make: () => msgMeta(agentCombined, ts, 'agent', turn.id),
    });
  }
  if (turn.status === 'running' && !turn.segments.length) note('working', 'note', 'working…');
  turn.notes.forEach((item, i) => note('note' + i, 'note' + (item.err ? ' err' : ''), item.text));
  if (turn.error) note('end', 'note err', turn.error);
  else if (turn.status === 'failed' && !turn.notes.some((n) => n.err)) note('end', 'note err', 'Turn failed');
  else if (turn.status === 'cancelled') note('end', 'note', 'Stopped');
  else if (turn.status === 'interrupted') note('end', 'note', 'Interrupted');
  else if (turn.status === 'paused') note('end', 'note', 'Paused: every agent is out of quota');
  return blocks;
}

function patchTurn(turn) {
  if (!turn.article) {
    turn.article = el('article', 'turn');
    turn.article.dataset.turn = turn.id;
    turn.blocks = null;
  }
  const article = turn.article;
  const previous = turn.blocks || new Map();
  const next = new Map();
  let anchor = null;
  for (const block of turnBlocks(turn)) {
    const old = previous.get(block.key);
    const node = old && old.sig === block.sig ? old.node : block.make();
    if (old && old.node !== node && old.node.open && 'open' in node) node.open = true;
    next.set(block.key, { sig: block.sig, node });
    const want = anchor ? anchor.nextSibling : article.firstChild;
    if (want !== node) article.insertBefore(node, want);
    anchor = node;
  }
  while (anchor ? anchor.nextSibling : article.firstChild) {
    article.removeChild(anchor ? anchor.nextSibling : article.firstChild);
  }
  turn.blocks = next;
}

const TOOL_STATUS = { pending: 'pending', inProgress: 'running', completed: 'done', failed: 'failed' };
const CHEV_RIGHT_SVG =
  '<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m9 6 6 6-6 6"/></svg>';

function toolKindIcon(tool) {
  const k = String((tool && (tool.kind || tool.title)) || '').toLowerCase();
  if (/read|view|open|cat/.test(k)) return '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z"/><circle cx="12" cy="12" r="3"/></svg>';
  if (/edit|write|patch|create|update/.test(k)) return '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3a2.83 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z"/></svg>';
  if (/search|grep|find|glob/.test(k)) return '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>';
  if (/web|http|fetch|url|browser/.test(k)) return '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/></svg>';
  return '<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 4 3-4 3M12 16h6"/></svg>';
}

function diffTotals(tools) {
  let added = 0;
  let removed = 0;
  let hasDiff = false;
  for (const tool of tools) {
    for (const item of tool.content || []) {
      if (item && item.type === 'diff') {
        hasDiff = true;
        if (item.newText) added += String(item.newText).split('\n').length;
        if (item.oldText) removed += String(item.oldText).split('\n').length;
      }
    }
  }
  return { hasDiff, added, removed };
}

function toolGroupCard(groupKey, tools) {
  const wrap = el('details', 'tool-group');
  const failedCount = tools.filter((t) => t.status === 'failed').length;
  const activeTool = tools.find((t) => t.status === 'inProgress' || t.status === 'pending');
  if (state.openTools.has(groupKey) || failedCount > 0) wrap.open = true;
  wrap.addEventListener('toggle', () => {
    if (wrap.open) state.openTools.add(groupKey);
    else state.openTools.delete(groupKey);
  });

  const summary = el('summary');
  const chev = el('span', 'tg-chev');
  chev.innerHTML = CHEV_RIGHT_SVG;
  summary.appendChild(chev);

  const label = activeTool
    ? (activeTool.title || activeTool.kind || 'Running step')
    : tools.length === 1
      ? (tools[0].title || tools[0].kind || '1 step')
      : (tools[tools.length - 1].title || (tools.length + ' steps'));
  summary.appendChild(el('span', 'tg-title', label));

  const totals = diffTotals(tools);
  if (failedCount > 0) {
    summary.appendChild(el('span', 'tg-badge is-bad', failedCount + ' of ' + tools.length + ' failed'));
  } else if (activeTool) {
    summary.appendChild(el('span', 'tg-badge is-run', 'Running'));
  } else if (totals.hasDiff) {
    const d = el('span', 'tg-delta');
    if (totals.added) d.appendChild(el('span', 'tg-add', '+' + totals.added));
    if (totals.removed) d.appendChild(el('span', 'tg-del', '−' + totals.removed));
    summary.appendChild(d);
  } else if (tools.length > 1) {
    summary.appendChild(el('span', 'tg-delta', tools.length + ' steps'));
  }
  wrap.appendChild(summary);

  const list = el('div', 'tg-list');
  for (const tool of tools) list.appendChild(toolCard(tool));
  wrap.appendChild(list);
  return wrap;
}

function prettyJson(text) {
  if (!text) return '';
  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch (err) {
    return String(text);
  }
}

// 修复：命令显示成多层转义的 JSON；与桌面端一样改为命令文本加工作目录。
const SHELL_FIELDS = new Set(['command', 'cwd', 'description', 'timeout', 'run_in_background']);
function toolInput(raw) {
  try {
    const obj = typeof raw === 'string' ? JSON.parse(raw) : raw;
    if (obj && typeof obj.command === 'string' && obj.command.trim() && Object.keys(obj).every((k) => SHELL_FIELDS.has(k))) {
      return obj.command.trim() + (obj.cwd ? '\n\nFolder: ' + obj.cwd : '');
    }
  } catch (_) { /* clipped or plain text: shown as it is */ }
  return prettyJson(raw);
}

function mergeTool(prev, next) {
  if (!prev) return next;
  const out = Object.assign({}, prev);
  for (const [key, value] of Object.entries(next)) {
    if (value === null || value === undefined || value === '') continue;
    if (Array.isArray(value) && value.length === 0) continue;
    out[key] = value;
  }
  return out;
}

function isQuietReview(tool) {
  return Boolean(tool) && String(tool.toolCallId).startsWith('guardian_assessment:') && tool.status !== 'failed';
}

function toolCard(tool) {
  const card = el('details', 'tool');
  card.dataset.status = tool.status || 'pending';
  if (state.openTools.has(tool.toolCallId) || tool.status === 'failed') card.open = true;
  card.addEventListener('toggle', () => {
    if (card.open) state.openTools.add(tool.toolCallId);
    else state.openTools.delete(tool.toolCallId);
  });
  const summary = el('summary');
  const ico = el('span', 't-ico');
  ico.setAttribute('aria-hidden', 'true');
  ico.innerHTML = toolKindIcon(tool);
  summary.appendChild(ico);
  summary.appendChild(el('span', 't-title', tool.title || tool.kind || 'Tool call'));
  summary.appendChild(el('span', 't-status', TOOL_STATUS[tool.status] || 'pending'));
  card.appendChild(summary);
  const body = el('div', 't-body');
  for (const loc of tool.locations || []) body.appendChild(el('pre', null, loc.path + (loc.line ? ':' + loc.line : '')));
  const input = toolInput(tool.rawInput);
  if (input) body.appendChild(el('pre', null, clip(input, 4000)));
  for (const item of tool.content || []) {
    if (item.type === 'text' && item.text) body.appendChild(el('pre', null, clip(item.text, 6000)));
    else if (item.type === 'diff') body.appendChild(diffNode(item));
    else if (item.type === 'terminal') body.appendChild(el('pre', null, 'terminal ' + item.terminalId));
  }
  const output = prettyJson(tool.rawOutput);
  if (output) body.appendChild(el('pre', null, clip(output, 6000)));
  card.appendChild(body);
  return card;
}

function diffNode(item) {
  const oldLines = item.oldText ? String(item.oldText).split('\n').slice(0, 60) : [];
  const newLines = item.newText ? String(item.newText).split('\n').slice(0, 80) : [];
  const box = el('div', 'diff-box');
  const head = el('div', 'diff-head');
  head.appendChild(el('span', null, 'Diff · ' + (baseName(item.path) || item.path || 'file')));
  const stat = el('span', 'diff-stat');
  if (newLines.length) stat.appendChild(el('span', 'diff-add', '+' + newLines.length));
  if (oldLines.length) stat.appendChild(el('span', 'diff-del', '−' + oldLines.length));
  head.appendChild(stat);
  box.appendChild(head);
  const lines = el('div', 'diff-lines');
  for (const l of oldLines) lines.appendChild(el('div', 'diff-line is-del', '- ' + l));
  for (const l of newLines) lines.appendChild(el('div', 'diff-line is-add', '+ ' + l));
  box.appendChild(lines);
  return box;
}

let sessionBusy = false;
function updateComposerActions() {
  const input = $('#input');
  const ready = Boolean((input && input.value.trim()) || state.attachments.length);
  const stopBtn = $('#stop');
  const sendBtn = $('#send');
  const steerBtn = $('#steer-btn');
  if (stopBtn) stopBtn.hidden = !sessionBusy;
  if (steerBtn) steerBtn.hidden = !(sessionBusy && input && input.value.trim());
  if (sendBtn) {
    // 运行中且输入框为空时只展示红色停止键，有文字或附件时保留发送键以便排队。
    sendBtn.hidden = sessionBusy && !ready;
    sendBtn.classList.toggle('is-ready', ready);
  }
}

function updateBusy() {
  let busy = false;
  for (const turn of state.turns.values()) if (BUSY.has(turn.status)) busy = true;
  sessionBusy = busy;
  updateComposerActions();
  showWorking(busy);
}

// "Working 12s" chip above the composer; counts from when this phone first saw the turn busy.
let workingSince = 0;
let workingTimer = 0;
function showWorking(busy) {
  const chip = $('#working');
  if (!busy) {
    workingSince = 0;
    clearInterval(workingTimer);
    workingTimer = 0;
    chip.hidden = true;
    return;
  }
  if (!workingSince) workingSince = Date.now();
  const paint = () => {
    const secs = Math.max(0, Math.round((Date.now() - workingSince) / 1000));
    $('#working-t').textContent = 'Working ' + (secs < 60 ? secs + 's' : Math.floor(secs / 60) + 'm ' + (secs % 60) + 's');
  };
  paint();
  if (!workingTimer) workingTimer = setInterval(paint, 1000);
  chip.hidden = false;
}

// Empty chat: a prompt instead of a blank page (CSS hides it as soon as anything else is in #turns).
function emptyHero(box) {
  let hero = box.querySelector('.turns-hero');
  if (state.order.length) {
    if (hero) hero.remove();
    return;
  }
  if (!hero) {
    hero = el('div', 'turns-hero');
    hero.appendChild(el('h3'));
    hero.appendChild(el('p', '', 'Write below to start. The agent runs on your computer.'));
    box.appendChild(hero);
  }
  const h3 = hero.querySelector('h3');
  h3.textContent = 'What should we build in ';
  h3.appendChild(el('em', '', baseName(state.summary && state.summary.workspacePath) || 'this project'));
  h3.appendChild(document.createTextNode('?'));
}

/* ---------- open session ---------- */

async function openSession(id) {
  if (!id) return;
  const isSame = state.sessionId === id;
  show('session');
  if (!isSame) {
    showWorking(false);
    $('#s-title').textContent = 'Loading…';
    $('#turns').textContent = '';
    $('#perms').textContent = '';
    $('#input').value = '';
    autoGrow($('#input'));
    state.offlineDismissed = false;
    // attachments belong to the composer of the session they were picked in
    state.attachments = [];
    renderAttachments();
    state.tail = TAIL_FIRST;
    state.reveal = 0;
    state.follow = true;
  }
  state.sessionId = id;
  state.opening = id;
  state.buffer = [];
  if (!state.agents.size) await loadAgents().catch(() => undefined);
  let detail;
  try {
    detail = await rpc('open_session', { sessionId: id, tail: state.tail });
  } catch (err) {
    if (state.opening === id) state.opening = null;
    if (err instanceof Unauthorized) return;
    const cached = state.detailCache.get(id);
    if (cached) applyDetail(cached, isSame);
    else {
      const known = state.sessions.find((s) => s.id === id);
      if (known) {
        state.summary = known;
        renderHeader();
      } else {
        $('#s-title').textContent = 'Session';
      }
    }
    setOffline(true);
    return;
  }
  if (state.sessionId !== id) return;
  state.detailCache.set(id, detail);
  setOffline(false);
  applyDetail(detail, isSame);
  if (detail && detail.summary && detail.summary.unread) {
    detail.summary.unread = false;
    rpcSoft('set_unread', { sessionId: id, unread: false }, null);
  }
  const buffered = state.buffer;
  state.opening = null;
  state.buffer = [];
  for (const event of buffered) applySessionEvent(event);
  loadPickers();
}

function applyDetail(detail, keep) {
  const box = $('#turns');
  const anchor = scrollAnchor(box);
  const shown = keep ? state.order.length - state.hidden : 0;
  state.summary = detail.summary || null;
  state.eventSeq = detail.eventSeq || 0;
  state.omitted = detail.omittedTurns || 0;
  state.turns = new Map();
  state.order = [];
  state.perms = new Map();
  state.subs = new Map();
  for (const pending of state.optimistic) pending.node.remove();
  state.optimistic = [];
  $('#turns').textContent = '';
  $('#perms').textContent = '';
  const turns = (detail.turns || []).slice().sort((a, b) => (a.seq || 0) - (b.seq || 0));
  for (const view of turns) {
    state.turns.set(view.id, turnFromView(view));
    state.order.push(view.id);
  }
  state.hidden = Math.max(0, state.order.length - Math.max(TURN_PAGE, shown) - state.reveal);
  state.reveal = 0;
  const queued = new Set(detail.queue || []);
  state.queue = (detail.queue || []).map((turnId) => ({
    turnId,
    userText: (state.turns.get(turnId) && state.turns.get(turnId).userText) || '',
  }));
  for (const turn of state.turns.values()) {
    if (turn.status === 'queued' && !queued.has(turn.id)) state.queue.push({ turnId: turn.id, userText: turn.userText });
  }
  for (const req of detail.pendingPermissions || []) addPermission(req);
  for (const sub of detail.subagents || []) state.subs.set(sub.sessionId, sub);
  renderHeader();
  renderQueue();
  renderSubagents();
  flushTurns();
  if (keep && !state.follow) {
    restoreAnchor(box, anchor);
  } else {
    state.follow = true;
    stickToBottom(box);
  }
}

function renderHeader() {
  const s = state.summary;
  $('#s-title').textContent = (s && (s.title || baseName(s.workspacePath))) || 'Session';
  const aName = agentName(s && s.activeAgent);
  const host = (state.host || '').trim();
  $('#s-agent').textContent = host && aName !== '—' ? aName + ' on ' + host : aName;
  const logoHost = $('#s-agent-logo');
  if (logoHost) {
    logoHost.textContent = '';
    if (s && s.activeAgent) logoHost.appendChild(agentGlyph(s.activeAgent, 12));
  }
  $('#s-agent').parentElement.dataset.agent = agentTone(s && s.activeAgent);
  $('#s-proj').textContent = (s && s.title && baseName(s.workspacePath)) || '';
  $('#back').setAttribute('aria-label', state.stack.length ? 'Back to parent session' : 'Back to sessions');
}

function openChatMenu() {
  const existing = document.querySelector('.chat-menu-ov');
  if (existing) { existing.remove(); return; }
  const ov = el('div', 'chat-menu-ov');
  const box = el('div', 'chat-menu');
  box.setAttribute('role', 'menu');
  const close = () => ov.remove();
  const addItem = (label, sub, fn) => {
    const b = el('button', 'chat-menu-item');
    b.type = 'button';
    b.setAttribute('role', 'menuitem');
    b.appendChild(el('span', null, label));
    if (sub) b.appendChild(el('span', 'chat-menu-sub', sub));
    b.addEventListener('click', () => { close(); fn(); });
    box.appendChild(b);
  };
  const subs = [...state.subs.values()].filter((s) => s.parentId === state.sessionId);
  addItem('Subagents', subs.length ? String(subs.length) : '', () => {
    openSubagents({
      parentId: state.sessionId || '',
      parentTitle: (state.summary && (state.summary.title || baseName(state.summary.workspacePath))) || 'Session',
      subs,
    });
  });
  addItem('Model and options', '', () => openPicker());
  addItem('Refresh session', '', () => { if (state.sessionId) openSession(state.sessionId); });
  addItem('Home', '', () => {
    history.replaceState(null, '', HOME);
    leaveSession();
    loadList().catch(() => undefined);
  });
  ov.addEventListener('click', (e) => { if (e.target === ov) close(); });
  ov.appendChild(box);
  document.body.appendChild(ov);
}

/* ---------- permissions (bottom sheet) ---------- */

const ALLOW = new Set(['allow_once', 'allow_always']);

function extractPermissionCommand(rawInput) {
  if (!rawInput) return { cmd: '', desc: '' };
  if (typeof rawInput === 'string') {
    try {
      const obj = JSON.parse(rawInput);
      if (obj && typeof obj === 'object') {
        const cmd = obj.command || obj.cmd || obj.CommandLine || obj.script || '';
        const desc = obj.description || obj.reason || '';
        if (cmd) return { cmd: String(cmd), desc: String(desc || '') };
      }
    } catch (_) {
      return { cmd: rawInput, desc: '' };
    }
    return { cmd: prettyJson(rawInput), desc: '' };
  }
  if (typeof rawInput === 'object') {
    const cmd = rawInput.command || rawInput.cmd || rawInput.CommandLine || '';
    const desc = rawInput.description || rawInput.reason || '';
    if (cmd) return { cmd: String(cmd), desc: String(desc || '') };
    return { cmd: JSON.stringify(rawInput, null, 2), desc: '' };
  }
  return { cmd: '', desc: '' };
}

function addPermission(req) {
  if (!req || !req.requestId || state.perms.has(req.requestId)) return;
  const card = el('div', 'perm');
  card.setAttribute('role', 'dialog');
  card.setAttribute('aria-label', 'Approval needed');
  const tool = req.tool || {};
  const parsed = extractPermissionCommand(tool.rawInput);

  card.appendChild(el('span', 'perm-grab'));

  const top = el('div', 'perm-top');
  top.appendChild(agentAvatar(req.agent, agentName(req.agent)));
  const col = el('div', 'perm-head-col');
  col.appendChild(el('div', 'p-head', tool.title || tool.kind || 'Approval needed'));
  const subText = parsed.desc || [agentName(req.agent), tool.kind].filter(Boolean).join(' · ');
  if (subText) col.appendChild(el('div', 'p-sub', subText));
  top.appendChild(col);
  card.appendChild(top);

  if (parsed.cmd) {
    card.appendChild(el('pre', 'p-cmd', clip(parsed.cmd, 600)));
  }

  const options = Array.isArray(req.options) ? req.options : [];
  const primaryAllow = options.find((o) => o.kind === 'allow_once') || options.find((o) => ALLOW.has(o.kind)) || null;
  const primaryReject = options.find((o) => o.kind === 'reject_once') || options.find((o) => !ALLOW.has(o.kind) && o !== primaryAllow) || null;
  const extras = options.filter((o) => o !== primaryAllow && o !== primaryReject);

  const actsWrap = el('div', 'p-acts');
  if (primaryAllow || primaryReject) {
    const row = el('div', 'p-acts-row' + (!(primaryAllow && primaryReject) ? ' is-single' : ''));
    if (primaryAllow) {
      const btn = el('button', 'btn approve', primaryAllow.name || (primaryAllow.kind === 'allow_once' ? 'Run once' : 'Always allow'));
      btn.type = 'button';
      btn.addEventListener('click', () => respondPermission(req.requestId, primaryAllow.optionId, card));
      row.appendChild(btn);
    }
    if (primaryReject) {
      const btn = el('button', 'btn', primaryReject.name || 'Say no');
      btn.type = 'button';
      btn.addEventListener('click', () => respondPermission(req.requestId, primaryReject.optionId, card));
      row.appendChild(btn);
    }
    actsWrap.appendChild(row);
  }
  if (extras.length) {
    const ex = el('div', 'p-acts-extra');
    for (const option of extras) {
      const btn = el('button', 'p-link-btn', option.name || (ALLOW.has(option.kind) ? 'Always allow' : 'Deny'));
      btn.type = 'button';
      btn.addEventListener('click', () => respondPermission(req.requestId, option.optionId, card));
      ex.appendChild(btn);
    }
    actsWrap.appendChild(ex);
  }
  card.appendChild(actsWrap);
  $('#perms').appendChild(card);
  state.perms.set(req.requestId, card);
}

async function respondPermission(requestId, optionId, acts) {
  for (const btn of acts.querySelectorAll('button')) btn.disabled = true;
  try {
    await rpc('respond_permission', { sessionId: state.sessionId, requestId, optionId });
    dropPermission(requestId);
  } catch (err) {
    for (const btn of acts.querySelectorAll('button')) btn.disabled = false;
    if (!(err instanceof Unauthorized)) toast('Permission reply failed: ' + err.message);
  }
}

function dropPermission(requestId) {
  const card = state.perms.get(requestId);
  if (card) card.remove();
  state.perms.delete(requestId);
}

/* ---------- queue ---------- */

function renderQueue() {
  const list = $('#queue');
  list.textContent = '';
  const localItems = state.offlineQueue.filter((q) => q.sessionId === state.sessionId);
  $('#queue-wrap').hidden = state.queue.length === 0 && localItems.length === 0;
  for (const item of state.queue) {
    const li = el('li');
    li.appendChild(el('span', 'q-text', clip(item.userText || 'Queued message', 140)));
    const x = el('button', 'q-x', '✕');
    x.type = 'button';
    x.setAttribute('aria-label', 'Cancel queued message');
    x.addEventListener('click', () => cancelQueued(item.turnId, x));
    li.appendChild(x);
    list.appendChild(li);
  }
  for (const item of localItems) {
    const li = el('li');
    li.appendChild(el('span', 'q-text', 'Send when connected: ' + clip(item.text, 120)));
    const x = el('button', 'q-x', '✕');
    x.type = 'button';
    x.setAttribute('aria-label', 'Remove pending message');
    x.addEventListener('click', () => {
      state.offlineQueue = state.offlineQueue.filter((q) => q.clientMessageId !== item.clientMessageId);
      renderQueue();
    });
    li.appendChild(x);
    list.appendChild(li);
  }
}

async function flushOfflineQueue() {
  if (!state.offlineQueue.length || state.offline) return;
  const pending = state.offlineQueue.slice();
  for (const item of pending) {
    try {
      await rpc('send_message', {
        sessionId: item.sessionId,
        text: item.text,
        agent: null,
        clientMessageId: item.clientMessageId,
        context: [],
      });
      state.offlineQueue = state.offlineQueue.filter((q) => q.clientMessageId !== item.clientMessageId);
    } catch (_) {
      break;
    }
  }
  renderQueue();
}

async function cancelQueued(turnId, btn) {
  btn.disabled = true;
  try {
    await rpc('cancel_queued', { sessionId: state.sessionId, turnId });
    state.queue = state.queue.filter((q) => q.turnId !== turnId);
    renderQueue();
  } catch (err) {
    btn.disabled = false;
    if (!(err instanceof Unauthorized)) toast('Cancel failed: ' + err.message);
  }
}

/* ---------- subagents ---------- */

function renderSubagents() {
  const subs = [...state.subs.values()].filter((s) => s.parentId === state.sessionId);
  const btn = $('#subs-btn');
  const badge = $('#subs-badge');
  if (btn && badge) {
    badge.textContent = String(subs.length);
    badge.hidden = subs.length === 0;
    btn.classList.toggle('has-subs', subs.length > 0);
  }
  updateSubagents({
    parentId: state.sessionId || '',
    parentTitle: (state.summary && (state.summary.title || baseName(state.summary.workspacePath))) || 'Session',
    subs,
  });
}

function tickElapsed() {}

function openChild(childId) {
  if (state.sessionId) state.stack.push(state.sessionId);
  navigating = true;
  location.hash = sessionHash(childId);
}

/* ---------- mode / model ---------- */

function normalizeModels(data) {
  if (!data || typeof data !== 'object') return null;
  if (Array.isArray(data.available) && data.available.length) {
    return {
      current: data.current || '',
      available: data.available.map((item) => ({
        id: item.id,
        name: item.name || item.id,
        description: item.description || '',
      })),
    };
  }
  if (Array.isArray(data.availableModels) && data.availableModels.length) {
    return {
      current: data.currentModelId || data.current || '',
      available: data.availableModels.map((item) => ({
        id: item.modelId || item.id,
        name: item.displayName || item.name || item.modelId || item.id,
        description: item.description || '',
      })),
    };
  }
  return null;
}

function fillPicker(select, data) {
  select.textContent = '';
  const items = data && Array.isArray(data.available) ? data.available : [];
  if (!items.length) return false;
  for (const item of items) {
    const opt = el('option', null, item.name || item.id);
    opt.value = item.id;
    if (item.description) opt.title = item.description;
    select.appendChild(opt);
  }
  select.value = data.current || '';
  if (select.selectedIndex < 0 && select.options.length) select.selectedIndex = 0;
  return true;
}

// 修复：手机端模式菜单只列 agent 自带的模式，缺少桌面端的 Machine（完全权限，无需确认）。
const MACHINE_ID = 'harness:machine';
const DEFAULT_MODE_ID = 'harness:default';

/** Adds Machine to the mode list (and a Default entry when the agent has no modes of its own). */
function addMachineMode(select, on) {
  if (!select.options.length) {
    const plain = el('option', null, 'Default');
    plain.value = DEFAULT_MODE_ID;
    plain.title = 'The agent asks before changes and commands';
    select.appendChild(plain);
  }
  const opt = el('option', null, 'Machine');
  opt.value = MACHINE_ID;
  opt.title = 'Full access: no prompts, controls this computer';
  select.appendChild(opt);
  if (on) select.value = MACHINE_ID;
  else if (select.value === MACHINE_ID || select.selectedIndex < 0) select.selectedIndex = 0;
}

function selectedName(select) {
  const opt = select.options[select.selectedIndex];
  return opt ? opt.textContent : '';
}

const RESEARCH_KEY = 'harness.research';
function loadResearch() {
  try {
    const list = JSON.parse(localStorage.getItem(RESEARCH_KEY) || '[]');
    return new Set(Array.isArray(list) ? list : []);
  } catch (_) {
    return new Set();
  }
}

function researchOn() {
  return Boolean(state.sessionId && state.research.has(state.sessionId));
}

function toggleResearch() {
  if (!state.sessionId) return;
  if (!state.research.delete(state.sessionId)) state.research.add(state.sessionId);
  try {
    localStorage.setItem(RESEARCH_KEY, JSON.stringify([...state.research].slice(-200)));
  } catch (_) {}
  syncChip();
}

function syncChip() {
  const activeId = state.summary && state.summary.activeAgent;
  const model = selectedName($('#model-sel'));
  const effort = selectedName($('#effort-sel'));
  const mode = selectedName($('#mode-sel'));
  const iconBox = $('#chip-icon');
  if (iconBox) {
    iconBox.textContent = '';
    iconBox.appendChild(agentGlyph(activeId, 18));
  }
  const effortNode = $('#chip-effort');
  $('#chip-model').textContent = model || mode || agentName(activeId);
  effortNode.textContent = model || mode ? effort : '';
  effortNode.hidden = !effortNode.textContent;
  $('#model-chip').title = [agentName(activeId), model, effort, mode, researchOn() ? 'Deep research' : '']
    .filter(Boolean)
    .join(' · ');
  $('#model-chip').classList.toggle('research', researchOn());
}

function pickValue(select, value) {
  if (!select || select.value === value) return;
  select.value = value;
  syncChip();
  select.dispatchEvent(new Event('change'));
}

function agentChoices() {
  const usable = (a) => !a.availability || a.availability.state === 'available';
  const ordered = [];
  for (const id of state.fallbackOrder) {
    const hit = state.agents.get(id);
    if (hit && usable(hit)) ordered.push(hit);
  }
  for (const agent of state.agents.values()) {
    if (usable(agent) && !ordered.includes(agent)) ordered.push(agent);
  }
  return ordered;
}

async function switchAgentAndModel(agentId, modelId) {
  const id = state.sessionId;
  if (!id || !agentId) return;
  try {
    await rpc('set_active_agent', { sessionId: id, agent: agentId });
    if (state.sessionId !== id) return;
    if (state.summary) state.summary.activeAgent = agentId;
    renderHeader();
    syncChip();
    await loadPickers();
    if (state.sessionId !== id || !modelId) return;
    const modelSel = $('#model-sel');
    if (modelSel && Array.from(modelSel.options).some((o) => o.value === modelId)) {
      if (modelSel.value !== modelId) {
        modelSel.value = modelId;
        syncChip();
        await changeOption('model', modelId);
      }
    } else {
      await changeOption('model', modelId);
    }
  } catch (err) {
    if (!(err instanceof Unauthorized)) toast('Could not switch agent: ' + err.message);
  }
}

function findOption(options, id, categories) {
  const list = options && Array.isArray(options.options) ? options.options : [];
  const usable = (o) => Array.isArray(o.values) && o.values.length;
  return list.find((o) => o.id === id && usable(o))
    || list.find((o) => categories.includes(o.category) && usable(o))
    || null;
}

function optionList(option) {
  if (!option) return null;
  return {
    current: option.current || '',
    available: option.values.map((v) => ({ id: v.value, name: v.name, description: v.description })),
  };
}

let pickerToken = 0;
const configIds = { model: null, effort: null };
async function loadPickers() {
  const id = state.sessionId;
  if (!id) return;
  const token = ++pickerToken;
  const [modes, modelsRaw, config, machine] = await Promise.all([
    rpcSoft('list_modes', { sessionId: id }, null),
    rpcSoft('list_models', { sessionId: id }, null),
    rpcSoft('list_config_options', { sessionId: id }, null),
    rpcSoft('get_machine', { sessionId: id }, false),
  ]).catch(() => [null, null, null, false]);
  if (token !== pickerToken || state.sessionId !== id) return;
  const models = normalizeModels(modelsRaw);
  const hasModels = Boolean(models && models.available.length);
  const modelOption = hasModels ? null : findOption(config, 'model', ['model']);
  const effortOption = findOption(config, 'effort', ['thought_level', 'effort']);
  configIds.model = modelOption ? modelOption.id : null;
  configIds.effort = effortOption ? effortOption.id : null;
  const resolvedModels = hasModels ? models : optionList(modelOption);
  state.machine = machine === true;
  fillPicker($('#mode-sel'), modes);
  addMachineMode($('#mode-sel'), state.machine);
  fillPicker($('#model-sel'), resolvedModels);
  fillPicker($('#effort-sel'), optionList(effortOption));
  if (state.summary && state.summary.activeAgent && resolvedModels && resolvedModels.available.length) {
    cacheAgentModels(state.summary.activeAgent, resolvedModels.available);
  }
  syncChip();
  $('#pickers').hidden = false;
  syncPickerIfOpen();
}

async function changeOption(kind, value) {
  if (!value || !state.sessionId) return;
  const sel = $('#' + kind + '-sel');
  sel.disabled = true;
  try {
    const configId = configIds[kind];
    if (kind === 'mode' && value === MACHINE_ID) {
      await rpc('set_machine', { sessionId: state.sessionId, on: true });
      state.machine = true;
    } else if (kind === 'mode') {
      // Picking any other mode leaves Machine, as on the desktop.
      if (state.machine) {
        await rpc('set_machine', { sessionId: state.sessionId, on: false });
        state.machine = false;
      }
      if (value !== DEFAULT_MODE_ID) await rpc('set_mode', { sessionId: state.sessionId, modeId: value });
    } else if (configId) await rpc('set_config_option', { sessionId: state.sessionId, configId, value });
    else await rpc('set_model', { sessionId: state.sessionId, modelId: value });
  } catch (err) {
    if (!(err instanceof Unauthorized)) toast('Could not change ' + kind + ': ' + err.message);
    loadPickers();
  } finally {
    sel.disabled = false;
  }
}

/* ---------- composer ---------- */

const MAX_INPUT_LINES = 6;

// 输入框固定全宽堆叠布局，避免宽度随行数变化引起反复跳动；超过 6 行改为内部滚动。
// 修复：长文本输入时界面上下跳动——先把 height 设为 auto 再测量会让输入框和聊天列表瞬间塌缩再撑开。
// 改用一个不参与布局的影子 textarea 测量，只有行数真的变化时才改高度，并保持聊天贴底。
let inputMirror = null;
function measureInput(node) {
  if (!inputMirror || inputMirror.parentNode !== node.parentNode) {
    inputMirror = node.cloneNode(false);
    inputMirror.removeAttribute('id');
    inputMirror.setAttribute('aria-hidden', 'true');
    inputMirror.tabIndex = -1;
    inputMirror.style.cssText =
      'position:absolute;left:0;top:0;box-sizing:border-box;visibility:hidden;pointer-events:none;height:0;min-height:0;overflow:hidden;order:9';
    node.parentNode.appendChild(inputMirror);
  }
  inputMirror.style.width = node.getBoundingClientRect().width + 'px';
  inputMirror.value = node.value || node.placeholder || '';
  return inputMirror.scrollHeight;
}

function autoGrow(node) {
  const style = window.getComputedStyle(node);
  const line = parseFloat(style.lineHeight) || 22;
  const padding = (parseFloat(style.paddingTop) || 0) + (parseFloat(style.paddingBottom) || 0);
  const cap = Math.min(Math.round(line * MAX_INPUT_LINES + padding), Math.round(window.innerHeight * 0.36));
  const scrollH = measureInput(node);
  const next = Math.min(scrollH, cap) + 'px';
  if (node.style.height !== next) {
    const box = $('#turns');
    const follow = box && box.scrollHeight - box.scrollTop - box.clientHeight < 80;
    node.style.height = next;
    if (follow) stickToBottom(box);
  }
  node.style.overflowY = scrollH > cap ? 'auto' : 'hidden';
  updateComposerActions();
}

function closeAttachMenu() {
  const menu = $('#attach-menu');
  const btn = $('#attach');
  if (menu) menu.hidden = true;
  if (btn) btn.setAttribute('aria-expanded', 'false');
}

function toggleAttachMenu() {
  const menu = $('#attach-menu');
  const btn = $('#attach');
  if (!menu) return;
  const next = menu.hidden;
  menu.hidden = !next;
  if (btn) btn.setAttribute('aria-expanded', next ? 'true' : 'false');
}

function openFilePicker(accept) {
  closeAttachMenu();
  const input = $('#file-input');
  if (!input) return;
  input.accept = accept;
  input.click();
}

function newClientId() {
  const rand = crypto && crypto.getRandomValues ? crypto.getRandomValues(new Uint32Array(2)) : [Math.random() * 1e9, Date.now()];
  return 'phone-' + Date.now().toString(36) + '-' + Array.from(rand, (n) => Math.floor(n).toString(36)).join('');
}

/* ---------- attachments ---------- */

// chat::limits (crates/harness-core-api/src/chat.rs)
const MAX_ITEMS = 10;
const MAX_IMAGE_BYTES = 5 * 1024 * 1024;
const MAX_UPLOAD_BYTES = 25 * 1024 * 1024;
const MAX_IMAGE_EDGE = 2048;
const JPEG_QUALITY = 0.85;
const SMALL_PNG_BYTES = 1024 * 1024;

function fmtBytes(bytes) {
  if (bytes >= 1024 * 1024) return (bytes / 1024 / 1024).toFixed(1) + ' MB';
  if (bytes >= 1024) return Math.round(bytes / 1024) + ' KB';
  return bytes + ' B';
}

function renderAttachments() {
  const row = $('#attach-row');
  row.textContent = '';
  row.hidden = state.attachments.length === 0;
  for (const item of state.attachments) {
    const chip = el('div', 'att');
    if (item.thumb) {
      const img = el('img');
      img.src = item.thumb;
      img.alt = '';
      chip.appendChild(img);
    }
    chip.appendChild(el('span', 'att-name', item.name));
    const x = el('button', 'att-x', '×');
    x.type = 'button';
    x.setAttribute('aria-label', 'Remove ' + item.name);
    x.addEventListener('click', () => removeAttachment(item.id));
    chip.appendChild(x);
    row.appendChild(chip);
  }
  updateComposerActions();
}

function removeAttachment(id) {
  state.attachments = state.attachments.filter((item) => item.id !== id);
  renderAttachments();
}

function loadImage(file) {
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(file);
    const img = new Image();
    img.onload = () => {
      URL.revokeObjectURL(url);
      resolve(img);
    };
    img.onerror = () => {
      URL.revokeObjectURL(url);
      reject(new Error('not a readable image'));
    };
    img.src = url;
  });
}

function toBase64(buffer) {
  const bytes = new Uint8Array(buffer);
  let binary = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode.apply(null, bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

/* Downscale to MAX_IMAGE_EDGE (JPEG q0.85) so a phone photo stays small; small PNGs stay PNG. */
async function prepareImage(file) {
  if (file.type === 'image/png' && file.size <= SMALL_PNG_BYTES) {
    const dataBase64 = toBase64(await file.arrayBuffer());
    return { mime: 'image/png', dataBase64, thumb: 'data:image/png;base64,' + dataBase64 };
  }
  const img = await loadImage(file);
  const longEdge = Math.max(img.naturalWidth || 1, img.naturalHeight || 1);
  const scale = longEdge > MAX_IMAGE_EDGE ? MAX_IMAGE_EDGE / longEdge : 1;
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round((img.naturalWidth || 1) * scale));
  canvas.height = Math.max(1, Math.round((img.naturalHeight || 1) * scale));
  const ctx = canvas.getContext('2d');
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
  const dataUrl = canvas.toDataURL('image/jpeg', JPEG_QUALITY);
  const comma = dataUrl.indexOf(',');
  return { mime: 'image/jpeg', dataBase64: dataUrl.slice(comma + 1), thumb: dataUrl };
}

async function addFiles(files) {
  // FileList is live: iterating after the input was cleared skips the remaining files
  const list = Array.from(files || []);
  for (const file of list) {
    if (state.attachments.length >= MAX_ITEMS) {
      toast('At most ' + MAX_ITEMS + ' attachments per message');
      return;
    }
    if (file.size > MAX_UPLOAD_BYTES) {
      toast((file.name || 'file') + ' is larger than ' + fmtBytes(MAX_UPLOAD_BYTES));
      continue;
    }
    const name = file.name || (file.type.startsWith('image/') ? 'image' : 'file');
    try {
      if ((file.type || '').startsWith('image/')) {
        const prepared = await prepareImage(file);
        const bytes = Math.floor((prepared.dataBase64.length * 3) / 4);
        if (bytes > MAX_IMAGE_BYTES) {
          toast(name + ' is still larger than ' + fmtBytes(MAX_IMAGE_BYTES) + ' after downscaling');
          continue;
        }
        state.attachments.push({
          id: newClientId(),
          kind: 'image',
          name,
          mime: prepared.mime,
          dataBase64: prepared.dataBase64,
          thumb: prepared.thumb,
        });
      } else {
        state.attachments.push({
          id: newClientId(),
          kind: 'file',
          name,
          mime: file.type || 'application/octet-stream',
          file,
        });
      }
      renderAttachments();
    } catch (err) {
      toast('Could not attach ' + name + ': ' + err.message);
    }
  }
}

/* Non-image files: POST /api/v1/upload, then sent as ContextItem::File{path}. */
async function uploadAttachment(item) {
  const name = item.name.replace(/[^\x20-\x7E]/g, '_').slice(0, 100) || 'file';
  let res;
  try {
    res = await apiFetch('/api/v1/upload', {
      method: 'POST',
      credentials: 'same-origin',
      cache: 'no-store',
      headers: { 'content-type': item.mime || 'application/octet-stream', 'x-file-name': name },
      body: item.file,
    });
  } catch (err) {
    throw new Error('network error while uploading ' + item.name);
  }
  if (res.status === 401) {
    onUnauthorized();
    throw new Unauthorized('not paired');
  }
  if (res.status === 413) throw new Error(item.name + ' is larger than ' + fmtBytes(MAX_UPLOAD_BYTES));
  const data = await res.json().catch(() => null);
  if (!data || data.ok !== true || !data.path) {
    throw new Error(String((data && data.error) || 'upload failed (HTTP ' + res.status + ')'));
  }
  return data.path;
}

async function buildContext(items) {
  const context = [];
  for (const item of items) {
    if (item.kind === 'image') {
      context.push({ type: 'image', path: null, dataBase64: item.dataBase64, mime: item.mime });
    } else {
      context.push({ type: 'file', path: await uploadAttachment(item) });
    }
  }
  return context;
}

async function submitComposer() {
  const input = $('#input');
  const text = input.value.trim();
  const items = state.attachments.slice();
  if (!state.sessionId || (!text && !items.length)) return;
  if (state.offline && !items.length) {
    state.offlineQueue.push({
      sessionId: state.sessionId,
      text,
      clientMessageId: newClientId(),
    });
    input.value = '';
    autoGrow(input);
    renderQueue();
    toast('Saved. Will send when connected.');
    return;
  }
  // the core rejects empty text, so an attachment-only message gets a generated caption
  const caption = text || 'Attached: ' + items.map((item) => item.name).join(', ');
  input.value = '';
  autoGrow(input);
  const sent = await sendMessage(caption, items);
  if (sent) {
    state.attachments = state.attachments.filter((item) => !items.includes(item));
    renderAttachments();
  }
}

async function sendMessage(text, items) {
  const sessionId = state.sessionId;
  const clientMessageId = newClientId();
  const node = el('article', 'turn');
  const now = Date.now();
  node.appendChild(userBubble(text, items));
  node.appendChild(msgMeta(text, now, 'user'));
  const pending = { clientMessageId, text, node };
  state.optimistic.push(pending);
  const box = $('#turns');
  box.appendChild(node);
  state.follow = true;
  stickToBottom(box);
  try {
    const context = await buildContext(items || []);
    if (state.research.has(sessionId)) context.push({ type: 'research' });
    await rpc('send_message', { sessionId, text, agent: null, clientMessageId, context });
    if (!wsLive() && state.sessionId === sessionId) setTimeout(() => openSession(sessionId), 500);
    return true;
  } catch (err) {
    node.appendChild(el('div', 'note err', 'Not sent: ' + err.message));
    state.optimistic = state.optimistic.filter((p) => p !== pending);
    if (!(err instanceof Unauthorized)) toast('Send failed: ' + err.message);
    return false;
  }
}

function claimOptimistic(userText) {
  if (!state.optimistic.length) return;
  let index = state.optimistic.findIndex((p) => p.text === userText);
  if (index < 0) index = 0;
  const [pending] = state.optimistic.splice(index, 1);
  pending.node.remove();
}

async function steerTurn() {
  const input = $('#input');
  const text = input && input.value.trim();
  if (!state.sessionId || !text) return;
  const btn = $('#steer-btn');
  if (btn) btn.disabled = true;
  try {
    const context = await buildContext(state.attachments.slice());
    await rpc('steer', { sessionId: state.sessionId, text, agent: null, clientMessageId: newClientId(), context });
    input.value = '';
    state.attachments = [];
    renderAttachments();
    autoGrow(input);
    toast('Steered active turn');
  } catch (err) {
    if (!(err instanceof Unauthorized)) toast('Steer failed: ' + err.message);
  } finally {
    if (btn) btn.disabled = false;
  }
}

async function stopTurn() {
  if (!state.sessionId) return;
  const btn = $('#stop');
  btn.disabled = true;
  try {
    await rpc('stop', { sessionId: state.sessionId });
  } catch (err) {
    if (!(err instanceof Unauthorized)) toast('Stop failed: ' + err.message);
  } finally {
    btn.disabled = false;
  }
}

/* ---------- websocket ---------- */

function wsLive() {
  return !!state.socket && state.socket.readyState === WebSocket.OPEN;
}

function setConn(live) {
  const dot = $('#conn');
  dot.className = 'dot ' + (live ? 'live' : 'dead');
  dot.title = live ? 'live' : 'reconnecting';
  syncDrawer();
}

function renderSessionLost() {
  const host = $('#session-lost');
  const input = $('#input');
  if (input) input.placeholder = state.offline ? 'Write now, send later' : 'Ask anything';
  if (!host) return;
  const showLost = state.view === 'session' && state.offline && !state.offlineDismissed;
  host.hidden = !showLost;
  if (!showLost) {
    host.textContent = '';
    return;
  }
  host.textContent = '';
  const gap = el('div', 'nc-lost-gap');
  gap.setAttribute('aria-hidden', 'true');
  for (let i = 0; i < 15; i += 1) {
    gap.appendChild(el('i', i >= 5 && i <= 9 ? 'is-gap' : ''));
  }
  const comp = (state.host || '').trim() || 'The computer';
  const since = state.offlineSince ? ' since ' + timeFmt.format(new Date(state.offlineSince)) : '';
  host.append(
    gap,
    el('h2', 'nc-lost-h', comp + ' does not answer'),
    el('p', 'nc-lost-p', 'The computer is asleep or offline' + since + '. What you write is sent when it is back.'),
  );
  const acts = el('div', 'nc-lost-acts');
  const retry = el('button', 'btn primary', 'Try again');
  retry.type = 'button';
  retry.addEventListener('click', async () => {
    retry.disabled = true;
    state.backoff = BACKOFF_MIN;
    connect();
    const status = await getStatus();
    if (status && !status.unauthorized) {
      setOffline(false);
      if (state.sessionId) openSession(state.sessionId).catch(() => undefined);
    } else {
      retry.disabled = false;
      toast('Still offline');
    }
  });
  acts.appendChild(retry);
  const hasCached = Boolean(state.sessionId && (state.detailCache.has(state.sessionId) || state.order.length > 0));
  if (hasCached) {
    const read = el('button', 'btn', 'Read the last messages');
    read.type = 'button';
    read.addEventListener('click', () => {
      state.offlineDismissed = true;
      renderSessionLost();
      setOffline(state.offline);
    });
    acts.appendChild(read);
  }
  host.appendChild(acts);
}

function setOffline(offline) {
  const next = Boolean(offline);
  if (next && !state.offline) {
    state.offlineSince = Date.now();
    state.offlineDismissed = false;
  } else if (!next) {
    state.offlineSince = 0;
    state.offlineDismissed = false;
  }
  state.offline = next;
  const showBanner = next && !(state.view === 'session' && !state.offlineDismissed);
  $('#offline').hidden = !showBanner;
  renderSessionLost();
  syncDrawer();
}

function connect() {
  if (!state.authed) return;
  const cur = state.socket;
  if (cur && (cur.readyState === WebSocket.OPEN || cur.readyState === WebSocket.CONNECTING)) return;
  clearTimeout(state.retryTimer);
  let ws;
  try {
    ws = apiSocket('/api/v1/events');
  } catch (err) {
    scheduleReconnect();
    return;
  }
  state.socket = ws;
  state.seen = Date.now();
  ws.addEventListener('open', () => {
    state.seen = Date.now();
    state.backoff = BACKOFF_MIN;
    setConn(true);
    setOffline(false);
    flushOfflineQueue().catch(() => undefined);
    if (state.stale) {
      state.stale = false;
      resyncView();
    }
  });
  ws.addEventListener('message', (msg) => {
    if (state.socket === ws) state.seen = Date.now();
    let frame;
    try {
      frame = JSON.parse(msg.data);
    } catch (err) {
      return;
    }
    if (!frame || typeof frame !== 'object') return;
    if (frame.type === 'event') onEvent(frame.event);
    else if (frame.type === 'resync') resyncView();
  });
  ws.addEventListener('close', () => {
    if (state.socket === ws) state.socket = null;
    state.stale = true;
    setConn(false);
    scheduleReconnect();
  });
  ws.addEventListener('error', () => {
    try {
      ws.close();
    } catch (err) {
      /* closed */
    }
  });
}

/** Forgets a socket that stopped answering (its close event may never come) and opens a new one now. */
function dropSocket() {
  const ws = state.socket;
  if (!ws) return;
  state.socket = null;
  state.stale = true;
  setConn(false);
  try {
    ws.close();
  } catch (err) {
    /* closed */
  }
  state.backoff = BACKOFF_MIN;
  connect();
}

/** Checks a socket that looks open after the app was in the background; Android often kills it silently. */
function probeSocket() {
  const ws = state.socket;
  if (!wsLive()) {
    state.backoff = BACKOFF_MIN;
    connect();
    return;
  }
  if (Date.now() - state.seen > SILENT_MS) {
    dropSocket();
    return;
  }
  const asked = Date.now();
  try {
    ws.send('ping');
  } catch (err) {
    dropSocket();
    return;
  }
  setTimeout(() => {
    if (state.socket === ws && state.seen < asked) dropSocket();
  }, PROBE_MS);
}

function scheduleReconnect() {
  if (!state.authed) return;
  clearTimeout(state.retryTimer);
  const delay = state.backoff;
  state.backoff = Math.min(state.backoff * 2, BACKOFF_MAX);
  if (!navigator.onLine || delay >= 2000) setOffline(true);
  state.retryTimer = setTimeout(async () => {
    const status = await getStatus();
    if (status && status.unauthorized) {
      onUnauthorized();
      return;
    }
    connect();
  }, delay);
}

const RESYNC_MS = 4000;
let resyncTimer = 0;
let resyncedAt = 0;
function resyncView() {
  if (state.view === 'list') {
    scheduleListRefresh();
    return;
  }
  if (state.view !== 'session' || !state.sessionId || resyncTimer) return;
  resyncTimer = setTimeout(() => {
    resyncTimer = 0;
    resyncedAt = Date.now();
    if (state.view === 'session' && state.sessionId) openSession(state.sessionId);
  }, Math.max(0, RESYNC_MS - (Date.now() - resyncedAt)));
}

/* ---------- events ---------- */

function onEvent(event) {
  if (!event || !event.kind) return;
  const kind = event.kind;
  const type = kind.type;
  if (
    type === 'sessionCreated' ||
    type === 'sessionsChanged' ||
    type === 'turnStarted' ||
    type === 'turnFinished' ||
    type === 'permissionRequested' ||
    type === 'permissionResolved' ||
    type === 'queueChanged'
  ) {
    scheduleListRefresh();
    widgetEvent();
  }
  if (type === 'sessionUpdated' && kind.summary) {
    const idx = state.sessions.findIndex((s) => s.id === kind.summary.id);
    if (idx >= 0 && state.view === 'list') {
      state.sessions[idx] = kind.summary;
      scheduleListRefresh();
    }
    if (kind.summary.id === state.sessionId) {
      state.summary = kind.summary;
      renderHeader();
    }
  }
  if (type === 'subagentUpdated' && kind.subagent && kind.subagent.parentId === state.sessionId && state.sessionId) {
    state.subs.set(kind.subagent.sessionId, kind.subagent);
    renderSubagents();
    return;
  }
  if (!state.sessionId || event.sessionId !== state.sessionId) return;
  if (state.opening === state.sessionId) {
    state.buffer.push(event);
    return;
  }
  applySessionEvent(event);
}

function applySessionEvent(event) {
  if (typeof event.seq === 'number' && event.seq <= state.eventSeq) return;
  if (typeof event.seq === 'number') state.eventSeq = event.seq;
  const k = event.kind;
  switch (k.type) {
    case 'turnQueued': {
      const turn = getTurn(k.turnId);
      if (!turn.userText) turn.userText = k.userText || '';
      if (!turn.createdAt) turn.createdAt = Date.now();
      if (!k.background) claimOptimistic(k.userText);
      if (!state.queue.some((q) => q.turnId === k.turnId) && turn.status === 'queued') {
        state.queue.push({ turnId: k.turnId, userText: k.userText || '' });
        renderQueue();
      }
      markDirty(turn);
      break;
    }
    case 'turnStarted': {
      const turn = getTurn(k.turnId);
      turn.status = 'running';
      state.queue = state.queue.filter((q) => q.turnId !== k.turnId);
      renderQueue();
      markDirty(turn);
      break;
    }
    case 'messageDelta': {
      const turn = getTurn(k.turnId);
      if (turn.status === 'queued') turn.status = 'running';
      const last = turn.segments[turn.segments.length - 1];
      if (last && last.type === 'text') last.text += k.text || '';
      else turn.segments.push({ type: 'text', text: k.text || '' });
      markDirty(turn);
      break;
    }
    case 'thoughtDelta': {
      const turn = getTurn(k.turnId);
      if (turn.status === 'queued') turn.status = 'running';
      const last = turn.segments[turn.segments.length - 1];
      if (last && last.type === 'thought') last.text += k.text || '';
      else turn.segments.push({ type: 'thought', text: k.text || '' });
      markDirty(turn);
      break;
    }
    case 'toolCall':
    case 'toolCallUpdated': {
      if (!k.tool) break;
      const turn = getTurn(k.turnId);
      const id = k.tool.toolCallId;
      // 修复：toolCallUpdated 只带变化的字段（最后一次常是空标题 + completed），直接覆盖会丢掉真实命令，
      // 手机上只剩 "Tool call"。与桌面端一样合并：空值不覆盖已有值。
      turn.tools.set(id, mergeTool(turn.tools.get(id), k.tool));
      if (!turn.segments.some((s) => s.type === 'tool' && s.id === id)) turn.segments.push({ type: 'tool', id });
      markDirty(turn);
      break;
    }
    case 'permissionRequested':
      addPermission(k.request);
      break;
    case 'permissionResolved':
      dropPermission(k.requestId);
      break;
    case 'turnFinished': {
      const turn = getTurn(k.turnId);
      const outcome = (k.outcome && k.outcome.outcome) || 'completed';
      turn.status = outcome;
      turn.finishedAt = Date.now();
      if (outcome === 'failed' && k.outcome.error) turn.error = k.outcome.error;
      state.queue = state.queue.filter((q) => q.turnId !== k.turnId);
      renderQueue();
      markDirty(turn);
      break;
    }
    case 'turnPaused': {
      const turn = getTurn(k.turnId);
      turn.status = 'paused';
      markDirty(turn);
      break;
    }
    case 'turnFailure': {
      const turn = getTurn(k.turnId);
      if (k.failure && k.failure.message) turn.notes.push({ text: k.failure.message, err: true });
      markDirty(turn);
      break;
    }
    case 'steerInjected': {
      const turn = getTurn(k.turnId);
      turn.segments.push({ type: 'steer', text: k.text || '' });
      state.queue = state.queue.filter((q) => q.turnId !== k.steeredTurnId);
      const steered = state.turns.get(k.steeredTurnId);
      if (steered && steered.status === 'queued') {
        state.turns.delete(k.steeredTurnId);
        state.order = state.order.filter((id) => id !== k.steeredTurnId);
        if (steered.article) steered.article.remove();
      }
      renderQueue();
      markDirty(turn);
      break;
    }
    case 'queueChanged':
      state.queue = (k.queue || []).map((q) => ({ turnId: q.turnId, userText: q.userText || '' }));
      for (const q of state.queue) {
        const turn = state.turns.get(q.turnId);
        if (turn && !turn.userText) turn.userText = q.userText;
      }
      renderQueue();
      break;
    case 'agentSwitched':
      if (state.summary) state.summary.activeAgent = k.to;
      renderHeader();
      if (k.message) toast(k.message);
      loadPickers();
      break;
    case 'sessionOptionsChanged':
      loadPickers();
      break;
    case 'turnsRemoved':
      openSession(state.sessionId);
      break;
    default:
      break;
  }
}

/* ---------- wiring ---------- */

let navigating = false;

function bindUi() {
  const nameInput = $('#pair-name');
  if (nameInput && !nameInput.value) nameInput.value = deviceName();
  const setPairMode = (mode) => {
    const isRelay = mode === 'relay';
    const rBtn = $('#pair-mode-relay');
    const dBtn = $('#pair-mode-direct');
    if (rBtn) {
      rBtn.classList.toggle('on', isRelay);
      rBtn.setAttribute('aria-selected', isRelay ? 'true' : 'false');
    }
    if (dBtn) {
      dBtn.classList.toggle('on', !isRelay);
      dBtn.setAttribute('aria-selected', !isRelay ? 'true' : 'false');
    }
    const hint = $('#pair-hint');
    const foot = $('#pair-foot-t');
    if (hint) {
      hint.textContent = isRelay
        ? 'Open Harness on your computer, go to Settings, then Remote, and scan the QR code.'
        : 'Open Harness on your computer, go to Settings, then Remote, on the same Wi-Fi.';
    }
    if (foot) {
      foot.textContent = isRelay
        ? 'Relay carries encrypted traffic only. Desktop approval is needed once.'
        : 'Direct connection. Desktop approval is needed once.';
    }
  };
  setPairMode(relayActive ? 'relay' : 'direct');
  $('#pair-mode-relay')?.addEventListener('click', () => setPairMode('relay'));
  $('#pair-mode-direct')?.addEventListener('click', () => setPairMode('direct'));
  $('#pair-scan')?.addEventListener('click', () => {
    if (window.HarnessAndroid && typeof window.HarnessAndroid.scanQr === 'function') {
      window.HarnessAndroid.scanQr();
    } else {
      toast('Scan the QR code with your phone camera to open the pairing link');
    }
  });
  $('#pair-form').addEventListener('submit', async (event) => {
    event.preventDefault();
    const input = $('#pair-code');
    const code = (input.value || '').replace(/[\s-]/g, '').toUpperCase();
    if (code.length !== 8) {
      showPairError('Enter the 8-character code.');
      return;
    }
    const devName = ((nameInput && nameInput.value) || '').trim().slice(0, 48) || deviceName();
    const btn = event.target.querySelector('button[type="submit"]');
    btn.disabled = true;
    showPairError('');
    try {
      await pair({ code, name: devName });
      input.value = '';
      history.replaceState(null, '', HOME);
      await afterPaired();
    } catch (err) {
      showPairError(err.message);
    } finally {
      btn.disabled = false;
    }
  });
  $('#pair-code').addEventListener('input', (event) => {
    const node = event.target;
    const raw = node.value.toUpperCase().replace(/[^A-Z0-9]/g, '').slice(0, 8);
    node.value = raw.length > 4 ? raw.slice(0, 4) + '-' + raw.slice(4) : raw;
  });
  $('#pair-retry').addEventListener('click', () => {
    showPairError('');
    afterPaired().catch(() => undefined);
  });
  $('#back').addEventListener('click', () => {
    const parent = state.stack.pop();
    navigating = true;
    if (parent) {
      location.hash = sessionHash(parent);
    } else {
      navigating = false;
      history.replaceState(null, '', HOME);
      leaveSession();
      loadList().catch(() => undefined);
    }
  });
  $('#s-head-info')?.addEventListener('dblclick', () => {
    if (state.sessionId) openSession(state.sessionId);
  });
  $('#chat-menu')?.addEventListener('click', openChatMenu);
  $('#subs-btn')?.addEventListener('click', () => {
    const subs = [...state.subs.values()].filter((s) => s.parentId === state.sessionId);
    openSubagents({
      parentId: state.sessionId || '',
      parentTitle: (state.summary && (state.summary.title || baseName(state.summary.workspacePath))) || 'Session',
      subs,
    });
  });
  $('#steer-btn')?.addEventListener('click', () => steerTurn().catch(() => undefined));
  $('#composer').addEventListener('submit', (event) => {
    event.preventDefault();
    submitComposer().catch(() => undefined);
  });
  $('#attach').addEventListener('click', toggleAttachMenu);
  $('#attach-menu').addEventListener('click', (event) => {
    if (event.target === event.currentTarget) closeAttachMenu();
  });
  $('#attach-photo').addEventListener('click', () => openFilePicker('image/*'));
  $('#attach-file').addEventListener('click', () => openFilePicker('*/*'));
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && !$('#attach-menu').hidden) closeAttachMenu();
  });
  $('#file-input').addEventListener('change', (event) => {
    const input = event.target;
    const files = Array.from(input.files || []);
    input.value = '';
    addFiles(files).catch(() => undefined);
  });
  $('#input').addEventListener('input', (event) => autoGrow(event.target));
  $('#input').addEventListener('paste', (event) => {
    const items = event.clipboardData && event.clipboardData.items;
    if (!items) return;
    const files = [];
    for (const item of items) {
      if (item.kind !== 'file') continue;
      const file = item.getAsFile();
      if (file) files.push(file);
    }
    if (!files.length) return;
    event.preventDefault();
    addFiles(files).catch(() => undefined);
  });
  $('#input').addEventListener('keydown', (event) => {
    const coarse = window.matchMedia && window.matchMedia('(pointer: coarse)').matches;
    // on a phone Enter is a newline; only a hardware keyboard sends
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing && !coarse) {
      event.preventDefault();
      $('#composer').requestSubmit();
    }
  });
  $('#stop').addEventListener('click', stopTurn);
  $('#mode-sel').addEventListener('change', (event) => changeOption('mode', event.target.value));
  $('#model-sel').addEventListener('change', (event) => changeOption('model', event.target.value));
  $('#effort-sel').addEventListener('change', (event) => changeOption('effort', event.target.value));
  initPicker($('#sheet'), {
    el,
    agentChoices,
    activeAgent: () => (state.summary && state.summary.activeAgent) || '',
    select: (kind) => $('#' + kind + '-sel'),
    selectedName,
    pickSelect: (kind, val) => pickValue($('#' + kind + '-sel'), val),
    switchAgentAndModel,
    researchOn,
    toggleResearch,
  });
  $('#model-chip').addEventListener('click', () => {
    closeAttachMenu();
    openPicker();
  });
  window.addEventListener('hashchange', () => {
    if (!navigating) state.stack = [];
    navigating = false;
    route().catch(() => undefined);
  });
  window.addEventListener('online', () => {
    state.backoff = BACKOFF_MIN;
    connect();
  });
  window.addEventListener('offline', () => {
    setOffline(true);
    setConn(false);
  });
  // 修复：切到别的 app 再回来时 WebSocket 常被 Android/隧道静默断开但 readyState 仍是 OPEN，
  // 以前只在 !wsLive() 时重连，于是一直停在死连接上。现在回到前台先发 ping 探测，没回应就立刻重连。
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'visible' || !state.authed) return;
    probeSocket();
  });
  setInterval(() => {
    if (state.authed && wsLive() && Date.now() - state.seen > SILENT_MS) dropSocket();
  }, 10000);
  const turnsBox = $('#turns');
  turnsBox.addEventListener(
    'scroll',
    () => {
      state.follow = turnsBox.scrollHeight - turnsBox.scrollTop - turnsBox.clientHeight < 80;
    },
    { passive: true },
  );
  if (window.ResizeObserver) {
    new ResizeObserver(() => {
      if (state.follow) stickToBottom(turnsBox);
    }).observe(turnsBox);
  }
  setInterval(tickElapsed, 1000);
}

async function boot() {
  const api = viewApi();
  initSessions($('#view-list'), api);
  initDrawer($('#drawer'), api);
  initMotion();
  initWidgets({
    rpcSoft,
    agentName,
    baseName,
    tone: agentTone,
    wsLive,
    isListView: () => state.view === 'list',
    host: () => state.host,
  });
  initOrchestra($('#view-orchestra'), api);
  initPulls($('#view-pulls'), api);
  initUsage($('#view-usage'), api);
  initSettings($('#view-settings'), api);
  initMedia($('#media-viewer'), api);
  initSubagents($('#subs-overlay'), api);
  bindUi();
  setOffline(false);
  if (relayMissingSecret()) {
    show('pair');
    showPairError('Open the full link or scan the QR code shown in Harness on the desktop.');
    return;
  }
  const fragment = new URLSearchParams(location.hash.replace(/^#/, ''));
  const token = relayActive ? takePairToken() : fragment.get('t');
  if (token) {
    if (!relayActive) history.replaceState(null, '', HOME);
    try {
      await pair({ token, name: deviceName() });
    } catch (err) {
      show('pair');
      showPairError(err.message);
      return;
    }
  }
  const status = await getStatus();
  if (!status) {
    show('pair');
    showPairError(
      relayActive
        ? 'Cannot reach the desktop. Check that Harness is running with Remote Control on.'
        : 'Cannot reach the Harness hub.',
    );
    return;
  }
  if (status.unauthorized) {
    show('pair');
    return;
  }
  state.authed = true;
  if (location.pathname === '/p') history.replaceState(null, '', '/' + location.hash);
  connect();
  await route();
}

if ('serviceWorker' in navigator) {
  window.addEventListener('load', () => {
    navigator.serviceWorker.register('/sw.js', { scope: '/' }).catch(() => undefined);
  });
}

boot().catch((err) => {
  show('pair');
  showPairError('Startup failed: ' + err.message);
});
