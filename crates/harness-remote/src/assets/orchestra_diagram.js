import { agentAvatar } from '/assets/avatar.js';
import { agentDefaultModel } from '/assets/orchestra.js';

function childrenOf(graph, parentId, visited) {
  const out = [];
  for (const e of graph.edges || []) {
    let nextId = '';
    if (e.from === parentId) nextId = e.to;
    else if (e.to === parentId) nextId = e.from;
    if (!nextId || visited.has(nextId)) continue;
    const node = (graph.nodes || []).find((n) => n.id === nextId && n.role !== 'orchestrator');
    if (node) {
      visited.add(node.id);
      out.push(node);
    }
  }
  return out;
}

export function renderDiagram(ctx) {
  const { api, state, saveGraph, saveSetting, openLeaderPicker, openHelper, setSubview, paint } = ctx;
  const graph = state.graph || { nodes: [], edges: [] };
  const cfg = state.config || {};
  const nestedOn = Boolean(cfg.nestedSubagents);
  const leaders = (graph.nodes || []).filter((n) => n.role === 'orchestrator');
  const leader = leaders[0] || null;
  const selected = (graph.nodes || []).find((n) => n.id === state.selectedId) || null;

  const page = api.el('div', 'oc-page oc-diag-page');

  const backRow = api.el('button', 'oc-back-link');
  backRow.type = 'button';
  backRow.innerHTML =
    '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 12H5M12 19l-7-7 7-7"/></svg><span>Back to Orchestra list</span>';
  backRow.addEventListener('click', () => setSubview('list'));
  page.appendChild(backRow);

  const head = api.el('header', 'oc-diag-head');
  head.appendChild(api.el('h1', 'oc-h1', 'Team diagram'));
  const nestedChip = api.el(
    'button',
    'oc-nolim' + (nestedOn ? ' on' : ''),
    (nestedOn ? '✓ ' : '') + 'Nested delegation',
  );
  nestedChip.type = 'button';
  nestedChip.addEventListener('click', () => {
    saveSetting('orchestra.nestedSubagents', !nestedOn).catch((e) => api.toast(e.message));
  });
  head.appendChild(nestedChip);
  page.appendChild(head);

  const actions = api.el('div', 'oc-diag-acts');
  const addLeader = api.el('button', 'oc-act-sec', '+ Add leader');
  addLeader.type = 'button';
  addLeader.addEventListener('click', openLeaderPicker);
  const addHelper = api.el('button', 'oc-act-pri', '+ Add helper');
  addHelper.type = 'button';
  addHelper.addEventListener('click', () => openHelper({ node: null, parentId: leader ? leader.id : '' }));
  actions.append(addLeader, addHelper);
  page.appendChild(actions);

  const canvasWrap = api.el('div', 'oc-canvas-wrap');
  const canvas = api.el('div', 'oc-canvas');
  canvas.style.transform = `scale(${state.zoom})`;
  canvas.style.transformOrigin = 'top center';

  const topBar = api.el('div', 'oc-canvas-bar');
  topBar.appendChild(api.el('span', 'oc-cap-sm', 'LEADER'));
  if ((graph.nodes || []).length) {
    const clear = api.el('button', 'oc-clear-btn', 'Clear team');
    clear.type = 'button';
    clear.addEventListener('click', async () => {
      if (!window.confirm('Clear all agents from Orchestra?')) return;
      try {
        state.selectedId = '';
        await saveGraph({ nodes: [], edges: [] });
        api.toast('Team cleared');
      } catch (e) {
        api.toast(e.message || 'Clear failed');
      }
    });
    topBar.appendChild(clear);
  }
  canvas.appendChild(topBar);

  const visited = new Set(leaders.map((l) => l.id));
  if (leader) {
    const lCard = api.el('div', 'oc-d-card oc-d-leader' + (state.selectedId === leader.id ? ' is-sel' : ''));
    lCard.appendChild(agentAvatar(leader.agent, api.agentName(leader.agent)));
    const info = api.el('div', 'oc-d-info');
    const m = agentDefaultModel(api, leader.agent);
    info.appendChild(api.el('div', 'oc-d-title', [api.agentName(leader.agent), m].filter(Boolean).join(' · ')));
    const limTxt = cfg.maxConcurrent >= (cfg.noLimit || 65535) ? 'No parallel limit' : 'Max ' + cfg.maxConcurrent + ' parallel';
    info.appendChild(api.el('div', 'oc-d-sub', 'Leads your chats · ' + limTxt));
    lCard.appendChild(info);
    lCard.addEventListener('click', () => {
      state.selectedId = state.selectedId === leader.id ? '' : leader.id;
      paint();
    });
    canvas.appendChild(lCard);

    const direct = childrenOf(graph, leader.id, visited);
    const unlinked = (graph.nodes || []).filter((n) => n.role !== 'orchestrator' && !visited.has(n.id));
    const allDirect = direct.concat(unlinked);

    if (allDirect.length) {
      canvas.appendChild(api.el('div', 'oc-branch-lbl', 'DIRECT HELPERS'));
      for (const h of allDirect) {
        visited.add(h.id);
        const subChildren = childrenOf(graph, h.id, visited);
        const isSel = state.selectedId === h.id;
        const hCard = api.el('div', 'oc-d-card oc-d-helper' + (isSel ? ' is-sel' : ''));
        const hTop = api.el('div', 'oc-d-row');
        hTop.appendChild(agentAvatar(h.agent, api.agentName(h.agent)));
        const hInfo = api.el('div', 'oc-d-info');
        const hm = agentDefaultModel(api, h.agent);
        hInfo.appendChild(api.el('div', 'oc-d-sub', [api.agentName(h.agent), hm].filter(Boolean).join(' · ')));
        const instTitle = (h.instructions || '').split('\n')[0].trim() || api.agentName(h.agent);
        hInfo.appendChild(api.el('div', 'oc-d-title', instTitle.slice(0, 46)));
        hTop.appendChild(hInfo);
        hCard.appendChild(hTop);

        const hFoot = api.el('div', 'oc-d-foot');
        hFoot.appendChild(api.el('span', 'oc-d-role', h.role === 'reviewer' ? 'Reviewer' : h.role === 'planner' ? 'Planner' : 'Helper'));
        if (subChildren.length) {
          hFoot.appendChild(api.el('span', 'oc-d-sub', subChildren.length + (subChildren.length === 1 ? ' sub-helper' : ' sub-helpers')));
        }
        hCard.appendChild(hFoot);

        if (nestedOn && !subChildren.length) {
          const addSub = api.el('button', 'oc-add-sub', '+ Add sub-helper under ' + api.agentName(h.agent));
          addSub.type = 'button';
          addSub.addEventListener('click', (e) => {
            e.stopPropagation();
            openHelper({ node: null, parentId: h.id });
          });
          hCard.appendChild(addSub);
        }

        hCard.addEventListener('click', () => {
          state.selectedId = isSel ? '' : h.id;
          paint();
        });
        canvas.appendChild(hCard);

        for (const sub of subChildren) {
          const sRow = api.el('div', 'oc-sub-row');
          sRow.appendChild(api.el('span', 'oc-stem is-live'));
          const sCard = api.el('div', 'oc-d-card oc-d-subcard' + (state.selectedId === sub.id ? ' is-sel' : ''));
          sCard.appendChild(agentAvatar(sub.agent, api.agentName(sub.agent), { small: true }));
          const sInfo = api.el('div', 'oc-d-info');
          const sTitle = (sub.instructions || '').split('\n')[0].trim() || api.agentName(sub.agent);
          sInfo.appendChild(api.el('div', 'oc-d-title', sTitle.slice(0, 42)));
          sInfo.appendChild(api.el('div', 'oc-d-sub', api.agentName(sub.agent) + ' · depth 2'));
          sCard.appendChild(sInfo);
          sCard.addEventListener('click', () => {
            state.selectedId = state.selectedId === sub.id ? '' : sub.id;
            paint();
          });
          sRow.appendChild(sCard);
          canvas.appendChild(sRow);
        }
      }
    }
  } else {
    canvas.appendChild(api.el('p', 'oc-empty', 'Tap + Add leader to start building your team diagram.'));
  }

  canvasWrap.appendChild(canvas);
  page.appendChild(canvasWrap);

  const foot = api.el('div', 'oc-diag-foot');
  if (selected) {
    const bar = api.el('div', 'oc-sel-bar');
    bar.appendChild(api.el('span', 'oc-sel-name', api.agentName(selected.agent)));
    const editBtn = api.el('button', 'oc-sel-act is-acc', 'Edit');
    editBtn.type = 'button';
    editBtn.addEventListener('click', () => {
      if (selected.role === 'orchestrator') openLeaderPicker();
      else openHelper({ node: selected, parentId: leader ? leader.id : '' });
    });
    const subBtn = api.el('button', 'oc-sel-act', 'Add sub-helper');
    subBtn.type = 'button';
    subBtn.addEventListener('click', () => openHelper({ node: null, parentId: selected.id }));
    const discBtn = api.el('button', 'oc-sel-act is-err', 'Disconnect');
    discBtn.type = 'button';
    discBtn.addEventListener('click', async () => {
      try {
        const nodes = (graph.nodes || []).filter((n) => n.id !== selected.id);
        const edges = (graph.edges || []).filter((e) => e.from !== selected.id && e.to !== selected.id);
        state.selectedId = '';
        await saveGraph({ nodes, edges });
        api.toast('Disconnected');
      } catch (e) {
        api.toast(e.message || 'Disconnect failed');
      }
    });
    bar.append(editBtn, subBtn, discBtn);
    foot.appendChild(bar);
  }

  const zoomBar = api.el('div', 'oc-zoom-bar');
  const zOut = api.el('button', 'oc-z-btn', '−');
  zOut.type = 'button';
  zOut.addEventListener('click', () => { state.zoom = Math.max(0.7, +(state.zoom - 0.1).toFixed(2)); paint(); });
  const zLbl = api.el('span', 'oc-z-val', Math.round(state.zoom * 100) + '%');
  const zIn = api.el('button', 'oc-z-btn', '+');
  zIn.type = 'button';
  zIn.addEventListener('click', () => { state.zoom = Math.min(1.3, +(state.zoom + 0.1).toFixed(2)); paint(); });
  const zFit = api.el('button', 'oc-z-fit', 'Fit');
  zFit.type = 'button';
  zFit.addEventListener('click', () => { state.zoom = 1; paint(); });
  zoomBar.append(zOut, zLbl, zIn, zFit);
  foot.appendChild(zoomBar);

  page.appendChild(foot);
  return page;
}
