import { agentAvatar } from '/assets/avatar.js';

let root = null;
let api = null;
let open = false;
let filter = 'all';
let selectedId = '';
let previewSeq = 0;
let previewData = null;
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

async function loadPreview(subId) {
  const token = ++previewSeq;
  selectedId = subId;
  previewData = { loading: true, turns: [] };
  paint();
  try {
    const detail = await api.rpcSoft('open_session', { sessionId: subId, tail: 6 }, null);
    if (token !== previewSeq || selectedId !== subId) return;
    previewData = { loading: false, turns: (detail && detail.turns) || [] };
    paint();
  } catch (_) {
    if (token === previewSeq) {
      previewData = { loading: false, turns: [] };
      paint();
    }
  }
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

async function sendToSub(sub, input, btn) {
  const text = input.value.trim();
  if (!text) return;
  btn.disabled = true;
  try {
    await api.rpc('message_subagent', { sessionId: sub.sessionId, parentId: stateRef.parentId, text });
    input.value = '';
    api.toast('Sent to ' + (sub.title || api.agentName(sub.agent)));
    loadPreview(sub.sessionId);
  } catch (err) {
    api.toast('Send failed: ' + (err && err.message ? err.message : 'error'));
  } finally {
    btn.disabled = false;
  }
}

function previewSnippet(turns) {
  const last = turns && turns.length ? turns[turns.length - 1] : null;
  if (!last) return { tool: '', text: 'No output yet.' };
  const tools = Array.isArray(last.toolCalls) ? last.toolCalls : [];
  const lastTool = tools.length ? tools[tools.length - 1] : null;
  const toolLine = lastTool ? (lastTool.title || lastTool.kind || 'Tool call') : '';
  const text = (last.assistantText || '').trim().slice(-240) || (last.userText ? 'Task: ' + last.userText.slice(0, 140) : '');
  return { tool: toolLine, text: text || 'Working…' };
}

function paint() {
  if (!root || !open) return;
  const all = sortedSubs();
  const running = all.filter((s) => ACTIVE.has(s.status));
  const done = all.filter((s) => !ACTIVE.has(s.status));
  const visible = filter === 'running' ? running : filter === 'done' ? done : all;
  if (selectedId && !all.some((s) => s.sessionId === selectedId)) selectedId = '';
  const selected = all.find((s) => s.sessionId === selectedId) || (all.length ? all[0] : null);
  if (selected && !selectedId) {
    selectedId = selected.sessionId;
    loadPreview(selected.sessionId);
    return;
  }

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
    const isSel = selected && selected.sessionId === sub.sessionId;
    const card = api.el('article', 'sb-card' + (isSel ? ' is-sel' : ''));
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
    top.addEventListener('click', () => {
      if (sub.status === 'needsApproval') {
        closeSubagents();
        api.openChild(sub.sessionId);
        return;
      }
      loadPreview(sub.sessionId);
    });
    card.appendChild(top);

    if (isSel || ACTIVE.has(sub.status)) {
      const acts = api.el('div', 'sb-acts');
      const openBtn = api.el('button', 'sb-btn', 'Open');
      openBtn.type = 'button';
      openBtn.addEventListener('click', () => { closeSubagents(); api.openChild(sub.sessionId); });
      const msgBtn = api.el('button', 'sb-btn is-msg', 'Message');
      msgBtn.type = 'button';
      msgBtn.addEventListener('click', () => {
        if (selectedId !== sub.sessionId) loadPreview(sub.sessionId);
        const inp = root.querySelector('.sb-input');
        if (inp) inp.focus();
      });
      acts.append(openBtn, msgBtn);
      if (ACTIVE.has(sub.status)) {
        const stopBtn = api.el('button', 'sb-btn is-stop', 'Stop');
        stopBtn.type = 'button';
        stopBtn.addEventListener('click', () => stopSub(sub, stopBtn));
        acts.appendChild(stopBtn);
      }
      card.appendChild(acts);
    }
    list.appendChild(card);
  }
  root.appendChild(list);

  if (selected) {
    const dock = api.el('div', 'sb-dock');
    dock.appendChild(api.el('span', 'sb-grab'));
    const dHead = api.el('div', 'sb-dock-head');
    dHead.appendChild(api.el('span', 'sb-dock-title', 'Child transcript · ' + (selected.title || api.agentName(selected.agent))));
    const full = api.el('button', 'sb-full', 'Full view');
    full.type = 'button';
    full.addEventListener('click', () => { closeSubagents(); api.openChild(selected.sessionId); });
    dHead.appendChild(full);
    dock.appendChild(dHead);

    const snip = previewData && !previewData.loading ? previewSnippet(previewData.turns) : { tool: '', text: 'Loading transcript…' };
    if (snip.tool) dock.appendChild(api.el('div', 'sb-tool-line', '✓ ' + snip.tool));
    dock.appendChild(api.el('p', 'sb-preview', snip.text));

    const form = api.el('form', 'sb-form');
    const inp = api.el('input', 'sb-input');
    inp.type = 'text';
    inp.placeholder = 'Send instruction to subagent';
    inp.autocomplete = 'off';
    const send = api.el('button', 'sb-send');
    send.type = 'submit';
    send.setAttribute('aria-label', 'Send instruction');
    send.innerHTML = '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5M5 12l7-7 7 7"/></svg>';
    form.addEventListener('submit', (e) => {
      e.preventDefault();
      sendToSub(selected, inp, send);
    });
    form.append(inp, send);
    dock.appendChild(form);
    root.appendChild(dock);
  }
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
  selectedId = '';
  previewData = null;
  root.hidden = false;
  paint();
}

export function closeSubagents() {
  if (!root) return;
  open = false;
  root.hidden = true;
  root.textContent = '';
}
