'use strict';

const $ = id => document.getElementById(id);
const post = action => window.ipc.postMessage(action);
const paths = {
  close: 'M6 6l12 12M18 6 6 18', minus: 'M5 12h14', plus: 'M12 5v14M5 12h14',
  max: 'M5 5h14v14H5z', restore: 'M8 5h11v11M5 8h11v11H5z',
  full: 'M4 9V4h5m6 0h5v5M4 15v5h5m6 0h5v-5',
  exit: 'M4 9h5V4m6 0v5h5M4 15h5v5m6 0v-5h5',
  sidebar: 'M3 5h18v14H3zM9 5v14', layout: 'M3 5h18v14H3zM3 10h18',
  back: 'm14 6-6 6 6 6', forward: 'm10 6 6 6-6 6', reload: 'M20 4v5h-5m5 0a8 8 0 1 0 .7 5',
  split: 'M3 5h18v14H3zM12 5v14',
  extension: 'M10 4a2 2 0 1 1 4 0h6v6a2 2 0 1 0 0 4v6h-6a2 2 0 1 1-4 0H4v-6a2 2 0 1 0 0-4V4h6z',
  download: 'M12 4v11m-5-5 5 5 5-5M4 20h16', update: 'M12 19V5m-5 5 5-5 5 5',
  pin: 'M6 4h12v16l-6-4-6 4z',
  task: 'M3 12h4l3-7 4 14 3-7h4',
  mute: 'M11 5 6 9H3v6h3l5 4zM16 9l5 6m0-6-5 6',
  sound: 'M11 5 6 9H3v6h3l5 4zM15 8a5 5 0 0 1 0 8'
};
function icon(name) {
  return `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${paths[name]}"/></svg>`;
}
function pressed(el, on) { el.setAttribute('aria-pressed', String(on)); }
function button(text, action, glyph) {
  const b = document.createElement('button');
  b.type = 'button';
  if (glyph) {
    b.className = 'icon';
    b.innerHTML = icon(glyph);
    b.title = text;
    b.setAttribute('aria-label', text);
  } else {
    b.textContent = text;
  }
  b.dataset.action = action;
  return b;
}
for (const b of document.querySelectorAll('[data-icon]')) b.insertAdjacentHTML('afterbegin', icon(b.dataset.icon));
document.addEventListener('click', event => {
  const target = event.target.closest('[data-action]');
  if (!target) return;
  const action = target.dataset.action;
  post(event.shiftKey && action.startsWith('tab:') ? 'peek:' + action.slice(4) : action);
});

// Sidebar and horizontal strip use the same tab controls, icons and labels.
function avatar(tab, icons) {
  const el = document.createElement('span');
  el.className = 'avatar';
  const text = tab.title || tab.url || '?';
  const letter = String.fromCodePoint(text.codePointAt(0)).toUpperCase();
  el.textContent = letter;
  el.setAttribute('aria-hidden', 'true');
  if (icons && tab.icon) {
    const img = document.createElement('img');
    img.alt = '';
    img.onerror = () => { el.textContent = letter; };
    img.src = tab.icon;
    el.replaceChildren(img);
  }
  return el;
}
function tabButton(tab, icons, tile = false) {
  const text = tab.title || tab.url;
  const pick = button('', 'tab:' + tab.id);
  pick.className = tile ? 'tile' : 'pick';
  pick.title = text;
  pick.setAttribute('aria-label', text);
  pressed(pick, tab.on);
  pick.append(avatar(tab, icons));
  if (tile) {
    pick.classList.toggle('on', tab.on);
    return pick;
  }
  const label = document.createElement('span');
  label.className = 'label';
  label.textContent = text;
  pick.append(label);
  const row = document.createElement('div');
  row.className = tab.on ? 'tab on' : 'tab';
  const mute = button(tab.muted ? 'Unmute tab' : 'Mute tab', 'mute:' + tab.id, tab.muted ? 'mute' : 'sound');
  pressed(mute, tab.muted);
  row.append(pick, mute, button('Close tab', 'close:' + tab.id, 'close'));
  return row;
}
function renderList(el, list, key, item) {
  const signature = JSON.stringify([key, list]);
  if (signature === el.dataset.signature) return;
  el.dataset.signature = signature;
  const focus = el.contains(document.activeElement) ? document.activeElement.dataset.action : null;
  const fragment = document.createDocumentFragment();
  for (const value of list) fragment.append(item(value));
  el.replaceChildren(fragment);
  if (focus) [...el.querySelectorAll('button')].find(b => b.dataset.action === focus)?.focus({preventScroll:true});
}

