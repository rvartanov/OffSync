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
  w.calls = [];
  const rule = (id, name, device) => ({ name, id, device, folder: name, rip_dir: name, source_dir: '', enabled: true, limit: 0 });
  w.cfg = {
    version: 2, revision: 0, rip_base: '~/Music/OffSync', paused: false, prune_rip: false, language: 'nl', live: true,
    devices: [
      { kind: 'mass', name: 'PLAYER', uuid: 'U-1', serial: '', enabled: true, bitrate: 192, only_new: false, auto_sync: true, auto_eject: true },
      { kind: 'mtp', name: 'Garmin Example', uuid: '', serial: '1', enabled: true, bitrate: 192, only_new: false, auto_sync: false, auto_eject: false },
    ],
    playlists: [rule('PL-1', '<b>Calm</b>', 'mass:U-1')],
  };
  w.state = {
    signed_in: true, download: { running: false, progress: '' }, sync: { running: false, progress: '' },
    log: ['01-01-2030 10:00  <i>made up</i>'], watch_error: null, broken: [],
    paired: [{ connected: true, room: { free: 1e9, total: 4e9 } }, { connected: false, room: null }],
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
      w.cfg = { ...cfg, revision: cfg.revision + 1 };
      return w.cfg;
    },
    // Made up: a song takes a thousand times the bitrate in bytes, times ten.
    space: ({ cfg, counts }) => cfg.devices.map((d) => {
      const rules = cfg.playlists.filter((r) => r.device === key(d))
        .map((r) => [r.id, (r.limit || counts[r.id] || 1) * d.bitrate * 1e4]);
      return { device: key(d), filled: 0, needs: rules.reduce((sum, r) => sum + r[1], 0), rules };
    }),
    remove_rule: ({ id, device, onDevice }) => {
      if (onDevice && w.refuse) throw 'Sluit het apparaat eerst aan.';
      w.cfg.playlists = w.cfg.playlists.filter((r) => r.id !== id || r.device !== device);
      return w.cfg;
    },
    fetch_playlists: () => [{ id: 'PL-1', title: '<b>Calm</b>', count: 12 }, { id: 'PL-2', title: 'Run/Fast', count: 600 }],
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
  assert.equal(await page.locator('main b, main i, #latest i').count(), 0);
  assert.equal(await page.locator('#rules h3').textContent(), '<b>Calm</b> → PLAYER');
  assert.deepEqual(page.errors, []);
  await page.close();
});

test('a rule is made from a playlist and a device, with its size first', async () => {
  const page = await open();
  await page.getByRole('button', { name: 'Regel maken' }).click();
  const dialog = page.getByRole('dialog', { name: 'Regel maken' });
  await dialog.getByRole('button', { name: 'Opslaan' }).click();
  await dialog.getByRole('alert').getByText('Kies een playlist.').waitFor();
  await dialog.getByLabel('Zoeken in playlists').fill('run');
  assert.equal(await dialog.getByRole('radio').count(), 1);
  await dialog.getByLabel('Run/Fast · 600 nummers').check();
  await dialog.getByLabel('Apparaat').selectOption('PLAYER');
  await dialog.getByText('Dat past niet').waitFor();
  await dialog.getByLabel('Alleen de eerste').fill('10');
  await dialog.getByText('Geschat: 19 MB. Daarna is er nog').waitFor();
  await dialog.getByRole('button', { name: 'Opslaan' }).click();
  await page.waitForFunction(() => window.cfg.playlists.length === 2);
  const made = await page.evaluate(() => window.cfg.playlists[1]);
  assert.deepEqual([made.id, made.device, made.limit, made.folder], ['PL-2', 'mass:U-1', 10, '']);
  await page.close();
});

test('the same playlist goes to a device only once', async () => {
  const page = await open();
  await page.getByRole('button', { name: 'Regel maken' }).click();
  await page.locator('#rule').getByLabel('<b>Calm</b>').check();
  await page.locator('#rule-device').selectOption('PLAYER');
  await page.locator('#rule').getByRole('button', { name: 'Opslaan' }).click();
  await page.getByText('Er is al een regel').waitFor();
  assert.equal(await page.evaluate(() => window.cfg.playlists.length), 1);
  await page.close();
});

