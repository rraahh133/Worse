/*
 * Android home-screen widgets. Inside the APK the WebView exposes `window.HarnessWidgets.update(json)`;
 * this module sends it a snapshot whenever the chat list changes. In a browser the interface is
 * missing and every call here is a no-op. The relay is end-to-end encrypted, so the widgets can only
 * show what the open app pushed.
 *
 * Snapshot v2 (contract with apps/harness-mobile WidgetData.kt):
 *   {v:2, updatedAt, connected, host, running, review, doneToday,
 *    hours: [24 ints, chats touched per local hour today],
 *    sessions: [{id, title, project, agent, tone, state: review|running|idle, updatedAt}] (at most 5),
 *    current: null | {id, title, project, agent, tone, state, since,
 *                     steps: [{title, status: done|running|failed}] (at most 3),
 *                     approval: null | {tool, agent}},
 *    quotas: [{id, label, tone, bars: [{label, used (0-100), reset}] (at most 3)}] (at most 4)}
 */

const MAX = 5;
const EVENT_DELAY_MS = 4000;
const CURRENT_TTL_MS = 15000;
const QUOTA_TTL_MS = 5 * 60000;

let deps = null;
let timer = 0;
let last = '';
let lastArgs = null;
const cache = { current: null, currentKey: '', currentAt: 0, quotas: [], quotaAt: 0, busy: false };

function bridge() {
  const api = window.HarnessWidgets;
  return api && typeof api.update === 'function' ? api : null;
}

/** deps: {rpcSoft, agentName, baseName, tone, wsLive, isListView, host} */
export function initWidgets(next) {
  deps = next;
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') refresh();
  });
}

function stateOf(session, activity) {
  const live = activity instanceof Map ? activity.get(session.id) : null;
  if (live && live.needsApproval) return 'review';
  if ((live && live.running) || session.running) return 'running';
  return 'idle';
}

const RANK = { review: 0, running: 1, idle: 2 };
const clip = (value, n) => String(value || '').slice(0, n);

function row({ s, state }) {
  return {
    id: String(s.id),
    title: clip(s.title || deps.baseName(s.workspacePath) || 'Untitled', 120),
    project: clip(deps.baseName(s.workspacePath), 60),
    agent: clip(deps.agentName(s.activeAgent), 40),
    tone: deps.tone(s.activeAgent) || '',
    state,
    updatedAt: Number(s.updatedAt) || 0,
  };
}

function today(all) {
  const start = new Date();
  start.setHours(0, 0, 0, 0);
  const hours = new Array(24).fill(0);
  let done = 0;
  for (const { s, state } of all) {
    const at = Number(s.updatedAt) || 0;
    if (at < start.getTime()) continue;
    hours[new Date(at).getHours()] += 1;
    if (state === 'idle') done += 1;
  }
  return { hours, done };
}

/** Pushes the list the app already has (sessions without subagents, activity by session id). */
export function pushWidgets({ sessions, activity, host }) {
  const api = bridge();
  if (!api || !deps || !Array.isArray(sessions)) return;
  lastArgs = { sessions, activity, host };
  const rows = sessions.filter((s) => s && !s.parentId).map((s) => ({ s, state: stateOf(s, activity) }));
  rows.sort((a, b) => RANK[a.state] - RANK[b.state] || (b.s.updatedAt || 0) - (a.s.updatedAt || 0));
  const top = rows.slice(0, MAX).map(row);
  const { hours, done } = today(rows);
  const lead = top[0] && top[0].state !== 'idle' ? top[0] : null;
  const body = {
    v: 2,
    connected: Boolean(deps.wsLive()),
    host: clip(host, 60),
    running: rows.filter((r) => r.state === 'running').length,
    review: rows.filter((r) => r.state === 'review').length,
    doneToday: done,
    hours,
    sessions: top,
    current: lead ? { ...lead, ...currentExtras(lead) } : null,
    quotas: cache.quotas,
  };
  loadExtras(lead);
  // 内容没变时不重复推送（但时间戳过旧时仍更新，让小组件知道连接还活着）。
  const key = JSON.stringify(body);
  const now = Date.now();
  if (key === last && now - (pushWidgets.at || 0) < 60000) return;
  last = key;
  pushWidgets.at = now;
  try {
    api.update(JSON.stringify({ ...body, updatedAt: now }));
  } catch {
    // The native side validates; a failure must never break the page.
  }
}

function currentExtras(lead) {
  const fresh = cache.current && cache.currentKey === lead.id + ':' + lead.state;
  return {
    since: fresh ? cache.current.since : lead.updatedAt,
    steps: fresh ? cache.current.steps : [],
    approval: fresh ? cache.current.approval : null,
  };
}

