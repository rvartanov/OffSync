'use strict';
const invoke = window.__TAURI__.core.invoke;
const $ = (id) => document.getElementById(id);
const VIEWS = ['playlists', 'podcasts', 'queue', 'services', 'settings'];
/** The tabs of the settings. */
const TABS = ['general', 'devices', 'syncing', 'updates', 'faq', 'log'];
const RATES = [128, 192, 256, 320]; // 320 is the download as it is

const texts = {};
let cfg = null;
let status = null;
let remote = [];
let remoteNote = null; // a key of the catalogue, or a message from the core
let fetched = null; // when `remote` was read
let fetching = false;
let space = []; // what the rules need: on this computer (no device) and on each device

function t(key, values = {}) {
  const text = (texts[cfg ? cfg.language : 'nl'] || {})[key];
  if (text === undefined) return key;
  return text.replace(/\{(\w+)\}/g, (all, name) => (name in values ? String(values[name]) : all));
}

// Text from outside (titles, names of disks) only ever goes in as text, never as markup.
function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(props)) {
    if (name in node) node[name] = value;
    else node.setAttribute(name, value);
  }
  node.append(...children);
  return node;
}
const button = (label, onclick, extra = {}) => el('button',
  { type: 'button', className: 'ds-btn', textContent: label, onclick, ...extra });

/** The symbols of the design system; `init` loads them. */
let icons = null;
function icon(name, size = 20) {
  const box = document.createElement('template');
  box.innerHTML = icons.iconSvg(name, { size });
  return box.content.firstChild;
}
/** A message that stands out: its own colour, a symbol and words. Without a message it goes away. */
function tell(node, type, message, title = '') {
  node.className = `ds-callout ds-callout--${type}`;
  node.hidden = !message;
  node.replaceChildren(...(message ? [icon(icons.MESSAGE_TYPES[type].icon),
    el('div', { className: 'ds-callout__body' }, ...(title ? [el('strong', { className: 'ds-callout__title', textContent: title })] : []),
      el('p', { textContent: message }))] : []));
}
function callout(type, message, title) {
  const node = el('div');
  tell(node, type, message, title);
  return node;
}
const mark = (type, text) => el('span', { className: `mark mark--${type}` }, icon(icons.MESSAGE_TYPES[type].icon, 16), text);

const problem = (message) => tell($('problem'), 'danger', message);
async function ask(command, values) {
  try {
    const answer = await invoke(command, values);
    problem('');
    return answer;
  } catch (e) {
    problem(t(String(e)));
    return undefined;
  }
}
let saving = Promise.resolve();
/** Change the settings as they are now, one change after the other. Throws when that fails. */
function store(change) {
  const work = async () => {
    for (let left = 3; ; left -= 1) {
      const next = change(await invoke('get_config'));
      try {
        cfg = await invoke('set_config', { cfg: next });
        return;
      } catch (e) {
        // The core changed something in between.
        if (String(e) !== 'save.stale' || left === 0) throw e;
      }
    }
  };
  const mine = saving.then(work);
  saving = mine.catch(() => {});
  return mine;
}
async function save(change) {
  try {
    await store((next) => { change(next); return next; });
    problem('');
    return true;
  } catch (e) {
    problem(t(String(e)));
    return false;
  }
}
/** A button that is busy keeps its place and cannot be pressed twice. */
async function busy(node, label, work) {
  if (node.getAttribute('aria-disabled') === 'true') return;
  const before = node.textContent;
  node.setAttribute('aria-disabled', 'true');
  if (label) node.textContent = t(label);
  try { await work(); } finally {
    node.removeAttribute('aria-disabled');
    if (label) node.textContent = before;
  }
}

// ---------- Views ----------

function view() {
  const wanted = location.hash.slice(1);
  if (wanted === 'settings') return TABS[0];
  return [...VIEWS, ...TABS].includes(wanted) ? wanted : VIEWS[0];
}
/** A rule that does not work is worth a look from every page. */
function markViews() {
  const bad = (rules) => rules.some((rule) => whyBroken(rule).length);
  const broken = { playlists: bad(groups().filter((r) => !isPodcast(r))), podcasts: bad(groups().filter(isPodcast)), services: cfg.links.some((l) => status.broken.some((b) => b.id === l.id)) };
  for (const [name, bad] of Object.entries(broken)) {
    const link = document.querySelector(`.ds-destinations a[href="#${name}"]`);
    if (Boolean(link.querySelector('svg')) === bad) continue;
    link.replaceChildren(t(`nav.${name}`), ...(bad ? [icon('octagon-alert', 16), el('span', { className: 'ds-visually-hidden', textContent: ` (${t('nav.look')})` })] : []));
  }
}
let looked = false;
function showView() {
  const now = view();
  const page = TABS.includes(now) ? 'settings' : now;
  VIEWS.forEach((v) => { $(v).hidden = v !== page; });
  TABS.forEach((v) => { $(v).hidden = v !== now; });
  document.querySelectorAll('.ds-destinations a, #settings-tabs a').forEach((a) => {
    if ([page, now].includes(a.hash.slice(1))) a.setAttribute('aria-current', 'page');
    else a.removeAttribute('aria-current');
  });
  $('title').textContent = t(`nav.${page}`);
  if (now === 'general') renderStartup();
  if (now === 'queue' && status) renderQueue();
  if (now === 'devices' && !looked) { looked = true; findDevices(); }
  renderStorage();
}

// ---------- Room ----------

/** How a rule names its device; the same as `Device::key` in the core. */
const keyOf = (d) => `${d.kind}:${(d.kind === 'mtp' ? d.serial : d.uuid) || d.name}`;
/** The user's own name for a device, or else what it calls itself. */
const nameOf = (d) => d.alias || d.name;
const deviceOf = (key) => cfg.devices.find((d) => keyOf(d) === key);
function size(bytes) {
  const [n, unit] = bytes >= 1e9 ? [bytes / 1e9, 'GB'] : [bytes / 1e6, 'MB'];
  return `${new Intl.NumberFormat(cfg.language, { maximumFractionDigits: unit === 'GB' ? 1 : 0 }).format(n)} ${unit}`;
}
const roomOf = (key) => {
  const i = cfg.devices.findIndex((d) => keyOf(d) === key);
  return status && status.paired[i] ? status.paired[i].room : null;
};
const counts = () => Object.fromEntries(remote.filter((p) => p.count).map((p) => [p.id, p.count]));
const measure = (next) => invoke('space', { cfg: next, counts: counts() });

/** Says what is left on a device with these settings. `asked`: the size of the choice itself. */
function sayRoom(node, key, spaces, asked) {
  const s = spaces.find((x) => x.device === key);
  const room = roomOf(key);
  const values = { size: size(asked === undefined ? s.needs : asked), device: nameOf(deviceOf(key)) };
  const left = room ? room.free + s.filled - s.needs : 0;
  if (room && left < 0) { tell(node, 'warning', t('room.no_fit', { ...values, short: size(-left) })); return; }
  node.className = 'ds-hint';
  if (!room) node.textContent = t('room.unknown', values);
  else node.textContent = t('room.fits', { ...values, left: size(left) });
}
const sizeOf = (spaces, key, playlist) => {
  const s = spaces.find((x) => x.device === key);
  const own = s && s.rules.find(([id]) => id === playlist);
  return own ? own[1] : undefined;
};
const songsOf = (key, playlist) => {
  const s = space.find((x) => x.device === key);
  return s && (s.songs || []).find(([id]) => id === playlist);
};
let measuring = 0;
/** Only the last question gets its answer on the page. */
async function showRoom(node, next, keys, playlist) {
  const mine = ++measuring;
  node.textContent = t('room.measuring');
  try {
    const spaces = await measure(next);
    if (mine !== measuring) return;
    const here = playlist && sizeOf(spaces, '', playlist);
    const lines = keys.filter(deviceOf).map((key) => {
      const line = el('p');
      sayRoom(line, key, spaces, playlist && sizeOf(spaces, key, playlist));
      return line;
    });
    if (here !== undefined) lines.push(el('p', { className: 'ds-hint', textContent: t(lines.length ? 'room.also_here' : 'room.here', { size: size(here) }) }));
    node.replaceChildren(...lines);
  } catch {
    if (mine === measuring) node.textContent = t('error.generic');
  }
}