function resizeHandle(id, vertical, measure, send, done) {
  const el = $(id);
  if (!el) return;
  let drag;
  const point = e => {
    const screen = vertical ? e.screenX : e.screenY;
    return screen || (vertical ? e.clientX : e.clientY);
  };
  el.addEventListener('pointerdown', e => {
    if (e.button !== 0) return;
    el.setPointerCapture(e.pointerId);
    drag = {id:e.pointerId, start:point(e), size:measure(), last:0};
    e.preventDefault();
  });
  el.addEventListener('pointermove', e => {
    if (drag?.id !== e.pointerId) return;
    const size = Math.round(drag.size + point(e) - drag.start);
    if (size === drag.last) return;
    drag.last = size;
    send(size);
  });
  el.addEventListener('lostpointercapture', () => {
    drag = null;
    if (done) done();
  });
  el.addEventListener('keydown', e => {
    const before = vertical ? 'ArrowLeft' : 'ArrowUp';
    const after = vertical ? 'ArrowRight' : 'ArrowDown';
    if (e.key !== before && e.key !== after) return;
    e.preventDefault();
    send(measure() + (e.key === before ? -8 : 8));
    if (done) done();
  });
}

const addr = $('addr');
let address = '', dirty = false, suggestions = [], selected = 0, request = 0;
function setAddressForce(url) {
  address = addr.value = url;
  dirty = false;
  hideSuggestions();
}
function focusAddress() { addr.focus(); addr.select(); }
function hideSuggestions() {
  request++;
  suggestions = [];
  if (!$('suggest').hidden) {
    $('suggest').hidden = true;
    $('suggest').dataset.rows = '0';
    post('suggest:0');
  }
}
function submitAddress(value) {
  address = addr.value = value;
  dirty = false;
  hideSuggestions();
  post('nav:' + value);
}
function renderSuggest(token, list) {
  if (token !== request || !dirty || document.activeElement !== addr) return;
  suggestions = list;
  selected = 0;
  paintSuggestions();
}
function paintSuggestions() {
  const box = $('suggest');
  box.replaceChildren(...suggestions.map(([label, value, kind], i) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.classList.toggle('on', i === selected);
    for (const text of [label, kind]) {
      const span = document.createElement('span');
      span.textContent = text;
      b.append(span);
    }
    b.onpointerdown = e => e.preventDefault();
    b.onclick = () => submitAddress(value);
    return b;
  }));
  box.hidden = suggestions.length === 0;
  if (box.dataset.rows !== String(suggestions.length)) {
    box.dataset.rows = suggestions.length;
    post('suggest:' + suggestions.length);
  }
  const row = box.children[selected];
  if (row && (row.offsetTop < box.scrollTop || row.offsetTop + row.offsetHeight > box.scrollTop + box.clientHeight)) {
    row.scrollIntoView({block:'nearest'});
  }
}
function updateToolbar(theme, controls, strip, height, icons, downloads, extensions, engine, url, full, max, tabs, update) {
  document.documentElement.classList.toggle('dark', theme === 'dark');
  $('bar').classList.toggle('left', controls !== 'windows');
  const windowGroup = $('window');
  const close = windowGroup.querySelector('.close'), min = windowGroup.querySelector('.min');
  const captions = controls === 'windows' ? [$('full'), min, $('max'), close] : [close, min, $('full'), $('max')];
  if (captions.some((b, i) => windowGroup.children[i] !== b)) windowGroup.append(...captions);
  for (const [id, state, on, off, onIcon, offIcon] of [
    ['full', full, 'Exit full screen', 'Enter full screen', 'exit', 'full'],
    ['max', max, 'Restore window', 'Maximize window', 'restore', 'max']
  ]) {
    const b = $(id);
    const name = state ? on : off;
    if (b.getAttribute('aria-label') !== name) {
      b.setAttribute('aria-label', name);
      b.title = name + (id === 'full' ? ' (F11)' : '');
      b.innerHTML = icon(state ? onIcon : offIcon);
    }
  }
  $('max').disabled = full;
  $('tabbar').hidden = !strip;
  $('tabbar').style.height = height + 'px';
  const updatePill = $('update');
  updatePill.hidden = !update;
  if (update) {
    const label = 'Update ' + update;
    updatePill.title = label;
    updatePill.setAttribute('aria-label', label);
    updatePill.querySelector('span').textContent = label;
  }
  pressed($('layout'), strip);
  if (strip) renderList($('tabstrip'), tabs, icons, t => tabButton(t, icons));
  for (const [id, count] of [['downloads', downloads], ['extensions', extensions]]) {
    const badge = $(id).querySelector('.badge');
    badge.textContent = count;
    badge.hidden = !count;
  }
  const name = {duckduckgo:'DuckDuckGo', google:'Google', bing:'Bing'}[engine] || 'DuckDuckGo';
  $('engine').textContent = name[0];
  $('engine').title = 'Search engine: ' + name;
  address = url;
  if (!dirty) addr.value = url;
}
if (addr) {
  $('location').addEventListener('submit', e => {
    e.preventDefault();
    if (!e.isComposing) submitAddress(suggestions[selected]?.[1] ?? addr.value);
  });
  addr.addEventListener('input', () => {
    dirty = true;
    suggestions = [];
    const q = addr.value.trim();
    if (q && q.length <= 512 && !q.includes('://')) post('suggestq:' + (++request) + ':' + q);
    else hideSuggestions();
  });
  addr.addEventListener('blur', hideSuggestions);
  addr.addEventListener('keydown', e => {
    if (e.isComposing) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      if (suggestions.length) hideSuggestions();
      else setAddressForce(address);
    } else if (suggestions.length && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault();
      selected = (selected + suggestions.length + (e.key === 'ArrowDown' ? 1 : -1)) % suggestions.length;
      paintSuggestions();
    }
  });
  $('bar').addEventListener('mousedown', e => {
    if (e.button === 0 && e.target.closest('header') && !e.target.closest('button, form')) {
      e.preventDefault();
      post(e.detail === 2 ? 'winmax' : 'drag_window');
    }
  });
  resizeHandle('tabgrip', false, () => $('tabbar').offsetHeight,
    size => post('tabbarresize:' + size), () => post('tabbarresizedone'));
  post('chrome_ready');
}

