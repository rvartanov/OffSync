'use strict';
// Playlists between music services. Uses the helpers of app.js.
/* global $, cfg, status, t, el, tell, callout, button, problem, setText, ask, save, store, busy, refresh, invoke, structuredClone */

const serviceName = (service) => t(`service.${service}`);
const otherService = (service) => (service === 'apple' ? 'youtube' : 'apple');
const linkOf = (id) => cfg.links.find((l) => l.id === id);
const countOf = (id) => (status && status.links[id]) || { found: 0, other: 0, open: 0, missing: 0, skipped: 0 };
const songText = (s) => [s.title, s.artist].filter(Boolean).join(' – ');
function songDetail(s) {
  const time = s.seconds ? `${Math.floor(s.seconds / 60)}:${String(s.seconds % 60).padStart(2, '0')}` : '';
  return [s.album, time].filter(Boolean).join(' · ');
}
const say = (node, message) => tell(node, 'danger', message);
const changeLink = (id, change) => save((c) => {
  const link = c.links.find((l) => l.id === id);
  if (link) change(link);
});

// ---------- Rules ----------

function linkCard(link) {
  const name = `${serviceName(link.source.service)}: ${link.source.name} → ${serviceName(link.target.service)}: ${link.target.name}`;
  const label = (key) => ({ 'aria-label': `${t(key)}: ${name}` });
  const count = countOf(link.id);
  const failed = count.open + count.missing;
  const check = (field, key) => {
    const input = el('input', { type: 'checkbox', checked: link[field] });
    input.onchange = async () => {
      const now = input.checked;
      if (!await changeLink(link.id, (l) => { l[field] = now; })) input.checked = !now;
    };
    return el('label', { className: 'ds-check' }, input, el('span', { textContent: t(key) }));
  };
  const broken = status ? status.broken.find((b) => b.id === link.id) : null;
  const card = el('div', { className: 'ds-card' }, el('h3', { className: 'name', textContent: name }),
    ...(broken ? [callout('danger', t('link.why', { why: broken.why }), t('rule.not_now'))] : []),
    el('p', { className: 'ds-hint', textContent: t('link.counts', { ...count, failed }) }));
  const work = el('div', { className: 'link-work' }, el('progress', { hidden: true, 'aria-label': `${t('link.progress')}: ${name}` }),
    el('p', { className: 'ds-hint', hidden: true }));
  work.dataset.link = link.id;
  card.append(work);
  if (cfg.paused || !cfg.live) card.append(el('p', { className: 'ds-hint', textContent: t('link.paused') }));
  if (failed) card.append(failures(link, failed, 'fail'));
  if (count.other) card.append(failures(link, count.other, 'other'));
  const update = button(t('link.update'), () => runLink(link.id), label('link.update'));
  update.dataset.update = link.id;
  card.append(check('enabled', 'link.on'), check('remove', 'link.remove'));
  card.append(el('div', { className: 'line' },
    button(t('link.songs'), () => openSongs(link.id), label('link.songs')),
    update,
    button(t('act.remove'), () => openUnlink(link), label('act.remove'))));
  return card;
}

/** What a rule is doing. Changed in place, so that a button keeps the focus. */
const pressed = new Set(); // asked by the user a moment ago, and not in the status yet
function linkWork(id) {
  const { link = {}, links_asked: asked = [], links_last: last = {} } = status || {};
  if (link.running && link.id === id) return { busy: true, text: link.progress, done: link.done, of: link.of };
  if (pressed.has(id) || asked.includes(id)) return { busy: true, text: t('link.waits') };
  return { busy: false, text: last[id] || '' };
}
function renderLinkWork() {
  for (const node of $('links').querySelectorAll('.link-work')) {
    const work = linkWork(node.dataset.link);
    const [bar, text] = node.children;
    bar.hidden = !work.busy;
    if (work.of) { bar.max = work.of; bar.value = work.done; } else bar.removeAttribute('value');
    text.hidden = !work.text;
    setText(text, work.text);
  }
  for (const node of $('links').querySelectorAll('[data-update]')) {
    const { busy: now } = linkWork(node.dataset.update);
    if (now) node.setAttribute('aria-disabled', 'true'); else node.removeAttribute('aria-disabled');
    setText(node, t(now ? 'link.busy_now' : 'link.update'));
    const name = node.closest('.ds-card').querySelector('.name').textContent;
    node.setAttribute('aria-label', `${t(now ? 'link.busy_now' : 'link.update')}: ${name}`);
  }
}

// ---------- What did not work, inside the rule itself ----------