let measured = '';
async function measureAll() {
  const now = JSON.stringify([cfg, counts(), status && [status.paired, status.sync.running, status.download.running, status.podcast.running]]);
  if (now === measured) return;
  measured = now;
  try { space = await measure(cfg); } catch { return; }
  renderStorage();
  renderRules();
  if (status) renderDevices();
}
const isOn = (dev) => {
  const i = cfg.devices.findIndex((d) => keyOf(d) === keyOf(dev));
  return Boolean(status && status.paired[i] && status.paired[i].connected);
};
/** The room on a device, as it is now or as it was when it was last connected. */
function roomBar(dev, on) {
  const key = keyOf(dev);
  const room = roomOf(key);
  const parts = [];
  if (room) {
    const text = t(on ? 'room.used' : 'room.last', { used: size(room.total - room.free), free: size(room.free) });
    parts.push(el('meter', { min: 0, max: room.total, value: room.total - room.free, 'aria-label': `${nameOf(dev)}: ${text}` }),
      el('p', { className: 'ds-hint', textContent: text }));
  }
  const s = space.find((x) => x.device === key);
  // Halfway a sync a part of the music is there already.
  if (s && s.rules.length && !status.sync.running) {
    const note = el('div');
    sayRoom(note, key, space);
    parts.push(note);
  }
  return parts;
}
/** In its place, so that a change of the room leaves the rest of the card alone. */
function renderRooms() {
  document.querySelectorAll('#paired .stands').forEach((node) => {
    const dev = deviceOf(node.dataset.device);
    const now = dev ? standOf(dev) : [];
    if (node.innerHTML !== now.map((n) => n.outerHTML).join('')) node.replaceChildren(...now);
  });
  document.querySelectorAll('#paired .room').forEach((node) => {
    const dev = deviceOf(node.dataset.device);
    const now = dev ? roomBar(dev, isOn(dev)) : [];
    if (node.innerHTML !== now.map((n) => n.outerHTML).join('')) node.replaceChildren(...now);
  });
  status.volumes.forEach((v, i) => {
    const node = $('disks').querySelectorAll('.ds-hint')[i];
    if (node) setText(node, free(v.free));
  });
}
/** At the bottom of the other tabs: only what is connected. */
function renderStorage() {
  const here = cfg.devices.filter((dev) => isOn(dev) || leaving(dev));
  $('storage').hidden = here.length === 0 || view() === 'devices';
  const cards = here.map((dev) => el('div', { className: 'ds-card' },
    el('div', { className: 'name', textContent: nameOf(dev) }), ...(isOn(dev) ? [connectedMark(true)] : []), ...standOf(dev), ...(leaving(dev) ? [] : roomBar(dev, true)),
    ...(leaving(dev) ? [] : [ejectLine(dev)])));
  // Only after a change, so that the button keeps the focus.
  if ($('storage-list').innerHTML !== cards.map((c) => c.outerHTML).join('')) $('storage-list').replaceChildren(...cards);
}
/** Still busy, or done and free to go? */
const STANDS = { syncing: ['repeat', 'info'], waiting: ['clock', 'info'], behind: ['clock', 'info'], problem: ['triangle-alert', 'warning'], done: ['circle-check', 'success'],
  ejecting: ['clock', 'warning'], ejected: ['circle-check', 'success'], stuck: ['triangle-alert', 'warning'] };
/** Being ejected, or free to be unplugged. */
const leaving = (dev) => {
  const now = status && status.paired[cfg.devices.indexOf(dev)];
  return now && ['ejecting', 'ejected'].includes(now.stand) ? now.stand : '';
};
function standOf(dev) {
  const now = status.paired[cfg.devices.indexOf(dev)];
  if (!now || !STANDS[now.stand] || !now.connected && now.stand !== 'ejected') return [];
  const [sign, type] = STANDS[now.stand];
  const watch = { done: 'stand.done_watch', syncing: 'stand.syncing_watch', ejected: 'stand.let_go' };
  const text = (dev.kind === 'mtp' && watch[now.stand]) || `stand.${now.stand}`;
  return [el('p', { className: `stand stand--${type}` }, icon(sign), el('span', { textContent: t(text) })),
    ...(now.stand === 'ejecting' ? [el('progress', { 'aria-label': `${t('eject.busy')} ${nameOf(dev)}` })] : [])];
}
const connectedMark = (on) => el('span', {},
  el('span', { className: `ds-light ds-light--${on ? 'ok' : 'neutral'}`, 'aria-hidden': 'true' }),
  t(on ? 'dev.connected' : 'dev.absent'));

// ---------- Queue ----------

/** The four rows: songs and episodes, coming in and going to a device. */
const ROWS = [['download', false], ['podcast', true], ['sync', false], ['sync', true]];
let queued = '';
function renderQueue() {
  if ($('queue').hidden) return;
  // Drawn again only after a change, so that a list keeps its place.
  const now = JSON.stringify([ROWS.map(([task]) => status[task]), cfg.playlists, cfg.devices, cfg.language]);
  if (now === queued) return;
  queued = now;
  const nodes = ROWS.map(([task, podcast]) => {
    const job = status[task];
    const rule = (turn) => {
      const found = cfg.playlists.find((r) => r.id === turn.id);
      const name = found ? found.name : '';
      // On a device all podcasts go together.
      return turn.device ? `${podcast ? t('queue.podcasts') : name} → ${placeName(turn.device)}` : name;
    };
    // One hand writes to a device, so of its two rows only one is busy.
    const mine = job.running && job.rule && isPodcast(job.rule) === podcast;
    const after = job.running ? job.after.filter((turn) => isPodcast(turn) === podcast) : [];
    const songs = mine ? job.next : [];
    const more = mine ? job.waiting - songs.length : 0;
    const title = t(podcast ? 'queue.podcasts' : 'queue.music');
    const list = (label, rows) => el('ul', { className: 'plain queue', tabIndex: 0, 'aria-label': `${title}: ${label}` }, ...rows.map((text) => el('li', { textContent: text })));
    const parts = [];
    if (mine) {
      parts.push(el('p', { className: 'stand stand--info' }, icon('repeat'), el('span', { textContent: rule(job.rule) })));
      parts.push(job.now.length ? list(t('queue.now'), job.now) : el('p', { className: 'ds-hint', textContent: job.progress || t('health.reading') }));
    }
    if (songs.length || after.length) {
      const count = (mine ? job.waiting : 0);
      parts.push(el('h4', { textContent: count ? t(podcast ? 'queue.wait_episodes' : 'queue.wait_songs', { count }) : t('queue.wait') }));
      parts.push(list(t('queue.wait'), [...songs, ...(more > 0 ? [t('queue.more', { count: more })] : []), ...after.map((turn) => t('queue.then', { name: rule(turn) }))]));
    }
    if (!parts.length) parts.push(el('p', { className: 'ds-hint', textContent: t('queue.empty') }));
    return el('div', { className: 'ds-card' }, el('h3', { textContent: title }), ...parts);
  });
  for (const [id, cards] of [['queue-download', nodes.slice(0, 2)], ['queue-sync', nodes.slice(2)]]) {
    const tops = new Map([...$(id).querySelectorAll('ul')].map((ul) => [ul.getAttribute('aria-label'), [ul.scrollTop, ul === document.activeElement]]));
    $(id).replaceChildren(...cards);
    for (const ul of $(id).querySelectorAll('ul')) {
      const [top, focus] = tops.get(ul.getAttribute('aria-label')) || [0, false];
      if (focus) ul.focus({ preventScroll: true });
      ul.scrollTop = top;
    }
  }
}

