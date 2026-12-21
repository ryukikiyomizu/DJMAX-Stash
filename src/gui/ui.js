(function (globalScope) {
  "use strict";

  const ICONS = {
    chevron: '<svg width="11" height="11" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7"><path d="M6 4l4 4-4 4"/></svg>',
    check: '<svg width="10" height="10" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2.2"><path d="M3.5 8.5l3 3 6-6.5"/></svg>',
    minus: '<svg width="10" height="10" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2.2"><path d="M4 8h8"/></svg>',
    dlc: '<svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><circle cx="8" cy="8" r="5.5"/><circle cx="8" cy="8" r="1.8"/></svg>',
    songs: '<svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M6 12V4l7-1.5V10.5"/><circle cx="4.5" cy="12" r="1.7"/><circle cx="11.5" cy="10.5" r="1.7"/></svg>',
    song: '<svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M9 11.5V3.5l4 1.2"/><circle cx="7" cy="11.5" r="2"/></svg>',
    folder: '<svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h3l1.5 1.8h4.5A1.5 1.5 0 0 1 14 6.3v5.2A1.5 1.5 0 0 1 12.5 13h-9A1.5 1.5 0 0 1 2 11.5V4.5z"/></svg>',
    play: '<svg width="10" height="10" viewBox="0 0 16 16" fill="currentColor"><path d="M4.5 3.2l8.5 4.8-8.5 4.8V3.2z"/></svg>',
    pause: '<svg width="10" height="10" viewBox="0 0 16 16" fill="currentColor"><rect x="4" y="3.2" width="2.8" height="9.6" rx="0.6"/><rect x="9.2" y="3.2" width="2.8" height="9.6" rx="0.6"/></svg>',
  };

  // ---- Pure Helpers (exported for Node tests) ----
  function escapeHtml(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function humanBytes(bytes) {
    if (bytes === null || bytes === undefined || isNaN(bytes)) return "";
    if (bytes < 1024) return bytes + " B";
    const units = ["B", "KB", "MB", "GB", "TB"];
    let val = bytes;
    let u = 0;
    while (val >= 1024 && u < units.length - 1) {
      val /= 1024;
      u++;
    }
    return val.toFixed(1) + " " + units[u];
  }

  function humanDuration(secs) {
    if (secs === null || secs === undefined || !isFinite(secs) || secs < 0) return "--:--";
    const s = Math.floor(secs);
    if (s >= 3600) {
      const h = Math.floor(s / 3600);
      const m = String(Math.floor((s % 3600) / 60)).padStart(2, "0");
      const rem = String(s % 60).padStart(2, "0");
      return `${h}:${m}:${rem}`;
    }
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
  }

  function usesCloudflareAccessUrl(url) {
    try {
      const u = new URL((url || "").trim());
      const h = u.hostname.toLowerCase().replace(/\.$/, "");
      return h === "fursekai.app" || h.endsWith(".fursekai.app");
    } catch (_) {
      return false;
    }
  }

  function buildAssetUrl(key) {
    if (!key || !String(key).trim()) return "";
    return `http://stash.localhost/asset?key=${encodeURIComponent(String(key))}`;
  }

  function dlcMonogram(name) {
    const raw = String(name || "").trim();
    if (!raw) return "DLC";
    const lower = raw.toLowerCase();
    if (lower === "portable 1") return "P1";
    if (lower === "portable 2") return "P2";
    if (lower === "portable 3") return "P3";
    if (lower === "respect") return "RES";
    if (lower === "respect v") return "RV";
    if (lower === "v stage") return "VS";
    if (lower === "guilty gear") return "GG";
    if (lower.startsWith("v extension")) {
      const num = raw.replace(/[^0-9]/g, "");
      return "VE" + (num || "1");
    }
    if (lower.startsWith("v liberty")) {
      const num = raw.replace(/[^0-9]/g, "");
      return "VL" + (num || "1");
    }
    const words = raw.split(/[\s\-_]+/).filter(Boolean);
    if (words.length >= 2) {
      return words
        .slice(0, 3)
        .map((w) => w[0].toUpperCase())
        .join("");
    }
    return raw.slice(0, 3).toUpperCase();
  }

  function splitSongTitleArtist(rawTitle, explicitIdNum) {
    const raw = String(rawTitle || "").trim();
    let idNum = explicitIdNum ?? null;
    let withoutId = raw;
    const m = raw.match(/^(.*?)\s*\[(\d+)\]\s*$/);
    if (m) {
      withoutId = m[1].trim();
      if (idNum === null || idNum === undefined) {
        idNum = parseInt(m[2], 10);
      }
    }
    const sepIdx = withoutId.lastIndexOf(" - ");
    if (sepIdx > 0) {
      return {
        name: withoutId.slice(0, sepIdx).trim(),
        artist: withoutId.slice(sepIdx + 3).trim(),
        idNum,
      };
    }
    return { name: withoutId || raw, artist: "", idNum };
  }

  function resolveSongThumbnail(song, dlc, previewIndex) {
    const media = (song && song.media) || null;
    const idNum = song && (song.song_id_num ?? splitSongTitleArtist(song.title).idNum);
    const idxEntry =
      idNum !== null && idNum !== undefined && previewIndex
        ? previewIndex[String(idNum)] || null
        : null;

    const eyecatchKey =
      (media && media.eyecatch_key) || (idxEntry && idxEntry.eyecatch) || null;
    const coverKey = (media && media.cover_key) || (idxEntry && idxEntry.cover) || null;
    const dlcKey = (dlc && dlc.eyecatch_key) || null;

    if (eyecatchKey) {
      const source = coverKey && eyecatchKey === coverKey ? "Cover" : "Eyecatch";
      return { url: buildAssetUrl(eyecatchKey), key: eyecatchKey, source, monogram: null };
    }
    if (coverKey) {
      return { url: buildAssetUrl(coverKey), key: coverKey, source: "Cover", monogram: null };
    }
    if (dlcKey) {
      return { url: buildAssetUrl(dlcKey), key: dlcKey, source: "DLC Capsule", monogram: null };
    }
    const mono = dlcMonogram((dlc && dlc.name) || (song && song.dlc) || "");
    const tag = idNum !== null && idNum !== undefined ? `${mono} · ${idNum}` : mono;
    return { url: null, key: null, source: "Monogram", monogram: tag };
  }

  function resolveSongPreviewMedia(song, previewIndex) {
    const media = (song && song.media) || null;
    const idNum = song && (song.song_id_num ?? splitSongTitleArtist(song.title).idNum);
    const idxEntry =
      idNum !== null && idNum !== undefined && previewIndex
        ? previewIndex[String(idNum)] || null
        : null;

    const oggKey =
      (media && media.preview_ogg_key) ||
      (idxEntry && (idxEntry.previewOgg || idxEntry.preview_ogg)) ||
      null;
    const webmKey =
      (media && media.preview_webm_key) ||
      (idxEntry && (idxEntry.previewWebm || idxEntry.preview_webm)) ||
      null;
    const hasMv = Boolean(
      (media && media.has_mv) || (idxEntry && (idxEntry.hasMv || idxEntry.has_mv))
    );
    return { oggKey, webmKey, hasMv };
  }

  function shouldShowInspectorPane(viewName) {
    return viewName === "browse" || viewName === "catalog" || viewName === "gears";
  }

  /**
   * Strict click-only invariant guard for the right-hand contents pane.
   * Accepts either a DOM Element (with `.closest`) or a plain descriptor object
   * `{ role, isCheckbox, isExpander, isBadge, isPreviewButton, kind }` for Node tests.
   */
  function canInspectClickTarget(target) {
    if (!target) return false;

    // Plain object descriptor (used in unit tests)
    if (typeof target.closest !== "function") {
      if (target.isCheckbox || target.isExpander || target.isBadge || target.isPreviewButton) {
        return false;
      }
      return target.role === "song-name" || target.role === "gear-card";
    }

    // Real DOM Element
    if (
      target.closest('[data-action="check"]') ||
      target.closest('[data-action="expand"]') ||
      target.closest('[data-role="gear-check"]') ||
      target.closest('[data-role="song-preview"]') ||
      target.closest(".chk") ||
      target.closest(".badge")
    ) {
      return false;
    }

    if (target.closest('[data-role="song-name"]')) return true;
    if (target.closest('[data-role="gear-card"]')) return true;
    return false;
  }

  function classifySongFileGroup(file) {
    if (!file) return "other";
    if (file.group === "chart" || file.group === "preview") return file.group;
    const raw = String(file.display_name || file.key || "").toLowerCase();
    if (raw.startsWith("preview/") || raw.includes("/preview/")) return "preview";
    if (
      raw.startsWith("chart") ||
      raw.includes("/chart") ||
      /\.(mp4|avi|mov|mkv|bik)$/i.test(raw)
    ) {
      return "chart";
    }
    return "other";
  }

  function extractSheetDifficultyMatrix(headers, cells) {
    const norm = (headers || []).map((h) => String(h || "").trim().toLowerCase());
    const getVal = (label) => {
      const idx = norm.indexOf(label.toLowerCase());
      if (idx < 0 || !cells || idx >= cells.length) return null;
      const v = String(cells[idx] ?? "").trim();
      return v === "" ? null : v;
    };
    return {
      b4: { stars: getVal("4b stars"), nm: getVal("4b nm"), hd: getVal("4b hd"), mx: getVal("4b mx"), sc: getVal("4b sc") },
      b5: { stars: getVal("5b stars"), nm: getVal("5b nm"), hd: getVal("5b hd"), mx: getVal("5b mx"), sc: getVal("5b sc") },
      b6: { stars: getVal("6b stars"), nm: getVal("6b nm"), hd: getVal("6b hd"), mx: getVal("6b mx"), sc: getVal("6b sc") },
      b8: { stars: getVal("8b stars"), nm: getVal("8b nm"), hd: getVal("8b hd"), mx: getVal("8b mx"), sc: getVal("8b sc") },
    };
  }

  function normaliseDlcMatch(name) {
    const s = String(name || "").toLowerCase().replace(/[^a-z0-9]/g, "");
    return s.endsWith("pack") ? s.slice(0, -4) : s;
  }

  function isSheetRowInR2(row, previewIndex) {
    if (!row) return false;
    if (row.matched_prefix || row.matched_song_id) return true;
    if (row.song_id !== null && row.song_id !== undefined && previewIndex) {
      return Boolean(previewIndex[String(row.song_id)]);
    }
    return false;
  }

  function filterSheetRows(rows, opts, previewIndex) {
    const needle = String((opts && opts.needle) || "").trim().toLowerCase();
    const dlcFilter = String((opts && opts.dlcFilter) || "").trim();
    const r2Filter = (opts && opts.r2Filter) || "all";
    const dlcNorm = normaliseDlcMatch(dlcFilter);

    return (rows || []).filter((r) => {
      const inR2 = isSheetRowInR2(r, previewIndex);
      if (r2Filter === "in_r2" && !inR2) return false;
      if (r2Filter === "not_r2" && inR2) return false;
      if (dlcFilter) {
        const rowDlc = r.matched_dlc || r.dlc || "";
        if (
          rowDlc !== dlcFilter &&
          r.dlc !== dlcFilter &&
          normaliseDlcMatch(rowDlc) !== dlcNorm &&
          normaliseDlcMatch(r.dlc) !== dlcNorm
        ) {
          return false;
        }
      }
      if (needle) {
        const hay = [
          r.song_id,
          r.song_code,
          r.title_en,
          r.title_kr,
          r.dlc,
          r.artist,
          ...(r.cells || []),
        ]
          .join(" ")
          .toLowerCase();
        if (!hay.includes(needle)) return false;
      }
      return true;
    });
  }

  function sortSheetRows(rows, sortKey, sortAsc, previewIndex) {
    const dir = sortAsc === false ? -1 : 1;
    return [...(rows || [])].sort((a, b) => {
      if (sortKey === "id") {
        return ((a.song_id ?? 999999) - (b.song_id ?? 999999)) * dir;
      }
      if (sortKey === "code") {
        return String(a.song_code || "").localeCompare(String(b.song_code || "")) * dir;
      }
      if (sortKey === "dlc") {
        return String(a.dlc || "").localeCompare(String(b.dlc || "")) * dir;
      }
      if (sortKey === "artist") {
        return String(a.artist || "").localeCompare(String(b.artist || "")) * dir;
      }
      if (sortKey === "r2") {
        const ra = isSheetRowInR2(a, previewIndex) ? 1 : 0;
        const rb = isSheetRowInR2(b, previewIndex) ? 1 : 0;
        if (ra !== rb) return (rb - ra) * dir;
      }
      const ta = String(a.title_en || a.title_kr || "");
      const tb = String(b.title_en || b.title_kr || "");
      return ta.localeCompare(tb, undefined, { numeric: true, sensitivity: "base" }) * dir;
    });
  }

  function createInitialUiState() {
    return {
      config: null,
      signedInEmail: "",
      activeView: "browse",
      scanBusy: false,
      transferRunning: false,
      connected: false,
      rightPaneCollapsed: false,

      dlcs: [],
      dlcMap: new Map(),
      folderChildren: new Map(),
      sizes: new Map(),
      sizesBytes: new Map(),
      checked: new Set(),
      focusedId: "",
      visibleRows: [],
      navHistory: [],
      navPos: -1,
      treeSort: "name_asc",

      filterText: "",
      statusFilter: "all",

      eyecatchMap: { dlcs: {}, gear_packs: {} },
      previewIndex: {},

      catalogMode: "grid",
      catalogDlcFilter: "",
      catalogSortKey: "title",
      catalogSortAsc: true,
      catalogChecked: new Set(),
      catalogVisibleSongs: [],
      catalogLoading: false,
      catalogHighlightSongId: "",
      pendingCatalogJump: null,

      sheetWorkbook: null,
      sheetLoading: false,
      sheetError: "",
      activeSheetTab: "Songs",
      sheetDlcFilter: "",
      sheetR2Filter: "all",
      sheetPalette: "default",
      sheetSortKey: "id",
      sheetSortAsc: true,

      gearsEntries: [],
      gearsLoading: false,
      gearsCategory: "all",
      gearsChecked: new Set(),

      // Click-only right-hand contents pane state (MUST start idle!)
      inspector: {
        active: false,
        loading: false,
        kind: null, // "song" | "gear"
        id: null,
        node: null,
        title: "",
        subtitle: "",
        prefix: "",
        relPath: "",
        dlcName: "",
        songIdNum: null,
        song: null,
        gear: null,
        media: null,
        dlcEyecatchKey: null,
        previewLayers: [],
        modes: [],
        accentColor: "#7aa8e8",
        local: null,
        totalBytes: 0,
        folders: [],
        files: [],
        checkedFiles: new Set(),
      },

      modal: {
        open: false,
        loading: false,
        row: null,
        headers: [],
        popupData: null,
        mediaMode: "ogg",
      },

      player: {
        scope: null, // "inspector" | "modal" | "catalog"
        songKey: null,
        mode: "ogg", // "ogg" | "webm"
        playing: false,
        currentTime: 0,
        duration: 0,
        url: "",
      },

      auditReport: null,
      queueState: { active: null, queued: [], history: [] },
      logs: [],
      logFilter: "all",
      ctxTarget: null,
    };
  }

  function clearInspectorToIdle(st) {
    st.inspector = {
      active: false,
      loading: false,
      kind: null,
      id: null,
      node: null,
      title: "",
      subtitle: "",
      prefix: "",
      relPath: "",
      dlcName: "",
      songIdNum: null,
      song: null,
      gear: null,
      media: null,
      dlcEyecatchKey: null,
      previewLayers: [],
      modes: [],
      accentColor: "#7aa8e8",
      local: null,
      totalBytes: 0,
      folders: [],
      files: [],
      checkedFiles: new Set(),
    };
  }

  function applyIncomingEventToState(st, ev) {
    if (!ev || !ev.type) return;
    switch (ev.type) {
      case "scan_reset": {
        st.dlcs = [];
        st.dlcMap.clear();
        st.folderChildren.clear();
        st.sizes.clear();
        st.sizesBytes.clear();
        st.checked.clear();
        st.catalogChecked.clear();
        st.gearsChecked.clear();
        st.focusedId = "";
        st.connected = false;
        st.sheetWorkbook = null;
        st.gearsEntries = [];
        clearInspectorToIdle(st);
        break;
      }
      case "assets_meta_loaded": {
        st.eyecatchMap = ev.eyecatch_map || { dlcs: {}, gear_packs: {} };
        st.previewIndex = ev.preview_index || {};
        break;
      }
      case "dlc_added": {
        st.connected = true;
        const d = ev.dlc;
        if (d && !st.dlcMap.has(d.name)) {
          const model = {
            id: "dlc:" + d.name,
            name: d.name,
            prefix: d.prefix,
            eyecatch_key: d.eyecatch_key || null,
            local: d.local,
            open: false,
            songsOpen: false,
            songsLoaded: false,
            songsLoading: false,
            songs: [],
            folders: d.folders || [],
          };
          st.dlcs.push(model);
          st.dlcMap.set(d.name, model);
        }
        break;
      }
      case "scan_done": {
        st.connected = true;
        if (ev.signed_in_email) st.signedInEmail = ev.signed_in_email;
        // Strict click-only invariant: NEVER auto-populate st.inspector on scan_done!
        break;
      }
      case "songs_loaded": {
        const dlc = st.dlcMap.get(ev.dlc_name);
        if (dlc) {
          dlc.songsLoading = false;
          dlc.songsLoaded = true;
          dlc.songs = ev.songs || [];
          if (ev.dlc_local) dlc.local = ev.dlc_local;
          if (st.checked.has("dlc:" + dlc.name) || st.checked.has("songs:" + dlc.name)) {
            for (const s of dlc.songs) st.checked.add("song:" + s.id);
          }
        }
        break;
      }
      case "sheet_loaded": {
        st.sheetLoading = false;
        st.sheetError = "";
        st.sheetWorkbook = ev.workbook || null;
        if (
          st.sheetWorkbook &&
          st.sheetWorkbook.sheets &&
          st.sheetWorkbook.sheets.length > 0 &&
          !st.sheetWorkbook.sheets.some((t) => t.name === st.activeSheetTab)
        ) {
          st.activeSheetTab = st.sheetWorkbook.sheets[0].name;
        }
        break;
      }
      case "sheet_error": {
        st.sheetLoading = false;
        st.sheetError = ev.error || "Failed to load spreadsheet";
        break;
      }
      case "song_popup_loaded": {
        st.modal.loading = false;
        st.modal.popupData = ev;
        const m = ev.media || {};
        if (m.preview_ogg_key) st.modal.mediaMode = "ogg";
        else if (m.preview_webm_key) st.modal.mediaMode = "webm";
        break;
      }
      case "gears_assets_loaded": {
        st.gearsLoading = false;
        st.gearsEntries = ev.entries || [];
        break;
      }
      case "inspector_loaded": {
        const kind = ev.kind || st.inspector.kind || "song";
        if (kind !== "song" && kind !== "gear") {
          break;
        }
        st.inspector.active = true;
        st.inspector.loading = false;
        st.inspector.kind = kind;
        st.inspector.prefix = ev.prefix || "";
        st.inspector.relPath = ev.rel_path || "";
        st.inspector.local = ev.local || null;
        st.inspector.totalBytes = ev.total_bytes || 0;
        st.inspector.folders = ev.folders || [];
        st.inspector.files = ev.files || [];
        st.inspector.checkedFiles = new Set();
        if (kind === "song") {
          st.inspector.dlcName = ev.dlc_name || "";
          st.inspector.songIdNum = ev.song_id_num ?? null;
          st.inspector.song = ev.song || st.inspector.song;
          st.inspector.media = ev.media || null;
          st.inspector.dlcEyecatchKey = ev.dlc_eyecatch_key || null;
          const parsed = splitSongTitleArtist(
            ev.song_title || st.inspector.title,
            st.inspector.songIdNum
          );
          st.inspector.title = parsed.name || ev.song_title || st.inspector.title;
          st.inspector.subtitle = parsed.artist;
          if (st.inspector.song) {
            st.inspector.id = st.inspector.song.id || `${st.inspector.dlcName}/${ev.song_title}`;
          }
        } else if (kind === "gear") {
          st.inspector.id = ev.gear_id || st.inspector.id;
          st.inspector.title = ev.display_name || st.inspector.title;
          st.inspector.subtitle = ev.category || "Gear";
          st.inspector.accentColor = ev.accent_color || "#7aa8e8";
          st.inspector.previewLayers = ev.preview_layers || [];
          st.inspector.modes = ev.modes || [];
          st.inspector.gearManifest = ev.gear_manifest || null;
          st.inspector.gearAnimations = ev.gear_animations || null;
        }
        break;
      }
      case "local_status_refreshed": {
        const dlcStatuses = ev.dlcs || {};
        const folderStatuses = ev.folders || {};
        const songStatuses = ev.songs || {};
        for (const dlc of st.dlcs) {
          if (dlcStatuses[dlc.name]) dlc.local = dlcStatuses[dlc.name];
          for (const f of dlc.folders) {
            if (folderStatuses[f.prefix]) f.local = folderStatuses[f.prefix];
          }
          for (const s of dlc.songs) {
            if (songStatuses[s.id]) s.local = songStatuses[s.id];
          }
        }
        break;
      }
      default:
        break;
    }
  }

  // ---- Node.js Export Guard (for Milestone 5 automated tests) ----
  const exportedApi = {
    escapeHtml,
    humanBytes,
    humanDuration,
    usesCloudflareAccessUrl,
    buildAssetUrl,
    dlcMonogram,
    splitSongTitleArtist,
    resolveSongThumbnail,
    resolveSongPreviewMedia,
    shouldShowInspectorPane,
    canInspectClickTarget,
    classifySongFileGroup,
    extractSheetDifficultyMatrix,
    isSheetRowInR2,
    filterSheetRows,
    sortSheetRows,
    createInitialUiState,
    clearInspectorToIdle,
    applyIncomingEventToState,
  };

  if (typeof module !== "undefined" && module.exports) {
    module.exports = exportedApi;
  }

  if (typeof document === "undefined" || typeof window === "undefined") {
    return;
  }

  // ---- Browser / WebView2 Runtime ----
  const state = createInitialUiState();
  let activeAudioEl = null;

  function $(id) {
    return document.getElementById(id);
  }

  function post(payload) {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(JSON.stringify(payload));
    }
  }

  let toastTimer = null;
  function showToast(msg) {
    const el = $("toast");
    if (!el) return;
    el.textContent = msg;
    el.classList.add("visible");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("visible"), 2600);
  }

  function appendLog(level, msg) {
    const now = new Date();
    const ts = [now.getHours(), now.getMinutes(), now.getSeconds()]
      .map((n) => String(n).padStart(2, "0"))
      .join(":");
    const lvl = level || "info";
    const text = msg || "";
    state.logs.push({ ts, level: lvl, msg: text });
    if (state.logs.length > 600) state.logs.shift();

    if (state.logFilter === "warn" && lvl !== "warn" && lvl !== "error") return;
    const list = $("logList");
    if (!list) return;
    const row = document.createElement("div");
    row.className = "log-line";
    row.innerHTML = `<span class="log-ts">${ts}</span><span class="log-${escapeHtml(lvl)}">${escapeHtml(text)}</span>`;
    list.appendChild(row);
    while (list.childElementCount > 600) {
      list.removeChild(list.firstElementChild);
    }
    list.scrollTop = list.scrollHeight;
  }

  function renderLogs() {
    const list = $("logList");
    if (!list) return;
    const filt = state.logFilter;
    const filtered =
      filt === "warn"
        ? state.logs.filter((l) => l.level === "warn" || l.level === "error")
        : state.logs;
    list.innerHTML = filtered
      .map(
        (l) =>
          `<div class="log-line"><span class="log-ts">${l.ts}</span><span class="log-${escapeHtml(l.level)}">${escapeHtml(l.msg)}</span></div>`
      )
      .join("");
    list.scrollTop = list.scrollHeight;
  }

  function setConnStatus(st, text) {
    $("connDot").className = "status-dot " + (st || "");
    $("connText").textContent = text;
    $("connPill").title = text;
  }

  function badgeHtml(status) {
    const st = (status || "missing").toLowerCase();
    if (st === "downloaded") return '<span class="badge status-tag is-ok"><i class="dot"></i>On disk</span>';
    if (st === "partial") return '<span class="badge status-tag is-warn"><i class="dot"></i>Partial</span>';
    return '<span class="badge status-tag is-muted"><i class="dot"></i>Missing</span>';
  }

  function statusRank(st) {
    if (st === "missing") return 0;
    if (st === "partial") return 1;
    return 2;
  }

  // ---- Media Preview Player Controller ----
  function stopActivePlayer(rerender = false) {
    stopThemeSimAudio();
    if (inlineSfxAudio) {
      try { inlineSfxAudio.pause(); } catch (_) {}
      inlineSfxAudio = null;
      inlineSfxUrl = "";
    }
    if (activeAudioEl) {
      try {
        activeAudioEl.pause();
        activeAudioEl.src = "";
      } catch (_) {}
      activeAudioEl = null;
    }
    document.querySelectorAll(".preview-video-stage video").forEach((videoEl) => {
      try {
        videoEl.pause();
        videoEl.removeAttribute("src");
        videoEl.load();
      } catch (_) {}
    });
    document.querySelectorAll(".preview-video-stage").forEach((stageEl) => {
      stageEl.style.display = "none";
    });
    state.player.playing = false;
    state.player.currentTime = 0;
    state.player.duration = 0;
    state.player.url = "";
    if (rerender) {
      updatePlayerDomOnly();
    }
  }

  function updatePlayerDomOnly() {
    document.querySelectorAll("[data-player-scope]").forEach((box) => {
      const scope = box.dataset.playerScope;
      const isThis = state.player.scope === scope;
      const btn = box.querySelector("[data-player-play]");
      const fill = box.querySelector("[data-player-fill]");
      const timeEl = box.querySelector("[data-player-time]");
      if (btn) {
        btn.innerHTML = isThis && state.player.playing ? ICONS.pause : ICONS.play;
      }
      if (fill) {
        const pct =
          isThis && state.player.duration > 0
            ? Math.min(100, (100 * state.player.currentTime) / state.player.duration)
            : 0;
        fill.style.width = pct.toFixed(1) + "%";
      }
      if (timeEl) {
        const cur = isThis ? humanDuration(state.player.currentTime) : "0:00";
        const dur = isThis && state.player.duration > 0 ? humanDuration(state.player.duration) : "--:--";
        timeEl.textContent = `${cur} / ${dur}`;
      }
    });
    if (state.activeView === "catalog") {
      document.querySelectorAll("[data-role='song-preview']").forEach((btn) => {
        const sid = btn.dataset.songId;
        const active =
          state.player.scope === "catalog" &&
          state.player.songKey === sid &&
          state.player.playing;
        btn.classList.toggle("playing", active);
        btn.innerHTML = `${active ? ICONS.pause : ICONS.play} ${active ? "Stop" : "Preview"}`;
      });
    }
  }

  function togglePlayMedia(scope, songKey, mode, oggKey, webmKey) {
    const hasOgg = Boolean(oggKey);
    const hasWebm = Boolean(webmKey);
    if (!hasOgg && !hasWebm) {
      showToast("No preview available for this song.");
      return;
    }
    const primaryKey = hasOgg ? oggKey : webmKey;
    const url = buildAssetUrl(primaryKey);
    const webmUrl = hasWebm ? buildAssetUrl(webmKey) : "";

    if (
      state.player.scope === scope &&
      state.player.songKey === songKey &&
      state.player.url === url
    ) {
      const vid = document.querySelector(`[data-player-scope="${scope}"] video`);
      if (activeAudioEl) {
        if (activeAudioEl.paused) {
          activeAudioEl.play().catch(() => {});
          if (vid) vid.play().catch(() => {});
          state.player.playing = true;
        } else {
          activeAudioEl.pause();
          if (vid) vid.pause();
          state.player.playing = false;
        }
        updatePlayerDomOnly();
        return;
      } else if (vid) {
        if (vid.paused) {
          vid.play().catch(() => {});
          state.player.playing = true;
        } else {
          vid.pause();
          state.player.playing = false;
        }
        updatePlayerDomOnly();
        return;
      }
    }

    stopActivePlayer(false);
    state.player.scope = scope;
    state.player.songKey = songKey;
    state.player.mode = hasOgg && hasWebm ? "mix" : hasOgg ? "ogg" : "webm";
    state.player.url = url;
    state.player.playing = true;
    state.player.currentTime = 0;
    state.player.duration = 0;

    let vidEl = null;
    if (hasWebm && (scope === "inspector" || scope === "modal")) {
      const box = document.querySelector(`[data-player-scope="${scope}"]`);
      const stage = box && box.querySelector(".preview-video-stage");
      vidEl = stage && stage.querySelector("video");
      if (stage && vidEl) {
        stage.style.display = "block";
        vidEl.loop = true;
        vidEl.muted = hasOgg;
        vidEl.src = webmUrl;
        if (!hasOgg) {
          vidEl.onloadedmetadata = () => {
            state.player.duration = vidEl.duration || 0;
            updatePlayerDomOnly();
          };
          vidEl.ontimeupdate = () => {
            state.player.currentTime = vidEl.currentTime || 0;
            state.player.duration = vidEl.duration || state.player.duration;
            updatePlayerDomOnly();
          };
          vidEl.play().catch(() => {
            state.player.playing = false;
            updatePlayerDomOnly();
          });
          updatePlayerDomOnly();
          return;
        }
        vidEl.play().catch(() => {});
      }
    }

    const audio = new Audio(url);
    audio.loop = hasWebm;
    activeAudioEl = audio;
    audio.addEventListener("loadedmetadata", () => {
      state.player.duration = audio.duration || 0;
      updatePlayerDomOnly();
    });
    audio.addEventListener("timeupdate", () => {
      state.player.currentTime = audio.currentTime || 0;
      state.player.duration = audio.duration || state.player.duration;
      updatePlayerDomOnly();
    });
    audio.addEventListener("ended", () => {
      if (!audio.loop) {
        state.player.playing = false;
        state.player.currentTime = 0;
        if (vidEl) vidEl.pause();
        updatePlayerDomOnly();
      }
    });
    audio.addEventListener("error", () => {
      state.player.playing = false;
      if (vidEl) vidEl.pause();
      showToast("Could not play preview stream.");
      updatePlayerDomOnly();
    });
    audio.play().catch(() => {
      state.player.playing = false;
      if (vidEl) vidEl.pause();
      updatePlayerDomOnly();
    });
    updatePlayerDomOnly();
  }

  function renderPreviewPlayerHtml(scope, songKey, oggKey, webmKey, activeMode) {
    const hasOgg = Boolean(oggKey);
    const hasWebm = Boolean(webmKey);
    const mode = activeMode || (hasOgg && hasWebm ? "mix" : hasOgg ? "ogg" : "webm");
    const hasAny = hasOgg || hasWebm;
    const isPlaying =
      state.player.scope === scope && state.player.songKey === songKey && state.player.playing;
    const formatLabel = hasOgg && hasWebm ? "OGG + WEBM" : hasOgg ? "OGG" : hasWebm ? "WEBM" : "NONE";
    return `
      <div class="preview-player" data-player-scope="${escapeHtml(scope)}" data-song-key="${escapeHtml(songKey)}" data-ogg="${escapeHtml(oggKey || "")}" data-webm="${escapeHtml(webmKey || "")}" data-mode="${escapeHtml(mode)}">
        <div class="preview-player-top">
          <button class="play-circle" type="button" data-player-play ${hasAny ? "" : "disabled"} title="${hasAny ? "Play / pause preview (OGG + looping WebM)" : "No preview file in R2"}">
            ${isPlaying ? ICONS.pause : ICONS.play}
          </button>
          <div class="preview-track" data-player-seek>
            <div class="preview-track-fill" data-player-fill style="width:0%;"></div>
          </div>
          <span class="preview-time" data-player-time>${hasAny ? "0:00 / --:--" : "No preview"}</span>
          <span class="preview-format-label">${formatLabel}</span>
        </div>
        <div class="preview-video-stage" style="display:none;"><video playsinline loop muted></video></div>
      </div>
    `;
  }

  // ---- View Switching ----
  function syncRightPaneVisibility() {
    const allowed = shouldShowInspectorPane(state.activeView);
    const show = allowed && !state.rightPaneCollapsed;
    $("inspectorPane").classList.toggle("hidden", !show);
    $("paneResizer").classList.toggle("hidden", !show);
    if ($("btnExpandInspector")) {
      $("btnExpandInspector").style.display = allowed && state.rightPaneCollapsed ? "inline-flex" : "none";
    }
    renderActionsFooter();
  }

  function switchView(viewName) {
    state.activeView = viewName;
    document.querySelectorAll(".nav-item").forEach((b) => {
      b.classList.toggle("active", b.dataset.view === viewName);
    });
    document.querySelectorAll(".view-panel").forEach((p) => {
      p.classList.toggle("active", p.id === "view-" + viewName);
    });
    syncRightPaneVisibility();

    if (viewName === "catalog") {
      if (state.connected && state.dlcs.some((d) => !d.songsLoaded) && !state.catalogLoading) {
        state.catalogLoading = true;
        post({ cmd: "load_all_songs" });
      }
      renderCatalog();
    } else if (viewName === "sheet") {
      if (state.connected && !state.sheetWorkbook && !state.sheetLoading) {
        state.sheetLoading = true;
        post({ cmd: "load_sheet", force: false });
      }
      renderSheet();
    } else if (viewName === "gears") {
      if (state.connected && state.gearsEntries.length === 0 && !state.gearsLoading) {
        state.gearsLoading = true;
        post({ cmd: "load_gears_assets", force: false });
      }
      renderGears();
    } else if (viewName === "library") {
      post({ cmd: "run_local_audit" });
    } else if (viewName === "settings") {
      post({ cmd: "get_cache_stats" });
    }
  }

  // ---- Settings & Active Option Pills Sync ----
  function applyConfigToUi(cfg) {
    state.config = cfg;
    document.body.dataset.density = cfg.ui_density || "compact";

    $("inpApiUrl").value = cfg.api_url || "";
    $("inpToken").value = cfg.token || "";
    $("inpRootPrefix").value = cfg.root_prefix || "";
    $("inpDlcDir").value = cfg.dlc_dir || "";
    $("inpSongDir").value = cfg.song_dir || "Songs";
    $("inpOutputDir").value = cfg.output_dir || "";
    $("inpSettingsOutput").value = cfg.output_dir || "";
    $("selWorkers").value = String(cfg.workers || 6);
    $("selSettingsWorkers").value = String(cfg.workers || 6);

    $("selPathMode").value = cfg.path_mode || "preserve";
    $("selFileFilter").value = cfg.file_filter || "all";
    $("inpExcludeExt").value = (cfg.exclude_extensions || []).join(", ");
    $("inpIncludeExt").value = (cfg.include_extensions || []).join(", ");
    $("rowIncludeExt").style.display = cfg.file_filter === "custom" ? "" : "none";

    $("optMissingOnly").checked = Boolean(cfg.missing_only);
    $("btnQuickMissingOnly").classList.toggle("on", Boolean(cfg.missing_only));
    $("optMakeZip").checked = Boolean(cfg.make_zip);
    $("optVerifyMd5").checked = cfg.verify_md5 !== false;
    $("optResume").checked = cfg.resume !== false;
    $("optOverwrite").checked = Boolean(cfg.overwrite);
    $("optOpenAfter").checked = Boolean(cfg.open_after);

    const bw = Number(cfg.bandwidth_limit_kbps || 0);
    const presetValues = ["0", "1024", "2048", "5120", "10240", "25600"];
    if (presetValues.includes(String(bw))) {
      $("selBandwidth").value = String(bw);
      $("rowCustomBw").style.display = "none";
    } else {
      $("selBandwidth").value = "custom";
      $("rowCustomBw").style.display = "";
    }
    $("inpBandwidthKbps").value = String(bw);

    $("selDensity").value = cfg.ui_density || "compact";
    $("selDefaultSort").value = cfg.default_sort || "name_asc";
    if ($("optAssetCache")) $("optAssetCache").checked = cfg.asset_cache_enabled !== false;
    if ($("selAssetCacheLimit")) $("selAssetCacheLimit").value = String(cfg.asset_cache_limit_mb ?? 512);
    if (!state.treeSort) state.treeSort = cfg.default_sort || "name_asc";
    $("selTreeSort").value = state.treeSort;
    $("settingsSourcePath").textContent = cfg.source_path || "Defaults";

    syncAuthUi();
    updatePathModePreview();
    renderActiveOptionPills();
  }

  function syncAuthUi() {
    const url = $("inpApiUrl").value.trim();
    const isAccess = usesCloudflareAccessUrl(url);
    $("rowToken").style.display = isAccess ? "none" : "";
    $("btnSignIn").style.display = isAccess ? "inline-flex" : "none";
    $("btnSettingsSignIn").style.display = isAccess ? "inline-flex" : "none";
    $("btnSignInLabel").textContent = state.signedInEmail ? "Signed in" : "Sign in";
    $("btnSignIn").className = state.signedInEmail ? "btn" : "btn btn-primary";
    $("connAuthNote").textContent = isAccess
      ? "Private stash (Cloudflare Zero Trust): press Sign in and use your invited email for a one-time PIN."
      : "Self-hosted Worker mode: provide the read-only APP_TOKEN configured on your Worker.";
  }

  function updatePathModePreview() {
    const mode = $("selPathMode").value;
    const dlcDir = $("inpDlcDir").value.trim() || "By_DLC";
    const songDir = $("inpSongDir").value.trim() || "Songs";
    let ex = "";
    if (mode === "preserve") ex = `${dlcDir}/Arcaea/${songDir}/Halcyon [222]/Chart and OGG/halcyon.ogg`;
    else if (mode === "dlc_root") ex = `Arcaea/${songDir}/Halcyon [222]/Chart and OGG/halcyon.ogg`;
    else if (mode === "flat_songs") ex = `Arcaea/Halcyon [222]/halcyon.ogg`;
    else ex = `Halcyon [222]/halcyon.ogg`;
    $("pathModePreview").textContent = ex;
  }

  function renderActiveOptionPills() {
    const cfg = state.config;
    if (!cfg) return;
    const pills = [];
    if (cfg.missing_only) pills.push('<span class="badge badge-downloaded">MISSING ONLY</span>');
    if (cfg.verify_md5 !== false) pills.push('<span class="badge badge-accent">MD5 VERIFY</span>');
    if (cfg.file_filter && cfg.file_filter !== "all") {
      pills.push(`<span class="badge badge-partial">${escapeHtml(cfg.file_filter.replace("_", "+").toUpperCase())}</span>`);
    }
    if (cfg.path_mode && cfg.path_mode !== "preserve") {
      pills.push(`<span class="badge badge-partial">${escapeHtml(cfg.path_mode.toUpperCase())}</span>`);
    }
    if (cfg.bandwidth_limit_kbps > 0) {
      pills.push(`<span class="badge badge-partial">${escapeHtml(humanBytes(cfg.bandwidth_limit_kbps * 1024))}/S</span>`);
    }
    if (cfg.make_zip) {
      pills.push('<span class="badge badge-partial">ZIP</span>');
    }
    $("activeOptsPills").innerHTML = pills.join("");
  }

  function collectSettingsPayload(silent) {
    let bw = 0;
    if ($("selBandwidth").value === "custom") {
      bw = Math.max(0, parseInt($("inpBandwidthKbps").value, 10) || 0);
    } else {
      bw = parseInt($("selBandwidth").value, 10) || 0;
    }
    return {
      cmd: "save_config",
      silent: Boolean(silent),
      api_url: $("inpApiUrl").value.trim(),
      token: $("inpToken").value.trim(),
      root_prefix: $("inpRootPrefix").value.trim(),
      dlc_dir: $("inpDlcDir").value.trim(),
      song_dir: $("inpSongDir").value.trim(),
      output_dir: $("inpSettingsOutput").value.trim() || $("inpOutputDir").value.trim(),
      workers: parseInt($("selSettingsWorkers").value, 10) || 6,
      missing_only: $("optMissingOnly").checked,
      file_filter: $("selFileFilter").value,
      exclude_extensions: $("inpExcludeExt").value,
      include_extensions: $("inpIncludeExt").value,
      bandwidth_limit_kbps: bw,
      path_mode: $("selPathMode").value,
      make_zip: $("optMakeZip").checked,
      verify_md5: $("optVerifyMd5").checked,
      resume: $("optResume").checked,
      overwrite: $("optOverwrite").checked,
      open_after: $("optOpenAfter").checked,
      ui_density: $("selDensity").value,
      default_sort: $("selDefaultSort").value,
      asset_cache_enabled: $("optAssetCache") ? $("optAssetCache").checked : true,
      asset_cache_limit_mb: $("selAssetCacheLimit") ? parseInt($("selAssetCacheLimit").value, 10) || 0 : 512,
    };
  }

  // ---- Tri-state Tree Checkboxes ----
  function getDlcCheckableIds(dlc) {
    const out = ["songs:" + dlc.name];
    for (const s of dlc.songs) out.push("song:" + s.id);
    for (const f of dlc.folders) {
      if (!f.is_song_container) out.push("folder:" + f.prefix);
    }
    return out;
  }

  function getNodeCheckState(row) {
    if (row.kind === "dlc") {
      const dlc = row.dlc;
      if (state.checked.has(row.id)) return "on";
      const childIds = getDlcCheckableIds(dlc);
      if (childIds.length > 0) {
        let hits = 0;
        for (const cid of childIds) if (state.checked.has(cid)) hits++;
        if (hits === childIds.length) return "on";
        if (hits > 0) return "mixed";
      }
      return "off";
    }
    if (row.kind === "songs_container") {
      const dlc = row.dlc;
      if (state.checked.has(row.id) || state.checked.has("dlc:" + dlc.name)) return "on";
      if (dlc.songsLoaded && dlc.songs.length > 0) {
        let hits = 0;
        for (const s of dlc.songs) if (state.checked.has("song:" + s.id)) hits++;
        if (hits === dlc.songs.length) return "on";
        if (hits > 0) return "mixed";
      }
      return "off";
    }
    if (row.kind === "song") {
      return state.checked.has(row.id) ||
        state.checked.has("songs:" + row.dlc.name) ||
        state.checked.has("dlc:" + row.dlc.name)
        ? "on"
        : "off";
    }
    if (row.kind === "folder") {
      return state.checked.has(row.id) || (row.dlc && state.checked.has("dlc:" + row.dlc.name))
        ? "on"
        : "off";
    }
    return state.checked.has(row.id) ? "on" : "off";
  }

  function toggleRowCheck(row) {
    const cur = getNodeCheckState(row);
    const turnOn = cur !== "on";

    if (row.kind === "dlc") {
      if (turnOn) {
        state.checked.add(row.id);
        for (const cid of getDlcCheckableIds(row.dlc)) state.checked.add(cid);
      } else {
        state.checked.delete(row.id);
        for (const cid of getDlcCheckableIds(row.dlc)) state.checked.delete(cid);
      }
    } else if (row.kind === "songs_container") {
      if (turnOn) {
        state.checked.add(row.id);
        for (const s of row.dlc.songs) state.checked.add("song:" + s.id);
      } else {
        state.checked.delete(row.id);
        state.checked.delete("dlc:" + row.dlc.name);
        for (const s of row.dlc.songs) state.checked.delete("song:" + s.id);
      }
    } else if (row.kind === "song") {
      const dlc = row.dlc;
      if (turnOn) {
        state.checked.add(row.id);
      } else {
        if (state.checked.has("dlc:" + dlc.name) || state.checked.has("songs:" + dlc.name)) {
          const hadDlc = state.checked.has("dlc:" + dlc.name);
          state.checked.delete("dlc:" + dlc.name);
          state.checked.delete("songs:" + dlc.name);
          for (const s of dlc.songs) {
            if ("song:" + s.id !== row.id) state.checked.add("song:" + s.id);
          }
          if (hadDlc) {
            for (const f of dlc.folders) {
              if (!f.is_song_container) state.checked.add("folder:" + f.prefix);
            }
          }
        }
        state.checked.delete(row.id);
      }
    } else if (row.kind === "folder") {
      if (turnOn) {
        state.checked.add(row.id);
      } else {
        if (row.dlc && state.checked.has("dlc:" + row.dlc.name)) {
          state.checked.delete("dlc:" + row.dlc.name);
          state.checked.add("songs:" + row.dlc.name);
          for (const f of row.dlc.folders) {
            if (!f.is_song_container && "folder:" + f.prefix !== row.id) {
              state.checked.add("folder:" + f.prefix);
            }
          }
        }
        state.checked.delete(row.id);
      }
    }
    renderTree();
    updateSelectionSummary();
  }

  // ---- Tree Sorting, Filtering, Breadcrumbs & History ----
  function matchesStatus(localStatus) {
    if (state.statusFilter === "all") return true;
    return (localStatus || "missing") === state.statusFilter;
  }

  function sortComparator(aName, aStatus, aPrefix, bName, bStatus, bPrefix) {
    const mode = state.treeSort || "name_asc";
    if (mode === "name_desc") {
      return bName.localeCompare(aName, undefined, { numeric: true, sensitivity: "base" });
    }
    if (mode === "status") {
      const diff = statusRank(aStatus) - statusRank(bStatus);
      if (diff !== 0) return diff;
    } else if (mode === "size_desc") {
      const sa = state.sizesBytes.get(aPrefix) || 0;
      const sb = state.sizesBytes.get(bPrefix) || 0;
      if (sb !== sa) return sb - sa;
    }
    return aName.localeCompare(bName, undefined, { numeric: true, sensitivity: "base" });
  }

  function buildVisibleRows() {
    const needle = state.filterText.trim().toLowerCase();
    const rows = [];

    const sortedDlcs = [...state.dlcs].sort((a, b) =>
      sortComparator(
        a.name,
        a.local ? a.local.status : "missing",
        a.prefix,
        b.name,
        b.local ? b.local.status : "missing",
        b.prefix
      )
    );

    for (const dlc of sortedDlcs) {
      const dlcStatus = dlc.local ? dlc.local.status : "missing";
      const dlcNameHit = !needle || dlc.name.toLowerCase().includes(needle);

      const matchingSongs = dlc.songs
        .filter((s) => {
          const sHit = !needle || dlcNameHit || s.title.toLowerCase().includes(needle);
          const stHit = matchesStatus(s.local ? s.local.status : "missing");
          return sHit && stHit;
        })
        .sort((a, b) =>
          sortComparator(
            a.title,
            a.local ? a.local.status : "missing",
            a.prefix,
            b.title,
            b.local ? b.local.status : "missing",
            b.prefix
          )
        );

      const assetFolders = dlc.folders.filter((f) => !f.is_song_container && !/^gears?$/i.test(f.name));
      const matchingFolders = assetFolders
        .filter((f) => {
          const fHit = !needle || dlcNameHit || f.name.toLowerCase().includes(needle);
          const stHit = matchesStatus(f.local ? f.local.status : "missing");
          return fHit && stHit;
        })
        .sort((a, b) =>
          sortComparator(
            a.name,
            a.local ? a.local.status : "missing",
            a.prefix,
            b.name,
            b.local ? b.local.status : "missing",
            b.prefix
          )
        );

      const dlcStatusHit = matchesStatus(dlcStatus);
      const showDlc =
        (dlcNameHit && dlcStatusHit) || matchingSongs.length > 0 || matchingFolders.length > 0;
      if (!showDlc) continue;

      const forceExpand = needle.length > 0 && !dlcNameHit;
      const isOpen = dlc.open || forceExpand;
      const dlcInfo = dlc.songsLoaded
        ? `${dlc.songs.length} song${dlc.songs.length === 1 ? "" : "s"}`
        : `${dlc.folders.length} folder${dlc.folders.length === 1 ? "" : "s"}`;

      rows.push({
        id: "dlc:" + dlc.name,
        parentId: "",
        kind: "dlc",
        depth: 0,
        label: dlc.name,
        localStatus: dlcStatus,
        info: dlcInfo,
        infoWarn: false,
        size: state.sizes.get(dlc.prefix) || "",
        hasChildren: true,
        open: isOpen,
        dlc,
        prefix: dlc.prefix,
      });

      if (!isOpen) continue;

      const hasSongContainer =
        dlc.folders.some((f) => f.is_song_container) || dlc.songs.length > 0;
      if (hasSongContainer) {
        const songContainerFolder = dlc.folders.find((f) => f.is_song_container);
        const songPrefix = songContainerFolder
          ? songContainerFolder.prefix
          : dlc.prefix + (state.config ? state.config.song_dir : "Songs") + "/";
        const songsOpen = dlc.songsOpen || forceExpand;
        const songsInfo = dlc.songsLoading
          ? "Loading..."
          : dlc.songsLoaded
            ? `${dlc.songs.length} titles`
            : "Expand to load";
        const songsLocal =
          songContainerFolder && songContainerFolder.local
            ? songContainerFolder.local.status
            : dlcStatus;

        if (!needle || dlcNameHit || matchingSongs.length > 0) {
          rows.push({
            id: "songs:" + dlc.name,
            parentId: "dlc:" + dlc.name,
            kind: "songs_container",
            depth: 1,
            label: state.config ? state.config.song_dir : "Songs",
            localStatus: songsLocal,
            info: songsInfo,
            infoWarn: false,
            size: state.sizes.get(songPrefix) || "",
            hasChildren: true,
            open: songsOpen,
            dlc,
            prefix: songPrefix,
          });

          if (songsOpen && dlc.songsLoaded) {
            for (const song of matchingSongs) {
              const songInfo = song.has_chart
                ? (song.chart_dir || "Chart and OGG") + (song.has_preview ? " + Preview" : "")
                : "No chart folder";
              rows.push({
                id: "song:" + song.id,
                parentId: "songs:" + dlc.name,
                kind: "song",
                depth: 2,
                label: song.title,
                localStatus: song.local ? song.local.status : "missing",
                info: songInfo,
                infoWarn: !song.has_chart,
                size: state.sizes.get(song.prefix) || "",
                hasChildren: false,
                open: false,
                dlc,
                song,
                prefix: song.prefix,
              });
            }
          }
        }
      }

      for (const folder of matchingFolders) {
        const fc = state.folderChildren.get(folder.prefix);
        const fOpen = fc ? fc.open : false;
        rows.push({
          id: "folder:" + folder.prefix,
          parentId: "dlc:" + dlc.name,
          kind: "folder",
          depth: 1,
          label: folder.name,
          localStatus: folder.local ? folder.local.status : "missing",
          info: fc && fc.loading ? "Loading..." : "DLC Asset Folder",
          infoWarn: false,
          size: state.sizes.get(folder.prefix) || "",
          hasChildren: true,
          open: fOpen,
          dlc,
          folder,
          prefix: folder.prefix,
        });

        if (fOpen && fc && fc.loaded) {
          appendSubfolderRows(rows, fc, 2, dlc, "folder:" + folder.prefix);
        }
      }
    }

    state.visibleRows = rows;
  }

  function appendSubfolderRows(rows, fc, depth, dlc, parentId) {
    for (const sub of fc.folders) {
      if (!matchesStatus(sub.local ? sub.local.status : "missing")) continue;
      const subFc = state.folderChildren.get(sub.prefix);
      const subOpen = subFc ? subFc.open : false;
      rows.push({
        id: "folder:" + sub.prefix,
        parentId,
        kind: "folder",
        depth,
        label: sub.name,
        localStatus: sub.local ? sub.local.status : "missing",
        info: "Folder",
        infoWarn: false,
        size: state.sizes.get(sub.prefix) || "",
        hasChildren: true,
        open: subOpen,
        dlc,
        folder: sub,
        prefix: sub.prefix,
      });
      if (subOpen && subFc && subFc.loaded) {
        appendSubfolderRows(rows, subFc, depth + 1, dlc, "folder:" + sub.prefix);
      }
    }
  }

  function renderDlcThumbHtml(dlc) {
    const mono = dlcMonogram(dlc.name);
    if (dlc.eyecatch_key) {
      const url = buildAssetUrl(dlc.eyecatch_key);
      return `<div class="dlc-thumb"><img src="${escapeHtml(url)}" alt="${escapeHtml(dlc.name)}" loading="lazy" onerror="this.style.display='none';this.nextElementSibling.style.display='flex';" /><div class="dlc-monogram" style="display:none;">${escapeHtml(mono)}</div></div>`;
    }
    return `<div class="dlc-thumb"><div class="dlc-monogram">${escapeHtml(mono)}</div></div>`;
  }

  function renderTree() {
    buildVisibleRows();
    const container = $("treeRows");
    const empty = $("treeEmpty");
    $("navBadgeDlc").textContent = state.connected ? String(state.dlcs.length) : "";

    if (state.visibleRows.length === 0) {
      container.innerHTML = "";
      empty.style.display = "block";
      if (state.connected && (state.filterText || state.statusFilter !== "all")) {
        empty.innerHTML =
          "<div>No items match current filter</div><div class='tree-empty-sub'>Clear search or switch status filter to All.</div>";
      } else if (state.scanBusy) {
        empty.innerHTML =
          "<div>Connecting to stash...</div><div class='tree-empty-sub'>Fetching bucket index, eyecatches, and local disk status.</div>";
      }
      return;
    }

    empty.style.display = "none";
    const html = new Array(state.visibleRows.length);
    for (let i = 0; i < state.visibleRows.length; i++) {
      const r = state.visibleRows[i];
      const chkState = getNodeCheckState(r);
      const isFocused = r.id === state.focusedId;
      const indentPx = r.depth * 18;
      const chkInner =
        chkState === "on" ? ICONS.check : chkState === "mixed" ? ICONS.minus : "";

      let nameContent = "";
      if (r.kind === "dlc") {
        nameContent = `${renderDlcThumbHtml(r.dlc)}<span class="node-label" title="${escapeHtml(r.label)}">${escapeHtml(r.label)}</span>`;
      } else if (r.kind === "song") {
        const parsed = splitSongTitleArtist(r.label, r.song && r.song.song_id_num);
        const isInsp =
          state.inspector.active &&
          state.inspector.kind === "song" &&
          state.inspector.id === r.song.id;
        const idChip =
          parsed.idNum !== null && parsed.idNum !== undefined
            ? `<span class="song-id-chip">[${parsed.idNum}]</span>`
            : "";
        nameContent = `<span class="node-icon">${ICONS.song}</span><button type="button" class="song-name-link${isInsp ? " active-insp" : ""}" data-role="song-name" data-tree-song-idx="${i}" title="Click song name to inspect contents">${escapeHtml(parsed.name || r.label)}</button>${idChip}`;
      } else {
        const iconSvg = r.kind === "songs_container" ? ICONS.songs : ICONS.folder;
        nameContent = `<span class="node-icon">${iconSvg}</span><span class="node-label" title="${escapeHtml(r.label)}">${escapeHtml(r.label)}</span>`;
      }

      html[i] = `<div class="tree-row${chkState !== "off" ? " checked" : ""}${isFocused ? " focused" : ""}" data-idx="${i}" data-kind="${r.kind}">
        <div class="tree-cell-name" style="padding-left:${indentPx}px">
          <span class="tree-expander${r.hasChildren ? "" : " leaf"}${r.open ? " open" : ""}" data-action="expand">${ICONS.chevron}</span>
          <span class="chk${chkState === "on" ? " on" : chkState === "mixed" ? " mixed" : ""}" data-action="check">${chkInner}</span>
          ${nameContent}
        </div>
        <div>${badgeHtml(r.localStatus)}</div>
        <div class="tree-cell-info${r.infoWarn ? " warn" : ""}" title="${escapeHtml(r.info)}">${escapeHtml(r.info)}</div>
        <div class="tree-cell-size">${escapeHtml(r.size)}</div>
      </div>`;
    }
    container.innerHTML = html.join("");
  }

  function updateBreadcrumbs(row) {
    const bc = $("breadcrumbs");
    const crumbs = [{ id: "", label: "Stash" }];
    if (row) {
      if (row.dlc) {
        crumbs.push({ id: "dlc:" + row.dlc.name, label: row.dlc.name });
      }
      if (row.kind === "songs_container" || row.kind === "song") {
        crumbs.push({
          id: "songs:" + row.dlc.name,
          label: state.config ? state.config.song_dir : "Songs",
        });
      }
      if (row.kind === "song" && row.song) {
        crumbs.push({ id: row.id, label: row.song.title });
      } else if (row.kind === "folder") {
        crumbs.push({ id: row.id, label: row.label });
      }
    }

    bc.innerHTML = crumbs
      .map((c, idx) => {
        const isLast = idx === crumbs.length - 1;
        const sep = idx > 0 ? '<span class="crumb-sep">/</span>' : "";
        return `${sep}<button class="crumb${isLast ? " current" : ""}" data-crumb="${escapeHtml(c.id)}" title="${escapeHtml(c.label)}">${escapeHtml(c.label)}</button>`;
      })
      .join("");

    $("btnNavBack").disabled = state.navPos <= 0;
    $("btnNavFwd").disabled = state.navPos < 0 || state.navPos >= state.navHistory.length - 1;
    $("btnNavUp").disabled = !row || !row.parentId;
  }

  function pushNavHistory(id) {
    if (!id) return;
    if (state.navPos >= 0 && state.navHistory[state.navPos] === id) return;
    state.navHistory = state.navHistory.slice(0, state.navPos + 1);
    state.navHistory.push(id);
    if (state.navHistory.length > 60) state.navHistory.shift();
    state.navPos = state.navHistory.length - 1;
  }

  function navigateToNodeId(id) {
    if (!id) {
      state.focusedId = "";
      renderTree();
      updateBreadcrumbs(null);
      return;
    }
    if (id.startsWith("songs:") || id.startsWith("song:")) {
      const dlcName = id.startsWith("songs:") ? id.slice(6) : id.slice(5).split("/")[0];
      const dlc = state.dlcMap.get(dlcName);
      if (dlc) {
        dlc.open = true;
        if (id.startsWith("song:")) dlc.songsOpen = true;
      }
    }
    renderTree();
    const row = state.visibleRows.find((r) => r.id === id);
    if (row) {
      focusRow(row, false);
      const idx = state.visibleRows.indexOf(row);
      const el = $("treeRows").querySelector(`[data-idx="${idx}"]`);
      if (el) el.scrollIntoView({ block: "nearest" });
    }
  }

  function toggleExpandRow(row) {
    if (!row.hasChildren) return;
    if (row.kind === "dlc") {
      row.dlc.open = !row.dlc.open;
      renderTree();
      return;
    }
    if (row.kind === "songs_container") {
      row.dlc.songsOpen = !row.dlc.songsOpen;
      if (row.dlc.songsOpen && !row.dlc.songsLoaded && !row.dlc.songsLoading) {
        row.dlc.songsLoading = true;
        post({ cmd: "load_songs", dlc_name: row.dlc.name });
      }
      renderTree();
      return;
    }
    if (row.kind === "folder") {
      let fc = state.folderChildren.get(row.prefix);
      if (!fc) {
        fc = { loaded: false, loading: true, open: true, folders: [], files: [] };
        state.folderChildren.set(row.prefix, fc);
        post({
          cmd: "load_folder_children",
          node_id: row.id,
          dlc_name: row.dlc ? row.dlc.name : "",
          prefix: row.prefix,
        });
      } else {
        fc.open = !fc.open;
      }
      renderTree();
    }
  }

  /**
   * Focus a row in Stash Tree. NEVER populates the right-hand contents pane!
   */
  function focusRow(row, recordHistory = true) {
    if (!row) return;
    state.focusedId = row.id;
    if (recordHistory) pushNavHistory(row.id);
    renderTree();
    updateBreadcrumbs(row);
    updateSelectionSummary();
  }

  // ---- Click-Only Inspection Triggers ----
  function inspectDlcPreview(dlc) {
    if (!dlc) return;
    stopActivePlayer(false);
    const foldersCount = (dlc.folders || []).length;
    state.inspector = {
      active: true,
      loading: false,
      kind: "dlc",
      id: dlc.id || `dlc:${dlc.name}`,
      title: dlc.name,
      subtitle: dlc.songsLoaded ? `${dlc.songs.length} songs · ${foldersCount} folders` : `${foldersCount} folders`,
      prefix: dlc.prefix || "",
      relPath: dlc.local ? dlc.local.rel_path || "" : "",
      dlcName: dlc.name,
      dlcEyecatchKey: dlc.eyecatch_key || null,
      songIdNum: null,
      song: null,
      media: null,
      accentColor: "#7aa8e8",
      modes: [],
      previewLayers: [],
      local: dlc.local || null,
      totalBytes: dlc.local ? dlc.local.bytes_remote || 0 : 0,
      files: [],
      checkedFiles: new Set(),
    };
    renderInspectorPane();
    renderActionsFooter();
  }

  function inspectSong(song, dlc) {
    if (!song) return;
    stopActivePlayer(false);
    const parsed = splitSongTitleArtist(song.title, song.song_id_num);
    const dlcObj = dlc || state.dlcMap.get(song.dlc) || null;
    const mediaGuess = resolveSongPreviewMedia(song, state.previewIndex);

    state.inspector.active = true;
    state.inspector.loading = true;
    state.inspector.kind = "song";
    state.inspector.id = song.id;
    state.inspector.title = parsed.name || song.title;
    state.inspector.subtitle = parsed.artist;
    state.inspector.prefix = song.prefix;
    state.inspector.dlcName = song.dlc;
    state.inspector.songIdNum = parsed.idNum;
    state.inspector.song = song;
    state.inspector.gear = null;
    state.inspector.media = {
      eyecatch_key: (song.media && song.media.eyecatch_key) || null,
      cover_key: (song.media && song.media.cover_key) || null,
      preview_ogg_key: mediaGuess.oggKey,
      preview_webm_key: mediaGuess.webmKey,
      has_mv: mediaGuess.hasMv,
    };
    state.inspector.dlcEyecatchKey = dlcObj ? dlcObj.eyecatch_key : null;
    state.inspector.local = song.local || null;
    state.inspector.files = [];
    state.inspector.checkedFiles.clear();

    renderInspectorPane();
    if (state.activeView === "browse") renderTree();
    if (state.activeView === "catalog") renderCatalog();

    post({
      cmd: "inspect_node",
      kind: "song",
      dlc_name: song.dlc,
      prefix: song.prefix,
      song_title: song.title,
    });
  }

  function renderBuiltGearStage(manifest, prefix, stageW, stageH) {
    const layers = [];
    const pushLayer = (obj, fallbackOrder, isBg) => {
      if (!obj || !obj.file) return;
      const w = Number(obj.w) || 0;
      const h = Number(obj.h) || 0;
      if (w <= 0 || h <= 0) return;
      const sx = Number(obj.scaleX ?? 1);
      const sy = Number(obj.scaleY ?? 1);
      const drawMode = Number(obj.drawMode ?? 0);
      const stretchFull = Boolean(isBg && drawMode === 0 && h * Math.abs(sy) < 200);
      layers.push({
        name: obj.name || "",
        file: obj.file,
        x: Number(obj.x ?? 0),
        y: Number(obj.y ?? 0),
        w,
        h,
        sx,
        sy,
        stretchFull,
        pivotX: Number(obj.pivotX ?? 0.5),
        pivotY: Number(obj.pivotY ?? 0.5),
        rotZ: Number(obj.rotZ ?? 0),
        flipX: Boolean(obj.flipX),
        flipY: Boolean(obj.flipY),
        order: Number(obj.order ?? fallbackOrder),
        alpha: Array.isArray(obj.color) && obj.color.length >= 4 ? Number(obj.color[3]) : 1,
      });
    };

    pushLayer(manifest.bg, 1, true);
    if (Array.isArray(manifest.frameLayers)) {
      manifest.frameLayers.forEach((l, i) => pushLayer(l, 100 + i, false));
    }
    const modesObj = manifest.modes || {};
    const mode4 = modesObj["4B"] || Object.values(modesObj)[0];
    if (mode4 && typeof mode4 === "object") {
      if (mode4.judgmentLine) pushLayer(mode4.judgmentLine, 102, false);
      if (mode4.buttons && typeof mode4.buttons === "object") {
        Object.values(mode4.buttons).forEach((b) => {
          if (b && b.normal) pushLayer(b.normal, 110, false);
          if (b && Array.isArray(b.decos)) b.decos.forEach((d) => pushLayer(d, 112, false));
        });
      }
    }
    pushLayer(manifest.judgmentShine, 54, false);
    pushLayer(manifest.judgmentLine, 100, false);

    if (layers.length === 0) return "";

    let minX = -(manifest.bg && manifest.bg.w ? Number(manifest.bg.w) * 0.5 : 251);
    let maxX = -minX;
    for (const l of layers) {
      const dw = l.w * Math.abs(l.sx);
      const x0 = l.x - l.pivotX * dw;
      const x1 = x0 + dw;
      if (x0 < minX) minX = x0;
      if (x1 > maxX) maxX = x1;
    }
    const spanW = Math.max(520, maxX - minX + 40);
    const scale = Math.min((stageH - 12) / 1080, (stageW - 16) / spanW);
    const cx = stageW * 0.5;
    const cy = stageH * 0.5;

    layers.sort((a, b) => a.order - b.order);

    const imgs = layers
      .map((l, idx) => {
        const nameAttr = l.name ? ` data-layer-name="${escapeHtml(l.name)}"` : "";
        const dw = l.w * Math.abs(l.sx) * scale;
        const dh = (l.stretchFull ? 1080 : l.h * Math.abs(l.sy)) * scale;
        const left = cx + l.x * scale - l.pivotX * dw;
        const top = cy - l.y * scale - (1 - l.pivotY) * dh;
        const transforms = [];
        if (l.flipX || l.sx < 0) transforms.push("scaleX(-1)");
        if (l.flipY || l.sy < 0) transforms.push("scaleY(-1)");
        if (Math.abs(l.rotZ) > 0.01) transforms.push(`rotate(${(-l.rotZ).toFixed(1)}deg)`);
        const tCss = transforms.length ? `transform:${transforms.join(" ")};` : "";
        const url = buildAssetUrl(prefix + l.file);
        const bgFilter = l.stretchFull ? "filter:brightness(0.24);" : "";
        return `<img${nameAttr} data-layer-idx="${idx}" data-bx="${l.x}" data-by="${l.y}" data-bw="${l.w}" data-bh="${l.h}" data-bsx="${l.sx}" data-bsy="${l.sy}" data-bpx="${l.pivotX}" data-bpy="${l.pivotY}" data-brot="${l.rotZ}" data-balpha="${l.alpha}" data-stretch="${l.stretchFull ? 1 : 0}" data-flipx="${l.flipX ? 1 : 0}" data-flipy="${l.flipY ? 1 : 0}" src="${escapeHtml(url)}" alt="" loading="lazy" style="position:absolute;left:${left.toFixed(1)}px;top:${top.toFixed(1)}px;width:${dw.toFixed(1)}px;height:${dh.toFixed(1)}px;z-index:${l.order};opacity:${l.alpha};${bgFilter}${tCss}pointer-events:none;display:block;" />`;
      })
      .join("");

    return `<div class="gear-built-stage" data-stage-scale="${scale}" data-stage-cx="${cx}" data-stage-cy="${cy}" style="height:${stageH}px;">
      <div style="position:relative;width:${stageW}px;height:${stageH}px;margin:0 auto;">${imgs}</div>
    </div>`;
  }

  let builtGearRafId = null;
  function stopBuiltGearAnimation() {
    if (builtGearRafId !== null) {
      if (typeof cancelAnimationFrame === "function") cancelAnimationFrame(builtGearRafId);
      builtGearRafId = null;
    }
  }

  function evalCurve(keys, t, isVec) {
    if (!keys || !keys.length) return null;
    if (keys.length === 1 || t <= keys[0].time) return keys[0].value;
    const last = keys[keys.length - 1];
    if (t >= last.time) return last.value;
    for (let i = 0; i < keys.length - 1; i++) {
      const a = keys[i];
      const b = keys[i + 1];
      if (t >= a.time && t <= b.time) {
        const dt = b.time - a.time;
        const u = dt > 1e-6 ? (t - a.time) / dt : 0;
        if (!isVec) return Number(a.value) + (Number(b.value) - Number(a.value)) * u;
        const out = {};
        for (const k of Object.keys(a.value || {})) {
          out[k] = Number(a.value[k] ?? 0) + (Number((b.value || {})[k] ?? 0) - Number(a.value[k] ?? 0)) * u;
        }
        return out;
      }
    }
    return last.value;
  }

  function startBuiltGearAnimation(animationsJson) {
    stopBuiltGearAnimation();
    if (typeof requestAnimationFrame !== "function") return;
    const stage = document.querySelector(".gear-built-stage[data-stage-scale]");
    if (!stage || !animationsJson || !Array.isArray(animationsJson.clips)) return;

    const scale = Number(stage.dataset.stageScale) || 0.23;
    const cx = Number(stage.dataset.stageCx) || 170;
    const cy = Number(stage.dataset.stageCy) || 130;

    const byName = new Map();
    stage.querySelectorAll("img[data-layer-name]").forEach((img) => {
      const nm = img.dataset.layerName;
      if (!byName.has(nm)) byName.set(nm, []);
      byName.get(nm).push(img);
    });

    const tracks = [];
    for (const c of animationsJson.clips) {
      const cl = c && c.clip;
      if (!cl) continue;
      const dur = Math.max(0.2, Number(cl.duration) || 1.0);
      const owner = c.owner || "";
      const bindTarget = (path) => {
        const leaf = String(path || "").split("/").pop() || owner;
        return byName.get(leaf) || byName.get(owner) || null;
      };
      for (const r of cl.rotations || []) {
        const els = bindTarget(r.path);
        if (els && r.keys && r.keys.length) tracks.push({ kind: "rot", els, keys: r.keys, dur });
      }
      for (const p of cl.positions || []) {
        const els = bindTarget(p.path);
        if (els && p.keys && p.keys.length) tracks.push({ kind: "pos", els, keys: p.keys, dur });
      }
      for (const s of cl.scales || []) {
        const els = bindTarget(s.path);
        if (els && s.keys && s.keys.length) tracks.push({ kind: "scl", els, keys: s.keys, dur });
      }
      for (const f of cl.floats || []) {
        const attr = String(f.attribute || "");
        if (attr === "m_Color.a" || attr === "m_alpha" || attr === "m_IsActive") {
          const els = bindTarget(f.path);
          if (els && f.keys && f.keys.length) tracks.push({ kind: attr, els, keys: f.keys, dur });
        }
      }
    }
    if (!tracks.length) return;

    const t0 = performance.now();
    const tick = (now) => {
      if (!stage.isConnected) {
        stopBuiltGearAnimation();
        return;
      }
      const elapsed = (now - t0) / 1000;
      const stateByEl = new Map();
      const getSt = (el) => {
        let st = stateByEl.get(el);
        if (!st) {
          st = {
            x: Number(el.dataset.bx),
            y: Number(el.dataset.by),
            sx: Number(el.dataset.bsx),
            sy: Number(el.dataset.bsy),
            rot: Number(el.dataset.brot),
            alpha: Number(el.dataset.balpha),
            active: true,
          };
          stateByEl.set(el, st);
        }
        return st;
      };

      for (const tr of tracks) {
        const lt = elapsed % tr.dur;
        if (tr.kind === "rot") {
          const q = evalCurve(tr.keys, lt, true);
          if (q) {
            const deg = (2 * Math.atan2(Number(q.z || 0), Number(q.w || 1)) * 180) / Math.PI;
            for (const el of tr.els) getSt(el).rot = deg;
          }
        } else if (tr.kind === "pos") {
          const v = evalCurve(tr.keys, lt, true);
          const v0 = (tr.keys[0] && tr.keys[0].value) || {};
          if (v) {
            const dx = Number(v.x || 0) - Number(v0.x || 0);
            const dy = Number(v.y || 0) - Number(v0.y || 0);
            if (Math.abs(dx) < 600 && Math.abs(dy) < 600) {
              for (const el of tr.els) {
                const st = getSt(el);
                st.x = Number(el.dataset.bx) + dx;
                st.y = Number(el.dataset.by) + dy;
              }
            }
          }
        } else if (tr.kind === "scl") {
          const v = evalCurve(tr.keys, lt, true);
          if (v) {
            for (const el of tr.els) {
              const st = getSt(el);
              st.sx = Number(v.x ?? 1);
              st.sy = Number(v.y ?? 1);
            }
          }
        } else if (tr.kind === "m_Color.a" || tr.kind === "m_alpha") {
          const a = evalCurve(tr.keys, lt, false);
          if (a !== null) {
            for (const el of tr.els) getSt(el).alpha = Math.max(0, Math.min(1, Number(a)));
          }
        } else if (tr.kind === "m_IsActive") {
          const act = evalCurve(tr.keys, lt, false);
          if (act !== null) {
            for (const el of tr.els) getSt(el).active = Number(act) >= 0.5;
          }
        }
      }

      for (const [el, st] of stateByEl.entries()) {
        const bw = Number(el.dataset.bw);
        const bh = Number(el.dataset.bh);
        const bpx = Number(el.dataset.bpx);
        const bpy = Number(el.dataset.bpy);
        const stretch = el.dataset.stretch === "1";
        const dw = bw * Math.abs(st.sx) * scale;
        const dh = (stretch ? 1080 : bh * Math.abs(st.sy)) * scale;
        const left = cx + st.x * scale - bpx * dw;
        const top = cy - st.y * scale - (1 - bpy) * dh;
        el.style.left = `${left.toFixed(1)}px`;
        el.style.top = `${top.toFixed(1)}px`;
        el.style.width = `${dw.toFixed(1)}px`;
        el.style.height = `${dh.toFixed(1)}px`;
        el.style.opacity = st.active ? String(st.alpha) : "0";
        const tf = [];
        if (el.dataset.flipx === "1" || st.sx < 0) tf.push("scaleX(-1)");
        if (el.dataset.flipy === "1" || st.sy < 0) tf.push("scaleY(-1)");
        if (Math.abs(st.rot) > 0.01) tf.push(`rotate(${(-st.rot).toFixed(1)}deg)`);
        el.style.transform = tf.join(" ");
      }

      builtGearRafId = requestAnimationFrame(tick);
    };
    builtGearRafId = requestAnimationFrame(tick);
  }

  let coolbombAnimTimer = null;
  let coolbombObserver = null;
  function startCoolBombAnimations() {
    if (coolbombAnimTimer) {
      clearInterval(coolbombAnimTimer);
      coolbombAnimTimer = null;
    }
    if (coolbombObserver) {
      try { coolbombObserver.disconnect(); } catch (_) {}
      coolbombObserver = null;
    }
    const stages = Array.from(document.querySelectorAll(".asset-stage-coolbomb[data-anim-frames]"));
    if (!stages.length) return;
    const parsed = stages
      .map((el) => {
        try {
          const frames = JSON.parse(el.dataset.animFrames || "[]");
          const img = el.querySelector("img");
          return frames.length > 1 && img ? { el, img, frames, idx: 0, visible: true } : null;
        } catch (_) {
          return null;
        }
      })
      .filter(Boolean);
    if (!parsed.length) return;

    if (typeof IntersectionObserver === "function") {
      const byEl = new Map(parsed.map((p) => [p.el, p]));
      coolbombObserver = new IntersectionObserver(
        (entries) => {
          for (const ent of entries) {
            const item = byEl.get(ent.target);
            if (item) item.visible = ent.isIntersecting;
          }
        },
        { rootMargin: "80px" }
      );
      for (const item of parsed) {
        item.visible = false;
        coolbombObserver.observe(item.el);
      }
    }

    coolbombAnimTimer = setInterval(() => {
      if (typeof document !== "undefined" && document.hidden) return;
      for (const item of parsed) {
        if (!item.visible) continue;
        item.idx = (item.idx + 1) % item.frames.length;
        item.img.src = item.frames[item.idx];
      }
    }, 65);
  }

  function inferAssetPreviewType(category) {
    const c = String(category || "").toLowerCase();
    if (c.includes("coolbomb")) return "coolbomb";
    if (c.includes("combo")) return "combo";
    if (c.includes("judgement") || c.includes("judgment")) return "judgement";
    if (c.includes("mode theme")) return "mode_theme";
    if (c.includes("outgame") || c.includes("bga")) return "video";
    if (c.includes("sfx") || c.includes("audio")) return "audio";
    if (c.includes("ui theme")) return "ui_theme";
    if (c.includes("skin") || c.includes("theme")) return "skin";
    if (c.includes("note")) return "note";
    if (c.includes("font")) return "font";
    if (c.includes("emoticon")) return "emoticon";
    if (c.includes("gear")) return "gear";
    return "asset";
  }

  function renderAssetPreviewStage(opts) {
    const ptype = opts.previewType || inferAssetPreviewType(opts.category);
    const layers = (opts.layers || []).filter(Boolean);
    const title = opts.title || "";
    const accent = opts.accentColor || "#4EA8DE";
    const isInsp = Boolean(opts.isInspector);

    if (layers.length === 0) {
      return `<div class="asset-stage-empty"><span>${escapeHtml(opts.category || "Asset")}</span><span style="color:${escapeHtml(accent)};">${opts.fileCount ? opts.fileCount + " files" : "No preview"}</span></div>`;
    }

    if (ptype === "gear_anim") {
      const anims = layers.filter((k) => /\.(webp|gif)$/i.test(k));
      const webps = anims.filter((k) => /\.webp$/i.test(k));
      const clips = webps.length ? webps : anims;
      const primary = clips[0] || layers[0];
      if (isInsp && clips.length > 1) {
        const btns = clips
          .map((k, i) => {
            const raw = k.split("/").pop().replace(/^anim_/i, "").replace(/\.(webp|gif)$/i, "");
            return `<button type="button" class="btn btn-xs ${i === 0 ? "btn-accent" : ""}" data-anim-clip="${escapeHtml(buildAssetUrl(k))}">${escapeHtml(raw)}</button>`;
          })
          .join("");
        return `<div class="asset-stage-single asset-stage-anim-wrap">
          <img id="inspAnimImg" src="${escapeHtml(buildAssetUrl(primary))}" alt="${escapeHtml(title)}" />
          <div class="anim-clip-bar">${btns}</div>
        </div>`;
      }
      return `<div class="asset-stage-single">
        <img src="${escapeHtml(buildAssetUrl(primary))}" alt="${escapeHtml(title)}" loading="lazy" />
      </div>`;
    }

    if (ptype === "mode_theme") {
      const mp4s = layers.filter((k) => /\.mp4$/i.test(k));
      const webp = layers.find((k) => /\.(webp|gif)$/i.test(k)) || layers[0];
      if (isInsp && mp4s.length) {
        const btns = mp4s
          .map((k, i) => {
            const nm = k.split("/").pop().replace(/\.mp4$/i, "");
            return `<button type="button" class="btn btn-xs ${i === 0 ? "btn-accent" : ""}" data-video-clip="${escapeHtml(buildAssetUrl(k))}">${escapeHtml(nm)}</button>`;
          })
          .join("");
        return `<div class="asset-stage-single asset-stage-anim-wrap">
          <video id="inspModeVideo" src="${escapeHtml(buildAssetUrl(mp4s[0]))}" autoplay loop muted playsinline controls style="width:100%;height:100%;object-fit:contain;"></video>
          ${mp4s.length > 1 ? `<div class="anim-clip-bar">${btns}</div>` : ""}
        </div>`;
      }
      return `<div class="asset-stage-single">
        <img src="${escapeHtml(buildAssetUrl(webp))}" alt="${escapeHtml(title)}" loading="lazy" />
      </div>`;
    }

    if (ptype === "video") {
      const v = layers.find((k) => /\.(mp4|webm)$/i.test(k)) || layers[0];
      if (isInsp) {
        return `<div class="asset-stage-single" style="padding:0;">
          <video id="inspOutgameVideo" src="${escapeHtml(buildAssetUrl(v))}" autoplay loop controls playsinline style="width:100%;height:100%;object-fit:contain;background:#000;"></video>
        </div>`;
      }
      return `<div class="asset-stage-empty"><span>OUTGAME BGA</span><span style="color:${escapeHtml(accent)};font-family:var(--font-mono);">MP4</span></div>`;
    }

    if (ptype === "audio") {
      const a = layers[0];
      if (isInsp) {
        return `<div class="asset-stage-empty" style="gap:8px;padding:12px;">
          <span style="color:${escapeHtml(accent)};font-family:var(--font-mono);">${escapeHtml(a.split("/").pop())}</span>
          <audio controls autoplay src="${escapeHtml(buildAssetUrl(a))}" style="width:100%;height:34px;"></audio>
        </div>`;
      }
      return `<div class="asset-stage-empty"><span>SFX / BGM</span><span style="color:${escapeHtml(accent)};font-family:var(--font-mono);">OGG</span></div>`;
    }

    if (ptype === "ui_theme_interactive") {
      const thumb = layers.find((k) => /\.(webp|png|jpg|gif)$/i.test(k)) || layers[0];
      if (!isInsp) {
        return thumb
          ? `<div class="asset-stage-single" style="padding:0;">
              <img src="${escapeHtml(buildAssetUrl(thumb))}" alt="${escapeHtml(title)}" loading="lazy" style="width:100%;height:100%;object-fit:cover;" />
            </div>`
          : `<div class="asset-stage-empty"><span>UI THEME</span><span style="color:${escapeHtml(accent)};font-family:var(--font-mono);">INTERACTIVE</span></div>`;
      }
      return renderInteractiveThemeStage(opts.prefix || "", layers, opts.files || [], title, accent);
    }

    if (ptype === "ui_theme") {
      return `<div class="asset-stage-empty">
        <span style="display:inline-block;width:36px;height:14px;border-radius:4px;background:${escapeHtml(accent)};border:1px solid var(--border);"></span>
        <span style="color:${escapeHtml(accent)};font-family:var(--font-mono);">UI THEME</span>
      </div>`;
    }

    if (ptype === "skin") {
      const bgUrl = buildAssetUrl(layers[0]);
      const logoUrl = layers.length > 1 ? buildAssetUrl(layers[1]) : "";
      return `<div class="asset-stage-skin">
        <img class="skin-bg" src="${escapeHtml(bgUrl)}" alt="${escapeHtml(title)}" loading="lazy" />
        ${logoUrl ? `<img class="skin-logo" src="${escapeHtml(logoUrl)}" alt="${escapeHtml(title)} logo" loading="lazy" />` : ""}
      </div>`;
    }

    if (ptype === "coolbomb") {
      const urls = layers.map((k) => buildAssetUrl(k));
      return `<div class="asset-stage-single asset-stage-coolbomb" data-anim-frames="${escapeHtml(JSON.stringify(urls))}">
        <img src="${escapeHtml(urls[0])}" alt="${escapeHtml(title)}" loading="lazy" />
      </div>`;
    }

    if (ptype === "note" || ptype === "combo") {
      const show = layers.slice(0, 4);
      return `<div class="asset-stage-notes">
        ${show.map((k) => `<div class="note-lane-slot"><img src="${escapeHtml(buildAssetUrl(k))}" alt="${escapeHtml(title)}" loading="lazy" /></div>`).join("")}
      </div>`;
    }

    if (isInsp && layers.length > 1) {
      const show = layers.slice(0, 4);
      return `<div class="asset-stage-tiles">
        ${show.map((k) => `<div class="asset-tile"><img src="${escapeHtml(buildAssetUrl(k))}" alt="${escapeHtml(title)}" loading="lazy" /></div>`).join("")}
      </div>`;
    }

    return `<div class="asset-stage-single">
      <img src="${escapeHtml(buildAssetUrl(layers[0]))}" alt="${escapeHtml(title)}" loading="lazy" />
    </div>`;
  }

  let themeSimState = {
    prefix: "",
    modes: [],
    modeIndex: 0,
    loopVariant: 1,
    activeSlot: "A",
    slotModes: { A: "", B: "", C: "" },
    switchToken: 0,
    voiceToken: 0,
    transitioning: false,
    transitionTimer: null,
    voiceTimer: null,
    muted: false,
    sfxAudio: null,
    vocalAudio: null,
    modeLoopAudio: null,
    bgmAudio: null,
    bgmCtx: null,
    bgmGain: null,
    bgmSource: null,
    bgmLoadToken: 0,
    filesSet: new Set(),
    filesList: [],
    dialogs: null,
    dialogsPrefix: "",
    bgmStartedForPrefix: "",
    preloadedPrefix: "",
    preloadedImages: [],
    preloadDone: 0,
    preloadTotal: 0,
  };

  function themeSimVariantsForMode(mode) {
    const p = themeSimState.prefix;
    const out = [];
    for (let v = 1; v <= 3; v++) {
      const k = (p + `modes/${mode}/loop_${v}.mp4`).toLowerCase();
      if (themeSimState.filesSet.has(k)) out.push(v);
    }
    return out;
  }

  function themeSimLoopKeyFor(mode, variant) {
    const variants = themeSimVariantsForMode(mode);
    if (variants.length) {
      const pick = variants.includes(variant) ? variant : variants[0];
      return themeSimFindFile([`modes/${mode}/loop_${pick}.mp4`, `modes/${mode}/loop.mp4`]);
    }
    return themeSimFindFile([`modes/${mode}/loop.mp4`]);
  }

  function themeSimStartVoiceLoop(mode, variant) {
    if (themeSimState.voiceTimer) {
      clearTimeout(themeSimState.voiceTimer);
      themeSimState.voiceTimer = null;
    }
    themeSimState.voiceToken++;
    if (themeSimState.vocalAudio) {
      try {
        themeSimState.vocalAudio.onended = null;
        themeSimState.vocalAudio.pause();
      } catch (_) {}
      themeSimState.vocalAudio = null;
    }
    if (themeSimState.muted) return;
    const rankAlias = mode === "ranking" ? "rank" : mode;
    const prefix1 = (themeSimState.prefix + `audio/voice_${mode}_loop_${variant}_`).toLowerCase();
    const prefix2 = (themeSimState.prefix + `audio/voice_${rankAlias}_loop_${variant}_`).toLowerCase();
    const prefixAny1 = (themeSimState.prefix + `audio/voice_${mode}_loop_`).toLowerCase();
    const prefixAny2 = (themeSimState.prefix + `audio/voice_${rankAlias}_loop_`).toLowerCase();
    let pool = themeSimState.filesList.filter((k) => {
      const low = k.toLowerCase();
      return low.startsWith(prefix1) || low.startsWith(prefix2);
    });
    if (!pool.length) {
      pool = themeSimState.filesList.filter((k) => {
        const low = k.toLowerCase();
        return low.startsWith(prefixAny1) || low.startsWith(prefixAny2);
      });
    }
    if (!pool.length) return;

    // Sort sequentially by trailing clip index (_1, _2, _3, _4, _5, _6) so dialogue plays in exact order
    const clipNum = (k) => {
      const m = k.match(/_(\d+)\.ogg$/i);
      return m ? parseInt(m[1], 10) : 0;
    };
    pool.sort((a, b) => clipNum(a) - clipNum(b));

    const voiceRunToken = ++themeSimState.voiceToken;
    const donationKey = themeSimFindFile(["audio/se_donation_02.ogg"]);
    // Insert se_donation_02.ogg once at the midpoint between dialogue lines (matches LIVE S7 stream donation alert)
    const seq = [];
    const mid = Math.max(1, Math.floor(pool.length / 2));
    pool.forEach((k, idx) => {
      if (donationKey && idx === mid) seq.push({ key: donationKey, vol: 0.55, gap: 280 });
      seq.push({ key: k, vol: 0.8, gap: 360 });
    });

    let lineIdx = 0;

    const scheduleWhenVideoPlaying = (fn, delayMs) => {
      const check = () => {
        if (themeSimState.muted || themeSimState.voiceToken !== voiceRunToken) return;
        const vid = themeSimSlotEl(themeSimState.activeSlot);
        if (vid && (vid.paused || vid.readyState < 3)) {
          const onReady = () => {
            if (themeSimState.muted || themeSimState.voiceToken !== voiceRunToken) return;
            themeSimState.voiceTimer = setTimeout(fn, delayMs);
          };
          vid.addEventListener("playing", onReady, { once: true });
          return;
        }
        themeSimState.voiceTimer = setTimeout(fn, delayMs);
      };
      check();
    };

    const playNextLine = () => {
      if (themeSimState.muted || themeSimState.voiceToken !== voiceRunToken) return;
      if (lineIdx >= seq.length) {
        lineIdx = 0;
        const activeVid = themeSimSlotEl(themeSimState.activeSlot);
        const remMs =
          activeVid && Number.isFinite(activeVid.duration) && activeVid.duration > activeVid.currentTime
            ? Math.min(3500, Math.max(500, (activeVid.duration - activeVid.currentTime) * 1000 + 250))
            : 1200;
        scheduleWhenVideoPlaying(playNextLine, remMs);
        return;
      }
      const item = seq[lineIdx++];
      try {
        const a = new Audio(buildAssetUrl(item.key));
        a.volume = item.vol;
        themeSimState.vocalAudio = a;
        const nextStep = () => {
          if (themeSimState.muted || themeSimState.voiceToken !== voiceRunToken) return;
          scheduleWhenVideoPlaying(playNextLine, item.gap);
        };
        a.onended = nextStep;
        a.onerror = nextStep;
        a.play().catch(() => {});
      } catch (_) {}
    };

    scheduleWhenVideoPlaying(playNextLine, 250);
  }

  function themeSimPlayVocal(candidates) {
    if (themeSimState.muted) return;
    const key = themeSimFindFile(candidates);
    if (!key) return;
    if (themeSimState.vocalAudio) {
      try { themeSimState.vocalAudio.pause(); } catch (_) {}
    }
    try {
      const a = new Audio(buildAssetUrl(key));
      a.volume = 0.76;
      themeSimState.vocalAudio = a;
      a.play().catch(() => {});
    } catch (_) {}
  }

  function preloadThemeAssets() {
    const pNorm = themeSimState.prefix;
    if (!pNorm || themeSimState.preloadedPrefix === pNorm) return;
    themeSimState.preloadedPrefix = pNorm;
    themeSimState.preloadedImages = [];

    const imgKeys = [];
    const mediaKeys = [];
    const seen = new Set();
    const addKey = (k, isImg) => {
      if (!k || seen.has(k)) return;
      seen.add(k);
      if (isImg) imgKeys.push(k);
      else mediaKeys.push(k);
    };

    for (const m of themeSimState.modes) {
      addKey(themeSimFindFile([`modes/${m}/bg.png`]), true);
      addKey(themeSimFindFile([`modes/${m}/logo.png`]), true);
      const rankAlias = m === "ranking" ? "rank" : m;
      addKey(themeSimFindFile([`audio/se_${m}.ogg`]), false);
      addKey(themeSimFindFile([`audio/se_${m}_out.ogg`]), false);
      addKey(themeSimFindFile([`audio/mode_${m}_loop.ogg`, `audio/mode_${rankAlias}_loop.ogg`]), false);
    }
    addKey(themeSimFindFile(["audio/se_mode_change.ogg", "audio/se_transition_01.ogg", "Assets/SFX/se_mode_change.ogg"]), false);
    addKey(themeSimFindFile(["audio/bgm_main.ogg", "Assets/SFX/bgm_main.ogg"]), false);

    themeSimState.preloadDone = 0;
    themeSimState.preloadTotal = imgKeys.length + mediaKeys.length;
    const updateBadge = () => {
      const b = $("themeSimPreloadBadge");
      if (!b) return;
      if (themeSimState.preloadDone >= themeSimState.preloadTotal) {
        b.textContent = `Cached ${themeSimState.preloadTotal}/${themeSimState.preloadTotal}`;
      } else {
        b.textContent = `Caching ${themeSimState.preloadDone}/${themeSimState.preloadTotal}…`;
      }
    };
    updateBadge();

    // Decode & pin all PNGs in memory immediately
    for (const k of imgKeys) {
      if (typeof Image === "undefined") {
        themeSimState.preloadDone++;
        continue;
      }
      const im = new Image();
      im.onload = im.onerror = () => {
        if (themeSimState.preloadedPrefix !== pNorm) return;
        themeSimState.preloadDone++;
        updateBadge();
      };
      im.src = buildAssetUrl(k);
      themeSimState.preloadedImages.push(im);
    }

    // Warm audio elements (videos are already pre-decoded in #themeSimVideoPool with preload="auto")
    for (const k of mediaKeys) {
      if (typeof Audio === "undefined") {
        themeSimState.preloadDone++;
        continue;
      }
      try {
        const a = new Audio();
        a.preload = "auto";
        a.oncanplaythrough = a.onerror = () => {
          if (themeSimState.preloadedPrefix !== pNorm) return;
          a.oncanplaythrough = a.onerror = null;
          themeSimState.preloadDone++;
          updateBadge();
        };
        a.src = buildAssetUrl(k);
        themeSimState.preloadedImages.push(a);
      } catch (_) {
        themeSimState.preloadDone++;
      }
    }
    updateBadge();
  }

  function stopThemeSimBgm() {
    themeSimState.bgmLoadToken++;
    if (themeSimState.bgmSource) {
      try { themeSimState.bgmSource.stop(); } catch (_) {}
      try { themeSimState.bgmSource.disconnect(); } catch (_) {}
      themeSimState.bgmSource = null;
    }
    if (themeSimState.bgmAudio) {
      try { themeSimState.bgmAudio.pause(); } catch (_) {}
      themeSimState.bgmAudio = null;
    }
    themeSimState.bgmStartedForPrefix = "";
  }

  function stopThemeSimAudio() {
    if (themeSimState.transitionTimer) {
      clearTimeout(themeSimState.transitionTimer);
      themeSimState.transitionTimer = null;
    }
    if (themeSimState.voiceTimer) {
      clearTimeout(themeSimState.voiceTimer);
      themeSimState.voiceTimer = null;
    }
    themeSimState.voiceToken++;
    stopThemeSimBgm();
    for (const k of ["sfxAudio", "vocalAudio", "modeLoopAudio"]) {
      if (themeSimState[k]) {
        try { themeSimState[k].pause(); } catch (_) {}
        themeSimState[k] = null;
      }
    }
    themeSimState.transitioning = false;
  }

  function themeSimFindFile(candidates) {
    const p = themeSimState.prefix;
    for (const c of candidates) {
      const full = c.startsWith("Assets/") ? c : p + c;
      if (c.startsWith("Assets/SFX/")) return full;
      if (themeSimState.filesSet.size === 0 || themeSimState.filesSet.has(full.toLowerCase())) {
        return full;
      }
    }
    return null;
  }

  function themeSimPlaySfx(candidates) {
    if (themeSimState.muted) return;
    const key = themeSimFindFile(candidates);
    if (!key) return;
    if (themeSimState.sfxAudio) {
      try { themeSimState.sfxAudio.pause(); } catch (_) {}
    }
    try {
      const a = new Audio(buildAssetUrl(key));
      a.volume = 0.72;
      themeSimState.sfxAudio = a;
      a.play().catch(() => {});
    } catch (_) {}
  }

  function themeSimStartModeLoopAudio(mode) {
    if (themeSimState.modeLoopAudio) {
      try { themeSimState.modeLoopAudio.pause(); } catch (_) {}
      themeSimState.modeLoopAudio = null;
    }
    if (themeSimState.muted) return;
    const rankAlias = mode === "ranking" ? "rank" : mode;
    const key = themeSimFindFile([`audio/mode_${mode}_loop.ogg`, `audio/mode_${rankAlias}_loop.ogg`]);
    if (!key) return;
    try {
      const a = new Audio(buildAssetUrl(key));
      a.loop = true;
      a.volume = 0.45;
      themeSimState.modeLoopAudio = a;
      a.play().catch(() => {});
    } catch (_) {}
  }

  function themeSimStartBgm(mode) {
    if (themeSimState.muted) return;
    const key = themeSimFindFile(["audio/bgm_main.ogg", `audio/bgm_${mode}.ogg`, "Assets/SFX/bgm_main.ogg"]);
    if (!key) return;
    if (
      themeSimState.bgmStartedForPrefix === key &&
      (themeSimState.bgmSource || (themeSimState.bgmAudio && !themeSimState.bgmAudio.paused))
    ) {
      return;
    }
    stopThemeSimBgm();
    themeSimState.bgmStartedForPrefix = key;
    const url = buildAssetUrl(key);

    // Use Web Audio API AudioBufferSourceNode for 100% sample-accurate gapless looping in WebView2
    const AudioCtx = typeof window !== "undefined" && (window.AudioContext || window.webkitAudioContext);
    if (AudioCtx && typeof XMLHttpRequest === "function") {
      const loadToken = ++themeSimState.bgmLoadToken;
      try {
        if (!themeSimState.bgmCtx) {
          themeSimState.bgmCtx = new AudioCtx();
          themeSimState.bgmGain = themeSimState.bgmCtx.createGain();
          themeSimState.bgmGain.gain.value = 0.35;
          themeSimState.bgmGain.connect(themeSimState.bgmCtx.destination);
        }
        const ctx = themeSimState.bgmCtx;
        if (ctx.state === "suspended") ctx.resume().catch(() => {});
        const xhr = new XMLHttpRequest();
        xhr.open("GET", url, true);
        xhr.responseType = "arraybuffer";
        xhr.onload = () => {
          if (themeSimState.bgmLoadToken !== loadToken || themeSimState.muted) return;
          if (xhr.status >= 200 && xhr.status < 300 && xhr.response) {
            ctx.decodeAudioData(xhr.response.slice(0)).then((buf) => {
              if (themeSimState.bgmLoadToken !== loadToken || themeSimState.muted) return;
              const src = ctx.createBufferSource();
              src.buffer = buf;
              src.loop = true;
              src.connect(themeSimState.bgmGain);
              themeSimState.bgmGain.gain.setValueAtTime(0.35, ctx.currentTime);
              src.start(0);
              themeSimState.bgmSource = src;
            }).catch(() => {});
          }
        };
        xhr.send();
        return;
      } catch (_) {}
    }

    // Fallback for environments without Web Audio API
    try {
      const a = new Audio(url);
      a.loop = true;
      a.volume = 0.35;
      themeSimState.bgmAudio = a;
      a.play().catch(() => {});
    } catch (_) {}
  }

  function themeSimFadeBgm(targetVol, durationMs) {
    if (themeSimState.bgmGain && themeSimState.bgmCtx) {
      try {
        const ctx = themeSimState.bgmCtx;
        const g = themeSimState.bgmGain.gain;
        g.cancelScheduledValues(ctx.currentTime);
        g.setValueAtTime(g.value, ctx.currentTime);
        g.linearRampToValueAtTime(targetVol, ctx.currentTime + durationMs / 1000);
        return;
      } catch (_) {}
    }
    themeSimFadeAudio(themeSimState.bgmAudio, targetVol, durationMs);
  }

  function themeSimFadeAudio(audioEl, targetVol, durationMs) {
    if (!audioEl) return;
    if (audioEl._fadeTimer) {
      clearTimeout(audioEl._fadeTimer);
      audioEl._fadeTimer = null;
    }
    const startVol = Number(audioEl.volume ?? targetVol);
    const steps = Math.max(1, Math.round(durationMs / 30));
    let step = 0;
    const tick = () => {
      step++;
      const u = Math.min(1, step / steps);
      try {
        audioEl.volume = Math.max(0, Math.min(1, startVol + (targetVol - startVol) * u));
      } catch (_) {}
      if (u < 1) {
        audioEl._fadeTimer = setTimeout(tick, 30);
      } else {
        audioEl._fadeTimer = null;
      }
    };
    audioEl._fadeTimer = setTimeout(tick, 30);
  }

  function themeSimPlayOut() {
    const modes = themeSimState.modes;
    if (!modes.length) return;
    const curMode = modes[themeSimState.modeIndex];
    const outVid = $("themeSimOutVideo");
    const track = $("themeSimSlideTrack");
    if (!outVid) return;
    if (themeSimState.transitionTimer) {
      clearTimeout(themeSimState.transitionTimer);
      themeSimState.transitionTimer = null;
    }
    if (track) track.style.display = "none";

    const outKey = themeSimFindFile([`modes/${curMode}/out.mp4`]);
    themeSimPlaySfx([`audio/se_${curMode}_out.ogg`, `audio/se_${curMode}.ogg`, `Assets/SFX/se_mode_${curMode}.ogg`]);

    if (outKey) {
      themeSimState.transitioning = true;
      themeSimFadeBgm(0.0, 350);
      themeSimFadeAudio(themeSimState.modeLoopAudio, 0.0, 350);
      outVid.loop = false;
      outVid.muted = true;
      outVid.src = buildAssetUrl(outKey);
      outVid.classList.add("active");
      const finishOut = () => {
        themeSimState.transitioning = false;
        outVid.onended = null;
        outVid.classList.remove("active");
        try {
          outVid.pause();
          outVid.removeAttribute("src");
          outVid.load();
        } catch (_) {}
        if (!themeSimState.muted) {
          themeSimFadeBgm(0.35, 450);
          themeSimFadeAudio(themeSimState.modeLoopAudio, 0.45, 450);
        }
      };
      outVid.onended = finishOut;
      outVid.play().catch(finishOut);
      themeSimState.transitionTimer = setTimeout(() => {
        if (themeSimState.transitioning) finishOut();
      }, 3200);
    }
  }

  function themeSimLoadDialogs() {
    const pNorm = themeSimState.prefix;
    if (themeSimState.dialogsPrefix === pNorm) return;
    themeSimState.dialogsPrefix = pNorm;
    themeSimState.dialogs = null;
    const key = themeSimFindFile(["dialogs.json"]);
    if (!key || typeof XMLHttpRequest !== "function") return;
    try {
      const xhr = new XMLHttpRequest();
      xhr.open("GET", buildAssetUrl(key), true);
      xhr.onload = () => {
        if (themeSimState.dialogsPrefix !== pNorm) return;
        if (xhr.status >= 200 && xhr.status < 300) {
          try {
            themeSimState.dialogs = JSON.parse(xhr.responseText);
            themeSimBindDialogSync();
          } catch (_) {}
        }
      };
      xhr.send();
    } catch (_) {}
  }

  function themeSimBindDialogSync() {
    const box = $("themeSimDialog");
    if (!box) return;
    const mode = themeSimState.modes[themeSimState.modeIndex];
    const cues = themeSimState.dialogs && mode ? themeSimState.dialogs[mode] : null;
    if (!cues || !cues.length) {
      box.style.display = "none";
      box.textContent = "";
      return;
    }
    const vid = themeSimSlotEl(themeSimState.activeSlot);
    if (!vid) return;
    const updateCaption = () => {
      if (!box.isConnected) return;
      const t = Number(vid.currentTime || 0);
      let active = null;
      for (let i = 0; i < cues.length; i++) {
        if (cues[i].time <= t) active = cues[i];
        else break;
      }
      if (active && active.text && t - active.time <= 6.5) {
        box.textContent = active.text;
        box.style.display = "block";
      } else {
        box.style.display = "none";
      }
    };
    vid.ontimeupdate = updateCaption;
    updateCaption();
  }

  function themeSimSlotEl(slot) {
    return $("themeSimVideo" + slot);
  }

  function themeSimSyncNeighborSlots() {
    const modes = themeSimState.modes;
    if (modes.length < 2) return;
    const curIdx = themeSimState.modeIndex;
    const prevMode = modes[(curIdx - 1 + modes.length) % modes.length];
    const nextMode = modes[(curIdx + 1) % modes.length];
    const freeSlots = ["A", "B", "C"].filter((s) => s !== themeSimState.activeSlot);
    const assignSlot = (slot, mode) => {
      const el = themeSimSlotEl(slot);
      if (!el) return;
      const key = themeSimLoopKeyFor(mode, themeSimState.loopVariant);
      if (!key) return;
      const url = buildAssetUrl(key);
      if (themeSimState.slotModes[slot] === mode && el.getAttribute("src") === url) return;
      themeSimState.slotModes[slot] = mode;
      el.loop = true;
      el.muted = true;
      el.preload = "auto";
      el.src = url;
      el.load();
    };
    assignSlot(freeSlots[0], nextMode);
    if (freeSlots[1] && prevMode !== nextMode) {
      assignSlot(freeSlots[1], prevMode);
    }
  }

  function themeSimSwitchVariant(variant) {
    themeSimState.loopVariant = variant;
    const modes = themeSimState.modes;
    if (!modes.length) return;
    const curMode = modes[themeSimState.modeIndex];
    const vid = themeSimSlotEl(themeSimState.activeSlot);
    const key = themeSimLoopKeyFor(curMode, variant);
    if (vid && key) {
      vid.src = buildAssetUrl(key);
      vid.loop = true;
      vid.muted = true;
      vid.play().catch(() => {});
    }
    themeSimState.slotModes = { A: "", B: "", C: "" };
    themeSimState.slotModes[themeSimState.activeSlot] = curMode;
    themeSimSyncNeighborSlots();
    document.querySelectorAll("[data-theme-variant]").forEach((b) => {
      b.classList.toggle("active", Number(b.dataset.themeVariant) === variant);
    });
    themeSimStartVoiceLoop(curMode, variant);
  }

  function themeSimSwitchMode(targetIndex, dir) {
    const modes = themeSimState.modes;
    if (!modes.length) return;
    const nextIdx = ((targetIndex % modes.length) + modes.length) % modes.length;
    if (nextIdx === themeSimState.modeIndex && !themeSimState.transitioning) return;
    const curMode = modes[themeSimState.modeIndex];
    const nextMode = modes[nextIdx];
    const pool = $("themeSimVideoPool");
    const track = $("themeSimSlideTrack");
    const slideA = $("themeSimSlideA");
    const slideB = $("themeSimSlideB");
    if (!pool) return;

    if (themeSimState.transitionTimer) {
      clearTimeout(themeSimState.transitionTimer);
      themeSimState.transitionTimer = null;
    }
    const outVid = $("themeSimOutVideo");
    if (outVid) {
      outVid.classList.remove("active");
      try {
        outVid.pause();
        outVid.removeAttribute("src");
        outVid.load();
      } catch (_) {}
    }

    themeSimState.modeIndex = nextIdx;
    document.querySelectorAll("[data-theme-mode-idx]").forEach((btn) => {
      btn.classList.toggle("active", Number(btn.dataset.themeModeIdx) === nextIdx);
    });

    const isLiveS7 = themeSimState.prefix.toLowerCase().includes("/live/");
    themeSimPlaySfx(
      isLiveS7
        ? ["audio/se_transition_01.ogg", "Assets/SFX/se_mode_change.ogg"]
        : ["audio/se_mode_change.ogg", "Assets/SFX/se_mode_change.ogg"]
    );

    const curBg = themeSimFindFile([`modes/${curMode}/bg.png`, `modes/${curMode}/preview.webp`]);
    const curLogo = themeSimFindFile([`modes/${curMode}/logo.png`]);
    const nextBg = themeSimFindFile([`modes/${nextMode}/bg.png`, `modes/${nextMode}/preview.webp`]);
    const nextLogo = themeSimFindFile([`modes/${nextMode}/logo.png`]);
    const curSlot = themeSimState.activeSlot;
    // Reuse whichever standby slot already pre-decoded nextMode!
    let nextSlot = ["A", "B", "C"].find((s) => s !== curSlot && themeSimState.slotModes[s] === nextMode);
    if (!nextSlot) {
      nextSlot = ["A", "B", "C"].find((s) => s !== curSlot);
    }
    const curVideo = themeSimSlotEl(curSlot);
    const nextVideo = themeSimSlotEl(nextSlot);
    const wantedKey = themeSimLoopKeyFor(nextMode, themeSimState.loopVariant);

    const bgA = $("themeSimBgA");
    const bgB = $("themeSimBgB");
    const fillLogo = (el, logoKey) => {
      if (!el) return;
      el.innerHTML = logoKey
        ? `<img class="theme-slide-logo" src="${escapeHtml(buildAssetUrl(logoKey))}" alt="" />`
        : "";
    };

    const hideSlideOverlay = () => {
      if (track) track.style.display = "none";
      if (bgA) bgA.removeAttribute("src");
      if (bgB) bgB.removeAttribute("src");
      if (slideA) slideA.innerHTML = "";
      if (slideB) slideB.innerHTML = "";
    };

    const token = ++themeSimState.switchToken;

    // Only load if nextSlot didn't already pre-decode nextMode!
    if (nextVideo && wantedKey) {
      const wantedUrl = buildAssetUrl(wantedKey);
      if (nextVideo.getAttribute("src") !== wantedUrl) {
        themeSimState.slotModes[nextSlot] = nextMode;
        nextVideo.loop = true;
        nextVideo.muted = true;
        nextVideo.preload = "auto";
        nextVideo.src = wantedUrl;
        nextVideo.load();
      } else {
        try { nextVideo.currentTime = 0; } catch (_) {}
      }
    }

    const activateNextVideo = () => {
      if (themeSimState.switchToken !== token) return;
      themeSimState.transitioning = false;
      themeSimState.activeSlot = nextSlot;

      const finishReveal = () => {
        if (themeSimState.switchToken !== token) return;
        hideSlideOverlay();
        if (curVideo && curVideo !== nextVideo) {
          curVideo.classList.remove("active");
          try { curVideo.pause(); } catch (_) {}
        }
        themeSimSyncNeighborSlots();
        themeSimStartVoiceLoop(nextMode, themeSimState.loopVariant);
        themeSimBindDialogSync();
      };

      if (nextVideo && wantedKey) {
        nextVideo.classList.add("active");
        if (nextVideo.readyState >= 2) {
          nextVideo.play().catch(() => {});
          finishReveal();
        } else {
          let revealed = false;
          const rev = () => {
            if (revealed || themeSimState.switchToken !== token) return;
            revealed = true;
            finishReveal();
          };
          if (typeof nextVideo.requestVideoFrameCallback === "function") {
            nextVideo.requestVideoFrameCallback(() => rev());
          } else {
            nextVideo.addEventListener("timeupdate", rev, { once: true });
            nextVideo.addEventListener("playing", rev, { once: true });
          }
          nextVideo.addEventListener("error", rev, { once: true });
          nextVideo.play().catch(() => {});
        }
      } else {
        finishReveal();
      }
      themeSimStartModeLoopAudio(nextMode);
      themeSimStartBgm(nextMode);
    };

    if (track && slideA && slideB && (curBg || nextBg || curLogo || nextLogo)) {
      themeSimState.transitioning = true;
      if (bgA && bgB) {
        bgA.style.transition = "none";
        bgB.style.transition = "none";
        if (curBg) {
          bgA.style.display = "block";
          bgA.src = buildAssetUrl(curBg);
          bgA.style.opacity = "1";
        } else {
          bgA.style.display = "none";
        }
        if (nextBg) {
          bgB.style.display = "block";
          bgB.src = buildAssetUrl(nextBg);
          bgB.style.opacity = "0";
        } else {
          bgB.style.display = "none";
        }
      }
      fillLogo(slideA, curLogo);
      fillLogo(slideB, nextLogo);
      track.style.display = "block";
      slideA.style.transition = "none";
      slideB.style.transition = "none";
      slideA.style.transform = "translateX(0%)";
      slideB.style.transform = dir >= 0 ? "translateX(100%)" : "translateX(-100%)";
      void track.offsetWidth;
      const curve = "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)";
      if (bgA && bgB && nextBg) {
        bgA.style.transition = "opacity 280ms ease";
        bgB.style.transition = "opacity 280ms ease";
        bgA.style.opacity = "0";
        bgB.style.opacity = "1";
      }
      slideA.style.transition = curve;
      slideB.style.transition = curve;
      slideA.style.transform = dir >= 0 ? "translateX(-100%)" : "translateX(100%)";
      slideB.style.transform = "translateX(0%)";
      themeSimState.transitionTimer = setTimeout(activateNextVideo, 285);
    } else {
      activateNextVideo();
    }
  }

  function renderInteractiveThemeStage(prefix, layers, files, title, accent) {
    const modeOrder = ["freestyle", "online", "mission", "air", "collection", "ranking"];
    const pNorm = prefix.endsWith("/") ? prefix : prefix + "/";
    const fset = new Set();
    const flist = [];
    for (const f of files || []) {
      if (f && f.key) {
        const k = String(f.key);
        fset.add(k.toLowerCase());
        flist.push(k);
      }
    }
    for (const l of layers || []) {
      if (l) {
        const k = String(l);
        if (!fset.has(k.toLowerCase())) {
          fset.add(k.toLowerCase());
          flist.push(k);
        }
      }
    }
    const availModes = modeOrder.filter(
      (m) =>
        fset.size === 0 ||
        fset.has((pNorm + `modes/${m}/loop.mp4`).toLowerCase()) ||
        fset.has((pNorm + `modes/${m}/loop_1.mp4`).toLowerCase()) ||
        fset.has((pNorm + `modes/${m}/bg.png`).toLowerCase())
    );
    const modes = availModes.length ? availModes : ["freestyle"];

    if (themeSimState.prefix !== pNorm) {
      stopThemeSimAudio();
      themeSimState.prefix = pNorm;
      themeSimState.modeIndex = 0;
      themeSimState.loopVariant = 1;
    }
    themeSimState.modes = modes;
    themeSimState.filesSet = fset;
    themeSimState.filesList = flist;
    if (themeSimState.modeIndex >= modes.length) themeSimState.modeIndex = 0;

    const curMode = modes[themeSimState.modeIndex];
    themeSimState.activeSlot = "A";
    themeSimState.slotModes = { A: curMode, B: "", C: "" };
    const curLoopKey = themeSimLoopKeyFor(curMode, themeSimState.loopVariant);
    const curBgKey = themeSimFindFile([`modes/${curMode}/bg.png`, `modes/${curMode}/preview.webp`]);
    const videosHtml = `
      <video id="themeSimVideoA" class="theme-sim-video active" ${curLoopKey ? `src="${escapeHtml(buildAssetUrl(curLoopKey))}"` : ""} ${curBgKey ? `poster="${escapeHtml(buildAssetUrl(curBgKey))}"` : ""} preload="auto" autoplay loop muted playsinline></video>
      <video id="themeSimVideoB" class="theme-sim-video" preload="auto" loop muted playsinline></video>
      <video id="themeSimVideoC" class="theme-sim-video" preload="auto" loop muted playsinline></video>
    `;

    const variants = themeSimVariantsForMode(curMode);
    const keyBtns = ["4b", "5b", "6b", "8b"].filter((b) =>
      fset.has((pNorm + `audio/se_${b}.ogg`).toLowerCase())
    );
    const extraBtns = [];
    if (variants.length > 1) {
      variants.forEach((v) => {
        extraBtns.push(
          `<button type="button" class="theme-mode-pill${v === themeSimState.loopVariant ? " active" : ""}" data-theme-variant="${v}">Loop ${v}</button>`
        );
      });
    }
    keyBtns.forEach((b) => {
      extraBtns.push(
        `<button type="button" class="theme-mode-pill" data-theme-keysfx="${b}" title="Play ${b.toUpperCase()} SFX">${b.toUpperCase()}</button>`
      );
    });
    const extraBarHtml = extraBtns.length
      ? `<div class="theme-sim-extra-bar">${extraBtns.join("")}</div>`
      : "";

    const pillsHtml = modes
      .map(
        (m, i) =>
          `<button type="button" class="theme-mode-pill${i === themeSimState.modeIndex ? " active" : ""}" data-theme-mode-idx="${i}">${escapeHtml(m.toUpperCase())}</button>`
      )
      .join("");

    return `<div class="theme-sim-stage" style="--theme-accent:${escapeHtml(accent)};">
      <div id="themeSimVideoPool" class="theme-sim-video-pool">
        ${videosHtml}
        <video id="themeSimOutVideo" class="theme-sim-video theme-sim-out-video" muted playsinline></video>
      </div>
      <div id="themeSimSlideTrack" class="theme-sim-slide-track" style="display:none;">
        <img id="themeSimBgA" class="theme-slide-bg" alt="" />
        <img id="themeSimBgB" class="theme-slide-bg" alt="" />
        <div id="themeSimSlideA" class="theme-sim-slide-panel"></div>
        <div id="themeSimSlideB" class="theme-sim-slide-panel"></div>
      </div>
      <button type="button" class="theme-sim-nav left" data-theme-dir="-1" title="Previous mode (Left)">◀</button>
      <button type="button" class="theme-sim-nav right" data-theme-dir="1" title="Next mode (Right)">▶</button>
      <div class="theme-sim-preload-badge" id="themeSimPreloadBadge">Caching…</div>
      <div class="theme-sim-top-controls">
        <button type="button" class="theme-sim-ctrl" id="btnThemeSimOut" title="Play mode Out transition (out.mp4 + *_out.ogg)">Out</button>
        <button type="button" class="theme-sim-ctrl" id="btnThemeSimMute" title="Toggle Theme SFX & BGM">${themeSimState.muted ? "🔇 Muted" : "🔊 Audio"}</button>
        <button type="button" class="theme-sim-ctrl" id="btnThemeSimFull" title="Toggle Fullscreen">⛶</button>
      </div>
      ${extraBarHtml}
      <div id="themeSimDialog" class="theme-sim-dialog"></div>
      <div class="theme-sim-modes">${pillsHtml}</div>
    </div>`;
  }

  let inlineSfxAudio = null;
  let inlineSfxUrl = "";

  function inspectGearEntry(gear) {
    if (!gear) return;
    stopActivePlayer(false);
    state.inspector.active = true;
    state.inspector.loading = true;
    state.inspector.kind = "gear";
    state.inspector.id = gear.id;
    state.inspector.title = gear.display_name || gear.id;
    state.inspector.subtitle = gear.category || "RespectV Gears";
    state.inspector.prefix = gear.prefix;
    state.inspector.accentColor = gear.accent_color || "#7aa8e8";
    state.inspector.gear = gear;
    state.inspector.song = null;
    state.inspector.previewType = gear.preview_type || inferAssetPreviewType(gear.category);
    state.inspector.previewLayers =
      gear.preview_layers && gear.preview_layers.length
        ? gear.preview_layers
        : gear.thumbnail_key
          ? [gear.thumbnail_key]
          : [];
    state.inspector.previewAudioKey = gear.preview_audio_key || null;
    state.inspector.gearManifest = null;
    state.inspector.gearAnimations = null;
    state.inspector.modes = [];
    state.inspector.local = gear.local_status || null;
    state.inspector.files = [];
    state.inspector.checkedFiles.clear();

    renderInspectorPane();
    renderGears();
    renderActionsFooter();

    post({
      cmd: "inspect_gear",
      gear_id: gear.id,
      category: gear.category,
      display_name: gear.display_name,
      accent_color: gear.accent_color,
      prefix: gear.prefix,
    });
  }

  function renderInspectorPane() {
    const idle = $("inspIdleState");
    const pop = $("inspPopulated");
    const insp = state.inspector;

    if (!insp.active) {
      idle.style.display = "flex";
      pop.style.display = "none";
      pop.innerHTML = "";
      return;
    }
    idle.style.display = "none";
    pop.style.display = "flex";

    if (insp.kind === "song") {
      const dlcObj = state.dlcMap.get(insp.dlcName) || {
        name: insp.dlcName,
        eyecatch_key: insp.dlcEyecatchKey,
      };
      const fakeSong = Object.assign({}, insp.song || {}, {
        dlc: insp.dlcName,
        title: insp.song ? insp.song.title : insp.title,
        song_id_num: insp.songIdNum,
        media: insp.media,
      });
      const thumb = resolveSongThumbnail(fakeSong, dlcObj, state.previewIndex);
      const media = resolveSongPreviewMedia(fakeSong, state.previewIndex);
      const imgHtml = thumb.url
        ? `<img src="${escapeHtml(thumb.url)}" alt="${escapeHtml(insp.title)}" onerror="this.style.display='none';this.nextElementSibling.style.display='flex';" />
           <div class="song-card-fallback" style="display:none;"><div class="mono-big">${escapeHtml(dlcMonogram(insp.dlcName))}</div><div class="mono-sub">${escapeHtml(insp.dlcName)}</div></div>`
        : `<div class="song-card-fallback"><div class="mono-big">${escapeHtml(thumb.monogram || dlcMonogram(insp.dlcName))}</div><div class="mono-sub">${escapeHtml(insp.dlcName)}</div></div>`;

      const chartFiles = [];
      const previewFiles = [];
      const otherFiles = [];
      insp.files.forEach((f, idx) => {
        const g = classifySongFileGroup(f);
        if (g === "preview") previewFiles.push({ f, idx });
        else if (g === "chart") chartFiles.push({ f, idx });
        else otherFiles.push({ f, idx });
      });

      const renderFileRow = ({ f, idx }) => {
        const chkOn = insp.checkedFiles.has(idx);
        const tag = f.tag || "FILE";
        const tagCls =
          tag === "MV" || tag === "JSON"
            ? "badge-accent"
            : f.group === "preview"
              ? "badge-downloaded"
              : "badge-missing";
        return `<div class="insp-row${f.matches_filter === false ? " filtered-out" : ""}">
          <span class="chk${chkOn ? " on" : ""}" data-insp-check="${idx}">${chkOn ? ICONS.check : ""}</span>
          <span class="insp-name" title="${escapeHtml(f.rel_path || f.display_name)}">${escapeHtml(f.display_name || f.name)}</span>
          <span class="badge ${tagCls}" style="height:16px;font-size:9px;">${escapeHtml(tag)}</span>
          <span class="insp-size">${humanBytes(f.size)}</span>
        </div>`;
      };

      let listHtml = "";
      if (insp.loading) {
        listHtml = '<div class="insp-empty">Loading R2 song contents...</div>';
      } else if (insp.files.length === 0) {
        listHtml = '<div class="insp-empty">No files found under this prefix</div>';
      } else {
        if (chartFiles.length > 0) {
          listHtml += `<div class="insp-group-hdr"><span>Chart and OGG/</span><span>${chartFiles.length} items</span></div>`;
          listHtml += chartFiles.map(renderFileRow).join("");
        }
        if (previewFiles.length > 0) {
          listHtml += `<div class="insp-group-hdr"><span>Preview/</span><span>${previewFiles.length} items</span></div>`;
          listHtml += previewFiles.map(renderFileRow).join("");
        }
        if (otherFiles.length > 0) {
          listHtml += `<div class="insp-group-hdr"><span>Metadata / Root</span><span>${otherFiles.length} items</span></div>`;
          listHtml += otherFiles.map(renderFileRow).join("");
        }
      }

      const idChip =
        insp.songIdNum !== null && insp.songIdNum !== undefined
          ? `<span class="song-id-chip">[${insp.songIdNum}]</span>`
          : "";

      pop.innerHTML = `
        <div class="insp-hero">
          <div class="insp-eyecatch-wrap">
            ${imgHtml}
          </div>
          <div class="insp-kind-row">
            <span class="inspector-kind">${escapeHtml(insp.dlcName || "SONG")}${insp.songIdNum != null ? " · #" + insp.songIdNum : ""}</span>
            <div style="display:flex;align-items:center;gap:8px;">
              ${badgeHtml(insp.local ? insp.local.status : "missing")}
              <button class="btn btn-xs" id="btnRevealLocal" ${insp.relPath ? "" : "disabled"} title="Open this folder in Windows Explorer">Open Local</button>
            </div>
          </div>
          <div class="inspector-title">${escapeHtml(insp.title)}</div>
          <div class="inspector-sub">${escapeHtml(insp.subtitle || insp.dlcName)}${insp.totalBytes ? " · " + humanBytes(insp.totalBytes) : ""}</div>
          <div class="inspector-path">${escapeHtml(insp.prefix)}</div>
          ${renderPreviewPlayerHtml("inspector", insp.id || insp.prefix, media.oggKey, media.webmKey, null)}
        </div>
        <div class="inspector-files-wrap">
          <div class="inspector-files-bar">
            <span>R2 Song Contents</span>
            <div style="display:flex;align-items:center;gap:6px;">
              ${insp.checkedFiles.size > 0 ? `<button id="btnDownloadInspFiles" class="btn btn-xs btn-primary">Download ${insp.checkedFiles.size}</button>` : ""}
              <span>${insp.files.length} entries</span>
            </div>
          </div>
          <div class="inspector-files-list" id="inspFilesList">${listHtml}</div>
        </div>
      `;
    } else if (insp.kind === "dlc") {
      const mono = dlcMonogram(insp.dlcName || insp.title);
      const imgUrl = insp.dlcEyecatchKey ? buildAssetUrl(insp.dlcEyecatchKey) : "";
      const imgHtml = imgUrl
        ? `<img src="${escapeHtml(imgUrl)}" alt="${escapeHtml(insp.title)}" onerror="this.style.display='none';this.nextElementSibling.style.display='flex';" />
           <div class="song-card-fallback" style="display:none;"><div class="mono-big">${escapeHtml(mono)}</div><div class="mono-sub">${escapeHtml(insp.title)}</div></div>`
        : `<div class="song-card-fallback"><div class="mono-big">${escapeHtml(mono)}</div><div class="mono-sub">${escapeHtml(insp.title)}</div></div>`;
      const dlcObj = state.dlcMap.get(insp.dlcName);
      const foldersList = (dlcObj && dlcObj.folders) || [];
      const foldersHtml = foldersList.length
        ? foldersList
            .map(
              (f) => `<div class="insp-row">
                <span class="insp-name">${escapeHtml(f.name)}</span>
                <span class="insp-size">${f.songs ? "Songs" : "Folder"}</span>
              </div>`
            )
            .join("")
        : '<div class="insp-empty">No subfolders listed</div>';

      pop.innerHTML = `
        <div class="insp-hero">
          <div class="insp-eyecatch-wrap">${imgHtml}</div>
          <div class="insp-kind-row">
            <span class="inspector-kind">DLC PACK</span>
            <div style="display:flex;align-items:center;gap:8px;">
              ${badgeHtml(insp.local ? insp.local.status : "missing")}
              <button class="btn btn-xs" id="btnRevealLocal" ${insp.relPath ? "" : "disabled"} title="Open this folder in Windows Explorer">Open Local</button>
            </div>
          </div>
          <div class="inspector-title">${escapeHtml(insp.title)}</div>
          <div class="inspector-sub">${escapeHtml(insp.subtitle || "")}${insp.totalBytes ? " · " + humanBytes(insp.totalBytes) : ""}</div>
          <div class="inspector-path">${escapeHtml(insp.prefix || "")}</div>
        </div>
        <div class="inspector-files-wrap">
          <div class="inspector-files-bar">
            <span>DLC Folders</span>
            <span>${foldersList.length} items</span>
          </div>
          <div class="inspector-files-list" id="inspFilesList">${foldersHtml}</div>
        </div>
      `;
    } else if (insp.kind === "gear") {
      const layers = insp.previewLayers || [];
      const builtHtml =
        insp.gearManifest &&
        (insp.gearManifest.bg ||
          (Array.isArray(insp.gearManifest.frameLayers) && insp.gearManifest.frameLayers.length > 0))
          ? renderBuiltGearStage(insp.gearManifest, insp.prefix, 340, 260)
          : "";
      const stageHeight =
        insp.previewType === "mode_theme" ||
        insp.previewType === "video" ||
        insp.previewType === "ui_theme_interactive"
          ? "210px"
          : "152px";
      const stageHtml = builtHtml
        ? builtHtml
        : `<div class="gear-preview-stage" style="height:${stageHeight};border-radius:6px;border:1px solid var(--border);margin-bottom:10px;">
            <div style="position:absolute;top:0;left:0;right:0;height:3px;background:${escapeHtml(insp.accentColor)};z-index:2;"></div>
            ${renderAssetPreviewStage({
              previewType: insp.previewType,
              category: insp.subtitle,
              layers,
              files: insp.files,
              prefix: insp.prefix,
              title: insp.title,
              accentColor: insp.accentColor,
              fileCount: insp.files.length,
              isInspector: true,
            })}
          </div>`;
      const audioHtml = insp.previewAudioKey
        ? `<audio id="inspGearAudio" controls autoplay loop src="${escapeHtml(buildAssetUrl(insp.previewAudioKey))}" style="width:100%;height:32px;margin-top:8px;"></audio>`
        : "";

      const animMeta = insp.gearAnimations;
      const animClipsCnt =
        animMeta && Array.isArray(animMeta.clips) ? animMeta.clips.length : 0;
      const spriteAnimCnt =
        animMeta && Array.isArray(animMeta.spriteAnimators) ? animMeta.spriteAnimators.length : 0;
      const animSummary =
        animClipsCnt || spriteAnimCnt
          ? ` · ${animClipsCnt} clips / ${spriteAnimCnt} sprite anims`
          : "";
      const modesStr =
        insp.modes && insp.modes.length ? ` · Modes: ${insp.modes.join(" / ")}` : "";
      const listHtml = insp.loading
        ? '<div class="insp-empty">Loading gear manifest &amp; layers...</div>'
        : insp.files.length === 0
          ? '<div class="insp-empty">No files found in gear folder</div>'
          : insp.files
              .map((f, idx) => {
                const chkOn = insp.checkedFiles.has(idx);
                return `<div class="insp-row">
                  <span class="chk${chkOn ? " on" : ""}" data-insp-check="${idx}">${chkOn ? ICONS.check : ""}</span>
                  <span class="insp-name" title="${escapeHtml(f.rel_path || f.display_name)}">${escapeHtml(f.display_name || f.name)}</span>
                  <span class="badge badge-accent" style="height:16px;font-size:9px;">${escapeHtml(f.tag || "FILE")}</span>
                  <span class="insp-size">${humanBytes(f.size)}</span>
                </div>`;
              })
              .join("");

      pop.innerHTML = `
        <div class="insp-hero">
          ${stageHtml}
          ${audioHtml}
          <div class="insp-kind-row">
            <span class="inspector-kind" style="color:${escapeHtml(insp.accentColor)};">${escapeHtml((insp.subtitle || "GEAR").toUpperCase())}</span>
            <div style="display:flex;align-items:center;gap:6px;">
              ${badgeHtml(insp.local ? insp.local.status : "missing")}
              <button class="btn btn-xs" id="btnRevealLocal" ${insp.relPath ? "" : "disabled"}>Open Local</button>
            </div>
          </div>
          <div class="inspector-title">${escapeHtml(insp.title)} (${escapeHtml(insp.id || "")})</div>
          <div class="inspector-sub">${insp.files.length} files${insp.totalBytes ? " · " + humanBytes(insp.totalBytes) : ""}${escapeHtml(modesStr)}${escapeHtml(animSummary)}</div>
          <div class="inspector-path">${escapeHtml(insp.prefix)}</div>
        </div>
        <div class="inspector-files-wrap">
          <div class="inspector-files-bar">
            <span>Gear Layers &amp; Manifest</span>
            <div style="display:flex;align-items:center;gap:6px;">
              ${insp.checkedFiles.size > 0 ? `<button id="btnDownloadInspFiles" class="btn btn-xs btn-primary">Download ${insp.checkedFiles.size}</button>` : ""}
              <span>${insp.files.length} files</span>
            </div>
          </div>
          <div class="inspector-files-list" id="inspFilesList">${listHtml}</div>
        </div>
      `;
    }
    startCoolBombAnimations();
    if (insp.kind === "gear" && insp.gearAnimations) {
      startBuiltGearAnimation(insp.gearAnimations);
    } else {
      stopBuiltGearAnimation();
    }
    if (insp.kind === "gear" && insp.previewType === "ui_theme_interactive" && themeSimState.modes.length && !insp.loading) {
      const m = themeSimState.modes[themeSimState.modeIndex];
      themeSimStartBgm(m);
      themeSimStartModeLoopAudio(m);
      themeSimStartVoiceLoop(m, themeSimState.loopVariant);
      preloadThemeAssets();
      themeSimSyncNeighborSlots();
      themeSimLoadDialogs();
      themeSimBindDialogSync();
    }
  }

  function renderActionsFooter() {
    const grid = $("actionsGrid");
    if (!grid) return;
    if (state.activeView === "gears") {
      grid.innerHTML = `
        <div class="actions-row-top">
          <button id="actGearPack" class="btn btn-primary" style="height:30px;">Download Gear Pack</button>
          <button id="actGearSyncMissing" class="btn" style="height:30px;">Sync Missing</button>
        </div>
        <button id="actGearCategory" class="btn btn-sm">Download Category</button>
        <button id="actGearChecked" class="btn btn-sm">Download Checked</button>
      `;
    } else {
      grid.innerHTML = `
        <div class="actions-row-top">
          <button id="actSongs" class="btn btn-primary" style="height:30px;" title="Download Chart and OGG folders for checked/inspected songs or DLCs (excludes MV)">Download Songs (Chart + OGG)</button>
          <button id="actSyncMissing" class="btn" style="height:30px;" title="Download only missing/partial files">Sync Missing</button>
        </div>
        <button id="actSongsMv" class="btn btn-sm" title="Download entire song folders including MV">Songs + MV</button>
        <button id="actPreview" class="btn btn-sm" title="Download Preview/ folders for selected songs">Download Preview/</button>
        <button id="actAssets" class="btn btn-sm" title="Download Gears, Other Assets, and non-song folders for checked DLCs">Download Assets</button>
        <button id="actDlc" class="btn btn-sm" title="Download entire DLC folders">Full DLC (All)</button>
      `;
    }
    updateSelectionSummary();
  }

  // ---- Selection Resolution & Download Dispatch ----
  function resolveTargets() {
    const dlcNames = new Set();
    const songs = [];
    const songIds = new Set();
    const prefixes = new Set();

    if (state.activeView === "catalog" && state.catalogChecked.size > 0) {
      for (const dlc of state.dlcs) {
        for (const s of dlc.songs) {
          if (state.catalogChecked.has(s.id) && !songIds.has(s.id)) {
            songIds.add(s.id);
            songs.push(s);
          }
        }
      }
    } else if (state.checked.size > 0) {
      for (const dlc of state.dlcs) {
        const dlcChecked = state.checked.has("dlc:" + dlc.name);
        const songsContainerChecked = state.checked.has("songs:" + dlc.name);
        if (dlcChecked) dlcNames.add(dlc.name);
        if (dlcChecked || songsContainerChecked) {
          if (dlc.songsLoaded) {
            for (const s of dlc.songs) {
              if (!songIds.has(s.id)) {
                songIds.add(s.id);
                songs.push(s);
              }
            }
          } else {
            dlcNames.add(dlc.name);
          }
        }
        for (const s of dlc.songs) {
          if (state.checked.has("song:" + s.id) && !songIds.has(s.id)) {
            songIds.add(s.id);
            songs.push(s);
          }
        }
      }
      for (const id of state.checked) {
        if (id.startsWith("folder:")) {
          const p = id.slice(7);
          prefixes.add(p);
          for (const dlc of state.dlcs) {
            if (p.startsWith(dlc.prefix)) dlcNames.add(dlc.name);
          }
        }
      }
    } else if (state.inspector.active && state.inspector.kind === "song" && state.inspector.song) {
      songs.push(state.inspector.song);
      dlcNames.add(state.inspector.song.dlc);
      prefixes.add(state.inspector.song.prefix);
    } else if (state.focusedId) {
      const row = state.visibleRows.find((r) => r.id === state.focusedId);
      if (row) {
        if (row.kind === "dlc" || row.kind === "songs_container") {
          dlcNames.add(row.dlc.name);
          if (row.dlc.songsLoaded) for (const s of row.dlc.songs) songs.push(s);
          prefixes.add(row.prefix);
        } else if (row.kind === "song" && row.song) {
          songs.push(row.song);
          dlcNames.add(row.dlc.name);
          prefixes.add(row.prefix);
        } else if (row.kind === "folder") {
          prefixes.add(row.prefix);
          if (row.dlc) dlcNames.add(row.dlc.name);
        }
      }
    }

    return { dlcNames: Array.from(dlcNames), songs, prefixes: Array.from(prefixes) };
  }

  function updateSelectionSummary() {
    const el = $("selectionSummary");
    if (!el) return;
    if (state.activeView === "gears") {
      if (state.gearsChecked.size > 0) {
        el.textContent = `${state.gearsChecked.size} gear pack(s) checked`;
      } else if (state.inspector.active && state.inspector.kind === "gear") {
        el.textContent = `Inspected: ${state.inspector.title}`;
      } else {
        el.textContent = "Nothing selected";
      }
      return;
    }

    if (state.activeView === "catalog" && state.catalogChecked.size > 0) {
      el.textContent = `${state.catalogChecked.size} song(s) checked`;
      return;
    }

    const t = resolveTargets();
    if (state.checked.size === 0) {
      if (state.inspector.active && state.inspector.kind === "song") {
        el.textContent = `Inspected: ${state.inspector.title}`;
        return;
      }
      if (state.focusedId) {
        const row = state.visibleRows.find((r) => r.id === state.focusedId);
        if (row) {
          el.textContent = `Focused: ${row.label}`;
          return;
        }
      }
      el.textContent = "Nothing selected";
      return;
    }
    const parts = [];
    if (t.dlcNames.length) parts.push(`${t.dlcNames.length} DLC${t.dlcNames.length === 1 ? "" : "s"}`);
    if (t.songs.length) parts.push(`${t.songs.length} song${t.songs.length === 1 ? "" : "s"}`);
    if (t.prefixes.length) parts.push(`${t.prefixes.length} folder${t.prefixes.length === 1 ? "" : "s"}`);
    el.textContent = parts.join(" · ") || "Nothing selected";
  }

  function triggerDownload(action, overrideMissingOnly = null, overrideTarget = null) {
    if (!state.connected) {
      showToast("Connect or sign in to the stash first.");
      return;
    }
    const t = overrideTarget || resolveTargets();
    if (action === "songs" || action === "songs_mv" || action === "preview") {
      if (t.songs.length === 0 && t.dlcNames.length === 0) {
        showToast("Check or click a song name / DLC first.");
        return;
      }
    } else if (action === "assets" || action === "dlc") {
      if (t.dlcNames.length === 0) {
        showToast("Check or focus at least one DLC.");
        return;
      }
    } else if (action === "folder" || action === "gear") {
      if (t.prefixes.length === 0) {
        showToast("Check or click a gear / folder first.");
        return;
      }
    }

    post({
      cmd: "start_download",
      action,
      dlc_names: t.dlcNames,
      songs: t.songs,
      prefixes: t.prefixes,
      files: [],
      job_missing_only: overrideMissingOnly,
      output_dir: $("inpOutputDir").value.trim(),
      workers: parseInt($("selWorkers").value, 10) || 6,
    });
  }

  // ---- View 2: Remade Songs Catalog ----
  function refreshCatalogDlcSelect() {
    const sel = $("selCatDlc");
    if (!sel) return;
    const prev = sel.value;
    const opts = [`<option value="">All DLCs (${state.dlcs.length})</option>`];
    for (const d of state.dlcs) {
      const cnt = d.songsLoaded ? ` (${d.songs.length})` : "";
      opts.push(`<option value="${escapeHtml(d.name)}">${escapeHtml(d.name + cnt)}</option>`);
    }
    sel.innerHTML = opts.join("");
    sel.value = prev;
  }

  function renderCatalog() {
    const needle = state.filterText.trim().toLowerCase();
    const dlcFilter = state.catalogDlcFilter;
    let list = [];
    let totalLoaded = 0;

    for (const dlc of state.dlcs) {
      if (!dlc.songsLoaded) continue;
      totalLoaded += dlc.songs.length;
      if (dlcFilter && dlc.name !== dlcFilter) continue;
      for (const s of dlc.songs) {
        const st = s.local ? s.local.status : "missing";
        if (!matchesStatus(st)) continue;
        if (needle && !s.title.toLowerCase().includes(needle) && !s.dlc.toLowerCase().includes(needle)) {
          continue;
        }
        list.push(s);
      }
    }

    const dir = state.catalogSortAsc ? 1 : -1;
    list.sort((a, b) => {
      if (state.catalogSortKey === "dlc") {
        const c = a.dlc.localeCompare(b.dlc, undefined, { numeric: true, sensitivity: "base" });
        if (c !== 0) return c * dir;
      } else if (state.catalogSortKey === "status") {
        const sa = statusRank(a.local ? a.local.status : "missing");
        const sb = statusRank(b.local ? b.local.status : "missing");
        if (sa !== sb) return (sa - sb) * dir;
      }
      return a.title.localeCompare(b.title, undefined, { numeric: true, sensitivity: "base" }) * dir;
    });

    state.catalogVisibleSongs = list;
    $("navBadgeSongs").textContent = totalLoaded > 0 ? String(totalLoaded) : "";
    const dlcsLoadedCount = state.dlcs.filter((d) => d.songsLoaded).length;
    $("catSummary").textContent = `${list.length} shown · ${totalLoaded} indexed (${dlcsLoadedCount}/${state.dlcs.length} DLCs)`;

    const body = $("catBody");
    if (totalLoaded === 0) {
      body.innerHTML =
        '<div class="tree-empty"><div>No songs indexed yet</div><div class="tree-empty-sub">Click <strong>Index All DLC Songs</strong> to scan every DLC and render eyecatches.</div></div>';
      return;
    }
    if (list.length === 0) {
      body.innerHTML =
        '<div class="tree-empty"><div>No songs match current filters</div></div>';
      return;
    }

    if (state.catalogMode === "grid") {
      const cards = list.map((s, i) => {
        const dlcObj = state.dlcMap.get(s.dlc);
        const parsed = splitSongTitleArtist(s.title, s.song_id_num);
        const thumb = resolveSongThumbnail(s, dlcObj, state.previewIndex);
        const media = resolveSongPreviewMedia(s, state.previewIndex);
        const isChk = state.catalogChecked.has(s.id);
        const isInsp =
          state.inspector.active &&
          state.inspector.kind === "song" &&
          state.inspector.id === s.id;
        const isHi = state.catalogHighlightSongId && state.catalogHighlightSongId === s.id;
        const isPlaying =
          state.player.scope === "catalog" &&
          state.player.songKey === s.id &&
          state.player.playing;
        const hasPrev = Boolean(media.oggKey || media.webmKey);

        const mediaHtml = thumb.url
          ? `<img src="${escapeHtml(thumb.url)}" alt="${escapeHtml(parsed.name)}" loading="lazy" onerror="this.style.display='none';this.nextElementSibling.style.display='flex';" />
             <div class="song-card-fallback" style="display:none;"><div class="mono-big">${escapeHtml(dlcMonogram(s.dlc))}</div><div class="mono-sub">${escapeHtml(s.dlc)}</div></div>`
          : `<div class="song-card-fallback"><div class="mono-big">${escapeHtml(thumb.monogram)}</div><div class="mono-sub">${escapeHtml(s.dlc)}</div></div>`;

        const idChip =
          parsed.idNum !== null && parsed.idNum !== undefined
            ? `<span class="song-id-chip">[${parsed.idNum}]</span>`
            : "";

        return `
          <article class="song-card${isChk ? " checked" : ""}${isInsp ? " inspected" : ""}${isHi ? " highlighted" : ""}" data-song-card-id="${escapeHtml(s.id)}">
            <div class="song-card-media">
              ${mediaHtml}
              <div class="card-top-badges">
                <span class="chk${isChk ? " on" : ""}" data-cat-chk="${i}">${isChk ? ICONS.check : ""}</span>
              </div>
              <button type="button" class="card-play-btn${isPlaying ? " playing" : ""}" data-role="song-preview" data-song-id="${escapeHtml(s.id)}" data-cat-idx="${i}" ${hasPrev ? "" : "disabled"}>${isPlaying ? ICONS.pause : ICONS.play} ${isPlaying ? "Stop" : "Preview"}</button>
            </div>
            <div class="song-card-body">
              <div class="song-card-title-row">
                <button type="button" class="song-name-link${isInsp ? " active-insp" : ""}" data-role="song-name" data-cat-idx="${i}" title="Click song name to inspect contents">${escapeHtml(parsed.name || s.title)}</button>
                <span class="song-id-num">${parsed.idNum !== null && parsed.idNum !== undefined ? "#" + parsed.idNum : ""}</span>
              </div>
              <div class="song-card-artist">${escapeHtml(parsed.artist || s.dlc)}</div>
              <div class="song-card-foot">
                <span>${escapeHtml(s.dlc)}</span>
                ${badgeHtml(s.local ? s.local.status : "missing")}
              </div>
            </div>
          </article>
        `;
      });
      body.innerHTML = `<div class="catalog-grid">${cards.join("")}</div>`;
    } else {
      const head = `
        <div class="catalog-table-head">
          <div><span class="chk" id="catSelectAllChk" title="Check all visible songs"></span></div>
          <div>Thumb</div>
          <div>ID</div>
          <div><button type="button" class="cat-sort-btn" data-catsort="title">Song Title</button></div>
          <div>Artist</div>
          <div><button type="button" class="cat-sort-btn" data-catsort="dlc">DLC</button></div>
          <div><button type="button" class="cat-sort-btn" data-catsort="status">Local</button></div>
          <div style="text-align:right;">Preview</div>
        </div>
      `;
      const rows = list.map((s, i) => {
        const dlcObj = state.dlcMap.get(s.dlc);
        const parsed = splitSongTitleArtist(s.title, s.song_id_num);
        const thumb = resolveSongThumbnail(s, dlcObj, state.previewIndex);
        const media = resolveSongPreviewMedia(s, state.previewIndex);
        const isChk = state.catalogChecked.has(s.id);
        const isInsp =
          state.inspector.active &&
          state.inspector.kind === "song" &&
          state.inspector.id === s.id;
        const isHi = state.catalogHighlightSongId && state.catalogHighlightSongId === s.id;
        const hasPrev = Boolean(media.oggKey || media.webmKey);
        const mono = dlcMonogram(s.dlc);
        const thumbHtml = thumb.url
          ? `<div class="dlc-thumb"><img src="${escapeHtml(thumb.url)}" alt="${escapeHtml(parsed.name)}" loading="lazy" onerror="this.style.display='none';this.nextElementSibling.style.display='flex';" /><div class="dlc-monogram" style="display:none;">${escapeHtml(mono)}</div></div>`
          : `<div class="dlc-thumb"><div class="dlc-monogram">${escapeHtml(mono)}</div></div>`;
        return `
          <div class="catalog-compact-row${isChk ? " checked" : ""}${isInsp ? " inspected" : ""}${isHi ? " highlighted" : ""}" data-song-card-id="${escapeHtml(s.id)}">
            <div><span class="chk${isChk ? " on" : ""}" data-cat-chk="${i}">${isChk ? ICONS.check : ""}</span></div>
            <div>${thumbHtml}</div>
            <div class="song-id-chip" style="text-align:center;">${parsed.idNum !== null && parsed.idNum !== undefined ? `[${parsed.idNum}]` : "—"}</div>
            <div style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
              <button type="button" class="song-name-link${isInsp ? " active-insp" : ""}" data-role="song-name" data-cat-idx="${i}">${escapeHtml(parsed.name || s.title)}</button>
            </div>
            <div style="color:var(--fg-secondary);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escapeHtml(parsed.artist || "—")}</div>
            <div style="color:var(--fg-muted);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escapeHtml(s.dlc)}</div>
            <div>${badgeHtml(s.local ? s.local.status : "missing")}</div>
            <div style="text-align:right;"><button type="button" class="btn btn-xs" data-role="song-preview" data-song-id="${escapeHtml(s.id)}" data-cat-idx="${i}" ${hasPrev ? "" : "disabled"}>${ICONS.play} Play</button></div>
          </div>
        `;
      });
      body.innerHTML = head + rows.join("");
    }
  }

  function executeCatalogJump(target) {
    if (!target) return;
    state.pendingCatalogJump = null;
    let found = null;
    for (const dlc of state.dlcs) {
      for (const s of dlc.songs) {
        if (
          (target.matchedSongId && s.id === target.matchedSongId) ||
          (target.songId !== null &&
            target.songId !== undefined &&
            s.song_id_num === target.songId)
        ) {
          found = s;
          break;
        }
      }
      if (found) break;
    }

    if (found) {
      state.catalogDlcFilter = found.dlc;
      $("selCatDlc").value = found.dlc;
      state.catalogHighlightSongId = found.id;
      state.statusFilter = "all";
      document.querySelectorAll(".filter-pill").forEach((b) => {
        b.classList.toggle("active", b.dataset.filter === "all");
      });
      if (state.filterText) {
        state.filterText = "";
        $("searchInput").value = "";
        $("searchClear").classList.remove("visible");
      }
      switchView("catalog");
      setTimeout(() => {
        const card = document.querySelector(`[data-song-card-id="${CSS.escape(found.id)}"]`);
        if (card) card.scrollIntoView({ block: "center", behavior: "smooth" });
      }, 40);
      showToast(`Located "${found.title}" in Songs Catalog`);
    } else {
      showToast("Song not found in indexed R2 catalog.");
    }
  }

  // ---- View 3: Read-Only Sheet Viewer ----
  function refreshSheetDlcOptions(tab) {
    const sel = $("sheetDlcFilter");
    if (!sel || !tab) return;
    const prev = sel.value;
    const set = new Set();
    for (const r of tab.rows || []) {
      if (r.dlc) set.add(r.dlc);
    }
    const opts = ['<option value="">All DLCs</option>'];
    Array.from(set)
      .sort((a, b) => a.localeCompare(b))
      .forEach((d) => {
        opts.push(`<option value="${escapeHtml(d)}">${escapeHtml(d)}</option>`);
      });
    sel.innerHTML = opts.join("");
    sel.value = prev;
  }

  function renderSheet() {
    const empty = $("sheetEmpty");
    const table = $("sheetTable");
    const tabsEl = $("sheetTabs");
    const wb = state.sheetWorkbook;

    if (state.sheetLoading && !wb) {
      empty.style.display = "block";
      table.style.display = "none";
      empty.innerHTML =
        '<div>Loading djmax_songs_with_code.xlsx...</div><div class="tree-empty-sub">Parsing workbook read-only from R2 cache.</div>';
      return;
    }
    if (state.sheetError && !wb) {
      empty.style.display = "block";
      table.style.display = "none";
      empty.innerHTML = `<div>Could not load Sheet</div><div class="tree-empty-sub">${escapeHtml(state.sheetError)}</div>`;
      return;
    }
    if (!wb || !wb.sheets || wb.sheets.length === 0) {
      empty.style.display = "block";
      table.style.display = "none";
      return;
    }

    const songsTab = wb.sheets.find((s) => s.name === "Songs") || wb.sheets[0];
    const totalSongs = (songsTab.rows || []).length;
    const matchedCount = (songsTab.rows || []).filter((r) =>
      isSheetRowInR2(r, state.previewIndex)
    ).length;
    $("navBadgeSheet").textContent = String(totalSongs);
    $("sheetSummary").textContent = `${matchedCount} matched in R2 · ${totalSongs - matchedCount} not in R2 stash`;

    tabsEl.innerHTML = wb.sheets
      .map(
        (t) =>
          `<button type="button" class="sheet-tab${t.name === state.activeSheetTab ? " active" : ""}" data-sheet-tab="${escapeHtml(t.name)}">${escapeHtml(t.name)} <span style="color:var(--fg-muted)">${(t.rows || []).length}</span></button>`
      )
      .join("");

    const activeTab =
      wb.sheets.find((s) => s.name === state.activeSheetTab) || wb.sheets[0];
    refreshSheetDlcOptions(activeTab);

    const hasSongSchema = (activeTab.headers || []).some(
      (h) => String(h || "").trim().toLowerCase() === "song id"
    );

    empty.style.display = "none";
    table.style.display = "table";

    const head = $("sheetTableHead");
    const body = $("sheetTableBody");

    if (!hasSongSchema) {
      const headers = activeTab.headers || [];
      const rows = filterSheetRows(
        activeTab.rows || [],
        { needle: state.filterText, dlcFilter: "", r2Filter: "all" },
        state.previewIndex
      );
      head.innerHTML = `<tr>${headers.map((h) => `<th>${escapeHtml(h)}</th>`).join("")}</tr>`;
      body.innerHTML = rows
        .map(
          (r) =>
            `<tr>${headers.map((_, idx) => `<td title="${escapeHtml((r.cells || [])[idx] || "")}">${escapeHtml((r.cells || [])[idx] || "")}</td>`).join("")}</tr>`
        )
        .join("");
      return;
    }

    const filtered = filterSheetRows(
      activeTab.rows || [],
      {
        needle: state.filterText,
        dlcFilter: state.sheetDlcFilter,
        r2Filter: state.sheetR2Filter,
      },
      state.previewIndex
    );
    const sorted = sortSheetRows(
      filtered,
      state.sheetSortKey,
      state.sheetSortAsc,
      state.previewIndex
    );

    const sortArrow = (k) =>
      state.sheetSortKey === k ? (state.sheetSortAsc ? " ▲" : " ▼") : "";

    const diffCols = [
      { key: "b4", sub: "nm", label: "4B NM", cls: "nm", groupStart: true, groupAlt: false },
      { key: "b4", sub: "hd", label: "4B HD", cls: "hd", groupStart: false, groupAlt: false },
      { key: "b4", sub: "mx", label: "4B MX", cls: "mx", groupStart: false, groupAlt: false },
      { key: "b4", sub: "sc", label: "4B SC", cls: "sc", groupStart: false, groupAlt: false },
      { key: "b5", sub: "nm", label: "5B NM", cls: "nm", groupStart: true, groupAlt: true },
      { key: "b5", sub: "hd", label: "5B HD", cls: "hd", groupStart: false, groupAlt: true },
      { key: "b5", sub: "mx", label: "5B MX", cls: "mx", groupStart: false, groupAlt: true },
      { key: "b5", sub: "sc", label: "5B SC", cls: "sc", groupStart: false, groupAlt: true },
      { key: "b6", sub: "nm", label: "6B NM", cls: "nm", groupStart: true, groupAlt: false },
      { key: "b6", sub: "hd", label: "6B HD", cls: "hd", groupStart: false, groupAlt: false },
      { key: "b6", sub: "mx", label: "6B MX", cls: "mx", groupStart: false, groupAlt: false },
      { key: "b6", sub: "sc", label: "6B SC", cls: "sc", groupStart: false, groupAlt: false },
      { key: "b8", sub: "nm", label: "8B NM", cls: "nm", groupStart: true, groupAlt: true },
      { key: "b8", sub: "hd", label: "8B HD", cls: "hd", groupStart: false, groupAlt: true },
      { key: "b8", sub: "mx", label: "8B MX", cls: "mx", groupStart: false, groupAlt: true },
      { key: "b8", sub: "sc", label: "8B SC", cls: "sc", groupStart: false, groupAlt: true },
    ];

    head.innerHTML = `
      <tr>
        <th class="sortable sheet-freeze sheet-freeze-1" style="width:52px;" data-sheetsort="id">ID${sortArrow("id")}</th>
        <th class="sortable sheet-freeze sheet-freeze-2" style="width:110px;" data-sheetsort="code">Code${sortArrow("code")}</th>
        <th class="sortable sheet-freeze sheet-freeze-3" style="width:230px;" data-sheetsort="title">Song Name (EN / KR)${sortArrow("title")}</th>
        <th class="sortable" style="width:120px;" data-sheetsort="dlc">DLC${sortArrow("dlc")}</th>
        <th class="sortable" style="width:120px;" data-sheetsort="artist">Artist${sortArrow("artist")}</th>
        ${diffCols.map((c) => `<th class="diff-col ${c.groupStart ? "diff-group-start" : ""} ${c.groupAlt ? "diff-group-alt" : ""}" style="width:44px;">${c.label}</th>`).join("")}
        <th class="sortable" style="width:122px;" data-sheetsort="r2">R2 Status${sortArrow("r2")}</th>
        <th style="width:206px;text-align:right;">Actions</th>
      </tr>
    `;

    body.innerHTML = sorted
      .map((r) => {
        const inR2 = isSheetRowInR2(r, state.previewIndex);
        const mx = extractSheetDifficultyMatrix(activeTab.headers, r.cells);
        const diffCellsHtml = diffCols
          .map((c) => {
            const val = mx[c.key] ? mx[c.key][c.sub] : null;
            const inner =
              val !== null
                ? `<span class="diff-chip ${c.cls}">${escapeHtml(val)}</span>`
                : '<span style="color:var(--fg-muted);">—</span>';
            return `<td class="diff-col ${c.groupStart ? "diff-group-start" : ""} ${c.groupAlt ? "diff-group-alt" : ""}">${inner}</td>`;
          })
          .join("");

        const titleMain = r.title_en || r.title_kr || "(Untitled)";
        const showKr = r.title_kr && r.title_kr !== titleMain;
        const r2Badge = inR2
          ? '<span class="badge badge-downloaded">IN STASH</span>'
          : '<span class="badge badge-notr2">NOT IN R2 STASH</span>';

        return `
          <tr class="${inR2 ? "" : "row-not-in-r2"}" data-sheet-row="${r.row_index}">
            <td class="sheet-freeze sheet-freeze-1" style="font-family:var(--font-mono);color:var(--fg-secondary);">${r.song_id ?? "—"}</td>
            <td class="sheet-freeze sheet-freeze-2" style="font-family:var(--font-mono);color:var(--fg-muted);">${escapeHtml(r.song_code || "—")}</td>
            <td class="sheet-freeze sheet-freeze-3" title="${escapeHtml(titleMain)}">
              <div style="font-weight:500;color:var(--fg-primary);overflow:hidden;text-overflow:ellipsis;">${escapeHtml(titleMain)}</div>
              ${showKr ? `<div style="font-size:10.5px;color:var(--fg-muted);overflow:hidden;text-overflow:ellipsis;">${escapeHtml(r.title_kr)}</div>` : ""}
            </td>
            <td style="color:var(--fg-secondary);" title="${escapeHtml(r.dlc)}">${escapeHtml(r.dlc || "—")}</td>
            <td style="color:var(--fg-secondary);" title="${escapeHtml(r.artist)}">${escapeHtml(r.artist || "—")}</td>
            ${diffCellsHtml}
            <td>${r2Badge}</td>
            <td style="text-align:right;">
              <div style="display:inline-flex;gap:6px;">
                <button type="button" class="btn btn-xs" ${inR2 ? "" : "disabled"} data-jump-catalog="${r.row_index}">View in Songs</button>
                <button type="button" class="btn btn-xs btn-accent" data-open-modal="${r.row_index}">Inspect / Download</button>
              </div>
            </td>
          </tr>
        `;
      })
      .join("");
    startCoolBombAnimations();
  }

  function findSheetRowByIndex(rowIndex) {
    const wb = state.sheetWorkbook;
    if (!wb || !wb.sheets) return { tab: null, row: null };
    const tab = wb.sheets.find((s) => s.name === state.activeSheetTab) || wb.sheets[0];
    const row = (tab.rows || []).find((r) => r.row_index === rowIndex) || null;
    return { tab, row };
  }

  function openSheetModalForRow(rowIndex) {
    const { tab, row } = findSheetRowByIndex(rowIndex);
    if (!row) return;
    stopActivePlayer(false);
    state.modal.open = true;
    state.modal.loading = true;
    state.modal.row = row;
    state.modal.headers = tab ? tab.headers : [];
    state.modal.popupData = null;
    renderModal();

    post({
      cmd: "inspect_song_popup",
      sheet_name: tab ? tab.name : "",
      row_index: row.row_index,
      song_id: row.song_id,
      song_code: row.song_code || "",
      title_en: row.title_en || "",
      title_kr: row.title_kr || "",
      dlc: row.dlc || "",
      artist: row.artist || "",
      matched_prefix: row.matched_prefix || "",
      matched_dlc: row.matched_dlc || "",
      matched_song_id: row.matched_song_id || "",
    });
  }

  function renderModal() {
    const backdrop = $("sheetModal");
    if (!state.modal.open || !state.modal.row) {
      backdrop.classList.remove("open");
      return;
    }
    backdrop.classList.add("open");

    const row = state.modal.row;
    const data = state.modal.popupData;
    const inR2 = data ? Boolean(data.in_stash) : isSheetRowInR2(row, state.previewIndex);
    const title = row.title_en || row.title_kr || "(Untitled)";

    $("modalSongId").textContent = row.song_id !== null && row.song_id !== undefined ? `[${row.song_id}]` : "[—]";
    $("modalTitle").textContent = title;
    $("modalMeta").textContent = `${row.artist || "—"} · ${row.dlc || "—"} · Code: ${row.song_code || "—"}`;

    const badge = $("modalR2Badge");
    if (state.modal.loading) {
      badge.className = "badge badge-missing";
      badge.textContent = "CHECKING R2...";
    } else if (inR2) {
      badge.className = "badge badge-downloaded";
      badge.textContent = "IN R2 STASH";
    } else {
      badge.className = "badge badge-notr2";
      badge.textContent = "NOT IN R2 STASH";
    }

    $("modalBtnViewSongs").disabled = !inR2;
    $("modalDlPreview").disabled = !inR2 || state.modal.loading;
    $("modalDlMv").disabled = !inR2 || state.modal.loading;
    $("modalDlChart").disabled = !inR2 || state.modal.loading;

    $("modalFooterPath").textContent =
      data && data.matched_prefix
        ? data.matched_prefix
        : row.matched_prefix
          ? row.matched_prefix
          : inR2
            ? "Matching R2 folder..."
            : "Spreadsheet entry only — not in R2 stash";

    const fakeSong = {
      dlc: (data && data.matched_dlc) || row.matched_dlc || row.dlc,
      title,
      song_id_num: row.song_id,
      media: data && data.media ? data.media : null,
    };
    const dlcObj = state.dlcMap.get(fakeSong.dlc) || {
      name: fakeSong.dlc,
      eyecatch_key: data ? data.dlc_eyecatch_key : null,
    };
    const thumb = resolveSongThumbnail(fakeSong, dlcObj, state.previewIndex);
    const media = resolveSongPreviewMedia(fakeSong, state.previewIndex);
    const imgHtml = thumb.url
      ? `<img src="${escapeHtml(thumb.url)}" alt="${escapeHtml(title)}" style="width:100%;height:100%;object-fit:cover;display:block;" onerror="this.style.display='none';this.nextElementSibling.style.display='flex';" />
         <div class="song-card-fallback" style="display:none;"><div class="mono-big">${escapeHtml(dlcMonogram(fakeSong.dlc))}</div><div class="mono-sub">${escapeHtml(fakeSong.dlc)}</div></div>`
      : `<div class="song-card-fallback"><div class="mono-big">${escapeHtml(thumb.monogram || dlcMonogram(fakeSong.dlc))}</div><div class="mono-sub">${escapeHtml(fakeSong.dlc || "Unmatched")}</div></div>`;

    const mx = extractSheetDifficultyMatrix(state.modal.headers, row.cells);
    const hasModalStars =
      mx.b4.stars !== null || mx.b5.stars !== null || mx.b6.stars !== null || mx.b8.stars !== null;
    const fmtCell = (v, cls) =>
      v !== null ? `<span class="diff-chip ${cls}">${escapeHtml(v)}</span>` : '<span style="color:var(--fg-muted);">—</span>';

    const matrixHtml = `
      <table class="diff-matrix">
        <thead><tr><th>Mode</th>${hasModalStars ? "<th>Stars</th>" : ""}<th>NM</th><th>HD</th><th>MX</th><th>SC</th></tr></thead>
        <tbody>
          <tr><td><b>4B</b></td>${hasModalStars ? `<td>${escapeHtml(mx.b4.stars ?? "—")}★</td>` : ""}<td>${fmtCell(mx.b4.nm, "nm")}</td><td>${fmtCell(mx.b4.hd, "hd")}</td><td>${fmtCell(mx.b4.mx, "mx")}</td><td>${fmtCell(mx.b4.sc, "sc")}</td></tr>
          <tr><td><b>5B</b></td>${hasModalStars ? `<td>${escapeHtml(mx.b5.stars ?? "—")}★</td>` : ""}<td>${fmtCell(mx.b5.nm, "nm")}</td><td>${fmtCell(mx.b5.hd, "hd")}</td><td>${fmtCell(mx.b5.mx, "mx")}</td><td>${fmtCell(mx.b5.sc, "sc")}</td></tr>
          <tr><td><b>6B</b></td>${hasModalStars ? `<td>${escapeHtml(mx.b6.stars ?? "—")}★</td>` : ""}<td>${fmtCell(mx.b6.nm, "nm")}</td><td>${fmtCell(mx.b6.hd, "hd")}</td><td>${fmtCell(mx.b6.mx, "mx")}</td><td>${fmtCell(mx.b6.sc, "sc")}</td></tr>
          <tr><td><b>8B</b></td>${hasModalStars ? `<td>${escapeHtml(mx.b8.stars ?? "—")}★</td>` : ""}<td>${fmtCell(mx.b8.nm, "nm")}</td><td>${fmtCell(mx.b8.hd, "hd")}</td><td>${fmtCell(mx.b8.mx, "mx")}</td><td>${fmtCell(mx.b8.sc, "sc")}</td></tr>
        </tbody>
      </table>
    `;

    let r2Panel = "";
    if (state.modal.loading) {
      r2Panel = '<div class="panel-card" style="padding:14px;color:var(--fg-secondary);">Inspecting R2 bucket contents...</div>';
    } else if (!inR2) {
      r2Panel = '<div class="panel-card" style="padding:14px;color:var(--badge-err-fg);">Not in R2 stash. Only spreadsheet metadata is available; download actions are disabled.</div>';
    } else {
      const cf = (data && data.chart_files) || [];
      const pf = (data && data.preview_files) || [];
      r2Panel = `
        <div style="border:1px solid var(--border);border-radius:6px;overflow:hidden;background:var(--bg-panel);max-height:240px;overflow-y:auto;">
          <div class="insp-group-hdr"><span>Chart and OGG/</span><span>${cf.length} entries</span></div>
          ${cf.length ? cf.map((f) => `<div class="insp-row"><span></span><span class="insp-name">${escapeHtml(f.display_name || f.name)}</span><span class="badge ${f.tag === "MV" ? "badge-accent" : "badge-missing"}" style="height:16px;font-size:9px;">${escapeHtml(f.tag || "FILE")}</span><span class="insp-size">${humanBytes(f.size)}</span></div>`).join("") : '<div class="insp-empty">No chart files listed</div>'}
          <div class="insp-group-hdr"><span>Preview/</span><span>${pf.length} entries</span></div>
          ${pf.length ? pf.map((f) => `<div class="insp-row"><span></span><span class="insp-name">${escapeHtml(f.display_name || f.name)}</span><span class="badge badge-downloaded" style="height:16px;font-size:9px;">${escapeHtml(f.tag || "FILE")}</span><span class="insp-size">${humanBytes(f.size)}</span></div>`).join("") : '<div class="insp-empty">No preview files listed</div>'}
        </div>
      `;
    }

    const localBadge = data && data.local ? badgeHtml(data.local.status) : badgeHtml("missing");
    $("modalBody").innerHTML = `
      <div style="display:flex;flex-direction:column;gap:10px;">
        <div class="insp-eyecatch-wrap" style="margin-bottom:0;">
          ${imgHtml}
          <div class="insp-eyecatch-overlay"><span class="badge badge-accent">${escapeHtml(thumb.source)}</span>${localBadge}</div>
        </div>
        ${renderPreviewPlayerHtml("modal", String(row.song_id ?? row.row_index), media.oggKey, media.webmKey, state.modal.mediaMode)}
      </div>
      <div style="display:flex;flex-direction:column;gap:12px;min-width:0;">
        <div>
          <div style="font-size:10.5px;font-weight:600;color:var(--fg-muted);text-transform:uppercase;letter-spacing:0.05em;margin-bottom:6px;">Full Difficulty Matrix (4B / 5B / 6B / 8B)</div>
          ${matrixHtml}
        </div>
        <div>
          <div style="font-size:10.5px;font-weight:600;color:var(--fg-muted);text-transform:uppercase;letter-spacing:0.05em;margin-bottom:6px;">R2 Bucket Contents</div>
          ${r2Panel}
        </div>
      </div>
    `;
  }

  // ---- View 4: Gears & Assets ----
  function renderGears() {
    const entries = state.gearsEntries || [];
    const tabsBar = $("gearsTabsBar");
    const grid = $("gearsGrid");
    const baseCats = [
      "all",
      "RespectV Gears",
      "Notes",
      "CoolBombs",
      "Combos",
      "Judgements",
      "Technika Skins",
      "Technika Themes",
      "UI Themes",
      "Outgame BGAs",
      "SFX & Audio",
      "DLC In-Game Gears",
    ];
    const cats = [...baseCats];
    for (const e of entries) {
      if (e.category && !cats.includes(e.category)) cats.push(e.category);
    }
    tabsBar.innerHTML = cats
      .filter((c) => c === "all" || baseCats.includes(c) || entries.some((e) => e.category === c))
      .map((c) => {
        const cnt =
          c === "all" ? entries.length : entries.filter((e) => e.category === c).length;
        const label = c === "all" ? `All (${cnt})` : `${c} (${cnt})`;
        return `<button type="button" class="gear-tab${state.gearsCategory === c ? " active" : ""}" data-gcat="${escapeHtml(c)}">${escapeHtml(label)}</button>`;
      })
      .join("");

    $("navBadgeGears").textContent = entries.length > 0 ? String(entries.length) : "";
    const totalFiles = entries.reduce((acc, e) => acc + (e.file_count || 0), 0);
    $("gearsSummary").textContent =
      entries.length > 0
        ? `Assets · ${entries.length} packs · ${totalFiles} files`
        : "Assets";

    if (state.gearsLoading && entries.length === 0) {
      grid.innerHTML = '<div class="tree-empty"><div>Loading Gears &amp; Assets...</div></div>';
      return;
    }

    const needle = state.filterText.trim().toLowerCase();
    const filtered = entries.filter((g) => {
      if (state.gearsCategory !== "all" && g.category !== state.gearsCategory) return false;
      const st = g.local_status ? g.local_status.status : "missing";
      if (!matchesStatus(st)) return false;
      if (
        needle &&
        !g.display_name.toLowerCase().includes(needle) &&
        !g.id.toLowerCase().includes(needle) &&
        !g.category.toLowerCase().includes(needle)
      ) {
        return false;
      }
      return true;
    });

    if (filtered.length === 0) {
      grid.classList.remove("sfx-list-mode");
      grid.innerHTML =
        '<div class="tree-empty"><div>No gears or assets match current filter</div></div>';
      return;
    }

    const isSfxList = state.gearsCategory === "SFX & Audio";
    grid.classList.toggle("sfx-list-mode", isSfxList);

    if (isSfxList) {
      grid.innerHTML = filtered
        .map((g) => {
          const isChk = state.gearsChecked.has(g.prefix);
          const isInsp =
            state.inspector.active &&
            state.inspector.kind === "gear" &&
            state.inspector.prefix === g.prefix;
          const st = g.local_status ? g.local_status.status : "missing";
          const audioKey = (g.preview_layers && g.preview_layers[0]) || g.prefix;
          const audioUrl = buildAssetUrl(audioKey);
          const isPlaying = inlineSfxUrl === audioUrl && inlineSfxAudio && !inlineSfxAudio.paused;
          const fname = audioKey.split("/").pop();
          return `
            <div class="sfx-row${isChk ? " checked" : ""}${isInsp ? " inspected" : ""}" data-role="gear-card" data-gear-prefix="${escapeHtml(g.prefix)}" data-gear-id="${escapeHtml(g.id)}">
              <span class="chk${isChk ? " on" : ""}" data-role="gear-check" data-gear-prefix="${escapeHtml(g.prefix)}">${isChk ? ICONS.check : ""}</span>
              <button type="button" class="btn btn-xs sfx-play-btn${isPlaying ? " btn-accent" : ""}" data-sfx-play="${escapeHtml(audioUrl)}" title="Play / Stop">${isPlaying ? "■" : "▶"}</button>
              <span class="sfx-name" title="${escapeHtml(g.display_name)}">${escapeHtml(g.display_name)}</span>
              <span class="sfx-file">${escapeHtml(fname)}</span>
              ${badgeHtml(st)}
            </div>
          `;
        })
        .join("");
      return;
    }

    grid.innerHTML = filtered
      .map((g) => {
        const isChk = state.gearsChecked.has(g.prefix);
        const isInsp =
          state.inspector.active &&
          state.inspector.kind === "gear" &&
          state.inspector.prefix === g.prefix;
        const st = g.local_status ? g.local_status.status : "missing";
        const layers =
          g.preview_layers && g.preview_layers.length
            ? g.preview_layers
            : g.thumbnail_key
              ? [g.thumbnail_key]
              : [];
        const stageHtml = renderAssetPreviewStage({
          previewType: g.preview_type,
          category: g.category,
          layers,
          title: g.display_name,
          accentColor: g.accent_color,
          fileCount: g.file_count,
          isInspector: false,
        });
        return `
          <article class="gear-card${isChk ? " checked" : ""}${isInsp ? " inspected" : ""}" data-role="gear-card" data-gear-prefix="${escapeHtml(g.prefix)}" data-gear-id="${escapeHtml(g.id)}">
            <div class="gear-accent-bar" style="background:${escapeHtml(g.accent_color || "#7aa8e8")};"></div>
            <div class="gear-preview-stage">
              <div style="position:absolute;top:7px;left:7px;z-index:2;"><span class="chk${isChk ? " on" : ""}" data-role="gear-check" data-gear-prefix="${escapeHtml(g.prefix)}">${isChk ? ICONS.check : ""}</span></div>
              <div style="position:absolute;top:7px;right:7px;z-index:2;">${badgeHtml(st)}</div>
              ${stageHtml}
            </div>
            <div class="gear-card-body">
              <div class="gear-title">
                <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escapeHtml(g.display_name)}</span>
                <span class="gear-swatch" style="background:${escapeHtml(g.accent_color || "#7aa8e8")};" title="${escapeHtml(g.accent_color || "")}"></span>
              </div>
              <div class="gear-meta">
                <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escapeHtml(g.id)}</span>
                <span>${g.file_count ? g.file_count + " files" : escapeHtml(g.category)}</span>
              </div>
            </div>
          </article>
        `;
      })
      .join("");
    startCoolBombAnimations();
  }

  // ---- View 5: Local Library Audit ----
  function renderLocalAudit(report) {
    state.auditReport = report;
    if (!report) return;
    $("libRootPath").textContent = report.output_dir || "—";
    $("statFiles").textContent = String(report.total_files || 0);
    $("statFilesFoot").textContent = report.exists ? "Directory present" : "Directory not created yet";
    $("statBytes").textContent = humanBytes(report.total_bytes || 0);

    const totalDlcs = (report.dlcs || []).length;
    $("statDlcs").textContent = `${report.dlcs_complete || 0} / ${totalDlcs}`;
    $("statDlcsFoot").textContent = `${report.dlcs_partial || 0} partial · ${report.dlcs_missing || 0} missing`;

    const pCount = (report.part_files || []).length;
    const iCount = (report.chart_issues || []).length;
    const totalIssues = pCount + iCount;
    $("statIssues").textContent = String(totalIssues);
    $("statIssuesFoot").textContent = `${pCount} .part · ${iCount} chart warning${iCount === 1 ? "" : "s"}`;
    $("navBadgeIssues").textContent = totalIssues > 0 ? String(totalIssues) : "";

    const dlcList = $("auditDlcList");
    $("auditDlcCount").textContent = `${totalDlcs} DLCs`;
    if (!totalDlcs) {
      dlcList.innerHTML = '<div class="insp-empty">Connect to compare local files against stash DLCs.</div>';
    } else {
      dlcList.innerHTML = report.dlcs
        .map(
          (d) => `<div class="audit-row">
            <div>
              <div style="font-weight:500;color:var(--fg-primary);">${escapeHtml(d.name)}</div>
              <div style="font-size:11px;color:var(--fg-muted);">${escapeHtml(d.detail)}</div>
            </div>
            <div>${badgeHtml(d.status)}</div>
            <div class="tree-cell-size">${d.local_bytes ? humanBytes(d.local_bytes) : "—"}</div>
            <div>
              ${d.status !== "downloaded" ? `<button class="btn btn-sm" data-audit-sync="${escapeHtml(d.name)}">Sync Missing</button>` : '<span style="font-size:11px;color:var(--fg-muted);">Complete</span>'}
            </div>
          </div>`
        )
        .join("");
    }

    const partList = $("auditPartList");
    $("btnCleanAllParts").disabled = pCount === 0;
    if (pCount === 0) {
      partList.innerHTML = '<div class="insp-empty">No .part files found</div>';
    } else {
      partList.innerHTML = report.part_files
        .map(
          (p) => `<div class="part-row">
            <div class="insp-name" title="${escapeHtml(p.rel_path)}">${escapeHtml(p.rel_path)}</div>
            <div class="tree-cell-size">${humanBytes(p.bytes)}</div>
            <button class="btn btn-sm btn-danger" data-del-part="${escapeHtml(p.rel_path)}">Delete</button>
          </div>`
        )
        .join("");
    }

    const issueList = $("auditIssueList");
    $("auditIssueCount").textContent = String(iCount);
    if (iCount === 0) {
      issueList.innerHTML = '<div class="insp-empty">No incomplete chart folders detected</div>';
    } else {
      issueList.innerHTML = report.chart_issues
        .map(
          (w) => `<div class="part-row">
            <div class="insp-name" title="${escapeHtml(w.rel_dir)}">${escapeHtml(w.rel_dir)}</div>
            <div style="font-size:11px;color:var(--badge-warn-fg);grid-column:span 2;">${escapeHtml(w.issue)}</div>
          </div>`
        )
        .join("");
    }
  }

  // ---- View 6: Transfer Queue & Mini-Bar ----
  function renderQueueState(qs) {
    state.queueState = qs;
    const queued = qs.queued || [];
    const history = qs.history || [];
    const activeCount = (qs.active ? 1 : 0) + queued.length;
    $("navBadgeQueue").textContent = activeCount > 0 ? String(activeCount) : "";
    $("btnClearQueue").disabled = queued.length === 0;
    $("queueCountLabel").textContent = `${queued.length} queued`;
    $("historyCountLabel").textContent = `${history.length} job${history.length === 1 ? "" : "s"}`;

    if (qs.active) {
      $("xferCardTitle").textContent = `Active: ${qs.active.label}`;
      $("xferViewSub").textContent = `${queued.length} queued`;
    } else if (!state.transferRunning) {
      $("xferCardTitle").textContent = "Active Transfer";
      $("xferViewSub").textContent = "Idle";
    }

    const qEl = $("queueList");
    if (queued.length === 0) {
      qEl.innerHTML = '<div class="insp-empty">Queue is empty</div>';
    } else {
      qEl.innerHTML = queued
        .map(
          (j) => `<div class="queue-row">
            <div>
              <div style="font-weight:500;">${escapeHtml(j.label)}</div>
              <div style="font-size:11px;color:var(--fg-muted);font-family:var(--font-mono);">${j.missing_only ? "missing-only · " : ""}${escapeHtml(j.file_filter)} · ${escapeHtml(j.path_mode)}${j.make_zip ? " · zip" : ""}</div>
            </div>
            <span class="badge badge-partial">QUEUED</span>
            <button class="btn btn-sm" data-rm-job="${j.id}">Remove</button>
          </div>`
        )
        .join("");
    }

    const hEl = $("historyList");
    if (history.length === 0) {
      hEl.innerHTML = '<div class="insp-empty">No completed transfers this session</div>';
    } else {
      hEl.innerHTML = history
        .map(
          (h) => `<div class="queue-row">
            <div>
              <div style="font-weight:500;">${escapeHtml(h.label)}</div>
              <div style="font-size:11px;color:var(--fg-muted);font-family:var(--font-mono);">${h.files_done} saved · ${h.files_skipped} skipped · ${h.files_failed} failed · ${humanBytes(h.bytes_done)} in ${humanDuration(h.elapsed)}</div>
            </div>
            <span class="badge badge-${escapeHtml(h.status)}">${escapeHtml(h.status.toUpperCase())}</span>
            <div style="display:flex;gap:6px;">
              ${h.can_retry ? `<button class="btn btn-sm btn-danger" data-retry-job="${h.id}">Retry Failed</button>` : ""}
              ${h.zip_path ? `<button class="btn btn-sm" data-open-zip="${escapeHtml(h.zip_path)}">Reveal ZIP</button>` : ""}
              <button class="btn btn-sm" data-open-dir="${escapeHtml(h.output_dir)}">Open Folder</button>
            </div>
          </div>`
        )
        .join("");
    }
  }

  // ---- Incoming Events from Rust ----
  window.__onStashEvent = function (ev) {
    if (!ev || !ev.type) return;

    applyIncomingEventToState(state, ev);

    switch (ev.type) {
      case "init": {
        state.signedInEmail = ev.signed_in_email || "";
        applyConfigToUi(ev.config || {});
        if (!(ev.config && ev.config.api_url)) {
          switchView("settings");
        }
        appendLog("info", `DJMAX Stash ${ev.version || ""} ready`);
        if (ev.config && ev.config.source_path) {
          appendLog("dim", `Config loaded from ${ev.config.source_path}`);
        }
        renderActionsFooter();
        renderInspectorPane();
        break;
      }

      case "config_updated": {
        if (ev.config) applyConfigToUi(ev.config);
        break;
      }

      case "cache_stats": {
        const el = $("cacheStatsText");
        if (el) {
          const totalBytes = (ev.asset_bytes || 0) + (ev.sheet_bytes || 0);
          el.textContent = `${ev.asset_files || 0} cached files · ${humanBytes(totalBytes)} (${ev.cache_dir || ""})`;
        }
        break;
      }

      case "busy": {
        state.scanBusy = Boolean(ev.scan_busy);
        state.transferRunning = Boolean(ev.transfer_running);
        const anyBusy = Boolean(ev.busy);
        $("btnCancel").disabled = !anyBusy;
        $("btnXferCancel").disabled = !state.transferRunning;
        $("btnRefresh").disabled = state.scanBusy;
        break;
      }

      case "status": {
        setConnStatus(ev.state, ev.text);
        break;
      }

      case "log": {
        appendLog(ev.level || "info", ev.msg || "");
        break;
      }

      case "toast": {
        showToast(ev.msg || "");
        break;
      }

      case "access_signed_in": {
        if (!ev.ok) {
          setConnStatus("err", "Sign-in failed");
          appendLog("error", "Cloudflare Access sign-in failed: " + (ev.error || ""));
          showToast(ev.error || "Sign-in failed");
          return;
        }
        state.signedInEmail = ev.email || "invited user";
        syncAuthUi();
        showToast(`Signed in as ${state.signedInEmail}`);
        break;
      }

      case "layout_detected": {
        if (ev.ok) {
          $("inpRootPrefix").value = ev.root_prefix || "";
          $("inpDlcDir").value = ev.dlc_dir || "";
          $("inpSongDir").value = ev.song_dir || "Songs";
          if (state.config) {
            state.config.root_prefix = ev.root_prefix || "";
            state.config.dlc_dir = ev.dlc_dir || "";
            state.config.song_dir = ev.song_dir || "Songs";
          }
          showToast("Bucket layout detected and saved.");
        } else {
          showToast("Could not detect layout automatically.");
        }
        break;
      }

      case "scan_reset": {
        renderTree();
        renderCatalog();
        renderSheet();
        renderGears();
        renderInspectorPane();
        updateBreadcrumbs(null);
        updateSelectionSummary();
        break;
      }

      case "assets_meta_loaded": {
        renderTree();
        if (state.activeView === "catalog") renderCatalog();
        break;
      }

      case "dlc_added": {
        renderTree();
        break;
      }

      case "scan_done": {
        syncAuthUi();
        refreshCatalogDlcSelect();
        renderTree();
        renderInspectorPane();
        if (state.activeView === "sheet" && !state.sheetWorkbook && !state.sheetLoading) {
          state.sheetLoading = true;
          post({ cmd: "load_sheet", force: false });
        } else if (state.activeView === "gears" && state.gearsEntries.length === 0 && !state.gearsLoading) {
          state.gearsLoading = true;
          post({ cmd: "load_gears_assets", force: false });
        }
        break;
      }

      case "songs_loaded": {
        renderTree();
        refreshCatalogDlcSelect();
        if (state.activeView === "catalog") renderCatalog();
        updateSelectionSummary();
        if (state.pendingCatalogJump) {
          const t = state.pendingCatalogJump;
          if (t.matchedDlc && t.matchedDlc === ev.dlc_name) {
            executeCatalogJump(t);
          }
        }
        break;
      }

      case "catalog_progress": {
        state.catalogLoading = true;
        $("btnLoadAllSongs").disabled = true;
        $("btnLoadAllSongs").textContent = `Indexing ${ev.loaded}/${ev.total}...`;
        if (state.activeView === "catalog") renderCatalog();
        break;
      }

      case "catalog_ready": {
        state.catalogLoading = false;
        $("btnLoadAllSongs").disabled = false;
        $("btnLoadAllSongs").textContent = "Index All DLC Songs";
        refreshCatalogDlcSelect();
        renderCatalog();
        if (state.pendingCatalogJump) {
          executeCatalogJump(state.pendingCatalogJump);
        }
        break;
      }

      case "sheet_loaded":
      case "sheet_error": {
        renderSheet();
        break;
      }

      case "song_popup_loaded": {
        renderModal();
        break;
      }

      case "gears_assets_loaded": {
        renderGears();
        break;
      }

      case "folder_children_loaded": {
        state.folderChildren.set(ev.prefix, {
          loaded: true,
          loading: false,
          open: true,
          folders: ev.folders || [],
          files: ev.files || [],
        });
        renderTree();
        break;
      }

      case "size_updated": {
        state.sizesBytes.set(ev.prefix, Number(ev.bytes || 0));
        state.sizes.set(ev.prefix, humanBytes(ev.bytes));
        renderTree();
        break;
      }

      case "inspector_loaded": {
        renderInspectorPane();
        updateSelectionSummary();
        break;
      }

      case "output_dir_updated": {
        $("inpOutputDir").value = ev.output_dir || "";
        $("inpSettingsOutput").value = ev.output_dir || "";
        if (state.config) state.config.output_dir = ev.output_dir || "";
        break;
      }

      case "local_status_refreshed": {
        renderTree();
        if (state.activeView === "catalog") renderCatalog();
        if (state.activeView === "gears") {
          post({ cmd: "load_gears_assets", force: true });
        }
        if (state.inspector.active && state.inspector.kind === "song" && state.inspector.song) {
          post({
            cmd: "inspect_node",
            kind: "song",
            dlc_name: state.inspector.song.dlc,
            prefix: state.inspector.song.prefix,
            song_title: state.inspector.song.title,
          });
        } else if (state.inspector.active && state.inspector.kind === "gear" && state.inspector.gear) {
          post({
            cmd: "inspect_gear",
            gear_id: state.inspector.gear.id,
            category: state.inspector.gear.category,
            display_name: state.inspector.gear.display_name,
            accent_color: state.inspector.gear.accent_color,
            prefix: state.inspector.gear.prefix,
          });
        }
        break;
      }

      case "local_audit_loaded": {
        renderLocalAudit(ev.report);
        break;
      }

      case "queue_state": {
        renderQueueState(ev);
        break;
      }

      case "xfer_plan": {
        for (const b of [$("xferBar"), $("miniBar")]) {
          b.className = "progress-fill";
          b.style.width = "0%";
        }
        $("miniHeadline").textContent = ev.headline || "Preparing...";
        $("miniMetrics").textContent = ev.detail || "";
        $("xferCardMeta").textContent = "Scanning";
        $("xferCardDetail").textContent = ev.detail || "Resolving remote files...";
        $("activeWorkers").innerHTML = "";
        break;
      }

      case "xfer_progress": {
        const st = ev.stats;
        const pct =
          st.bytes_total > 0
            ? Math.min(100, (100 * st.bytes_done) / st.bytes_total)
            : st.files_total > 0
              ? Math.min(100, (100 * (st.files_done + st.files_skipped)) / st.files_total)
              : 0;
        for (const b of [$("xferBar"), $("miniBar")]) {
          b.className = "progress-fill";
          b.style.width = pct.toFixed(1) + "%";
        }
        const head = `Downloading ${st.files_done + st.files_skipped}/${st.files_total}`;
        const metrics = `${humanBytes(st.bytes_done)} / ${humanBytes(st.bytes_total)} (${pct.toFixed(1)}%) · ${humanBytes(st.speed_bps)}/s · ETA ${humanDuration(st.eta_seconds)}`;
        $("miniHeadline").textContent = head;
        $("miniMetrics").textContent = metrics;
        $("xferCardMeta").textContent = `${pct.toFixed(1)}% · ${humanBytes(st.speed_bps)}/s`;
        $("xferCardDetail").textContent = `${metrics} · Elapsed ${humanDuration(st.elapsed)} · ${st.files_failed} failed`;

        const chips = (st.current || []).slice(0, 8).map(
          (name) => `<span class="worker-chip">${escapeHtml(name)}</span>`
        );
        if ((st.current || []).length > 8) {
          chips.push(`<span class="worker-chip">+${st.current.length - 8} more</span>`);
        }
        $("activeWorkers").innerHTML = chips.join("");
        break;
      }

      case "xfer_done": {
        const r = ev.result;
        const preSkipped = ev.pre_skipped || 0;
        const cls = "progress-fill " + (r.errors && r.errors.length ? "err" : r.cancelled ? "" : "done");
        for (const b of [$("xferBar"), $("miniBar")]) {
          if (!r.cancelled) b.style.width = "100%";
          b.className = cls;
        }
        const headline = r.cancelled
          ? "Cancelled"
          : r.errors && r.errors.length
            ? "Finished with errors"
            : "Complete";
        const summary = `${r.files_done} saved, ${r.files_skipped + preSkipped} skipped, ${r.files_failed} failed · ${humanBytes(r.bytes_done)} in ${humanDuration(r.elapsed)}`;
        $("miniHeadline").textContent = headline;
        $("miniMetrics").textContent = summary;
        $("xferCardMeta").textContent = headline;
        $("xferCardDetail").textContent = r.zip_path ? `${summary} · ZIP: ${r.zip_path}` : summary;
        $("activeWorkers").innerHTML = "";
        showToast(`${headline} — ${r.files_done} downloaded`);
        break;
      }
    }
  };

  // ---- DOM Wiring ----
  document.addEventListener("DOMContentLoaded", () => {
    syncRightPaneVisibility();
    renderInspectorPane();

    // Sidebar Navigation
    $("btnToggleRail").addEventListener("click", () => {
      $("navRail").classList.toggle("collapsed");
    });

    document.querySelectorAll(".nav-item").forEach((btn) => {
      btn.addEventListener("click", () => switchView(btn.dataset.view));
    });

    $("connPill").addEventListener("click", () => switchView("settings"));
    $("btnMiniProgress").addEventListener("click", () => switchView("transfers"));

    // Topbar Quick Controls
    $("btnQuickMissingOnly").addEventListener("click", () => {
      const next = !$("optMissingOnly").checked;
      $("optMissingOnly").checked = next;
      post(collectSettingsPayload(true));
      showToast(next ? "Missing Only enabled" : "Missing Only disabled");
    });

    $("btnSignIn").addEventListener("click", () => {
      post({ cmd: "sign_in", api_url: $("inpApiUrl").value.trim() });
    });
    $("btnSettingsSignIn").addEventListener("click", () => {
      post({ cmd: "sign_in", api_url: $("inpApiUrl").value.trim() });
    });

    $("btnRefresh").addEventListener("click", () => {
      post({
        cmd: "connect",
        api_url: $("inpApiUrl").value.trim(),
        token: $("inpToken").value.trim(),
        root_prefix: $("inpRootPrefix").value.trim(),
        dlc_dir: $("inpDlcDir").value.trim(),
        song_dir: $("inpSongDir").value.trim(),
        output_dir: $("inpOutputDir").value.trim(),
      });
    });

    // Global Search + Status Pills
    $("searchInput").addEventListener("input", (e) => {
      state.filterText = e.target.value;
      $("searchClear").classList.toggle("visible", state.filterText.length > 0);
      renderTree();
      if (state.activeView === "catalog") renderCatalog();
      if (state.activeView === "sheet") renderSheet();
      if (state.activeView === "gears") renderGears();
    });

    $("searchClear").addEventListener("click", () => {
      $("searchInput").value = "";
      state.filterText = "";
      $("searchClear").classList.remove("visible");
      renderTree();
      if (state.activeView === "catalog") renderCatalog();
      if (state.activeView === "sheet") renderSheet();
      if (state.activeView === "gears") renderGears();
      $("searchInput").focus();
    });

    document.querySelectorAll(".filter-pill").forEach((btn) => {
      btn.addEventListener("click", () => {
        document.querySelectorAll(".filter-pill").forEach((b) => b.classList.remove("active"));
        btn.classList.add("active");
        state.statusFilter = btn.dataset.filter;
        renderTree();
        if (state.activeView === "catalog") renderCatalog();
        if (state.activeView === "gears") renderGears();
      });
    });

    // Breadcrumbs & Back/Forward/Up
    $("breadcrumbs").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-crumb]");
      if (!btn) return;
      navigateToNodeId(btn.dataset.crumb);
    });

    $("btnNavBack").addEventListener("click", () => {
      if (state.navPos > 0) {
        state.navPos--;
        navigateToNodeId(state.navHistory[state.navPos]);
      }
    });
    $("btnNavFwd").addEventListener("click", () => {
      if (state.navPos < state.navHistory.length - 1) {
        state.navPos++;
        navigateToNodeId(state.navHistory[state.navPos]);
      }
    });
    $("btnNavUp").addEventListener("click", () => {
      const row = state.visibleRows.find((r) => r.id === state.focusedId);
      if (row && row.parentId) {
        pushNavHistory(row.parentId);
        navigateToNodeId(row.parentId);
      }
    });

    $("selTreeSort").addEventListener("change", (e) => {
      state.treeSort = e.target.value;
      renderTree();
    });

    // Tree Actions (Strict Click-Only Inspector)
    $("btnSelectVisible").addEventListener("click", () => {
      for (const r of state.visibleRows) {
        if (r.kind === "dlc" || r.kind === "song" || r.kind === "folder") {
          state.checked.add(r.id);
        }
      }
      renderTree();
      updateSelectionSummary();
    });

    $("btnClearChecks").addEventListener("click", () => {
      state.checked.clear();
      renderTree();
      updateSelectionSummary();
    });

    $("btnCollapseAll").addEventListener("click", () => {
      for (const dlc of state.dlcs) {
        dlc.open = false;
        dlc.songsOpen = false;
      }
      for (const fc of state.folderChildren.values()) fc.open = false;
      renderTree();
    });

    $("treeRows").addEventListener("click", (e) => {
      const rowEl = e.target.closest(".tree-row");
      if (!rowEl) return;
      const row = state.visibleRows[parseInt(rowEl.dataset.idx, 10)];
      if (!row) return;

      if (e.target.closest('[data-action="check"]')) {
        toggleRowCheck(row);
        return;
      }
      if (e.target.closest('[data-action="expand"]')) {
        toggleExpandRow(row);
        return;
      }

      // ONLY clicking [data-role="song-name"] inspects a song; clicking DLC label previews the DLC without inspect_node IPC
      if (canInspectClickTarget(e.target) && row.kind === "song" && row.song) {
        focusRow(row, true);
        inspectSong(row.song, row.dlc);
        return;
      }
      if (
        row.kind === "dlc" &&
        row.dlc &&
        !e.target.closest(".badge") &&
        e.target.closest(".node-label")
      ) {
        focusRow(row, true);
        inspectDlcPreview(row.dlc);
        return;
      }

      // Clicking row background, DLC row, Songs container, folder row, or badge only updates focus
      focusRow(row, true);
    });

    $("treeRows").addEventListener("dblclick", (e) => {
      if (
        e.target.closest('[data-action="check"]') ||
        e.target.closest('[data-action="expand"]') ||
        e.target.closest('[data-role="song-name"]')
      ) {
        return;
      }
      const rowEl = e.target.closest(".tree-row");
      if (!rowEl) return;
      const row = state.visibleRows[parseInt(rowEl.dataset.idx, 10)];
      if (row && row.hasChildren) toggleExpandRow(row);
    });

    $("treeRows").addEventListener("contextmenu", (e) => {
      const rowEl = e.target.closest(".tree-row");
      if (!rowEl) return;
      e.preventDefault();
      const row = state.visibleRows[parseInt(rowEl.dataset.idx, 10)];
      if (!row) return;
      focusRow(row, false);
      openContextMenu(e.clientX, e.clientY, row);
    });

    $("treeScroll").addEventListener("keydown", (e) => {
      if (!state.visibleRows.length) return;
      let curIdx = state.visibleRows.findIndex((r) => r.id === state.focusedId);
      if (curIdx < 0) curIdx = 0;

      if (e.key === "ArrowDown") {
        e.preventDefault();
        // Keyboard navigation NEVER populates the right-hand contents pane!
        focusRow(state.visibleRows[Math.min(state.visibleRows.length - 1, curIdx + 1)], true);
        const el = document.querySelector(".tree-row.focused");
        if (el) el.scrollIntoView({ block: "nearest" });
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        focusRow(state.visibleRows[Math.max(0, curIdx - 1)], true);
        const el = document.querySelector(".tree-row.focused");
        if (el) el.scrollIntoView({ block: "nearest" });
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        const row = state.visibleRows[curIdx];
        if (row && row.hasChildren && !row.open) toggleExpandRow(row);
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        const row = state.visibleRows[curIdx];
        if (row && row.hasChildren && row.open) toggleExpandRow(row);
      } else if (e.key === " ") {
        e.preventDefault();
        const row = state.visibleRows[curIdx];
        if (row) toggleRowCheck(row);
      }
    });

    // Shared Right-Hand Contents Pane Interactions (file checks, open local, preview player)
    $("inspectorPane").addEventListener("click", (e) => {
      const revealBtn = e.target.closest("#btnRevealLocal");
      if (revealBtn) {
        post({ cmd: "open_path", rel_path: state.inspector.relPath || "" });
        return;
      }

      const dlFilesBtn = e.target.closest("#btnDownloadInspFiles");
      if (dlFilesBtn) {
        const picked = Array.from(state.inspector.checkedFiles)
          .map((i) => state.inspector.files[i])
          .filter(Boolean);
        if (!picked.length) return;
        post({
          cmd: "start_download",
          action: "files",
          dlc_names: [],
          songs: [],
          prefixes: [],
          files: picked,
          output_dir: $("inpOutputDir").value.trim(),
          workers: parseInt($("selWorkers").value, 10) || 6,
        });
        return;
      }

      const themeNav = e.target.closest("[data-theme-dir]");
      if (themeNav) {
        const dir = Number(themeNav.dataset.themeDir) || 1;
        themeSimSwitchMode(themeSimState.modeIndex + dir, dir);
        return;
      }

      const themeModeBtn = e.target.closest("[data-theme-mode-idx]");
      if (themeModeBtn) {
        const idx = Number(themeModeBtn.dataset.themeModeIdx);
        const dir = idx >= themeSimState.modeIndex ? 1 : -1;
        themeSimSwitchMode(idx, dir);
        return;
      }

      const themeVarBtn = e.target.closest("[data-theme-variant]");
      if (themeVarBtn) {
        themeSimSwitchVariant(Number(themeVarBtn.dataset.themeVariant) || 1);
        return;
      }

      const themeKeySfx = e.target.closest("[data-theme-keysfx]");
      if (themeKeySfx) {
        themeSimPlayVocal([`audio/se_${themeKeySfx.dataset.themeKeysfx}.ogg`]);
        return;
      }

      if (e.target.closest("#btnThemeSimOut")) {
        themeSimPlayOut();
        return;
      }

      if (e.target.closest("#btnThemeSimFull")) {
        const stg = document.querySelector(".theme-sim-stage");
        if (stg) {
          if (document.fullscreenElement) {
            document.exitFullscreen().catch(() => {});
          } else if (stg.requestFullscreen) {
            stg.requestFullscreen().catch(() => {});
          }
        }
        return;
      }

      if (e.target.closest("#btnThemeSimMute")) {
        themeSimState.muted = !themeSimState.muted;
        const b = $("btnThemeSimMute");
        if (b) b.textContent = themeSimState.muted ? "🔇 Muted" : "🔊 Audio";
        if (themeSimState.muted) {
          stopThemeSimAudio();
        } else if (themeSimState.modes.length) {
          const m = themeSimState.modes[themeSimState.modeIndex];
          themeSimStartBgm(m);
          themeSimStartModeLoopAudio(m);
        }
        return;
      }

      const animClipBtn = e.target.closest("[data-anim-clip]");
      if (animClipBtn) {
        const img = $("inspAnimImg");
        if (img) img.src = animClipBtn.dataset.animClip;
        animClipBtn
          .parentElement.querySelectorAll("[data-anim-clip]")
          .forEach((b) => b.classList.toggle("btn-accent", b === animClipBtn));
        return;
      }

      const videoClipBtn = e.target.closest("[data-video-clip]");
      if (videoClipBtn) {
        const vid = $("inspModeVideo");
        if (vid) {
          vid.src = videoClipBtn.dataset.videoClip;
          vid.play().catch(() => {});
        }
        videoClipBtn
          .parentElement.querySelectorAll("[data-video-clip]")
          .forEach((b) => b.classList.toggle("btn-accent", b === videoClipBtn));
        return;
      }

      const chk = e.target.closest("[data-insp-check]");
      if (chk) {
        const idx = parseInt(chk.dataset.inspCheck, 10);
        if (state.inspector.checkedFiles.has(idx)) {
          state.inspector.checkedFiles.delete(idx);
        } else {
          state.inspector.checkedFiles.add(idx);
        }
        renderInspectorPane();
        return;
      }

      // Action footer buttons (delegated so Song/Gear layouts swap cleanly)
      const actBtn = e.target.closest("#actionsGrid button");
      if (actBtn) {
        switch (actBtn.id) {
          case "actSongs":
            triggerDownload("songs");
            break;
          case "actSyncMissing":
            triggerDownload("songs", true);
            break;
          case "actSongsMv":
            triggerDownload("songs_mv");
            break;
          case "actPreview":
            triggerDownload("preview");
            break;
          case "actAssets":
            triggerDownload("assets");
            break;
          case "actDlc":
            triggerDownload("dlc");
            break;
          case "actGearPack": {
            const pfx =
              state.gearsChecked.size > 0
                ? Array.from(state.gearsChecked)
                : state.inspector.kind === "gear" && state.inspector.prefix
                  ? [state.inspector.prefix]
                  : [];
            triggerDownload("gear", null, { dlcNames: [], songs: [], prefixes: pfx });
            break;
          }
          case "actGearSyncMissing": {
            const pfx =
              state.gearsChecked.size > 0
                ? Array.from(state.gearsChecked)
                : state.inspector.kind === "gear" && state.inspector.prefix
                  ? [state.inspector.prefix]
                  : [];
            triggerDownload("gear", true, { dlcNames: [], songs: [], prefixes: pfx });
            break;
          }
          case "actGearCategory":
            $("btnGearsDownloadCategory").click();
            break;
          case "actGearChecked":
            $("btnGearsDownloadChecked").click();
            break;
        }
      }
    });

    // Global Preview Media Player Delegation (Inspector & Sheet Modal)
    document.addEventListener("click", (e) => {
      const modeBtn = e.target.closest("[data-player-mode]");
      if (modeBtn && !modeBtn.disabled) {
        const box = modeBtn.closest("[data-player-scope]");
        if (!box) return;
        const scope = box.dataset.playerScope;
        const nextMode = modeBtn.dataset.playerMode;
        box.dataset.mode = nextMode;
        box.querySelectorAll("[data-player-mode]").forEach((b) =>
          b.classList.toggle("active", b.dataset.playerMode === nextMode)
        );
        if (scope === "modal") state.modal.mediaMode = nextMode;
        const stage = box.querySelector(".preview-video-stage");
        if (stage && nextMode !== "webm") stage.style.display = "none";
        togglePlayMedia(
          scope,
          box.dataset.songKey,
          nextMode,
          box.dataset.ogg,
          box.dataset.webm
        );
        return;
      }

      const playBtn = e.target.closest("[data-player-play]");
      if (playBtn && !playBtn.disabled) {
        const box = playBtn.closest("[data-player-scope]");
        if (!box) return;
        togglePlayMedia(
          box.dataset.playerScope,
          box.dataset.songKey,
          box.dataset.mode || "ogg",
          box.dataset.ogg,
          box.dataset.webm
        );
        return;
      }

      const seekBar = e.target.closest("[data-player-seek]");
      if (seekBar) {
        const box = seekBar.closest("[data-player-scope]");
        if (!box || state.player.scope !== box.dataset.playerScope) return;
        const rect = seekBar.getBoundingClientRect();
        const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
        const vid = box.querySelector("video");
        if (activeAudioEl && activeAudioEl.duration) {
          activeAudioEl.currentTime = ratio * activeAudioEl.duration;
          if (vid && vid.duration) vid.currentTime = (ratio * activeAudioEl.duration) % vid.duration;
        } else if (vid && vid.duration) {
          vid.currentTime = ratio * vid.duration;
        }
      }
    });

    $("btnBrowseDir").addEventListener("click", () => post({ cmd: "pick_output_dir" }));
    $("btnSettingsBrowse").addEventListener("click", () => post({ cmd: "pick_output_dir" }));
    $("btnOpenDir").addEventListener("click", () => post({ cmd: "open_path", rel_path: "" }));
    $("btnSettingsOpenDir").addEventListener("click", () => post({ cmd: "open_path", rel_path: "" }));

    $("inpOutputDir").addEventListener("change", () => {
      const val = $("inpOutputDir").value.trim();
      $("inpSettingsOutput").value = val;
      post({ cmd: "set_output_dir", output_dir: val });
    });
    $("selWorkers").addEventListener("change", () => {
      $("selSettingsWorkers").value = $("selWorkers").value;
      post(collectSettingsPayload(true));
    });

    // View 2: Songs Catalog Wiring
    $("btnLoadAllSongs").addEventListener("click", () => post({ cmd: "load_all_songs" }));
    $("selCatDlc").addEventListener("change", (e) => {
      state.catalogDlcFilter = e.target.value;
      renderCatalog();
    });
    $("btnCatGrid").addEventListener("click", () => {
      state.catalogMode = "grid";
      $("btnCatGrid").classList.add("active");
      $("btnCatCompact").classList.remove("active");
      renderCatalog();
    });
    $("btnCatCompact").addEventListener("click", () => {
      state.catalogMode = "compact";
      $("btnCatCompact").classList.add("active");
      $("btnCatGrid").classList.remove("active");
      renderCatalog();
    });

    $("btnCatClear").addEventListener("click", () => {
      state.catalogChecked.clear();
      renderCatalog();
      updateSelectionSummary();
    });

    $("catBody").addEventListener("click", (e) => {
      const sortBtn = e.target.closest("[data-catsort]");
      if (sortBtn) {
        const k = sortBtn.dataset.catsort;
        if (state.catalogSortKey === k) state.catalogSortAsc = !state.catalogSortAsc;
        else {
          state.catalogSortKey = k;
          state.catalogSortAsc = true;
        }
        renderCatalog();
        return;
      }

      if (e.target.closest("#catSelectAllChk")) {
        const allOn =
          state.catalogVisibleSongs.length > 0 &&
          state.catalogVisibleSongs.every((s) => state.catalogChecked.has(s.id));
        if (allOn) {
          for (const s of state.catalogVisibleSongs) state.catalogChecked.delete(s.id);
        } else {
          for (const s of state.catalogVisibleSongs) state.catalogChecked.add(s.id);
        }
        renderCatalog();
        updateSelectionSummary();
        return;
      }

      const chk = e.target.closest("[data-cat-chk]");
      if (chk) {
        const song = state.catalogVisibleSongs[parseInt(chk.dataset.catChk, 10)];
        if (!song) return;
        if (state.catalogChecked.has(song.id)) state.catalogChecked.delete(song.id);
        else state.catalogChecked.add(song.id);
        renderCatalog();
        updateSelectionSummary();
        return;
      }

      const prevBtn = e.target.closest('[data-role="song-preview"]');
      if (prevBtn && !prevBtn.disabled) {
        const song = state.catalogVisibleSongs[parseInt(prevBtn.dataset.catIdx, 10)];
        if (!song) return;
        const m = resolveSongPreviewMedia(song, state.previewIndex);
        togglePlayMedia("catalog", song.id, m.oggKey ? "ogg" : "webm", m.oggKey, m.webmKey);
        return;
      }

      // Strict click-only: ONLY clicking [data-role="song-name"] inspects into right-hand contents pane!
      if (canInspectClickTarget(e.target)) {
        const btn = e.target.closest('[data-role="song-name"]');
        const song = btn && state.catalogVisibleSongs[parseInt(btn.dataset.catIdx, 10)];
        if (song) {
          inspectSong(song, state.dlcMap.get(song.dlc));
        }
      }
    });

    $("catBody").addEventListener("contextmenu", (e) => {
      const card = e.target.closest("[data-song-card-id]");
      if (!card) return;
      e.preventDefault();
      const sid = card.dataset.songCardId;
      let song = state.catalogVisibleSongs.find((s) => s.id === sid);
      if (!song) return;
      openContextMenu(e.clientX, e.clientY, {
        kind: "song",
        label: song.title,
        prefix: song.prefix,
        dlc: state.dlcMap.get(song.dlc),
        song,
      });
    });

    function catalogSelectedSongs() {
      const out = [];
      for (const dlc of state.dlcs) {
        for (const s of dlc.songs) {
          if (state.catalogChecked.has(s.id)) out.push(s);
        }
      }
      return out;
    }

    $("btnCatDownload").addEventListener("click", () => {
      const songs = catalogSelectedSongs();
      if (!songs.length) return showToast("Check at least one song in the catalog.");
      triggerDownload("songs", null, { dlcNames: [], songs, prefixes: [] });
    });
    $("btnCatDownloadMv").addEventListener("click", () => {
      const songs = catalogSelectedSongs();
      if (!songs.length) return showToast("Check at least one song in the catalog.");
      triggerDownload("songs_mv", null, { dlcNames: [], songs, prefixes: [] });
    });
    $("btnCatDownloadMissing").addEventListener("click", () => {
      const picked = catalogSelectedSongs();
      const songs = picked.length
        ? picked
        : state.catalogVisibleSongs.filter((s) => !s.local || s.local.status !== "downloaded");
      if (!songs.length) return showToast("No missing songs to sync.");
      triggerDownload("songs", true, { dlcNames: [], songs, prefixes: [] });
    });

    // View 3: Sheet Wiring
    $("btnSheetReload").addEventListener("click", () => {
      if (!state.connected) return showToast("Connect to stash first.");
      state.sheetLoading = true;
      post({ cmd: "load_sheet", force: true });
      renderSheet();
    });
    $("sheetDlcFilter").addEventListener("change", (e) => {
      state.sheetDlcFilter = e.target.value;
      renderSheet();
    });
    $("sheetR2Filter").addEventListener("change", (e) => {
      state.sheetR2Filter = e.target.value;
      renderSheet();
    });
    const applySheetPalette = (palette) => {
      const val = palette || "default";
      state.sheetPalette = val;
      const view = $("view-sheet");
      if (view) view.dataset.sheetPalette = val;
      const sel = $("sheetPaletteSelect");
      if (sel) sel.value = val;
      try {
        if (typeof localStorage !== "undefined") {
          localStorage.setItem("djmax_stash_sheet_palette", val);
        }
      } catch (_) {}
    };
    try {
      const savedPal =
        typeof localStorage !== "undefined" ? localStorage.getItem("djmax_stash_sheet_palette") : null;
      applySheetPalette(savedPal || state.sheetPalette);
    } catch (_) {
      applySheetPalette(state.sheetPalette);
    }
    if ($("sheetPaletteSelect")) {
      $("sheetPaletteSelect").addEventListener("change", (e) => {
        applySheetPalette(e.target.value);
      });
    }
    $("sheetTabs").addEventListener("click", (e) => {
      const tabBtn = e.target.closest("[data-sheet-tab]");
      if (!tabBtn) return;
      state.activeSheetTab = tabBtn.dataset.sheetTab;
      state.sheetDlcFilter = "";
      $("sheetDlcFilter").value = "";
      renderSheet();
    });
    $("sheetTableHead").addEventListener("click", (e) => {
      const th = e.target.closest("[data-sheetsort]");
      if (!th) return;
      const k = th.dataset.sheetsort;
      if (state.sheetSortKey === k) state.sheetSortAsc = !state.sheetSortAsc;
      else {
        state.sheetSortKey = k;
        state.sheetSortAsc = true;
      }
      renderSheet();
    });
    $("sheetTableBody").addEventListener("click", (e) => {
      const modalBtn = e.target.closest("[data-open-modal]");
      if (modalBtn) {
        openSheetModalForRow(parseInt(modalBtn.dataset.openModal, 10));
        return;
      }
      const jumpBtn = e.target.closest("[data-jump-catalog]");
      if (jumpBtn && !jumpBtn.disabled) {
        const { row } = findSheetRowByIndex(parseInt(jumpBtn.dataset.jumpCatalog, 10));
        if (!row) return;
        const target = {
          songId: row.song_id,
          matchedSongId: row.matched_song_id,
          matchedDlc: row.matched_dlc,
        };
        const allLoaded =
          state.dlcs.length > 0 && state.dlcs.every((d) => d.songsLoaded);
        const dlcLoaded =
          target.matchedDlc &&
          state.dlcMap.get(target.matchedDlc) &&
          state.dlcMap.get(target.matchedDlc).songsLoaded;
        if (allLoaded || dlcLoaded) {
          executeCatalogJump(target);
        } else {
          state.pendingCatalogJump = target;
          showToast("Indexing songs to open in Catalog...");
          post({ cmd: "load_all_songs" });
        }
      }
    });

    // Sheet Modal Wiring
    $("modalBtnClose").addEventListener("click", () => {
      stopActivePlayer(false);
      state.modal.open = false;
      renderModal();
    });
    $("sheetModal").addEventListener("click", (e) => {
      if (e.target === $("sheetModal")) {
        stopActivePlayer(false);
        state.modal.open = false;
        renderModal();
      }
    });
    $("modalBtnViewSongs").addEventListener("click", () => {
      const row = state.modal.row;
      const data = state.modal.popupData;
      if (!row) return;
      stopActivePlayer(false);
      state.modal.open = false;
      renderModal();
      const target = {
        songId: row.song_id,
        matchedSongId: (data && data.matched_song_id) || row.matched_song_id,
        matchedDlc: (data && data.matched_dlc) || row.matched_dlc,
      };
      const allLoaded =
        state.dlcs.length > 0 && state.dlcs.every((d) => d.songsLoaded);
      const dlcLoaded =
        target.matchedDlc &&
        state.dlcMap.get(target.matchedDlc) &&
        state.dlcMap.get(target.matchedDlc).songsLoaded;
      if (allLoaded || dlcLoaded) {
        executeCatalogJump(target);
      } else {
        state.pendingCatalogJump = target;
        showToast("Indexing songs to open in Catalog...");
        post({ cmd: "load_all_songs" });
      }
    });

    function buildModalSongTarget() {
      const data = state.modal.popupData;
      if (data && data.song) return data.song;
      const row = state.modal.row;
      if (!data || !data.matched_prefix) return null;
      return {
        dlc: data.matched_dlc || row.dlc,
        title: row.title_en || row.title_kr,
        prefix: data.matched_prefix,
        song_id_num: row.song_id,
      };
    }

    $("modalDlChart").addEventListener("click", () => {
      const s = buildModalSongTarget();
      if (s) triggerDownload("songs", null, { dlcNames: [], songs: [s], prefixes: [] });
    });
    $("modalDlMv").addEventListener("click", () => {
      const s = buildModalSongTarget();
      if (s) triggerDownload("songs_mv", null, { dlcNames: [], songs: [s], prefixes: [] });
    });
    $("modalDlPreview").addEventListener("click", () => {
      const s = buildModalSongTarget();
      if (s) triggerDownload("preview", null, { dlcNames: [], songs: [s], prefixes: [] });
    });

    // View 4: Gears & Assets Wiring
    $("btnGearsReload").addEventListener("click", () => {
      if (!state.connected) return showToast("Connect to stash first.");
      state.gearsLoading = true;
      post({ cmd: "load_gears_assets", force: true });
      renderGears();
    });
    $("btnGearsClear").addEventListener("click", () => {
      state.gearsChecked.clear();
      renderGears();
      updateSelectionSummary();
    });
    $("gearsTabsBar").addEventListener("click", (e) => {
      const tab = e.target.closest("[data-gcat]");
      if (!tab) return;
      state.gearsCategory = tab.dataset.gcat;
      renderGears();
    });
    $("gearsGrid").addEventListener("click", (e) => {
      const sfxBtn = e.target.closest("[data-sfx-play]");
      if (sfxBtn) {
        e.stopPropagation();
        const url = sfxBtn.dataset.sfxPlay;
        if (inlineSfxAudio && inlineSfxUrl === url && !inlineSfxAudio.paused) {
          try { inlineSfxAudio.pause(); } catch (_) {}
          inlineSfxAudio = null;
          inlineSfxUrl = "";
          renderGears();
          return;
        }
        if (inlineSfxAudio) {
          try { inlineSfxAudio.pause(); } catch (_) {}
        }
        try {
          const a = new Audio(url);
          inlineSfxAudio = a;
          inlineSfxUrl = url;
          a.onended = () => {
            if (inlineSfxUrl === url) {
              inlineSfxAudio = null;
              inlineSfxUrl = "";
              renderGears();
            }
          };
          a.play().catch(() => {});
        } catch (_) {}
        renderGears();
        return;
      }
      const chk = e.target.closest('[data-role="gear-check"]');
      if (chk) {
        const pfx = chk.dataset.gearPrefix;
        if (state.gearsChecked.has(pfx)) state.gearsChecked.delete(pfx);
        else state.gearsChecked.add(pfx);
        renderGears();
        updateSelectionSummary();
        return;
      }
      if (!canInspectClickTarget(e.target)) return;
      const card = e.target.closest('[data-role="gear-card"]');
      if (!card) return;
      const gear = state.gearsEntries.find((g) => g.prefix === card.dataset.gearPrefix);
      if (gear) inspectGearEntry(gear);
    });
    $("btnGearsDownloadChecked").addEventListener("click", () => {
      const prefixes = Array.from(state.gearsChecked);
      if (!prefixes.length) return showToast("Check at least one gear or asset pack.");
      triggerDownload("gear", null, { dlcNames: [], songs: [], prefixes });
    });
    $("btnGearsDownloadCategory").addEventListener("click", () => {
      const prefixes = (state.gearsEntries || [])
        .filter((g) => state.gearsCategory === "all" || g.category === state.gearsCategory)
        .map((g) => g.prefix);
      if (!prefixes.length) return showToast("No gear packs in this category.");
      triggerDownload("gear", null, { dlcNames: [], songs: [], prefixes });
    });

    // View 5: Local Audit Wiring
    $("btnLibRescan").addEventListener("click", () => post({ cmd: "run_local_audit" }));
    $("btnLibOpenDir").addEventListener("click", () => post({ cmd: "open_path", rel_path: "" }));
    $("btnCleanAllParts").addEventListener("click", () => {
      post({ cmd: "clean_part_files", rel_path: "" });
    });
    $("auditDlcList").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-audit-sync]");
      if (!btn) return;
      triggerDownload("dlc", true, { dlcNames: [btn.dataset.auditSync], songs: [], prefixes: [] });
    });
    $("auditPartList").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-del-part]");
      if (!btn) return;
      post({ cmd: "clean_part_files", rel_path: btn.dataset.delPart });
    });

    // View 6: Transfers & Queue Wiring
    $("btnClearQueue").addEventListener("click", () => post({ cmd: "clear_queue" }));
    $("btnXferCancel").addEventListener("click", () => post({ cmd: "cancel" }));
    $("btnCancel").addEventListener("click", () => post({ cmd: "cancel" }));

    $("queueList").addEventListener("click", (e) => {
      const rm = e.target.closest("[data-rm-job]");
      if (rm) post({ cmd: "remove_queued", job_id: parseInt(rm.dataset.rmJob, 10) });
    });
    $("historyList").addEventListener("click", (e) => {
      const retry = e.target.closest("[data-retry-job]");
      if (retry) {
        post({ cmd: "retry_failed", job_id: parseInt(retry.dataset.retryJob, 10) });
        return;
      }
      const zipBtn = e.target.closest("[data-open-zip]");
      if (zipBtn) {
        post({ cmd: "open_exact_file", abs_path: zipBtn.dataset.openZip });
        return;
      }
      const dirBtn = e.target.closest("[data-open-dir]");
      if (dirBtn) {
        post({ cmd: "open_exact_file", abs_path: dirBtn.dataset.openDir });
      }
    });
    $("selLogFilter").addEventListener("change", (e) => {
      state.logFilter = e.target.value;
      renderLogs();
    });
    $("btnClearLog").addEventListener("click", () => {
      state.logs = [];
      renderLogs();
    });

    // View 7: Settings Wiring
    $("inpApiUrl").addEventListener("input", syncAuthUi);
    $("selPathMode").addEventListener("change", updatePathModePreview);
    $("inpDlcDir").addEventListener("input", updatePathModePreview);
    $("inpSongDir").addEventListener("input", updatePathModePreview);

    $("selFileFilter").addEventListener("change", () => {
      $("rowIncludeExt").style.display = $("selFileFilter").value === "custom" ? "" : "none";
      post(collectSettingsPayload(true));
    });

    $("selBandwidth").addEventListener("change", () => {
      const v = $("selBandwidth").value;
      $("rowCustomBw").style.display = v === "custom" ? "" : "none";
      if (v !== "custom") {
        $("inpBandwidthKbps").value = v;
        post(collectSettingsPayload(true));
      }
    });

    for (const id of [
      "selPathMode",
      "optMissingOnly",
      "optMakeZip",
      "optVerifyMd5",
      "optResume",
      "optOverwrite",
      "optOpenAfter",
      "selSettingsWorkers",
      "selDensity",
      "selDefaultSort",
      "optAssetCache",
      "selAssetCacheLimit",
      "inpExcludeExt",
      "inpIncludeExt",
      "inpBandwidthKbps",
    ]) {
      $(id).addEventListener("change", () => {
        if (id === "selSettingsWorkers") $("selWorkers").value = $("selSettingsWorkers").value;
        post(collectSettingsPayload(true));
      });
    }

    if ($("btnCollapseInspector")) {
      $("btnCollapseInspector").addEventListener("click", () => {
        state.rightPaneCollapsed = true;
        syncRightPaneVisibility();
      });
    }
    if ($("btnExpandInspector")) {
      $("btnExpandInspector").addEventListener("click", () => {
        state.rightPaneCollapsed = false;
        syncRightPaneVisibility();
      });
    }

    if ($("btnClearAssetCache")) {
      $("btnClearAssetCache").addEventListener("click", () => post({ cmd: "clear_cache" }));
    }

    $("btnSettingsSave").addEventListener("click", () => post(collectSettingsPayload(false)));
    $("btnSettingsDetect").addEventListener("click", () => {
      post({
        cmd: "detect_layout",
        api_url: $("inpApiUrl").value.trim(),
        token: $("inpToken").value.trim(),
      });
    });
    $("btnSettingsConnect").addEventListener("click", () => {
      post({
        ...collectSettingsPayload(true),
        cmd: "connect",
      });
      switchView("browse");
    });

    // Context Menu
    function openContextMenu(x, y, row) {
      state.ctxTarget = row;
      const menu = $("ctxMenu");
      menu.classList.add("open");
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      menu.style.left = Math.min(x, vw - 220) + "px";
      menu.style.top = Math.min(y, vh - 220) + "px";
    }
    function closeContextMenu() {
      $("ctxMenu").classList.remove("open");
      state.ctxTarget = null;
    }
    document.addEventListener("click", (e) => {
      if (!e.target.closest("#ctxMenu")) closeContextMenu();
    });
    $("ctxMenu").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-ctx]");
      if (!btn || !state.ctxTarget) return;
      const act = btn.dataset.ctx;
      const row = state.ctxTarget;
      closeContextMenu();

      const target = {
        dlcNames: row.dlc ? [row.dlc.name] : [],
        songs: row.song ? [row.song] : [],
        prefixes: row.prefix ? [row.prefix] : [],
      };
      if (act === "songs") triggerDownload("songs", null, target);
      else if (act === "songs_mv") triggerDownload("songs_mv", null, target);
      else if (act === "preview") triggerDownload("preview", null, target);
      else if (act === "sync_missing") {
        triggerDownload(row.kind === "dlc" ? "dlc" : "songs", true, target);
      } else if (act === "dlc") triggerDownload("dlc", null, target);
      else if (act === "open_local") {
        const relPath =
          row.relPath ||
          row.rel_path ||
          (state.inspector.active && state.inspector.prefix === row.prefix
            ? state.inspector.relPath
            : "");
        post({ cmd: "open_path", rel_path: relPath || "", prefix: row.prefix || "" });
      } else if (act === "copy_prefix") {
        if (navigator.clipboard && row.prefix) {
          navigator.clipboard.writeText(row.prefix).then(() => showToast("Copied bucket prefix"));
        }
      }
    });

    // Vertical Resizer for Shared Right-Hand Contents Pane
    const resizer = $("paneResizer");
    const inspPane = $("inspectorPane");
    const shell = $("workspaceShell");
    let dragging = false;
    resizer.addEventListener("pointerdown", (e) => {
      dragging = true;
      resizer.setPointerCapture(e.pointerId);
      resizer.classList.add("dragging");
    });
    resizer.addEventListener("pointermove", (e) => {
      if (!dragging) return;
      const rect = shell.getBoundingClientRect();
      const width = Math.max(330, Math.min(540, rect.right - e.clientX));
      inspPane.style.width = width.toFixed(0) + "px";
    });
    resizer.addEventListener("pointerup", (e) => {
      if (!dragging) return;
      dragging = false;
      resizer.releasePointerCapture(e.pointerId);
      resizer.classList.remove("dragging");
    });

    // Global Keyboard Shortcuts (Ctrl+1..7)
    window.addEventListener("keydown", (e) => {
      if ((e.ctrlKey || e.metaKey) && ["1", "2", "3", "4", "5", "6", "7"].includes(e.key)) {
        e.preventDefault();
        const views = ["browse", "catalog", "sheet", "gears", "library", "transfers", "settings"];
        switchView(views[parseInt(e.key, 10) - 1]);
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        $("searchInput").focus();
        $("searchInput").select();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
        if (document.activeElement && document.activeElement.tagName === "INPUT") return;
        e.preventDefault();
        if (state.activeView === "browse") $("btnSelectVisible").click();
        else if (state.activeView === "catalog") {
          for (const s of state.catalogVisibleSongs) state.catalogChecked.add(s.id);
          renderCatalog();
          updateSelectionSummary();
        }
      } else if (e.altKey && e.key === "ArrowLeft") {
        e.preventDefault();
        $("btnNavBack").click();
      } else if (e.altKey && e.key === "ArrowRight") {
        e.preventDefault();
        $("btnNavFwd").click();
      } else if (e.altKey && e.key === "ArrowUp") {
        e.preventDefault();
        $("btnNavUp").click();
      } else if (
        !e.altKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        (e.key === "ArrowLeft" || e.key === "ArrowRight") &&
        state.inspector.active &&
        state.inspector.kind === "gear" &&
        state.inspector.previewType === "ui_theme_interactive" &&
        themeSimState.modes.length > 1
      ) {
        const tag = document.activeElement ? document.activeElement.tagName : "";
        if (tag !== "INPUT" && tag !== "TEXTAREA" && tag !== "SELECT") {
          e.preventDefault();
          const dir = e.key === "ArrowRight" ? 1 : -1;
          themeSimSwitchMode(themeSimState.modeIndex + dir, dir);
        }
      } else if (e.key === "F5") {
        e.preventDefault();
        if (!state.scanBusy) $("btnRefresh").click();
      } else if (e.key === "Escape") {
        closeContextMenu();
        if (state.modal.open) {
          stopActivePlayer(false);
          state.modal.open = false;
          renderModal();
        } else if (state.transferRunning || state.scanBusy) {
          e.preventDefault();
          post({ cmd: "cancel" });
        } else if (document.activeElement === $("searchInput") && state.filterText) {
          $("searchClear").click();
        }
      }
    });

    post({ cmd: "ui_ready" });
  });
})(typeof globalThis !== "undefined" ? globalThis : window);
