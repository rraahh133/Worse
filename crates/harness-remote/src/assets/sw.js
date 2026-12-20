/*
 * Harness phone shell service worker (served at /sw.js, scope /).
 * Caches the app shell only, network-first so desktop updates show up immediately.
 * /api/* and any non-GET request always go straight to the network and are never cached.
 */
const VERSION = 'harness-shell-v46';
const SHELL = [
  '/',
  '/assets/app.js',
  '/assets/style.css',
  '/assets/pair.css',
  '/assets/sessions.css',
  '/assets/chat.css',
  '/assets/settings.css',
  '/assets/settings_edit.css',
  '/assets/settings_edit.js',
  '/assets/usage.css',
  '/assets/usage.js',
  '/assets/usage_charts.js',
  '/assets/pulls.css',
  '/assets/pulls.js',
  '/assets/glass.css',
  '/assets/refresh.css',
  '/assets/newchat.css',
  '/assets/avatar.js',
  '/assets/widgets.js',
  '/assets/liquid.css',
  '/assets/liquid_chrome.css',
  '/assets/motion.css',
  '/assets/motion.js',
  '/assets/newchat.js',
  '/assets/newchat_sheet.js',
  '/assets/picker.js',
  '/assets/picker.css',
  '/assets/theme.css',
  '/assets/theme.js',
  '/assets/appearance.js',
  '/assets/sessions.js',
  '/assets/settings.js',
  '/assets/relay.js',
  '/assets/media.js',
  '/assets/media_files.js',
  '/assets/thinking.js',
  '/assets/docview.js',
  '/assets/docview.css',
  '/assets/wallpaper.js',
  '/assets/wallpaper.css',
  '/assets/media.css',
  '/assets/subagents.js',
  '/assets/subagents.css',
  '/assets/orchestra.js',
  '/assets/orchestra_sheet.js',
  '/assets/orchestra_diagram.js',
  '/assets/orchestra_routing.js',
  '/assets/orchestra.css',
  '/assets/orchestra_sub.css',
  '/assets/manifest.webmanifest',
  '/assets/icon.svg',
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(VERSION)
      .then((cache) => cache.addAll(SHELL))
      .catch(() => undefined)
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((key) => key !== VERSION).map((key) => caches.delete(key))))
      .then(() => self.clients.claim()),
  );
});

function isShell(url, request) {
  if (request.mode === 'navigate') return url.pathname === '/' || url.pathname === '/p';
  return SHELL.includes(url.pathname);
}

self.addEventListener('fetch', (event) => {
  const request = event.request;
  if (request.method !== 'GET') return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;
  if (url.pathname.startsWith('/api/')) return;
  if (!isShell(url, request)) return;
  const key = request.mode === 'navigate' ? '/' : url.pathname;
  event.respondWith(
    fetch(request)
      .then((response) => {
        if (response && response.ok && response.type === 'basic') {
          const copy = response.clone();
          caches.open(VERSION).then((cache) => cache.put(key, copy)).catch(() => undefined);
        }
        return response;
      })
      .catch(() => caches.match(key).then((hit) => hit || offline())),
  );
});

function offline() {
  return new Response('Harness is offline. Reconnect and reload.', {
    status: 503,
    headers: { 'content-type': 'text/plain; charset=utf-8' },
  });
}