const STEP = { completed: 'done', failed: 'failed', inProgress: 'running', pending: 'running' };

function stepsOf(turn) {
  const calls = (turn && Array.isArray(turn.toolCalls) ? turn.toolCalls : [])
    .filter((c) => !String(c.toolCallId).startsWith('guardian_assessment:') || c.status === 'failed');
  return calls.slice(-3).map((c) => ({ title: clip(c.title || c.kind || 'Tool', 80), status: STEP[c.status] || 'done' }));
}

/** Last tool steps / pending approval of the lead chat, and plan quotas. Both cached, both best effort. */
async function loadExtras(lead) {
  if (cache.busy || !deps) return;
  const now = Date.now();
  const key = lead ? lead.id + ':' + lead.state : '';
  const wantCurrent = lead && (key !== cache.currentKey || now - cache.currentAt > CURRENT_TTL_MS);
  const wantQuota = now - cache.quotaAt > QUOTA_TTL_MS;
  if (!wantCurrent && !wantQuota) return;
  cache.busy = true;
  try {
    if (wantCurrent) {
      cache.currentAt = now;
      // open_session 只读快照（不改未读状态）；tail:1 只取最后一轮，保持请求很小。
      const detail = await deps.rpcSoft('open_session', { sessionId: lead.id, tail: 1 }, null);
      const turn = detail && Array.isArray(detail.turns) ? detail.turns[detail.turns.length - 1] : null;
      const perm = detail && Array.isArray(detail.pendingPermissions) ? detail.pendingPermissions[0] : null;
      cache.currentKey = key;
      cache.current = {
        since: Number(turn && turn.createdAt) || lead.updatedAt,
        steps: stepsOf(turn),
        approval: perm ? { tool: clip(perm.tool && perm.tool.title, 160), agent: clip(deps.agentName(perm.agent), 40) } : null,
      };
    }
    if (wantQuota) {
      cache.quotaAt = now;
      const stats = await deps.rpcSoft('usage_stats', { days: 1 }, null);
      cache.quotas = quotasOf(stats);
    }
  } finally {
    cache.busy = false;
  }
  if (lastArgs) {
    last = '';
    pushWidgets(lastArgs);
  }
}

function quotasOf(stats) {
  const limits = stats && Array.isArray(stats.limits) ? stats.limits : [];
  const finite = (n) => typeof n === 'number' && Number.isFinite(n);
  const out = [];
  for (const item of limits) {
    if (!item || typeof item !== 'object' || item.error) continue;
    const bars = [];
    if (finite(item.sessionUsed)) bars.push({ label: item.sessionLabel || '5h', used: item.sessionUsed, reset: item.sessionReset });
    if (finite(item.weekUsed)) bars.push({ label: item.weekLabel || 'Week', used: item.weekUsed, reset: item.weekReset });
    for (const bar of Array.isArray(item.bars) ? item.bars : []) {
      if (bar && finite(bar.used)) bars.push({ label: bar.label || 'Usage', used: bar.used, reset: bar.reset });
    }
    if (!bars.length) continue;
    const id = String(item.id || item.label || '');
    out.push({
      id: clip(id, 60),
      label: clip(item.label || deps.agentName(id), 40),
      tone: deps.tone(id) || '',
      bars: bars.slice(0, 3).map((b) => ({
        label: clip(String(b.label).trim(), 24),
        used: Math.max(0, Math.min(100, Math.round(b.used))),
        reset: clip(typeof b.reset === 'string' ? b.reset.trim().replace(/^resets?\s+(in\s+)?/i, '') : '', 40),
      })),
    });
    if (out.length >= 4) break;
  }
  return out;
}

async function refresh() {
  if (!bridge() || !deps) return;
  const [sessions, activity] = await Promise.all([
    deps.rpcSoft('list_sessions', {}, null),
    deps.rpcSoft('session_activity', {}, []),
  ]);
  if (!Array.isArray(sessions)) return;
  const map = new Map(
    (Array.isArray(activity) ? activity : []).filter((a) => a && a.sessionId).map((a) => [a.sessionId, a]),
  );
  pushWidgets({ sessions, activity: map, host: deps.host ? deps.host() : '' });
}

/** A hub event that changes running/review state. The list view refreshes itself; elsewhere we fetch. */
export function widgetEvent() {
  if (!bridge() || !deps) return;
  // 当前任务的步骤随事件变化，列表页也要让它过期重取。
  cache.currentAt = 0;
  if (deps.isListView()) return;
  clearTimeout(timer);
  timer = setTimeout(() => {
    refresh().catch(() => undefined);
  }, EVENT_DELAY_MS);
}
