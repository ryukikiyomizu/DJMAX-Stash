(function () {
  "use strict";

  const ICONS = {
    chevron: '<svg width="11" height="11" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7"><path d="M6 4l4 4-4 4"/></svg>',
    check: '<svg width="10" height="10" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2.2"><path d="M3.5 8.5l3 3 6-6.5"/></svg>',
    minus: '<svg width="10" height="10" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2.2"><path d="M4 8h8"/></svg>',
    dlc: '<svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><circle cx="8" cy="8" r="5.5"/><circle cx="8" cy="8" r="1.8"/></svg>',
    songs: '<svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M6 12V4l7-1.5V10.5"/><circle cx="4.5" cy="12" r="1.7"/><circle cx="11.5" cy="10.5" r="1.7"/></svg>',
    song: '<svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M9 11.5V3.5l4 1.2"/><circle cx="7" cy="11.5" r="2"/></svg>',
    folder: '<svg width="13" height="13" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h3l1.5 1.8h4.5A1.5 1.5 0 0 1 14 6.3v5.2A1.5 1.5 0 0 1 12.5 13h-9A1.5 1.5 0 0 1 2 11.5V4.5z"/></svg>',
  };

  const state = {
    config: null,
    signedInEmail: "",
    activeView: "browse",
    scanBusy: false,
    transferRunning: false,
    connected: false,

    dlcs: [],
    dlcMap: new Map(),
    folderChildren: new Map(),
    sizes: new Map(),      // prefix -> formatted
    sizesBytes: new Map(), // prefix -> numeric bytes
    checked: new Set(),
    focusedId: "",
    visibleRows: [],
    navHistory: [],
    navPos: -1,
    treeSort: "name_asc",

    filterText: "",
    statusFilter: "all",

    // Catalog view state
    catalogDlcFilter: "",
    catalogSortKey: "title",
    catalogSortAsc: true,
    catalogChecked: new Set(), // song id strings
    catalogVisibleSongs: [],
    catalogLoading: false,

    // Inspector state
    inspector: {
      node: null,
      relPath: "",
      folders: [],
      files: [],
      checkedFiles: new Set(),
    },

    // Audit & Queue
    auditReport: null,
    queueState: { active: null, queued: [], history: [] },
    logs: [],
    logFilter: "all",
    ctxTarget: null,
  };

  function $(id) {
    return document.getElementById(id);
  }

  function post(payload) {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(JSON.stringify(payload));
    }
  }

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

  let toastTimer = null;
  function showToast(msg) {
    const el = $("toast");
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
    const filt = state.logFilter;
    const filtered = filt === "warn"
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
    if (st === "downloaded") return '<span class="badge badge-downloaded">ON DISK</span>';
    if (st === "partial") return '<span class="badge badge-partial">PARTIAL</span>';
    return '<span class="badge badge-missing">MISSING</span>';
  }

  function statusRank(st) {
    if (st === "missing") return 0;
    if (st === "partial") return 1;
    return 2;
  }

  // ---- View Switching ----
  function switchView(viewName) {
    state.activeView = viewName;
    document.querySelectorAll(".nav-item").forEach((b) => {
      b.classList.toggle("active", b.dataset.view === viewName);
    });
    document.querySelectorAll(".view-panel").forEach((p) => {
      p.classList.toggle("active", p.id === "view-" + viewName);
    });
    if (viewName === "catalog") {
      renderCatalog();
    } else if (viewName === "library") {
      post({ cmd: "run_local_audit" });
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

      const assetFolders = dlc.folders.filter((f) => !f.is_song_container);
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
              rows.push({
                id: "song:" + song.id,
                parentId: "songs:" + dlc.name,
                kind: "song",
                depth: 2,
                label: song.title,
                localStatus: song.local ? song.local.status : "missing",
                info: song.has_chart ? song.chart_dir || "Chart and OGG" : "No chart folder",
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
          info: fc && fc.loading ? "Loading..." : "Assets",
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
          "<div>Connecting to stash...</div><div class='tree-empty-sub'>Fetching bucket index and local disk status.</div>";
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
      const iconSvg =
        r.kind === "dlc"
          ? ICONS.dlc
          : r.kind === "songs_container"
            ? ICONS.songs
            : r.kind === "song"
              ? ICONS.song
              : ICONS.folder;
      const chkInner =
        chkState === "on" ? ICONS.check : chkState === "mixed" ? ICONS.minus : "";

      html[i] = `<div class="tree-row${chkState !== "off" ? " checked" : ""}${isFocused ? " focused" : ""}" data-idx="${i}" data-kind="${r.kind}">
        <div class="tree-cell-name" style="padding-left:${indentPx}px">
          <span class="tree-expander${r.hasChildren ? "" : " leaf"}${r.open ? " open" : ""}" data-action="expand">${ICONS.chevron}</span>
          <span class="chk${chkState === "on" ? " on" : chkState === "mixed" ? " mixed" : ""}" data-action="check">${chkInner}</span>
          <span class="node-icon">${iconSvg}</span>
          <span class="node-label" title="${escapeHtml(r.label)}">${escapeHtml(r.label)}</span>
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
      const dlcName = id.startsWith("songs:")
        ? id.slice(6)
        : id.slice(5).split("/")[0];
      const dlc = state.dlcMap.get(dlcName);
      if (dlc) {
        dlc.open = true;
        if (id.startsWith("song:")) dlc.songsOpen = true;
      }
    }
    renderTree();
    const row = state.visibleRows.find((r) => r.id === id);
    if (row) {
      focusRow(row, true, false);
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

  function focusRow(row, inspectNow, recordHistory = true) {
    if (!row) return;
    state.focusedId = row.id;
    if (recordHistory) pushNavHistory(row.id);
    renderTree();
    updateBreadcrumbs(row);
    updateSelectionSummary();

    if (inspectNow) {
      state.inspector.node = row;
      state.inspector.checkedFiles.clear();
      $("inspKind").textContent =
        row.kind === "dlc"
          ? "DLC PACKAGE"
          : row.kind === "songs_container"
            ? "SONG CONTAINER"
            : row.kind === "song"
              ? `SONG · ${row.dlc.name}`
              : "ASSET FOLDER";
      $("inspTitle").textContent = row.label;
      $("inspPath").textContent = row.prefix;
      $("inspFilesList").innerHTML = '<div class="insp-empty">Loading contents...</div>';
      $("btnDownloadInspFiles").style.display = "none";

      post({
        cmd: "inspect_node",
        kind: row.kind,
        dlc_name: row.dlc ? row.dlc.name : "",
        prefix: row.prefix,
        song_title: row.song ? row.song.title : "",
      });
    }
  }

  // ---- Selection Resolution & Download Dispatch ----
  function resolveTargets() {
    const dlcNames = new Set();
    const songs = [];
    const songIds = new Set();
    const prefixes = new Set();

    if (state.checked.size > 0) {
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
    } else if (state.focusedId) {
      const row = state.visibleRows.find((r) => r.id === state.focusedId) || state.inspector.node;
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
    const t = resolveTargets();
    if (state.checked.size === 0) {
      if (state.focusedId) {
        const row = state.visibleRows.find((r) => r.id === state.focusedId);
        if (row) {
          $("selectionSummary").textContent = `Focused: ${row.label}`;
          return;
        }
      }
      $("selectionSummary").textContent = "Nothing selected";
      return;
    }
    const parts = [];
    if (t.dlcNames.length) parts.push(`${t.dlcNames.length} DLC${t.dlcNames.length === 1 ? "" : "s"}`);
    if (t.songs.length) parts.push(`${t.songs.length} song${t.songs.length === 1 ? "" : "s"}`);
    if (t.prefixes.length) parts.push(`${t.prefixes.length} folder${t.prefixes.length === 1 ? "" : "s"}`);
    $("selectionSummary").textContent = parts.join(" · ") || "Nothing selected";
  }

  function triggerDownload(action, overrideMissingOnly = null, overrideTarget = null) {
    if (!state.connected) {
      showToast("Connect or sign in to the stash first.");
      return;
    }
    const t = overrideTarget || resolveTargets();
    if (action === "songs" || action === "songs_mv") {
      if (t.songs.length === 0 && t.dlcNames.length === 0) {
        showToast("Check or focus at least one song or DLC.");
        return;
      }
    } else if (action === "assets" || action === "dlc") {
      if (t.dlcNames.length === 0) {
        showToast("Check or focus at least one DLC.");
        return;
      }
    } else if (action === "folder") {
      if (t.prefixes.length === 0) {
        showToast("Check or focus a folder in the tree.");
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

  function renderInspector(ev) {
    state.inspector.relPath = ev.rel_path || "";
    state.inspector.folders = ev.folders || [];
    state.inspector.files = ev.files || [];
    state.inspector.checkedFiles.clear();

    const st = ev.local ? ev.local.status : "missing";
    const badge = $("inspBadge");
    badge.className = "badge badge-" + st;
    badge.textContent = st === "downloaded" ? "ON DISK" : st.toUpperCase();
    $("inspDetail").textContent = ev.local ? ev.local.detail : "";
    $("btnRevealLocal").disabled = false;

    const totalItems = state.inspector.folders.length + state.inspector.files.length;
    $("inspFilesHeader").textContent = `Contents (${totalItems})`;
    $("inspFilesTotal").textContent = ev.total_bytes ? humanBytes(ev.total_bytes) : "";
    $("btnDownloadInspFiles").style.display = "none";

    const list = $("inspFilesList");
    if (totalItems === 0) {
      list.innerHTML = '<div class="insp-empty">Folder is empty</div>';
      return;
    }

    const rows = [];
    for (const f of state.inspector.folders) {
      rows.push(`<div class="insp-row">
        <span>${ICONS.folder}</span>
        <span class="insp-name folder" data-drill="${escapeHtml(f.prefix)}" title="${escapeHtml(f.prefix)}">${escapeHtml(f.name)}/</span>
        <div>${badgeHtml(f.local ? f.local.status : "missing")}</div>
        <div class="insp-size">&mdash;</div>
      </div>`);
    }

    for (let i = 0; i < state.inspector.files.length; i++) {
      const file = state.inspector.files[i];
      const muted = file.matches_filter === false ? " filtered-out" : "";
      rows.push(`<div class="insp-row${muted}">
        <span class="chk" data-insp-check="${i}"></span>
        <span class="insp-name" title="${escapeHtml(file.rel_path)}">${escapeHtml(file.display_name || file.name)}</span>
        <div>${badgeHtml(file.local)}</div>
        <div class="insp-size">${humanBytes(file.size)}</div>
      </div>`);
    }
    list.innerHTML = rows.join("");
  }

  // ---- View 2: All-Songs Flat Catalog ----
  function refreshCatalogDlcSelect() {
    const sel = $("selCatDlc");
    const prev = sel.value;
    const opts = ['<option value="">All DLCs</option>'];
    for (const d of state.dlcs) {
      opts.push(`<option value="${escapeHtml(d.name)}">${escapeHtml(d.name)}</option>`);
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

    const container = $("catRows");
    if (totalLoaded === 0) {
      container.innerHTML =
        '<div class="tree-empty"><div>No songs indexed yet</div><div class="tree-empty-sub">Click <strong>Index All DLC Songs</strong> to scan every DLC.</div></div>';
      return;
    }
    if (list.length === 0) {
      container.innerHTML =
        '<div class="tree-empty"><div>No songs match current filters</div></div>';
      return;
    }

    const html = new Array(list.length);
    for (let i = 0; i < list.length; i++) {
      const s = list[i];
      const isChk = state.catalogChecked.has(s.id);
      const extras = (s.subfolders || []).filter((n) => n !== s.chart_dir).join(", ") || "—";
      html[i] = `<div class="catalog-row${isChk ? " checked" : ""}" data-cat-idx="${i}">
        <div><span class="chk${isChk ? " on" : ""}" data-cat-chk="${i}">${isChk ? ICONS.check : ""}</span></div>
        <div class="cat-cell-ellipsis" title="${escapeHtml(s.title)}">${escapeHtml(s.title)}</div>
        <div class="cat-cell-ellipsis" style="color:var(--fg-secondary);">${escapeHtml(s.dlc)}</div>
        <div>${badgeHtml(s.local ? s.local.status : "missing")}</div>
        <div class="cat-cell-ellipsis${s.has_chart ? "" : " warn"}" style="font-size:11px;color:${s.has_chart ? "var(--fg-secondary)" : "var(--badge-err-fg)"};">${escapeHtml(s.has_chart ? s.chart_dir || "Chart and OGG" : "No chart folder")}</div>
        <div class="cat-cell-ellipsis" style="font-size:11px;color:var(--fg-muted);">${escapeHtml(extras)}</div>
      </div>`;
    }
    container.innerHTML = html.join("");
  }

  // ---- View 3: Local Library Audit ----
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

    // DLC breakdown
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

    // .part files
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

    // Chart warnings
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

  // ---- View 4: Transfer Queue & Mini-Bar ----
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
        break;
      }

      case "config_updated": {
        if (ev.config) applyConfigToUi(ev.config);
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
        state.dlcs = [];
        state.dlcMap.clear();
        state.folderChildren.clear();
        state.sizes.clear();
        state.sizesBytes.clear();
        state.checked.clear();
        state.catalogChecked.clear();
        state.focusedId = "";
        state.connected = false;
        renderTree();
        renderCatalog();
        updateBreadcrumbs(null);
        updateSelectionSummary();
        break;
      }

      case "dlc_added": {
        state.connected = true;
        const d = ev.dlc;
        if (!state.dlcMap.has(d.name)) {
          const model = {
            id: "dlc:" + d.name,
            name: d.name,
            prefix: d.prefix,
            local: d.local,
            open: false,
            songsOpen: false,
            songsLoaded: false,
            songsLoading: false,
            songs: [],
            folders: d.folders || [],
          };
          state.dlcs.push(model);
          state.dlcMap.set(d.name, model);
        }
        renderTree();
        break;
      }

      case "scan_done": {
        state.connected = true;
        if (ev.signed_in_email) {
          state.signedInEmail = ev.signed_in_email;
          syncAuthUi();
        }
        refreshCatalogDlcSelect();
        if (state.dlcs.length > 0 && !state.focusedId) {
          renderTree();
          if (state.visibleRows.length > 0) {
            const firstDlc = state.dlcMap.get(state.visibleRows[0].dlc.name);
            if (firstDlc) firstDlc.open = true;
            renderTree();
            focusRow(state.visibleRows[0], true);
          }
        } else {
          renderTree();
        }
        break;
      }

      case "songs_loaded": {
        const dlc = state.dlcMap.get(ev.dlc_name);
        if (dlc) {
          dlc.songsLoading = false;
          dlc.songsLoaded = true;
          dlc.songs = ev.songs || [];
          if (ev.dlc_local) dlc.local = ev.dlc_local;
          if (state.checked.has("dlc:" + dlc.name) || state.checked.has("songs:" + dlc.name)) {
            for (const s of dlc.songs) state.checked.add("song:" + s.id);
          }
          renderTree();
          if (state.activeView === "catalog") renderCatalog();
          updateSelectionSummary();
        }
        break;
      }

      case "catalog_progress": {
        state.catalogLoading = true;
        $("btnLoadAllSongs").disabled = true;
        $("btnLoadAllSongs").textContent = `Indexing ${ev.loaded}/${ev.total}...`;
        renderCatalog();
        break;
      }

      case "catalog_ready": {
        state.catalogLoading = false;
        $("btnLoadAllSongs").disabled = false;
        $("btnLoadAllSongs").textContent = "Index All DLC Songs";
        renderCatalog();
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
        renderInspector(ev);
        break;
      }

      case "output_dir_updated": {
        $("inpOutputDir").value = ev.output_dir || "";
        $("inpSettingsOutput").value = ev.output_dir || "";
        if (state.config) state.config.output_dir = ev.output_dir || "";
        break;
      }

      case "local_status_refreshed": {
        const dlcStatuses = ev.dlcs || {};
        const folderStatuses = ev.folders || {};
        const songStatuses = ev.songs || {};
        for (const dlc of state.dlcs) {
          if (dlcStatuses[dlc.name]) dlc.local = dlcStatuses[dlc.name];
          for (const f of dlc.folders) {
            if (folderStatuses[f.prefix]) f.local = folderStatuses[f.prefix];
          }
          for (const s of dlc.songs) {
            if (songStatuses[s.id]) s.local = songStatuses[s.id];
          }
        }
        renderTree();
        if (state.activeView === "catalog") renderCatalog();
        if (state.inspector.node) {
          post({
            cmd: "inspect_node",
            kind: state.inspector.node.kind,
            dlc_name: state.inspector.node.dlc ? state.inspector.node.dlc.name : "",
            prefix: state.inspector.node.prefix,
            song_title: state.inspector.node.song ? state.inspector.node.song.title : "",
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
        const pct = st.bytes_total > 0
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
    });

    $("searchClear").addEventListener("click", () => {
      $("searchInput").value = "";
      state.filterText = "";
      $("searchClear").classList.remove("visible");
      renderTree();
      if (state.activeView === "catalog") renderCatalog();
      $("searchInput").focus();
    });

    document.querySelectorAll(".filter-pill").forEach((btn) => {
      btn.addEventListener("click", () => {
        document.querySelectorAll(".filter-pill").forEach((b) => b.classList.remove("active"));
        btn.classList.add("active");
        state.statusFilter = btn.dataset.filter;
        renderTree();
        if (state.activeView === "catalog") renderCatalog();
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

    // Tree Actions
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
      focusRow(row, true);
    });

    $("treeRows").addEventListener("dblclick", (e) => {
      if (e.target.closest('[data-action="check"]') || e.target.closest('[data-action="expand"]')) return;
      const rowEl = e.target.closest(".tree-row");
      if (!rowEl) return;
      const row = state.visibleRows[parseInt(rowEl.dataset.idx, 10)];
      if (row && row.hasChildren) toggleExpandRow(row);
    });

    // Tree Context Menu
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

    // Inspector Actions
    $("inspFilesList").addEventListener("click", (e) => {
      const drill = e.target.closest("[data-drill]");
      if (drill) {
        const prefix = drill.dataset.drill;
        focusRow(
          {
            id: "folder:" + prefix,
            parentId: state.focusedId,
            kind: "folder",
            label: prefix.replace(/\/$/, "").split("/").pop(),
            prefix,
            dlc: state.inspector.node ? state.inspector.node.dlc : null,
          },
          true
        );
        return;
      }

      const chk = e.target.closest("[data-insp-check]");
      if (chk) {
        const idx = parseInt(chk.dataset.inspCheck, 10);
        if (state.inspector.checkedFiles.has(idx)) {
          state.inspector.checkedFiles.delete(idx);
          chk.classList.remove("on");
          chk.innerHTML = "";
        } else {
          state.inspector.checkedFiles.add(idx);
          chk.classList.add("on");
          chk.innerHTML = ICONS.check;
        }
        const btn = $("btnDownloadInspFiles");
        if (state.inspector.checkedFiles.size > 0) {
          btn.style.display = "inline-flex";
          btn.textContent = `Download ${state.inspector.checkedFiles.size} File${state.inspector.checkedFiles.size === 1 ? "" : "s"}`;
        } else {
          btn.style.display = "none";
        }
      }
    });

    $("btnDownloadInspFiles").addEventListener("click", () => {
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
    });

    $("btnRevealLocal").addEventListener("click", () => {
      post({ cmd: "open_path", rel_path: state.inspector.relPath || "" });
    });

    $("actSongs").addEventListener("click", () => triggerDownload("songs"));
    $("actSyncMissing").addEventListener("click", () => triggerDownload("songs", true));
    $("actSongsMv").addEventListener("click", () => triggerDownload("songs_mv"));
    $("actAssets").addEventListener("click", () => triggerDownload("assets"));
    $("actDlc").addEventListener("click", () => triggerDownload("dlc"));
    $("actFolder").addEventListener("click", () => triggerDownload("folder"));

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

    // View 2: Catalog Wiring
    $("btnLoadAllSongs").addEventListener("click", () => post({ cmd: "load_all_songs" }));
    $("selCatDlc").addEventListener("change", (e) => {
      state.catalogDlcFilter = e.target.value;
      renderCatalog();
    });
    document.querySelectorAll("[data-catsort]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const k = btn.dataset.catsort;
        if (state.catalogSortKey === k) state.catalogSortAsc = !state.catalogSortAsc;
        else {
          state.catalogSortKey = k;
          state.catalogSortAsc = true;
        }
        renderCatalog();
      });
    });

    $("catSelectAllChk").addEventListener("click", () => {
      const allOn =
        state.catalogVisibleSongs.length > 0 &&
        state.catalogVisibleSongs.every((s) => state.catalogChecked.has(s.id));
      if (allOn) {
        for (const s of state.catalogVisibleSongs) state.catalogChecked.delete(s.id);
        $("catSelectAllChk").classList.remove("on");
        $("catSelectAllChk").innerHTML = "";
      } else {
        for (const s of state.catalogVisibleSongs) state.catalogChecked.add(s.id);
        $("catSelectAllChk").classList.add("on");
        $("catSelectAllChk").innerHTML = ICONS.check;
      }
      renderCatalog();
    });

    $("btnCatClear").addEventListener("click", () => {
      state.catalogChecked.clear();
      $("catSelectAllChk").classList.remove("on");
      $("catSelectAllChk").innerHTML = "";
      renderCatalog();
    });

    $("catRows").addEventListener("click", (e) => {
      const rowEl = e.target.closest(".catalog-row");
      if (!rowEl) return;
      const song = state.catalogVisibleSongs[parseInt(rowEl.dataset.catIdx, 10)];
      if (!song) return;
      if (state.catalogChecked.has(song.id)) state.catalogChecked.delete(song.id);
      else state.catalogChecked.add(song.id);
      renderCatalog();
    });

    $("catRows").addEventListener("contextmenu", (e) => {
      const rowEl = e.target.closest(".catalog-row");
      if (!rowEl) return;
      e.preventDefault();
      const song = state.catalogVisibleSongs[parseInt(rowEl.dataset.catIdx, 10)];
      if (!song) return;
      const dlc = state.dlcMap.get(song.dlc);
      openContextMenu(e.clientX, e.clientY, {
        kind: "song",
        label: song.title,
        prefix: song.prefix,
        dlc,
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

    // View 3: Local Audit Wiring
    $("btnLibRescan").addEventListener("click", () => post({ cmd: "run_local_audit" }));
    $("btnLibOpenDir").addEventListener("click", () => post({ cmd: "open_path", rel_path: "" }));
    $("btnCleanAllParts").addEventListener("click", () => {
      post({ cmd: "clean_part_files", rel_path: "" });
    });

    $("auditDlcList").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-audit-sync]");
      if (!btn) return;
      const dlcName = btn.dataset.auditSync;
      triggerDownload("dlc", true, { dlcNames: [dlcName], songs: [], prefixes: [] });
    });

    $("auditPartList").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-del-part]");
      if (!btn) return;
      post({ cmd: "clean_part_files", rel_path: btn.dataset.delPart });
    });

    // View 4: Transfers & Queue Wiring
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

    // View 5: Settings Wiring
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
      "inpExcludeExt",
      "inpIncludeExt",
      "inpBandwidthKbps",
    ]) {
      $(id).addEventListener("change", () => {
        if (id === "selSettingsWorkers") $("selWorkers").value = $("selSettingsWorkers").value;
        post(collectSettingsPayload(true));
      });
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
      const mw = 220;
      const mh = 190;
      menu.style.left = Math.min(x, vw - mw) + "px";
      menu.style.top = Math.min(y, vh - mh) + "px";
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
      else if (act === "sync_missing") {
        triggerDownload(row.kind === "dlc" ? "dlc" : "songs", true, target);
      } else if (act === "dlc") triggerDownload("dlc", null, target);
      else if (act === "open_local") {
        post({ cmd: "open_path", rel_path: state.inspector.relPath || "" });
      } else if (act === "copy_prefix") {
        if (navigator.clipboard && row.prefix) {
          navigator.clipboard.writeText(row.prefix).then(() => showToast("Copied bucket prefix"));
        }
      }
    });

    // Resizer
    const resizer = $("paneResizer");
    const treePane = $("treePane");
    const workspace = $("workspace");
    let dragging = false;
    resizer.addEventListener("pointerdown", (e) => {
      dragging = true;
      resizer.setPointerCapture(e.pointerId);
      resizer.classList.add("dragging");
    });
    resizer.addEventListener("pointermove", (e) => {
      if (!dragging) return;
      const rect = workspace.getBoundingClientRect();
      const pct = ((e.clientX - rect.left) / rect.width) * 100;
      treePane.style.width = Math.max(32, Math.min(72, pct)).toFixed(1) + "%";
    });
    resizer.addEventListener("pointerup", (e) => {
      if (!dragging) return;
      dragging = false;
      resizer.releasePointerCapture(e.pointerId);
      resizer.classList.remove("dragging");
    });

    // Global Keyboard Shortcuts
    window.addEventListener("keydown", (e) => {
      if ((e.ctrlKey || e.metaKey) && ["1", "2", "3", "4", "5"].includes(e.key)) {
        e.preventDefault();
        const views = ["browse", "catalog", "library", "transfers", "settings"];
        switchView(views[parseInt(e.key, 10) - 1]);
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        $("searchInput").focus();
        $("searchInput").select();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
        if (document.activeElement && document.activeElement.tagName === "INPUT") return;
        e.preventDefault();
        if (state.activeView === "browse") $("btnSelectVisible").click();
        else if (state.activeView === "catalog") $("catSelectAllChk").click();
      } else if (e.altKey && e.key === "ArrowLeft") {
        e.preventDefault();
        $("btnNavBack").click();
      } else if (e.altKey && e.key === "ArrowRight") {
        e.preventDefault();
        $("btnNavFwd").click();
      } else if (e.altKey && e.key === "ArrowUp") {
        e.preventDefault();
        $("btnNavUp").click();
      } else if (e.key === "F5") {
        e.preventDefault();
        if (!state.scanBusy) $("btnRefresh").click();
      } else if (e.key === "Escape") {
        closeContextMenu();
        if (state.transferRunning || state.scanBusy) {
          e.preventDefault();
          post({ cmd: "cancel" });
        } else if (document.activeElement === $("searchInput") && state.filterText) {
          $("searchClear").click();
        }
      }
    });

    post({ cmd: "ui_ready" });
  });
})();
