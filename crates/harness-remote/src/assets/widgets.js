/*
 * Android home-screen widgets. Inside the APK the WebView exposes `window.HarnessWidgets.update(json)`;
 * this module sends it a small snapshot of the chats (running, needs review, recent) whenever the list
 * changes. In a browser the interface is missing and every call here is a no-op.
 *
 * Snapshot (contract with apps/harness-mobile WidgetBridge.kt):
 *   {v:1, updatedAt, connected, host, running, review,
 *    sessions: [{id, title, project, agent, tone, state: review|running|idle, updatedAt}] (at most 5)}
 */

const MAX = 5;
const EVENT_DELAY_MS = 4000;

let deps = null;
let timer = 0;
let last = '';

function bridge() {
  const api = window.HarnessWidgets;
  return api && typeof api.update === 'function' ? api : null;
}

/** deps: {rpcSoft, agentName, baseName, tone, wsLive, isListView} */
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

/** Pushes the list the app already has (sessions without subagents, activity by session id). */
export function pushWidgets({ sessions, activity, host }) {
  const api = bridge();
  if (!api || !deps || !Array.isArray(sessions)) return;
  const rows = sessions
    .filter((s) => s && !s.parentId)
    .map((s) => ({ s, state: stateOf(s, activity) }));
  const running = rows.filter((r) => r.state === 'running').length;
  const review = rows.filter((r) => r.state === 'review').length;
  rows.sort((a, b) => RANK[a.state] - RANK[b.state] || (b.s.updatedAt || 0) - (a.s.updatedAt || 0));
  const top = rows.slice(0, MAX).map(({ s, state }) => ({
    id: String(s.id),
    title: String(s.title || deps.baseName(s.workspacePath) || 'Untitled').slice(0, 120),
    project: String(deps.baseName(s.workspacePath) || '').slice(0, 60),
    agent: String(deps.agentName(s.activeAgent) || '').slice(0, 40),
    tone: deps.tone(s.activeAgent) || '',
    state,
    updatedAt: Number(s.updatedAt) || 0,
  }));
  const body = {
    v: 1,
    connected: Boolean(deps.wsLive()),
    host: String(host || '').slice(0, 60),
    running,
    review,
    sessions: top,
  };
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
  if (!bridge() || !deps || deps.isListView()) return;
  clearTimeout(timer);
  timer = setTimeout(() => {
    refresh().catch(() => undefined);
  }, EVENT_DELAY_MS);
}
