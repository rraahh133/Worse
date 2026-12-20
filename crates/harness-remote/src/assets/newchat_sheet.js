// Bottom sheets of the phone's new-chat page (project, model), plus its icons. The sheet slides up on a
// spring, can be dragged down to close, and repaints in place when a choice changes the content.

const ICONS = {
  close: '<path d="M6 6l12 12M18 6 6 18"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  chev: '<path d="m6 9 6 6 6-6"/>',
  up: '<path d="M12 19V5M5.5 11.5 12 5l6.5 6.5"/>',
  folder:
    '<path d="M3 7.5A1.5 1.5 0 0 1 4.5 6H9l2 2h8.5A1.5 1.5 0 0 1 21 9.5v8A1.5 1.5 0 0 1 19.5 19h-15A1.5 1.5 0 0 1 3 17.5Z"/>',
};

export function icon(name) {
  const size = name === 'chev' ? 14 : name === 'check' ? 18 : 20;
  return (
    '<svg class="nh-ic nh-ic-' + name + '" viewBox="0 0 24 24" width="' + size + '" height="' + size +
    '" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
    (ICONS[name] || '') + '</svg>'
  );
}

/**
 * Opens a sheet titled `title`. `build(body, done, repaint)` fills `body`; `done()` closes the sheet,
 * `repaint()` rebuilds the body (for choices that change what the sheet lists).
 */
export function openSheet(api, title, build) {
  const wrap = api.el('div', 'nh-sheet-wrap');
  const dim = api.el('div', 'nh-sheet-dim');
  const panel = api.el('div', 'nh-sheet');
  panel.setAttribute('role', 'dialog');
  panel.setAttribute('aria-label', title);
  const grab = api.el('div', 'nh-grab');
  grab.appendChild(api.el('span'));
  const head = api.el('div', 'nh-sheet-head');
  head.appendChild(api.el('h2', null, title));
  const body = api.el('div', 'nh-sheet-body');
  panel.append(grab, head, body);
  wrap.append(dim, panel);
  document.body.appendChild(wrap);

  let closed = false;
  const done = () => {
    if (closed) return;
    closed = true;
    panel.style.transform = '';
    wrap.classList.remove('is-open');
    setTimeout(() => wrap.remove(), 320);
  };
  const repaint = () => {
    if (closed) return;
    const scroll = body.scrollTop;
    body.textContent = '';
    build(body, done, repaint);
    body.scrollTop = scroll;
  };
  repaint();
  dim.addEventListener('click', done);
  requestAnimationFrame(() => requestAnimationFrame(() => wrap.classList.add('is-open')));

  // 下拉关闭：从把手或标题区域往下拖。
  let startY = 0;
  let dy = 0;
  let dragging = false;
  const down = (e) => {
    dragging = true;
    startY = e.clientY;
    dy = 0;
    panel.classList.add('is-drag');
    if (e.pointerId !== undefined) e.currentTarget.setPointerCapture(e.pointerId);
  };
  const move = (e) => {
    if (!dragging) return;
    dy = Math.max(0, e.clientY - startY);
    panel.style.transform = 'translateY(' + dy + 'px)';
  };
  const up = () => {
    if (!dragging) return;
    dragging = false;
    panel.classList.remove('is-drag');
    if (dy > 90) done();
    else panel.style.transform = '';
  };
  for (const zone of [grab, head]) {
    zone.addEventListener('pointerdown', down);
    zone.addEventListener('pointermove', move);
    zone.addEventListener('pointerup', up);
    zone.addEventListener('pointercancel', up);
  }
  return done;
}
