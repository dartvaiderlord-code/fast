// Copyright 2026 Nautilus contributors. SPDX-License-Identifier: MPL-2.0
(() => {
  "use strict";
  const $ = id => document.getElementById(id);
  const key = "nautilus.home.v1";
  const providers = {
    ddg: "https://duckduckgo.com/?q=",
    ya: "https://ya.ru/search/?text=",
    google: "https://www.google.com/search?q="
  };
  const maxSites = 8;
  const themes = Array.from($("themes").children);
  const defaults = {
    theme: "sea", engine: "ddg", smooth: true, restore: false, home: "", startup: "",
    sites: [
      ["Википедия", "https://ru.wikipedia.org/"],
      ["GitHub", "https://github.com/"],
      ["YouTube", "https://www.youtube.com/"],
      ["Steam", "https://store.steampowered.com/"],
      ["MDN", "https://developer.mozilla.org/"]
    ]
  };
  let data = defaults;
  let editing = -1;
  function address(raw) {
    if (typeof raw !== "string" || !raw || /[\s\\]/.test(raw)) return null;
    const explicit = /^https?:\/\//i.test(raw);
    try {
      const url = new URL(explicit ? raw : "https://" + raw);
      if (!["https:", "http:"].includes(url.protocol) || url.username || url.password) return null;
      if (!explicit && !(url.hostname.includes(".") || url.hostname === "localhost" || url.hostname.startsWith("["))) return null;
      return url.href;
    } catch { return null; }
  }
  function read() {
    try {
      const saved = JSON.parse(localStorage.getItem(key));
      if (saved && themes.some(t => t.dataset.value === saved.theme) &&
          Object.hasOwn(providers, saved.engine) && Array.isArray(saved.sites) &&
          saved.sites.length <= maxSites && saved.sites.every(site =>
            Array.isArray(site) && typeof site[0] === "string" && site[0].length <= 24 &&
            typeof site[1] === "string" && address(site[1]) === site[1])) {
        data = { ...defaults, ...saved, restore: saved.restore === true, smooth: saved.smooth !== false,
          home: address(saved.home) || "", startup: address(saved.startup) || "" };
      }
    } catch { /* A temporary profile may not have persistent storage. */ }
  }
  function save() {
    try {
      localStorage.setItem(key, JSON.stringify(data));
      $("message").textContent = "";
    } catch { $("message").textContent = "Сохранить в профиль не удалось. Изменения действуют в этой вкладке."; }
    render();
  }
  function make(tag, text, parent) {
    const el = document.createElement(tag);
    el.textContent = text;
    parent.appendChild(el);
    return el;
  }
  function openPanel(focusTitle) {
    if (!$("panel").open) $("panel").showModal();
    if (focusTitle) $("title").focus();
  }
  function edit(index) {
    editing = index;
    const site = data.sites[index];
    $("title").value = site ? site[0] : "";
    $("url").value = site ? site[1] : "";
    $("cancel").hidden = !site;
    $("save").textContent = site ? "Сохранить" : "Добавить";
    $("editor").hidden = !site && data.sites.length === maxSites;
    if (site) $("title").focus();
  }
  function render() {
    document.documentElement.dataset.theme = data.theme;
    document.querySelector(".gear").setAttribute("stroke", data.theme === "day" ? "#154252" : "#d7f2f3");
    $("engine").value = data.engine;
    $("restore").checked = data.restore;
    $("smooth").checked = data.smooth;
    for (const t of themes) t.setAttribute("aria-pressed", String(data.theme === t.dataset.value));
    $("links").textContent = "";
    $("edit-list").textContent = "";
    data.sites.forEach(([name, href], index) => {
      const link = make("a", "", $("links"));
      link.href = href;
      link.title = name + " · " + new URL(href).hostname;
      const host = new URL(href).hostname;
      const known = new Map([["ru.wikipedia.org", "W"], ["github.com", "GH"], ["www.youtube.com", "▶"],
                             ["store.steampowered.com", "S"], ["developer.mozilla.org", "M"]]);
      const badge = make("b", known.get(host) || Array.from(name)[0].toUpperCase(), link);
      badge.dataset.host = host;
      badge.setAttribute("aria-hidden", "true");
      make("span", name, link);
      const row = make("div", "", $("edit-list"));
      const rename = make("button", name, row);
      rename.title = "Изменить · " + href;
      rename.onclick = () => edit(index);
      const del = make("button", "×", row);
      del.setAttribute("aria-label", "Удалить «" + name + "»");
      del.onclick = () => { data.sites.splice(index, 1); edit(-1); save(); };
    });
    if (data.sites.length < maxSites) {
      const add = make("button", "", $("links"));
      add.id = "add";
      make("b", "+", add).setAttribute("aria-hidden", "true");
      make("span", "Добавить", add);
      add.onclick = () => { edit(-1); openPanel(true); };
    }
    $("editor").hidden = editing === -1 && data.sites.length === maxSites;
  }
  $("search").onsubmit = event => {
    event.preventDefault();
    const q = $("q").value.trim();
    if (q) location.assign(address(q) || providers[data.engine] + encodeURIComponent(q));
  };
  $("customize").onclick = () => openPanel(false);
  $("close").onclick = () => $("panel").close();
  $("panel").onclose = () => edit(-1);
  $("panel").onkeydown = e => { if (e.key === "Escape") $("panel").close(); };
  $("engine").onchange = () => { data.engine = $("engine").value; save(); };
  for (const t of themes) t.onclick = () => { data.theme = t.dataset.value; save(); };
  $("cancel").onclick = () => edit(-1);
  $("editor").onsubmit = event => {
    event.preventDefault();
    const name = $("title").value.trim();
    const href = address($("url").value.trim());
    if (!name || !href) {
      $("message").textContent = "Введите название и адрес сайта по HTTP или HTTPS.";
      return;
    }
    if (editing !== -1) data.sites[editing] = [name, href];
    else if (data.sites.length < maxSites) data.sites.push([name, href]);
    edit(-1);
    save();
  };
  for (const id of ["restore", "smooth"]) {
    $(id).onchange = () => { data[id] = $(id).checked; save(); };
  }
  $("destinations").onsubmit = e => {
    e.preventDefault();
    const values = {};
    for (const id of ["startup", "home"]) {
      const input = $(id).value.trim();
      const url = input ? address(input) : "";
      if (url === null || url.length > 8192) {
        $("page-info").textContent = "Укажите веб-адрес по HTTP или HTTPS.";
        $(id).focus();
        return;
      }
      values[id] = url;
    }
    Object.assign(data, values);
    save();
    $("page-info").textContent = $("message").textContent || "Адреса сохранены";
  };
  function refresh() {
    read();
    for (const id of ["startup", "home"]) $(id).value = data[id];
    render();
  }
  refresh();
  // Migrate the search provider chosen in 0.10 before the first address-bar query.
  try {
    const raw = localStorage.getItem(key);
    if (raw && !Object.hasOwn(JSON.parse(raw), "smooth")) save();
  } catch {}
  if (location.hash === "#settings") openPanel(false);
  window.addEventListener("pageshow", event => { if (event.persisted && !$("panel").open) refresh(); });
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden && !$("panel").open) refresh();
  });
})();