test('a changed rule gets a new folder only for another device', async () => {
  const page = await open();
  const change = page.getByRole('button', { name: 'Wijzigen: <b>Calm</b>' });
  const save = page.locator('#rule').getByRole('button', { name: 'Opslaan' });
  await change.click();
  await page.getByLabel('Alleen de eerste').fill('5');
  await save.click();
  await page.waitForFunction(() => window.cfg.playlists[0].limit === 5);
  assert.equal(await page.evaluate(() => window.cfg.playlists[0].folder), '<b>Calm</b>');
  await change.click();
  await page.locator('#rule-device').selectOption('Garmin Example');
  await page.getByText('blijft staan. Wil je dat weg hebben?').waitFor();
  await page.getByText('Sluit Garmin Example aan').waitFor();
  await save.click();
  await page.waitForFunction(() => window.cfg.playlists[0].device === 'mtp:1');
  const rule = await page.evaluate(() => window.cfg.playlists[0]);
  assert.deepEqual([rule.folder, rule.rip_dir], ['', '<b>Calm</b>']);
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
  await dialog.getByLabel('Verwijder ook de bestanden op het apparaat').check();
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
  await page.getByText('Deze regel werkt nu niet. De playlist is leeg.').waitFor();
  await page.getByRole('button', { name: 'Opnieuw proberen' }).click();
  const last = await page.evaluate(() => window.calls.filter((c) => c[0] === 'repair_rule').pop());
  assert.deepEqual(last[1], { id: 'PL-1', device: 'mass:U-1' });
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

test('the room on the devices is always visible', async () => {
  const page = await open();
  for (const view of ['playlists', 'devices', 'settings', 'log']) {
    await go(page, view);
    await page.locator('#storage').getByText('3 GB gebruikt, 1 GB vrij').waitFor();
  }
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

test('a pause from the icon shows in the window', async () => {
  const page = await open();
  await go(page, 'settings');
  await page.evaluate(() => { window.cfg = { ...window.cfg, paused: true, revision: 5 }; });
  await page.waitForFunction(() => document.getElementById('paused').checked);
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
  await page.waitForFunction(() => window.cfg.devices.length === 3 && window.cfg.devices[2].uuid === 'U-2');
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

const dialogs = ['folder', 'rule', 'remove', 'rate', 'background'];
for (const [width, scheme] of [[980, 'light'], [380, 'dark']]) {
  test(`accessible at ${width} px, ${scheme}`, async () => {
    const page = await open({ width, height: 720 }, scheme);
    for (const view of ['playlists', 'devices', 'settings', 'log', 'folder', 'rule', 'remove', 'rate', 'background']) {
      if (view === 'folder') {
        await go(page, 'settings');
        await page.getByRole('button', { name: 'Bladeren…', exact: true }).click();
        await page.getByRole('dialog').waitFor();
      } else if (view === 'rule' || view === 'remove') {
        await go(page, 'playlists');
        await page.getByRole('button', { name: view === 'rule' ? /^Wijzigen/ : /^Verwijderen/ }).click();
        await page.locator(`#${view}`).waitFor();
      } else if (view === 'background') {
        await page.evaluate(() => window.sayBackground());
      } else if (view === 'rate') {
        await go(page, 'devices');
        await page.getByLabel('Bitrate').first().selectOption('320');
        await page.locator('#rate').waitFor();
      } else {
        await go(page, view);
        await page.locator(`#${view}`).waitFor();
      }
      // Through the test tool, so that the policy of the page does not stop it.
      await page.evaluate(AXE);
      const found = await page.evaluate(() => window.axe.run({ runOnly: ['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'] }));
      assert.deepEqual(found.violations.map((v) => [view, v.id, v.nodes.map((n) => n.html)]), []);
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      assert.ok(wide <= 0, `${view} is ${wide} px too wide`);
      if (process.env.SHOTS) await page.screenshot({ path: path.join(process.env.SHOTS, `${width}-${view}.png`), fullPage: !dialogs.includes(view) });
      if (dialogs.includes(view)) await page.keyboard.press('Escape');
    }
    assert.deepEqual(page.errors, []);
    await page.close();
  });
}