// ---------- Rules ----------

/** The music is a folder of the user, not a playlist. The same as `Rule::is_folder` in the core. */
const isFolder = (rule) => rule.id.startsWith('folder:');
/** The same as `Rule::is_podcast` in the core. */
const isPodcast = (rule) => rule.id.startsWith('feed:');
/** A text about songs, or the one about episodes. */
const tOf = (rule, song, episode, values) => t(isPodcast(rule) ? episode : song, values);
/** One rule on the page: a playlist, folder or podcast, with everything the core keeps for it. That is one
 * part for each device, or one without a device when the music stays on this computer. */
function groups(now = cfg) {
  const all = new Map();
  for (const part of now.playlists) all.set(part.id, [...(all.get(part.id) || []), part]);
  return [...all.values()].map((parts) => ({ ...parts[0], parts }));
}
const placeName = (key) => { const d = deviceOf(key); return d ? nameOf(d) : t(key ? 'rule.nowhere' : 'rule.here'); };
/** What is wrong, for each device. `again`: trying again can help. */
function whyBroken({ id, parts }) {
  const broken = status ? status.broken.filter((b) => b.id === id) : [];
  const found = broken.filter((b) => !b.device).map((b) => ({ why: b.why, again: true, device: '' }));
  for (const { device } of parts.filter((p) => p.device)) {
    const name = parts.length > 1 ? `${placeName(device)}: ` : '';
    if (!deviceOf(device)) found.push({ why: name + t('rule.no_device'), again: false, device });
    else broken.filter((b) => b.device === device).forEach((b) => found.push({ why: name + b.why, again: true, device }));
  }
  return found;
}
/** Every song of a rule, first those that did not come in, with why. Asked for when it is opened,
 * and again when the card is drawn again. */
const opened = new Set();
const listed = new Map();
function songList(rule, missed) {
  const [, , all] = songsOf('', rule.id) || songsOf(rule.parts[0].device, rule.id) || [];
  const title = el('summary', {}, all === undefined ? tOf(rule, 'list.title', 'podcast.list') : tOf(rule, 'list.count', 'podcast.list_count', { count: all }),
    ...(missed.length ? [' ', mark('warning', t('missed.count', { count: missed.length }))] : []));
  const wrong = new Set(missed.map((s) => s.name));
  const list = el('ul', { tabIndex: 0, hidden: true, 'aria-label': `${tOf(rule, 'list.title', 'podcast.list')}: ${rule.name}` });
  const none = el('p', { className: 'ds-hint', role: 'status' });
  const about = (name) => (isPodcast(rule) ? [' ', button(t('podcast.notes'), () => ask('open_episode', { id: rule.id, name }),
    { className: 'link', 'aria-label': `${t('podcast.notes')}: ${name}` })] : []);
  const show = (songs) => {
    const rows = [...missed.map((s) => el('li', { className: 'ds-icon-item ds-icon-item--warning failed' },
      icon('triangle-alert'), el('span', {}, s.name, el('span', { className: 'why', textContent: `: ${s.why}` }), ...about(s.name)))),
      ...songs.filter((s) => s.here || !wrong.has(s.name))
        .map((s) => el('li', {}, s.here ? s.name : `${s.name} (${t('list.not_here')})`, ...about(s.name)))];
    list.hidden = !rows.length;
    list.replaceChildren(...rows);
    none.textContent = rows.length ? '' : tOf(rule, 'list.none', 'podcast.list_none');
  };
  const node = el('details', { className: 'songs', open: opened.has(rule.id) }, title,
    ...(missed.length ? [el('p', { className: 'ds-hint', textContent: t('missed.how') })] : []), list, none);
  if (listed.has(rule.id) || missed.length) show(listed.get(rule.id) || []);
  node.ontoggle = async () => {
    if (!node.open) { opened.delete(rule.id); return; }
    opened.add(rule.id);
    const songs = await ask('rule_songs', { id: rule.id });
    if (songs) { listed.set(rule.id, songs); show(songs); }
  };
  return node;
}
function ruleCard(rule) {
  const on = (key, place) => {
    const own = sizeOf(space, key, rule.id);
    return own === undefined ? '' : t('room.on', { size: size(own), place });
  };
  const paired = rule.parts.map((p) => deviceOf(p.device)).filter(Boolean);
  const facts = [isPodcast(rule) ? keeps(rule.keep) : '', isFolder(rule) ? t('rule.source_is', { path: rule.source_dir }) : on('', t('room.place')),
    ...paired.map((d) => [on(keyOf(d), nameOf(d)), d.mp3 ? 'MP3' : '', t('rate.kbps', { rate: d.bitrate })].filter(Boolean).join(', '))].filter(Boolean).join(' · ');
  const places = rule.parts.filter((p) => p.device);
  const name = `${rule.name} → ${(places.length ? places : rule.parts).map((p) => placeName(p.device)).join(', ')}`;
  const wrong = whyBroken(rule);
  const buttons = [
    button(t('act.change'), () => openRule(rule), { 'aria-label': `${t('act.change')}: ${name}` }),
    button(t('act.remove'), () => openRemove(rule), { 'aria-label': `${t('act.remove')}: ${name}` }),
  ];
  if (wrong.some((w) => w.again)) {
    buttons.unshift(button(t('act.again'), async () => {
      // What is wrong with the music itself holds up every device.
      const all = wrong.some((w) => !w.device);
      const devices = paired.map(keyOf).filter((key) => all || wrong.some((w) => w.device === key));
      await ask('repair_rule', { id: rule.id, devices });
      await refresh();
    }, { 'aria-label': `${t('act.again')}: ${name}` }));
  }
  const card = el('div', { className: 'ds-card' }, el('h3', { className: 'name', textContent: name }),
    ...(wrong.length ? [callout('danger', t('rule.why', { why: wrong.map((w) => w.why).join(' ') }), t('rule.not_now'))] : []),
    el('p', { className: 'ds-hint', textContent: facts }));
  // How far it is, on this computer and on each device. Filled in by `renderHealth`.
  const where = [...(isFolder(rule) ? [] : ['']), ...paired.map(keyOf)];
  card.append(...where.map((key) => {
    const bar = el('progress', { hidden: true, 'aria-label': `${t('health.bar')}: ${rule.name}, ${key ? placeName(key) : t('room.place')}` });
    const node = el('div', { className: 'health' }, el('p'), bar);
    node.dataset.id = rule.id;
    node.dataset.device = key;
    return node;
  }));
  const { asked, songs } = (status && (status.missed || []).find((m) => m.id === rule.id)) || { songs: [] };
  if (songs.length) {
    const label = asked ? t('missed.busy') : tOf(rule, 'missed.again', 'podcast.again');
    buttons.unshift(button(label, async () => {
      await ask('retry_songs', { id: rule.id });
      await refresh();
    }, { disabled: asked, 'aria-label': `${label}: ${rule.name}, ${t('missed.count', { count: songs.length })}` }));
  }
  card.append(songList(rule, songs), el('div', { className: 'line' }, ...buttons));
  return card;
}
let drawnRules = '';
function renderRules() {
  // Drawn again only after a change, so that a button keeps the focus.
  const now = JSON.stringify([cfg, space, status && [status.broken, status.missed]]);
  if (now === drawnRules) { renderHealth(); return; }
  drawnRules = now;
  const podcasts = groups().filter(isPodcast);
  const others = groups().filter((rule) => !isPodcast(rule));
  $('rules-none').hidden = others.length > 0;
  $('rules').replaceChildren(...others.map(ruleCard));
  $('podcasts-none').hidden = podcasts.length > 0;
  $('podcast-rules').replaceChildren(...podcasts.map(ruleCard));
  renderHealth();
}
/** Per rule: what is there, and what is going on now. Only the text and the bar change. */
function renderHealth() {
  for (const node of document.querySelectorAll('#rules .health, #podcast-rules .health')) {
    const { id, device } = node.dataset;
    const job = status && (device ? status.sync : isPodcast({ id }) ? status.podcast : status.download);
    const busy = Boolean(job && job.running && job.id === id && job.device === device);
    const [, have, all] = songsOf(device, id) || [];
    const place = device ? placeName(device) : t('health.downloads');
    const done = all !== undefined && have >= all;
    const text = busy && job.of > 0 ? t(device ? 'health.copying' : isPodcast({ id }) ? 'podcast.downloading' : 'health.downloading', { done: job.done, of: job.of })
      : busy ? t('health.reading') : all === undefined ? ''
        : done ? tOf({ id }, 'health.all', 'podcast.all', { all }) : tOf({ id }, 'health.some', 'podcast.some', { have, all });
    node.hidden = !text;
    const line = text && `${place}: ${text}`;
    if (node.firstChild.textContent !== line) {
      node.firstChild.replaceChildren(...(line ? [el('span', { className: `ds-light ds-light--${done && !busy ? 'ok' : 'neutral'}`, 'aria-hidden': 'true' }), line] : []));
    }
    const bar = node.lastChild;
    bar.hidden = !(busy && job.of > 0);
    if (!bar.hidden) { bar.max = job.of; bar.value = job.done; }
  }
}

