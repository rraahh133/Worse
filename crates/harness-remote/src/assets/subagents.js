import { agentAvatar } from '/assets/avatar.js';

let root = null;
let api = null;
let open = false;
let filter = 'all';
let stateRef = { parentId: '', parentTitle: '', subs: [] };

const ACTIVE = new Set(['running', 'needsApproval']);
const LABEL = {
  running: 'Running',
  needsApproval: 'Review',
  done: 'Done',
  failed: 'Failed',
  cancelled: 'Stopped',
  interrupted: 'Interrupted',
};

function fmtClock(start, end) {
  if (!start) return '';
  const secs = Math.max(0, Math.round(((end || Date.now()) - start) / 1000));
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return String(m).padStart(2, '0') + ':' + String(s).padStart(2, '0');
}

function sortedSubs() {
  return (stateRef.subs || [])
    .slice()
    .sort((a, b) => Number(ACTIVE.has(b.status)) - Number(ACTIVE.has(a.status)) || (b.startedAt || 0) - (a.startedAt || 0));
}

async function stopSub(sub, btn) {
  btn.disabled = true;
  try {
    await api.rpc('stop_subagent', { sessionId: sub.sessionId, parentId: stateRef.parentId });
    api.toast('Stopped ' + (sub.title || api.agentName(sub.agent)));
  } catch (err) {
    api.toast('Stop failed: ' + (err && err.message ? err.message : 'error'));
  } finally {
    btn.disabled = false;
  }
}

function paint() {
  if (!root || !open) return;
  const all = sortedSubs();
  const running = all.filter((s) => ACTIVE.has(s.status));
  const done = all.filter((s) => !ACTIVE.has(s.status));
  const visible = filter === 'running' ? running : filter === 'done' ? done : all;
  root.textContent = '';

  const head = api.el('header', 'sb-head');
  const back = api.el('button', 'sb-back');
  back.type = 'button';
  back.setAttribute('aria-label', 'Back to chat');
  back.innerHTML = '<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 12H5M12 19l-7-7 7-7"/></svg>';
  back.addEventListener('click', closeSubagents);
  const titleBox = api.el('div', 'sb-title-wrap');
  titleBox.append(
    api.el('h2', 'sb-title', 'Subagents'),
    api.el('p', 'sb-sub', stateRef.parentTitle || 'Active session'),
  );
  head.append(back, titleBox);
  if (running.length) {
    const pill = api.el('span', 'sb-active-pill');
    pill.append(api.el('i', 'sb-dot'), api.el('span', null, running.length + ' active'));
    head.appendChild(pill);
  }
  root.appendChild(head);

  const tabs = api.el('div', 'sb-tabs');
  for (const t of [
    { id: 'all', label: 'All (' + all.length + ')' },
    { id: 'running', label: 'Running (' + running.length + ')' },
    { id: 'done', label: 'Done (' + done.length + ')' },
  ]) {
    const b = api.el('button', 'sb-tab' + (filter === t.id ? ' on' : ''), t.label);
    b.type = 'button';
    b.addEventListener('click', () => { filter = t.id; paint(); });
    tabs.appendChild(b);
  }
  root.appendChild(tabs);

  const list = api.el('div', 'sb-list');
  if (!visible.length) {
    list.appendChild(api.el('p', 'sb-empty', all.length ? 'No subagents in this filter.' : 'No subagents for this session yet.'));
  }
  for (const sub of visible) {
    const card = api.el('article', 'sb-card');
    const top = api.el('div', 'sb-card-top');
    top.appendChild(agentAvatar(sub.agent, api.agentName(sub.agent)));

    const info = api.el('div', 'sb-info');
    info.appendChild(api.el('div', 'sb-name', sub.title || api.agentName(sub.agent)));
    const elapsed = fmtClock(sub.startedAt, sub.finishedAt);
    const metaParts = [api.agentName(sub.agent), elapsed ? elapsed + (ACTIVE.has(sub.status) ? ' elapsed' : '') : ''];
    if (sub.status === 'needsApproval') metaParts.push('Needs approval');
    else if (sub.activity) metaParts.push(sub.activity.slice(0, 40));
    const metaNode = api.el('div', 'sb-meta' + (sub.status === 'needsApproval' ? ' is-warn' : ''), metaParts.filter(Boolean).join(' · '));
    info.appendChild(metaNode);
    top.appendChild(info);

    const status = api.el('span', 'sb-status is-' + sub.status, LABEL[sub.status] || sub.status);
    top.appendChild(status);
    card.appendChild(top);
    // 整张卡片点一下就进入子代理会话，去掉 Open / Message 按钮和预览面板。
    const enter = () => { closeSubagents(); api.openChild(sub.sessionId); };
    card.setAttribute('role', 'button');
    card.tabIndex = 0;
    card.addEventListener('click', enter);
    card.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); enter(); }
    });

    if (ACTIVE.has(sub.status)) {
      const acts = api.el('div', 'sb-acts');
      const stopBtn = api.el('button', 'sb-btn is-stop', 'Stop');
      stopBtn.type = 'button';
      stopBtn.addEventListener('click', (e) => { e.stopPropagation(); stopSub(sub, stopBtn); });
      acts.appendChild(stopBtn);
      card.appendChild(acts);
    }
    list.appendChild(card);
  }
  root.appendChild(list);
}

export function initSubagents(node, viewApi) {
  root = node;
  api = viewApi;
}

export function updateSubagents(next) {
  stateRef = next || { parentId: '', parentTitle: '', subs: [] };
  if (open) paint();
}

export function openSubagents(next) {
  if (!root || !api) return;
  if (next) stateRef = next;
  open = true;
  root.hidden = false;
  paint();
}

export function closeSubagents() {
  if (!root) return;
  open = false;
  root.hidden = true;
  root.textContent = '';
}