const unfolded = new Set(); // the rules whose list is open
let waiting = {}; // for each rule the songs that did not work
const isOther = (m) => Boolean(m.other) && kindOf(m) === 'found';
const failedOf = (list) => list.filter((m) => isOther(m) || ['open', 'missing'].includes(kindOf(m)));
async function runLink(id, automatic = false) {
  if (!automatic) {
    if (linkWork(id).busy) return;
    pressed.add(id);
    renderLinkWork();
  }
  await ask('link_run', { id, automatic });
  await refresh();
  // Not longer than this, also when it is done already.
  setTimeout(() => { pressed.delete(id); renderLinkWork(); }, 1000);
}
/** After a choice OffSync goes on by itself; a few choices in a row go together. */
const later = {};
function runSoon(id) {
  clearTimeout(later[id]);
  later[id] = setTimeout(() => {
    if (status && status.link.running) runSoon(id);
    else if (linkOf(id)) runLink(id, true);
  }, 3000);
}
async function choose(id, m, pick) {
  await invoke('link_choose', { id, song: m.song.id, pick });
  runSoon(id);
}
function failure(link, m) {
  const label = (key) => ({ 'aria-label': `${t(key)}: ${songText(m.song)}` });
  const [offer] = m.offers;
  // Signed in there, OffSync itself looks further than the library.
  const apple = link.target.service === 'apple' && !(status && status.apple_in);
  const values = { offer: offer ? [songText(offer.song), songDetail(offer.song)].filter(Boolean).join(' · ') : '', service: serviceName(link.target.service) };
  if (isOther(m)) {
    const pick = [songText(m.pick), songDetail(m.pick)].filter(Boolean).join(' · ');
    return el('li', { className: 'ds-card' }, el('div', { className: 'name', textContent: songText(m.song) }),
      el('p', { className: 'ds-hint', textContent: t('other.used', { offer: pick }) }),
      el('div', { className: 'line' }, button(t('act.change'), () => { shownLink = link.id; openPick(m); }, label('act.change'))));
  }
  const why = m.pick ? 'fail.refused' : offer ? 'fail.other' : apple ? 'fail.library' : 'fail.missing';
  const buttons = [];
  if (!m.pick && offer) {
    buttons.push(button(t('fail.take'), async () => {
      try { await choose(link.id, m, offer.song); problem(''); } catch (e) { problem(t(String(e))); }
      await refresh();
      const summary = document.querySelector(`#links [data-link="${link.id}"] summary`);
      (summary || $('link-new')).focus();
    }, label('fail.take')));
  }
  if (apple && !m.pick) buttons.push(button(t('fail.open'), () => ask('open_apple_search', { text: [m.song.artist, m.song.title].filter(Boolean).join(' ') }), label('fail.open')));
  buttons.push(button(t('fail.choose'), () => { shownLink = link.id; openPick(m); }, label('fail.choose')));
  return el('li', { className: 'ds-card failed' }, el('div', { className: 'name ds-icon-item ds-icon-item--warning' }, icon('triangle-alert'), el('span', { textContent: songText(m.song) })),
    el('p', { className: 'ds-hint', textContent: t(why, values) }), el('div', { className: 'line' }, ...buttons));
}
function failures(link, count, kind) {
  const other = kind === 'other';
  const list = el('ul', { className: 'plain stack' }, ...(waiting[link.id] || []).filter((m) => isOther(m) === other).map((m) => failure(link, m)));
  const box = el('details', { open: unfolded.has(kind + link.id) },
    el('summary', {}, mark(other ? 'info' : 'warning', t(`${kind}.title`, { count }))), list);
  if (!other) box.dataset.link = link.id;
  box.ontoggle = () => { if (box.open) unfolded.add(kind + link.id); else unfolded.delete(kind + link.id); };
  return box;
}
let reading = 0;
async function readFailures() {
  const mine = ++reading;
  const now = {};
  for (const { id } of cfg.links) {
    const { open, missing, other } = countOf(id);
    if (open + missing + other) {
      try { now[id] = failedOf(await invoke('link_matches', { id })); } catch { now[id] = waiting[id] || []; }
    }
  }
  if (mine !== reading) return;
  waiting = now;
  drawLinks();
}
function drawLinks() {
  // A button that is pressed or has the focus stays where it is.
  const focus = document.activeElement && $('links').contains(document.activeElement)
    ? document.activeElement.getAttribute('aria-label') : null;
  $('links').replaceChildren(...cfg.links.map(linkCard));
  renderLinkWork();
  if (focus) {
    const same = [...$('links').querySelectorAll('[aria-label]')].find((n) => n.getAttribute('aria-label') === focus);
    if (same) same.focus();
  }
}