const KEEP = [1, 2, 3, 5, 10, 20];
const keeps = (count) => (count > 1 ? t('podcast.keep_some', { count }) : t('podcast.keep_one'));
let podcast = false; // is the dialog about a podcast?
let editing = null; // the rule that is changed, or nothing for a new one
let picked = null; // the playlist: { id, title }, a folder: { id, title, path }, or a podcast: { id, title, feed }
let pickedBefore = null; // the choice at the other source, to come back to
const chosenDevices = () => [...document.querySelectorAll('#rule-devices input:checked')].map((i) => i.value);
function draft(now = cfg) {
  const next = structuredClone(now);
  if (!picked || !podcast && (picked.path !== undefined) !== $('from-folder').checked) return null;
  const chosen = chosenDevices();
  const before = editing ? next.playlists.filter((r) => r.id === editing.id) : [];
  const parts = (chosen.length ? chosen : ['']).map((device) => {
    const same = before.find((r) => r.device === device);
    const part = { ...(same || { ...(before[0] || (editing ? editing.parts[0] : { enabled: true })), folder: '' }), name: picked.title, id: picked.id, device };
    if (podcast) Object.assign(part, { feed: picked.feed, keep: Number($('podcast-keep').value) });
    // The core gives new folders. A playlist never takes over the folder of another one.
    if (!editing || editing.id !== part.id) Object.assign(part, { folder: '', rip_dir: '', source_dir: picked.path || '' });
    return part;
  });
  const at = before.length ? next.playlists.indexOf(before[0]) : editing ? editing.at : next.playlists.length;
  next.playlists.splice(at, 0, ...parts);
  next.playlists = next.playlists.filter((r) => !before.includes(r));
  return { next, id: picked.id, parts };
}
/** What a changed rule no longer has: everything with another playlist, or the devices taken off. */
const leaves = (made) => (editing ? editing.parts : []).filter((p) => editing.id !== made.id
  || p.device && !made.parts.some((x) => x.device === p.device));
