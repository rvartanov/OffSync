const invoke = window.__TAURI__.core.invoke;
let cfg = null;
let status = null;
let remote = [];
let remoteStatus = '';

const $ = (id) => document.getElementById(id);
const L = (nl, en) => (cfg && cfg.language === 'en' ? en : nl);

function applyLanguage() {
  document.querySelectorAll('[data-nl]').forEach((el) => {
    el.textContent = L(el.dataset.nl, el.dataset.en);
  });
  document.documentElement.lang = cfg.language;
}

async function save() { await invoke('set_config', { cfg }); }

function renderRules() {
  const box = $('rules');
  box.innerHTML = '';
  cfg.playlists.forEach((rule, idx) => {
    const div = document.createElement('div');
    div.className = 'rule';
    div.innerHTML = `
      <div class="row">
        <label><input type="checkbox" data-f="enabled" ${rule.enabled ? 'checked' : ''}>
          <strong></strong></label>
        <span class="meta"></span>
        <div class="spacer"></div>
        <label><input type="checkbox" data-f="to_shokz" ${rule.to_shokz ? 'checked' : ''}> Shokz</label>
        <label><input type="checkbox" data-f="to_garmin" ${rule.to_garmin ? 'checked' : ''}> Garmin</label>
      </div>
      <div class="fields">
        <label>${L('Map op Shokz', 'Folder on Shokz')}
          <input type="text" data-f="dest_dir"></label>
        <label>${L('Map op Garmin', 'Folder on Garmin')}
          <input type="text" data-f="garmin_dir"></label>
        <label>${L('Rip-map in syncfolder', 'Rip folder in sync folder')}
          <span class="row"><input type="text" data-f="rip_dir">
          <button type="button" class="browse-rule">${L('Bladeren…', 'Browse…')}</button></span></label>
        <label>Bitrate
          <select data-f="bitrate">
            <option value="0">${L('apparaat-standaard', 'device default')}</option>
            <option value="128">128 kbps</option><option value="192">192 kbps</option>
            <option value="256">256 kbps</option><option value="320">320 kbps</option>
          </select></label>
      </div>`;
    div.querySelector('strong').textContent = rule.name;
    div.querySelector('.meta').textContent = rule.id;
    div.querySelectorAll('input').forEach((input) => {
      const f = input.dataset.f;
      if (input.type === 'text' || input.tagName === 'SELECT') input.value = rule[f] ?? '';
      if (f === 'bitrate') input.value = String(rule.bitrate || 0);
      input.addEventListener('change', async () => {
        cfg.playlists[idx][f] = input.type === 'checkbox' ? input.checked
          : (f === 'bitrate' ? parseInt(input.value, 10) : input.value);
        await save();
      });
    });
    div.querySelector('.browse-rule').addEventListener('click', () => {
      openFolderBrowser(cfg.rip_base, async (picked) => {
        // Binnen de syncfolder: relatieve naam bewaren, anders absoluut pad
        const base = cfg.rip_base.replace(/^~/, '');
        cfg.playlists[idx].rip_dir = picked.includes('/Music/OffSync/')
          ? picked.split('/Music/OffSync/')[1] : picked;
        cfg.playlists[idx].source_dir = picked.includes('/Music/OffSync/') ? '' : picked;
        await save();
        renderRules();
      });
    });
    box.appendChild(div);
  });
}

