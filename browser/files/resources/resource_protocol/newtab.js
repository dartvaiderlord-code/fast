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
  // Keep original labels to switch languages in place. Shortcut names typed
  // by the user and the contents of inputs never enter the dictionary.
  const words = {"Новая вкладка": ["New tab", "Нова вкладка", "Новая ўкладка"],
    "Поиск или адрес сайта": ["Search or enter address", "Пошук або адреса сайту", "Пошук або адрас сайта"],
    "Настройки": ["Settings", "Налаштування", "Налады"],
    "Закрыть": ["Close", "Закрити", "Закрыць"],
    "Частота кадров": ["Frame rate","Частота кадрів","Частата кадраў"],
    "Авто · по режиму": ["Auto · by mode","Авто · за режимом","Аўта · паводле рэжыму"],
    "Язык": ["Language", "Мова", "Мова"],
    "Поиск": ["Search", "Пошук", "Пошук"],
    "Яндекс": ["Yandex", "Яндекс", "Яндэкс"],
    "Прилив": ["Tide", "Приплив", "Прыліў"],
    "Закат": ["Dusk", "Захід сонця", "Заход сонца"],
    "Графит": ["Graphite", "Графіт", "Графіт"],
    "Свет": ["Light", "Світло", "Святло"],
    "Тёмная тема на сайтах": ["Dark mode on websites", "Темна тема на сайтах", "Цёмная тэма на сайтах"],
    "Аналоговая прокрутка · тест": ["Analog scrolling · test","Аналогове прокручування · тест","Аналагавая пракрутка · тэст"],
    "Плавная прокрутка": ["Smooth scrolling", "Плавне прокручування", "Плаўная пракрутка"],
    "Восстанавливать вкладки при запуске": ["Restore tabs at startup", "Відновлювати вкладки під час запуску", "Аднаўляць укладкі пры запуску"],
    "Стартовая и домашняя страницы": ["Startup and home pages", "Початкова й домашня сторінки", "Пачатковая і хатняя старонкі"],
    "При запуске": ["On startup", "Під час запуску", "Пры запуску"],
    "По кнопке «Домой»": ["Home button", "Кнопка «Додому»", "Кнопка «Дадому»"],
    "Применить": ["Apply", "Застосувати", "Ужыць"],
    "Сохранить": ["Save", "Зберегти", "Захаваць"],
    "Отмена": ["Cancel", "Скасувати", "Скасаваць"],
    "Удалить": ["Delete", "Видалити", "Выдаліць"],
    "Наутилус": ["Nautilus", "Наутилус", "Наўтылус"],
    "Настроить": ["Customize", "Налаштувати", "Наладзіць"],
    "Оформление": ["Appearance", "Оформлення", "Афармленне"],
    "Быстрые ссылки": ["Shortcuts", "Швидкі посилання", "Хуткія спасылкі"],
    "Добавить": ["Add", "Додати", "Дадаць"],
    "Название": ["Name", "Назва", "Назва"],
    "Название сайта": ["Site name", "Назва сайту", "Назва сайта"],
    "Адрес сайта": ["Website address", "Адреса сайту", "Адрас сайта"],
    "Перейти": ["Go", "Перейти", "Перайсці"],
    "Википедия": ["Wikipedia", "Вікіпедія", "Вікіпедыя"],
    "Поиск на главной и в адресной строке": ["Search on the home page and in the address bar", "Пошук на головній та в адресному рядку", "Пошук на галоўнай і ў адрасным радку"],
    "Оставьте поле пустым для встроенной страницы. При восстановлении сеанса откроются вкладки с прошлого запуска.": ["Leave blank for the built-in page. Restoring a session opens tabs from the previous launch.", "Залиште поле порожнім для вбудованої сторінки. Відновлення сеансу відкриє попередні вкладки.", "Пакіньце поле пустым для ўбудаванай старонкі. Пры аднаўленні сеанса адкрыюцца папярэднія ўкладкі."],
    "Сохранить в профиль не удалось. Изменения действуют в этой вкладке.": ["Could not save to profile. Changes apply to this tab only.", "Не вдалося зберегти у профілі. Зміни діють лише в цій вкладці.", "Не ўдалося захаваць у профілі. Змены дзейнічаюць толькі ў гэтай укладцы."],
    "Изменить": ["Edit", "Змінити", "Змяніць"],
    "Введите название и адрес сайта по HTTP или HTTPS.": ["Enter a name and an HTTP or HTTPS address.", "Введіть назву й адресу сайту HTTP або HTTPS.", "Увядзіце назву і адрас сайта HTTP або HTTPS."],
    "Укажите веб-адрес по HTTP или HTTPS.": ["Enter an HTTP or HTTPS address.", "Укажіть вебадресу HTTP або HTTPS.", "Укажыце вэб-адрас HTTP або HTTPS."],
    "Адреса сохранены": ["Addresses saved", "Адреси збережено", "Адрасы захаваны"]};
  const texts = [], attrs = [];
  for (const el of document.querySelectorAll("title,body *")) {
    for (const node of el.childNodes) {
      if (node.nodeType === 3 && Object.hasOwn(words, node.data)) texts.push([node,node.data]);
    }
    for (const key of ["placeholder","aria-label"]) {
      const value = el.getAttribute(key);
      if (Object.hasOwn(words, value)) attrs.push([el,key,value]);
    }
  }
  function t(text) {
    const index = ["en","uk","be"].indexOf(data.language);
    return index < 0 ? text : (words[text]?.[index] || text);
  }
  const themes = Array.from($("themes").children);
  const defaults = {
    theme: "sea", language: "ru", dark_sites: false, engine: "ddg", fps: 0, smooth: true, analog: false, restore: false, home: "", startup: "",
    sites: [
      ["Википедия", "https://ru.wikipedia.org/"],
      ["GitHub", "https://github.com/"],
      ["YouTube", "https://www.youtube.com/"],
      ["Steam", "https://store.steampowered.com/"],
      ["MDN", "https://developer.mozilla.org/"]
    ]
  };
  let data = { ...defaults };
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
  function preferences() {
    try {
      const p = JSON.parse(localStorage.getItem("nautilus.preferences"));
      if (p && Object.hasOwn(providers, p.engine) && themes.some(t => t.dataset.value === p.theme))
        Object.assign(data, p);
    } catch {}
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
    } catch { $("message").textContent = t("Сохранить в профиль не удалось. Изменения действуют в этой вкладке."); }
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
    $("save").textContent = t(site ? "Сохранить" : "Добавить");
    $("editor").hidden = !site && data.sites.length === maxSites;
    if (site) $("title").focus();
  }
  function render() {
    document.documentElement.lang = data.language;
    for (const [node,label] of texts) node.data = t(label);
    for (const [el,key,label] of attrs) el.setAttribute(key, t(label));
    $("language").value = data.language;
    $("dark_sites").checked = data.dark_sites;
    $("save").textContent = t(editing === -1 ? "Добавить" : "Сохранить");
    document.documentElement.dataset.theme = data.theme;
    document.querySelector(".gear").setAttribute("stroke", data.theme === "day" ? "#154252" : "#d7f2f3");
    $("engine").value = data.engine;
    $("fps").value = String(data.fps);
    $("restore").checked = data.restore;
    $("smooth").checked = data.smooth;
    $("analog").checked = data.analog;
    $("analog").disabled = !data.smooth;
    for (const t of themes) t.setAttribute("aria-pressed", String(data.theme === t.dataset.value));
    $("links").textContent = "";
    $("edit-list").textContent = "";
    data.sites.forEach(([name, href], index) => {
      if (name === "Википедия" && href === defaults.sites[0]?.[1]) name = t(name);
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
      rename.dataset.edit = t("Изменить");
      rename.title = t("Изменить") + " · " + href;
      rename.onclick = () => edit(index);
      const del = make("button", "×", row);
      del.setAttribute("aria-label", t("Удалить") + " «" + name + "»");
      del.onclick = () => { data.sites.splice(index, 1); edit(-1); save(); };
    });
    if (data.sites.length < maxSites) {
      const add = make("button", "", $("links"));
      add.id = "add";
      make("b", "+", add).setAttribute("aria-hidden", "true");
      make("span", t("Добавить"), add);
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
  for (const fps of [20, 24, 30, 40, 45, 48, 50, 60, 72, 75, 90, 100, 120, 144, 165, 180, 200, 240, 280, 300, 360, 400, 480]) {
    make("option", fps + " FPS", $("fps")).value = String(fps);
  }
  $("fps").onchange = () => { data.fps = Number($("fps").value); save(); };
  $("language").onchange = () => { data.language = $("language").value; save(); };
  $("engine").onchange = () => { data.engine = $("engine").value; save(); };
  for (const t of themes) t.onclick = () => { data.theme = t.dataset.value; save(); };
  $("cancel").onclick = () => edit(-1);
  $("editor").onsubmit = event => {
    event.preventDefault();
    const name = $("title").value.trim();
    const href = address($("url").value.trim());
    if (!name || !href) {
      $("message").textContent = t("Введите название и адрес сайта по HTTP или HTTPS.");
      return;
    }
    if (editing !== -1) data.sites[editing] = [name, href];
    else if (data.sites.length < maxSites) data.sites.push([name, href]);
    edit(-1);
    save();
  };
  for (const id of ["restore", "smooth", "analog", "dark_sites"]) {
    $(id).onchange = () => { data[id] = $(id).checked; save(); };
  }
  $("destinations").onsubmit = e => {
    e.preventDefault();
    const values = {};
    for (const id of ["startup", "home"]) {
      const input = $(id).value.trim();
      const url = input ? address(input) : "";
      if (url === null || url.length > 8192) {
        $("page-info").textContent = t("Укажите веб-адрес по HTTP или HTTPS.");
        $(id).focus();
        return;
      }
      values[id] = url;
    }
    Object.assign(data, values);
    save();
    $("page-info").textContent = $("message").textContent || t("Адреса сохранены");
  };
  function refresh() {
    read();
    preferences();
    for (const id of ["startup", "home"]) $(id).value = data[id];
    render();
  }
  refresh();
  // Migrate the search provider chosen in 0.10 before the first address-bar query.
  try {
    const raw = localStorage.getItem(key);
    if (raw && !Object.hasOwn(JSON.parse(raw), "smooth")) save();
  } catch {}
  window.addEventListener("nautilus-settings", refresh);
  if (location.hash === "#settings") openPanel(false);
  window.addEventListener("pageshow", event => { if (event.persisted && !$("panel").open) refresh(); });
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) refresh();
  });
})();
