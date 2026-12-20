/*
 * Liquid Glass motion driver (styles in motion.css): the glass lens of the tab capsule (slides from
 * the last tab, follows a drag, lifts while moving), pages that slide sideways (the old one out, the new one in), a tab bar that
 * shrinks while scrolling down, a gliding selected pill in segmented controls, and new chat turns
 * rising in. Everything is decoration: a failure here never blocks navigation.
 */

const TABS = ['list', 'orchestra', 'usage', 'settings'];
const PAGE_CLASSES = ['lq-in-r', 'lq-in-l', 'lq-in-back', 'lq-out-l', 'lq-out-r', 'lq-out-back', 'lq-fade', 'lq-tab'];
const PAGE_MS = 480;
const SEGMENTS = '.sx-tabs, .us-seg, .pair-seg';

let lastLens = -1;
let sessionShownAt = 0;
const reduced = () => window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

/* ---------- tab capsule lens ---------- */

/** Called by bottomNav() for every dock it builds. */
export function attachLens(nav, active) {
  const items = [...nav.querySelectorAll('.app-nav-item')];
  if (!items.length || active < 0) return;
  const lens = document.createElement('span');
  lens.className = 'app-nav-lens';
  lens.setAttribute('aria-hidden', 'true');
  nav.style.setProperty('--n', String(items.length));
  setLens(lens, lastLens < 0 ? active : lastLens, true);
  nav.dataset.active = String(active);
  nav.classList.add('has-lens');
  nav.prepend(lens);
  bindDrag(nav, lens, items);
  requestAnimationFrame(() => {
    if (nav.isConnected && nav.closest('.view:not([hidden])')) playLens(nav);
  });
}

function setLens(lens, index, instant) {
  lens.classList.toggle('is-instant', Boolean(instant));
  lens.style.setProperty('--i', String(index));
}

/** Slides the lens of a freshly shown dock from the previously active tab to its own. */
function playLens(nav) {
  const lens = nav.querySelector('.app-nav-lens');
  const active = Number(nav.dataset.active);
  if (!lens || Number.isNaN(active)) return;
  const from = lastLens < 0 ? active : lastLens;
  lastLens = active;
  setLens(lens, from, true);
  if (from === active || reduced()) return;
  void lens.offsetWidth;
  setLens(lens, active, false);
  lens.classList.add('is-lift');
  setTimeout(() => lens.classList.remove('is-lift'), 380);
}

function bindDrag(nav, lens, items) {
  const n = items.length;
  let start = null;
  let dragging = false;
  let suppress = false;
  const indexAt = (x) => {
    const box = nav.getBoundingClientRect();
    const w = (box.width - 10 - (n - 1) * 2) / n;
    return Math.max(0, Math.min(n - 1, (x - box.left - 5 - w / 2) / (w + 2)));
  };
  nav.addEventListener('pointerdown', (e) => {
    start = { x: e.clientX, id: e.pointerId };
    dragging = false;
    lens.classList.add('is-lift');
  });
  nav.addEventListener('pointermove', (e) => {
    if (!start || e.pointerId !== start.id) return;
    if (!dragging && Math.abs(e.clientX - start.x) > 8) {
      dragging = true;
      nav.classList.add('is-dragging');
      try { nav.setPointerCapture(e.pointerId); } catch (_) {}
    }
    if (dragging) setLens(lens, indexAt(e.clientX), false);
  });
  const end = (e) => {
    if (!start) return;
    lens.classList.remove('is-lift');
    nav.classList.remove('is-dragging');
    if (dragging) {
      const target = Math.round(indexAt(e.clientX));
      const active = Number(nav.dataset.active);
      setLens(lens, target, false);
      suppress = true;
      setTimeout(() => (suppress = false), 0);
      lastLens = target;
      if (target !== active && items[target]) setTimeout(() => items[target].click(), 140);
      else lastLens = active;
    }
    start = null;
    dragging = false;
  };
  nav.addEventListener('pointerup', end);
  nav.addEventListener('pointercancel', end);
  // 拖动结束时浏览器还会补发一次 click，落在起点的按钮上；吞掉它，只认松手位置。
  nav.addEventListener('click', (e) => {
    if (suppress) {
      e.stopPropagation();
      e.preventDefault();
    }
  }, true);
}

/* ---------- pages ---------- */

let current = '';
const ghosts = new Map();

/** Keeps the page we just left visible while it slides out, then hides it again. */
function ghost(name, cls) {
  const node = document.getElementById('view-' + name);
  if (!node) return;
  clearTimeout(ghosts.get(name));
  node.hidden = false;
  node.inert = true;
  node.classList.remove(...PAGE_CLASSES);
  node.classList.add('lq-ghost', cls);
  ghosts.set(name, setTimeout(() => {
    node.classList.remove('lq-ghost', cls);
    node.inert = false;
    if (current !== name) node.hidden = true;
  }, PAGE_MS));
}

