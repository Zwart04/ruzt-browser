'use strict';

const $ = id => document.getElementById(id);
const post = action => window.ipc.postMessage(action);
const paths = {
  translate: 'M2 5h12M8 2v3m4 0c-1 5-4 9-9 12M5 9c1 2 3 4 6 6m1 6 5-12 5 12m-8-4h6',
  info: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 11v5m0-9v.5',
  lock: 'M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3m-4 4v3',
  search: 'M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0m-2 5 6 6',
  history: 'M3 11a9 9 0 1 1 2 7M3 5v6h6m3-4v5l4 2',
  bookmark: 'M5 4h14v17l-7-5-7 5z',
  exit: 'M10 4H4v16h6m-1-8h12m-5-5 5 5-5 5',
  camera: 'M3 7h4l2-3h6l2 3h4v13H3zM16 13a4 4 0 1 1-8 0 4 4 0 0 1 8 0',
  print: 'M6 8V3h12v5M6 17H3V8h18v9h-3M6 14h12v7H6zM17 11h1',
  close: 'M6 6l12 12M18 6 6 18', minus: 'M5 12h14', plus: 'M12 5v14M5 12h14',
  max: 'M5 5h14v14H5z', restore: 'M8 5h11v11M5 8h11v11H5z',
  full: 'M4 9V4h5m6 0h5v5M4 15v5h5m6 0h5v-5',
  menu: 'M4 6h16M4 12h16M4 18h16', settings: 'M3 7h4m4 0h10M3 17h10m4 0h4M7 7a2 2 0 1 0 4 0 2 2 0 1 0-4 0m6 10a2 2 0 1 0 4 0 2 2 0 1 0-4 0',
  sidebar: 'M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM9 4v16', layout: 'M3 5h18v14H3zM3 10h18',
  shield: 'M12 2.5 20 6v5c0 5-3 8.5-8 10.5C7 19.5 4 16 4 11V6zM8.7 11.7l2.2 2.2 4.6-4.6',
  home: 'M3 11l9-8 9 8m-16-2v11h5v-6h4v6h5V9',
  folder: 'M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
  back: 'm14 6-6 6 6 6', forward: 'm10 6 6 6-6 6', reload: 'M20 4v5h-5m5 0a8 8 0 1 0 .7 5',
  split: 'M3 5h18v14H3zM12 5v14',
  extension: 'M10 4a2 2 0 1 1 4 0h6v6a2 2 0 1 0 0 4v6h-6a2 2 0 1 1-4 0H4v-6a2 2 0 1 0 0-4V4h6z',
  download: 'M12 3v12m-5-5 5 5 5-5M4 15v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3', update: 'M12 19V5m-5 5 5-5 5 5',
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

document.addEventListener('auxclick', event => {
  if (event.button !== 1) return;
  const tab = event.target.closest('[data-action^="tab:"]');
  if (!tab) return;
  event.preventDefault();
  post('close:' + tab.dataset.action.slice(4));
});

// Sidebar and horizontal strip use the same tab controls, icons and labels.
function avatar(tab, icons) {
  const el = document.createElement('span');
  el.className = 'avatar';
  const text = tab.title || '?';
  const letter = String.fromCodePoint(text.codePointAt(0)).toUpperCase();
  if (tab.glyph) {
    el.innerHTML = icon(tab.glyph);
    return el;
  }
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
  const text = tab.title;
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
  const actions = document.createElement('div');
  actions.className = 'tab-actions';
  if (tab.audioControl) {
    const mute = button(tab.muted ? 'Unmute tab' : 'Mute tab', 'mute:' + tab.id, tab.muted ? 'mute' : 'sound');
    pressed(mute, tab.muted);
    actions.append(mute);
  }
  actions.append(button('Close tab: ' + text, 'close:' + tab.id, 'close'));
  row.append(pick, actions);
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

// Updating a title or switching tabs must not recreate every favicon and button.
function renderTabs(el, tabs, icons, tile = false) {
  const focused = el.contains(document.activeElement) ? document.activeElement.dataset.action : null;
  for (let i = 0; i < tabs.length; i++) {
    const tab = tabs[i], row = el.children[i], old = row?.tabData;
    if (old && old.id === tab.id && old.title === tab.title && old.icon === tab.icon &&
        old.glyph === tab.glyph && old.muted === tab.muted && old.audioControl === tab.audioControl) {
      if (old.on !== tab.on) {
        row.classList.toggle('on', tab.on);
        pressed(tile ? row : row.firstElementChild, tab.on);
        old.on = tab.on;
      }
      continue;
    }
    const next = tabButton(tab, icons, tile);
    next.tabData = tab;
    if (row) row.replaceWith(next);
    else el.append(next);
  }
  while (el.childElementCount > tabs.length) el.lastElementChild.remove();
  if (focused && !el.contains(document.activeElement)) {
    el.querySelector(`[data-action="${focused}"]`)?.focus({preventScroll:true});
  }
}

function revealActive(el, tabs) {
  const id = String(tabs.find(t => t.on)?.id ?? '');
  if (el.dataset.active !== id) {
    el.dataset.active = id;
    el.querySelector('.on .pick, .tile.on')?.scrollIntoView({block:'nearest', inline:'nearest'});
  }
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
let address = '', dirty = false, suggestions = [], selected = -1, request = 0;
// Never send unsubmitted drafts to session storage, other tabs or the network.
const drafts = new Map();
let addressTab, openingTab = false;
function forgetAddress(id) {
  drafts.delete(id);
  if (addressTab === id) addressTab = undefined;
}
function activateAddress(id, url) {
  if (addressTab !== undefined && addressTab !== id && dirty) drafts.set(addressTab, addr.value);
  addressTab = id;
  if (openingTab) {
    openingTab = false;
    if (dirty && !url) return;
  }
  setAddressForce(url);
  if (drafts.has(id)) {
    addr.value = drafts.get(id);
    drafts.delete(id);
    dirty = true;
  }
}
function setAddressForce(url) {
  address = addr.value = url;
  dirty = false;
  addr.removeAttribute('aria-invalid');
  hideSuggestions();
}
function focusAddress() {
  addr.focus();
  // Native focus and script evaluation arrive independently. An automatic
  // focus request must never select a prefix the user has already typed.
  if (!dirty) addr.select();
}
function hideSuggestions() {
  request++;
  suggestions = [];
  addr.removeAttribute('aria-activedescendant');
  addr.setAttribute('aria-expanded', 'false');
  if (!$('suggest').hidden) {
    $('suggest').hidden = true;
    $('suggest').dataset.rows = '0';
    post('suggest:0');
  }
}
function submitAddress(value) {
  addr.value = address;
  dirty = false;
  addr.removeAttribute('aria-invalid');
  hideSuggestions();
  post('nav:' + value);
}
function alignSuggestions() {
  const box = $('suggest');
  if (box.hidden) return;
  const bounds = $('location').getBoundingClientRect();
  box.style.marginLeft = bounds.left + 'px';
  box.style.width = bounds.width + 'px';
}
function showInvalidAddress(input) {
  addr.value = input;
  addr.focus();
  dirty = true;
  addr.setAttribute('aria-invalid', 'true');
  const box = $('suggest');
  box.inert = false;
  const note = document.createElement('p');
  note.setAttribute('role', 'alert');
  note.textContent = 'Enter a valid web or file address.';
  box.replaceChildren(note);
  box.hidden = false;
  box.dataset.rows = '1';
  alignSuggestions();
  post('suggest:1');
}
function renderSuggest(token, list) {
  if (token !== request || !dirty || document.activeElement !== addr) return;
  suggestions = list;
  selected = -1;
  const box = $('suggest');
  box.inert = false;
  addr.removeAttribute('aria-activedescendant');
  addr.setAttribute('aria-expanded', String(list.length > 0));
  box.replaceChildren(...suggestions.map(([label, value, kind], index) => {
    const b = document.createElement('button');
    b.id = 'suggest-' + index;
    b.setAttribute('role', 'option');
    b.tabIndex = -1;
    b.type = 'button';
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
  alignSuggestions();
  if (box.dataset.rows !== String(suggestions.length)) {
    box.dataset.rows = suggestions.length;
    post('suggest:' + suggestions.length);
  }
}
let panelButton, seenDownloads = 0;
let announcedRelease, releaseTimer;
function showRelease(tag) {
  const notice = $('release-notice');
  if (!tag) { notice.hidden = true; return; }
  if (tag === announcedRelease || dirty) return;
  announcedRelease = tag;
  clearTimeout(releaseTimer);
  $('release-label').textContent = 'Update';
  const version = document.createElement('span');
  version.textContent = ` ${tag}`;
  $('release-label').append(version);
  $('release-link').setAttribute('aria-label', `View release ${tag}`);
  $('release-link').title = `Update available: ${tag} · View release`;
  notice.hidden = false;
  const dismiss = () => {
    notice.hidden = true;
    clearTimeout(releaseTimer);
    addr.removeEventListener('input', dismiss);
    addr.removeEventListener('pointerdown', dismiss);
  };
  $('release-dismiss').onclick = $('release-link').onclick = dismiss;
  addr.addEventListener('input', dismiss, {once:true});
  addr.addEventListener('pointerdown', dismiss, {once:true});
  notice.onkeydown = event => { if (event.key === 'Escape') dismiss(); };
  releaseTimer = setTimeout(() => {
    if (!notice.matches(':focus-within')) dismiss();
    else notice.onfocusout = event => { if (!notice.contains(event.relatedTarget)) dismiss(); };
  }, 10000);
}
function focusPanelButton() { panelButton?.focus(); }
function resolveIcons(tabs) {
  for (const tab of tabs) {
    if (typeof tab.icon === 'number') tab.icon = tabs[tab.icon].icon;
  }
}
function setLoading(loading) {
  const control = document.querySelector('[data-icon="reload"]');
  control.dataset.action = loading ? 'stop' : 'reload';
  control.title = loading ? 'Stop loading (Esc)' : 'Reload (Ctrl+R)';
  control.setAttribute('aria-label', loading ? 'Stop loading' : 'Reload');
  control.innerHTML = icon(loading ? 'close' : 'reload');
}
function updateToolbar(theme, controls, strip, height, icons, url, full, max, back, forward, panel, tabs, update, downloads, extensions, isPrivate) {
  $('private-label').hidden = !isPrivate;
  $('translate-button').hidden = !/^https?:\/\//i.test(url);
  document.documentElement.classList.toggle('dark', theme === 'dark');
  $('bar').classList.toggle('left', controls !== 'windows');
  const windowGroup = $('window');
  const close = windowGroup.querySelector('.close'), min = windowGroup.querySelector('.min'), maximize = $('max');
  const captions = controls === 'windows' ? [min, maximize, close] : [close, min, maximize];
  if (captions.some((b, i) => windowGroup.children[i] !== b)) windowGroup.append(...captions);
  const name = max ? 'Restore window' : 'Maximize window';
  if (maximize.getAttribute('aria-label') !== name) {
    maximize.setAttribute('aria-label', name);
    maximize.title = name;
    maximize.innerHTML = icon(max ? 'restore' : 'max');
  }
  maximize.disabled = full;
  $('back').disabled = !back;
  $('forward').disabled = !forward;
  if (panel) panelButton = panel === 'translate' && !$('translate-button').getClientRects().length ? $('menu-button') : $(panel + '-button') || $('menu-button');
  for (const b of $('bar').querySelectorAll('button[aria-expanded]')) {
    b.setAttribute('aria-expanded', String(!!panel && b === panelButton));
  }
  if (panel === 'downloads') seenDownloads = downloads;
  $('downloads-button').classList.toggle('unseen', downloads > seenDownloads);
  $('downloads-button').title = `Downloads (${downloads})`;
  $('extensions-button').title = `Extensions (${extensions})`;
  $('tabbar').hidden = !strip;
  $('tabbar').style.height = height + 'px';
  const updatePill = $('update');
  updatePill.hidden = !update;
  showRelease(update);
  if (update) {
    const label = 'Update ' + update;
    updatePill.title = label;
    updatePill.setAttribute('aria-label', label);
    updatePill.querySelector('span').textContent = label;
  }
  // Rust sends an empty list when the horizontal strip is hidden.
  resolveIcons(tabs);
  renderTabs($('tabstrip'), tabs, icons);
  if (strip) revealActive($('tabstrip'), tabs);
  address = url;
  if (!dirty && addr.value !== url) addr.value = url;
  alignSuggestions();
}
if (addr) {
  addEventListener('resize', alignSuggestions);
  addEventListener('keydown', e => {
    if (!e.ctrlKey || e.shiftKey || e.altKey || e.isComposing) return;
    if (e.key.toLowerCase() === 't') {
      // Keep Ctrl+T in WebKit's input queue, after the last edit to this tab
      // and before typing or pasting in the next one.
      e.preventDefault();
      if (e.repeat || openingTab) return;
      activateAddress(undefined, '');
      openingTab = true;
      addr.focus();
      post('newtab');
    } else if (e.key.toLowerCase() === 'l') {
      e.preventDefault();
      hideSuggestions();
      addr.focus();
      addr.select();
      if (!address) post('prepare_site');
    }
  });
  $('location').addEventListener('submit', e => {
    e.preventDefault();
    if (!e.isComposing) submitAddress(suggestions[selected]?.[1] ?? addr.value);
  });
  addr.addEventListener('input', () => {
    if (!dirty && !address && addr.value) post('prepare_site');
    dirty = true;
    addr.removeAttribute('aria-invalid');
    const q = addr.value.trim();
    if (q && q.length <= 512 && !q.includes('://')) {
      suggestions = [];
      $('suggest').inert = true;
      post('suggestq:' + (++request) + ':' + q);
    } else hideSuggestions();
  });
  addr.addEventListener('blur', () => { if (!addr.hasAttribute('aria-invalid')) hideSuggestions(); });
  addr.addEventListener('keydown', e => {
    if (e.isComposing) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      if (suggestions.length) hideSuggestions();
      else setAddressForce(address);
    } else if (suggestions.length && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault();
      const rows = $('suggest').children;
      rows[selected]?.classList.remove('on');
      rows[selected]?.setAttribute('aria-selected', 'false');
      const down = e.key === 'ArrowDown';
      selected = selected < 0 ? (down ? 0 : suggestions.length - 1) :
        (selected + suggestions.length + (down ? 1 : -1)) % suggestions.length;
      rows[selected].classList.add('on');
      rows[selected].setAttribute('aria-selected', 'true');
      addr.setAttribute('aria-activedescendant', rows[selected].id);
      rows[selected].scrollIntoView({block:'nearest'});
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
function updateSidebar(theme, iconsOnly, icons, spaces, tabs) {
  const root = document.documentElement;
  root.classList.toggle('dark', theme === 'dark');
  root.classList.toggle('icons', iconsOnly);
  renderList($('rail'), spaces, null, space => {
    const b = button('', 'space:' + space.id);
    b.title = space.name;
    b.setAttribute('aria-label', space.name);
    pressed(b, space.on);
    b.style.setProperty('--space', space.color);
    return b;
  });
  const current = spaces.find(space => space.on);
  $('space-name').textContent = current?.name ?? 'Tabs';
  $('space-name').title = current?.name ?? '';
  if ($('rail').dataset.active !== String(current?.id)) {
    $('rail').dataset.active = String(current?.id);
    $('rail').querySelector('[aria-pressed="true"]')?.scrollIntoView({block:'nearest',inline:'nearest'});
  }
  $('space-name').style.setProperty('--space', current?.color ?? 'currentColor');
  resolveIcons(tabs);
  const pins = tabs.filter(t => t.pinned);
  $('pins').hidden = !pins.length;
  renderTabs($('pins'), pins, icons, true);
  renderTabs($('tabs'), tabs.filter(t => !t.pinned), icons);
  revealActive($('browsing'), tabs);
}

let activePanel = '';
function updatePanel(theme, panel, data, extStatus, full) {
  document.documentElement.classList.toggle('dark', theme === 'dark');
  if (panel !== activePanel) {
    if (activePanel) {
      document.activeElement?.blur();
      $(activePanel).hidden = true;
    }
    const list = activePanel && $(activePanel).querySelector('[data-signature]');
    if (list) {
      list.replaceChildren();
      delete list.dataset.signature;
    }
    if (activePanel === 'bookmarks' || activePanel === 'history') {
      $(activePanel + '-query').value = '';
      links = [];
    }
    if (activePanel === 'find') $('find-query').value = '';
    if (activePanel === 'translate') $('translate-host').textContent = '';
    if (activePanel === 'settings') {
      prefs = null;
      $('site-reset').replaceChildren();
      $('workspace').replaceChildren();
    }
    activePanel = panel;
    $('panel').hidden = !panel;
    if (!panel) return;
    const titles = {menu:'Browser menu', settings:'Settings', downloads:'Downloads', extensions:'Extensions', tasks:'Task manager', adblock:'Ad blocker', history:'History', bookmarks:'Bookmarks', find:'Find in page'};
    $('paneltitle').textContent = panel === 'translate' ? 'Translate page' : titles[panel];
    $(panel).hidden = false;
    $('panel').scrollTop = 0;
    if (panel === 'settings') {
      $('category-performance').hidden = data[0].memorySaver == null;
      const performance = $('category-select').querySelector('[value="performance"]');
      performance.disabled = performance.hidden = data[0].memorySaver == null;
      openCategory(data[0].section);
    }
    if (panel === 'translate') {
      $('translate-target').value = data[0].language;
      if (!$('translate-target').value) $('translate-target').selectedIndex = 0;
    }
    if (panel === 'history') $('clear-confirm').open = false;
    if (panel === 'find') showMatches(0);
    const targets = {settings:'settings-search', downloads:'magnet', extensions:'extid', translate:'translate-target'};
    const target = $(targets[panel] || panel + '-query') || $('panel-close');
    target.focus({preventScroll:true});
    if (target.type === 'search' && target.value) target.select();
  }
  if (!panel) return;
  if (panel === 'find') return;
  if (panel === 'history' || panel === 'bookmarks') {
    const state = data[0];
    links = state.items;
    if (panel === 'history') {
      $('history-note').textContent = state.enabled ? 'Last 100 pages in this session.' : 'History is off in Privacy and security.';
      $('clear-confirm').hidden = !state.enabled;
      if (!links.length && $('clear-confirm').open) {
        $('history-query').value = '';
        $('history-query').focus();
        $('clear-confirm').open = false;
      }
    } else {
      const saved = links.some(item => item.url === state.current);
      $('save-page').textContent = saved ? 'Page saved' : 'Save this page';
      $('save-page').parentElement.disabled = state.locked || !state.current || saved;
      $('bookmark-error').hidden = !state.error;
      $('bookmark-error').textContent = state.error;
    }
    renderLinks();
  } else if (panel === 'adblock') {
    $('filter-host').textContent = data[0];
    $('filter-mode').textContent = data[1];
  } else if (panel === 'menu') {
    const state = data[0];
    $('menu-full').setAttribute('aria-label', full ? 'Exit full screen' : 'Enter full screen');
    $('zoom-value').textContent = `${state.zoom}%`;
    $('capture').hidden = !state.capture;
    $('menu').querySelector('[data-action="find"]').hidden = !state.find;
    $('menu').querySelector('[data-action="reopen"]').disabled = !state.reopen;
    $('menu').querySelector('[data-action="zoom-out"]').disabled = state.zoom <= 50;
    $('menu').querySelector('[data-action="zoom-in"]').disabled = state.zoom >= 200;
    $('pin-label').textContent = state.pinned ? 'Unpin tab' : 'Pin tab';
    $('split-label').textContent = state.split ? 'Exit split view' : 'Split view';
    $('sidebar-label').textContent = state.strip ? 'Show sidebar' : 'Cycle sidebar';
    $('tool-status').textContent = state.status;
    $('menu').querySelector('[data-action="translate"]').disabled = !state.translate;
  } else if (panel === 'translate') {
    const state = data[0];
    $('translate-host').textContent = state.host || 'Translation unavailable';
    $('translate-note').textContent = state.host
      ? `${state.private ? 'Private tab. ' : ''}Google Translate will receive the page URL, including any query parameters. Avoid sensitive links.`
      : 'Open a public website without embedded credentials or a custom port.';
    $('translate-go').disabled = !state.host;
    $('translate-error').hidden = !state.status;
    $('translate-error').textContent = state.status;
  } else if (panel === 'settings') {
    applySettings(data[0]);
  } else if (panel === 'downloads') {
    $('magnet-error').textContent = extStatus;
    $('magnet-error').hidden = !extStatus;
    renderList($('downloadlist'), data.length ? data : [{label:'No downloads yet'}], null, d => {
      const kind = d.kind === 'torrent' ? 'Torrent' : 'File';
      const row = entry(d.label, d.status ? `${kind} · ${d.status}` : '', d.detail ? 'dl:' + d.id : null);
      if (d.detail) row.title = 'Show in folder';
      return row;
    });
  } else if (panel === 'extensions') {
    $('extstatus').textContent = extStatus;
    renderList($('extensionlist'), data.length ? data : [{name:'No extensions installed'}], null, e =>
      entry(e.name, e.ver ? `Version ${e.ver} · ${e.scripts} content scripts${e.bg ? ' · background declared' : ''}` : ''));
  } else {
    renderList($('tasklist'), data, null, t => {
      const row = entry(t.title, t.state + (t.live ? '' : ' (no renderer)'));
      if (t.discardable) {
        const b = button('Discard', 'discard:' + t.id);
        b.className = 'pill';
        row.append(b);
      }
      return row;
    });
  }
}
let links = [];
function renderLinks() {
  const query = $(activePanel + '-query').value.trim().toLowerCase();
  const matches = query ? links.filter(p => `${p.title} ${p.url}`.toLowerCase().includes(query)) : links;
  const container = $(activePanel + '-list');
  renderList(container, matches, !!query, page => {
    const row = document.createElement('div');
    row.className = 'saved-link';
    const link = entry(page.title, page.url, 'visit:' + page.url);
    link.title = page.url;
    row.append(link);
    if (activePanel === 'bookmarks') row.append(button('Remove bookmark: ' + page.title, 'remove_bookmark:' + page.url, 'close'));
    return row;
  });
  if (!matches.length) container.textContent = query ? 'No matches.' : activePanel === 'history' ? 'No recent pages.' : 'No bookmarks yet.';
}
function showMatches(count) {
  $('matches').textContent = !$('find-query').value ? '' : count > 1000 ? 'Over 1,000 matches' : count === 1 ? '1 match' : `${count} matches`;
  for (const b of $('find').querySelectorAll('button')) b.disabled = !count;
}
function openCategory(id) {
  $('settings-search').value = '';
  selectCategory(id);
  $('category-' + id).scrollIntoView({block:'nearest',inline:'nearest'});
}
let prefs, renaming = false, category = 'start';
function selectCategory(id) {
  const term = $('settings-search').value.trim().toLowerCase();
  if (!term) category = id;
  $('category-select').value = term ? '' : category;
  let count = 0;
  for (const section of $('settings-content').querySelectorAll('section')) {
    const label = $('category-' + section.id);
    section.hidden = label.hidden || (term ? !section.textContent.toLowerCase().includes(term) && !section.dataset.keywords?.includes(term) : section.id !== id);
    if (!section.hidden) ++count;
    pressed($('category-' + section.id), !term && section.id === id);
  }
  $('no-results').hidden = count !== 0;
  $('settings-content').scrollTop = 0;
}
function applySettings(next) {
  if (prefs?.active !== next.active) resetSpaceForm();
  prefs = next;
  $('site-name').textContent = next.site || 'Open a regular web page to set permissions.';
  $('site-controls').hidden = !next.site;
  const exceptions = [];
  for (const [kind, sites] of [['popup', next.blockedPopups], ['capture', next.blockedCapture]]) {
    const toggle = $(kind + '-block');
    toggle.checked = sites.includes(next.site);
    toggle.onchange = () => post(`pref:${kind}:${toggle.checked ? 'block' : 'reset'}:${next.site}`);
    for (const site of sites) {
      exceptions.push(entry(site, kind === 'popup' ? 'Reset pop-up block' : 'Reset camera and microphone block', `pref:${kind}:reset:${site}`));
    }
  }
  $('site-reset').replaceChildren(...exceptions);
  $('folder-path').textContent = next.folder;
  $('version').textContent = `Ruzt Browser ${next.version}`;
  for (const field of document.querySelectorAll('[data-pref]')) {
    const value = next[field.dataset.pref];
    if (field.type === 'checkbox') field.checked = value;
    else field.value = value;
  }
  $('workspace').replaceChildren(...next.spaces.map(s => new Option(s.name, s.id)));
  $('workspace').value = String(next.active);
  $('search-error').hidden = true;
}
function preferenceFailed() {
  applySettings(prefs);
  $('search-error').hidden = false;
}
function resetSpaceForm() {
  renaming = false;
  $('space-input').value = '';
  $('space-save').textContent = 'Create';
  $('space-rename').textContent = 'Rename current';
  $('space-status').textContent = '';
}
function spaceResult(error) {
  if (!error) resetSpaceForm();
  $('space-status').textContent = error || 'Workspace saved.';
}

if ($('sidebar')) {
  resizeHandle('resizer', true, () => $('sidebar').offsetWidth, size => post('resize:' + size));
  post('chrome_ready:sidebar');
}
if ($('panel')) {
  for (const option of $('language').options) $('translate-target').append(option.cloneNode(true));
  $('translate-go').onclick = () => post('translate:' + $('translate-target').value);
  const glyphs = {start:'home', search:'search', spaces:'layout', appearance:'settings', performance:'task', languages:'translate', privacy:'shield', files:'download', about:'info'};
  for (const section of $('settings-content').querySelectorAll('section')) {
    const item = document.createElement('button');
    item.id = 'category-' + section.id;
    const title = section.querySelector('h2').textContent;
    item.innerHTML = icon(glyphs[section.id]);
    item.append(title);
    $('category-select').add(new Option(title, section.id));
    item.onclick = () => openCategory(section.id);
    $('categories').append(item);
  }
  $('settings-search').oninput = () => selectCategory(category);
  $('category-select').onchange = e => openCategory(e.target.value);
  for (let n = 50; n <= 200; n += 10) $('zoom').add(new Option(`${n}%`, n));
  if (navigator.platform.includes('Mac')) {
    $('menu').querySelector('[data-action="history"] kbd').remove();
    for (const key of document.querySelectorAll('kbd')) key.textContent = key.textContent.replace('Ctrl+', '⌘').replace('Shift+', '⇧');
  }
  $('history-query').oninput = $('bookmarks-query').oninput = renderLinks;
  $('find-query').oninput = e => {
    const text = e.target.value;
    showMatches(0);
    post(text ? 'find:=' + text : 'find:');
  };
  $('find-query').onkeydown = e => {
    if (e.key === 'Enter' && !e.isComposing && !$('find').querySelector('button').disabled) post(e.shiftKey ? 'find:-' : 'find:+');
  };
  $('panel').onkeydown = e => {
    if (activePanel === 'settings' && e.target === $('settings-search') && e.key === 'Enter' && !e.isComposing) {
      const first = $('settings-content').querySelector('section:not([hidden])');
      if (first) {
        openCategory(first.id);
        first.querySelector('input,select,button')?.focus();
      }
      e.preventDefault();
      return;
    }
    if (activePanel !== 'menu' || !['ArrowDown','ArrowUp','Home','End'].includes(e.key)) return;
    const items = [...$('menu').querySelectorAll('button:enabled,summary')].filter(b => b.getClientRects().length);
    const index = items.indexOf(document.activeElement);
    e.preventDefault();
    if (e.key === 'Home') items[0].focus();
    else if (e.key === 'End') items.at(-1).focus();
    else if (e.key === 'ArrowUp') items[index <= 0 ? items.length - 1 : index - 1].focus();
    else items[(index + 1) % items.length].focus();
  };
  for (const field of document.querySelectorAll('[data-pref]')) {
    field.addEventListener('change', () => post('pref:' + field.dataset.pref + ':' + (field.type === 'checkbox' ? field.checked : field.value)));
  }
  $('workspace').onchange = () => post('space:' + $('workspace').value);
  $('space-rename').onclick = () => {
    if (renaming) return resetSpaceForm();
    renaming = true;
    $('space-rename').textContent = 'Cancel rename';
    $('space-save').textContent = 'Save';
    $('space-input').value = $('workspace').selectedOptions[0].text;
    $('space-input').focus();
    $('space-input').select();
  };
  $('space-form').onsubmit = event => {
    event.preventDefault();
    post('workspace:' + (renaming ? prefs.active : 0) + ':' + $('space-input').value.trim());
  };
  for (const [form, field, prefix] of [['magnetform','magnet','magnet:'], ['extensionform','extid','extinstall:']]) {
    $(form).addEventListener('submit', e => {
      e.preventDefault();
      const input = $(field);
      const value = input.value.trim();
      post(prefix + value);
    });
  }
  const picker = $('private-file');
  $('private-open').onclick = () => picker.click();
  picker.onchange = () => {
    const file = picker.files[0];
    if (!file) return;
    picker.value = '';
    const fail = () => post('private_torrent:');
    if (!file.size || file.size > 4 * 1024 * 1024) return fail();
    const reader = new FileReader();
    reader.onerror = fail;
    reader.onload = () => post('private_torrent:' + reader.result.split(',')[1]);
    reader.readAsDataURL(file);
  };
  post('chrome_ready:panel');
}
