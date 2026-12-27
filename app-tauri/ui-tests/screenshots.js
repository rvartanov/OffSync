'use strict';
// The pictures in docs/images: the real page, with a made-up collection behind it. Nothing here is
// somebody's own. Run: node screenshots.js (BROWSER_CHANNEL=chrome uses an installed Chrome;
// BROWSER_CDP=http://127.0.0.1:9222 one that runs already, for example on a Mac for its own letters).
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const { chromium } = require('playwright');

const ROOT = path.join(__dirname, '../frontend');
const OUT = path.join(__dirname, '../../docs/images');
const TYPES = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.json': 'application/json', '.png': 'image/png' };
const VERSION = JSON.parse(fs.readFileSync(path.join(ROOT, 'changes.json')))[0].version;
const PORT = Number(process.env.PORT || 8765);

/** Runs in the page, in the place of the core. */
function core({ lang, theme, version, rules: shown, watchFirst }) {
  const nl = lang === 'nl';
  const GB = 1e9;
  const SWIM = 'mass:U-1';
  const WATCH = 'mtp:1';
  const CLIP = 'mass:U-2';
  const lists = [
    { id: 'PL-1', title: nl ? 'Baantjes trekken' : 'Swim laps', count: 48, on: [SWIM] },
    { id: 'PL-2', title: nl ? 'Rustige duurloop' : 'Easy long run', count: 126, on: [WATCH, SWIM] },
    { id: 'PL-3', title: nl ? 'Intervallen' : 'Intervals', count: 34, on: [WATCH] },
    { id: 'PL-4', title: nl ? 'Zondagochtend' : 'Sunday morning', count: 72, on: [CLIP] },
    { id: 'PL-5', title: nl ? 'Onderweg' : 'On the road', count: 210, on: [] },
  ];
  const shows = [
    { id: 'feed:1', title: nl ? 'Het Rustige Uur' : 'The Quiet Hour', keep: 3, on: [SWIM, WATCH] },
    { id: 'feed:2', title: nl ? 'Kilometer Nul' : 'Kilometre Zero', keep: 5, on: [WATCH] },
    { id: 'feed:3', title: nl ? 'Sterren voor Beginners' : 'Stars for Beginners', keep: 1, on: [SWIM] },
  ];
  const rule = (r, device) => ({ name: r.title, id: r.id, device, folder: r.title, rip_dir: r.title, source_dir: '', enabled: true,
    ...(r.keep ? { feed: 'https://example.test/feed', keep: r.keep } : {}) });
  const rules = (all) => all.flatMap((r) => (r.on.length ? r.on : ['']).map((d) => rule(r, d)));
  const device = (kind, name, alias, id, more) => ({ kind, name, alias, uuid: kind === 'mass' ? id : '', serial: kind === 'mtp' ? id : '',
    enabled: true, bitrate: 192, only_new: false, auto_sync: true, auto_eject: kind === 'mass', ...more });
  const cfg = {
    version: 2, revision: 0, rip_base: '~/Music/OffSync', paused: false, prune_rip: false, downloads: 5, look_every: 5, check_updates: true, language: lang, theme, live: true,
    devices: [device('mass', 'SWIM PRO', nl ? 'Zwemmen (Shokz)' : 'Swimming (Shokz)', 'U-1'),
      device('mtp', 'Garmin Forerunner', nl ? 'Hardlopen (Garmin)' : 'Running (Garmin)', '1'),
      device('mass', 'MP3 PLAYER', '', 'U-2', { bitrate: 320 })],
    playlists: rules([...lists.slice(0, 4), ...shows].filter((r) => !shown || shown.includes(r.id))),
    links: [['l1', 'youtube', 'apple', nl ? 'Rustige duurloop' : 'Easy long run'], ['l2', 'apple', 'youtube', nl ? 'Zondagochtend' : 'Sunday morning']]
      .map(([id, from, to, name]) => ({ id, enabled: true, remove: false, source: { service: from, id: 'A', name }, target: { service: to, id: 'B', name } })),
  };
  const songs = ['Paper Lanterns - North of Noon', 'The Tide Tables - Slow Harbour', 'Mira Voss - Second Wind', 'Copper Kites - Long Way Round',
    'Ada & the Meadow - Blue Hour', 'Low Lights - Kilometre Ten', 'Juno Park - Glass River', 'The Tide Tables - Undertow'];
  const episodes = nl
    ? ['2030-01-14 Waarom stilte zo hard klinkt', '2030-01-07 Een uur zonder telefoon', '2029-12-31 Terugkijken zonder lijstjes']
    : ['2030-01-14 Why silence sounds so loud', '2030-01-07 An hour without a phone', '2029-12-31 Looking back without lists'];
  const idle = { running: false, progress: '', device: '', id: '', done: 0, of: 0, rule: null, now: [], next: [], waiting: 0, after: [] };
  const song = (id, line, seconds) => ({ id, title: line.split(' - ')[1], artist: line.split(' - ')[0], album: '', seconds });
  const matches = [
    { song: song('a1', songs[2], 214), at: 0, pick: null, skip: false, offers: [{ song: song('y1', `${songs[2]} (Live)`, 247), sure: 'doubtful' }] },
    { song: song('a2', songs[0], 201), at: 1, pick: song('y2', songs[0], 201), skip: false, offers: [] },
  ];
  const state = {
    signed_in: true, apple: true, apple_in: true, link: { running: false, progress: '' },
    links: { l1: { found: 125, other: 0, open: 1, missing: 0, skipped: 0 }, l2: { found: 72, other: 0, open: 0, missing: 0, skipped: 0 } },
    links_last: { l1: nl ? '14-01-2030 08:05  Laatst bijgewerkt: 2 toegevoegd, 0 weggehaald.' : '14-01-2030 08:05  Last updated: 2 added, 0 taken out.',
      l2: nl ? '14-01-2030 08:05  Laatst bijgewerkt: 0 toegevoegd, 0 weggehaald.' : '14-01-2030 08:05  Last updated: 0 added, 0 taken out.' },
    download: { ...idle }, podcast: { ...idle }, sync: { ...idle }, log: [],
    latest: nl ? '14-01-2030 08:05  Alles is bijgewerkt.' : '14-01-2030 08:05  Everything is up to date.',
    watch_error: null, broken: [], missed: [], fresh: { offsync: null, changes: { nl: [], en: [] }, downloader: null, known: false },
    paired: [{ connected: true, stand: 'done', room: { free: 27.4 * GB, total: 32 * GB } }, { connected: true, stand: 'done', room: { free: 5.1 * GB, total: 8 * GB } },
      { connected: false, stand: 'done', room: { free: 11.2 * GB, total: 16 * GB } }],
    volumes: [{ name: 'SWIM PRO', uuid: 'U-1', path: '/x', free: 27.4 * GB, total: 32 * GB }],
    watch: { label: 'Garmin Forerunner', serial: '1', free: 5.1 * GB, total: 8 * GB },
  };
  if (watchFirst) for (const list of [cfg.devices, state.paired]) list.unshift(...list.splice(1, 1));
  const have = {}; // what is there already, for a picture halfway
  Object.assign(window, { cfg, state, have, SWIM, WATCH, shotSongs: songs, shotEpisodes: episodes });
  const all = [...lists, ...shows];
  const total = (r) => r.count || r.keep;
  const weigh = (r, rate) => total(r) * (r.keep ? 45e6 : 5.2e6 * rate / 192);
  const answers = {
    get_config: () => window.cfg, get_status: () => ({ ...state, revision: window.cfg.revision }), get_startup: () => true,
    space: ({ cfg: now }) => ['', SWIM, WATCH, CLIP].map((place) => {
      const rate = place ? now.devices.find((d) => place === `${d.kind}:${d.serial || d.uuid}`).bitrate : 256;
      const here = all.filter((r) => now.playlists.some((p) => p.id === r.id && (!place || p.device === place)));
      const own = here.map((r) => [r.id, weigh(r, rate)]);
      const needs = own.reduce((sum, r) => sum + r[1], 0);
      // What is on the device already takes no new room.
      const filled = own.filter(([id]) => cfg.playlists.some((p) => p.id === id && p.device === place)).reduce((sum, r) => sum + r[1], 0);
      return { device: place, filled, needs, rules: own, songs: here.map((r) => [r.id, (have[place] || {})[r.id] ?? total(r), total(r)]) };
    }),
    fetch_playlists: () => lists.map(({ id, title, count }) => ({ id, title, count })),
    rule_songs: ({ id }) => (id.startsWith('feed') ? episodes : songs).map((name) => ({ name, here: true })),
    link_matches: () => matches,
    podcast_search: () => [],
    versions: () => [{ name: 'OffSync', version }, { name: 'yt-dlp', version: '2030.01.10' }],
    check_update: () => state.fresh,
  };
  window.__TAURI__ = { core: { invoke: async (name, args) => structuredClone(answers[name] ? answers[name](args) : null) } };
}

