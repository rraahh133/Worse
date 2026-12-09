import { agentAvatar } from '/assets/avatar.js';
import { agentDefaultModel } from '/assets/orchestra.js';

const ROLES = [
  { id: 'subagent', title: 'Helper', tag: 'subagent', desc: 'Handles delegated tasks and edits files in its assigned scope' },
  { id: 'reviewer', title: 'Reviewer', tag: 'reviewer', desc: 'Checks diffs, catches bugs, and runs verification tests' },
  { id: 'planner', title: 'Planner', tag: 'planner', desc: 'Breaks larger tasks into steps before anyone writes code' },
];

export function openHelperSheet(ctx, opts) {
  const { api, state, saveGraph } = ctx;
  const editing = opts && opts.node ? opts.node : null;
  const parentId = (opts && opts.parentId) || '';
  const graph = state.graph || { nodes: [], edges: [] };
  const leader =
    (graph.nodes || []).find((n) => n.id === parentId) ||
    (graph.nodes || []).find((n) => n.role === 'orchestrator') ||
    null;
  const leaderName = leader ? api.agentName(leader.agent) : 'Leader';

  const usedAgents = new Set((graph.nodes || []).filter((n) => !editing || n.id !== editing.id).map((n) => n.agent));
  const allAgents = [...(api.agents().values ? api.agents().values() : [])];
  const candidates = editing ? allAgents.filter((a) => a.id === editing.agent || !usedAgents.has(a.id)) : allAgents.filter((a) => !usedAgents.has(a.id));

  if (!candidates.length) {
    api.toast('Every available agent is already in the Orchestra');
    return;
  }

  let pickedAgent = editing ? editing.agent : candidates[0].id;
  let pickedRole = editing ? (editing.role === 'orchestrator' ? 'subagent' : editing.role || 'subagent') : 'subagent';
  let instructions = editing ? editing.instructions || '' : '';

  const ov = api.el('div', 'oc-ov');
  const sheet = api.el('div', 'oc-sheet oc-helper-sheet');
  sheet.appendChild(api.el('span', 'oc-grab'));

  const head = api.el('div', 'oc-shead');
  const hLeft = api.el('div', 'oc-shead-l');
  hLeft.append(
    api.el('h3', null, editing ? 'Edit helper' : 'Add helper'),
    api.el('p', 'oc-ssub', 'Reports to ' + leaderName),
  );
  const closeBtn = api.el('button', 'oc-x', '×');
  closeBtn.type = 'button';
  closeBtn.addEventListener('click', () => ov.remove());
  head.append(hLeft, closeBtn);
  sheet.appendChild(head);

  const body = api.el('div', 'oc-sbody');

  const agentCard = api.el('div', 'oc-field-card');
  const agentRow = api.el('div', 'oc-agent-pick');
  const avSlot = api.el('span', 'oc-av-slot');
  const agInfo = api.el('div', 'oc-ag-col');
  agInfo.appendChild(api.el('span', 'oc-flbl', 'Agent'));
  const agSel = api.el('select', 'oc-select-inline');
  for (const ag of candidates) {
    const o = api.el('option', null, ag.displayName || ag.id);
    o.value = ag.id;
    agSel.appendChild(o);
  }
  agSel.value = pickedAgent;
  agInfo.appendChild(agSel);
  agentRow.append(avSlot, agInfo);
  agentCard.appendChild(agentRow);
  body.appendChild(agentCard);

  const modelCard = api.el('div', 'oc-model-card');
  const mLeft = api.el('div', 'oc-m-left');
  mLeft.appendChild(api.el('span', 'oc-flbl', 'Model'));
  const mVal = api.el('div', 'oc-m-val');
  mLeft.appendChild(mVal);
  const changeLink = api.el('button', 'oc-link', 'Change in Agents');
  changeLink.type = 'button';
  changeLink.addEventListener('click', () => {
    ov.remove();
    api.openSettings('agents');
  });
  modelCard.append(mLeft, changeLink);
  body.appendChild(modelCard);

  body.appendChild(api.el('label', 'oc-acc-lbl', 'What should ' + leaderName + ' use it for?'));
  const ta = api.el('textarea', 'oc-textarea');
  ta.rows = 3;
  ta.maxLength = 4000;
  ta.value = instructions;
  ta.placeholder = 'e.g. Frontend and UI work, code review, or running tests';
  body.appendChild(ta);
  body.appendChild(api.el('p', 'oc-hint', 'Shown to ' + leaderName + ' when deciding who gets a task'));

  body.appendChild(api.el('p', 'oc-sec-cap', 'Role'));
  const rolesBox = api.el('div', 'oc-roles');
  body.appendChild(rolesBox);

  body.appendChild(api.el('p', 'oc-sec-cap', 'Preview: how ' + leaderName + ' sees this helper'));
  const preview = api.el('div', 'oc-preview');
  const pHead = api.el('div', 'oc-prev-h');
  const pBody = api.el('div', 'oc-prev-b');
  preview.append(pHead, pBody);
  body.appendChild(preview);

  sheet.appendChild(body);

  const foot = api.el('div', 'oc-sfoot');
  if (editing) {
    const rm = api.el('button', 'oc-rm-btn', 'Remove');
    rm.type = 'button';
    rm.addEventListener('click', async () => {
      rm.disabled = true;
      try {
        const nodes = (graph.nodes || []).filter((n) => n.id !== editing.id);
        const edges = (graph.edges || []).filter((e) => e.from !== editing.id && e.to !== editing.id);
        await saveGraph({ nodes, edges });
        ov.remove();
        api.toast('Helper removed');
      } catch (err) {
        rm.disabled = false;
        api.toast(err && err.message ? err.message : 'Remove failed');
      }
    });
    foot.appendChild(rm);
  }
  const spacer = api.el('span', 'oc-spacer');
  const cancel = api.el('button', 'oc-cancel-btn', 'Cancel');
  cancel.type = 'button';
  cancel.addEventListener('click', () => ov.remove());
  const save = api.el('button', 'oc-save-btn', 'Save helper');
  save.type = 'button';
  foot.append(spacer, cancel, save);
  sheet.appendChild(foot);

  const sync = () => {
    const name = api.agentName(pickedAgent);
    const model = agentDefaultModel(api, pickedAgent);
    avSlot.textContent = '';
    avSlot.appendChild(agentAvatar(pickedAgent, name));
    mVal.textContent = model ? `Uses ${name}'s default: ${model}` : `Uses ${name}'s default model`;

    rolesBox.textContent = '';
    for (const r of ROLES) {
      const on = pickedRole === r.id;
      const card = api.el('button', 'oc-role-card' + (on ? ' on' : ''));
      card.type = 'button';
      const radio = api.el('span', 'oc-radio' + (on ? ' on' : ''));
      const text = api.el('span', 'oc-role-text');
      const top = api.el('span', 'oc-role-top');
      top.append(api.el('b', null, r.title), api.el('span', 'oc-role-code', r.tag));
      text.append(top, api.el('span', 'oc-role-desc', r.desc));
      card.append(radio, text);
      card.addEventListener('click', () => {
        pickedRole = r.id;
        sync();
      });
      rolesBox.appendChild(card);
    }

    pHead.textContent = `${pickedAgent} (${pickedRole}${model ? ' · ' + model : ''})`;
    const snip = ta.value.trim();
    pBody.textContent = snip ? '"' + (snip.length > 72 ? snip.slice(0, 72) + '…' : snip) + '"' : '"General helper"';
  };

  agSel.addEventListener('change', () => {
    pickedAgent = agSel.value;
    sync();
  });
  ta.addEventListener('input', sync);

  save.addEventListener('click', async () => {
    save.disabled = true;
    try {
      const nodes = (graph.nodes || []).map((n) => ({ ...n }));
      const edges = (graph.edges || []).map((e) => ({ ...e }));
      const cleanInst = ta.value.trim();
      if (editing) {
        const hit = nodes.find((n) => n.id === editing.id);
        if (hit) {
          hit.agent = pickedAgent;
          hit.role = pickedRole;
          hit.instructions = cleanInst;
        }
      } else {
        const id = 'n-' + Date.now().toString(36) + Math.random().toString(36).slice(2, 5);
        nodes.push({ id, agent: pickedAgent, role: pickedRole, x: 0, y: 0, instructions: cleanInst });
        const targetParent = parentId || (leader && leader.id) || '';
        if (targetParent && targetParent !== id) {
          edges.push({ from: targetParent, to: id });
        }
      }
      await saveGraph({ nodes, edges });
      ov.remove();
      api.toast(editing ? 'Helper updated' : 'Helper added');
    } catch (err) {
      save.disabled = false;
      api.toast(err && err.message ? err.message : 'Save failed');
    }
  });

  sync();
  ov.addEventListener('click', (e) => { if (e.target === ov) ov.remove(); });
  ov.appendChild(sheet);
  document.body.appendChild(ov);
}