function ruleProblem(message) {
  tell($('rule-problem'), 'danger', message);
}
function ruleChanged() {
  ruleProblem('');
  const made = draft();
  $('rule-moves').hidden = !made || leaves(made).length === 0;
  if (!made) { measuring++; $('rule-room').textContent = ''; return; }
  showRoom($('rule-room'), made.next, made.parts.map((p) => p.device), made.id);
}
const two = (n) => String(n).padStart(2, '0');
/** The same form as the log. */
const moment = (d) => `${two(d.getDate())}-${two(d.getMonth() + 1)}-${d.getFullYear()} ${two(d.getHours())}:${two(d.getMinutes())}`;
/** Next to the button: are the playlists there, and how old are they? */
function renderFetched() {
  const have = fetched ? t('lists.have', { count: remote.length, at: moment(fetched) }) : '';
  const note = fetching ? t('lists.fetching') : remoteNote ? t('lists.old', { why: t(remoteNote) }) : '';
  setText($('lists-state'), [have, note].filter(Boolean).join(' · '));
}
function renderRemote() {
  renderFetched();
  const query = $('search').value.trim().toLowerCase();
  // The playlist of a rule stays a choice, also when YouTube does not show it any more.
  const all = picked && picked.path === undefined && !remote.some((p) => p.id === picked.id) ? [{ ...picked, count: null }, ...remote] : remote;
  const shown = all.filter((p) => p.title.toLowerCase().includes(query));
  setText($('remote-note'), remoteNote ? t(remoteNote)
    : all.length === 0 ? t('lists.empty')
      : shown.length === 0 ? t('lists.no_match') : t('lists.count', { shown: shown.length, all: all.length }));
  $('remote').replaceChildren(...shown.map((p) => {
    const input = el('input', { type: 'radio', name: 'playlist', checked: Boolean(picked) && picked.id === p.id });
    input.onchange = () => { picked = { id: p.id, title: p.title }; ruleChanged(); };
    const count = p.count ? ` · ${t('lists.tracks', { count: p.count })}` : '';
    return el('li', {}, el('label', { className: 'ds-check' }, input,
      el('span', {}, p.title, el('span', { className: 'ds-hint', textContent: count }))));
  }));
}
/** A playlist, or a folder of the user. */
function renderSource() {
  const folder = !podcast && $('from-folder').checked;
  $('source-podcast').hidden = !podcast;
  $('podcast-find').hidden = Boolean(editing);
  $('source-kind').hidden = podcast;
  $('source-folder').hidden = !folder;
  $('source-list').hidden = folder || podcast;
  $('rule-devices-how').hidden = folder;
  setText($('source-path'), picked && picked.path ? picked.path : t('rule.no_folder'));
}
let offers = []; // the podcasts that were found
let searches = 0;
function renderOffers() {
  $('podcast-choices').hidden = !offers.length;
  $('podcast-offers').replaceChildren(...offers.map((p) => {
    const input = el('input', { type: 'radio', name: 'podcast', checked: Boolean(picked) && picked.id === p.id });
    input.onchange = () => { picked = p; ruleChanged(); };
    return el('li', {}, el('label', { className: 'ds-check' }, input,
      el('span', {}, p.title, el('span', { className: 'ds-hint', textContent: p.author ? ` · ${p.author}` : '' }))));
  }));
}
function findPodcasts() {
  const text = $('podcast-text').value.trim();
  if (!text) { $('podcast-text').focus(); return undefined; }
  return busy($('podcast-go'), 'podcast.going', async () => {
    const mine = ++searches;
    let note = '';
    let found = [];
    try {
      found = await invoke('podcast_search', { text });
      if (!found.length) note = t('podcast.nothing');
    } catch (e) { note = t(String(e)); }
    if (mine !== searches) return; // the dialog was opened again
    offers = found;
    // An address gives one podcast: that is the choice.
    picked = offers.length === 1 ? offers[0] : null;
    setText($('podcast-note'), note);
    renderOffers();
    ruleChanged();
  });
}
function openRule(rule, asPodcast = Boolean(rule) && isPodcast(rule)) {
  podcast = asPodcast;
  searches++;
  offers = [];
  $('podcast-text').value = '';
  $('podcast-note').textContent = '';
  const keep = rule && podcast ? rule.keep : 2;
  $('podcast-keep').replaceChildren(...[...new Set([...KEEP, keep])].sort((a, b) => a - b)
    .map((n) => el('option', { value: String(n), textContent: keeps(n) })));
  $('podcast-keep').value = String(keep);
  renderOffers();
  pickedBefore = null;
  editing = rule ? { ...rule, at: cfg.playlists.findIndex((r) => r.id === rule.id) } : null;
  picked = rule ? { id: rule.id, title: rule.name, ...(isFolder(rule) ? { path: rule.source_dir } : podcast ? { feed: rule.feed } : {}) } : null;
  $(rule && isFolder(rule) ? 'from-folder' : 'from-list').checked = true;
  $('rule-title').textContent = podcast ? rule ? `${t('podcast.change')}: ${rule.name}` : t('podcast.new') : t(rule ? 'rule.change' : 'rules.new');
  $('search').value = '';
  // A device that is not paired any more stays the choice until the user takes it off.
  const now = rule ? rule.parts.map((p) => p.device).filter(Boolean) : cfg.devices.length === 1 ? [keyOf(cfg.devices[0])] : [];
  const keys = [...cfg.devices.map(keyOf), ...now.filter((key) => !deviceOf(key))];
  $('rule-devices').replaceChildren(...keys.map((key) => {
    const input = el('input', { type: 'checkbox', value: key, checked: now.includes(key) });
    input.onchange = ruleChanged;
    return el('label', { className: 'ds-check' }, input, el('span', { textContent: placeName(key) }));
  }));
  renderSource();
  renderRemote();
  ruleChanged();
  $('rule').showModal();
}
function saveRule(e) {
  e.preventDefault();
  const folder = !podcast && $('from-folder').checked;
  if (!draft()) { ruleProblem(t(podcast ? 'podcast.need' : folder ? 'rule.need_folder' : 'rule.need_playlist')); return; }
  if (folder && !chosenDevices().length) { ruleProblem(t('rule.need_device')); return; }
  const made = draft();
  // Before anything of the old one goes, the new one has to be possible.
  if (cfg.playlists.some((r) => r.id === made.id) && (!editing || editing.id !== made.id)) { ruleProblem(t(podcast ? 'podcast.exists' : 'rule.exists')); return; }
  const old = leaves(made);
  const places = old.some((p) => deviceOf(p.device)) || editing && editing.id !== made.id && !isFolder(editing);
  if (places) openRemove({ ...editing, parts: old }, editing.id !== made.id);
  else storeRule();
}
async function storeRule() {
  try {
    await store((now) => {
      const { next, id, parts } = draft(now);
      if (next.playlists.filter((r) => r.id === id).length > parts.length) throw 'rule.exists';
      return next;
    });
  } catch (error) {
    ruleProblem(t(String(error)));
    return;
  }
  $('rule').close();
  renderRules();
  measureAll();
  $(podcast ? 'podcast-new' : 'rule-new').focus();
}

let removing = null;
let changing = false; // not removed, but changed: the question is what happens to the old files
/** `other`: only for a change, whether the rule gets another playlist. */
function openRemove(rule, other) {
  removing = rule;
  changing = other !== undefined;
  $('remove-title').textContent = t(changing ? 'change.title' : 'remove.title', { name: rule.name });
  $('remove-go').textContent = t(changing ? 'change.clear' : 'remove.go');
  $('remove-keep').hidden = !changing;
  $('remove-devices').replaceChildren(...rule.parts.filter((p) => (changing ? deviceOf(p.device) : p.device)).map((p) => el('label', { className: 'ds-check' },
    el('input', { type: 'checkbox', value: p.device, checked: changing && isOn(deviceOf(p.device)) }), el('span', { textContent: t('remove.device', { name: placeName(p.device) }) }))));
  const downloads = !isFolder(rule) && other !== false;
  $('remove-downloads').checked = changing && downloads;
  $('remove-downloads').closest('label').hidden = !downloads;
  $('remove-text').textContent = t(changing ? 'change.text' : isFolder(rule) ? 'remove.folder' : isPodcast(rule) ? 'podcast.remove' : 'remove.text');
  $('remove-problem').hidden = true;
  $('remove').showModal();
}
function removeRule(e) {
  e.preventDefault();
  return busy($('remove-go'), 'remove.busy', async () => {
    if (changing && !document.querySelector('#remove input:checked')) { await keepFiles(); return; }
    const clear = [...document.querySelectorAll('#remove-devices input:checked')].map((i) => i.value);
    // Clearing a device can fail, for example when it is not connected. So that comes first.
    const all = removing.parts.map((p) => p.device).sort((a, b) => clear.includes(b) - clear.includes(a));
    for (const [i, device] of all.entries()) {
      try {
        cfg = await invoke('remove_rule', {
          id: removing.id, device, onDevice: clear.includes(device), downloads: $('remove-downloads').checked && i === all.length - 1,
        });
      } catch (error) {
        tell($('remove-problem'), 'danger', (all.length > 1 ? `${placeName(device)}: ` : '') + t(String(error)));
        // The devices that are done are not a part of the rule any more.
        removing.parts = removing.parts.filter((p) => all.indexOf(p.device) >= i);
        document.querySelectorAll('#remove-devices input').forEach((input) => { if (all.indexOf(input.value) < i) input.closest('label').remove(); });
        renderRules();
        return;
      }
    }
    $('remove').close();
    if (changing) await storeRule();
    renderRules();
    await refresh();
    if (!$('rule').open) $(isPodcast(removing) ? 'podcast-new' : 'rule-new').focus();
  });
}
function keepFiles() {
  $('remove').close();
  return storeRule();
}

async function fetchPlaylists() {
  if (fetching) return;
  fetching = true;
  remoteNote = 'lists.fetching';
  renderRemote();
  try {
    remote = await invoke('fetch_playlists');
    fetched = new Date();
    remoteNote = null;
  } catch (e) {
    remoteNote = String(e);
  }
  fetching = false;
  renderRemote();
  if ($('rule').open) ruleChanged();
  measureAll();
}

// ---------- Devices ----------

