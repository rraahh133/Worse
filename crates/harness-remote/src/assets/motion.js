/*
 * Motion driver for view transitions and incoming chat turns (styles in motion.css).
 * Only transform and opacity; respects prefers-reduced-motion.
 */

let sessionShownAt = 0;

/** Kept exported for compatibility with older callers. */
export function attachLens() {}

/** Called by show() in app.js after switching views. */
export function viewChanged(prev, next) {
  if (prev === next) return;
  const node = document.getElementById('view-' + next);
  if (!node) return;
  if (next === 'session') sessionShownAt = performance.now();
  if (!prev) return;
  node.classList.remove('ui-enter');
  void node.offsetWidth;
  node.classList.add('ui-enter');
  setTimeout(() => node.classList.remove('ui-enter'), 260);
}

function watchTurns() {
  const turns = document.getElementById('turns');
  if (!turns || !window.MutationObserver) return;
  new MutationObserver((records) => {
    if (performance.now() - sessionShownAt < 900) return;
    const added = records
      .flatMap((r) => [...r.addedNodes])
      .filter((n) => n instanceof Element && n.matches('article.turn'));
    if (added.length > 2) return;
    for (const node of added) {
      node.classList.add('ui-new');
      setTimeout(() => node.classList.remove('ui-new'), 280);
    }
  }).observe(turns, { childList: true });
}

export function initMotion() {
  watchTurns();
}