/** Downloading, and writing to the headset at the same time. */
function busy() {
  const { state, have, shotSongs: s, shotEpisodes: e, SWIM, WATCH, cfg } = window;
  const nl = cfg.language === 'nl';
  const file = (i) => `${s[i]}.m4a`;
  have[''] = { 'PL-1': 31 };
  have[SWIM] = { 'PL-1': 29 };
  Object.assign(state.download, { running: true, progress: `${cfg.playlists[0].name}, 31 ${nl ? 'van' : 'of'} 48: ${s[3]}`, done: 31, of: 48, rule: { id: 'PL-1', device: '' }, now: s.slice(3, 8), next: s.slice(0, 2), waiting: 12, after: [{ id: 'PL-3', device: '' }] });
  Object.assign(state.podcast, { running: true, progress: e[0], done: 1, of: 3, rule: { id: 'feed:1', device: '' }, now: e.slice(0, 1), next: e.slice(1, 3), waiting: 2, after: [{ id: 'feed:2', device: '' }] });
  Object.assign(state.sync, { running: true, progress: nl ? `Kopiëren 30 van 48: ${file(2)}` : `Copying 30 of 48: ${file(2)}`, device: SWIM, done: 30, of: 48, rule: { id: 'PL-1', device: SWIM }, now: [file(2)], next: [], waiting: 0,
    after: [{ id: 'feed:1', device: SWIM }, { id: 'PL-2', device: WATCH }] });
  state.paired[0].stand = 'syncing';
  state.paired[1].stand = 'behind';
  state.latest = nl ? '14-01-2030 08:05  OffSync downloadt en kopieert tegelijk.' : '14-01-2030 08:05  OffSync downloads and copies at the same time.';
}

