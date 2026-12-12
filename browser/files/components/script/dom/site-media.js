// SPDX-License-Identifier: MPL-2.0
// Compatibility controls for the streams that the site offers the current
// visitor. All requests run with the document's ordinary origin and CORS rules.
(() => {
  "use strict";
  const lang = ["en", "uk", "be"].indexOf("__NAUTILUS_LANG__");
  const labels = {
    "▶  Трейлеры · Наутилус": ["▶  Trailers · Nautilus", "▶  Трейлери · Наутилус", "▶  Трэйлеры · Наўтылус"],
    "▶  Открыть в плеере Наутилуса": ["▶  Open in Nautilus player", "▶  Відкрити в плеєрі Наутилуса", "▶  Адкрыць у прайгравальніку Наўтылуса"],
    "Воспроизвести · ": ["Play · ", "Відтворити · ", "Прайграць · "],
    "▶   Смотреть трейлер": ["▶   Watch trailer", "▶   Дивитися трейлер", "▶   Глядзець трэйлер"],
    "Видео": ["Video", "Відео", "Відэа"],
    "Перемотка видео целиком": ["Seek video", "Перемотування відео", "Перамотка відэа"],
    "Воспроизвести или приостановить": ["Play or pause", "Відтворити або призупинити", "Прайграць ці прыпыніць"],
    "Звук": ["Sound", "Звук", "Гук"],
    "Загрузка…": ["Loading…", "Завантаження…", "Загрузка…"],
    "На весь экран": ["Full screen", "На весь екран", "На ўвесь экран"],
    "Без звука": ["Muted", "Без звуку", "Без гуку"],
    "Повторить": ["Retry", "Повторити", "Паўтарыць"],
    "Не удалось воспроизвести видео": ["Could not play video", "Не вдалося відтворити відео", "Не ўдалося прайграць відэа"],
    "Нажмите ▶ для воспроизведения": ["Press ▶ to play", "Натисніть ▶ для відтворення", "Націсніце ▶ для прайгравання"],
    "Пауза": ["Paused", "Пауза", "Паўза"],
    "Загрузка · ": ["Loading · ", "Завантаження · ", "Загрузка · "],
    "Подключение…": ["Connecting…", "З’єднання…", "Злучэнне…"],
    "Воспроизведение завершено": ["Playback finished", "Відтворення завершено", "Прайграванне скончана"],
    "Поток недоступен или кодек не поддерживается": ["Stream unavailable or unsupported codec", "Потік недоступний або кодек не підтримується", "Паток недаступны або кодэк не падтрымліваецца"],
    " · Трейлер ": [" · Trailer ", " · Трейлер ", " · Трэйлер "],
    "DASH · Авто": ["DASH · Auto", "DASH · Авто", "DASH · Аўта"],
    "Закрыть": ["Close", "Закрити", "Закрыць"],
  };
  const msg = text => labels[text]?.[lang] || text;
  const steam = location.hostname === "store.steampowered.com";
  if (top !== self || location.protocol !== "https:" ||
      (!steam && !["www.youtube.com", "youtube.com", "m.youtube.com"].includes(location.hostname))) return;

  // Small ISO BMFF reader. A fragmented MP4 has one initialization section,
  // then pairs of moof (timing, sample offsets) and mdat (encoded payload).
  const view = bytes => new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const u32 = (bytes, pos) => view(bytes).getUint32(pos);
  const put = (bytes, pos, n) => view(bytes).setUint32(pos, n);
  function boxes(bytes, type, start = 8) {
    const selected = [];
    for (let i = start; i + 8 <= bytes.length;) {
      const size = u32(bytes, i);
      if (size < 8 || size > bytes.length - i) throw Error("Некорректный блок MP4");
      if (String.fromCharCode(...bytes.subarray(i+4, i+8)) === type)
        selected.push(bytes.subarray(i, i+size));
      i += size;
    }
    return selected;
  }
  function one(bytes, type, start) {
    const result = boxes(bytes, type, start)[0];
    if (!result) throw Error("Не найден блок " + type);
    return result;
  }
  function box(type, ...children) {
    const out = new Uint8Array(children.reduce((n, b) => n + b.length, 8));
    put(out, 0, out.length);
    out.set(Array.from(type, c => c.charCodeAt(0)), 4);
    let offset = 8;
    for (const child of children) { out.set(child, offset); offset += child.length; }
    return out;
  }
  function init(video, audio) {
    const mvhd = one(one(video, "moov", 0), "mvhd").slice();
    const tracks = [], defaults = [];
    for (const [index, bytes] of [video, audio].entries()) {
      const moov = one(bytes, "moov", 0);
      const trak = one(moov, "trak").slice();
      const tkhd = one(trak, "tkhd");
      const trex = one(one(moov, "mvex"), "trex").slice();
      put(tkhd, tkhd[8] === 1 ? 28 : 20, index+1);
      put(trex, 12, index+1);
      tracks.push(trak);
      defaults.push(trex);
    }
    put(mvhd, mvhd.length-4, 3);
    return [one(video, "ftyp", 0), box("moov", mvhd, ...tracks, box("mvex", ...defaults))];
  }
  function fragment(bytes, index, clock) {
    const moofs = boxes(bytes, "moof", 0);
    if (!moofs.length) throw Error("Нет фрагментов MP4");
    for (const moof of moofs) {
      put(one(moof, "mfhd"), 12, ++clock.sequence);
      const traf = one(moof, "traf");
      const header = one(traf, "tfhd");
      if (header[11] & 1) throw Error("Абсолютные позиции в MP4 не поддерживаются");
      put(header, 12, index+1);
      const tfdt = one(traf, "tfdt");
      const t = tfdt[8] === 1 ? u32(tfdt, 12)*4294967296 + u32(tfdt, 16) : u32(tfdt, 12);
      if (clock.origin[index] === undefined) clock.origin[index] = t;
      const shifted = t-clock.origin[index];
      if (!Number.isSafeInteger(shifted) || shifted < 0 || shifted > 0xffffffff) throw Error("Время фрагмента MP4");
      put(tfdt, 12, tfdt[8] === 1 ? 0 : shifted);
      if (tfdt[8] === 1) put(tfdt, 16, shifted);
    }
    // Per-track segment indexes no longer describe the interleaved file.
    for (const indexBox of boxes(bytes, "sidx", 0)) indexBox.set([102,114,101,101], 4);
    return bytes;
  }

  const hostAllowed = name => steam ? /(^|\.)steamstatic\.com$/i.test(name)
    : /(^|\.)googlevideo\.com$/i.test(name);
  function source(raw, base) {
    const url = base ? new URL(raw, base) : new URL(raw);
    if (url.protocol !== "https:" || url.username || url.password || !hostAllowed(url.hostname))
      throw Error("Неизвестный источник видео");
    return url.href;
  }
  async function load(url, signal, text = false, range = null) {
    const headers = range ? {Range: "bytes=" + range} : {};
    const r = await fetch(source(url), {signal, headers, credentials: "omit"});
    if (!r.ok || (range && r.status !== 206)) throw Error("Видео недоступно · HTTP " + r.status);
    if (Number(r.headers.get("content-length")) > 12*1024*1024) throw Error("Слишком большой фрагмент");
    if (text) return (await r.text()).trim().split(/\r?\n/).map(s => s.trim());
    return new Uint8Array(await r.arrayBuffer());
  }
  async function playlist(url, signal) {
    const lines = await load(url, signal, true);
    const segments = [];
    let total = 0, duration = 0, start;
    for (const line of lines) {
      if (line.startsWith("#EXT-X-KEY") || line.startsWith("#EXT-X-BYTERANGE"))
        throw Error("Неподдерживаемый тип HLS");
      if (line.startsWith("#EXT-X-MAP:")) start = source(line.match(/URI="([^"]+)"/)[1], url);
      if (line.startsWith("#EXTINF:")) duration = parseFloat(line.slice(8));
      if (!line || line.startsWith("#")) continue;
      if (!(duration > 0) || !Number.isFinite(duration)) throw Error("Неверная длительность фрагмента");
      segments.push({url: source(line, url), time: total, duration});
      total += duration;
    }
    if (!start || !segments.length || !lines.includes("#EXT-X-ENDLIST")) throw Error("Требуется HLS с фрагментами MP4");
    return {init: await load(start, signal), segments, total};
  }
  async function hls(master, signal) {
    const lines = await load(master, signal, true);
    const variants = [];
    for (const [i, line] of lines.entries()) {
      if (!line.startsWith("#EXT-X-STREAM-INF:") || !line.includes("avc1")) continue;
      const group = line.match(/AUDIO="([^"]+)"/)?.[1];
      const audio = lines.find(s => s.startsWith("#EXT-X-MEDIA:TYPE=AUDIO") &&
        s.includes('GROUP-ID="' + group + '"'))?.match(/URI="([^"]+)"/)?.[1];
      if (!audio || !lines[i+1]) continue;
      variants.push({video: source(lines[i+1], master), audio: source(audio, master),
        height: Number(line.match(/RESOLUTION=\d+x(\d+)/)?.[1] || 0)});
    }
    const best = variants.sort((a,b) => Math.abs(a.height-480) - Math.abs(b.height-480))[0];
    if (!best) throw Error("Не найден поток H.264 со звуком");
    return Promise.all([playlist(best.video, signal), playlist(best.audio, signal)]);
  }
  // Direct DASH representations, as indexed by the site's sidx byte ranges.
  async function dashTrack(format, signal) {
    const url = source(format.url);
    const last = Number(format.indexRange.end);
    if (!Number.isSafeInteger(last) || last < 0 || last > 1024*1024) throw Error("Размер индекса");
    const data = await load(url, signal, false, "0-" + last);
    const sidx = one(data, "sidx", 0);
    const scale = u32(sidx, 16);
    const wide = sidx[8] === 1;
    const n = wide ? 36 : 28;
    let offset = sidx.byteOffset + sidx.length + u32(sidx, n-4);
    const count = view(sidx).getUint16(n+2);
    let total = 0;
    const segments = [];
    for (let i=0; i<count; i++) {
      const size = u32(sidx, n+4+i*12);
      const duration = u32(sidx,n+8+i*12) / scale;
      if (!size || size > 12*1024*1024 || !Number.isFinite(duration) || duration <= 0) throw Error("Некорректный индекс");
      segments.push({url, range: offset+"-"+(offset+size-1), duration, time: total});
      offset += size;
      total += duration;
    }
    if (!segments.length) throw Error("Нет сегментов");
    return {init:data, segments, total};
  }
  // Some players publish only an MPD instead of listing the index ranges
  // inline. Accept static, unencrypted, single-period SegmentBase streams.
  async function dashManifest(url, signal) {
    const lines = await load(url, signal, true);
    const doc = new DOMParser().parseFromString(lines.join("\n"), "application/xml");
    const all = (root, name) => Array.from(root.getElementsByTagNameNS("*", name));
    const root = doc.documentElement;
    if (root?.localName !== "MPD" || root.getAttribute("type") === "dynamic" ||
        all(root,"Period").length !== 1 || all(root,"ContentProtection").length)
      throw Error("Требуется открытая запись DASH");
    const formats = [];
    for (const rep of all(root,"Representation")) {
      const codecs = rep.getAttribute("codecs") || rep.parentElement.getAttribute("codecs") || "";
      const src = all(rep,"BaseURL")[0]?.textContent?.trim();
      const range = all(rep,"SegmentBase")[0]?.getAttribute("indexRange")?.match(/^(\d+)-(\d+)$/);
      if (!src || !range) continue;
      formats.push({url:source(src,url), codecs, indexRange:{end:range[2]},
        height:Number(rep.getAttribute("height"))});
    }
    const audio = formats.find(f=>f.codecs.includes("mp4a"));
    const video = formats.filter(f=>f.codecs.includes("avc1") && f.height <= 1080)
      .sort((a,b)=>Math.abs(a.height-480)-Math.abs(b.height-480))[0];
    if (!audio || !video) throw Error("Нет подходящих дорожек DASH");
    return Promise.all([video,audio].map(f=>dashTrack(f,signal)));
  }

  async function part(tracks, start, signal, span = 15) {
    const clock = {origin: [], sequence: 0};
    const chunks = init(tracks[0].init, tracks[1].init);
    const video = tracks[0].segments;
    const first = video.findIndex(s => s.time+s.duration > start+0.001);
    if (first < 0) throw Error("Конец видео");
    const from = video[first].time;
    let end = first+1;
    while (end < video.length && video[end].time - from < span) end++;
    const until = end < video.length ? video[end].time : tracks[0].total;
    const segments = [];
    for (const [index, track] of tracks.entries()) {
      const begin = track.segments.findIndex(s => s.time+s.duration/2 >= from);
      if (begin < 0) continue;
      for (let i = begin; i < track.segments.length; i++) {
        const seg = track.segments[i];
        if (seg.time + seg.duration/2 >= until) break;
        segments.push({...seg, index});
      }
    }
    segments.sort((a,b)=>a.time-b.time);
    let size = 0;
    for (let i=0; i<segments.length; i+=2) {
      const pair = segments.slice(i,i+2);
      const result = await Promise.all(pair.map(s=>load(s.url,signal,false,s.range)));
      for (const [j,bytes] of result.entries()) {
        size += bytes.length;
        if (size>16*1024*1024) throw Error("Превышен размер буфера");
        chunks.push(fragment(bytes, pair[j].index, clock));
      }
    }
    return {blob: new Blob(chunks, {type:"video/mp4"}), from, until};
  }

  function mount(sources, title, anchor) {
    if (!sources.length || document.getElementById("nautilus-play")) return;
    const node = (name, parent, text, style) => {
      const el = document.createElement(name);
      if (text) el.textContent = text;
      if (style) el.style.cssText = style;
      if (parent) parent.appendChild(el);
      return el;
    };
    const buttonStyle = "background:#18394a;color:#99f5df;border:1px solid #387374;border-radius:12px;cursor:pointer;font:600 14px/20px Segoe UI,sans-serif;padding:6px 14px";
    const play = node("button", null, steam ? msg("▶  Трейлеры · Наутилус") : msg("▶  Открыть в плеере Наутилуса"), buttonStyle);
    play.type = "button";
    play.id = "nautilus-play";
    if (steam) {
      play.style.margin = "4px 0 10px";
      anchor.before(play);
    } else {
      play.style.cssText += ";position:fixed;bottom:20px;right:24px;z-index:10000";
      document.body.appendChild(play);
    }
    play.onclick = () => openPlayer(0);
    if (steam) {
      // Steam's React carousel can replace a trailer without replacing the
      // gallery. Leave its navigation, surrounding screenshots and layout intact.
      function posters() {
        const targets = anchor.querySelectorAll('[data-trailer-player="true"]');
        for (const target of targets) {
          const v = target.querySelector("video");
          if (!v || target.querySelector(".nautilus-cover")) continue;
          if (v.currentSrc && !v.error) continue;
          if (getComputedStyle(target).position === "static") target.style.position = "relative";
          const cover = node("button",target,null,
            "position:absolute;inset:0;z-index:10;display:flex;align-items:center;justify-content:center;width:100%;height:100%;border:0;padding:0;background:#101b29;cursor:pointer;overflow:hidden;color:white");
          cover.className="nautilus-cover";
          cover.type="button";
          const matched = sources.findIndex(t=>v.poster && t.poster===v.poster);
          const index = Math.max(0, matched);
          const item=sources[index];
          cover.setAttribute("aria-label",msg("Воспроизвести · ")+(item.title || title));
          if (item.poster) {
            const image=node("img",cover,null,"position:absolute;inset:0;width:100%;height:100%;object-fit:cover;opacity:.82");
            image.alt="";
            image.loading="lazy";
            try { image.src=source(item.poster); } catch { image.remove(); }
          }
          node("span",cover,msg("▶   Смотреть трейлер"),
            "position:relative;background:rgba(9,25,37,.94);border:1px solid #73dfcb;color:#abffed;padding:11px 20px;border-radius:26px;font:600 15px Segoe UI,sans-serif");
          cover.onclick = e => { e.preventDefault(); e.stopPropagation(); openPlayer(index); };
          for (const name of ["pointerdown","mousedown","pointerup","mouseup"])
            cover.addEventListener(name,e=>e.stopPropagation());
        }
        play.hidden = !!anchor.querySelector(".nautilus-cover");
      }
      const observer = new MutationObserver(records => {
        if (records.some(r=>[...r.addedNodes,...r.removedNodes].some(el=>
            el.nodeType===1 && (el.matches("video,.nautilus-cover,[data-trailer-player]") ||
            el.querySelector("video,[data-trailer-player]"))))) posters();
      });
      observer.observe(anchor,{childList:true,subtree:true});
      posters();
    }
    function openPlayer(selected) {
      if (document.getElementById("nautilus-player")) return;
      const dialog = node("dialog", document.body, null,
        "position:fixed;inset:0;margin:auto;width:840px;max-width:90vw;max-height:92vh;box-sizing:border-box;border:1px solid #384656;border-radius:18px;background:#111b28;color:#eaf5fa;padding:14px;font:15px/1.4 Segoe UI,sans-serif");
      dialog.id = "nautilus-player";
      const bar = node("div",dialog,null,"display:flex;align-items:center;gap:12px;margin:0 0 10px");
      const picker = node("select",bar,null,"min-width:0;flex:1;background:#1f3041;border:0;border-radius:10px;color:#efffff;font:inherit;padding:8px");
      picker.setAttribute("aria-label",msg("Видео"));
      for (const item of sources) node("option",picker,item.title || title);
      const close = node("button",bar,msg("Закрыть"),buttonStyle);
      const player = node("video",dialog,null,"background:#030710;width:100%;height:min(46vw,58vh);display:block;border-radius:9px;object-fit:contain");
      player.controls = false;
      player.playsInline = true;
      const seek = node("input",dialog,null,"display:block;width:100%;margin:12px 0 4px;accent-color:#6ee2cd");
      seek.type="range"; seek.min="0"; seek.step="0.1"; seek.value="0";
      seek.setAttribute("aria-label",msg("Перемотка видео целиком"));
      const controls = node("div", dialog, null, "display:flex;align-items:center;gap:10px;margin-top:8px");
      const toggle = node("button", controls, "▶", buttonStyle);
      toggle.setAttribute("aria-label",msg("Воспроизвести или приостановить"));
      const mute = node("button", controls, msg("Звук"), buttonStyle);
      const status = node("div",controls,msg("Загрузка…"),"font-size:13px;color:#bdcedc;min-height:20px");
      status.style.flex = "1";
      const full = node("button", controls, "⛶", buttonStyle);
      full.setAttribute("aria-label",msg("На весь экран"));
      full.onclick = () => player.requestFullscreen().catch(failed);
      player.onfullscreenchange = () => { player.controls = document.fullscreenElement === player; };
      let playing = true, switching = false;
      player.onclick = toggle.onclick = () => {
        playing = !playing;
        if (switching) {
          toggle.textContent = playing ? "Ⅱ" : "▶";
          return;
        }
        if (playing) player.play().catch(failed);
        else player.pause();
      };
      player.onplay = () => { toggle.textContent = "Ⅱ"; };
      player.onpause = () => { toggle.textContent = "▶"; };
      mute.onclick = () => {
        player.muted = !player.muted;
        mute.textContent = player.muted ? msg("Без звука") : msg("Звук");
      };
      const timer = t => Math.floor(t/60) + ":" + String(Math.floor(t)%60).padStart(2,"0");
      let controller, objectURL, tracks, current, queued, dragging = false;
      function dispose() {
        controller?.abort();
        player.pause();
        player.removeAttribute("src");
        player.load();
        if (objectURL) URL.revokeObjectURL(objectURL);
        current = queued = tracks = objectURL = null;
      }
      function finish() {
        dispose();
        dialog.remove();
        if (steam) document.dispatchEvent(new Event("nautilus-player-change"));
        window.removeEventListener("pagehide", finish);
      }
      window.addEventListener("pagehide", finish);
      close.onclick = () => dialog.close();
      dialog.onclose = finish;
      dialog.onkeydown = e => { if (e.key === "Escape") dialog.close(); };
      const retry = node("button", controls, msg("Повторить"), buttonStyle);
      retry.hidden = true;
      retry.onclick = () => select(picker.selectedIndex);
      function failed(e) {
        if (e?.name === "AbortError") return;
        status.textContent = e?.message || msg("Не удалось воспроизвести видео");
        retry.hidden = false;
        switching = playing = false;
      }
      function begin(src) {
        switching = true;
        player.onloadedmetadata = () => {
          switching = false;
          if (!tracks && Number.isFinite(player.duration)) {
            seek.max = String(player.duration);
            seek.style.display = "block";
          }
          if (current) seek.value = String(current.from);
          if (playing) player.play().catch(e => {
            if (e.name === "AbortError") return;
            playing = false;
            status.textContent=msg("Нажмите ▶ для воспроизведения");
          });
          else status.textContent=msg("Пауза");
        };
        if (objectURL) URL.revokeObjectURL(objectURL);
        player.src = src;
        objectURL = src.startsWith("blob:") ? src : null;
        player.load();
      }
      async function readAt(seconds, next) {
        switching = true;
        const signal = controller.signal;
        status.textContent = msg("Загрузка · ") + timer(seconds);
        // A short first window reduces startup latency and memory at seek.
        const segment = await (next || part(tracks, seconds, signal, 6));
        if (signal.aborted) return;
        if (segment.error) throw segment.error;
        current = segment;
        queued = null;
        begin(URL.createObjectURL(segment.blob));
      }
      async function select(index) {
        dispose();
        controller = new AbortController();
        const signal = controller.signal;
        playing = switching = true;
        retry.hidden=true;
        const item = sources[index];
        seek.style.display = "none";
        status.textContent = msg("Подключение…");
        try {
          if (item.direct) {
            seek.max = "0";
            begin(source(item.direct));
            return;
          }
          const result = await (item.hls ? hls(item.hls, signal) :
            item.mpd ? dashManifest(item.mpd,signal) : Promise.all(item.dash.map(f=>dashTrack(f,signal))));
          if (signal.aborted) return;
          tracks = result;
          seek.max = String(tracks[0].total);
          seek.value = "0";
          seek.style.display = "block";
          await readAt(0);
        } catch (e) { if (!signal.aborted) failed(e); }
      }
      picker.onchange = () => select(picker.selectedIndex);
      player.ontimeupdate = () => {
        if (switching) return;
        const t = (current?.from || 0) + player.currentTime;
        const total = tracks ? tracks[0].total : player.duration;
        if (!Number.isFinite(total)) return;
        if (!dragging) {
          seek.value = String(t);
          status.textContent = timer(t) + " / " + timer(total);
        }
        // Only the current and next playback windows can be resident.
        if (current && !queued && !player.paused && current.until < total-0.02 && current.until-t < 6)
          queued = part(tracks,current.until,controller.signal).catch(error=>({error}));
      };
      player.onended = () => {
        if (tracks && !current) return;
        if (current && current.until < tracks[0].total-0.02) {
          readAt(current.until,queued).catch(failed);
        } else {
          playing = false;
          toggle.textContent = "▶";
          status.textContent = msg("Воспроизведение завершено");
        }
      };
      player.onerror = () => { if (player.hasAttribute("src")) failed(Error(msg("Поток недоступен или кодек не поддерживается"))); };
      seek.oninput = () => { dragging = true; status.textContent = timer(+seek.value); };
      seek.onchange = () => {
        dragging = false;
        if (!tracks) { if (Number.isFinite(player.duration)) player.currentTime = +seek.value; return; }
        const t = Math.max(0,Math.min(+seek.value, tracks[0].total-0.2));
        // Seek segmented video at an independent keyframe. The native demuxer
        // cannot reliably seek a reassembled blob without its original index.
        controller.abort();
        controller = new AbortController();
        player.pause();
        current = queued = null;
        readAt(t).catch(failed);
      };
      const underlying = steam ? anchor : document.getElementById("movie_player");
      underlying?.querySelectorAll("video").forEach(v => v.pause());
      dialog.showModal();
      if (steam) document.dispatchEvent(new Event("nautilus-player-change"));
      picker.selectedIndex=selected;
      select(selected);
    };
  }

  function scan() {
    if (!document.body || document.getElementById("nautilus-play")) return;
    if (steam) {
      const area = document.querySelector("[data-props*=hlsManifest]");
      if (!area) return;
      let props;
      try { props = JSON.parse(area.dataset.props); } catch { return; }
      mount((props.trailers || []).filter(t=>t.hlsManifest).map((t,i)=>({
        hls:t.hlsManifest, title:t.title || (props.appName+msg(" · Трейлер ")+(i+1)), poster:t.poster
      })),props.appName,area);
      return;
    }
    const id = new URL(location.href).searchParams.get("v") ||
      location.pathname.match(/^\/(?:shorts|live)\/([\w-]{11})(?:\/|$)/)?.[1];
    if (!id) return;
    const site = document.querySelector("#movie_player");
    let response;
    try { response=site?.getPlayerResponse?.(); } catch {}
    if (response?.videoDetails?.videoId !== id) response=window.ytInitialPlayerResponse;
    if (!response || response.videoDetails?.videoId !== id || response.playabilityStatus?.status !== "OK") return;
    const initial = window.ytInitialPlayerResponse;
    const streams = response.streamingData ||
      (initial?.videoDetails?.videoId === id && initial.playabilityStatus?.status === "OK" && initial.streamingData);
    if (!streams) return;
    const choices = [];
    for (const f of streams.formats || []) {
      if (f.url && /video\/(mp4|webm)/.test(f.mimeType))
        choices.push({direct:f.url,title: f.qualityLabel || f.quality});
    }
    const indexed = (streams.adaptiveFormats || []).filter(f => f.url && f.indexRange && f.initRange);
    const audio = indexed.find(f=>f.mimeType.includes("mp4a"));
    if (audio) for (const v of indexed.filter(f=>f.mimeType.includes("avc1") && f.height <= 1080)
        .sort((a,b)=>Math.abs(a.height-480)-Math.abs(b.height-480))) {
      choices.push({dash:[v,audio],title:v.qualityLabel + " · DASH"});
    }
    if (streams.dashManifestUrl) choices.push({mpd:streams.dashManifestUrl,title:msg("DASH · Авто")});
    if (streams.hlsManifestUrl) choices.push({hls:streams.hlsManifestUrl,title:"HLS"});
    mount(choices,document.title,null);
  }

  // Some YouTube experiments draw the same icons using a CSS mask instead
  // of an inline SVG. Use only the icon's own SVG data, never a remote URL.
  function repairIcons(root) {
    const selector = '[style*="mask"][style*="data:image/svg+xml"]';
    const icons = Array.from(root.querySelectorAll(selector));
    if (root.matches?.(selector)) icons.push(root);
    for (const icon of icons) {
      if (icon.querySelector("svg") || !icon.closest("yt-icon,.ytIconWrapperHost,.yt-icon-shape,button")) continue;
      const text = icon.getAttribute("style");
      const m = text.match(/(?:-webkit-)?mask(?:-image)?\s*:\s*url\(\s*(["']?)(data:image\/svg\+xml[^"']*?)\1\s*\)/i);
      if (!m || m[2].length>32768 || icon.style.backgroundImage.includes("data:image/svg+xml")) continue;
      icon.style.setProperty("background-color", "transparent", "important");
      icon.style.setProperty("background-image", 'url("' + m[2] + '")', "important");
      icon.style.setProperty("background-size", "contain", "important");
      icon.style.setProperty("background-position", "center", "important");
      icon.style.setProperty("background-repeat", "no-repeat", "important");
    }
  }
  function ready() {
    scan();
    if (steam && typeof IntersectionObserver === "function") {
      // Store descriptions can have dozens of looping, muted clips below
      // the fold. Decode only previews that are actually on screen.
      const visible = new Set();
      const refresh = () => {
        for (const v of visible) {
          if (!document.hidden && !document.getElementById("nautilus-player")) v.play().catch(()=>{});
          else v.pause();
        }
      };
      const observer = new IntersectionObserver(entries => {
        for (const {target, isIntersecting} of entries) {
          if (isIntersecting) visible.add(target);
          else { visible.delete(target); target.pause(); }
        }
        refresh();
      });
      document.addEventListener("visibilitychange", refresh);
      document.addEventListener("nautilus-player-change", refresh);
      for (const v of document.querySelectorAll("video.bb_img[autoplay][muted][loop]")) {
        v.autoplay = false;
        v.pause();
        observer.observe(v);
      }
    }
    // YouTube can replace the page without navigating to a new document.
    if (!steam) {
      // An active search can retain the initial hidden attribute after
      // hydration in Servo. Match only populated results, never the app shell.
      let repairTimer;
      function searchResults() {
        clearTimeout(repairTimer);
        if (location.pathname !== "/results") return;
        const href = location.href;
        let attempts=0;
        const check = () => {
          if (location.href !== href) return;
          const container = document.querySelector(
            "ytd-search:not([hidden]) ytd-two-column-search-results-renderer");
          if (container && container.querySelector(
              "ytd-video-renderer a[href], yt-lockup-view-model a[href], ytd-channel-renderer a[href], ytd-playlist-renderer a[href], ytd-reel-shelf-renderer a[href], ytd-message-renderer")) {
            if (container.hidden) container.removeAttribute("hidden");
            if (getComputedStyle(container).display === "none")
              container.style.setProperty("display","block","important");
            if (attempts >= 4) return;
          }
          if (++attempts < 16) repairTimer=setTimeout(check,Math.min(200*attempts,800));
        };
        repairTimer=setTimeout(check,230);
      }
      for (const event of ["yt-navigate-finish","yt-page-data-updated"])
        document.addEventListener(event,searchResults);
      searchResults();
      if (!CSS.supports("mask-image", "none") && !CSS.supports("-webkit-mask-image", "none")) {
        repairIcons(document);
        const header = document.querySelector("ytd-masthead, #masthead, ytm-mobile-topbar-renderer");
        if (header) new MutationObserver(records => {
          for (const r of records) for (const el of r.addedNodes)
            if (el.nodeType === 1) repairIcons(el);
        }).observe(header, {childList:true,subtree:true});
        document.addEventListener("yt-navigate-finish", () => repairIcons(document));
      }
      document.addEventListener("yt-navigate-start", () => {
        document.getElementById("nautilus-player")?.close();
        document.getElementById("nautilus-play")?.remove();
      });
      // The SPA can populate streamingData after the navigation event.
      let probe;
      const discover = () => {
        clearTimeout(probe);
        scan();
        if (document.getElementById("nautilus-play") ||
            !/^\/(watch|shorts|live)\b/.test(location.pathname)) return;
        let attempt = 0;
        const href = location.href;
        const later = () => {
          if (location.href !== href || document.getElementById("nautilus-play")) return;
          scan();
          if (++attempt < 4) probe = setTimeout(later,attempt * 600);
        };
        probe = setTimeout(later,400);
      };
      for (const event of ["yt-navigate-finish","yt-player-updated","yt-page-data-updated"])
        document.addEventListener(event,discover);
      discover();
    }
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded",ready,{once:true});
  else ready();
  window.addEventListener("load",scan,{once:true});
})();