function renderRemote() {
  const query = ($('remote-search').value || '').toLowerCase();
  const shown = remote.filter((pl) => pl.title.toLowerCase().includes(query));
  $('remote-title').hidden = remote.length === 0;
  $('remote-tools').hidden = remote.length === 0;
  $('remote-search').placeholder = L('Zoek in playlists…', 'Search playlists…');
  const selected = remote.filter((pl) => cfg.playlists.some((r) => r.id === pl.id)).length;
  $('remote-count').textContent = remote.length
    ? `${shown.length} ${L('van', 'of')} ${remote.length} · ${selected} ${L('aangevinkt', 'ticked')}` : '';
  $('remote-empty').textContent = remote.length === 0
    ? (remoteStatus || L('Log eerst in en haal je playlists op; daarna kun je hier doorheen bladeren en aanvinken welke meedoen.',
        'Log in first and fetch your playlists; then browse them here and tick the ones to include.'))
    : (shown.length === 0 ? L('Geen playlist gevonden voor deze zoekopdracht.', 'No playlist matches this search.') : remoteStatus);
  const box = $('remote-list');
  box.innerHTML = '';
  shown.forEach((pl) => {
    const label = document.createElement('label');
    label.className = 'block';
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    cb.checked = cfg.playlists.some((r) => r.id === pl.id);
    cb.addEventListener('change', async () => {
      if (cb.checked) {
        const name = pl.title.replace('MegaVibe - Shokz ', '');
        cfg.playlists.push({
          name, id: pl.id, rip_dir: pl.title.replace(/[\\/:*?"<>|]/g, '-'), source_dir: '',
          dest_dir: name, garmin_dir: name,
          enabled: true, to_shokz: true, to_garmin: false,
        });
      } else {
        cfg.playlists = cfg.playlists.filter((r) => r.id !== pl.id);
      }
      await save();
      renderRules();
      renderRemote();
    });
    const meta = pl.count ? ` · ${pl.count} ${L('nummers', 'tracks')}` : '';
    label.append(cb, document.createTextNode(pl.title + meta));
    box.appendChild(label);
  });
}

function devicePresent(dev) {
  if (!status) return false;
  if (dev.kind === 'mtp') {
    return status.mtp.some((d) => (dev.serial && d.serial === dev.serial) || d.label === dev.name);
  }
  return status.volumes.some((v) => (dev.uuid && v.uuid === dev.uuid) || v.name === dev.name);
}

function renderDevices() {
  const paired = $('paired');
  paired.innerHTML = '';
  cfg.devices.forEach((dev, idx) => {
    const div = document.createElement('div');
    div.className = 'device row';
    const present = devicePresent(dev);
    div.innerHTML = `
      <span>${dev.kind === 'mtp' ? '⌚' : '🎧'}</span>
      <div><div class="name"></div><div class="meta sub"></div></div>
      <div class="spacer"></div>
      <span class="sub">${present ? '● ' + L('aangesloten', 'connected') : '○ ' + L('niet aangesloten', 'not connected')}</span>
      <label><input type="checkbox" ${dev.enabled ? 'checked' : ''}></label>`;
    div.querySelector('.name').textContent = dev.name;
    div.querySelector('.meta').textContent = dev.kind === 'mtp'
      ? `Garmin (MTP) · ${dev.serial}` : `USB · ${dev.uuid}`;
    div.querySelector('input').addEventListener('change', async (e) => {
      cfg.devices[idx].enabled = e.target.checked;
      await save();
    });
    paired.appendChild(div);
  });

  const vols = $('volumes');
  vols.innerHTML = '';
  (status ? status.volumes : []).forEach((vol) => {
    const div = document.createElement('div');
    div.className = 'device row';
    div.innerHTML = `<span></span><div class="spacer"></div>
      <button>${L('Koppel als Shokz', 'Pair as Shokz')}</button>`;
    div.querySelector('span').textContent =
      `${vol.name} · ${vol.free_gb.toFixed(1)} GB ${L('vrij', 'free')}`;
    div.querySelector('button').addEventListener('click', async () => {
      cfg.devices = cfg.devices.filter((d) => d.kind !== 'mass');
      cfg.devices.push({ kind: 'mass', name: vol.name, uuid: vol.uuid, serial: '', enabled: true });
      cfg.volume_name = vol.name;
      cfg.volume_uuid = vol.uuid;
      await save();
      renderDevices();
    });
    vols.appendChild(div);
  });

  const mtp = $('mtp');
  mtp.innerHTML = '';
  const devices = status ? status.mtp : [];
  if (devices.length === 0) {
    mtp.innerHTML = `<p class="hint">${L('Geen MTP-apparaat gevonden. Sluit het horloge met de datakabel aan.',
                                         'No MTP device found. Connect the watch with its data cable.')}</p>`;
  }
  devices.forEach((dev) => {
    const div = document.createElement('div');
    div.className = 'device row';
    div.innerHTML = `<span></span><div class="spacer"></div>
      <button>${L('Koppel als Garmin', 'Pair as Garmin')}</button>`;
    div.querySelector('span').textContent = `${dev.label} · ${dev.serial}`;
    div.querySelector('button').addEventListener('click', async () => {
      cfg.devices = cfg.devices.filter((d) => d.kind !== 'mtp');
      cfg.devices.push({ kind: 'mtp', name: dev.label, uuid: '', serial: dev.serial, enabled: true });
      await save();
      renderDevices();
    });
    mtp.appendChild(div);
  });
}

function renderSettings() {
  $('opt-ripbase').value = cfg.rip_base;
  $('opt-daily').checked = cfg.daily_rip;
  $('opt-prune').checked = cfg.prune_rip;
  $('opt-paused').checked = cfg.paused;
  $('opt-eject').checked = cfg.auto_eject;
  $('opt-lang').value = cfg.language;
  $('opt-bitrate-shokz').value = String(cfg.bitrate_shokz || 256);
  $('opt-bitrate-garmin').value = String(cfg.bitrate_garmin || 192);
}

let wasLoggedIn = false;
let autoFetched = false;
async function autoFetchPlaylists() {
  if (autoFetched) return;
  autoFetched = true;
  try {
    remoteStatus = L('Playlists ophalen…', 'Fetching playlists…');
    renderRemote();
    remote = await invoke('fetch_playlists');
    remoteStatus = `${remote.length} ${L('playlists opgehaald', 'playlists fetched')}`;
    renderRemote();
  } catch (e) {
    autoFetched = false;
    remoteStatus = String(e);
    renderRemote();
  }
}

async function refreshStatus() {
  status = await invoke('get_status');
  if (status.logged_in && !wasLoggedIn) autoFetchPlaylists();
  wasLoggedIn = status.logged_in;
  $('busy').textContent = status.busy || '';
  $('btn-cancel-rip').hidden = !status.rip_running;
  $('rip-progress').textContent = status.rip_running
    ? 'Rip: ' + (status.rip_progress || '') : '';
  $('sync-progress').textContent = status.sync_running
    ? 'Sync: ' + (status.sync_progress || '') : '';
  $('progress').textContent = status.progress || L('Klaar', 'Ready');
  $('login-dot').className = 'dot ' + (status.logged_in ? 'ok' : 'warn');
  $('login-text').textContent = status.logged_in
    ? L('Ingelogd op YouTube', 'Logged in to YouTube')
    : L('Niet ingelogd', 'Not logged in');
  $('btn-login').hidden = status.logged_in;
  $('btn-logout').hidden = !status.logged_in;
  $('btn-fetch').hidden = !status.logged_in;
  $('log').textContent = status.log.join('\n');
  renderDevices();
}

async function init() {
  cfg = await invoke('get_config');
  applyLanguage();
  renderRules();
  renderSettings();
  renderRemote();
  renderSyncFolders();
  const deps = await invoke('dep_versions');
  $('deps').innerHTML = deps.map((d) => `<div class="sub">${d.name}: ${d.version}</div>`).join('');
  await refreshStatus();
  setInterval(refreshStatus, 2000);
}

document.querySelectorAll('nav button').forEach((btn) => {
  btn.addEventListener('click', () => {
    document.querySelectorAll('nav button').forEach((b) => b.classList.remove('active'));
    btn.classList.add('active');
    ['playlists', 'devices', 'settings', 'log'].forEach((t) => {
      $('tab-' + t).hidden = t !== btn.dataset.tab;
    });
  });
});

$('btn-rip').addEventListener('click', () => invoke('start_rip'));
$('btn-cancel-rip').addEventListener('click', () => invoke('cancel_rip'));
$('btn-sync').addEventListener('click', () => invoke('start_sync', { dryRun: false }));
$('btn-dry').addEventListener('click', () => invoke('start_sync', { dryRun: true }));
$('btn-login').addEventListener('click', () => invoke('open_login'));
$('btn-logout').addEventListener('click', async () => { await invoke('logout'); refreshStatus(); });
$('btn-fetch').addEventListener('click', async () => {
  try {
    remoteStatus = L('Playlists ophalen…', 'Fetching playlists…');
    renderRemote();
    remote = await invoke('fetch_playlists');
    remoteStatus = `${remote.length} ${L('playlists opgehaald', 'playlists fetched')}`;
    renderRemote();
  } catch (e) {
    remoteStatus = String(e);
    renderRemote();
  }
});
$('btn-detect').addEventListener('click', refreshStatus);
$('btn-chrome').addEventListener('click', async () => {
  await invoke('import_chrome_session');
  refreshStatus();
});
$('btn-updates').addEventListener('click', async () => {
  $('update-note').textContent = L('Controleren…', 'Checking…');
  $('update-note').textContent = await invoke('check_updates');
  const deps = await invoke('dep_versions');
  $('deps').innerHTML = deps.map((d) => `<div class="sub">${d.name}: ${d.version}</div>`).join('');
});
$('btn-ripbase-save').addEventListener('click', async () => {
  cfg.rip_base = $('opt-ripbase').value;
  await save();
});
[['opt-daily', 'daily_rip'], ['opt-prune', 'prune_rip'],
 ['opt-paused', 'paused'], ['opt-eject', 'auto_eject']].forEach(([id, field]) => {
  $(id).addEventListener('change', async (e) => {
    cfg[field] = e.target.checked;
    await save();
  });
});
[['opt-bitrate-shokz', 'bitrate_shokz'], ['opt-bitrate-garmin', 'bitrate_garmin']]
  .forEach(([id, field]) => {
    $(id).addEventListener('change', async (e) => {
      cfg[field] = parseInt(e.target.value, 10);
      await save();
    });
  });
$('opt-lang').addEventListener('change', async (e) => {
  cfg.language = e.target.value;
  await save();
  applyLanguage();
  renderRules();
  renderSettings();
  renderRemote();
  renderSyncFolders();
  refreshStatus();
});

let folderCurrent = '';
let folderCallback = null;
async function openFolderBrowser(start, callback) {
  folderCallback = callback;
  $('folder-modal-title').textContent = L('Kies een map', 'Choose a folder');
  $('folder-modal').hidden = false;
  await showFolder(start || cfg.rip_base);
}
async function showFolder(path) {
  folderCurrent = path;
  $('folder-current').textContent = path;
  const entries = await invoke('list_folders', { path });
  const box = $('folder-list');
  box.innerHTML = entries.length === 0
    ? `<p class="hint">${L('Geen submappen hier.', 'No subfolders here.')}</p>` : '';
  entries.forEach((e) => {
    const div = document.createElement('div');
    div.className = 'device row';
    div.innerHTML = `<span>📁</span><span class="name"></span>
      <span class="sub">${e.audio_count} ${L('nummers', 'tracks')} · ${e.size_mb.toFixed(0)} MB</span>
      <div class="spacer"></div><button>${L('Openen', 'Open')}</button>`;
    div.querySelector('.name').textContent = e.name;
    div.querySelector('button').addEventListener('click', () => showFolder(e.path));
    box.appendChild(div);
  });
}
$('folder-close').addEventListener('click', () => { $('folder-modal').hidden = true; });
$('folder-up').addEventListener('click', () => {
  const parent = folderCurrent.replace(/\/+$/, '').split('/').slice(0, -1).join('/');
  if (parent) showFolder(parent);
});
$('folder-select').addEventListener('click', async () => {
  $('folder-modal').hidden = true;
  if (folderCallback) await folderCallback(folderCurrent);
});
$('folder-pick-native').addEventListener('click', async () => {
  const picked = await invoke('pick_folder', { start: folderCurrent });
  if (picked) showFolder(picked);
});
$('remote-search').addEventListener('input', renderRemote);
$('btn-ripbase-browse').addEventListener('click', async () => {
  const picked = await invoke('pick_folder', { start: cfg.rip_base });
  if (picked) {
    cfg.rip_base = picked;
    $('opt-ripbase').value = picked;
    await save();
    renderSyncFolders();
  }
});
async function renderSyncFolders() {
  const entries = await invoke('list_folders', { path: cfg.rip_base });
  const box = $('syncfolders');
  box.innerHTML = entries.length === 0
    ? `<p class="hint">${L('Nog geen mappen in de syncfolder.', 'No folders in the sync folder yet.')}</p>` : '';
  entries.forEach((e) => {
    const div = document.createElement('div');
    div.className = 'device row';
    div.innerHTML = `<span>📁</span><span class="name"></span>
      <span class="sub">${e.audio_count} ${L('nummers', 'tracks')} · ${e.size_mb.toFixed(0)} MB</span>`;
    div.querySelector('.name').textContent = e.name;
    box.appendChild(div);
  });
}

init();
