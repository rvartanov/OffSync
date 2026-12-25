'use strict';
// Playlists between music services. Uses the helpers of app.js.
/* global $, cfg, status, t, el, button, setText, ask, save, store, busy, refresh, invoke, structuredClone */

const serviceName = (service) => t(`service.${service}`);
const otherService = (service) => (service === 'apple' ? 'youtube' : 'apple');
const linkOf = (id) => cfg.links.find((l) => l.id === id);
const countOf = (id) => (status && status.links[id]) || { found: 0, open: 0, missing: 0, skipped: 0 };
const songText = (s) => [s.title, s.artist].filter(Boolean).join(' – ');
function songDetail(s) {
  const time = s.seconds ? `${Math.floor(s.seconds / 60)}:${String(s.seconds % 60).padStart(2, '0')}` : '';
  return [s.album, time].filter(Boolean).join(' · ');
}
function say(node, message) {
  node.textContent = message;
  node.hidden = !message;
}
const changeLink = (id, change) => save((c) => {
  const link = c.links.find((l) => l.id === id);
  if (link) change(link);
});

// ---------- Rules ----------

function linkCard(link) {
  const name = `${serviceName(link.source.service)}: ${link.source.name} → ${serviceName(link.target.service)}: ${link.target.name}`;
  const label = (key) => ({ 'aria-label': `${t(key)}: ${name}` });
  const run = (apply) => async () => { await ask('link_run', { id: link.id, apply }); await refresh(); };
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
    el('p', { className: 'ds-hint', textContent: t('link.counts', countOf(link.id)) }));
  if (broken) card.append(el('p', { className: 'ds-banner ds-banner--warn', textContent: t('link.why', { why: broken.why }) }));
  if (!link.approved) card.append(el('p', { textContent: t('link.waiting') }));
  card.append(check('enabled', 'link.on'), check('remove', 'link.remove'));
  const again = link.approved ? 'link.update' : 'link.look';
  card.append(el('div', { className: 'line' },
    button(t('link.songs'), () => openSongs(link.id), label('link.songs')),
    button(t(again), run(link.approved), label(again)),
    button(t('act.remove'), () => openUnlink(link), label('act.remove'))));
  return card;
}
let drawnLinks = '';
function renderLinks() {
  const apple = !status || status.apple;
  $('links-mac').hidden = apple;
  $('link-new').hidden = !apple;
  $('link-stop').hidden = !(status && status.link.running);
  // Drawn again only after a change, so that a button keeps the focus.
  const now = JSON.stringify([cfg.links, cfg.language, status && [status.links, status.broken]]);
  if (now === drawnLinks) return;
  drawnLinks = now;
  $('links-none').hidden = cfg.links.length > 0;
  $('links').replaceChildren(...cfg.links.map(linkCard));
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
  $('link-library').hidden = to !== 'apple';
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
    id: '', enabled: true, approved: false, remove: $('link-remove').checked,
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
  if (made) await ask('link_run', { id: made.id, apply: false });
  await refresh();
  $('link-new').focus();
}

// ---------- Songs ----------

const KINDS = ['open', 'missing', 'found', 'skipped'];
function kindOf(m) {
  if (m.skip) return 'skipped';
  if (m.pick) return 'found';
  return m.offers.length ? 'open' : 'missing';
}
let shownLink = null;
let matches = [];
function renderSongs() {
  const kind = $('songs-kind').value;
  $('songs-kind').replaceChildren(...KINDS.map((k) => el('option', {
    value: k, textContent: t(`songs.${k}`, { count: matches.filter((m) => kindOf(m) === k).length }),
  })));
  $('songs-kind').value = kind || 'open';
  const shown = matches.filter((m) => kindOf(m) === $('songs-kind').value);
  $('songs-list').replaceChildren(...(shown.length ? shown.map((m) => {
    const key = m.pick || m.skip ? 'act.change' : 'songs.choose';
    const lines = el('div', { className: 'grow' }, el('div', { className: 'name', textContent: songText(m.song) }),
      el('div', { className: 'ds-hint', textContent: m.pick ? `→ ${[songText(m.pick), songDetail(m.pick)].filter(Boolean).join(' · ')}` : songDetail(m.song) }));
    return el('li', { className: 'line' }, lines,
      button(t(key), () => openPick(m), { 'aria-label': `${t(key)}: ${songText(m.song)}` }));
  }) : [el('li', { className: 'ds-hint', textContent: t('songs.none') })]));
  const link = linkOf(shownLink);
  $('songs-apply').textContent = t(link && link.approved ? 'link.update' : 'link.agree');
  $('songs-apply').disabled = Boolean(status && status.link.running) || !matches.some((m) => m.pick);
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
    await invoke('link_choose', { id: shownLink, song: picking.song.id, pick });
  } catch (error) { say($('pick-problem'), t(String(error))); return; }
  $('pick').close();
  await loadSongs();
  $('songs-kind').focus();
}

$('link-new').onclick = openLink;
$('link-stop').onclick = async () => { await ask('stop', { task: 'link' }); await refresh(); };
$('link-service').onchange = renderLinkForm;
$('link-source').onchange = renderLinkForm;
$('link-form').onsubmit = saveLink;
$('link-cancel').onclick = () => $('link').close();
$('songs-kind').onchange = renderSongs;
$('songs-close').onclick = () => $('songs').close();
$('songs-apply').onclick = async () => {
  $('songs').close();
  await ask('link_run', { id: shownLink, apply: true });
  await refresh();
};
$('pick-search').onsubmit = searchPick;
$('pick-form').onsubmit = savePick;
$('pick-cancel').onclick = () => $('pick').close();
$('unlink-cancel').onclick = () => $('unlink').close();
$('unlink-go').onclick = async () => {
  const ok = await save((c) => { c.links = c.links.filter((l) => l.id !== unlinking); });
  $('unlink').close();
  if (ok) { renderLinks(); await refresh(); $('link-new').focus(); }
};