const inRates = (rate) => String(RATES.find((r) => rate <= r) || 320);
const kindName = (kind) => t(kind === 'mtp' ? 'dev.watch' : 'dev.player');
const free = (bytes) => t('dev.free', { size: size(bytes) });
function row(name, detail, ...end) {
  return el('div', { className: 'ds-card line' },
    el('div', { className: 'grow' }, el('div', { className: 'name', textContent: name }),
      el('div', { className: 'ds-hint', textContent: detail })), ...end);
}
async function pair(device) {
  const watch = device.kind === 'mtp';
  await save((c) => {
    c.devices = c.devices.filter((d) => keyOf(d) !== keyOf(device));
    c.devices.push({ enabled: true, bitrate: watch ? 192 : 320, auto_sync: !watch, auto_eject: !watch, ...device });
  });
  await refresh();
}
function pairButton(device, label) {
  return deviceOf(keyOf(device)) ? el('span', { textContent: t('dev.is_paired') })
    : button(t(label), () => pair(device), { 'aria-label': `${t(label)}: ${device.name}` });
}
const changeDevice = (key, change) => save((c) => {
  const d = c.devices.find((x) => keyOf(x) === key);
  if (d) change(d);
});

let rating = null; // { key, change, back }
/** Another bitrate or kind of file: first ask what happens to the music that is there. */
function askConvert(key, title, change, back) {
  rating = { key, change, back };
  $('rate-title').textContent = title;
  const next = structuredClone(cfg);
  change(next.devices.find((d) => keyOf(d) === key));
  showRoom($('rate-room'), next, [key]);
  $('rate').showModal();
}
function openRate(key, select) {
  const rate = Number(select.value);
  $('rate-text').textContent = t('rate.text');
  $('rate-new').hidden = false;
  askConvert(key, t('rate.title', { device: nameOf(deviceOf(key)), rate }), (d) => { d.bitrate = rate; }, (d) => { select.value = inRates(d.bitrate); });
}
/** Music of both kinds on one device is of no use: a player that needs MP3 plays nothing else. */
function openKind(key, select) {
  const mp3 = select.value === 'mp3';
  $('rate-text').textContent = t('kind.text');
  $('rate-new').hidden = true;
  askConvert(key, t(mp3 ? 'kind.to_mp3' : 'kind.to_m4a', { device: nameOf(deviceOf(key)) }), (d) => { d.mp3 = mp3; }, (d) => { select.value = d.mp3 ? 'mp3' : 'm4a'; });
}
async function setRate(onlyNew) {
  const { key, change } = rating;
  await changeDevice(key, (d) => { change(d); d.only_new = onlyNew; });
  $('rate').close();
}
function deviceCard(dev, on) {
  const key = keyOf(dev);
  const check = (field, label) => {
    const input = el('input', { type: 'checkbox', checked: dev[field] });
    input.onchange = async () => {
      const now = input.checked;
      if (!await changeDevice(key, (d) => { d[field] = now; })) input.checked = !now;
    };
    return el('label', { className: 'ds-check' }, input, el('span', { textContent: t(label) }));
  };
  const rate = el('select', { className: 'ds-select' }, ...RATES.map((r) => el('option', {
    value: String(r), textContent: t(r !== 320 ? 'rate.kbps' : dev.mp3 ? 'rate.best' : 'rate.original', { rate: r }),
  })));
  rate.value = inRates(dev.bitrate);
  rate.onchange = () => openRate(key, rate);
  const kind = el('select', { className: 'ds-select' }, ...['m4a', 'mp3'].map((k) => el('option', { value: k, textContent: t(`kind.${k}`) })));
  kind.value = dev.mp3 ? 'mp3' : 'm4a';
  kind.onchange = () => openKind(key, kind);
  const switches = [check('enabled', 'dev.use'), check('auto_sync', 'dev.auto_sync')];
  if (dev.kind !== 'mtp') switches.push(check('auto_eject', 'dev.auto_eject'));
  const end = [];
  if (on && dev.kind === 'mtp') end.push(el('p', { className: 'ds-hint', textContent: t('eject.watch') }));
  if (on && !leaving(dev)) {
    end.push(ejectLine(dev));
  }
  const bar = el('progress', { hidden: true, 'aria-label': `${t('dev.copying')}: ${nameOf(dev)}` });
  bar.dataset.device = key;
  const doing = el('p', { className: 'doing', hidden: true });
  doing.dataset.device = key;
  const stands = el('div', { className: 'stands', role: 'status' });
  stands.dataset.device = key;
  // After "Eject" where the button was, so in sight.
  if (leaving(dev)) end.push(stands);
  const roomHere = el('div', { className: 'room' });
  roomHere.dataset.device = key;
  const alias = el('input', { className: 'ds-input', type: 'text', autocomplete: 'off', spellcheck: false, maxLength: 60, value: dev.alias || '', placeholder: dev.name, 'aria-label': `${t('dev.alias')}: ${dev.name}` });
  alias.oninput = () => { naming = true; };
  alias.onblur = () => { naming = false; };
  alias.onchange = async () => {
    naming = false;
    const now = alias.value.trim();
    if (!await changeDevice(key, (d) => { d.alias = now; })) alias.value = dev.alias || '';
    else { renderRules(); await refresh(); }
  };
  return el('div', { className: 'ds-card' },
    el('div', { className: 'line' },
      el('div', { className: 'grow' }, el('h3', { className: 'name', textContent: nameOf(dev) }),
        el('div', { className: 'ds-hint', textContent: dev.alias ? t('dev.alias_how', { kind: kindName(dev.kind), name: dev.name }) : kindName(dev.kind) })),
      connectedMark(on),
      button(t('dev.unpair'), async () => {
        await save((c) => { c.devices = c.devices.filter((d) => keyOf(d) !== key); });
        await refresh();
        $('find').focus();
      }, { 'aria-label': `${t('dev.unpair')}: ${nameOf(dev)}` })),
    ...(leaving(dev) ? [] : [stands]),
    el('label', { className: 'ds-field short' }, el('span', { className: 'ds-label', textContent: t('dev.alias') }), alias),
    el('label', { className: 'ds-field short' }, el('span', { className: 'ds-label', textContent: t('rules.bitrate') }), rate),
    el('label', { className: 'ds-field short' }, el('span', { className: 'ds-label', textContent: t('kind.label') }), kind),
    ...switches, roomHere, doing, bar, ...end);
}
/** A watch is not ejected, only let go. */
const ejectText = (dev, key, values) => t(dev.kind === 'mtp' ? `${key}_watch` : key, values);
const ejectLine = (dev) => el('div', { className: 'line gap' }, button(ejectText(dev, 'eject.do'),
  (e) => busy(e.target, 'eject.busy', () => eject(keyOf(dev), false)), { 'aria-label': `${ejectText(dev, 'eject.do')}: ${nameOf(dev)}` }));
