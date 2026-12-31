// Agent tiles and inline brand logos for the phone client. Pure DOM, no network.

const FAMILIES = [
  { re: /claude/i, key: 'claude' },
  { re: /deepseek/i, key: 'deepseek' },
  { re: /codex|openai|gpt/i, key: 'codex' },
  { re: /antigravity|agy|gemini/i, key: 'agy' },
  { re: /api|provider|openrouter|kimi|qwen|glm/i, key: 'api' },
];

// 24x24 brand glyphs matching the desktop & phone redesign.
const GLYPHS = {
  claude:
    '<g stroke="#D97757" stroke-width="2.1" stroke-linecap="round"><path d="M12 2.8v18.4M2.8 12h18.4M5.4 5.4l13.2 13.2M18.6 5.4 5.4 18.6M8.5 3.6l7 16.8M20.4 8.5l-16.8 7"/></g>',
  codex:
    '<rect x="2.5" y="2.5" width="19" height="19" rx="5.5" fill="#FFFFFF" stroke="rgba(0,0,0,0.12)" stroke-width="0.8"/><path fill="#5B7CFF" d="M12 5.4c3.6 0 6.5 2.9 6.5 6.6s-2.9 6.6-6.5 6.6-6.5-2.9-6.5-6.6 2.9-6.6 6.5-6.6Z"/><g fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m8.8 10 2.1 2-2.1 2M12.3 14.3h2.9"/></g>',
  deepseek:
    '<path fill="#4D6BFE" d="M20.6 7.3c-.3-.1-.5.1-.7.3l-.3.3a3.4 3.4 0 0 0-2.9-1.3c-1.4 0-2.4.4-3.4 1.3-.9-.6-1.9-1-3.3-1.1-1.2 0-2.6.5-3.6 1.2-.9.6-1.5 1.5-2 2.4-.5 1.1-.6 2.3-.4 3.4.3 1.5 1.1 2.7 2.4 3.6 1.3.9 2.8 1.3 4.4 1.2 1.8-.1 3.4-.8 4.7-2.1.4.2 1 .4 1.6.4h.5c.3 0 .5-.1.5-.3 0-.2-.2-.3-.4-.4-.6-.1-1-.4-1.3-.7a8 8 0 0 0 1.3-3c.9.2 1.8-.1 2.4-.7.7-.7 1-1.7.9-2.6v-1.3c.1-.2 0-.5-.4-.6Zm-9.4 9.6c-2.3 0-4.3-1.6-4.3-3.9 0-.4.4-.6.7-.4 1.5 1 3.3 1.7 5.2 1.7.4 0 .6.4.4.7-.5 1.1-1.1 1.9-2 1.9Zm6.1-6.4c-.4 0-.7-.3-.7-.7s.3-.7.7-.7.7.3.7.7-.3.7-.7.7Z"/>',
  agy:
    '<defs><linearGradient id="agy-g" x1="0" y1="0.5" x2="1" y2="0.5"><stop offset="0%" stop-color="#00B95C"/><stop offset="45%" stop-color="#FBBC04"/><stop offset="80%" stop-color="#FC413D"/><stop offset="100%" stop-color="#3186FF"/></linearGradient></defs><path fill="url(#agy-g)" d="M21.751 22.607c1.34 1.005 3.35.335 1.508-1.508C17.73 15.74 18.904 1 12.037 1 5.17 1 6.342 15.74.815 21.1c-2.01 2.009.167 2.511 1.507 1.506 5.192-3.517 4.857-9.714 9.715-9.714 4.857 0 4.522 6.197 9.714 9.715z"/>',
  api:
    '<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 7 4 12l5 5M15 7l5 5-5 5"/></g>',
};

/** Agent family key (`claude`, `codex`, ...) or `other`. */
export function agentFamily(id) {
  const key = String(id || '');
  for (const family of FAMILIES) if (family.re.test(key)) return family.key;
  return 'other';
}

/** Inline SVG brand logo for chat bar, drawer rows, composer chip, and picker headers. */
export function agentGlyph(id, size = 18) {
  const family = agentFamily(id);
  const wrap = document.createElement('span');
  wrap.className = 'ag-glyph ag-glyph-' + family;
  wrap.setAttribute('aria-hidden', 'true');
  const glyph = GLYPHS[family];
  if (glyph) {
    wrap.innerHTML = '<svg viewBox="0 0 24 24" width="' + size + '" height="' + size + '">' + glyph + '</svg>';
  } else {
    wrap.innerHTML =
      '<svg viewBox="0 0 24 24" width="' + size + '" height="' + size + '"><circle cx="12" cy="12" r="5" fill="currentColor"/></svg>';
  }
  return wrap;
}

/**
 * Agent tile: 40x40 (or 28x28 when `opts.small`) rounded square on `--bg-tile` with hairline border
 * and centered brand glyph.
 */
export function agentAvatar(id, name, opts = {}) {
  const family = agentFamily(id);
  const box = document.createElement('span');
  box.className = 'av av-' + family + (opts.small ? ' av-sm' : '');
  box.setAttribute('aria-hidden', 'true');
  const glyph = GLYPHS[family];
  const sz = opts.small ? 16 : 23;
  if (glyph) {
    box.innerHTML = '<svg viewBox="0 0 24 24" width="' + sz + '" height="' + sz + '">' + glyph + '</svg>';
  } else {
    box.textContent = String(name || id || '?').trim().charAt(0).toUpperCase() || '?';
  }
  return box;
}
