//! Scripts run in the page.

/// Lists the visible interactive elements with a numbered ref (`data-hx-ref`) and the page's text.
pub const SNAPSHOT: &str = r#"(() => {
  const MAX = 300;
  document.querySelectorAll('[data-hx-ref]').forEach(e => e.removeAttribute('data-hx-ref'));
  const clean = s => String(s || '').trim().replace(/\s+/g, ' ');
  const visible = e => {
    const r = e.getBoundingClientRect();
    const s = getComputedStyle(e);
    return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none' && s.opacity !== '0';
  };
  const name = e => clean(e.getAttribute('aria-label') || e.innerText || e.value || e.placeholder
    || e.title || e.alt || e.getAttribute('name') || '').slice(0, 80);
  const sel = 'a[href],button,input,textarea,select,summary,[role=button],[role=link],[role=tab],'
    + '[role=menuitem],[role=checkbox],[role=radio],[role=option],[role=switch],[role=textbox],'
    + '[role=combobox],[contenteditable=""],[contenteditable=true],[onclick],[tabindex]:not([tabindex="-1"])';
  const out = [];
  let n = 0;
  for (const e of document.querySelectorAll(sel)) {
    if (n >= MAX) { out.push('… more elements not listed'); break; }
    if (!visible(e)) continue;
    n += 1;
    e.setAttribute('data-hx-ref', String(n));
    const tag = e.tagName.toLowerCase();
    const type = (e.getAttribute('type') || '').toLowerCase();
    const role = e.getAttribute('role') || (tag === 'a' ? 'link' : tag === 'input' ? 'input:' + (type || 'text') : tag);
    let line = '[' + n + '] ' + role + ' "' + name(e) + '"';
    if ((tag === 'input' || tag === 'textarea') && type !== 'password' && e.value) {
      line += ' value="' + clean(e.value).slice(0, 60) + '"';
    }
    if (tag === 'select' && e.selectedOptions && e.selectedOptions[0]) {
      line += ' selected="' + clean(e.selectedOptions[0].text).slice(0, 40) + '"';
    }
    if (e.checked) line += ' checked';
    if (e.disabled) line += ' disabled';
    const r = e.getBoundingClientRect();
    if (r.bottom < 0 || r.top > innerHeight) line += ' (scroll to see)';
    out.push(line);
  }
  const text = document.body ? document.body.innerText.replace(/\n{3,}/g, '\n\n') : '';
  return JSON.stringify({ title: document.title, url: location.href, elements: out, text: text.slice(0, 200000),
    textLength: text.length, scrollY: Math.round(scrollY), height: document.documentElement.scrollHeight,
    viewport: innerHeight });
})()"#;

/// Scrolls element `REF` into view and returns its centre (viewport CSS px) as JSON, or `null`.
pub const LOCATE: &str = r#"(() => {
  const e = document.querySelector('[data-hx-ref="REF"]');
  if (!e) return null;
  e.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
  const r = e.getBoundingClientRect();
  return JSON.stringify({ x: r.left + r.width / 2, y: r.top + r.height / 2 });
})()"#;

/// Focuses element `REF` and selects its content, so typed text replaces it.
pub const FOCUS_SELECT: &str = r#"(() => {
  const e = document.querySelector('[data-hx-ref="REF"]');
  if (!e) return false;
  e.focus();
  if (typeof e.select === 'function') { e.select(); }
  else if (e.isContentEditable) { document.execCommand('selectAll', false, null); }
  return true;
})()"#;

/// Picks option `VALUE` (value or visible text) of select `REF`.
pub const SELECT_OPTION: &str = r#"(() => {
  const e = document.querySelector('[data-hx-ref="REF"]');
  if (!e || e.tagName.toLowerCase() !== 'select') return 'not a select element';
  const want = VALUE;
  const o = [...e.options].find(o => o.value === want || o.text.trim() === want);
  if (!o) return 'no option ' + want;
  e.value = o.value;
  e.dispatchEvent(new Event('input', { bubbles: true }));
  e.dispatchEvent(new Event('change', { bubbles: true }));
  return '';
})()"#;

/// The script with `REF` (a number) in place.
#[must_use]
pub fn with_ref(script: &str, reference: u32) -> String {
    script.replace("REF", &reference.to_string())
}
