'use strict';
// The real page with a made-up core behind it. Run: npm ci && npm test
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const { chromium } = require('playwright');

const ROOT = path.join(__dirname, '../frontend');
const AXE = fs.readFileSync(require.resolve('axe-core/axe.min.js'), 'utf8');
const CSP = JSON.parse(fs.readFileSync(path.join(__dirname, '../src-tauri/tauri.conf.json')))
  .app.security.csp;
const TYPES = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.json': 'application/json', '.png': 'image/png' };

let server;
let browser;
test.before(async () => {
  server = http.createServer((req, res) => {
    const name = req.url === '/' ? '/index.html' : req.url;
    const file = path.join(ROOT, path.normalize(name));
    if (!fs.existsSync(file)) { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'content-type': TYPES[path.extname(file)], 'content-security-policy': CSP });
    fs.createReadStream(file).pipe(res);
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  // BROWSER_CHANNEL=chrome uses the Chrome of this computer instead of the one of Playwright.
  browser = await chromium.launch({ channel: process.env.BROWSER_CHANNEL || undefined });
});
test.after(async () => { if (browser) await browser.close(); server.close(); });

function core() {
  const w = window;
  const idle = { running: false, progress: '', device: '', id: '', done: 0, of: 0, rule: null, now: [], next: [], waiting: 0, after: [] };
  w.calls = [];
  const rule = (id, name, device) => ({ name, id, device, folder: name, rip_dir: name, source_dir: '', enabled: true });
  w.cfg = {
    version: 2, revision: 0, rip_base: '~/Music/OffSync', paused: false, prune_rip: false, downloads: 5, look_every: 5, check_updates: true, language: 'nl', theme: 'auto', live: true,
    devices: [
      { kind: 'mass', name: 'PLAYER', uuid: 'U-1', serial: '', enabled: true, bitrate: 192, only_new: false, auto_sync: true, auto_eject: true },
      { kind: 'mtp', name: 'Garmin Example', uuid: '', serial: '1', enabled: true, bitrate: 192, only_new: false, auto_sync: false, auto_eject: false },
    ],
    playlists: [rule('PL-1', '<b>Calm</b>', 'mass:U-1')],
    links: [{ id: 'l1', enabled: true, remove: false,
      source: { service: 'apple', id: 'A1', name: '<i>Run</i>' }, target: { service: 'youtube', id: '', name: '<i>Run</i>' } }],
  };
  const song = (id, title, artist, seconds) => ({ id, title, artist, album: '', seconds });
  w.matches = [
    { song: song('a1', 'One', 'Band', 100), at: 0, pick: song('y1', 'One', 'Band', 101), skip: false, offers: [] },
    { song: song('a2', '<b>Two</b>', 'Band', 100), at: 1, pick: null, skip: false, offers: [{ song: song('y2', 'Two (Karaoke)', 'Band', 180), sure: 'doubtful' }] },
    { song: song('a3', 'Three', 'Band', 100), at: 2, pick: null, skip: false, offers: [] },
  ];
  w.state = {
    signed_in: true, apple: true, link: { running: false, progress: '' }, links: { l1: { found: 1, other: 0, open: 1, missing: 1, skipped: 0 } },
    download: { ...idle }, podcast: { ...idle }, sync: { ...idle },
    log: ['01-01-2030 10:00  <i>made up</i>'], latest: '01-01-2030 10:00  <i>made up</i>', watch_error: null, broken: [], missed: [], fresh: { offsync: null, changes: { nl: [], en: [] }, downloader: null, known: false },
    paired: [{ connected: true, stand: 'behind', room: { free: 1e9, total: 4e9 } }, { connected: false, stand: 'done', room: { free: 2e9, total: 8e9 } }],
    volumes: [{ name: 'PLAYER', uuid: 'U-1', path: '/x', free: 1e9, total: 4e9 }, { name: 'OTHER', uuid: 'U-2', path: '/y', free: 1e9, total: 2e9 }],
    watch: { label: 'Garmin Example', serial: '1', free: null, total: null },
  };
  const key = (d) => `${d.kind}:${d.kind === 'mtp' ? d.serial : d.uuid}`;
  const answers = {
    get_config: () => w.cfg, get_status: () => ({ ...w.state, revision: w.cfg.revision }),
    get_startup: () => Boolean(w.startup),
    set_startup: ({ on }) => {
      if (w.refuse) throw 'Dat is niet gelukt.';
      w.startup = on;
      return on;
    },
    set_config: ({ cfg }) => {
      if (w.refuse) throw 'Opslaan is niet gelukt.';
      if (cfg.revision !== w.cfg.revision) throw 'save.stale';
      const playlists = cfg.playlists.map((r) => ({ ...r, rip_dir: r.rip_dir || 'Run' }));
      w.cfg = { ...cfg, playlists, revision: cfg.revision + 1, links: (cfg.links || []).map((l, i) => ({ ...l, id: l.id || `new-${i}` })) };
      return w.cfg;
    },
    // Made up: a song takes a thousand times the bitrate in bytes, times ten.
    space: ({ cfg, counts }) => [{ kind: '', bitrate: 256 }, ...cfg.devices].map((d) => {
      const place = d.kind ? key(d) : '';
      const rules = cfg.playlists.filter((r) => !place || r.device === place)
        .map((r) => [r.id, (counts[r.id] || 1) * d.bitrate * 1e4]);
      return { device: place, filled: 0, needs: rules.reduce((sum, r) => sum + r[1], 0), rules, songs: w.songs ? [['PL-1', w.songs[place ? 0 : 1], w.songs[1]]] : [] };
    }),
    remove_rule: ({ id, device, onDevice }) => {
      if (onDevice && w.refuse) throw 'Sluit het apparaat eerst aan.';
      w.cfg.playlists = w.cfg.playlists.filter((r) => r.id !== id || r.device !== device);
      return w.cfg;
    },
    fetch_playlists: () => { if (w.offline) throw 'Geen verbinding.'; return [{ id: 'PL-1', title: '<b>Calm</b>', count: 12 }, { id: 'PL-2', title: 'Run/Fast', count: 600 }]; },
    list_folders: ({ path: p }) => ({ path: p, parent: '/', folders: [{ name: 'Sub', path: `${p}/Sub`, tracks: 3 }] }),
    service_playlists: ({ service }) => (service === 'apple'
      ? [{ id: 'A1', title: '<i>Run</i>', writable: true }, { id: 'A2', title: 'Smart', writable: false }]
      : [{ id: 'PL-1', title: 'Calm', writable: true }, { id: 'RD-1', title: 'Mix', writable: false }]),
    link_matches: () => w.matches,
    link_search: ({ text }) => [song('y9', `Found ${text}`, 'Band', 99)],
    link_choose: ({ song: id, pick }) => {
      const m = w.matches.find((x) => x.song.id === id);
      Object.assign(m, { pick, skip: !pick });
      return null;
    },
    eject_device: ({ device, stop }) => {
      if (w.state.sync.running && !stop) throw 'dev.sync_busy';
      if (stop) w.state.sync = { running: false, progress: '', device: '', done: 0, of: 0 };
      const player = w.state.paired[device.startsWith('mtp:') ? 1 : 0];
      player.stand = 'ejecting';
      return new Promise((ready) => { setTimeout(() => { Object.assign(player, { connected: false, stand: 'ejected' }); ready(null); }, w.slow || 0); });
    },
    podcast_search: ({ text }) => {
      if (text.startsWith('bad')) throw 'Op dit adres staat geen volledige podcastfeed.';
      return w.podcasts || [];
    },
    open_about: () => null,
    import_chrome: () => w.taken || 'done',
    import_apple_chrome: () => w.taken || 'done',
    open_episode: () => null,
    rule_songs: () => w.list || [],
    versions: () => [{ name: 'OffSync', version: '0.0.1' }],
    check_update: () => { w.state.fresh = w.found || { offsync: null, changes: { nl: [], en: [] }, downloader: null, known: true }; return w.state.fresh; },
    update: () => { w.state.fresh = { offsync: null, changes: { nl: [], en: [] }, downloader: null, known: true }; return ['made up']; }, pick_folder: () => null,
  };
  w.__TAURI__ = { core: { invoke: async (name, args) => {
    w.calls.push([name, args]);
    return structuredClone(answers[name] ? answers[name](args) : null);
  } } };
}

async function open(size = { width: 980, height: 720 }, colorScheme = 'light') {
  const page = await browser.newPage({ viewport: size, colorScheme });
  page.setDefaultTimeout(5000);
  page.errors = [];
  page.on('pageerror', (e) => page.errors.push(String(e)));
  page.on('console', (m) => { if (m.type() === 'error') page.errors.push(m.text()); });
  await page.addInitScript(core);
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  await page.locator('#rules h3').waitFor();
  return page;
}
const go = (page, view) => page.evaluate((v) => { location.hash = v; }, view);

test('titles from outside stay text', async () => {
  const page = await open();
  // Before the other scripts, so that they work with it.
  assert.ok(await page.evaluate(() => Object.isFrozen(Object.prototype)));
  assert.equal(await page.locator('main b, main i, #latest i').count(), 0);
  assert.equal(await page.locator('#rules h3').textContent(), '<b>Calm</b> → PLAYER');
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a podcast is found, chosen and followed, with a number of episodes to keep', async () => {
  const page = await open();
  await page.evaluate(() => {
    window.podcasts = [{ id: 'feed:1', title: '<b>Show</b>', author: 'Me', feed: 'https://example.test/1' },
      { id: 'feed:2', title: 'Other', author: '', feed: 'https://example.test/2' }];
  });
  await go(page, 'podcasts');
  await page.getByText('Nog geen podcast.').waitFor();
  await page.getByRole('button', { name: 'Podcast toevoegen' }).click();
  const dialog = page.locator('#rule');
  assert.equal(await page.locator('#source-list').isVisible(), false);
  assert.equal(await page.locator('#source-kind').isVisible(), false);
  await dialog.getByRole('button', { name: 'Opslaan' }).click();
  await page.locator('#rule-problem').getByText('Zoek en kies een podcast.').waitFor();
  const text = page.locator('#podcast-text');
  await text.fill('bad');
  await text.press('Enter');
  await page.locator('#podcast-note').getByText('geen volledige podcastfeed').waitFor();
  await text.fill('show');
  await dialog.getByRole('button', { name: 'Zoeken' }).click();
  await dialog.getByLabel('<b>Show</b> · Me').check();
  await page.locator('#podcast-keep').selectOption({ label: 'alleen de laatste aflevering' });
  const found = await page.evaluate((axe) => { (0, eval)(axe); return window.axe.run('#rule', { runOnly: ['wcag2a', 'wcag2aa'] }); }, AXE);
  assert.deepEqual(found.violations.map((v) => v.id), []);
  if (process.env.SHOT_POD) await page.screenshot({ path: `${process.env.SHOT_POD}-dialog.png` });
  await dialog.locator('#rule-devices label').filter({ hasText: 'PLAYER' }).locator('input').check();
  await dialog.locator('#rule-devices label').filter({ hasText: 'Garmin' }).locator('input').check();
  await dialog.getByRole('button', { name: 'Opslaan' }).click();
  await page.locator('#podcast-rules h3').waitFor();
  assert.equal(await page.locator('#podcast-rules h3').textContent(), '<b>Show</b> → PLAYER, Garmin Example');
  // The playlists stay where they are.
  assert.equal(await page.locator('#rules h3').count(), 1);
  const saved = () => page.evaluate(() => window.cfg.playlists.filter((r) => r.id === 'feed:1').map((r) => [r.keep, r.feed, r.source_dir, r.device]));
  assert.deepEqual(await saved(), [[1, 'https://example.test/1', '', 'mass:U-1'], [1, 'https://example.test/1', '', 'mtp:1']]);
  await page.locator('#podcast-rules').getByRole('button', { name: /^Wijzigen/ }).click();
  assert.equal(await text.isVisible(), false);
  await page.locator('#podcast-keep').selectOption('3');
  await dialog.getByRole('button', { name: 'Opslaan' }).click();
  await page.locator('#podcast-rules').getByText('de laatste 3 afleveringen').waitFor();
  assert.deepEqual((await saved()).map((r) => r[0]), [3, 3]);
  if (process.env.SHOT_POD) await page.screenshot({ path: `${process.env.SHOT_POD}-tab.png` });
  // The same podcast a second time is said, and a playlist can be made as before.
  await page.getByRole('button', { name: 'Podcast toevoegen' }).click();
  await text.fill('show');
  await text.press('Enter');
  await dialog.getByLabel('<b>Show</b> · Me').check();
  await dialog.getByRole('button', { name: 'Opslaan' }).click();
  await page.locator('#rule-problem').getByText('Voor deze podcast is er al een regel.').waitFor();
  await dialog.getByRole('button', { name: 'Annuleren' }).click();
  await page.locator('#podcast-rules').getByRole('button', { name: /^Verwijderen/ }).click();
  await page.locator('#remove-text').getByText('De podcast zelf verandert niet.').waitFor();
  await page.locator('#remove-cancel').click();
  await go(page, 'playlists');
  await page.getByRole('button', { name: 'Regel maken' }).click();
  assert.equal(await page.locator('#source-podcast').isVisible(), false);
  assert.equal(await page.locator('#source-list').isVisible(), true);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the episodes of a podcast are listed as songs are, with a link to the show notes', async () => {
  const page = await open();
  await page.evaluate(() => {
    window.podcasts = [{ id: 'feed:1', title: 'Show', author: '', feed: 'https://example.test/1' }];
    window.list = [{ name: '2030-01-03 <b>New</b>', here: true }, { name: '2030-01-02 Next', here: false }, { name: '2030-01-01 Bad', here: false }];
    window.state.missed = [{ id: 'feed:1', asked: false, songs: [{ name: '2030-01-01 Bad', why: 'made up' }] }];
  });
  await go(page, 'podcasts');
  await page.getByRole('button', { name: 'Podcast toevoegen' }).click();
  await page.locator('#podcast-text').fill('show');
  await page.locator('#podcast-text').press('Enter');
  // The only one that is found is the choice.
  await page.locator('#podcast-offers input:checked').waitFor();
  await page.locator('#rule').getByRole('button', { name: 'Opslaan' }).click();
  const card = page.locator('#podcast-rules');
  await card.locator('summary').click();
  const rows = card.locator('.songs li');
  await card.locator('.songs li.failed').waitFor();
  await rows.nth(2).waitFor();
  assert.deepEqual(await rows.allTextContents(), ['2030-01-01 Bad: made up Shownotes', '2030-01-03 <b>New</b> Shownotes',
    '2030-01-02 Next (nog niet gedownload) Shownotes']);
  await card.getByRole('button', { name: 'Afleveringen opnieuw proberen' }).waitFor();
  await card.getByRole('button', { name: 'Shownotes: 2030-01-03 <b>New</b>' }).click();
  const asked = await page.evaluate(() => window.calls.filter((c) => c[0] === 'open_episode').pop());
  assert.deepEqual(asked[1], { id: 'feed:1', name: '2030-01-03 <b>New</b>' });
  const found = await page.evaluate((axe) => { (0, eval)(axe); return window.axe.run('#podcasts', { runOnly: ['wcag2a', 'wcag2aa', 'wcag22aa'] }); }, AXE);
  assert.deepEqual(found.violations.map((v) => v.id), []);
  if (process.env.SHOT_POD) await page.screenshot({ path: `${process.env.SHOT_POD}-list.png` });
  // Songs of a playlist have no such link.
  await go(page, 'playlists');
  await page.locator('#rules .songs summary').click();
  await page.locator('#rules .songs li').first().waitFor();
  assert.equal(await page.locator('#rules .link').count(), 0);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the foot of the page leads to the maker and to the source', async () => {
  const page = await open();
  const foot = page.locator('footer');
  await foot.getByRole('button', { name: 'MegaVibe' }).click();
  await foot.getByRole('button', { name: 'OffSync 0.0.1' }).click();
  const asked = await page.evaluate(() => window.calls.filter((c) => c[0] === 'open_about').map((c) => c[1].page));
  assert.deepEqual(asked, ['maker', 'source']);
  assert.equal((await foot.textContent()).trim(), 'OffSync 0.0.1 by MegaVibe');
  if (process.env.SHOT_POD) await foot.screenshot({ path: `${process.env.SHOT_POD}-foot.png` });
  await page.close();
});

test('a device says whether it is busy or can go', async () => {
  const page = await open();
  const now = (stand) => page.evaluate((s) => { window.state.paired[0].stand = s; }, stand);
  for (const [stand, text] of [['syncing', 'Bezig met syncen.'], ['waiting', 'Nog niet klaar'], ['problem', 'kon niet alles doen'], ['done', 'Klaar. Alles staat erop, je kunt het apparaat uitwerpen.']]) {
    await now(stand);
    await page.locator('#storage .stand').getByText(text).waitFor();
    assert.equal(await page.locator('#storage .stand svg').count(), 1);
  }
  if (process.env.SHOT_POD) await page.locator('#storage').screenshot({ path: `${process.env.SHOT_POD}-stand.png` });
  await go(page, 'devices');
  await page.locator('#paired .stand').getByText('Klaar.').waitFor();
  // What is not connected says nothing.
  assert.equal(await page.locator('#paired .stand').count(), 1);
  await now('idle');
  await page.waitForFunction(() => !document.querySelector('#paired .stand'));
  await page.evaluate(() => { window.state.paired[1] = { connected: true, stand: 'done', room: null }; });
  await page.locator('#paired .stand').getByText('het horloge mag van de kabel').waitFor();
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a device gets a name of the user, everywhere', async () => {
  const page = await open();
  await go(page, 'devices');
  const name = page.locator('#paired .ds-card').first().getByLabel('Eigen naam');
  await name.fill('Zwem');
  // Another disk comes while the user types: the name stays.
  await page.evaluate(() => { window.state.volumes = window.state.volumes.slice(0, 1); });
  await page.waitForTimeout(2500);
  assert.equal(await name.inputValue(), 'Zwem');
  await name.fill('Zwemmen');
  await name.press('Tab');
  await page.locator('#paired h3').getByText('Zwemmen').waitFor();
  await page.locator('#paired').getByText('Speler (USB), heet zelf PLAYER').waitFor();
  if (process.env.SHOT_POD) await page.screenshot({ path: `${process.env.SHOT_POD}-device.png` });
  await go(page, 'playlists');
  assert.equal(await page.locator('#rules h3').textContent(), '<b>Calm</b> → Zwemmen');
  await page.locator('#storage').getByText('Zwemmen').first().waitFor();
  await go(page, 'devices');
  await page.locator('#paired .ds-card').first().getByLabel('Eigen naam').fill('');
  await page.keyboard.press('Tab');
  await page.locator('#paired h3').getByText('PLAYER').waitFor();
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the number of playlists and the last refresh are next to the button', async () => {
  const page = await open();
  const state = page.locator('#lists-state');
  await state.getByText(/^2 playlists, ververst op \d\d-\d\d-\d{4} \d\d:\d\d$/).waitFor();
  const before = await state.textContent();
  // After a failure the list of before is still there, with its own time.
  await page.evaluate(() => { window.offline = true; });
  await page.getByRole('button', { name: 'Playlists ophalen' }).click();
  await state.getByText('Verversen lukte niet: Geen verbinding.').waitFor();
  assert.ok((await state.textContent()).startsWith(before));
  await page.evaluate(() => { window.state.signed_in = false; });
  await page.waitForFunction(() => document.getElementById('lists-state').textContent === '');
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the line at the top shows the last message that still holds', async () => {
  const page = await open();
  await page.locator('#latest').getByText('made up').waitFor();
  await page.evaluate(() => { window.state.latest = null; });
  await page.locator('#latest').getByText('Klaar').waitFor();
  await page.close();
});

test('a rule is made from a playlist and a device, with its size first', async () => {
  const page = await open();
  await page.getByRole('button', { name: 'Regel maken' }).click();
  const dialog = page.getByRole('dialog', { name: 'Regel maken' });
  await dialog.getByRole('button', { name: 'Opslaan' }).click();
  await dialog.getByRole('alert').getByText('Kies een playlist.').waitFor();
  await dialog.getByLabel('Zoeken in playlists').fill('run');
  assert.equal(await dialog.locator('#remote').getByRole('radio').count(), 1);
  await dialog.getByLabel('Run/Fast · 600 nummers').check();
  await dialog.getByLabel('PLAYER').check();
  await dialog.getByText('Dat past niet').waitFor();
  await dialog.getByRole('button', { name: 'Opslaan' }).click();
  await page.waitForFunction(() => window.cfg.playlists.length === 2);
  const made = await page.evaluate(() => window.cfg.playlists[1]);
  assert.deepEqual([made.id, made.device, made.folder], ['PL-2', 'mass:U-1', '']);
  await page.close();
});

test('a rule can do without a device, get one later and lose it again', async () => {
  const page = await open();
  await page.getByRole('button', { name: 'Regel maken' }).click();
  const dialog = page.locator('#rule');
  const save = dialog.getByRole('button', { name: 'Opslaan' });
  await dialog.getByLabel('Run/Fast · 600 nummers').check();
  assert.equal(await dialog.locator('#rule-devices').getByRole('checkbox', { checked: true }).count(), 0);
  await dialog.getByText('Geschat: 1,5 GB op deze computer.').waitFor();
  await save.click();
  await page.getByRole('heading', { name: 'Run/Fast → alleen op deze computer' }).waitFor();
  assert.equal(await page.locator('#rules .ds-callout').count(), 0);
  const change = page.getByRole('button', { name: 'Wijzigen: Run/Fast' });
  const rule = () => page.evaluate(() => window.cfg.playlists[1]);
  await change.click();
  await dialog.getByLabel('PLAYER').check();
  await dialog.getByText('Dat past niet').waitFor();
  await dialog.getByText('Op deze computer: 1,5 GB.').waitFor();
  assert.equal(await dialog.getByText('vraagt OffSync').isVisible(), false);
  await save.click();
  await page.getByRole('heading', { name: 'Run/Fast → PLAYER' }).waitFor();
  assert.deepEqual([(await rule()).device, (await rule()).rip_dir], ['mass:U-1', 'Run']);
  await change.click();
  await dialog.getByLabel('PLAYER').uncheck();
  await dialog.getByText('vraagt OffSync').waitFor();
  await save.click();
  await page.locator('#remove').getByRole('button', { name: 'Laten staan' }).click();
  await page.getByRole('heading', { name: 'Run/Fast → alleen op deze computer' }).waitFor();
  assert.deepEqual([(await rule()).device, (await rule()).rip_dir], ['', 'Run']);
  assert.equal(await page.evaluate(() => window.calls.some((c) => c[0] === 'remove_rule')), false);
  await page.getByRole('button', { name: 'Verwijderen: Run/Fast' }).click();
  assert.equal(await page.locator('#remove').getByRole('checkbox').count(), 1);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a device that is not paired any more is not dropped without asking', async () => {
  const page = await open();
  await page.evaluate(() => { window.cfg.devices.shift(); window.cfg.revision += 1; });
  await page.getByText('niet meer gekoppeld').waitFor();
  await page.getByRole('button', { name: 'Wijzigen: <b>Calm</b>' }).click();
  await page.locator('#rule').getByRole('button', { name: 'Opslaan' }).click();
  await page.waitForFunction(() => !document.getElementById('rule').open);
  assert.equal(await page.evaluate(() => window.cfg.playlists[0].device), 'mass:U-1');
  await page.close();
});

test('a playlist has one rule, whatever the devices', async () => {
  const page = await open();
  await page.getByRole('button', { name: 'Regel maken' }).click();
  await page.locator('#rule').getByLabel('<b>Calm</b>').check();
  await page.locator('#rule').getByLabel('Garmin Example').check();
  await page.locator('#rule').getByRole('button', { name: 'Opslaan' }).click();
  await page.getByText('is er al een regel').waitFor();
  assert.equal(await page.evaluate(() => window.cfg.playlists.length), 1);
  await page.close();
});

test('a changed rule gets a new folder only for another device', async () => {
  const page = await open();
  const change = page.getByRole('button', { name: 'Wijzigen: <b>Calm</b>' });
  const save = page.locator('#rule').getByRole('button', { name: 'Opslaan' });
  await change.click();
  await save.click();
  await page.waitForFunction(() => !document.getElementById('rule').open);
  assert.equal(await page.evaluate(() => window.cfg.playlists[0].folder), '<b>Calm</b>');
  await change.click();
  await page.locator('#rule').getByLabel('PLAYER').uncheck();
  await page.locator('#rule').getByLabel('Garmin Example').check();
  await page.locator('#rule-room').getByText('vrij op Garmin Example').waitFor();
  await save.click();
  await page.locator('#remove').getByRole('button', { name: 'Laten staan' }).click();
  await page.waitForFunction(() => window.cfg.playlists[0].device === 'mtp:1');
  const rule = await page.evaluate(() => window.cfg.playlists[0]);
  assert.deepEqual([rule.folder, rule.rip_dir], ['', '<b>Calm</b>']);
  await page.close();
});

test('one rule goes to several devices', async () => {
  const page = await open();
  await page.getByRole('button', { name: 'Wijzigen: <b>Calm</b>' }).click();
  const dialog = page.locator('#rule');
  await dialog.getByLabel('Garmin Example').check();
  await dialog.locator('#rule-room').getByText('vrij op PLAYER').waitFor();
  await dialog.locator('#rule-room').getByText('vrij op Garmin Example').waitFor();
  assert.equal(await dialog.getByText('vraagt OffSync').isVisible(), false);
  await dialog.getByRole('button', { name: 'Opslaan' }).click();
  await page.getByRole('heading', { name: '<b>Calm</b> → PLAYER, Garmin Example' }).waitFor();
  assert.equal(await page.locator('#rules h3').count(), 1);
  const parts = await page.evaluate(() => window.cfg.playlists.map((r) => [r.id, r.device, r.folder, r.rip_dir]));
  assert.deepEqual(parts, [['PL-1', 'mass:U-1', '<b>Calm</b>', '<b>Calm</b>'], ['PL-1', 'mtp:1', '', '<b>Calm</b>']]);
  // What is wrong at one device says which one, and only that one is tried again.
  await page.evaluate(() => { window.state.broken = [{ id: 'PL-1', device: 'mtp:1', why: 'Vol.' }]; });
  await page.locator('#rules').getByText('Garmin Example: Vol.').waitFor();
  await page.getByRole('button', { name: 'Opnieuw proberen' }).click();
  const calls = (name) => page.evaluate((n) => window.calls.filter((c) => c[0] === n).map((c) => c[1]), name);
  await page.waitForFunction(() => window.calls.some((c) => c[0] === 'repair_rule'));
  assert.deepEqual(await calls('repair_rule'), [{ id: 'PL-1', devices: ['mtp:1'] }]);
  // Clearing can fail, so it goes first; then nothing has changed yet.
  const remove = page.locator('#remove');
  await page.getByRole('button', { name: 'Verwijderen: <b>Calm</b>' }).click();
  await remove.getByLabel('bestanden op Garmin Example').check();
  await remove.getByLabel('downloads').check();
  await page.evaluate(() => { window.refuse = true; });
  await remove.getByRole('button', { name: 'Regel verwijderen' }).click();
  await remove.getByText('Garmin Example: Sluit het apparaat eerst aan.').waitFor();
  assert.equal(await page.evaluate(() => window.cfg.playlists.length), 2);
  await page.evaluate(() => { window.refuse = false; });
  await remove.getByRole('button', { name: 'Regel verwijderen' }).click();
  await page.getByText('Nog geen regel.').waitFor();
  assert.deepEqual((await calls('remove_rule')).slice(1), [
    { id: 'PL-1', device: 'mtp:1', onDevice: true, downloads: false },
    { id: 'PL-1', device: 'mass:U-1', onDevice: false, downloads: true },
  ]);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('another playlist asks what happens to the old files', async () => {
  const page = await open();
  const dialog = page.locator('#rule');
  const ask = page.getByRole('dialog', { name: 'Oude bestanden van <b>Calm</b> wissen?' });
  const pick = async () => {
    await page.getByRole('button', { name: 'Wijzigen: <b>Calm</b>' }).click();
    await dialog.getByLabel('Run/Fast').check();
    await dialog.getByRole('button', { name: 'Opslaan' }).click();
    await ask.waitFor();
  };
  const now = () => page.evaluate(() => [window.cfg.playlists.map((r) => [r.id, r.device]), window.calls.filter((c) => c[0] === 'remove_rule').map((c) => c[1])]);
  await pick();
  assert.equal(await ask.getByRole('checkbox', { checked: true }).count(), 2);
  // Nothing happens without an answer.
  await ask.getByRole('button', { name: 'Annuleren' }).click();
  assert.deepEqual(await now(), [[['PL-1', 'mass:U-1']], []]);
  await dialog.getByRole('button', { name: 'Annuleren' }).click();
  // When the files cannot go, the rule stays as it was.
  await page.evaluate(() => { window.refuse = true; });
  await pick();
  await ask.getByRole('button', { name: 'Wissen' }).click();
  await ask.getByText('Sluit het apparaat eerst aan.').waitFor();
  assert.deepEqual((await now())[0], [['PL-1', 'mass:U-1']]);
  await page.evaluate(() => { window.refuse = false; window.calls = []; });
  await ask.getByRole('button', { name: 'Wissen' }).click();
  await page.getByRole('heading', { name: 'Run/Fast → PLAYER' }).waitFor();
  assert.deepEqual(await now(), [[['PL-2', 'mass:U-1']], [{ id: 'PL-1', device: 'mass:U-1', onDevice: true, downloads: true }]]);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('removing a rule leaves the files unless a box is ticked', async () => {
  const page = await open();
  const remove = page.getByRole('button', { name: 'Verwijderen: <b>Calm</b>' });
  await remove.click();
  const dialog = page.getByRole('dialog', { name: 'Regel voor <b>Calm</b> verwijderen?' });
  await dialog.getByRole('button', { name: 'Annuleren' }).click();
  assert.equal(await page.evaluate(() => window.calls.some((c) => c[0] === 'remove_rule')), false);
  await page.evaluate(() => { window.refuse = true; });
  await remove.click();
  await dialog.getByLabel('Verwijder ook de bestanden op PLAYER').check();
  await dialog.getByRole('button', { name: 'Regel verwijderen' }).click();
  await dialog.getByRole('alert').getByText('Sluit het apparaat eerst aan.').waitFor();
  await dialog.getByRole('button', { name: 'Annuleren' }).click();
  await remove.click();
  assert.equal(await dialog.getByRole('checkbox', { checked: true }).count(), 0);
  await dialog.getByRole('button', { name: 'Regel verwijderen' }).click();
  await page.getByText('Nog geen regel.').waitFor();
  const last = await page.evaluate(() => window.calls.filter((c) => c[0] === 'remove_rule').pop());
  assert.deepEqual(last[1], { id: 'PL-1', device: 'mass:U-1', onDevice: false, downloads: false });
  await page.close();
});

test('a broken rule stays, says why and can be tried again', async () => {
  const page = await open();
  await page.evaluate(() => { window.state.broken = [{ id: 'PL-1', device: '', why: 'De playlist is leeg.' }]; });
  const said = page.locator('#rules .ds-callout--danger');
  await said.getByText('De playlist is leeg. Er wordt niets verwijderd.').waitFor();
  assert.equal(await said.getByText('Deze regel werkt nu niet').isVisible(), true);
  // A symbol too, never colour alone.
  assert.equal(await said.locator('svg').count(), 1);
  // It is to be seen from the other pages as well.
  const nav = page.getByRole('link', { name: 'Playlists (heeft je aandacht nodig)' });
  assert.equal(await nav.locator('svg').count(), 1);
  await page.getByRole('button', { name: 'Opnieuw proberen' }).click();
  const last = await page.evaluate(() => window.calls.filter((c) => c[0] === 'repair_rule').pop());
  assert.deepEqual(last[1], { id: 'PL-1', devices: ['mass:U-1'] });
  await page.close();
});

test('a rule opens to show all its songs', async () => {
  const page = await open();
  await page.evaluate(() => { window.list = []; });
  const title = page.locator('.songs summary');
  await title.click();
  await page.getByText('Nog geen nummers bekend.').waitFor();
  await title.click();
  await page.evaluate(() => { window.list = [{ name: '<i>Band</i> - One', here: true }, { name: 'Band - Two', here: false }]; });
  await title.click();
  const rows = page.locator('.songs li');
  await rows.nth(1).waitFor();
  assert.deepEqual(await rows.allTextContents(), ['<i>Band</i> - One', 'Band - Two (nog niet gedownload)']);
  // It stays open and gets the new state when the card is drawn again.
  await page.evaluate(() => { window.list[1].here = true; window.state.broken = [{ id: 'PL-1', device: '', why: 'Made up.' }]; });
  await page.getByText('Band - Two', { exact: true }).waitFor();
  // What did not come in is at the top, once, with why.
  await page.evaluate(() => { window.list[1].here = false; window.state.missed = [{ id: 'PL-1', asked: false, songs: [{ name: 'Band - Two', why: 'made up' }] }]; });
  await page.getByText('Band - Two: made up').waitFor();
  await page.waitForFunction(() => document.querySelectorAll('.songs li').length === 2);
  assert.deepEqual(await rows.allTextContents(), ['Band - Two: made up', '<i>Band</i> - One']);
  const size = (n) => getComputedStyle(n).fontSize;
  assert.equal(await rows.nth(0).evaluate(size), await rows.nth(1).evaluate(size));
  const found = await page.evaluate((axe) => { (0, eval)(axe); return window.axe.run('.songs', { runOnly: ['wcag2a', 'wcag2aa'] }); }, AXE);
  assert.deepEqual(found.violations.map((v) => v.id), []);
  await page.close();
});

test('songs that did not come in are named and can be tried again', async () => {
  const page = await open();
  await page.evaluate(() => { window.state.missed = [{ id: 'PL-1', asked: false, songs: [{ name: '<i>Band</i> - One', why: 'niet beschikbaar op YouTube' }] }]; });
  await page.getByText('niet gelukt na 3 keer proberen: 1').click();
  await page.getByText('<i>Band</i> - One: niet beschikbaar op YouTube').waitFor();
  await page.getByRole('button', { name: 'Nummers opnieuw proberen: <b>Calm</b>' }).click();
  const last = await page.evaluate(() => window.calls.filter((c) => c[0] === 'retry_songs').pop());
  assert.deepEqual(last[1], { id: 'PL-1' });
  await page.evaluate(() => { window.state.missed[0].asked = true; });
  const busy = page.getByRole('button', { name: 'Wordt opnieuw geprobeerd' });
  await busy.waitFor();
  assert.equal(await busy.isDisabled(), true);
  // The list stays open while the card changes.
  assert.equal(await page.getByText('<i>Band</i> - One').isVisible(), true);
  await page.evaluate(() => { window.state.missed = []; });
  await busy.waitFor({ state: 'detached' });
  await page.close();
});

test('another bitrate asks what to do with the music that is there', async () => {
  const page = await open();
  await go(page, 'devices');
  const rate = page.getByLabel('Bitrate').first();
  await rate.selectOption('128');
  const dialog = page.getByRole('dialog', { name: 'PLAYER naar 128 kbps' });
  await dialog.getByText('Geschat:').waitFor();
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => document.querySelector('#paired select').value === '192');
  assert.equal(await page.evaluate(() => window.cfg.devices[0].bitrate), 192);
  await rate.selectOption('128');
  await dialog.getByRole('button', { name: 'Alleen nieuwe nummers' }).click();
  await page.waitForFunction(() => window.cfg.devices[0].bitrate === 128);
  assert.equal(await page.evaluate(() => window.cfg.devices[0].only_new), true);
  await page.close();
});

test('a device can get MP3 files, after a question', async () => {
  const page = await open();
  await go(page, 'devices');
  const kind = page.getByLabel('Bestandssoort').first();
  const dialog = page.getByRole('dialog', { name: 'PLAYER naar MP3' });
  await kind.selectOption('mp3');
  await dialog.getByText('Geschat:').waitFor();
  assert.equal(await dialog.getByRole('button', { name: 'Alleen nieuwe nummers' }).isVisible(), false);
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => document.querySelectorAll('#paired select')[1].value === 'm4a');
  assert.ok(!await page.evaluate(() => window.cfg.devices[0].mp3));
  await kind.selectOption('mp3');
  await dialog.getByRole('button', { name: 'Alles omzetten' }).click();
  await page.waitForFunction(() => window.cfg.devices[0].mp3 === true);
  assert.equal(await page.evaluate(() => window.cfg.devices[0].bitrate), 192);
  await page.waitForFunction(() => document.querySelector('#paired select').lastChild.textContent === '320 kbps (beste kwaliteit)');
  // The other question still has all its answers.
  await page.getByLabel('Bitrate').first().selectOption('128');
  await page.getByRole('dialog', { name: 'PLAYER naar 128 kbps' }).getByRole('button', { name: 'Alleen nieuwe nummers' }).waitFor();
  await page.close();
});

test('the bottom of the page shows only what is connected, the devices tab the rest too', async () => {
  const page = await open();
  for (const view of ['playlists', 'queue', 'services', 'settings', 'syncing', 'updates', 'faq', 'log']) {
    await go(page, view);
    await page.locator('#storage').getByText('3 GB gebruikt, 1 GB vrij').waitFor();
    assert.equal(await page.locator('#storage').getByText('Garmin Example').count(), 0);
  }
  // The user takes something off the player.
  await page.evaluate(() => { window.state.paired[0].room.free = 2e9; });
  await page.locator('#storage').getByText('2 GB gebruikt, 2 GB vrij').waitFor();
  await go(page, 'devices');
  await page.locator('#paired').getByText('2 GB gebruikt, 2 GB vrij').waitFor();
  await page.locator('#paired').getByText('Laatst gezien: 6 GB gebruikt, 2 GB vrij').waitFor();
  assert.equal(await page.locator('#storage').isVisible(), false);
  await page.evaluate(() => { window.state.paired[0].connected = false; });
  await go(page, 'playlists');
  await page.waitForFunction(() => document.getElementById('storage').hidden);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a rule shows how far the download and the sync are', async () => {
  const page = await open();
  await page.evaluate(() => { window.songs = [4, 12]; window.cfg.revision += 1; });
  const rules = page.locator('#rules');
  await page.evaluate(() => { window.state.download = { running: true, progress: 'x', id: 'PL-1', device: '', done: 7, of: 12 }; });
  await rules.getByText('Gedownload: bezig, 7 van 12 nummers').waitFor();
  await rules.getByText('PLAYER: 4 van 12 nummers').waitFor();
  const bar = rules.getByRole('progressbar');
  assert.deepEqual(await bar.evaluateAll((all) => all.map((n) => [n.value, n.max])), [[7, 12]]);
  await page.evaluate(() => {
    window.state.download = { running: false, progress: '' };
    window.state.sync = { running: true, progress: '2 van 8 kopiëren', id: 'PL-1', device: 'mass:U-1', done: 1, of: 8 };
  });
  await rules.getByText('Gedownload: alle 12 nummers').waitFor();
  await rules.getByText('PLAYER: bezig met kopiëren, 1 van 8').waitFor();
  assert.equal(await bar.count(), 1);
  await go(page, 'devices');
  await page.locator('#paired').getByText('Syncen: 2 van 8 kopiëren').waitFor();
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the first page speaks of the keychain only while it waits, and the settings explain it', async () => {
  const page = await browser.newPage();
  await page.addInitScript(core);
  await page.addInitScript(() => {
    const { invoke } = window.__TAURI__.core;
    const answered = new Promise((done) => { window.answer = done; });
    window.__TAURI__.core.invoke = async (name, args) => {
      if (name === 'get_status') await answered;
      return invoke(name, args);
    };
  });
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  const waits = page.getByText('OffSync wacht op de sleutelhanger.');
  await waits.waitFor();
  await page.evaluate(() => window.answer());
  await waits.waitFor({ state: 'hidden' });
  const question = page.getByText('Waarom vraagt OffSync om de sleutelhanger?');
  assert.equal(await question.isVisible(), false);
  await go(page, 'faq');
  const why = page.getByText('OffSync bewaart je login bij YouTube');
  assert.equal(await why.isVisible(), false);
  await question.click();
  assert.equal(await why.isVisible(), true);
  for (const one of await page.locator('#faq details').all()) {
    if (!await one.evaluate((d) => d.open)) await one.locator('summary').click();
    assert.ok((await one.locator('p').first().textContent()).length > 40);
  }
  const found = await page.evaluate((axe) => { (0, eval)(axe); return window.axe.run('#faq', { runOnly: ['wcag2a', 'wcag2aa'] }); }, AXE);
  assert.deepEqual(found.violations.map((v) => v.id), []);
  if (process.env.SHOT) await page.locator('#faq').screenshot({ path: process.env.SHOT });
  await page.close();
});

test('a player can be ejected from the first page too', async () => {
  const page = await open();
  await page.evaluate(() => { window.state.sync = { running: true, progress: '', device: 'mass:U-1', done: 3, of: 10 }; });
  const eject = page.locator('#storage').getByRole('button', { name: 'Uitwerpen: PLAYER' });
  await eject.click();
  const dialog = page.getByRole('dialog', { name: 'PLAYER uitwerpen?' });
  await dialog.getByRole('button', { name: 'Stoppen en uitwerpen' }).click();
  await page.locator('#storage').getByText('Je kunt het apparaat nu veilig loskoppelen').waitFor();
  assert.equal(await page.evaluate(() => window.state.paired[0].connected), false);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the device says that ejecting is busy, and when the cable can go', async () => {
  const page = await open();
  await page.evaluate(() => { window.slow = 1500; });
  for (const place of ['#storage', '#paired']) {
    if (place === '#paired') await go(page, 'devices');
    await page.evaluate(() => { Object.assign(window.state.paired[0], { connected: true, stand: 'done' }); });
    const card = page.locator(place);
    await card.getByRole('button', { name: 'Uitwerpen: PLAYER' }).click();
    await card.getByText('Bezig met uitwerpen. Nog niet loskoppelen.').waitFor();
    assert.equal(await card.getByRole('progressbar', { name: 'Uitwerpen… PLAYER' }).count(), 1);
    assert.equal(await card.getByText('veilig loskoppelen').count(), 0);
    if (place === '#paired') assert.equal(await card.locator('.stands').first().evaluate((n) => n === n.parentElement.lastElementChild), true);
    if (process.env.SHOT_EJECT) await page.screenshot({ path: `${process.env.SHOT_EJECT}-1.png` });
    await card.getByText('Uitgeworpen. Je kunt het apparaat nu veilig loskoppelen.').waitFor();
    assert.equal(await card.getByRole('button', { name: 'Uitwerpen: PLAYER' }).count(), 0);
    if (process.env.SHOT_EJECT) await page.screenshot({ path: `${process.env.SHOT_EJECT}-2.png` });
  }
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a player can be ejected, and during a sync only after a question', async () => {
  const page = await open();
  await go(page, 'devices');
  await page.evaluate(() => { window.state.sync = { running: true, progress: '4 van 10 kopiëren', device: 'mass:U-1', done: 3, of: 10 }; });
  const bar = page.getByRole('progressbar', { name: 'Voortgang van het kopiëren: PLAYER' });
  await bar.waitFor();
  assert.deepEqual(await bar.evaluate((n) => [n.value, n.max]), [3, 10]);
  assert.equal(await page.locator('#job-bar').isVisible(), true);
  assert.equal(await page.locator('#paired progress:visible').count(), 1);
  const eject = page.getByRole('button', { name: 'Uitwerpen: PLAYER' });
  assert.equal(await page.getByRole('button', { name: /^Uitwerpen/ }).count(), 1);
  await eject.click();
  const dialog = page.getByRole('dialog', { name: 'PLAYER uitwerpen?' });
  await dialog.getByRole('button', { name: 'Doorgaan met syncen' }).click();
  assert.equal(await page.evaluate(() => window.state.sync.running && window.state.paired[0].connected), true);
  await eject.click();
  await dialog.getByRole('button', { name: 'Stoppen en uitwerpen' }).click();
  await page.waitForFunction(() => !document.getElementById('eject').open);
  await eject.waitFor({ state: 'detached' });
  const asked = await page.evaluate(() => window.calls.filter((c) => c[0] === 'eject_device').map((c) => c[1]));
  assert.deepEqual(asked, [{ device: 'mass:U-1', stop: false }, { device: 'mass:U-1', stop: false }, { device: 'mass:U-1', stop: true }]);
  assert.equal(await page.locator('#job-bar').isVisible(), false);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a watch can be let go of halfway', async () => {
  const page = await open();
  await page.evaluate(() => {
    window.state.sync = { running: true, progress: 'Wacht op wat er nog gedownload wordt', device: 'mtp:1', done: 3, of: 10 };
    Object.assign(window.state.paired[1], { connected: true, stand: 'syncing' });
  });
  for (const place of ['#storage', '#paired']) {
    if (place === '#paired') await go(page, 'devices');
    const card = page.locator(place);
    await page.evaluate(() => { window.state.sync.running = true; Object.assign(window.state.paired[1], { connected: true, stand: 'syncing' }); });
    await card.getByText('Haast? Kies Loskoppelen').waitFor();
    await card.getByRole('button', { name: 'Loskoppelen: Garmin Example' }).click();
    const dialog = page.getByRole('dialog', { name: 'Garmin Example loskoppelen?' });
    await dialog.getByRole('button', { name: 'Stoppen en loskoppelen' }).click();
    await card.getByText('Je kunt het horloge nu loskoppelen.').waitFor();
    assert.equal(await card.getByRole('button', { name: 'Loskoppelen: Garmin Example' }).count(), 0);
  }
  // The dialog of a player says it its own way again.
  await page.evaluate(() => { window.state.sync.running = true; });
  await page.locator('#paired').getByRole('button', { name: 'Uitwerpen: PLAYER' }).click();
  await page.getByRole('dialog', { name: 'PLAYER uitwerpen?' }).getByRole('button', { name: 'Stoppen en uitwerpen' }).waitFor();
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a change of the room leaves the choice that the user is making alone', async () => {
  const page = await open();
  await go(page, 'devices');
  const rate = page.locator('#paired select').first();
  await rate.focus();
  await rate.evaluate((n) => { n.dataset.same = 'yes'; });
  await page.evaluate(() => { window.state.paired[0].room.free = 2e9; window.state.volumes[0].free = 2e9; });
  await page.locator('#paired').getByText('2 GB gebruikt, 2 GB vrij').waitFor();
  await page.locator('#disks').getByText('2 GB vrij').waitFor();
  assert.deepEqual(await rate.evaluate((n) => [n.dataset.same, n === document.activeElement]), ['yes', true]);
  // Halfway a sync a part is there already, so nothing says whether the rest fits.
  await page.locator('#paired').getByText('Geschat').first().waitFor();
  await page.evaluate(() => { window.state.sync = { running: true, progress: 'x', device: 'mass:U-1', done: 1, of: 10 }; });
  await page.waitForFunction(() => !document.getElementById('paired').textContent.includes('Geschat'));
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a rule can bring a folder of the user to a device', async () => {
  const page = await open();
  await go(page, 'playlists');
  await page.getByRole('button', { name: 'Regel maken' }).click();
  const dialog = page.locator('#rule');
  await dialog.getByLabel('Map op deze computer').check();
  assert.equal(await page.locator('#search').isVisible(), false);
  const save = dialog.getByRole('button', { name: 'Opslaan' });
  await save.click();
  await dialog.getByText('Kies een map.').waitFor();
  await dialog.getByRole('button', { name: 'Map kiezen' }).click();
  await page.locator('#folder').getByRole('button', { name: /Sub/ }).click();
  await page.waitForFunction(() => document.getElementById('folder-path').textContent.endsWith('/Sub'));
  await page.locator('#folder-use').click();
  const path = await page.locator('#source-path').textContent();
  assert.match(path, /\/Sub$/);
  for (const box of await page.locator('#rule-devices input').all()) await box.uncheck();
  await save.click();
  await dialog.getByText('Kies een apparaat om de map').waitFor();
  await dialog.getByLabel('PLAYER').check();
  await save.click();
  await dialog.waitFor({ state: 'hidden' });
  const made = await page.evaluate(() => window.calls.filter((c) => c[0] === 'set_config').at(-1)[1].cfg.playlists.at(-1));
  assert.deepEqual([made.id, made.source_dir, made.name, made.device], [`folder:${path}`, path, 'Sub', 'mass:U-1']);
  await page.locator('#rules').getByText(`Uit de map ${path}`).waitFor();
  // Changing it starts from the folder, and removing it never offers the music of the user.
  await page.getByRole('button', { name: /^Wijzigen: Sub/ }).click();
  assert.equal(await dialog.getByLabel('Map op deze computer').isChecked(), true);
  await page.locator('#rule-cancel').click();
  await page.getByRole('button', { name: /^Verwijderen: Sub/ }).click();
  await page.locator('#remove').getByText('De map op deze computer verandert niet').waitFor();
  assert.equal(await page.locator('#remove-downloads').isVisible(), false);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the devices tab can be refreshed', async () => {
  const page = await open();
  await go(page, 'devices');
  await page.waitForFunction(() => window.calls.filter((c) => c[0] === 'find_devices').length === 1);
  await page.locator('#devices').getByRole('button', { name: 'Vernieuwen' }).click();
  await page.waitForFunction(() => window.calls.filter((c) => c[0] === 'find_devices').length === 2);
  await page.close();
});

test('two quick changes and one of the core are all kept', async () => {
  const page = await open();
  await go(page, 'settings');
  await page.evaluate(() => {
    window.cfg = { ...window.cfg, language: 'en', revision: 7 };
    document.getElementById('paused').click();
    document.getElementById('prune_rip').click();
  });
  await page.waitForFunction(() => window.cfg.revision === 9);
  const cfg = await page.evaluate(() => window.cfg);
  assert.deepEqual([cfg.paused, cfg.prune_rip, cfg.language], [true, true, 'en']);
  await page.close();
});

test('a look for updates comes first, and the user decides about the update', async () => {
  const page = await open();
  await go(page, 'updates');
  const check = page.getByRole('button', { name: 'Controleren op updates' });
  const update = page.locator('#update');
  assert.equal(await update.isVisible(), false);
  await check.click();
  await page.getByText('Je hebt de nieuwste versies.').waitFor();
  await page.evaluate(() => { window.found = { offsync: '9.9.9', changes: { nl: ['<b>Snel</b>'], en: ['Fast'] }, downloader: '2030.01.01', known: true }; });
  await check.click();
  await update.waitFor();
  assert.equal(await page.evaluate(() => window.calls.some((c) => c[0] === 'update')), false);
  const news9 = page.locator('#changes-new');
  await news9.getByText('Wat er nieuw is in versie 9.9.9').click();
  await news9.getByText('<b>Snel</b>').waitFor();
  // It stays open while the page renews itself.
  await page.evaluate(() => refresh());
  assert.equal(await news9.getByRole('listitem').isVisible(), true);
  // Found by itself, it shows on the first page as well.
  await go(page, 'playlists');
  const news = page.locator('#fresh');
  await news.getByText('Er is een nieuwe versie van OffSync: 9.9.9.').waitFor();
  const found = await page.evaluate((axe) => { (0, eval)(axe); return window.axe.run('#fresh', { runOnly: ['wcag2a', 'wcag2aa'] }); }, AXE);
  assert.deepEqual(found.violations.map((v) => v.id), []);
  await news.getByRole('button', { name: 'Bijwerken' }).click();
  await page.locator('#update-note').getByText('made up').waitFor();
  await news.waitFor({ state: 'hidden' });
  assert.equal(await update.isVisible(), false);
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c[0] === 'update').length), 1);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('each version says what is new, in the language of the page', async () => {
  const page = await open();
  await go(page, 'updates');
  const [now, before] = JSON.parse(fs.readFileSync(path.join(ROOT, 'changes.json')));
  const field = page.locator('#changes');
  assert.equal(await field.getByText(now.nl[0], { exact: true }).isVisible(), false);
  await field.getByText(`Wat is er nieuw in OffSync ${now.version}`).click();
  await field.getByText(now.nl[0], { exact: true }).waitFor();
  await field.getByRole('heading', { name: before.version }).waitFor();
  assert.equal(await page.locator('#changes-new').isVisible(), false);
  const found = await page.evaluate((axe) => { (0, eval)(axe); return window.axe.run('#updates'); }, AXE);
  assert.deepEqual(found.violations.map((v) => v.id), []);
  if (process.env.SHOT_NEW) await page.screenshot({ path: process.env.SHOT_NEW });
  await go(page, 'general');
  await page.getByRole('combobox', { name: 'Taal' }).selectOption('en');
  await go(page, 'updates');
  await field.getByText(now.en[0], { exact: true }).waitFor();
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the settings have tabs, and a theme is a choice', async () => {
  const page = await open();
  const nav = page.locator('.ds-destinations');
  assert.deepEqual(await nav.locator('a').allTextContents(), ['Playlists', 'Podcasts', 'Wachtrij', 'SongShift', 'Instellingen']);
  await nav.getByRole('link', { name: 'Instellingen' }).click();
  const tabs = page.locator('#settings-tabs');
  assert.deepEqual(await tabs.locator('a').allTextContents(), ['Algemeen', 'Apparaten', 'Syncen', 'Updates', 'Veelgestelde vragen', 'Logboek']);
  await page.locator('#general').waitFor();
  assert.equal(await tabs.locator('[aria-current]').textContent(), 'Algemeen');
  if (process.env.SHOT_SET) await page.screenshot({ path: `${process.env.SHOT_SET}-1.png` });
  const theme = page.getByRole('combobox', { name: 'Thema' });
  const ground = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  const light = await ground();
  await theme.selectOption({ label: 'Donker' });
  await page.waitForFunction(() => window.cfg.theme === 'dark' && document.documentElement.dataset.theme === 'dark');
  assert.notEqual(await ground(), light);
  await theme.selectOption({ label: 'Zoals het systeem' });
  await page.waitForFunction(() => !document.documentElement.dataset.theme);
  await tabs.getByRole('link', { name: 'Apparaten' }).click();
  await page.locator('#devices').waitFor();
  assert.equal(await page.locator('#general').isVisible(), false);
  assert.equal(await nav.locator('[aria-current]').textContent(), 'Instellingen');
  if (process.env.SHOT_SET) await page.screenshot({ path: `${process.env.SHOT_SET}-2.png` });
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('how often OffSync looks is a choice, five minutes at first', async () => {
  const page = await open();
  await go(page, 'syncing');
  const choice = page.getByRole('combobox', { name: 'Kijken of er iets nieuws is' });
  assert.equal(await choice.inputValue(), '5');
  await choice.selectOption({ label: 'elk uur' });
  await page.waitForFunction(() => window.cfg.look_every === 60);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the queue shows what is busy and what waits, music and podcasts apart', async () => {
  const page = await open();
  await go(page, 'queue');
  await page.getByText('Niets in de rij.').first().waitFor();
  assert.equal(await page.getByText('Niets in de rij.').count(), 4);
  await page.evaluate(() => {
    window.cfg.revision += 1; window.state.revision = window.cfg.revision;
    window.cfg.playlists.push({ ...window.cfg.playlists[0], id: 'feed:1', name: 'Show', feed: 'https://example.test/feed', keep: 2, device: 'mass:U-1' });
    const song = { id: 'PL-1', device: '' };
    Object.assign(window.state.download, { running: true, progress: 'x', rule: song, now: ['<i>A</i>', 'B'], next: ['C'], waiting: 120, after: [{ id: 'PL-1', device: '' }] });
    Object.assign(window.state.podcast, { running: true, progress: 'y', rule: { id: 'feed:1', device: '' }, now: ['Episode 1'], next: [], waiting: 0, after: [] });
    Object.assign(window.state.sync, { running: true, progress: 'z', rule: { id: 'feed:1', device: 'mass:U-1' }, now: ['Episode 0'], next: [], waiting: 0, after: [{ id: 'PL-1', device: 'mass:U-1' }] });
  });
  const cards = page.locator('#queue .ds-card');
  await cards.nth(0).getByText('Wacht nog: 120 nummers').waitFor();
  const rows = (n) => cards.nth(n).locator('li').allTextContents();
  const name = await page.evaluate(() => window.cfg.playlists[0].name);
  assert.deepEqual(await rows(0), ['<i>A</i>', 'B', 'C', 'en nog 119', `Daarna: ${name}`]);
  assert.deepEqual(await rows(1), ['Episode 1']);
  // One hand writes: the podcast is busy, the music waits.
  assert.equal((await rows(2)).length, 1);
  assert.match((await rows(2))[0], /^Daarna: .* → /);
  assert.deepEqual(await rows(3), ['Episode 0']);
  const found = await page.evaluate((axe) => { (0, eval)(axe); return window.axe.run('#queue', { runOnly: ['wcag2a', 'wcag2aa', 'wcag22aa'] }); }, AXE);
  assert.deepEqual(found.violations.map((v) => v.id), []);
  if (process.env.SHOT_QUEUE) await page.screenshot({ path: process.env.SHOT_QUEUE, fullPage: true });
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the number of downloads at once is a choice, with a warning', async () => {
  const page = await open();
  await go(page, 'syncing');
  const choice = page.getByRole('combobox', { name: 'Downloads tegelijk' });
  assert.equal(await choice.inputValue(), '5');
  assert.equal(await page.getByText('YouTube kan je dan tijdelijk afremmen of blokkeren').isVisible(), true);
  await choice.selectOption('2');
  await page.waitForFunction(() => window.cfg.downloads === 2);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the switch for starting at sign-in shows what the system has', async () => {
  const page = await open();
  await page.evaluate(() => { window.startup = true; });
  await go(page, 'settings');
  const box = page.getByLabel('OffSync starten als ik inlog');
  await page.waitForFunction(() => document.getElementById('startup').checked);
  await box.click();
  await page.waitForFunction(() => window.startup === false);
  await page.evaluate(() => { window.refuse = true; });
  await box.click();
  await page.getByRole('alert').getByText('Dat is niet gelukt.').waitFor();
  assert.equal(await box.isChecked(), false);
  await page.close();
});

test('closing the window explains once that OffSync goes on', async () => {
  const page = await open();
  await page.evaluate(() => window.sayBackground());
  await page.getByRole('dialog', { name: 'OffSync blijft werken' }).getByRole('button', { name: 'Venster sluiten' }).click();
  assert.ok(await page.evaluate(() => window.calls.some((c) => c[0] === 'close_window')));
  await page.close();
});

test('another recording that was used is in the rule and can be changed', async () => {
  const page = await open();
  await page.evaluate(() => {
    window.state.links.l1 = { found: 2, other: 1, open: 0, missing: 1, skipped: 0 };
    const m = window.matches[1];
    Object.assign(m, { other: true, pick: { ...m.offers[0].song, title: 'Two (Live)' }, offers: [] });
  });
  await go(page, 'services');
  const card = page.locator('#links > .ds-card');
  await card.getByText('Andere opname gebruikt (1)').click();
  await card.getByText('Overgebracht als Two (Live) – Band · 3:00').waitFor();
  await card.getByRole('button', { name: 'Wijzigen: <b>Two</b> – Band' }).click();
  await page.getByRole('dialog', { name: 'Welk nummer is dit?' }).getByLabel(/Two \(Live\)/).waitFor();
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('what did not work is in the rule, with a way out', async () => {
  const page = await open();
  await go(page, 'services');
  const card = page.locator('#links > .ds-card');
  assert.match(await card.textContent(), /Apple Music: <i>Run<\/i> → YouTube Music/);
  assert.match(await card.textContent(), /1 gelukt · 2 niet gelukt/);
  await card.getByText('Niet gelukt (2)').click();
  assert.equal(await card.locator('.failed .ds-i').count(), 2);
  // The symbol has a colour; the row is as quiet as the others.
  const look = (node) => node.evaluate((n) => [getComputedStyle(n).backgroundColor, getComputedStyle(n).fontSize]);
  assert.deepEqual(await look(card.locator('.failed').first()), await look(card));
  const colour = (n) => getComputedStyle(n).color;
  assert.notEqual(await card.locator('.failed .ds-i').first().evaluate(colour), await card.evaluate(colour));
  if (process.env.SHOT2) await card.screenshot({ path: process.env.SHOT2 });
  await card.getByText('Alleen iets anders gevonden: Two (Karaoke) – Band · 3:00').waitFor();
  await card.getByText('Niet gevonden bij YouTube Music.').waitFor();
  // One press takes the other version, and the rule goes on by itself.
  await page.evaluate(() => { window.state.links.l1 = { found: 2, other: 0, open: 0, missing: 1, skipped: 0 }; });
  await card.getByRole('button', { name: 'Deze versie nemen: <b>Two</b> – Band' }).click();
  await card.getByText('Niet gelukt (1)').waitFor();
  assert.equal(await card.locator('details').getAttribute('open'), '');
  await card.getByRole('button', { name: 'Zelf kiezen: Three – Band' }).click();
  const pick = page.getByRole('dialog', { name: 'Welk nummer is dit?' });
  await pick.getByRole('button', { name: 'Opslaan' }).click();
  await pick.getByText('Kies een nummer.').waitFor();
  await pick.getByLabel('Zelf zoeken').fill('three');
  await pick.getByRole('button', { name: 'Zoeken' }).click();
  await pick.getByLabel(/Found three/).check();
  await page.evaluate(() => { window.state.links.l1 = { found: 3, other: 0, open: 0, missing: 0, skipped: 0 }; });
  await pick.getByRole('button', { name: 'Opslaan' }).click();
  await card.getByText('3 gelukt · 0 niet gelukt').waitFor();
  assert.equal(await card.locator('details').count(), 0);
  await page.waitForFunction(() => window.calls.some((c) => c[0] === 'link_run'));
  assert.deepEqual(await page.evaluate(() => window.calls.filter((c) => c[0] === 'link_run').map((c) => c[1])), [{ id: 'l1', automatic: true }]);
  assert.deepEqual(await page.evaluate(() => window.matches.map((m) => m.pick.id)), ['y1', 'y2', 'y9']);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a rule between services shows at once that it is busy, how far it is and how it ended', async () => {
  const page = await open();
  await go(page, 'services');
  const card = page.locator('#links .ds-card').first();
  const bar = card.locator('progress');
  assert.equal(await bar.isVisible(), false);
  const update = card.getByRole('button', { name: /^Nu bijwerken/ });
  await update.focus();
  await page.evaluate(() => { window.state.links_asked = ['l1']; });
  await update.click();
  const busy = card.getByRole('button', { name: /^Bezig…/ });
  await busy.waitFor();
  await card.getByText('Begint zo…').waitFor();
  assert.equal(await busy.getAttribute('aria-disabled'), 'true');
  assert.equal(await busy.evaluate((b) => b === document.activeElement), true);
  // A second press asks nothing more.
  await busy.click({ force: true });
  assert.equal(await page.evaluate(() => window.calls.filter((c) => c[0] === 'link_run').length), 1);
  await page.evaluate(() => {
    window.state.links_asked = [];
    window.state.link = { running: true, id: 'l1', progress: 'nummer 12 van 48 opzoeken', done: 12, of: 48 };
  });
  await card.getByText('nummer 12 van 48 opzoeken').waitFor();
  assert.deepEqual(await bar.evaluate((b) => [b.value, b.max]), [12, 48]);
  await page.evaluate(() => {
    window.state.link = { running: false, id: '', progress: '' };
    window.state.links_last = { l1: '01-01-2030 10:00  Laatst bijgewerkt: 3 toegevoegd, 0 weggehaald.' };
  });
  await card.getByText('Laatst bijgewerkt: 3 toegevoegd').waitFor();
  await update.waitFor();
  assert.equal(await bar.isVisible(), false);
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a song that is not in the library of Apple Music can be looked up there', async () => {
  const page = await open();
  await page.evaluate(() => { Object.assign(window.cfg.links[0], { source: window.cfg.links[0].target, target: window.cfg.links[0].source }); window.cfg.revision += 1; });
  await go(page, 'services');
  const card = page.locator('#links > .ds-card');
  await page.getByRole('heading', { name: 'YouTube Music: <i>Run</i> → Apple Music' }).waitFor();
  await card.getByText('Niet gelukt (2)').click();
  await card.getByText('Staat niet in je bibliotheek').waitFor();
  await card.getByRole('button', { name: 'Zoeken in Apple Music: Three – Band' }).click();
  assert.deepEqual(await page.evaluate(() => window.calls.find((c) => c[0] === 'open_apple_search')[1]), { text: 'Band Three' });
  await page.close();
});

test('all songs of a rule can be seen and changed', async () => {
  const page = await open();
  await go(page, 'services');
  await page.getByRole('button', { name: /^Alle nummers/ }).click();
  const songs = page.getByRole('dialog', { name: 'Nummers van <i>Run</i>' });
  await songs.getByRole('button', { name: 'Wijzigen: One – Band' }).click();
  const pick = page.getByRole('dialog', { name: 'Welk nummer is dit?' });
  await pick.getByLabel('Dit nummer niet overnemen').check();
  await pick.getByRole('button', { name: 'Opslaan' }).click();
  await songs.getByLabel('Laat zien').selectOption('skipped');
  await songs.getByText('One – Band').waitFor();
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a new rule between services starts by itself, unless sync is paused', async () => {
  for (const paused of [false, true]) {
    const page = await open();
    await page.evaluate((p) => { window.cfg = { ...window.cfg, paused: p, revision: 3 }; }, paused);
    await go(page, 'services');
    await page.locator('#link-new').click();
    const dialog = page.getByRole('dialog', { name: 'Regel maken' });
    await dialog.getByLabel('Van').selectOption('youtube');
    await dialog.getByRole('button', { name: 'Opslaan' }).click();
    await dialog.getByRole('alert').waitFor();
    await dialog.locator('#link-source').selectOption('PL-1');
    // A list that fills itself cannot be a target.
    assert.deepEqual(await dialog.locator('#link-target option').allTextContents(), ['Nieuwe playlist: Calm', '<i>Run</i>']);
    await dialog.getByRole('button', { name: 'Opslaan' }).click();
    await page.getByRole('heading', { name: 'YouTube Music: Calm' }).waitFor();
    const made = await page.evaluate(() => window.cfg.links[1]);
    assert.deepEqual([made.enabled, made.remove, made.target.service, made.target.id], [true, false, 'apple', '']);
    if (paused) await page.getByText('Automatisch syncen staat uit of op pauze.').first().waitFor();
    // The core keeps to a pause itself.
    await page.waitForFunction(() => window.calls.some((c) => c[0] === 'link_run' && c[1].automatic));
    await page.close();
  }
});

test('without a Mac the page says that this part does not work', async () => {
  const page = await open();
  await page.evaluate(() => { window.state.apple = false; });
  await go(page, 'services');
  await page.getByText(/werkt alleen op een Mac/).waitFor();
  assert.equal(await page.locator('#link-new').isVisible(), false);
  await page.close();
});

test('a pause from the icon shows in the window', async () => {
  const page = await open();
  await go(page, 'settings');
  await page.evaluate(() => { window.cfg = { ...window.cfg, paused: true, revision: 5 }; });
  await page.waitForFunction(() => document.getElementById('paused').checked);
  await page.close();
});

test('when saving fails the switch goes back and says so', async () => {
  const page = await open();
  await go(page, 'syncing');
  await page.evaluate(() => { window.refuse = true; });
  await page.locator('#paused').click();
  await page.getByRole('alert').getByText('Opslaan is niet gelukt.').waitFor();
  assert.equal(await page.locator('#paused').isChecked(), false);
  await page.close();
});

test('a button keeps the focus while the status is read again', async () => {
  const page = await open();
  await go(page, 'devices');
  const pair = page.getByRole('button', { name: 'Koppelen als speler: OTHER' });
  await pair.focus();
  await page.waitForTimeout(2500);
  assert.equal(await pair.evaluate((n) => n === document.activeElement), true);
  await pair.click();
  await page.waitForFunction(() => window.cfg.devices.length === 3 && window.cfg.devices[2].uuid === 'U-2');
  await page.close();
});

test('a running task can be stopped, in English too', async () => {
  const page = await open();
  await go(page, 'settings');
  await page.getByLabel('Taal').selectOption('en');
  await page.evaluate(() => { window.state.sync = { running: true, progress: '1 of 2', device: '', done: 0, of: 0 }; });
  await page.getByRole('button', { name: 'Stop sync' }).click();
  const last = await page.evaluate(() => window.calls.filter((c) => c[0] === 'stop').pop());
  assert.deepEqual(last[1], { task: 'sync' });
  assert.equal(await page.locator('html').getAttribute('lang'), 'en');
  await page.close();
});

const dialogs = ['folder', 'rule', 'remove', 'rate', 'eject', 'background', 'link', 'songs', 'pick', 'unlink', 'blocked'];
for (const [width, scheme] of [[980, 'light'], [380, 'dark']]) {
  test(`accessible at ${width} px, ${scheme}`, async () => {
    const page = await open({ width, height: 720 }, scheme);
    for (const view of ['playlists', 'devices', 'queue', 'services', 'settings', 'syncing', 'updates', 'faq', 'log', ...dialogs]) {
      if (view === 'folder') {
        await go(page, 'settings');
        await page.getByRole('button', { name: 'Bladeren…', exact: true }).click();
        await page.getByRole('dialog').waitFor();
      } else if (view === 'rule' || view === 'remove') {
        await go(page, 'playlists');
        await page.getByRole('button', { name: view === 'rule' ? /^Wijzigen/ : /^Verwijderen/ }).click();
        await page.locator(`#${view}`).waitFor();
      } else if (['link', 'songs', 'pick', 'unlink'].includes(view)) {
        await go(page, 'services');
        const names = { link: 'Regel maken', songs: /^Alle nummers/, pick: /^Alle nummers/, unlink: /^Verwijderen/ };
        await page.locator('#services').getByRole('button', { name: names[view] }).click();
        if (view === 'pick') await page.locator('#songs').getByRole('button', { name: /^Wijzigen/ }).first().click();
        await page.locator(`#${view}`).waitFor();
      } else if (view === 'background') {
        await page.evaluate(() => window.sayBackground());
      } else if (view === 'blocked') {
        await go(page, 'settings');
        await page.evaluate(() => { window.taken = 'blocked'; });
        await page.locator('#chrome').click();
        await page.locator('#blocked').waitFor();
      } else if (view === 'eject') {
        await go(page, 'devices');
        await page.evaluate(() => { window.state.sync = { running: true, progress: 'x', device: 'mass:U-1', done: 3, of: 10 }; });
        await page.getByRole('button', { name: /^Uitwerpen/ }).click();
        await page.locator('#eject').waitFor();
      } else if (view === 'rate') {
        await go(page, 'devices');
        await page.getByLabel('Bitrate').first().selectOption('320');
        await page.locator('#rate').waitFor();
      } else {
        await go(page, view);
        await page.locator(`#${view}`).waitFor();
        if (view === 'services') await page.locator('#links details').evaluate((n) => { n.open = true; });
      }
      // Through the test tool, so that the policy of the page does not stop it.
      await page.evaluate(AXE);
      const found = await page.evaluate(() => window.axe.run({ runOnly: ['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'] }));
      assert.deepEqual(found.violations.map((v) => [view, v.id, v.nodes.map((n) => n.html)]), []);
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      assert.ok(wide <= 0, `${view} is ${wide} px too wide`);
      if (process.env.SHOTS) await page.screenshot({ path: path.join(process.env.SHOTS, `${width}-${view}.png`), fullPage: !dialogs.includes(view) });
      // Escape in a search field empties that field first.
      if (view === 'pick') await page.locator('#pick-cancel').click();
      if (dialogs.includes(view)) await page.keyboard.press('Escape');
    }
    assert.deepEqual(page.errors, []);
    await page.close();
  });
}

test('signed in at Apple Music, a rule looks further than the library', async () => {
  const page = await open();
  await go(page, 'services');
  const box = page.locator('#apple-card');
  await box.getByText('Niet ingelogd bij Apple Music').waitFor();
  await box.getByRole('button', { name: 'Login uit Chrome overnemen' }).click();
  await page.waitForFunction(() => window.calls.some((c) => c[0] === 'import_apple_chrome'));
  assert.equal(await page.locator('#blocked').isVisible(), false);
  // macOS does not allow it: OffSync says where to turn it on.
  await page.evaluate(() => { window.taken = 'blocked'; });
  await box.getByRole('button', { name: 'Login uit Chrome overnemen' }).click();
  await page.locator('#blocked').getByRole('button', { name: 'Systeeminstellingen openen' }).click();
  assert.ok(await page.evaluate(() => window.calls.some((c) => c[0] === 'open_chrome_access')));
  await page.locator('#blocked').getByRole('button', { name: 'Sluiten' }).click();
  if (process.env.SHOT_APPLE) await page.screenshot({ path: process.env.SHOT_APPLE });
  await box.getByRole('button', { name: 'Inloggen met wachtwoord' }).click();
  assert.ok(await page.evaluate(() => window.calls.some((c) => c[0] === 'open_apple_login')));
  await page.evaluate(() => { window.state.apple_in = true; });
  await box.getByText('Ingelogd bij Apple Music', { exact: true }).waitFor();
  for (const id of ['#apple-login', '#apple-chrome', '#apple-how']) assert.equal(await page.locator(id).isVisible(), false);
  await box.getByRole('button', { name: 'Uitloggen' }).click();
  assert.ok(await page.evaluate(() => window.calls.some((c) => c[0] === 'apple_logout')));
  assert.deepEqual(page.errors, []);
  await page.close();
});
