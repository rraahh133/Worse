const PERM_MODES = [
  { id: 'ask', label: 'Ask' },
  { id: 'acceptEdits', label: 'Accept edits' },
  { id: 'machine', label: 'Machine' },
];

function makeSwitch(api, on, onToggle) {
  const btn = api.el('button', 'oc-switch' + (on ? ' on' : ''));
  btn.type = 'button';
  btn.setAttribute('role', 'switch');
  btn.setAttribute('aria-checked', on ? 'true' : 'false');
  btn.appendChild(api.el('span', 'oc-knob'));
  btn.addEventListener('click', onToggle);
  return btn;
}

function openAddRouteDialog(ctx) {
  const { api, state, saveGraph } = ctx;
  const nodes = (state.graph && state.graph.nodes) || [];
  if (nodes.length < 2) {
    api.toast('Add at least two agents to Orchestra first');
    return;
  }
  const ov = api.el('div', 'oc-ov');
  const sheet = api.el('div', 'oc-sheet');
  sheet.appendChild(api.el('span', 'oc-grab'));
  const head = api.el('div', 'oc-shead');
  head.appendChild(api.el('h3', null, 'Add delegation route'));
  const x = api.el('button', 'oc-x', '×');
  x.type = 'button';
  x.addEventListener('click', () => ov.remove());
  head.appendChild(x);
  sheet.appendChild(head);

  const body = api.el('div', 'oc-sbody');
  const fromSel = api.el('select', 'oc-select');
  const toSel = api.el('select', 'oc-select');
  for (const n of nodes) {
    const label = api.agentName(n.agent) + ' (' + n.role + ')';
    const o1 = api.el('option', null, label);
    o1.value = n.id;
    const o2 = api.el('option', null, label);
    o2.value = n.id;
    fromSel.appendChild(o1);
    toSel.appendChild(o2);
  }
  if (nodes.length > 1) toSel.value = nodes[1].id;
  body.append(api.el('p', 'oc-sec-cap', 'From'), fromSel, api.el('p', 'oc-sec-cap', 'To'), toSel);
  sheet.appendChild(body);

  const foot = api.el('div', 'oc-sfoot');
  const cancel = api.el('button', 'oc-cancel-btn', 'Cancel');
  cancel.type = 'button';
  cancel.addEventListener('click', () => ov.remove());
  const add = api.el('button', 'oc-save-btn', 'Add route');
  add.type = 'button';
  add.addEventListener('click', async () => {
    if (fromSel.value === toSel.value) {
      api.toast('Choose two different agents');
      return;
    }
    add.disabled = true;
    try {
      const edges = (state.graph.edges || []).concat([{ from: fromSel.value, to: toSel.value }]);
      await saveGraph({ nodes: state.graph.nodes, edges });
      ov.remove();
      api.toast('Route added');
    } catch (e) {
      add.disabled = false;
      api.toast(e && e.message ? e.message : 'Could not add route');
    }
  });
  foot.append(api.el('span', 'oc-spacer'), cancel, add);
  sheet.appendChild(foot);
  ov.addEventListener('click', (e) => { if (e.target === ov) ov.remove(); });
  ov.appendChild(sheet);
  document.body.appendChild(ov);
}