let ejecting = null;
async function eject(key, stop) {
  try {
    // Meanwhile the device itself says that the cable has to stay.
    const done = invoke('eject_device', { device: key, stop });
    setTimeout(refresh, 200);
    await done;
    problem('');
  } catch (e) {
    if (String(e) !== 'dev.sync_busy') { problem(t(String(e))); } else {
      ejecting = key;
      const dev = deviceOf(key);
      $('eject-title').textContent = ejectText(dev, 'eject.title', { name: nameOf(dev) });
      $('eject-stop').textContent = ejectText(dev, 'eject.stop');
      $('eject').showModal();
    }
  }
  await refresh();
}
/** How far the copying is, at the top and at the device itself. */
function renderBars() {
  const { device, done, of, running, progress } = status.sync;
  for (const text of document.querySelectorAll('#paired .doing')) {
    text.hidden = !(running && text.dataset.device === device);
    if (!text.hidden) setText(text, t('job.sync', { text: progress }));
  }
  for (const bar of [$('job-bar'), ...document.querySelectorAll('#paired progress[data-device]')]) {
    bar.hidden = !(running && of > 0 && (bar.id === 'job-bar' || bar.dataset.device === device));
    if (!bar.hidden) { bar.max = of; bar.value = done; }
  }
}
let drawn = '';
let naming = false; // the user types a name for a device
function renderDevices() {
  // Drawn again only after a change, so that a button keeps the focus.
  const now = JSON.stringify([cfg.devices, cfg.language, status.volumes.map((v) => [v.name, v.uuid]),
    status.watch, status.watch_error, status.paired.map((p) => p.connected), cfg.devices.map(leaving)]);
  if (now === drawn || naming) { renderRooms(); renderBars(); return; }
  drawn = now;
  const focus = $('paired').contains(document.activeElement) ? document.activeElement.getAttribute('aria-label') : null;
  const hint = (key) => el('p', { className: 'ds-hint', textContent: t(key) });
  $('paired').replaceChildren(...(cfg.devices.length
    ? cfg.devices.map((dev, i) => deviceCard(dev, Boolean(status.paired[i] && status.paired[i].connected)))
    : [hint('dev.none')]));
  if (focus) [...$('paired').querySelectorAll('[aria-label]')].filter((n) => n.getAttribute('aria-label') === focus).slice(0, 1).forEach((n) => n.focus());
  $('disks').replaceChildren(...(status.volumes.length ? status.volumes.map((v) => row(v.name, free(v.free),
    pairButton({ kind: 'mass', name: v.name, uuid: v.uuid, serial: '' }, 'dev.pair_player'))) : [hint('dev.no_disk')]));
  const w = status.watch;
  $('watches').replaceChildren(w
    ? row(w.label, w.free === null ? '' : free(w.free),
      pairButton({ kind: 'mtp', name: w.label, uuid: '', serial: w.serial }, 'dev.pair_watch'))
    : hint(status.watch_error || 'dev.no_watch'));
  renderRooms();
  renderBars();
}
function findDevices() {
  return busy($('find'), 'dev.finding', async () => { await ask('find_devices'); await refresh(); });
}

// ---------- Folders ----------

let folder = null;
let onFolder = null;
async function showFolder(path) {
  const answer = await ask('list_folders', { path });
  if (!answer) return;
  folder = answer;
  $('folder-path').textContent = folder.path;
  $('folder-up').disabled = !folder.parent;
  $('folder-list').replaceChildren(...(folder.folders.length ? folder.folders.map((f) => el('li', {},
    button('', () => showFolder(f.path), {
      className: 'ds-btn folder',
      'aria-label': t('folder.open', { name: f.name }),
      textContent: f.tracks ? `${f.name} · ${t('lists.tracks', { count: f.tracks })}` : f.name,
    }))) : [el('li', { className: 'ds-hint', textContent: t('folder.none') })]));
}
async function chooseFolder(start, callback) {
  onFolder = callback;
  await showFolder(start);
  $('folder').showModal();
}

// ---------- Settings and status ----------

const SWITCHES = ['live', 'paused', 'prune_rip', 'check_updates'];
function renderSettings() {
  if (document.activeElement !== $('base')) $('base').value = cfg.rip_base;
  $('language').value = cfg.language;
  $('theme').value = cfg.theme;
  if (['light', 'dark'].includes(cfg.theme)) document.documentElement.dataset.theme = cfg.theme;
  else delete document.documentElement.dataset.theme;
  SWITCHES.forEach((name) => { $(name).checked = cfg[name]; });
  $('downloads').value = Math.min(10, Math.max(1, cfg.downloads));
  const every = Math.max(5, cfg.look_every);
  const choices = [...new Set([5, 10, 15, 30, 60, 180, every])].sort((a, b) => a - b);
  $('look_every').replaceChildren(...choices.map((m) => el('option', { value: m, selected: m === every,
    textContent: m === 60 ? t('set.every_hour') : m % 60 ? t('set.every_minutes', { count: m }) : t('set.every_hours', { count: m / 60 }) })));
}
/** What the system has, which the user can also change outside OffSync. */
async function renderStartup() {
  const on = await ask('get_startup');
  if (on !== undefined) $('startup').checked = on;
}
/** The core calls this when the window closes for the first time while OffSync goes on. */
function sayBackground() {
  document.querySelectorAll('dialog[open]').forEach((d) => d.close());
  $('background').showModal();
}
async function renderVersions() {
  const list = await ask('versions') || [];
  $('versions').replaceChildren(...list.map((v) => el('li', { textContent: `${v.name} ${v.version}` })));
  const own = list.find((v) => v.name === 'OffSync');
  if (own) $('to-source').textContent = `OffSync ${own.version}`;
}

let changes = [];
const changeList = (one) => el('ul', {}, ...one[cfg.language].map((line) => el('li', { textContent: line })));
/** What is new in the version that runs, and in the ones before it. */
function renderChanges() {
  const [now, ...before] = changes;
  $('changes').hidden = !now;
  if (!now) return;
  $('changes').firstChild.textContent = t('changes.now', { version: now.version });
  $('changes').lastChild.replaceChildren(changeList(now),
    ...before.flatMap((one) => [el('h2', { className: 'ds-section-title', textContent: `${one.version} (${one.date})` }), changeList(one)]));
}

const freshText = ({ offsync, downloader }) => [offsync && t('update.there', { version: offsync }),
  downloader && t('update.there_downloader', { version: downloader })].filter(Boolean).join(' ');
/** On every page: there is a new version, and the button to take it. */
function renderFresh() {
  const text = !updating && status ? freshText(status.fresh) : '';
  $('update').hidden = !text;
  const key = text && JSON.stringify([cfg.language, status.fresh]);
  if ($('fresh').dataset.text === key) return;
  $('fresh').dataset.text = key;
  tell($('fresh'), 'info', text);
  if (text) $('fresh').lastChild.append(button(t('set.update'), runUpdate));
  const { offsync, changes: news } = text ? status.fresh : {};
  $('changes-new').hidden = !offsync || !news[cfg.language].length;
  if ($('changes-new').hidden) return;
  $('changes-new').firstChild.textContent = t('changes.new', { version: offsync });
  $('changes-new').lastChild.replaceChildren(changeList(news));
}

/** Songs and episodes come in beside each other, with one button. */
const downloading = () => status.download.running || status.podcast.running;
function setText(node, text) { if (node.textContent !== text) node.textContent = text; }
let wasSignedIn = false;
let refreshing = false;
async function refresh() {
  if (refreshing) return;
  refreshing = true;
  // The first answer waits for the keychain, and so for the user when macOS asks for the password.
  const waits = status ? 0 : setTimeout(() => tell($('keychain-waits'), 'warning', t('keychain.waits')), 3000);
  try { status = await invoke('get_status'); } catch { return; } finally { refreshing = false; clearTimeout(waits); }
  $('keychain-waits').hidden = true;
  if (status.revision !== cfg.revision) {
    // Changed elsewhere, for example paused at the icon.
    const now = await ask('get_config');
    if (now && now.revision !== cfg.revision) { cfg = now; renderSettings(); }
  }
  const { sync, link } = status;
  $('job-link').hidden = !link.running;
  setText($('job-link'), t('job.link', { text: link.progress }));
  for (const name of ['download', 'podcast', 'sync']) {
    $(`job-${name}`).hidden = !status[name].running;
    setText($(`job-${name}`), t(`job.${name}`, { text: status[name].progress }));
  }
  setText($('download'), t(downloading() ? 'act.stop_download' : 'act.download'));
  setText($('sync'), t(sync.running ? 'act.stop_sync' : 'act.sync'));
  renderQueue();
  setText($('latest'), status.latest || t('app.ready'));
  markViews();
  renderFresh();
  setText($('log-text'), status.log.join('\n') || t('log.empty'));
  $('login-light').className = `ds-light ds-light--${status.signed_in ? 'ok' : 'warn'}`;
  setText($('login-text'), t(status.signed_in ? 'login.in' : 'login.no'));
  $('login').hidden = status.signed_in;
  $('login-hint').hidden = status.signed_in;
  $('logout').hidden = !status.signed_in;
  $('fetch').hidden = !status.signed_in;
  if (status.signed_in && !wasSignedIn) fetchPlaylists();
  if (!status.signed_in && wasSignedIn) { remote = []; fetched = null; remoteNote = null; renderRemote(); }
  wasSignedIn = status.signed_in;
  renderDevices();
  renderRules();
  renderLinks();
  measureAll();
}

