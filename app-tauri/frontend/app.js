'use strict';
const invoke = window.__TAURI__.core.invoke;
const $ = (id) => document.getElementById(id);
const VIEWS = ['playlists', 'devices', 'settings', 'log'];
const RATES = [128, 192, 256]; // 256 is the download as it is

const texts = {};
let cfg = null;
let status = null;
let remote = [];
let remoteNote = null; // a key of the catalogue, or a message from the core
let fetching = false;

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

function problem(message) {
  $('problem').textContent = message || '';
  $('problem').hidden = !message;
}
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
async function save(change) {
  const next = structuredClone(cfg);
  change(next);
  const saved = await ask('set_config', { cfg: next });
  if (saved) cfg = saved;
  return Boolean(saved);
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
  return VIEWS.includes(wanted) ? wanted : VIEWS[0];
}
let looked = false;
function showView() {
  const now = view();
  VIEWS.forEach((v) => { $(v).hidden = v !== now; });
  document.querySelectorAll('.ds-destinations a').forEach((a) => {
    if (a.hash === `#${now}`) a.setAttribute('aria-current', 'page');
    else a.removeAttribute('aria-current');
  });
  $('title').textContent = t(`nav.${now}`);
  if (now === 'devices' && !looked) { looked = true; findDevices(); }
}

// ---------- Playlists ----------

function rateOptions(select, withDefault) {
  const options = RATES.map((r) => el('option', {
    value: String(r),
    textContent: r === 256 ? t('rate.original') : t('rate.kbps', { rate: r }),
  }));
  if (withDefault) options.unshift(el('option', { value: '0', textContent: t('rules.device_default') }));
  select.replaceChildren(...options);
}
const inRates = (rate) => String(RATES.find((r) => rate <= r) || 256);

function setRule(id, change) {
  return save((c) => { const r = c.playlists.find((p) => p.id === id); if (r) change(r); });
}

function ruleCard(rule) {
  const check = (field, label) => {
    const input = el('input', { type: 'checkbox', checked: rule[field] });
    input.onchange = async () => {
      const on = input.checked;
      if (!await setRule(rule.id, (r) => { r[field] = on; })) input.checked = !on;
    };
    return el('label', { className: 'ds-check' }, input, el('span', { textContent: t(label) }));
  };
  const field = (name, label) => {
    const input = el('input', { type: 'text', className: 'ds-input', value: rule[name], autocomplete: 'off', required: true });
    return [input, el('label', { className: 'ds-field' }, el('span', { className: 'ds-label', textContent: t(label) }), input)];
  };
  const [dest, destField] = field('dest_dir', 'rules.dest');
  const [garmin, garminField] = field('garmin_dir', 'rules.garmin_dir');
  const rate = el('select', { className: 'ds-select' });
  rateOptions(rate, true);
  rate.value = rule.bitrate ? inRates(rule.bitrate) : '0';
  rate.onchange = () => setRule(rule.id, (r) => { r.bitrate = Number(rate.value); });
  const saved = el('span', { className: 'ds-hint', role: 'status' });
  const where = el('span', { className: 'ds-hint grow name', textContent: rule.source_dir || rule.rip_dir });
  const browse = button(t('act.browse'), () => chooseFolder(rule.source_dir || cfg.rip_base, async (path) => {
    if (await setRule(rule.id, (r) => { r.source_dir = path; })) where.textContent = path;
  }), { 'aria-label': `${t('act.browse')} ${t('rules.source')}` });
  const form = el('form', { className: 'fields' },
    el('div', { className: 'ds-form-row' }, destField, garminField),
    el('div', { className: 'line' }, el('button', { type: 'submit', className: 'ds-btn', textContent: t('act.save') }), saved),
    el('label', { className: 'ds-field short' }, el('span', { className: 'ds-label', textContent: t('rules.bitrate') }), rate),
    el('div', { className: 'line' }, el('span', { className: 'ds-label', textContent: t('rules.source') }), where, browse));
  form.onsubmit = async (e) => {
    e.preventDefault();
    const ok = await setRule(rule.id, (r) => { r.dest_dir = dest.value.trim(); r.garmin_dir = garmin.value.trim(); });
    saved.textContent = ok ? t('act.saved') : '';
  };
  form.oninput = () => { saved.textContent = ''; };
  return el('div', { className: 'ds-card' },
    el('h3', { className: 'name', textContent: rule.name }),
    el('div', { className: 'line' }, check('to_shokz', 'rules.shokz'), check('to_garmin', 'rules.garmin')),
    el('details', { className: 'ds-collapsible' }, el('summary', { textContent: t('rules.folders') }), form));
}
function renderRules() {
  $('rules-none').hidden = cfg.playlists.length > 0;
  $('rules').replaceChildren(...cfg.playlists.map(ruleCard));
}