export function renderRouting(ctx) {
  const { api, state, saveGraph, saveSetting, saveDecision, setSubview } = ctx;
  const cfg = state.config || {};
  const dec = cfg.decision || { provider: '', model: '', delegation: false, providers: [] };
  const graph = state.graph || { nodes: [], edges: [] };
  const allAgents = [...(api.agents().values ? api.agents().values() : [])];

  const page = api.el('div', 'oc-page');

  const head = api.el('header', 'oc-route-head');
  const back = api.el('button', 'oc-back-icon');
  back.type = 'button';
  back.setAttribute('aria-label', 'Back to Orchestra');
  back.innerHTML = '<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 12H5M12 19l-7-7 7-7"/></svg>';
  back.addEventListener('click', () => setSubview('list'));
  const hInfo = api.el('div', 'oc-route-hinfo');
  hInfo.append(
    api.el('h2', 'oc-route-title', 'Routing & advanced rules'),
    api.el('p', 'oc-route-sub', 'Orchestra · Expanded rules'),
  );
  const collapse = api.el('button', 'oc-link', 'Collapse');
  collapse.type = 'button';
  collapse.addEventListener('click', () => setSubview('list'));
  head.append(back, hInfo, collapse);
  page.appendChild(head);

  const body = api.el('div', 'oc-body oc-route-body');

  const r1 = api.el('div', 'oc-rule-row');
  const r1L = api.el('div', 'oc-limit-text');
  r1L.append(
    api.el('div', 'oc-limit-title', 'Default helper'),
    api.el('div', 'oc-limit-sub', 'Used when a delegated task does not name an agent'),
  );
  const defSel = api.el('select', 'oc-pill-select');
  for (const ag of allAgents) {
    const o = api.el('option', null, ag.displayName || ag.id);
    o.value = ag.id;
    defSel.appendChild(o);
  }
  if (cfg.defaultAgent && !allAgents.some((a) => a.id === cfg.defaultAgent)) {
    const o = api.el('option', null, cfg.defaultAgent);
    o.value = cfg.defaultAgent;
    defSel.appendChild(o);
  }
  defSel.value = cfg.defaultAgent || (allAgents[0] ? allAgents[0].id : '');
  defSel.addEventListener('change', () => {
    saveSetting('orchestra.defaultAgent', defSel.value).catch((e) => api.toast(e.message));
  });
  r1.append(r1L, defSel);
  body.appendChild(r1);

  const r2 = api.el('div', 'oc-rule-block');
  r2.appendChild(api.el('div', 'oc-limit-title', 'Default permission mode'));
  const modeRow = api.el('div', 'oc-mode-chips');
  for (const m of PERM_MODES) {
    const on = cfg.defaultMode === m.id;
    const b = api.el('button', 'oc-mode-chip' + (on ? ' on' : ''), m.label);
    b.type = 'button';
    b.addEventListener('click', () => {
      saveSetting('orchestra.defaultMode', m.id).catch((e) => api.toast(e.message));
    });
    modeRow.appendChild(b);
  }
  r2.appendChild(modeRow);
  body.appendChild(r2);

  const r3 = api.el('div', 'oc-rule-row');
  const r3L = api.el('div', 'oc-limit-text');
  r3L.append(
    api.el('div', 'oc-limit-title', 'Auto-claim paths'),
    api.el('div', 'oc-limit-sub', 'Helpers claim files before editing to avoid collisions'),
  );
  r3.append(
    r3L,
    makeSwitch(api, Boolean(cfg.autoClaim), () => {
      saveSetting('orchestra.autoClaim', !cfg.autoClaim).catch((e) => api.toast(e.message));
    }),
  );
  body.appendChild(r3);

  const r4 = api.el('div', 'oc-rule-block');
  const r4Top = api.el('div', 'oc-rule-row oc-noborder');
  r4Top.appendChild(api.el('div', 'oc-limit-title', 'Decision model'));
  const provSel = api.el('select', 'oc-pill-select');
  const offOpt = api.el('option', null, 'Off');
  offOpt.value = '';
  provSel.appendChild(offOpt);
  for (const p of dec.providers || []) {
    const o = api.el('option', null, p.label || p.id);
    o.value = p.id;
    provSel.appendChild(o);
  }
  provSel.value = dec.provider || '';
  provSel.addEventListener('change', () => {
    saveDecision({ provider: provSel.value }).catch((e) => api.toast(e.message));
  });
  r4Top.appendChild(provSel);
  r4.appendChild(r4Top);

  const modBox = api.el('label', 'oc-inline-input');
  modBox.appendChild(api.el('span', 'oc-in-lbl', 'Router model id'));
  const modInp = api.el('input', 'oc-in-val');
  modInp.type = 'text';
  modInp.value = dec.model || '';
  modInp.placeholder = 'default model';
  modInp.addEventListener('change', () => {
    saveDecision({ model: modInp.value.trim() }).catch((e) => api.toast(e.message));
  });
  modBox.appendChild(modInp);
  r4.appendChild(modBox);
  body.appendChild(r4);

  const r5 = api.el('div', 'oc-rule-row');
  const r5L = api.el('div', 'oc-limit-text');
  r5L.append(
    api.el('div', 'oc-limit-title', 'Pick helper automatically'),
    api.el('div', 'oc-limit-sub', 'Falls back to first available helper when off or slow'),
  );
  r5.append(
    r5L,
    makeSwitch(api, Boolean(dec.delegation), () => {
      saveDecision({ delegation: !dec.delegation }).catch((e) => api.toast(e.message));
    }),
  );
  body.appendChild(r5);

  const r6 = api.el('div', 'oc-rule-block');
  const r6Head = api.el('div', 'oc-rule-head-row');
  const lineCount = (cfg.instructions || '').trim() ? (cfg.instructions || '').split('\n').length : 0;
  const lineMeta = api.el('span', 'oc-meta-mono', lineCount + (lineCount === 1 ? ' line' : ' lines') + ' · Markdown');
  r6Head.append(api.el('div', 'oc-limit-title', 'Shared helper instructions'), lineMeta);
  const ta = api.el('textarea', 'oc-textarea oc-mono-ta');
  ta.rows = 3;
  ta.maxLength = 8000;
  ta.value = cfg.instructions || '';
  ta.placeholder = '- Run crate unit tests before finishing\n- Claim edited file paths first';
  ta.addEventListener('input', () => {
    const n = ta.value.trim() ? ta.value.split('\n').length : 0;
    lineMeta.textContent = n + (n === 1 ? ' line' : ' lines') + ' · Markdown';
  });
  ta.addEventListener('blur', () => {
    if (ta.value !== (cfg.instructions || '')) {
      saveSetting('orchestra.instructions', ta.value).catch((e) => api.toast(e.message));
    }
  });
  r6.append(r6Head, ta);
  body.appendChild(r6);

  const edges = graph.edges || [];
  const r7 = api.el('div', 'oc-rule-block');
  const r7Head = api.el('div', 'oc-rule-head-row');
  r7Head.appendChild(api.el('div', 'oc-limit-title', 'Delegation routes (' + edges.length + ')'));
  const addRoute = api.el('button', 'oc-link', '+ Add route');
  addRoute.type = 'button';
  addRoute.addEventListener('click', () => openAddRouteDialog(ctx));
  r7Head.appendChild(addRoute);
  r7.appendChild(r7Head);

  if (!edges.length) {
    r7.appendChild(api.el('p', 'oc-hint', 'No delegation routes yet.'));
  } else {
    const list = api.el('div', 'oc-routes-list');
    edges.forEach((edge, idx) => {
      const from = (graph.nodes || []).find((n) => n.id === edge.from);
      const to = (graph.nodes || []).find((n) => n.id === edge.to);
      const row = api.el('div', 'oc-route-chip');
      const txt =
        (from ? api.agentName(from.agent) : edge.from) +
        ' → ' +
        (to ? api.agentName(to.agent) : edge.to) +
        (to && to.role ? ' · ' + to.role : '');
      row.appendChild(api.el('span', 'oc-route-txt', txt));
      const rm = api.el('button', 'oc-route-x', '×');
      rm.type = 'button';
      rm.setAttribute('aria-label', 'Remove route');
      rm.addEventListener('click', async () => {
        try {
          const next = edges.filter((_, i) => i !== idx);
          await saveGraph({ nodes: graph.nodes, edges: next });
        } catch (e) {
          api.toast(e.message || 'Could not remove route');
        }
      });
      row.appendChild(rm);
      list.appendChild(row);
    });
    r7.appendChild(list);
  }
  body.appendChild(r7);

  page.appendChild(body);
  return page;
}
