(function () {
  var KEY = 'harness.theme';
  var THEMES = [
    {
      id: 'harness',
      name: 'Harness',
      dark: ['#101114', '#16171b', '#1d1e23', '#f3f3f0', '#abadb5', 'rgba(255,255,255,0.08)', '#f3f3f0', '#101114', '#f3f3f0'],
      light: ['#ffffff', '#fafaf9', '#ffffff', '#15161a', '#50525a', 'rgba(0,0,0,0.08)', '#15161a', '#ffffff', '#15161a'],
    },
    {
      id: 'lime',
      name: 'Lime',
      dark: ['#101114', '#16171b', '#1d1e23', '#f3f3f0', '#abadb5', 'rgba(255,255,255,0.08)', '#c8f135', '#0b0d0f', '#c8f135'],
      light: ['#ffffff', '#fafaf9', '#ffffff', '#15161a', '#50525a', 'rgba(0,0,0,0.08)', '#c8f135', '#15161a', '#4c6600'],
    },
    {
      id: 'graphite',
      name: 'Graphite',
      dark: ['#0c0d10', '#16171b', '#1d1e23', '#f3f3f0', '#abadb5', 'rgba(255,255,255,0.08)', '#5b7cff', '#ffffff', '#93a9ff'],
      light: ['#f5f5f3', '#ffffff', '#ffffff', '#15161a', '#50525a', 'rgba(0,0,0,0.08)', '#1f4bff', '#ffffff', '#1f4bff'],
    },
    {
      id: 'iris',
      name: 'Iris',
      dark: ['#15111e', '#231d32', '#302843', '#f4f1fa', '#9e96b2', 'rgba(255,255,255,0.08)', '#ee7cc8', '#26091e', '#ee7cc8'],
      light: ['#f8f5fb', '#ffffff', '#eee8f6', '#1a1524', '#675e7a', 'rgba(30,20,50,0.08)', '#bf3292', '#ffffff', '#bf3292'],
    },
    {
      id: 'ocean',
      name: 'Ocean',
      dark: ['#091016', '#131f29', '#1c2c3a', '#eef5fa', '#879cad', 'rgba(255,255,255,0.08)', '#47b2f5', '#041c2c', '#47b2f5'],
      light: ['#f2f6fa', '#ffffff', '#e6eef5', '#0e1b24', '#586c7c', 'rgba(15,40,60,0.08)', '#0275bd', '#ffffff', '#0275bd'],
    },
    {
      id: 'ember',
      name: 'Ember',
      dark: ['#120e0b', '#1e1814', '#2a221c', '#f7f0eb', '#a6968c', 'rgba(255,255,255,0.08)', '#f4863d', '#261002', '#f4863d'],
      light: ['#faf5f1', '#ffffff', '#f1e9e2', '#20160f', '#706056', 'rgba(60,35,20,0.08)', '#c6490b', '#ffffff', '#c6490b'],
    },
    {
      id: 'grove',
      name: 'Grove',
      dark: ['#0b110d', '#151e18', '#1f2b23', '#edf5ef', '#8ea394', 'rgba(255,255,255,0.08)', '#54ce84', '#06220f', '#54ce84'],
      light: ['#f3f7f4', '#ffffff', '#e7f0e9', '#111e16', '#586a5e', 'rgba(20,50,30,0.08)', '#15803d', '#ffffff', '#15803d'],
    },
  ];
  var NAMES = ['--bg', '--bg2', '--bg3', '--fg', '--fg2', '--line', '--acc', '--acc-fg', '--acc-text'];
  var media = window.matchMedia ? window.matchMedia('(prefers-color-scheme: light)') : null;

  function read() {
    var pref = { theme: 'harness', scheme: 'dark', chosen: false };
    try {
      var saved = JSON.parse(localStorage.getItem(KEY) || '{}');
      if (saved && typeof saved.theme === 'string') {
        if (saved.theme === 'lime' && !saved.chosen) {
          pref.theme = 'harness';
        } else {
          pref.theme = saved.theme;
          pref.chosen = Boolean(saved.chosen || saved.theme !== 'harness');
        }
      }
      if (saved && /^(system|light|dark)$/.test(saved.scheme)) pref.scheme = saved.scheme;
    } catch (e) {
      /* ignore */
    }
    return pref;
  }

  function find(id) {
    for (var i = 0; i < THEMES.length; i++) if (THEMES[i].id === id) return THEMES[i];
    return THEMES[0];
  }

  function apply() {
    var pref = read();
    var scheme = pref.scheme === 'system' ? (media && media.matches ? 'light' : 'dark') : pref.scheme;
    var theme = find(pref.theme);
    var values = theme[scheme];
    var root = document.documentElement;
    root.setAttribute('data-theme', theme.id);
    root.setAttribute('data-scheme', scheme);
    for (var i = 0; i < NAMES.length; i++) root.style.setProperty(NAMES[i], values[i]);
    var meta = document.querySelector('meta[name="theme-color"]');
    if (meta) meta.setAttribute('content', values[0]);
  }

  function set(change) {
    var pref = read();
    if (change && change.theme) {
      pref.theme = find(change.theme).id;
      pref.chosen = true;
    }
    if (change && /^(system|light|dark)$/.test(change.scheme)) pref.scheme = change.scheme;
    try {
      localStorage.setItem(KEY, JSON.stringify(pref));
    } catch (e) {
      /* ignore */
    }
    apply();
    return pref;
  }

  if (media && media.addEventListener) media.addEventListener('change', apply);
  apply();
  window.HarnessTheme = { themes: THEMES, get: read, set: set, apply: apply };
})();
