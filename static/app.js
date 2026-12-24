"use strict";
let T = {}, state = null, ytPlaylists = null;
const $ = (s, el=document) => el.querySelector(s);
const t = k => T[k] || k;
const esc = s => String(s ?? "").replace(/[&<>"']/g,
  c => ({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c]));

async function api(path, body) {
  const r = await fetch(path, body ? {
    method: "POST", headers: {"Content-Type": "application/json"},
    body: JSON.stringify(body)} : undefined);
  const data = await r.json();
  if (!r.ok) throw new Error(data.error || t("error.generic"));
  return data;
}

function applyTexts() {
  document.querySelectorAll("[data-i18n]").forEach(el => {
    el.textContent = t(el.dataset.i18n);
  });
  document.title = t("app.title");
}

function gb(bytes) {
  return bytes == null ? "—" : (bytes / 1e9).toFixed(1).replace(".", ",") + " GB";
}

function renderStatus() {
  const v = state.volume, cfg = state.config;
  const last = state.log[state.log.length - 1] || "—";
  $("#status-card").innerHTML = `
    <div class="ds-row"><span>${esc(t("status.volume"))}: <strong>${esc(v.name || "—")}</strong></span>
      <span class="ds-badge ${v.present ? "ds-badge--ok" : "ds-badge--neutral"}">
      ${v.present ? "● " + esc(t("status.present")) : "○ " + esc(t("status.absent"))}</span></div>
    <div class="ds-row"><span>${cfg.paused ? "⏸ " + esc(t("status.paused"))
      : "▶ " + esc(t("status.active"))}</span>
      <span class="ds-row__v">${v.present
        ? `${gb(v.free_bytes)} ${esc(t("status.free"))} ${esc(t("status.of"))} ${gb(v.total_bytes)}`
        : "—"}</span></div>
    <div class="ds-hint">${esc(t("status.lastlog"))}: ${esc(last)}</div>`;
  $("#log").textContent = state.log.join("\n");
}

function ruleHtml(rule, i) {
  const subs = state.rip_subdirs.map(d =>
    `<option value="${esc(d.name)}">${esc(d.name)} (${d.files})</option>`).join("");
  const yts = ytPlaylists ? ytPlaylists.map(p =>
    `<option value="${esc(p.id)}">${esc(p.title)}${p.count ? ` (${p.count})` : ""}</option>`).join("") : "";
  return `<div class="ds-card app-card app-rule" data-rule="${i}">
    <div class="app-rule-head">
      <strong>${esc(rule.name || rule.dest_dir || "#" + (i + 1))}</strong>
      <label class="ds-check"><input type="checkbox" class="r-enabled"
        ${rule.enabled === false ? "" : "checked"}> ${esc(t("rules.enabled"))}</label>
      <button class="ds-btn r-remove" type="button">${esc(t("rules.remove"))}</button>
    </div>
    <div class="ds-field"><label class="ds-label">${esc(t("rules.name"))}</label>
      <input class="ds-input r-name" type="text" value="${esc(rule.name || "")}"></div>
    <div class="ds-field"><label class="ds-label">${esc(t("rules.source"))}</label>
      <select class="ds-input r-source-pick">
        <option value="">${esc(t("rules.source.pick"))}</option>${subs}</select>
      <input class="ds-input r-source" type="text"
        placeholder="${esc(t("rules.source.free"))}"
        value="${esc(rule.source_dir || rule.rip_dir || "")}"></div>
    <div class="ds-field"><label class="ds-label">${esc(t("rules.playlist"))}</label>
      <input class="ds-input r-playlist" type="text" value="${esc(rule.id || "")}"
        placeholder="https://music.youtube.com/playlist?list=…">
      ${ytPlaylists ? `<select class="ds-input r-playlist-pick">
        <option value="">${esc(t("rules.playlist.pick"))}</option>${yts}</select>`
      : `<button class="ds-btn r-playlist-load" type="button">${esc(t("rules.playlist.load"))}</button>`}
    </div>
    <div class="ds-field"><label class="ds-label">${esc(t("rules.dest"))}</label>
      <input class="ds-input r-dest" type="text" value="${esc(rule.dest_dir || "")}"></div>
  </div>`;
}

function renderRules() {
  $("#rules").innerHTML = state.config.playlists.map(ruleHtml).join("");
  document.querySelectorAll(".app-rule").forEach(card => {
    $(".r-remove", card).onclick = () => card.remove();
    $(".r-source-pick", card).onchange = e => {
      if (e.target.value) $(".r-source", card).value = e.target.value;
    };
    const pick = $(".r-playlist-pick", card);
    if (pick) pick.onchange = e => {
      if (e.target.value) $(".r-playlist", card).value = e.target.value;
    };
    const load = $(".r-playlist-load", card);
    if (load) load.onclick = async () => {
      load.disabled = true;
      try {
        ytPlaylists = (await api("/api/yt-playlists")).playlists;
        collectRules(); renderRules();
      } catch (e) { $("#rules-result").textContent = e.message; }
    };
  });
}

function collectRules() {
  const base = (state.config.rip_base || "").replace(/\/$/, "");
  state.config.playlists = [...document.querySelectorAll(".app-rule")].map(card => {
    const src = $(".r-source", card).value.trim();
    const isPath = src.startsWith("/") || src.startsWith("~");
    return {
      name: $(".r-name", card).value.trim(),
      id: $(".r-playlist", card).value.trim(),
      rip_dir: isPath ? "" : src,
      source_dir: isPath ? src : "",
      dest_dir: $(".r-dest", card).value.trim(),
      enabled: $(".r-enabled", card).checked,
    };
  });
  return state.config.playlists;
}

function renderSettings() {
  const cfg = state.config;
  for (const k of ["paused", "auto_eject", "prune_rip"])
    $("#tgl-" + k).checked = !!cfg[k];
  for (const k of ["volume_name", "volume_uuid", "rip_base"])
    $("#set-" + k).value = cfg[k] || "";
}

async function refresh() {
  state = await api("/api/state");
  renderStatus(); renderRules(); renderSettings();
}

async function init() {
  const lang = localStorage.getItem("lang") || "nl";
  document.documentElement.lang = lang;
  T = await (await fetch(`/i18n/${lang}.json`)).json();
  applyTexts();
  $("#set-lang").value = lang;
  const theme = localStorage.getItem("theme") || "";
  if (theme) document.documentElement.dataset.theme = theme;
  $("#set-theme").value = theme;
  await refresh();

  $("#btn-refresh").onclick = refresh;
  for (const k of ["paused", "auto_eject", "prune_rip"])
    $("#tgl-" + k).onchange = async e => {
      state.config = (await api("/api/toggle", {key: k, value: e.target.checked})).config;
      renderStatus();
    };
  $("#btn-add-rule").onclick = () => {
    collectRules();
    state.config.playlists.push({name: "", id: "", rip_dir: "",
      source_dir: "", dest_dir: "", enabled: true});
    renderRules();
  };
  $("#btn-save-rules").onclick = async () => {
    try {
      const r = await api("/api/config", {playlists: collectRules()});
      state.config = r.config; renderRules();
      $("#rules-result").textContent = t("rules.saved");
    } catch (e) { $("#rules-result").textContent = e.message; }
  };
  $("#btn-save-settings").onclick = async () => {
    try {
      const r = await api("/api/config", {
        playlists: collectRules(),
        volume_name: $("#set-volume_name").value,
        volume_uuid: $("#set-volume_uuid").value,
        rip_base: $("#set-rip_base").value});
      state.config = r.config;
      $("#settings-result").textContent = t("rules.saved");
      await refresh();
    } catch (e) { $("#settings-result").textContent = e.message; }
  };
  const runSync = async dry => {
    const out = $("#sync-result");
    out.textContent = t("actions.running");
    try {
      const r = await api("/api/sync", {dry_run: dry});
      out.textContent = r.output[r.output.length - 1] || "";
    } catch (e) { out.textContent = e.message; }
    await refresh();
  };
  $("#btn-sync").onclick = () => runSync(false);
  $("#btn-dry").onclick = () => runSync(true);
  $("#set-lang").onchange = e => {
    localStorage.setItem("lang", e.target.value); location.reload();
  };
  $("#set-theme").onchange = e => {
    localStorage.setItem("theme", e.target.value);
    if (e.target.value) document.documentElement.dataset.theme = e.target.value;
    else delete document.documentElement.dataset.theme;
  };
}
init().catch(e => { document.body.insertAdjacentHTML("beforeend",
  `<p role="alert">${esc(e.message)}</p>`); });
