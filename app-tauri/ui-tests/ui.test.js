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
  browser = await chromium.launch();
});
test.after(async () => { await browser.close(); server.close(); });

function core() {
  const w = window;
  w.calls = [];
  w.cfg = {
    rip_base: '~/Music/OffSync', auto_eject: true, paused: false, prune_rip: false, language: 'nl',
    daily_rip: true, last_rip: '', bitrate_shokz: 256, bitrate_garmin: 192,
    devices: [{ kind: 'mass', name: 'PLAYER', uuid: 'U-1', serial: '', enabled: true }],
    playlists: [{ name: '<b>Calm</b>', id: 'PL-1', rip_dir: 'Calm', source_dir: '', dest_dir: 'Calm',
      garmin_dir: 'Calm', enabled: true, to_shokz: true, to_garmin: false, bitrate: 128 }],
  };
  w.state = {
    signed_in: true, download: { running: false, progress: '' }, sync: { running: false, progress: '' },
    log: ['01-01-2030 10:00  <i>made up</i>'], connected: [true], watch_error: null,
    volumes: [{ name: 'PLAYER', uuid: 'U-1', path: '/x', free: 3.2e9 }, { name: 'OTHER', uuid: 'U-2', path: '/y', free: 1e9 }],
    watch: { label: 'Garmin Example', serial: '1', free: null },
  };
  const answers = {
    get_config: () => w.cfg, get_status: () => w.state,
    set_config: ({ cfg }) => {
      if (w.refuse) throw 'Opslaan is niet gelukt.';
      const rule = { enabled: true, to_shokz: true, to_garmin: false, bitrate: 0, source_dir: '' };
      w.cfg = { ...cfg, playlists: cfg.playlists.map((p) => ({ ...rule, ...p })) };
      return w.cfg;
    },
    fetch_playlists: () => [{ id: 'PL-1', title: '<b>Calm</b>', count: 12 }, { id: 'PL-2', title: 'Run/Fast', count: null }],
    list_folders: ({ path: p }) => ({ path: p, parent: '/', folders: [{ name: 'Sub', path: `${p}/Sub`, tracks: 3 }] }),
    versions: () => [{ name: 'OffSync', version: '0.0.1' }],
    check_updates: () => ['made up'], pick_folder: () => null,
  };
  w.__TAURI__ = { core: { invoke: async (name, args) => {
    w.calls.push([name, args]);
    return structuredClone(answers[name] ? answers[name](args) : null);
  } } };
}

async function open(size = { width: 980, height: 720 }, colorScheme = 'light') {
  const page = await browser.newPage({ viewport: size, colorScheme });
  page.errors = [];
  page.on('pageerror', (e) => page.errors.push(String(e)));
  page.on('console', (m) => { if (m.type() === 'error') page.errors.push(m.text()); });
  await page.addInitScript(core);
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  await page.getByText('Run/Fast').waitFor();
  return page;
}
const go = (page, view) => page.evaluate((v) => { location.hash = v; }, view);

test('titles from outside stay text', async () => {
  const page = await open();
  assert.equal(await page.locator('main b, main i, #latest i').count(), 0);
  assert.equal(await page.locator('#rules h3').textContent(), '<b>Calm</b>');
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('the bitrate of a playlist is shown and saved', async () => {
  const page = await open();
  await page.locator('#rules summary').click();
  const rate = page.locator('#rules select');
  assert.equal(await rate.inputValue(), '128');
  await rate.selectOption('192');
  await page.waitForFunction(() => window.cfg.playlists[0].bitrate === 192);
  await page.close();
});

test('a typed folder is saved with Save only', async () => {
  const page = await open();
  await page.locator('#rules summary').click();
  await page.getByLabel('Map op de speler').fill('New');
  await page.getByLabel('Map op het horloge').click();
  assert.equal(await page.evaluate(() => window.cfg.playlists[0].dest_dir), 'Calm');
  await page.locator('#rules').getByRole('button', { name: 'Opslaan' }).click();
  await page.getByText('Opgeslagen.').waitFor();
  assert.equal(await page.evaluate(() => window.cfg.playlists[0].dest_dir), 'New');
  await page.close();
});

test('choosing a playlist makes a folder name without a slash', async () => {
  const page = await open();
  await page.getByLabel('Run/Fast').check();
  await page.waitForFunction(() => window.cfg.playlists.length === 2);
  assert.equal(await page.evaluate(() => window.cfg.playlists[1].dest_dir), 'Run-Fast');
  await page.close();
});

test('when saving fails the switch goes back and says so', async () => {
  const page = await open();
  await go(page, 'settings');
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
  await page.waitForFunction(() => window.cfg.devices[0].uuid === 'U-2');
  await page.close();
});

test('a running task can be stopped, in English too', async () => {
  const page = await open();
  await go(page, 'settings');
  await page.getByLabel('Taal').selectOption('en');
  await page.evaluate(() => { window.state.sync = { running: true, progress: '1 of 2' }; });
  await page.getByRole('button', { name: 'Stop sync' }).click();
  const last = await page.evaluate(() => window.calls.filter((c) => c[0] === 'stop').pop());
  assert.deepEqual(last[1], { task: 'sync' });
  assert.equal(await page.locator('html').getAttribute('lang'), 'en');
  await page.close();
});

for (const [width, scheme] of [[980, 'light'], [380, 'dark']]) {
  test(`accessible at ${width} px, ${scheme}`, async () => {
    const page = await open({ width, height: 720 }, scheme);
    for (const view of ['playlists', 'devices', 'settings', 'log', 'folder']) {
      if (view === 'folder') {
        await go(page, 'settings');
        await page.getByRole('button', { name: 'Bladeren…', exact: true }).click();
        await page.getByRole('dialog').waitFor();
      } else {
        await go(page, view);
        await page.locator(`#${view}`).waitFor();
        if (view === 'playlists') await page.locator('#rules summary').click();
      }
      // Through the test tool, so that the policy of the page does not stop it.
      await page.evaluate(AXE);
      const found = await page.evaluate(() => window.axe.run({ runOnly: ['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'] }));
      assert.deepEqual(found.violations.map((v) => [view, v.id, v.nodes.map((n) => n.html)]), []);
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      assert.ok(wide <= 0, `${view} is ${wide} px too wide`);
      if (process.env.SHOTS) await page.screenshot({ path: path.join(process.env.SHOTS, `${width}-${view}.png`), fullPage: view !== 'folder' });
    }
    assert.deepEqual(page.errors, []);
    await page.close();
  });
}