let drawnLinks = '';
function renderLinks() {
  const apple = !status || status.apple;
  tell($('links-mac'), 'info', apple ? '' : t('link.only_mac'));
  $('link-new').hidden = !apple;
  const inApple = Boolean(status && status.apple_in);
  $('apple-card').hidden = !status || !status.apple;
  $('apple-light').className = `ds-light ds-light--${inApple ? 'ok' : 'warn'}`;
  setText($('apple-text'), t(inApple ? 'apple.login_in' : 'apple.login_no'));
  ['apple-login', 'apple-chrome', 'apple-how', 'apple-hint'].forEach((id) => { $(id).hidden = inApple; });
  $('apple-logout').hidden = !inApple;
  $('link-stop').hidden = !(status && (status.link.running || (status.links_asked || []).length));
  renderLinkWork();
  // Drawn again only after a change, so that a button keeps the focus.
  const now = JSON.stringify([cfg.links, cfg.language, cfg.paused, cfg.live, status && [status.links, status.broken, status.apple_in]]);
  if (now === drawnLinks) return;
  drawnLinks = now;
  $('links-none').hidden = cfg.links.length > 0;
  drawLinks();
  readFailures();
  if ($('songs').open) loadSongs();
}

let unlinking = null;
function openUnlink(link) {
  unlinking = link.id;
  $('unlink-title').textContent = t('link.delete_title', { name: link.source.name });
  $('unlink').showModal();
}

// ---------- A new rule ----------

const lists = {}; // for each service its playlists
let loading = 0;
function renderLinkForm() {
  const from = $('link-service').value;
  const to = otherService(from);
  const option = (p) => el('option', { value: p.id, textContent: p.title });
  const source = $('link-source').value;
  const target = $('link-target').value;
  $('link-source').replaceChildren(el('option', { value: '', textContent: t('link.choose') }), ...(lists[from] || []).map(option));
  $('link-source').value = (lists[from] || []).some((p) => p.id === source) ? source : '';
  const chosen = (lists[from] || []).find((p) => p.id === $('link-source').value);
  $('link-to').textContent = `${t('link.to')} (${serviceName(to)})`;
  const own = (lists[to] || []).filter((p) => p.writable);
  $('link-target').replaceChildren(el('option', { value: '', textContent: t('link.to_new', { name: chosen ? chosen.title : '…' }) }), ...own.map(option));
  $('link-target').value = own.some((p) => p.id === target) ? target : '';
  $('link-library').hidden = to !== 'apple' || Boolean(status && status.apple_in);
  return chosen;
}
async function openLink() {
  say($('link-problem'), '');
  $('link-remove').checked = false;
  $('link-source').value = '';
  $('link-target').value = '';
  renderLinkForm();
  $('link').showModal();
  const mine = ++loading;
  $('link-note').textContent = t('link.loading');
  const wrong = [];
  await Promise.all(['apple', 'youtube'].map(async (service) => {
    try { lists[service] = await invoke('service_playlists', { service }); } catch (e) { lists[service] = []; wrong.push(t(String(e))); }
  }));
  if (mine !== loading) return;
  $('link-note').textContent = '';
  say($('link-problem'), wrong.join(' '));
  renderLinkForm();
}
async function saveLink(e) {
  e.preventDefault();
  const chosen = renderLinkForm();
  if (!chosen) { say($('link-problem'), t('link.choose')); return; }
  const from = $('link-service').value;
  const to = otherService(from);
  const target = (lists[to] || []).find((p) => p.id === $('link-target').value);
  const link = {
    id: '', enabled: true, remove: $('link-remove').checked,
    source: { service: from, id: chosen.id, name: chosen.title },
    target: { service: to, id: target ? target.id : '', name: target ? target.title : chosen.title },
  };
  const ends = (l) => [l.source, l.target].map((x) => `${x.service}:${x.id}`).sort().join();
  const before = new Set(cfg.links.map((l) => l.id));
  try {
    await store((now) => {
      if (now.links.some((l) => ends(l) === ends(link))) throw 'link.exists';
      now.links.push(link);
      return now;
    });
  } catch (error) { say($('link-problem'), t(String(error))); return; }
  $('link').close();
  const made = cfg.links.find((l) => !before.has(l.id));
  if (made) await runLink(made.id, true);
  else renderLinks();
  $('link-new').focus();
}

// ---------- Songs ----------