function entry(title, text, action) {
  const row = action ? button('', action) : document.createElement('div');
  row.className = 'entry';
  const heading = document.createElement('strong');
  heading.textContent = title;
  const p = document.createElement('p');
  p.textContent = text;
  row.append(heading, p);
  return row;
}
function updateSidebar(theme, iconsOnly, icons, spaces, tabs, panel, data, extStatus) {
  const root = document.documentElement;
  root.classList.toggle('dark', theme === 'dark');
  root.classList.toggle('icons', iconsOnly);
  $('browsing').hidden = !!panel;
  $('panel').hidden = !panel;
  for (const [id, text] of [['downloads', 'Downloads'], ['extensions', 'Extensions'], ['tasks', 'Task manager']]) {
    $(id).hidden = panel !== id;
    if (panel === id) $('paneltitle').textContent = text;
  }
  renderList($('rail'), spaces, null, space => {
    const b = button('', 'space:' + space.id);
    b.title = space.name;
    b.setAttribute('aria-label', space.name);
    pressed(b, space.on);
    b.style.setProperty('--space', space.color);
    return b;
  });
  if (!panel) {
    const pins = tabs.filter(t => t.pinned);
    $('pins').hidden = !pins.length;
    renderList($('pins'), pins, icons, t => tabButton(t, icons, true));
    renderList($('tabs'), tabs.filter(t => !t.pinned), icons, t => tabButton(t, icons));
  } else if (panel === 'downloads') {
    renderList($('downloadlist'), data.length ? data : [{label:'No downloads yet', status:''}], null, d =>
      entry((d.kind === 'torrent' ? 'Torrent: ' : '') + d.label, d.status, d.detail ? 'dl:' + d.id : null));
  } else if (panel === 'extensions') {
    $('extstatus').textContent = extStatus;
    renderList($('extensionlist'), data.length ? data : [{name:'No extensions installed'}], null, e =>
      entry(e.name, e.ver ? `Version ${e.ver} · ${e.scripts} content scripts${e.bg ? ' · background declared' : ''}` : ''));
  } else {
    renderList($('tasklist'), data, null, t => {
      const row = entry(t.title || t.url, t.state + (t.live ? '' : ' (no renderer)') + (t.est ? ` · ${t.est} MiB` : ''));
      if (t.state === 'Background' && t.live) {
        const b = button('Discard', 'discard:' + t.id);
        b.className = 'pill';
        row.append(b);
      }
      return row;
    });
  }
}
if ($('sidebar')) {
  for (const [form, field, prefix] of [['magnetform','magnet','magnet:'], ['extensionform','extid','extinstall:']]) {
    $(form).addEventListener('submit', e => {
      e.preventDefault();
      const input = $(field);
      const value = input.value.trim();
      if (value) post(prefix + value);
      if (field === 'magnet') input.value = '';
    });
  }
  resizeHandle('resizer', true, () => $('sidebar').offsetWidth, size => post('resize:' + size));
  post('chrome_ready:sidebar');
}