function slide(node, cls) {
  node.classList.remove(...PAGE_CLASSES);
  void node.offsetWidth;
  node.classList.add(cls);
  setTimeout(() => node.classList.remove(cls), PAGE_MS);
}

/** Called by show() in app.js after the views switched: the old page slides out, the new one in. */
export function viewChanged(prev, next) {
  if (prev === next) return;
  current = next;
  const node = document.getElementById('view-' + next);
  if (!node) return;
  if (next === 'session') sessionShownAt = performance.now();
  // 修复：快速连点时上一次的“残影”页面还在，立刻收起，避免两页叠在一起。
  for (const [name, timer] of ghosts) {
    if (name === next) {
      clearTimeout(timer);
      node.classList.remove('lq-ghost', ...PAGE_CLASSES);
      node.inert = false;
      ghosts.delete(name);
    }
  }
  const nav = node.querySelector('.app-dock .app-nav');
  if (nav) playLens(nav);
  const dock = node.querySelector('.app-dock');
  if (dock) dock.classList.remove('is-min');
  if (reduced() || !prev || prev === 'pair') return;
  if (next === 'pair') return slide(node, 'lq-fade');
  let inCls;
  let outCls;
  if (next === 'session' || (next === 'pulls' && prev !== 'session')) [inCls, outCls] = ['lq-in-r', 'lq-out-back'];
  else if (prev === 'session' || prev === 'pulls') [inCls, outCls] = ['lq-in-back', 'lq-out-r'];
  else if (TABS.includes(prev) && TABS.includes(next)) {
    // 修复：标签之间不再整页滑动（会出现黑屏和半截旧页），只淡入新页，旧页直接隐藏。
    return slide(node, 'lq-tab');
  } else {
    const forward = TABS.indexOf(next) > TABS.indexOf(prev);
    [inCls, outCls] = forward ? ['lq-in-r', 'lq-out-l'] : ['lq-in-l', 'lq-out-r'];
  }
  ghost(prev, outCls);
  slide(node, inCls);
}

/* ---------- tab bar shrinks on scroll ---------- */

const lastTop = new WeakMap();
function onScroll(e) {
  const target = e.target;
  if (!(target instanceof Element)) return;
  const view = target.closest('.view:not([hidden])');
  const dock = view && view.querySelector('.app-dock');
  if (!dock) return;
  const top = target.scrollTop;
  const delta = top - (lastTop.get(target) || 0);
  lastTop.set(target, top);
  if (top < 40 || delta < -6) dock.classList.remove('is-min');
  else if (delta > 6 && top > 90) dock.classList.add('is-min');
}

/* ---------- segmented controls ---------- */

let segFrom = null;
function onSegDown(e) {
  const box = e.target instanceof Element && e.target.closest(SEGMENTS);
  const on = box && box.querySelector('.on');
  segFrom = on ? { cls: box.className, rect: on.getBoundingClientRect() } : null;
}
function onSegClick(e) {
  const from = segFrom;
  segFrom = null;
  // 点击时分段按钮常被整组重绘，e.target 已脱离文档，closest() 找不到容器；只要按下时在分段控件里就算。
  if (!from || !(e.target instanceof Element) || reduced()) return;
  requestAnimationFrame(() => {
    const box = [...document.querySelectorAll(SEGMENTS)].find((b) => b.className === from.cls && b.getClientRects().length);
    const on = box && box.querySelector('.on');
    if (!on) return;
    const now = on.getBoundingClientRect();
    if (!now.width || Math.abs(now.left - from.rect.left) < 1) return;
    on.style.setProperty('--gx', from.rect.left - now.left + 'px');
    on.style.setProperty('--gs', String(from.rect.width / now.width));
    on.classList.remove('lq-glide');
    void on.offsetWidth;
    on.classList.add('lq-glide');
    setTimeout(() => on.classList.remove('lq-glide'), 600);
  });
}

/* ---------- chat ---------- */

function watchTurns() {
  const turns = document.getElementById('turns');
  if (!turns || !window.MutationObserver) return;
  new MutationObserver((records) => {
    // 打开会话时一次性插入整段历史，不做动画；只给之后新出现的一两轮加入场动画。
    if (performance.now() - sessionShownAt < 900 || reduced()) return;
    const added = records.flatMap((r) => [...r.addedNodes]).filter((n) => n instanceof Element && n.matches('article.turn'));
    if (added.length > 2) return;
    for (const node of added) {
      node.classList.add('lq-new');
      setTimeout(() => node.classList.remove('lq-new'), 700);
    }
  }).observe(turns, { childList: true });
}

export function initMotion() {
  document.addEventListener('scroll', onScroll, { capture: true, passive: true });
  document.addEventListener('pointerdown', onSegDown, true);
  document.addEventListener('click', onSegClick);
  watchTurns();
}