function renderAll() {
  document.documentElement.lang = cfg.language;
  document.querySelectorAll('[data-t]').forEach((n) => { n.textContent = t(n.dataset.t); });
  document.querySelectorAll('[data-t-label]').forEach((n) => { n.setAttribute('aria-label', t(n.dataset.tLabel)); });
  $('find').textContent = t('dev.find');
  $('update').textContent = t('set.update');
  $('check').textContent = t('set.check');
  showView();
  renderSettings();
  renderRules();
  renderStorage();
  renderRemote();
  renderLinks();
  renderChanges();
}

const toggle = (name) => async () => {
  if (status && (name === 'download' ? downloading() : status[name].running)) await ask('stop', { task: name });
  else await ask('start', { task: name });
  await refresh();
};
$('download').onclick = toggle('download');
$('sync').onclick = toggle('sync');
$('login').onclick = () => ask('open_login');
$('logout').onclick = () => busy($('logout'), '', async () => { await ask('logout'); await refresh(); });
$('fetch').onclick = fetchPlaylists;
$('search').oninput = renderRemote;
$('find').onclick = findDevices;
$('startup').onchange = async () => {
  const on = await ask('set_startup', { on: $('startup').checked });
  $('startup').checked = on === undefined ? await invoke('get_startup') : on;
};
$('background-close').onclick = () => invoke('close_window');
$('background-quit').onclick = () => invoke('quit');
$('quit').onclick = () => invoke('quit');
$('to-maker').onclick = () => ask('open_about', { page: 'maker' });
$('to-source').onclick = () => ask('open_about', { page: 'source' });
$('rule-new').onclick = () => openRule(null, false);
$('podcast-new').onclick = () => openRule(null, true);
$('podcast-go').onclick = findPodcasts;
$('podcast-text').onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); findPodcasts(); } };
$('podcast-keep').onchange = () => ruleChanged();
$('rule-form').onsubmit = saveRule;
$('from-list').onchange = $('from-folder').onchange = () => {
  [picked, pickedBefore] = [pickedBefore, picked];
  renderSource();
  renderRemote();
  ruleChanged();
};
$('source-browse').onclick = () => chooseFolder(picked && picked.path ? picked.path : '~/Music', (path) => {
  const title = path.split('/').filter(Boolean).pop() || path;
  picked = { id: `folder:${path}`, title, path };
  renderSource();
  ruleChanged();
});
$('rule-cancel').onclick = () => $('rule').close();
$('remove-form').onsubmit = removeRule;
$('remove-cancel').onclick = () => $('remove').close();
$('remove-keep').onclick = keepFiles;
$('eject-cancel').onclick = () => $('eject').close();
// The device itself says how it goes on.
$('eject-stop').onclick = () => { $('eject').close(); eject(ejecting, true); };
$('rate-all').onclick = () => setRate(false);
$('rate-new').onclick = () => setRate(true);
$('rate-cancel').onclick = () => $('rate').close();
// Also after Escape: the choice goes back to what is saved.
$('rate').onclose = () => {
  const dev = deviceOf(rating.key);
  if (dev) rating.back(dev);
};
/** Take over a sign-in from Chrome. When macOS does not allow it, say where the user can. */
const fromChrome = (node, command) => busy(node, '', async () => {
  const taken = await ask(command);
  await refresh();
  if (taken === 'blocked') $('blocked').showModal();
});
$('chrome').onclick = () => fromChrome($('chrome'), 'import_chrome');
$('blocked-open').onclick = () => ask('open_chrome_access');
$('blocked-close').onclick = () => $('blocked').close();
const sayUpdate = (notes) => $('update-note').replaceChildren(...notes.map((n) => el('p', { textContent: n })));
$('check').onclick = () => busy($('check'), 'set.checking', async () => {
  const found = await ask('check_update');
  if (!found) return;
  await refresh();
  sayUpdate([freshText(found) || t(found.known ? 'update.none' : 'update.unknown')]);
});
let updating = false;
async function runUpdate() {
  if (updating) return;
  updating = true;
  location.hash = 'updates';
  renderFresh();
  sayUpdate([t('set.updating')]);
  $('check').disabled = true;
  try { sayUpdate(await ask('update') || []); } finally { updating = false; $('check').disabled = false; }
  await renderVersions();
  await refresh();
}
$('update').onclick = runUpdate;
$('base-form').onsubmit = async (e) => {
  e.preventDefault();
  const path = $('base').value.trim();
  if (path) await save((c) => { c.rip_base = path; });
  $('base').value = cfg.rip_base;
};
$('base-browse').onclick = () => chooseFolder(cfg.rip_base, async (path) => {
  if (await save((c) => { c.rip_base = path; })) $('base').value = path;
});
SWITCHES.forEach((name) => {
  $(name).onchange = async () => {
    const on = $(name).checked;
    if (!await save((c) => { c[name] = on; })) $(name).checked = !on;
  };
});
$('downloads').append(...Array.from({ length: 10 }, (_, i) => el('option', { value: i + 1, textContent: i + 1 })));
$('downloads').onchange = async () => {
  if (!await save((c) => { c.downloads = Number($('downloads').value); })) renderSettings();
};
$('look_every').onchange = async () => {
  if (!await save((c) => { c.look_every = Number($('look_every').value); })) renderSettings();
};
$('theme').onchange = async () => { await save((c) => { c.theme = $('theme').value; }); renderSettings(); };
$('language').onchange = async () => {
  if (await save((c) => { c.language = $('language').value; })) { renderAll(); await refresh(); }
};
$('folder-up').onclick = () => showFolder(folder.parent);
$('folder-close').onclick = () => $('folder').close();
$('folder-use').onclick = () => { $('folder').close(); onFolder(folder.path); };
$('folder-system').onclick = async () => {
  const picked = await ask('pick_folder', { start: folder.path });
  if (picked) await showFolder(picked);
};
window.onhashchange = () => { showView(); $('main').focus(); window.scrollTo(0, 0); };

async function init() {
  icons = await import('./ds/icons.js');
  const read = async (lang) => { texts[lang] = await (await fetch(`i18n/${lang}.json`)).json(); };
  const readChanges = async () => { changes = await (await fetch('changes.json')).json(); };
  await Promise.all([read('nl'), read('en'), readChanges()]);
  cfg = await invoke('get_config');
  renderAll();
  await refresh();
  setInterval(refresh, 2000);
  renderVersions();
}
window.addEventListener('DOMContentLoaded', init);