const open = (selector) => (page) => page.locator(selector).first().click();
// The window is as high as the page, or ends below `until`.
const SHOTS = [
  { name: 'playlists', view: 'playlists', rules: ['PL-1', 'PL-2'], dark: true },
  { name: 'rule', view: 'playlists', height: 900, act: async (page) => {
    // Not with the mouse, because that scrolls the page behind it.
    await page.evaluate(() => document.getElementById('rule-new').click());
    await page.locator('#remote input').nth(4).check();
    await page.locator('#rule-devices input').nth(0).check();
    await page.locator('#rule-devices input').nth(1).check();
    await page.locator('#rule-room p').nth(1).waitFor();
  } },
  { name: 'player', view: 'devices', until: '#paired > :nth-child(1)' },
  { name: 'watch', view: 'devices', watchFirst: true, until: '#paired > :nth-child(1)' },
  { name: 'queue', view: 'queue', before: busy, until: '#queue' },
  { name: 'podcasts', view: 'podcasts', rules: ['feed:1', 'feed:2'], act: open('#podcast-rules summary') },
  { name: 'songshift', view: 'services', act: open('#links summary'), until: '#services' },
];

/** The picture in a plain window, with room around it for the shadow. */
const frame = (png, dark, width, height) => `<!doctype html><style>
  body { margin: 0; padding: 28px 44px 60px; width: ${width}px; font: 600 13px system-ui; }
  div { border-radius: 12px; overflow: hidden; box-shadow: 0 0 0 1px ${dark ? '#ffffff2e' : '#00000026'}, 0 18px 40px #00000052; background: ${dark ? '#262a31' : '#e9ecef'}; }
  p { margin: 0; height: 36px; line-height: 36px; text-align: center; color: ${dark ? '#c9ced6' : '#4a5058'}; position: relative; }
  i { position: absolute; top: 12px; width: 12px; height: 12px; border-radius: 50%; }
  img { display: block; width: ${width}px; height: ${height}px; }</style>
  <div><p><i style="left:14px;background:#ff5f57"></i><i style="left:34px;background:#febc2e"></i><i style="left:54px;background:#28c840"></i>OffSync</p>
  <img src="data:image/png;base64,${png.toString('base64')}"></div>`;

