// Agent reasoning ("thinking") in the phone chat. Shown as a foldable block, open while the agent is
// still thinking and folded once it moves on; Settings → Appearance → "Show thinking" hides the text
// and keeps only a live "Thinking…" line so the phone still shows that the agent is working.

const KEY = 'harness.showThinking';
const opened = new Map();

export function showThinking() {
  try {
    return localStorage.getItem(KEY) !== 'off';
  } catch (_) {
    return true;
  }
}

function setShowThinking(on) {
  try {
    localStorage.setItem(KEY, on ? 'on' : 'off');
  } catch (_) {}
  document.dispatchEvent(new CustomEvent('harness:thinking'));
}

function preview(text) {
  const line = String(text || '').replace(/[*_`#>]/g, '').replace(/\s+/g, ' ').trim();
  return line.length > 72 ? line.slice(0, 72) + '…' : line;
}

/** One reasoning block; `key` keeps a block the user opened or folded that way across re-renders. */
export function thoughtNode(el, key, text, live) {
  if (!showThinking()) {
    const row = el('div', 'thought-live');
    row.append(el('span', 'thought-dot'), el('span', null, 'Thinking…'));
    return row;
  }
  const box = el('details', 'thought' + (live ? ' is-live' : ''));
  box.open = opened.has(key) ? opened.get(key) : live;
  const head = el('summary', 'thought-head');
  if (live) head.appendChild(el('span', 'thought-dot'));
  head.appendChild(el('span', 'thought-label', live ? 'Thinking…' : 'Thought'));
  head.appendChild(el('span', 'thought-peek', preview(text)));
  box.appendChild(head);
  box.appendChild(el('div', 'thought-body', String(text || '').trim()));
  box.addEventListener('toggle', () => opened.set(key, box.open));
  return box;
}

/** The "Chat" section of Settings → Appearance. */
export function thinkingSection(api) {
  const sec = api.el('section', 'set-section');
  sec.appendChild(api.el('p', 'set-caps', 'Chat'));
  const card = api.el('div', 'set-card');
  const line = api.el('button', 'set-line kind-toggle has-toggle is-editable');
  line.type = 'button';
  line.setAttribute('role', 'switch');
  const textBox = api.el('div', 'set-line-text');
  textBox.appendChild(api.el('p', 'set-line-title', 'Show thinking'));
  textBox.appendChild(
    api.el('p', 'set-line-detail', 'Show the agent\'s reasoning in the chat. Off: only a "Thinking…" line while it thinks.'),
  );
  const sw = api.el('span', 'set-switch');
  sw.setAttribute('aria-hidden', 'true');
  sw.appendChild(api.el('span', 'set-knob'));
  line.append(textBox, sw);
  const paint = () => {
    const on = showThinking();
    sw.classList.toggle('on', on);
    line.setAttribute('aria-checked', on ? 'true' : 'false');
  };
  line.addEventListener('click', () => {
    setShowThinking(!showThinking());
    paint();
  });
  paint();
  card.appendChild(line);
  sec.appendChild(card);
  return sec;
}