const chosen = (id) => cfg.playlists.some((r) => r.id === id);
function renderRemote() {
  const query = $('search').value.trim().toLowerCase();
  const shown = remote.filter((p) => p.title.toLowerCase().includes(query));
  $('remote-tools').hidden = remote.length === 0;
  $('remote-count').textContent = t('lists.count',
    { shown: shown.length, all: remote.length, chosen: remote.filter((p) => chosen(p.id)).length });
  const note = remoteNote || (remote.length === 0 ? 'lists.empty' : shown.length === 0 ? 'lists.no_match' : '');
  $('remote-note').textContent = note ? t(note) : '';
  $('remote').replaceChildren(...shown.map((p) => {
    const input = el('input', { type: 'checkbox', checked: chosen(p.id) });
    input.onchange = async () => {
      const on = input.checked;
      const folder = p.title.replace(/[/\\:*?"<>|]/g, '-').trim();
      const ok = await save((c) => {
        c.playlists = c.playlists.filter((r) => r.id !== p.id);
        if (on) {
          c.playlists.push({ name: p.title, id: p.id, rip_dir: folder, dest_dir: folder, garmin_dir: folder });
        }
      });
      if (!ok) { input.checked = !on; return; }
      renderRules();
      $('remote-count').textContent = t('lists.count',
        { shown: shown.length, all: remote.length, chosen: remote.filter((x) => chosen(x.id)).length });
    };
    const count = p.count ? ` · ${t('lists.tracks', { count: p.count })}` : '';
    return el('li', {}, el('label', { className: 'ds-check' }, input,
      el('span', {}, p.title, el('span', { className: 'ds-hint', textContent: count }))));
  }));
}
async function fetchPlaylists() {
  if (fetching) return;
  fetching = true;
  remoteNote = 'lists.fetching';
  renderRemote();
  try {
    remote = await invoke('fetch_playlists');
    remoteNote = null;
  } catch (e) {
    remoteNote = String(e);
  }
  fetching = false;
  renderRemote();
}

// ---------- Devices ----------

const kindName = (kind) => t(kind === 'mtp' ? 'dev.watch' : 'dev.player');
const gigabytes = (bytes) => t('dev.free', {
  gb: new Intl.NumberFormat(cfg.language, { maximumFractionDigits: 1 }).format(bytes / 1e9),
});
function row(name, detail, ...end) {
  return el('div', { className: 'ds-card line' },
    el('div', { className: 'grow' }, el('div', { className: 'name', textContent: name }),
      el('div', { className: 'ds-hint', textContent: detail })), ...end);
}
async function pair(device) {
  await save((c) => {
    c.devices = c.devices.filter((d) => d.kind !== device.kind);
    c.devices.push({ enabled: true, ...device });
  });
  await refresh();
}
function pairButton(device, label) {
  const same = cfg.devices.some((d) => d.kind === device.kind
    && (device.kind === 'mtp' ? d.serial === device.serial : d.uuid === device.uuid && d.name === device.name));
  return same ? el('span', { textContent: t('dev.is_paired') })
    : button(t(label), () => pair(device), { 'aria-label': `${t(label)}: ${device.name}` });
}
let drawn = '';
function renderDevices() {
  // Drawn again only after a change, so that a button keeps the focus.
  const now = JSON.stringify([cfg.devices, cfg.language, status.volumes, status.watch, status.watch_error, status.connected]);
  if (now === drawn) return;
  drawn = now;
  const hint = (key) => el('p', { className: 'ds-hint', textContent: t(key) });
  $('paired').replaceChildren(...(cfg.devices.length ? cfg.devices.map((dev, i) => {
    const on = Boolean(status.connected[i]);
    const input = el('input', { type: 'checkbox', checked: dev.enabled });
    input.onchange = () => save((c) => { c.devices[i].enabled = input.checked; });
    return row(dev.name, kindName(dev.kind),
      el('span', {}, el('span', { className: `ds-light ds-light--${on ? 'ok' : 'neutral'}`, 'aria-hidden': 'true' }),
        t(on ? 'dev.connected' : 'dev.absent')),
      el('label', { className: 'ds-check' }, input, el('span', { textContent: t('dev.use') })));
  }) : [hint('dev.none')]));
  $('disks').replaceChildren(...(status.volumes.length ? status.volumes.map((v) => row(v.name, gigabytes(v.free),
    pairButton({ kind: 'mass', name: v.name, uuid: v.uuid, serial: '' }, 'dev.pair_player'))) : [hint('dev.no_disk')]));
  const w = status.watch;
  $('watches').replaceChildren(w
    ? row(w.label, w.free === null ? '' : gigabytes(w.free),
      pairButton({ kind: 'mtp', name: w.label, uuid: '', serial: w.serial }, 'dev.pair_watch'))
    : hint(status.watch_error || 'dev.no_watch'));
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

const SWITCHES = ['daily_rip', 'paused', 'auto_eject', 'prune_rip'];
function renderSettings() {
  $('base').value = cfg.rip_base;
  $('language').value = cfg.language;
  SWITCHES.forEach((name) => { $(name).checked = cfg[name]; });
  ['bitrate_shokz', 'bitrate_garmin'].forEach((name) => {
    rateOptions($(name), false);
    $(name).value = inRates(cfg[name]);
  });
}
async function renderVersions() {
  const list = await ask('versions') || [];
  $('versions').replaceChildren(...list.map((v) => el('li', { textContent: `${v.name} ${v.version}` })));
}

function setText(node, text) { if (node.textContent !== text) node.textContent = text; }
let wasSignedIn = false;
let refreshing = false;
async function refresh() {
  if (refreshing) return;
  refreshing = true;
  try { status = await invoke('get_status'); } catch { return; } finally { refreshing = false; }
  const { download, sync } = status;
  for (const [name, job] of [['download', download], ['sync', sync]]) {
    $(`job-${name}`).hidden = !job.running;
    setText($(`job-${name}`), t(`job.${name}`, { text: job.progress }));
    setText($(name), t(job.running ? `act.stop_${name}` : `act.${name}`));
  }
  setText($('latest'), status.log.length ? status.log[status.log.length - 1] : t('app.ready'));
  setText($('log-text'), status.log.join('\n') || t('log.empty'));
  $('login-light').className = `ds-light ds-light--${status.signed_in ? 'ok' : 'warn'}`;
  setText($('login-text'), t(status.signed_in ? 'login.in' : 'login.no'));
  $('login').hidden = status.signed_in;
  $('login-hint').hidden = status.signed_in;
  $('logout').hidden = !status.signed_in;
  $('fetch').hidden = !status.signed_in;
  if (status.signed_in && !wasSignedIn) fetchPlaylists();
  if (!status.signed_in && wasSignedIn) { remote = []; remoteNote = null; renderRemote(); }
  wasSignedIn = status.signed_in;
  renderDevices();
}

function renderAll() {
  document.documentElement.lang = cfg.language;
  document.querySelectorAll('[data-t]').forEach((n) => { n.textContent = t(n.dataset.t); });
  document.querySelectorAll('[data-t-label]').forEach((n) => { n.setAttribute('aria-label', t(n.dataset.tLabel)); });
  $('find').textContent = t('dev.find');
  $('update').textContent = t('set.update');
  showView();
  renderSettings();
  renderRules();
  renderRemote();
}

const toggle = (name) => async () => {
  if (status && status[name].running) await ask('stop', { task: name });
  else await ask('start', { task: name });
  await refresh();
};
$('download').onclick = toggle('download');
$('sync').onclick = toggle('sync');
$('preview').onclick = async () => { await ask('start', { task: 'preview' }); await refresh(); };
$('login').onclick = () => ask('open_login');
$('logout').onclick = () => busy($('logout'), '', async () => { await ask('logout'); await refresh(); });
$('fetch').onclick = fetchPlaylists;
$('search').oninput = renderRemote;
$('find').onclick = findDevices;
$('chrome').onclick = () => busy($('chrome'), '', async () => { await ask('import_chrome'); await refresh(); });
$('update').onclick = () => busy($('update'), 'set.updating', async () => {
  const notes = await ask('check_updates') || [];
  $('update-note').replaceChildren(...notes.map((n) => el('p', { textContent: n })));
  await renderVersions();
});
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
['bitrate_shokz', 'bitrate_garmin'].forEach((name) => {
  $(name).onchange = () => save((c) => { c[name] = Number($(name).value); });
});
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
  const read = async (lang) => { texts[lang] = await (await fetch(`i18n/${lang}.json`)).json(); };
  await Promise.all([read('nl'), read('en')]);
  cfg = await invoke('get_config');
  renderAll();
  await refresh();
  setInterval(refresh, 2000);
  renderVersions();
}
init();