const KINDS = ['found', 'open', 'missing', 'skipped'];
function kindOf(m) {
  if (m.skip) return 'skipped';
  if (m.pick) return m.refused ? 'missing' : 'found';
  return m.offers.length ? 'open' : 'missing';
}
let shownLink = null;
let matches = [];
function renderSongs() {
  const kind = $('songs-kind').value;
  $('songs-kind').replaceChildren(...KINDS.map((k) => el('option', {
    value: k, textContent: t(`songs.${k}`, { count: matches.filter((m) => kindOf(m) === k).length }),
  })));
  $('songs-kind').value = kind || 'found';
  const shown = matches.filter((m) => kindOf(m) === $('songs-kind').value);
  $('songs-list').replaceChildren(...(shown.length ? shown.map((m) => {
    const key = m.pick || m.skip ? 'act.change' : 'songs.choose';
    const lines = el('div', { className: 'grow' }, el('div', { className: 'name', textContent: songText(m.song) }),
      el('div', { className: 'ds-hint', textContent: m.pick ? `→ ${[songText(m.pick), songDetail(m.pick)].filter(Boolean).join(' · ')}` : songDetail(m.song) }));
    return el('li', { className: 'line' }, lines,
      button(t(key), () => openPick(m), { 'aria-label': `${t(key)}: ${songText(m.song)}` }));
  }) : [el('li', { className: 'ds-hint', textContent: t('songs.none') })]));
}
async function loadSongs() {
  if (!linkOf(shownLink)) { $('songs').close(); return; }
  matches = await ask('link_matches', { id: shownLink }) || [];
  renderSongs();
}
async function openSongs(id) {
  shownLink = id;
  $('songs-title').textContent = t('songs.title', { name: linkOf(id).source.name });
  matches = [];
  $('songs-kind').replaceChildren();
  await loadSongs();
  const first = KINDS.find((k) => matches.some((m) => kindOf(m) === k));
  if (first) { $('songs-kind').value = first; renderSongs(); }
  $('songs').showModal();
}

let picking = null; // the match that is chosen for
let offered = [];
function renderPick(offers) {
  offered = offers;
  const now = picking.pick;
  const row = (value, checked, ...inside) => el('li', {}, el('label', { className: 'ds-check' },
    el('input', { type: 'radio', name: 'pick', value, checked }), el('span', {}, ...inside)));
  const rows = offers.map((o, i) => row(String(i), Boolean(now) && now.id === o.song.id, songText(o.song),
    el('span', { className: 'ds-hint', textContent: ` ${[songDetail(o.song), o.sure ? t(`sure.${o.sure}`) : ''].filter(Boolean).join(' · ')}` })));
  if (!offers.length) rows.push(el('li', { className: 'ds-hint', textContent: t('pick.none') }));
  rows.push(row('skip', picking.skip, t('pick.skip')));
  $('pick-offers').replaceChildren(...rows);
}
function openPick(m) {
  picking = m;
  $('pick-song').textContent = [songText(m.song), songDetail(m.song)].filter(Boolean).join(' · ');
  $('pick-text').value = [m.song.artist, m.song.title].filter(Boolean).join(' ');
  say($('pick-problem'), '');
  const current = m.pick && !m.offers.some((o) => o.song.id === m.pick.id) ? [{ song: m.pick, sure: null }] : [];
  renderPick([...current, ...m.offers]);
  $('pick').showModal();
}
function searchPick(e) {
  e.preventDefault();
  const mine = picking;
  return busy($('pick-go'), 'pick.busy', async () => {
    try {
      const found = await invoke('link_search', { service: linkOf(shownLink).target.service, text: $('pick-text').value.trim() });
      if (mine !== picking) return;
      say($('pick-problem'), '');
      renderPick(found.slice(0, 20).map((song) => ({ song, sure: null })));
    } catch (error) { say($('pick-problem'), t(String(error))); }
  });
}
async function savePick(e) {
  e.preventDefault();
  const chosen = document.querySelector('#pick-offers input:checked');
  if (!chosen) { say($('pick-problem'), t('pick.need')); return; }
  const pick = chosen.value === 'skip' ? null : offered[Number(chosen.value)].song;
  try {
    await choose(shownLink, picking, pick);
  } catch (error) { say($('pick-problem'), t(String(error))); return; }
  $('pick').close();
  drawnLinks = '';
  await refresh();
  if ($('songs').open) $('songs-kind').focus();
}

$('link-new').onclick = openLink;
$('apple-chrome').onclick = () => fromChrome($('apple-chrome'), 'import_apple_chrome');
$('apple-login').onclick = () => ask('open_apple_login');
$('apple-logout').onclick = async () => { await ask('apple_logout'); await refresh(); };
$('link-stop').onclick = async () => { await ask('stop', { task: 'link' }); await refresh(); };
$('link-service').onchange = renderLinkForm;
$('link-source').onchange = renderLinkForm;
$('link-form').onsubmit = saveLink;
$('link-cancel').onclick = () => $('link').close();
$('songs-kind').onchange = renderSongs;
$('songs-close').onclick = () => $('songs').close();
$('pick-search').onsubmit = searchPick;
$('pick-form').onsubmit = savePick;
$('pick-cancel').onclick = () => $('pick').close();
$('unlink-cancel').onclick = () => $('unlink').close();
$('unlink-go').onclick = async () => {
  const ok = await save((c) => { c.links = c.links.filter((l) => l.id !== unlinking); });
  $('unlink').close();
  if (ok) { renderLinks(); await refresh(); $('link-new').focus(); }
};