async function main() {
  const server = http.createServer((req, res) => {
    const file = path.join(ROOT, path.normalize(req.url === '/' ? '/index.html' : req.url));
    if (!file.startsWith(ROOT) || !fs.existsSync(file)) { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'content-type': TYPES[path.extname(file)] || 'application/octet-stream' });
    fs.createReadStream(file).pipe(res);
  });
  await new Promise((ready) => { server.listen(PORT, '127.0.0.1', ready); });
  const browser = process.env.BROWSER_CDP ? await chromium.connectOverCDP(process.env.BROWSER_CDP)
    : await chromium.launch({ channel: process.env.BROWSER_CHANNEL || undefined });
  const context = await browser.newContext({ deviceScaleFactor: 2 });
  const only = process.argv.slice(2);
  // One after the other: side by side a headless Chrome mixes up the pictures.
  for (const lang of ['en', 'nl']) {
    fs.mkdirSync(path.join(OUT, lang), { recursive: true });
    for (const shot of SHOTS.filter((s) => !only.length || only.includes(s.name))) {
      for (const theme of shot.dark ? ['light', 'dark'] : ['light']) {
        const width = 980;
        let height = shot.height || 720;
        const page = await context.newPage();
        page.setDefaultTimeout(8000);
        page.on('pageerror', (e) => { throw e; });
        await page.setViewportSize({ width, height });
        await page.clock.setFixedTime('2030-01-14T08:05:00');
        await page.addInitScript(core, { lang, theme, version: VERSION, rules: shot.rules, watchFirst: shot.watchFirst });
        await page.goto(`http://127.0.0.1:${PORT}/#${shot.view}`);
        await page.locator('#rules h3, #podcast-rules h3').first().waitFor({ state: 'attached' });
        if (shot.before) await page.evaluate(shot.before);
        await page.waitForTimeout(2200); // the page asks for its state every two seconds
        if (shot.act) await shot.act(page);
        await page.waitForTimeout(300);
        if (!shot.height) {
          height = await page.evaluate((until) => Math.ceil(until
            ? document.querySelector(until).getBoundingClientRect().bottom + scrollY + 10 : document.querySelector('footer').getBoundingClientRect().bottom + scrollY), shot.until);
          await page.setViewportSize({ width, height });
          await page.evaluate(() => scrollTo(0, 0));
          await page.waitForTimeout(300);
        }
        const png = await page.screenshot({ animations: 'disabled', caret: 'hide' });
        await page.close();
        const around = await context.newPage();
        await around.setViewportSize({ width: width + 88, height: height + 36 + 88 });
        await around.setContent(frame(png, theme === 'dark', width, height));
        const cdp = await context.newCDPSession(around);
        await cdp.send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } });
        const { data } = await cdp.send('Page.captureScreenshot', { format: 'webp', quality: 88, captureBeyondViewport: true,
          clip: { x: 0, y: 0, width: width + 88, height: height + 36 + 88, scale: 1 } });
        const file = path.join(OUT, lang, `${shot.name}${theme === 'dark' ? '-dark' : ''}.webp`);
        fs.writeFileSync(file, Buffer.from(data, 'base64'));
        console.log(path.relative(process.cwd(), file), Math.round(fs.statSync(file).size / 1024), 'kB');
        await around.close();
      }
    }
  }
  await context.close();
  await browser.close();
  server.close();
}
main().catch((e) => { console.error(e); process.exit(1); });
