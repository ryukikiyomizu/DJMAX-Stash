use crate::core::api::{RemoteObject, StashApi};
use crate::core::assets::{
    asset_key, dlc_eyecatch_key, fetch_dlc_eyecatch_map, fetch_song_preview_index,
    load_gears_assets, resolve_song_media, DlcEyecatchMap, GearAssetEntry, SongMediaKeys,
    SongPreviewEntry,
};
use crate::core::auth::{cloudflare_access_login, cloudflare_access_token, uses_cloudflare_access};
use crate::core::browser::{
    auto_detect_layout, is_full_video_key, parse_song_id_num, Dlc, DownloadItem, DownloadPlan,
    FolderInfo, Song, StashBrowser,
};
pub mod protocol;
use crate::core::config::{normalise_ext_list, save_config, Config};
use crate::core::downloader::{run_download, DownloadEvent, DownloaderOptions};
use crate::core::library::{
    audit_local_library, delete_part_files, inspect_dlc, inspect_folder, inspect_remote_file,
    inspect_song, LocalSummary,
};
use crate::core::sheet::{load_sheet_workbook, match_sheet_to_songs, SheetWorkbook};
use crate::core::util::{
    human_bytes, name_from_key, natural_cmp, norm_key, normalise_prefix, rel_to_slash, APP_NAME,
    APP_VERSION,
};
use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Icon, Theme, WindowBuilder};
use tokio::runtime::Handle;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use wry::WebViewBuilder;

const UI_HTML: &str = include_str!("ui.html");
const UI_CSS: &str = include_str!("ui.css");
const UI_JS: &str = include_str!("ui.js");

#[derive(Debug, Clone)]
enum GuiEvent {
    EmitJson(serde_json::Value),
}

#[derive(Debug, Clone)]
struct QueuedJob {
    id: u64,
    label: String,
    action: String,
    plan: Option<DownloadPlan>,
    direct_items: Option<Vec<DownloadItem>>,
    cfg_snapshot: Config,
}

#[derive(Debug, Clone, Serialize)]
struct QueuedJobSummary {
    id: u64,
    label: String,
    action: String,
    missing_only: bool,
    file_filter: String,
    path_mode: String,
    make_zip: bool,
}

#[derive(Debug, Clone)]
struct HistoryJob {
    id: u64,
    label: String,
    status: String,
    files_done: usize,
    files_skipped: usize,
    files_failed: usize,
    bytes_done: u64,
    elapsed: f64,
    zip_path: Option<String>,
    output_dir: String,
    errors: Vec<(String, String)>,
    failed_items: Vec<DownloadItem>,
}

#[derive(Debug, Clone, Serialize)]
struct HistoryJobSummary {
    id: u64,
    label: String,
    status: String,
    files_done: usize,
    files_skipped: usize,
    files_failed: usize,
    bytes_done: u64,
    elapsed: f64,
    zip_path: Option<String>,
    output_dir: String,
    errors: Vec<(String, String)>,
    can_retry: bool,
}

struct BackendState {
    cfg: Config,
    autoconnect: bool,
    browser: Option<StashBrowser>,
    dlcs: Vec<Dlc>,
    folders_by_dlc: HashMap<String, Vec<FolderInfo>>,
    songs_by_dlc: HashMap<String, Vec<Song>>,
    eyecatch_map: DlcEyecatchMap,
    preview_index: HashMap<String, SongPreviewEntry>,
    sheet_workbook: Option<SheetWorkbook>,
    gear_entries: Vec<GearAssetEntry>,
    scan_busy: bool,
    scan_cancel: Option<CancellationToken>,
    catalog_loading: bool,
    transfer_running: bool,
    active_job: Option<QueuedJobSummary>,
    transfer_cancel: Option<CancellationToken>,
    transfer_queue: VecDeque<QueuedJob>,
    transfer_history: Vec<HistoryJob>,
    next_job_id: u64,
    size_sem: Arc<Semaphore>,
}

#[derive(Debug, Deserialize)]
struct IpcMessage {
    cmd: String,
    #[serde(default)]
    api_url: Option<String>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    root_prefix: Option<String>,
    #[serde(default)]
    dlc_dir: Option<String>,
    #[serde(default)]
    song_dir: Option<String>,
    #[serde(default)]
    output_dir: Option<String>,
    #[serde(default)]
    workers: Option<usize>,
    #[serde(default)]
    timeout: Option<f64>,
    #[serde(default)]
    retries: Option<usize>,
    #[serde(default)]
    verify_md5: Option<bool>,
    #[serde(default)]
    resume: Option<bool>,
    #[serde(default)]
    overwrite: Option<bool>,
    #[serde(default)]
    open_after: Option<bool>,
    #[serde(default)]
    missing_only: Option<bool>,
    #[serde(default)]
    file_filter: Option<String>,
    #[serde(default)]
    exclude_extensions: Option<String>,
    #[serde(default)]
    include_extensions: Option<String>,
    #[serde(default)]
    bandwidth_limit_kbps: Option<u64>,
    #[serde(default)]
    path_mode: Option<String>,
    #[serde(default)]
    make_zip: Option<bool>,
    #[serde(default)]
    ui_density: Option<String>,
    #[serde(default)]
    default_sort: Option<String>,
    #[serde(default)]
    asset_cache_enabled: Option<bool>,
    #[serde(default)]
    asset_cache_limit_mb: Option<u64>,
    #[serde(default)]
    silent: bool,

    // tree / inspector / queue / library parameters
    #[serde(default)]
    dlc_name: String,
    #[serde(default)]
    node_id: String,
    #[serde(default)]
    prefix: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    song_title: String,
    #[serde(default)]
    rel_path: String,
    #[serde(default)]
    abs_path: String,
    #[serde(default)]
    job_id: u64,
    #[serde(default)]
    action: String,
    #[serde(default)]
    job_missing_only: Option<bool>,
    #[serde(default)]
    dlc_names: Vec<String>,
    #[serde(default)]
    songs: Vec<SongDto>,
    #[serde(default)]
    prefixes: Vec<String>,
    #[serde(default)]
    files: Vec<FileDto>,

    // sheet / popup / gears parameters
    #[serde(default)]
    force: bool,
    #[serde(default)]
    row_index: usize,
    #[serde(default)]
    sheet_name: String,
    #[serde(default)]
    song_id: Option<u32>,
    #[serde(default)]
    song_code: String,
    #[serde(default)]
    title_en: String,
    #[serde(default)]
    title_kr: String,
    #[serde(default)]
    dlc: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    matched_prefix: String,
    #[serde(default)]
    matched_dlc: String,
    #[serde(default)]
    matched_song_id: String,
    #[serde(default)]
    gear_id: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    accent_color: String,
}

#[derive(Debug, Clone, Deserialize)]
struct SongDto {
    dlc: String,
    title: String,
    prefix: String,
    #[serde(default)]
    chart_prefix: Option<String>,
    #[serde(default)]
    chart_dir: Option<String>,
    #[serde(default)]
    subfolders: Vec<String>,
    #[serde(default)]
    song_id_num: Option<u32>,
    #[serde(default)]
    preview_prefix: Option<String>,
    #[serde(default)]
    has_preview: bool,
}

impl From<SongDto> for Song {
    fn from(d: SongDto) -> Self {
        let song_id_num = d.song_id_num.or_else(|| parse_song_id_num(&d.title));
        let has_preview = d.has_preview || d.preview_prefix.is_some();
        Song {
            dlc: d.dlc,
            title: d.title,
            prefix: d.prefix,
            chart_prefix: d.chart_prefix,
            chart_dir: d.chart_dir,
            subfolders: d.subfolders,
            song_id_num,
            preview_prefix: d.preview_prefix,
            has_preview,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct FileDto {
    key: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    etag: String,
}

fn generate_window_icon() -> Option<Icon> {
    let w = 32usize;
    let h = 32usize;
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) * 4;
            let in_box = (2..30).contains(&x) && (2..30).contains(&y);
            if !in_box {
                rgba[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let border = x == 2 || x == 29 || y == 2 || y == 29;
            let diag = (x as i32 - (31 - y as i32)).abs() <= 2
                && (8..24).contains(&x)
                && (8..24).contains(&y);
            let arrow_top = (8..=10).contains(&y) && (15..=23).contains(&x);
            let arrow_right = (21..=23).contains(&x) && (8..=16).contains(&y);

            if diag || arrow_top || arrow_right {
                rgba[idx..idx + 4].copy_from_slice(&[236, 238, 243, 255]);
            } else if border {
                rgba[idx..idx + 4].copy_from_slice(&[54, 62, 80, 255]);
            } else {
                rgba[idx..idx + 4].copy_from_slice(&[17, 19, 24, 255]);
            }
        }
    }
    Icon::from_rgba(rgba, w as u32, h as u32).ok()
}

fn build_html_document() -> String {
    UI_HTML
        .replace("/*__INLINE_CSS__*/", UI_CSS)
        .replace("/*__INLINE_JS__*/", UI_JS)
}

pub fn run_gui(rt_handle: Handle, cfg: Config, autoconnect: bool) -> i32 {
    let event_loop = EventLoopBuilder::<GuiEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let mut win_builder = WindowBuilder::new()
        .with_title(format!("{APP_NAME} {APP_VERSION}"))
        .with_inner_size(LogicalSize::new(1220.0, 800.0))
        .with_min_inner_size(LogicalSize::new(920.0, 600.0))
        .with_theme(Some(Theme::Dark))
        .with_window_icon(generate_window_icon());

    #[cfg(windows)]
    {
        use tao::platform::windows::WindowBuilderExtWindows;
        win_builder = win_builder.with_undecorated_shadow(true);
    }

    let window = match win_builder.build(&event_loop) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("Could not open window: {e}");
            return 3;
        }
    };

    let state = Arc::new(Mutex::new(BackendState {
        cfg,
        autoconnect,
        browser: None,
        dlcs: Vec::new(),
        folders_by_dlc: HashMap::new(),
        songs_by_dlc: HashMap::new(),
        eyecatch_map: DlcEyecatchMap::default(),
        preview_index: HashMap::new(),
        sheet_workbook: None,
        gear_entries: Vec::new(),
        scan_busy: false,
        scan_cancel: None,
        catalog_loading: false,
        transfer_running: false,
        active_job: None,
        transfer_cancel: None,
        transfer_queue: VecDeque::new(),
        transfer_history: Vec::new(),
        next_job_id: 1,
        size_sem: Arc::new(Semaphore::new(6)),
    }));

    let html_doc = build_html_document();
    let state_ipc = state.clone();
    let proxy_ipc = proxy.clone();
    let rt_ipc = rt_handle.clone();
    let state_proto = state.clone();
    let rt_proto = rt_handle.clone();
    let cache_dir = protocol::default_asset_cache_dir();

    let webview = match WebViewBuilder::new()
        .with_background_color((12, 13, 16, 255))
        .with_asynchronous_custom_protocol("stash".into(), move |_webview_id, request, responder| {
            let api_opt = state_proto
                .lock()
                .ok()
                .and_then(|st| st.browser.as_ref().map(|b| b.api.clone()));
            let cache = cache_dir.clone();
            rt_proto.spawn(async move {
                let resp = protocol::handle_stash_request(request, api_opt, &cache).await;
                responder.respond(resp);
            });
        })
        .with_html(html_doc)
        .with_ipc_handler(move |req| {
            let body = req.body();
            if let Ok(msg) = serde_json::from_str::<IpcMessage>(body) {
                handle_ipc(msg, state_ipc.clone(), proxy_ipc.clone(), rt_ipc.clone());
            }
        })
        .build(&window)
    {
        Ok(wv) => wv,
        Err(e) => {
            eprintln!("Could not initialize WebView2: {e}");
            return 3;
        }
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if let Ok(st) = state.lock() {
                    if let Some(ref cancel) = st.scan_cancel {
                        cancel.cancel();
                    }
                    if let Some(ref cancel) = st.transfer_cancel {
                        cancel.cancel();
                    }
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(GuiEvent::EmitJson(payload)) => {
                if let Ok(serialized) = serde_json::to_string(&payload) {
                    let script =
                        format!("window.__onStashEvent && window.__onStashEvent({serialized});");
                    let _ = webview.evaluate_script(&script);
                }
            }
            _ => {}
        }
    });
}

fn emit(proxy: &EventLoopProxy<GuiEvent>, val: serde_json::Value) {
    let _ = proxy.send_event(GuiEvent::EmitJson(val));
}

fn emit_log(proxy: &EventLoopProxy<GuiEvent>, level: &str, msg: impl Into<String>) {
    emit(
        proxy,
        serde_json::json!({
            "type": "log",
            "level": level,
            "msg": msg.into(),
        }),
    );
}

fn emit_status(proxy: &EventLoopProxy<GuiEvent>, st: &str, text: impl Into<String>) {
    emit(
        proxy,
        serde_json::json!({
            "type": "status",
            "state": st,
            "text": text.into(),
        }),
    );
}

fn emit_busy_state(state: &Arc<Mutex<BackendState>>, proxy: &EventLoopProxy<GuiEvent>) {
    let (scan_busy, transfer_running) = {
        let st = state.lock().unwrap();
        (st.scan_busy, st.transfer_running)
    };
    emit(
        proxy,
        serde_json::json!({
            "type": "busy",
            "busy": scan_busy || transfer_running,
            "scan_busy": scan_busy,
            "transfer_running": transfer_running,
        }),
    );
}

fn emit_queue_state(state: &Arc<Mutex<BackendState>>, proxy: &EventLoopProxy<GuiEvent>) {
    let (active, queued, history) = {
        let st = state.lock().unwrap();
        let q: Vec<QueuedJobSummary> = st
            .transfer_queue
            .iter()
            .map(|j| QueuedJobSummary {
                id: j.id,
                label: j.label.clone(),
                action: j.action.clone(),
                missing_only: j.cfg_snapshot.missing_only,
                file_filter: j.cfg_snapshot.file_filter.clone(),
                path_mode: j.cfg_snapshot.path_mode.clone(),
                make_zip: j.cfg_snapshot.make_zip,
            })
            .collect();
        let h: Vec<HistoryJobSummary> = st
            .transfer_history
            .iter()
            .map(|j| HistoryJobSummary {
                id: j.id,
                label: j.label.clone(),
                status: j.status.clone(),
                files_done: j.files_done,
                files_skipped: j.files_skipped,
                files_failed: j.files_failed,
                bytes_done: j.bytes_done,
                elapsed: j.elapsed,
                zip_path: j.zip_path.clone(),
                output_dir: j.output_dir.clone(),
                errors: j.errors.iter().take(8).cloned().collect(),
                can_retry: !j.failed_items.is_empty(),
            })
            .collect();
        (st.active_job.clone(), q, h)
    };
    emit(
        proxy,
        serde_json::json!({
            "type": "queue_state",
            "active": active,
            "queued": queued,
            "history": history,
        }),
    );
}

fn apply_msg_to_cfg(cfg: &mut Config, msg: &IpcMessage) -> bool {
    let old_output = cfg.output_dir.clone();
    let old_path_mode = cfg.path_mode.clone();

    if let Some(ref v) = msg.api_url {
        cfg.api_url = v.clone();
    }
    if let Some(ref v) = msg.token {
        cfg.token = v.clone();
    }
    if let Some(ref v) = msg.root_prefix {
        cfg.root_prefix = v.clone();
    }
    if let Some(ref v) = msg.dlc_dir {
        cfg.dlc_dir = v.clone();
    }
    if let Some(ref v) = msg.song_dir {
        cfg.song_dir = v.clone();
    }
    if let Some(ref v) = msg.output_dir {
        if !v.trim().is_empty() {
            cfg.output_dir = v.clone();
        }
    }
    if let Some(v) = msg.workers {
        cfg.workers = v;
    }
    if let Some(v) = msg.timeout {
        cfg.timeout = v;
    }
    if let Some(v) = msg.retries {
        cfg.retries = v;
    }
    if let Some(v) = msg.verify_md5 {
        cfg.verify_md5 = v;
    }
    if let Some(v) = msg.resume {
        cfg.resume = v;
    }
    if let Some(v) = msg.overwrite {
        cfg.overwrite = v;
    }
    if let Some(v) = msg.open_after {
        cfg.open_after = v;
    }
    if let Some(v) = msg.missing_only {
        cfg.missing_only = v;
    }
    if let Some(ref v) = msg.file_filter {
        cfg.file_filter = v.clone();
    }
    if let Some(ref v) = msg.exclude_extensions {
        cfg.exclude_extensions = normalise_ext_list(vec![v.clone()]);
    }
    if let Some(ref v) = msg.include_extensions {
        cfg.include_extensions = normalise_ext_list(vec![v.clone()]);
    }
    if let Some(v) = msg.bandwidth_limit_kbps {
        cfg.bandwidth_limit_kbps = v;
    }
    if let Some(ref v) = msg.path_mode {
        cfg.path_mode = v.clone();
    }
    if let Some(v) = msg.make_zip {
        cfg.make_zip = v;
    }
    if let Some(ref v) = msg.ui_density {
        cfg.ui_density = v.clone();
    }
    if let Some(ref v) = msg.default_sort {
        cfg.default_sort = v.clone();
    }
    if let Some(v) = msg.asset_cache_enabled {
        cfg.asset_cache_enabled = v;
    }
    if let Some(v) = msg.asset_cache_limit_mb {
        cfg.asset_cache_limit_mb = v;
    }

    *cfg = cfg.clone().normalised();
    old_output != cfg.output_dir || old_path_mode != cfg.path_mode
}

fn sync_browser_cfg(st: &mut BackendState) {
    let cloned = st.cfg.clone();
    if let Some(ref mut b) = st.browser {
        b.api.config = cloned;
    }
}

fn handle_ipc(
    msg: IpcMessage,
    state: Arc<Mutex<BackendState>>,
    proxy: EventLoopProxy<GuiEvent>,
    rt: Handle,
) {
    match msg.cmd.as_str() {
        "ui_ready" => {
            let (cfg, autoconnect) = {
                let st = state.lock().unwrap();
                (st.cfg.clone(), st.autoconnect)
            };
            let uses_access = uses_cloudflare_access(&cfg.api_url);
            emit(
                &proxy,
                serde_json::json!({
                    "type": "init",
                    "version": APP_VERSION,
                    "config": cfg,
                    "uses_access": uses_access,
                    "signed_in_email": "",
                }),
            );
            emit_queue_state(&state, &proxy);
            if autoconnect && !cfg.api_url.is_empty() {
                spawn_connect(state, proxy, rt);
            } else {
                emit_status(&proxy, "idle", "Not connected");
            }
        }

        "connect" => {
            {
                let mut st = state.lock().unwrap();
                if st.scan_busy {
                    return;
                }
                apply_msg_to_cfg(&mut st.cfg, &msg);
                sync_browser_cfg(&mut st);
            }
            spawn_connect(state, proxy, rt);
        }

        "sign_in" => {
            let url = {
                let mut st = state.lock().unwrap();
                if let Some(ref u) = msg.api_url {
                    if !u.trim().is_empty() {
                        st.cfg.api_url = u.trim().trim_end_matches('/').to_string();
                    }
                }
                st.cfg.api_url.clone()
            };
            if !uses_cloudflare_access(&url) {
                emit(
                    &proxy,
                    serde_json::json!({
                        "type": "toast",
                        "msg": "Set API URL to https://fursekai.app to use Cloudflare Access sign-in.",
                    }),
                );
                return;
            }
            emit_status(&proxy, "busy", "Waiting for Cloudflare sign-in...");
            emit_log(
                &proxy,
                "info",
                format!("Checking Cloudflare Access session for {url}..."),
            );

            rt.spawn(async move {
                let outcome = match cloudflare_access_token(&url).await {
                    Ok((_, email)) => Ok(email),
                    Err(_) => cloudflare_access_login(&url).await,
                };
                match outcome {
                    Ok(email) => {
                        let shown = if email.is_empty() {
                            "invited account".to_string()
                        } else {
                            email
                        };
                        {
                            let mut st = state.lock().unwrap();
                            st.cfg.api_url = url.clone();
                            st.cfg.token.clear();
                            let _ = save_config(&mut st.cfg, None, true);
                            sync_browser_cfg(&mut st);
                        }
                        emit_log(&proxy, "ok", format!("Signed in as {shown}"));
                        emit(
                            &proxy,
                            serde_json::json!({
                                "type": "access_signed_in",
                                "ok": true,
                                "email": shown,
                                "url": url,
                            }),
                        );
                        spawn_connect(state.clone(), proxy.clone(), Handle::current());
                    }
                    Err(err) => {
                        emit(
                            &proxy,
                            serde_json::json!({
                                "type": "access_signed_in",
                                "ok": false,
                                "error": err.to_string(),
                                "url": url,
                            }),
                        );
                    }
                }
            });
        }

        "detect_layout" => {
            let probe_cfg = {
                let mut st = state.lock().unwrap();
                if st.scan_busy {
                    return;
                }
                apply_msg_to_cfg(&mut st.cfg, &msg);
                st.scan_busy = true;
                st.cfg.clone()
            };
            if probe_cfg.api_url.is_empty() {
                if let Ok(mut st) = state.lock() {
                    st.scan_busy = false;
                }
                emit(
                    &proxy,
                    serde_json::json!({ "type": "toast", "msg": "Enter the API URL first." }),
                );
                return;
            }
            emit_busy_state(&state, &proxy);
            emit_status(&proxy, "busy", "Detecting layout...");
            emit_log(
                &proxy,
                "info",
                format!("Probing bucket layout on {}...", probe_cfg.api_url),
            );

            let state_cl = state.clone();
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                let res = async {
                    let api = StashApi::new(probe_cfg.clone()).await?;
                    let mut blank = probe_cfg.clone();
                    blank.root_prefix.clear();
                    Ok::<_, crate::core::error::StashError>(auto_detect_layout(&blank, &api).await)
                }
                .await;

                if let Ok(mut st) = state_cl.lock() {
                    st.scan_busy = false;
                }
                emit_busy_state(&state_cl, &proxy_cl);

                match res {
                    Ok(det) => {
                        for n in &det.notes {
                            emit_log(
                                &proxy_cl,
                                if det.ok { "dim" } else { "warn" },
                                format!("  {n}"),
                            );
                        }
                        if det.ok {
                            {
                                let mut st = state_cl.lock().unwrap();
                                st.cfg.root_prefix = det.root_prefix.clone();
                                st.cfg.dlc_dir = det.dlc_dir.clone();
                                st.cfg.song_dir = det.song_dir.clone();
                                let _ = save_config(&mut st.cfg, None, true);
                                sync_browser_cfg(&mut st);
                            }
                            emit(
                                &proxy_cl,
                                serde_json::json!({
                                    "type": "layout_detected",
                                    "ok": true,
                                    "root_prefix": det.root_prefix,
                                    "dlc_dir": det.dlc_dir,
                                    "song_dir": det.song_dir,
                                    "notes": det.notes,
                                }),
                            );
                            spawn_connect(state_cl, proxy_cl, Handle::current());
                        } else {
                            emit_status(&proxy_cl, "err", "Layout detection failed");
                            emit(
                                &proxy_cl,
                                serde_json::json!({
                                    "type": "layout_detected",
                                    "ok": false,
                                    "notes": det.notes,
                                }),
                            );
                        }
                    }
                    Err(e) => {
                        emit_status(&proxy_cl, "err", "Detection error");
                        emit_log(&proxy_cl, "error", format!("Layout detection failed: {e}"));
                    }
                }
            });
        }

        "get_cache_stats" => {
            let (enabled, limit_mb, sheet_path) = {
                let st = state.lock().unwrap();
                (
                    st.cfg.asset_cache_enabled,
                    st.cfg.asset_cache_limit_mb,
                    crate::core::sheet::sheet_cache_path(&st.cfg),
                )
            };
            let cdir = protocol::default_asset_cache_dir();
            let (asset_files, asset_bytes) = protocol::asset_cache_stats(&cdir);
            let sheet_bytes = std::fs::metadata(&sheet_path).map(|m| m.len()).unwrap_or(0);
            emit(
                &proxy,
                serde_json::json!({
                    "type": "cache_stats",
                    "asset_files": asset_files,
                    "asset_bytes": asset_bytes,
                    "sheet_bytes": sheet_bytes,
                    "cache_dir": cdir.to_string_lossy(),
                    "enabled": enabled,
                    "limit_mb": limit_mb,
                }),
            );
        }

        "clear_cache" => {
            let (enabled, limit_mb, sheet_path) = {
                let st = state.lock().unwrap();
                (
                    st.cfg.asset_cache_enabled,
                    st.cfg.asset_cache_limit_mb,
                    crate::core::sheet::sheet_cache_path(&st.cfg),
                )
            };
            let cdir = protocol::default_asset_cache_dir();
            let (removed, freed) = protocol::clear_asset_cache(&cdir);
            let _ = std::fs::remove_file(&sheet_path);
            let (asset_files, asset_bytes) = protocol::asset_cache_stats(&cdir);
            emit_log(
                &proxy,
                "ok",
                format!("Cleared {removed} cached asset(s) ({:.1} MB freed)", freed as f64 / (1024.0 * 1024.0)),
            );
            emit(
                &proxy,
                serde_json::json!({
                    "type": "cache_stats",
                    "asset_files": asset_files,
                    "asset_bytes": asset_bytes,
                    "sheet_bytes": 0,
                    "cache_dir": cdir.to_string_lossy(),
                    "enabled": enabled,
                    "limit_mb": limit_mb,
                }),
            );
            emit(
                &proxy,
                serde_json::json!({ "type": "toast", "msg": "Asset & sheet cache cleared." }),
            );
        }

        "save_config" => {
            let silent = msg.silent;
            let (saved, layout_changed, updated_cfg) = {
                let mut st = state.lock().unwrap();
                let changed = apply_msg_to_cfg(&mut st.cfg, &msg);
                sync_browser_cfg(&mut st);
                let res = save_config(&mut st.cfg, None, true);
                (res, changed, st.cfg.clone())
            };
            emit(
                &proxy,
                serde_json::json!({
                    "type": "config_updated",
                    "config": updated_cfg,
                }),
            );
            if updated_cfg.asset_cache_limit_mb > 0 {
                let cdir = protocol::default_asset_cache_dir();
                protocol::prune_asset_cache(
                    &cdir,
                    updated_cfg.asset_cache_limit_mb.saturating_mul(1024 * 1024),
                );
            }
            if layout_changed {
                let s_cl = state.clone();
                let p_cl = proxy.clone();
                rt.spawn(async move {
                    spawn_refresh_local_status(s_cl, p_cl);
                });
            }
            match saved {
                Ok(path) => {
                    if !silent {
                        emit_log(&proxy, "ok", format!("Saved config to {}", path.display()));
                        emit(
                            &proxy,
                            serde_json::json!({ "type": "toast", "msg": "Settings saved." }),
                        );
                    }
                }
                Err(e) => {
                    emit_log(&proxy, "error", format!("Failed to save config: {e}"));
                }
            }
        }

        "load_songs" => {
            let dlc_name = msg.dlc_name.clone();
            let (browser, dlc_opt, folders, out_dir, preview_index) = {
                let st = state.lock().unwrap();
                let dlc = st.dlcs.iter().find(|d| d.name == dlc_name).cloned();
                let folders = st.folders_by_dlc.get(&dlc_name).cloned().unwrap_or_default();
                (
                    st.browser.clone(),
                    dlc,
                    folders,
                    PathBuf::from(&st.cfg.output_dir),
                    st.preview_index.clone(),
                )
            };
            let (Some(browser), Some(dlc)) = (browser, dlc_opt) else {
                return;
            };
            let state_cl = state.clone();
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                match browser.songs(&dlc, false).await {
                    Ok(songs) => {
                        if let Ok(mut st) = state_cl.lock() {
                            st.songs_by_dlc.insert(dlc.name.clone(), songs.clone());
                        }
                        emit_songs_loaded(
                            &browser,
                            &out_dir,
                            &dlc,
                            &folders,
                            &songs,
                            &preview_index,
                            &proxy_cl,
                        );
                    }
                    Err(e) => {
                        emit_log(
                            &proxy_cl,
                            "error",
                            format!("Failed to load songs for {}: {e}", dlc.name),
                        );
                    }
                }
            });
        }

        "load_all_songs" => {
            let (browser, dlcs, cached_entries, already_loaded, folders_map, out_dir, preview_index) = {
                let mut st = state.lock().unwrap();
                if st.catalog_loading {
                    return;
                }
                let Some(b) = st.browser.clone() else {
                    return;
                };
                st.catalog_loading = true;
                let loaded: HashSet<String> = st.songs_by_dlc.keys().cloned().collect();
                let cached: Vec<(Dlc, Vec<Song>)> = st
                    .dlcs
                    .iter()
                    .filter_map(|d| {
                        st.songs_by_dlc
                            .get(&d.name)
                            .map(|songs| (d.clone(), songs.clone()))
                    })
                    .collect();
                (
                    b,
                    st.dlcs.clone(),
                    cached,
                    loaded,
                    st.folders_by_dlc.clone(),
                    PathBuf::from(&st.cfg.output_dir),
                    st.preview_index.clone(),
                )
            };

            for (dlc, songs) in &cached_entries {
                let folders = folders_map.get(&dlc.name).map(|v| v.as_slice()).unwrap_or(&[]);
                emit_songs_loaded(
                    &browser,
                    &out_dir,
                    dlc,
                    folders,
                    songs,
                    &preview_index,
                    &proxy,
                );
            }

            let pending: Vec<Dlc> = dlcs
                .iter()
                .filter(|d| !already_loaded.contains(&d.name))
                .cloned()
                .collect();
            let total = dlcs.len();
            let initial_done = total.saturating_sub(pending.len());

            if pending.is_empty() {
                let updated_wb = {
                    let mut st = state.lock().unwrap();
                    st.catalog_loading = false;
                    let all_songs: Vec<Song> = st.songs_by_dlc.values().flatten().cloned().collect();
                    let p_idx = st.preview_index.clone();
                    let cfg_c = st.cfg.clone();
                    st.sheet_workbook.as_mut().map(|wb| {
                        rematch_sheet_with_songs_and_index(wb, &all_songs, &p_idx, &cfg_c);
                        wb.clone()
                    })
                };
                if let Some(wb) = updated_wb {
                    emit(
                        &proxy,
                        serde_json::json!({
                            "type": "sheet_loaded",
                            "workbook": wb,
                        }),
                    );
                }
                emit(
                    &proxy,
                    serde_json::json!({
                        "type": "catalog_ready",
                        "loaded": total,
                        "total": total,
                    }),
                );
                return;
            }

            emit_log(
                &proxy,
                "info",
                format!("Indexing songs across {} remaining DLC(s)...", pending.len()),
            );

            let state_cl = state.clone();
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                let mut completed = initial_done;
                let mut stream = stream::iter(pending)
                    .map(|dlc| {
                        let b = browser.clone();
                        async move {
                            let res = b.songs(&dlc, false).await;
                            (dlc, res)
                        }
                    })
                    .buffer_unordered(8);

                while let Some((dlc, res)) = stream.next().await {
                    completed += 1;
                    if let Ok(songs) = res {
                        let folders = folders_map.get(&dlc.name).cloned().unwrap_or_default();
                        if let Ok(mut st) = state_cl.lock() {
                            st.songs_by_dlc.insert(dlc.name.clone(), songs.clone());
                        }
                        emit_songs_loaded(
                            &browser,
                            &out_dir,
                            &dlc,
                            &folders,
                            &songs,
                            &preview_index,
                            &proxy_cl,
                        );
                    }
                    emit(
                        &proxy_cl,
                        serde_json::json!({
                            "type": "catalog_progress",
                            "loaded": completed,
                            "total": total,
                            "dlc_name": dlc.name,
                        }),
                    );
                }

                let updated_wb = {
                    let mut st = state_cl.lock().unwrap();
                    st.catalog_loading = false;
                    let all_songs: Vec<Song> = st.songs_by_dlc.values().flatten().cloned().collect();
                    let p_idx = st.preview_index.clone();
                    let cfg_c = st.cfg.clone();
                    st.sheet_workbook.as_mut().map(|wb| {
                        rematch_sheet_with_songs_and_index(wb, &all_songs, &p_idx, &cfg_c);
                        wb.clone()
                    })
                };
                if let Some(wb) = updated_wb {
                    emit(
                        &proxy_cl,
                        serde_json::json!({
                            "type": "sheet_loaded",
                            "workbook": wb,
                        }),
                    );
                }
                emit(
                    &proxy_cl,
                    serde_json::json!({
                        "type": "catalog_ready",
                        "loaded": total,
                        "total": total,
                    }),
                );
                emit_log(
                    &proxy_cl,
                    "ok",
                    format!("Catalog index complete across {total} DLC(s)"),
                );
            });
        }

        "load_folder_children" => {
            let prefix = normalise_prefix(&msg.prefix);
            let node_id = msg.node_id.clone();
            let (browser, out_dir) = {
                let st = state.lock().unwrap();
                (st.browser.clone(), PathBuf::from(&st.cfg.output_dir))
            };
            let Some(browser) = browser else {
                return;
            };
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                match browser.api.list_children(&prefix).await {
                    Ok((sub_prefixes, files)) => {
                        let mut folders_out: Vec<serde_json::Value> = sub_prefixes
                            .into_iter()
                            .map(|p| {
                                let name = name_from_key(&p).to_string();
                                let loc = inspect_folder(&browser, &out_dir, &p, None);
                                serde_json::json!({
                                    "name": name,
                                    "prefix": p,
                                    "local": loc,
                                })
                            })
                            .collect();
                        folders_out.sort_by(|a, b| {
                            natural_cmp(
                                a["name"].as_str().unwrap_or(""),
                                b["name"].as_str().unwrap_or(""),
                            )
                        });

                        let files_out: Vec<serde_json::Value> = files
                            .iter()
                            .take(400)
                            .map(|f| {
                                let loc = inspect_remote_file(&browser, &out_dir, f);
                                serde_json::json!({
                                    "key": f.key,
                                    "name": name_from_key(&f.key),
                                    "size": f.size,
                                    "local": loc.as_str(),
                                })
                            })
                            .collect();

                        emit(
                            &proxy_cl,
                            serde_json::json!({
                                "type": "folder_children_loaded",
                                "node_id": node_id,
                                "prefix": prefix,
                                "folders": folders_out,
                                "files": files_out,
                            }),
                        );
                    }
                    Err(e) => {
                        emit_log(&proxy_cl, "warn", format!("Could not list {prefix}: {e}"));
                    }
                }
            });
        }

        "inspect_node" => {
            let prefix = normalise_prefix(&msg.prefix);
            let kind = msg.kind.clone();
            let dlc_name = msg.dlc_name.clone();
            let song_title = msg.song_title.clone();
            let gear_id = msg.gear_id.clone();
            let category = msg.category.clone();
            let display_name = msg.display_name.clone();
            let accent_color = msg.accent_color.clone();
            let (browser, out_dir, dlc_opt, folders_opt, songs_opt, eyecatch_map, preview_index) = {
                let st = state.lock().unwrap();
                (
                    st.browser.clone(),
                    PathBuf::from(&st.cfg.output_dir),
                    st.dlcs.iter().find(|d| d.name == dlc_name).cloned(),
                    st.folders_by_dlc.get(&dlc_name).cloned(),
                    st.songs_by_dlc.get(&dlc_name).cloned(),
                    st.eyecatch_map.clone(),
                    st.preview_index.clone(),
                )
            };
            let Some(browser) = browser else {
                return;
            };
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                if kind == "gear" {
                    emit_gear_inspector(
                        &browser,
                        &out_dir,
                        &proxy_cl,
                        &prefix,
                        &gear_id,
                        &category,
                        &display_name,
                        &accent_color,
                    )
                    .await;
                    return;
                }

                let rel_path = rel_to_slash(&browser.local_rel_path(&prefix));

                if kind == "song" {
                    match browser.api.list_objects(&prefix).await {
                        Ok(objs) => {
                            let total_bytes: u64 = objs.iter().map(|o| o.size).sum();
                            let song_obj = songs_opt
                                .as_ref()
                                .and_then(|list| {
                                    list.iter()
                                        .find(|s| s.title == song_title || s.prefix == prefix)
                                })
                                .cloned()
                                .unwrap_or_else(|| {
                                    build_song_from_objs(&dlc_name, &song_title, &prefix, &objs)
                                });
                            let local = inspect_song(&browser, &out_dir, &song_obj);
                            let media = resolve_song_media(
                                browser.cfg(),
                                &song_obj,
                                &preview_index,
                                Some(&objs),
                            );
                            let dlc_eye = dlc_eyecatch_key(
                                browser.cfg(),
                                &song_obj.dlc,
                                &eyecatch_map,
                            );

                            let files_json =
                                serialize_song_files(&browser, &out_dir, &prefix, &objs);

                            emit(
                                &proxy_cl,
                                serde_json::json!({
                                    "type": "inspector_loaded",
                                    "kind": "song",
                                    "prefix": prefix,
                                    "rel_path": rel_path,
                                    "dlc_name": song_obj.dlc,
                                    "song_title": song_obj.title,
                                    "song_id_num": song_obj.song_id_num(),
                                    "song": song_obj,
                                    "media": media,
                                    "dlc_eyecatch_key": dlc_eye,
                                    "local": local,
                                    "folders": [],
                                    "files": files_json,
                                    "total_bytes": total_bytes,
                                }),
                            );
                        }
                        Err(e) => {
                            emit_log(&proxy_cl, "warn", format!("Inspector error: {e}"));
                        }
                    }
                    return;
                }

                match browser.api.list_children(&prefix).await {
                    Ok((sub_prefixes, files)) => {
                        let total_bytes: u64 = files.iter().map(|f| f.size).sum();
                        let local = if kind == "dlc" {
                            if let Some(ref d) = dlc_opt {
                                inspect_dlc(
                                    &browser,
                                    &out_dir,
                                    d,
                                    folders_opt.as_deref().unwrap_or(&[]),
                                    songs_opt.as_deref(),
                                )
                            } else {
                                inspect_folder(&browser, &out_dir, &prefix, None)
                            }
                        } else {
                            inspect_folder(&browser, &out_dir, &prefix, None)
                        };

                        let mut folders_json: Vec<serde_json::Value> = sub_prefixes
                            .into_iter()
                            .map(|p| {
                                let name = name_from_key(&p).to_string();
                                let loc = inspect_folder(&browser, &out_dir, &p, None);
                                serde_json::json!({
                                    "name": name,
                                    "prefix": p,
                                    "local": loc,
                                })
                            })
                            .collect();
                        folders_json.sort_by(|a, b| {
                            natural_cmp(
                                a["name"].as_str().unwrap_or(""),
                                b["name"].as_str().unwrap_or(""),
                            )
                        });

                        let files_json: Vec<serde_json::Value> = files
                            .iter()
                            .map(|o| {
                                let rel = rel_to_slash(&browser.local_rel_path(&o.key));
                                let st = inspect_remote_file(&browser, &out_dir, o);
                                serde_json::json!({
                                    "key": o.key,
                                    "name": name_from_key(&o.key),
                                    "display_name": name_from_key(&o.key),
                                    "rel_path": rel,
                                    "size": o.size,
                                    "etag": o.etag,
                                    "local": st.as_str(),
                                    "matches_filter": browser.cfg().matches_file_filter(&o.key),
                                })
                            })
                            .collect();

                        emit(
                            &proxy_cl,
                            serde_json::json!({
                                "type": "inspector_loaded",
                                "kind": kind,
                                "prefix": prefix,
                                "rel_path": rel_path,
                                "local": local,
                                "folders": folders_json,
                                "files": files_json,
                                "total_bytes": total_bytes,
                            }),
                        );
                    }
                    Err(e) => {
                        emit_log(&proxy_cl, "warn", format!("Inspector error: {e}"));
                    }
                }
            });
        }

        "load_sheet" => {
            let force = msg.force;
            let (browser, loaded_songs, preview_index, cached_wb) = {
                let st = state.lock().unwrap();
                let all_songs: Vec<Song> = st.songs_by_dlc.values().flatten().cloned().collect();
                (
                    st.browser.clone(),
                    all_songs,
                    st.preview_index.clone(),
                    if !force { st.sheet_workbook.clone() } else { None },
                )
            };
            if let Some(mut wb) = cached_wb {
                let cfg_c = { state.lock().unwrap().cfg.clone() };
                rematch_sheet_with_songs_and_index(&mut wb, &loaded_songs, &preview_index, &cfg_c);
                emit(
                    &proxy,
                    serde_json::json!({
                        "type": "sheet_loaded",
                        "workbook": wb,
                    }),
                );
                return;
            }
            let Some(browser) = browser else {
                emit(
                    &proxy,
                    serde_json::json!({
                        "type": "sheet_error",
                        "error": "Connect to stash before loading the spreadsheet.",
                    }),
                );
                return;
            };
            let state_cl = state.clone();
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                match load_sheet_workbook(&browser.api, !force).await {
                    Ok(mut wb) => {
                        let (songs_now, p_idx_now, cfg_now) = {
                            let st = state_cl.lock().unwrap();
                            (
                                st.songs_by_dlc.values().flatten().cloned().collect::<Vec<_>>(),
                                st.preview_index.clone(),
                                st.cfg.clone(),
                            )
                        };
                        rematch_sheet_with_songs_and_index(
                            &mut wb,
                            &songs_now,
                            &p_idx_now,
                            &cfg_now,
                        );
                        if let Ok(mut st) = state_cl.lock() {
                            st.sheet_workbook = Some(wb.clone());
                        }
                        emit(
                            &proxy_cl,
                            serde_json::json!({
                                "type": "sheet_loaded",
                                "workbook": wb,
                            }),
                        );
                    }
                    Err(e) => {
                        emit_log(&proxy_cl, "warn", format!("Sheet load failed: {e}"));
                        emit(
                            &proxy_cl,
                            serde_json::json!({
                                "type": "sheet_error",
                                "error": e.to_string(),
                            }),
                        );
                    }
                }
            });
        }

        "inspect_song_popup" => {
            let row_index = msg.row_index;
            let sheet_name = msg.sheet_name.clone();
            let song_id = msg.song_id;
            let song_code = msg.song_code.clone();
            let title_en = msg.title_en.clone();
            let title_kr = msg.title_kr.clone();
            let dlc_label = msg.dlc.clone();
            let artist = msg.artist.clone();
            let matched_prefix = msg.matched_prefix.clone();
            let matched_dlc = msg.matched_dlc.clone();
            let matched_song_id = msg.matched_song_id.clone();

            let (browser, out_dir, dlcs, songs_by_dlc, preview_index, eyecatch_map) = {
                let st = state.lock().unwrap();
                (
                    st.browser.clone(),
                    PathBuf::from(&st.cfg.output_dir),
                    st.dlcs.clone(),
                    st.songs_by_dlc.clone(),
                    st.preview_index.clone(),
                    st.eyecatch_map.clone(),
                )
            };

            let Some(browser) = browser else {
                emit(
                    &proxy,
                    serde_json::json!({
                        "type": "song_popup_loaded",
                        "in_stash": false,
                        "row_index": row_index,
                        "sheet_name": sheet_name,
                        "song_id": song_id,
                        "song_code": song_code,
                        "title_en": title_en,
                        "title_kr": title_kr,
                        "dlc": dlc_label,
                        "artist": artist,
                        "chart_files": [],
                        "preview_files": [],
                    }),
                );
                return;
            };

            let state_cl = state.clone();
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                let mut resolved_prefix = if !matched_prefix.trim().is_empty() {
                    Some(normalise_prefix(&matched_prefix))
                } else {
                    None
                };
                let mut resolved_dlc = if !matched_dlc.trim().is_empty() {
                    matched_dlc.clone()
                } else {
                    dlc_label.clone()
                };
                let mut cached_song: Option<Song> = None;

                if let Some(sid) = song_id {
                    'outer: for (dname, list) in &songs_by_dlc {
                        for s in list {
                            if s.song_id_num() == Some(sid) {
                                resolved_prefix = Some(s.prefix.clone());
                                resolved_dlc = dname.clone();
                                cached_song = Some(s.clone());
                                break 'outer;
                            }
                        }
                    }
                    if resolved_prefix.is_none() {
                        if let Some((pfx, dlc_from_idx)) =
                            infer_song_prefix_from_index(browser.cfg(), sid, &preview_index)
                        {
                            resolved_prefix = Some(pfx);
                            if !dlc_from_idx.is_empty() {
                                resolved_dlc = dlc_from_idx;
                            }
                        }
                    }
                    if resolved_prefix.is_none() && !dlc_label.trim().is_empty() {
                        if let Some(dlc_obj) = find_matching_dlc(&dlcs, &dlc_label) {
                            if let Ok(scanned) = browser.songs(&dlc_obj, false).await {
                                if let Some(found) = scanned.iter().find(|s| s.song_id_num() == Some(sid)) {
                                    resolved_prefix = Some(found.prefix.clone());
                                    resolved_dlc = dlc_obj.name.clone();
                                    cached_song = Some(found.clone());
                                }
                                let folders = {
                                    let mut st = state_cl.lock().unwrap();
                                    st.songs_by_dlc.insert(dlc_obj.name.clone(), scanned.clone());
                                    st.folders_by_dlc
                                        .get(&dlc_obj.name)
                                        .cloned()
                                        .unwrap_or_default()
                                };
                                emit_songs_loaded(
                                    &browser,
                                    &out_dir,
                                    &dlc_obj,
                                    &folders,
                                    &scanned,
                                    &preview_index,
                                    &proxy_cl,
                                );
                            }
                        }
                    }
                }

                let Some(prefix) = resolved_prefix else {
                    emit(
                        &proxy_cl,
                        serde_json::json!({
                            "type": "song_popup_loaded",
                            "in_stash": false,
                            "row_index": row_index,
                            "sheet_name": sheet_name,
                            "song_id": song_id,
                            "song_code": song_code,
                            "title_en": title_en,
                            "title_kr": title_kr,
                            "dlc": dlc_label,
                            "artist": artist,
                            "matched_song_id": Option::<String>::None,
                            "matched_dlc": Option::<String>::None,
                            "matched_prefix": Option::<String>::None,
                            "local": LocalSummary::missing(),
                            "media": SongMediaKeys::default(),
                            "dlc_eyecatch_key": dlc_eyecatch_key(browser.cfg(), &dlc_label, &eyecatch_map),
                            "chart_files": [],
                            "preview_files": [],
                            "total_bytes": 0,
                        }),
                    );
                    return;
                };

                let objs = browser.api.list_objects(&prefix).await.unwrap_or_default();
                let total_bytes: u64 = objs.iter().map(|o| o.size).sum();
                let song_title_fallback = name_from_key(&prefix).to_string();
                let song_obj = cached_song.unwrap_or_else(|| {
                    build_song_from_objs(&resolved_dlc, &song_title_fallback, &prefix, &objs)
                });
                let local = inspect_song(&browser, &out_dir, &song_obj);
                let media =
                    resolve_song_media(browser.cfg(), &song_obj, &preview_index, Some(&objs));
                let dlc_eye = dlc_eyecatch_key(browser.cfg(), &song_obj.dlc, &eyecatch_map);
                let all_files = serialize_song_files(&browser, &out_dir, &prefix, &objs);
                let chart_files: Vec<serde_json::Value> = all_files
                    .iter()
                    .filter(|f| f["group"].as_str() != Some("preview"))
                    .cloned()
                    .collect();
                let preview_files: Vec<serde_json::Value> = all_files
                    .iter()
                    .filter(|f| f["group"].as_str() == Some("preview"))
                    .cloned()
                    .collect();

                emit(
                    &proxy_cl,
                    serde_json::json!({
                        "type": "song_popup_loaded",
                        "in_stash": true,
                        "row_index": row_index,
                        "sheet_name": sheet_name,
                        "song_id": song_id,
                        "song_code": song_code,
                        "title_en": title_en,
                        "title_kr": title_kr,
                        "dlc": dlc_label,
                        "artist": artist,
                        "matched_song_id": if matched_song_id.is_empty() { song_obj.id() } else { matched_song_id },
                        "matched_dlc": song_obj.dlc,
                        "matched_prefix": prefix,
                        "song": song_obj,
                        "local": local,
                        "media": media,
                        "dlc_eyecatch_key": dlc_eye,
                        "chart_files": chart_files,
                        "preview_files": preview_files,
                        "total_bytes": total_bytes,
                    }),
                );
            });
        }

        "load_gears_assets" => {
            let force = msg.force;
            let (browser, out_dir, dlcs, folders_by_dlc, cached) = {
                let st = state.lock().unwrap();
                (
                    st.browser.clone(),
                    PathBuf::from(&st.cfg.output_dir),
                    st.dlcs.clone(),
                    st.folders_by_dlc.clone(),
                    if !force && !st.gear_entries.is_empty() {
                        Some(st.gear_entries.clone())
                    } else {
                        None
                    },
                )
            };
            if let Some(entries) = cached {
                emit(
                    &proxy,
                    serde_json::json!({
                        "type": "gears_assets_loaded",
                        "entries": entries,
                    }),
                );
                return;
            }
            let Some(browser) = browser else {
                return;
            };
            let state_cl = state.clone();
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                match load_gears_assets_full(&browser, &out_dir, &dlcs, &folders_by_dlc).await {
                    Ok(entries) => {
                        if let Ok(mut st) = state_cl.lock() {
                            st.gear_entries = entries.clone();
                        }
                        emit(
                            &proxy_cl,
                            serde_json::json!({
                                "type": "gears_assets_loaded",
                                "entries": entries,
                            }),
                        );
                    }
                    Err(e) => {
                        emit_log(&proxy_cl, "warn", format!("Failed loading Gears & Assets: {e}"));
                    }
                }
            });
        }

        "inspect_gear" => {
            let prefix = normalise_prefix(&msg.prefix);
            let gear_id = msg.gear_id.clone();
            let category = msg.category.clone();
            let display_name = msg.display_name.clone();
            let accent_color = msg.accent_color.clone();
            let (browser, out_dir) = {
                let st = state.lock().unwrap();
                (st.browser.clone(), PathBuf::from(&st.cfg.output_dir))
            };
            let Some(browser) = browser else {
                return;
            };
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                emit_gear_inspector(
                    &browser,
                    &out_dir,
                    &proxy_cl,
                    &prefix,
                    &gear_id,
                    &category,
                    &display_name,
                    &accent_color,
                )
                .await;
            });
        }

        "pick_output_dir" => {
            let start_dir = {
                let st = state.lock().unwrap();
                PathBuf::from(&st.cfg.output_dir)
            };
            let state_cl = state.clone();
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                let mut dlg = rfd::AsyncFileDialog::new().set_title("Choose download save folder");
                if start_dir.is_dir() {
                    dlg = dlg.set_directory(&start_dir);
                }
                if let Some(picked) = dlg.pick_folder().await {
                    let chosen = picked.path().to_string_lossy().into_owned();
                    {
                        let mut st = state_cl.lock().unwrap();
                        st.cfg.output_dir = chosen.clone();
                        let _ = save_config(&mut st.cfg, None, true);
                        sync_browser_cfg(&mut st);
                    }
                    emit(
                        &proxy_cl,
                        serde_json::json!({
                            "type": "output_dir_updated",
                            "output_dir": chosen,
                        }),
                    );
                    spawn_refresh_local_status(state_cl.clone(), proxy_cl.clone());
                    spawn_local_audit(state_cl, proxy_cl);
                }
            });
        }

        "set_output_dir" => {
            if let Some(ref dir) = msg.output_dir {
                if !dir.trim().is_empty() {
                    {
                        let mut st = state.lock().unwrap();
                        st.cfg.output_dir = dir.trim().to_string();
                        let _ = save_config(&mut st.cfg, None, true);
                        sync_browser_cfg(&mut st);
                    }
                    let state_cl = state.clone();
                    let proxy_cl = proxy.clone();
                    rt.spawn(async move {
                        spawn_refresh_local_status(state_cl.clone(), proxy_cl.clone());
                        spawn_local_audit(state_cl, proxy_cl);
                    });
                }
            }
        }

        "open_path" => {
            let (root, resolved_rel) = {
                let st = state.lock().unwrap();
                let rel = if !msg.rel_path.is_empty() {
                    msg.rel_path.clone()
                } else if !msg.prefix.is_empty() {
                    if let Some(ref b) = st.browser {
                        rel_to_slash(&b.local_rel_path(&msg.prefix))
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                };
                (PathBuf::from(&st.cfg.output_dir), rel)
            };
            let target = if resolved_rel.is_empty() {
                root.clone()
            } else {
                let candidate = root.join(resolved_rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                if candidate.exists() {
                    candidate
                } else {
                    root.clone()
                }
            };
            let _ = std::fs::create_dir_all(&root);
            open_in_os(&target);
        }

        "open_exact_file" => {
            if !msg.abs_path.is_empty() {
                let p = PathBuf::from(&msg.abs_path);
                if p.exists() {
                    reveal_in_os(&p);
                }
            }
        }

        "run_local_audit" => {
            let state_cl = state.clone();
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                spawn_local_audit(state_cl, proxy_cl);
            });
        }

        "clean_part_files" => {
            let out_dir = {
                let st = state.lock().unwrap();
                PathBuf::from(&st.cfg.output_dir)
            };
            let target = if msg.rel_path.trim().is_empty() {
                None
            } else {
                Some(msg.rel_path.trim().to_string())
            };
            let state_cl = state.clone();
            let proxy_cl = proxy.clone();
            rt.spawn(async move {
                let out_cl = out_dir.clone();
                let res = tokio::task::spawn_blocking(move || {
                    delete_part_files(&out_cl, target.as_deref())
                })
                .await;
                match res {
                    Ok(Ok(count)) => {
                        emit_log(&proxy_cl, "ok", format!("Removed {count} .part file(s)"));
                        emit(
                            &proxy_cl,
                            serde_json::json!({
                                "type": "toast",
                                "msg": format!("Removed {count} .part file(s)."),
                            }),
                        );
                        spawn_refresh_local_status(state_cl.clone(), proxy_cl.clone());
                        spawn_local_audit(state_cl, proxy_cl);
                    }
                    Ok(Err(e)) => {
                        emit_log(&proxy_cl, "error", format!("Failed removing .part files: {e}"));
                        emit(
                            &proxy_cl,
                            serde_json::json!({ "type": "toast", "msg": e.to_string() }),
                        );
                    }
                    Err(e) => {
                        emit_log(&proxy_cl, "error", format!("Cleanup task failed: {e}"));
                    }
                }
            });
        }

        "start_download" => {
            let (browser, mut cfg_snap, all_dlcs, songs_cache, folders_map, preview_index) = {
                let mut st = state.lock().unwrap();
                apply_msg_to_cfg(&mut st.cfg, &msg);
                sync_browser_cfg(&mut st);
                let _ = save_config(&mut st.cfg, None, true);
                (
                    st.browser.clone(),
                    st.cfg.clone(),
                    st.dlcs.clone(),
                    st.songs_by_dlc.clone(),
                    st.folders_by_dlc.clone(),
                    st.preview_index.clone(),
                )
            };
            if let Some(m_only) = msg.job_missing_only {
                cfg_snap.missing_only = m_only;
            }
            let Some(browser) = browser else {
                return;
            };
            let out_dir_snap = PathBuf::from(&cfg_snap.output_dir);

            let action = msg.action.clone();
            let dlc_names = msg.dlc_names.clone();
            let explicit_songs: Vec<Song> = msg.songs.into_iter().map(Song::from).collect();
            let prefixes = msg.prefixes.clone();
            let explicit_files: Vec<RemoteObject> = msg
                .files
                .into_iter()
                .map(|f| RemoteObject {
                    key: f.key,
                    size: f.size,
                    etag: f.etag,
                    uploaded: String::new(),
                })
                .collect();

            let state_cl = state.clone();
            let proxy_cl = proxy.clone();
            let rt_cl = rt.clone();
            rt.spawn(async move {
                let plan_res: Result<DownloadPlan, crate::core::error::StashError> = async {
                    let picked_dlcs: Vec<Dlc> = all_dlcs
                        .iter()
                        .filter(|d| dlc_names.contains(&d.name))
                        .cloned()
                        .collect();

                    match action.as_str() {
                        "songs" | "songs_mv" => {
                            let mut songs = explicit_songs;
                            for s in &mut songs {
                                if s.chart_prefix.is_none() {
                                    if let Some(cached) = songs_cache.get(&s.dlc) {
                                        if let Some(found) = cached
                                            .iter()
                                            .find(|x| x.prefix == s.prefix || x.title == s.title)
                                        {
                                            *s = found.clone();
                                        }
                                    }
                                }
                            }
                            let covered_dlcs: HashSet<String> =
                                songs.iter().map(|s| s.dlc.clone()).collect();
                            for dlc in &picked_dlcs {
                                if !covered_dlcs.contains(&dlc.name) {
                                    if let Some(cached) = songs_cache.get(&dlc.name) {
                                        songs.extend(cached.clone());
                                    } else {
                                        let fetched = browser.songs(dlc, false).await?;
                                        if let Ok(mut st) = state_cl.lock() {
                                            st.songs_by_dlc
                                                .insert(dlc.name.clone(), fetched.clone());
                                        }
                                        let folders = folders_map
                                            .get(&dlc.name)
                                            .map(|v| v.as_slice())
                                            .unwrap_or(&[]);
                                        emit_songs_loaded(
                                            &browser,
                                            &out_dir_snap,
                                            dlc,
                                            folders,
                                            &fetched,
                                            &preview_index,
                                            &proxy_cl,
                                        );
                                        songs.extend(fetched);
                                    }
                                }
                            }
                            let whole = action == "songs_mv"
                                || cfg_snap.file_filter == "videos_only"
                                || songs.iter().any(|s| !s.has_chart_folder());
                            Ok(DownloadPlan::songs_of(songs, whole))
                        }
                        "preview" => {
                            let mut songs = explicit_songs;
                            for s in &mut songs {
                                if s.preview_prefix.is_none() {
                                    if let Some(cached) = songs_cache.get(&s.dlc) {
                                        if let Some(found) = cached
                                            .iter()
                                            .find(|x| x.prefix == s.prefix || x.title == s.title)
                                        {
                                            *s = found.clone();
                                        }
                                    }
                                }
                                if s.preview_prefix.is_none() && !s.prefix.is_empty() {
                                    s.preview_prefix =
                                        Some(format!("{}Preview/", normalise_prefix(&s.prefix)));
                                    s.has_preview = true;
                                }
                            }
                            let covered_dlcs: HashSet<String> =
                                songs.iter().map(|s| s.dlc.clone()).collect();
                            for dlc in &picked_dlcs {
                                if !covered_dlcs.contains(&dlc.name) {
                                    if let Some(cached) = songs_cache.get(&dlc.name) {
                                        songs.extend(cached.clone());
                                    } else {
                                        let fetched = browser.songs(dlc, false).await?;
                                        if let Ok(mut st) = state_cl.lock() {
                                            st.songs_by_dlc
                                                .insert(dlc.name.clone(), fetched.clone());
                                        }
                                        let folders = folders_map
                                            .get(&dlc.name)
                                            .map(|v| v.as_slice())
                                            .unwrap_or(&[]);
                                        emit_songs_loaded(
                                            &browser,
                                            &out_dir_snap,
                                            dlc,
                                            folders,
                                            &fetched,
                                            &preview_index,
                                            &proxy_cl,
                                        );
                                        songs.extend(fetched);
                                    }
                                }
                            }
                            Ok(DownloadPlan::previews_of(songs))
                        }
                        "gear" => {
                            if !explicit_files.is_empty() {
                                Ok(DownloadPlan::files_of(explicit_files))
                            } else {
                                Ok(DownloadPlan::folders_of(prefixes))
                            }
                        }
                        "assets" => Ok(DownloadPlan::assets_of(picked_dlcs)),
                        "dlc" => Ok(DownloadPlan::dlc_of(picked_dlcs, true)),
                        "folder" => Ok(DownloadPlan::folders_of(prefixes)),
                        "files" => Ok(DownloadPlan::files_of(explicit_files)),
                        other => Err(crate::core::error::StashError::Other(format!(
                            "Unknown download action: {other}"
                        ))),
                    }
                }
                .await;

                let plan = match plan_res {
                    Ok(p) => p,
                    Err(e) => {
                        emit_log(&proxy_cl, "error", format!("Failed to prepare plan: {e}"));
                        emit(
                            &proxy_cl,
                            serde_json::json!({ "type": "toast", "msg": format!("Plan error: {e}") }),
                        );
                        return;
                    }
                };

                let label = plan.describe();
                let job_id = {
                    let mut st = state_cl.lock().unwrap();
                    let id = st.next_job_id;
                    st.next_job_id += 1;
                    st.transfer_queue.push_back(QueuedJob {
                        id,
                        label: label.clone(),
                        action: action.clone(),
                        plan: Some(plan),
                        direct_items: None,
                        cfg_snapshot: cfg_snap,
                    });
                    id
                };

                emit_queue_state(&state_cl, &proxy_cl);
                let already_running = state_cl.lock().unwrap().transfer_running;
                if already_running {
                    emit_log(&proxy_cl, "info", format!("Queued #{job_id}: {label}"));
                    emit(
                        &proxy_cl,
                        serde_json::json!({
                            "type": "toast",
                            "msg": format!("Queued: {label}"),
                        }),
                    );
                } else {
                    ensure_queue_runner(state_cl, proxy_cl, rt_cl);
                }
            });
        }

        "remove_queued" => {
            let removed = {
                let mut st = state.lock().unwrap();
                let before = st.transfer_queue.len();
                st.transfer_queue.retain(|j| j.id != msg.job_id);
                before != st.transfer_queue.len()
            };
            if removed {
                emit_queue_state(&state, &proxy);
            }
        }

        "clear_queue" => {
            {
                let mut st = state.lock().unwrap();
                st.transfer_queue.clear();
            }
            emit_queue_state(&state, &proxy);
            emit(
                &proxy,
                serde_json::json!({ "type": "toast", "msg": "Cleared pending queue." }),
            );
        }

        "retry_failed" => {
            let retry_job = {
                let mut st = state.lock().unwrap();
                let found = st
                    .transfer_history
                    .iter()
                    .find(|h| h.id == msg.job_id)
                    .cloned();
                if let Some(h) = found {
                    if h.failed_items.is_empty() {
                        None
                    } else {
                        let id = st.next_job_id;
                        st.next_job_id += 1;
                        let mut cfg_snap = st.cfg.clone();
                        if !h.output_dir.is_empty() {
                            cfg_snap.output_dir = h.output_dir.clone();
                        }
                        let q = QueuedJob {
                            id,
                            label: format!("Retry: {}", h.label),
                            action: "retry".to_string(),
                            plan: None,
                            direct_items: Some(h.failed_items),
                            cfg_snapshot: cfg_snap,
                        };
                        st.transfer_queue.push_back(q.clone());
                        Some(q)
                    }
                } else {
                    None
                }
            };

            if let Some(job) = retry_job {
                emit_queue_state(&state, &proxy);
                emit_log(&proxy, "info", format!("Queued {}", job.label));
                ensure_queue_state_runner(state, proxy, rt);
            }
        }

        "cancel" => {
            let mut cancelled_any = false;
            if let Ok(st) = state.lock() {
                if let Some(ref cancel) = st.transfer_cancel {
                    cancel.cancel();
                    cancelled_any = true;
                }
                if let Some(ref cancel) = st.scan_cancel {
                    cancel.cancel();
                    cancelled_any = true;
                }
            }
            if cancelled_any {
                emit_log(&proxy, "warn", "Cancelling active operation...");
            }
        }

        _ => {}
    }
}

fn ensure_queue_state_runner(
    state: Arc<Mutex<BackendState>>,
    proxy: EventLoopProxy<GuiEvent>,
    rt: Handle,
) {
    let running = state.lock().unwrap().transfer_running;
    if !running {
        ensure_queue_runner(state, proxy, rt);
    }
}

fn ensure_queue_runner(
    state: Arc<Mutex<BackendState>>,
    proxy: EventLoopProxy<GuiEvent>,
    rt: Handle,
) {
    {
        let mut st = state.lock().unwrap();
        if st.transfer_running {
            return;
        }
        st.transfer_running = true;
    }
    emit_busy_state(&state, &proxy);

    rt.spawn(async move {
        loop {
            let next_job = {
                let mut st = state.lock().unwrap();
                match st.transfer_queue.pop_front() {
                    Some(job) => {
                        let cancel = CancellationToken::new();
                        st.transfer_cancel = Some(cancel.clone());
                        st.active_job = Some(QueuedJobSummary {
                            id: job.id,
                            label: job.label.clone(),
                            action: job.action.clone(),
                            missing_only: job.cfg_snapshot.missing_only,
                            file_filter: job.cfg_snapshot.file_filter.clone(),
                            path_mode: job.cfg_snapshot.path_mode.clone(),
                            make_zip: job.cfg_snapshot.make_zip,
                        });
                        Some((job, cancel, st.browser.clone()))
                    }
                    None => {
                        st.transfer_running = false;
                        st.transfer_cancel = None;
                        st.active_job = None;
                        None
                    }
                }
            };

            let Some((job, cancel, browser_opt)) = next_job else {
                emit_queue_state(&state, &proxy);
                emit_busy_state(&state, &proxy);
                break;
            };

            emit_queue_state(&state, &proxy);
            let Some(mut browser) = browser_opt else {
                continue;
            };
            browser.api.config = job.cfg_snapshot.clone();

            emit(
                &proxy,
                serde_json::json!({
                    "type": "xfer_plan",
                    "headline": format!("Planning: {}", job.label),
                    "detail": "Resolving remote file list",
                }),
            );
            emit_status(&proxy, "busy", format!("Planning {}...", job.label));
            emit_log(&proxy, "info", format!("Starting #{}: {}", job.id, job.label));

            let raw_items = if let Some(direct) = job.direct_items {
                Ok(direct)
            } else if let Some(ref plan) = job.plan {
                let proxy_prog = proxy.clone();
                let lbl = job.label.clone();
                browser
                    .plan(plan, move |count, detail| {
                        emit(
                            &proxy_prog,
                            serde_json::json!({
                                "type": "xfer_plan",
                                "headline": format!("Scanning {lbl} ({count} files)..."),
                                "detail": detail,
                            }),
                        );
                    })
                    .await
            } else {
                Ok(Vec::new())
            };

            let items = match raw_items {
                Ok(i) => i,
                Err(e) => {
                    emit_log(&proxy, "error", format!("Planning failed: {e}"));
                    emit_status(&proxy, "err", "Planning failed");
                    push_history(
                        &state,
                        HistoryJob {
                            id: job.id,
                            label: job.label,
                            status: "errors".to_string(),
                            files_done: 0,
                            files_skipped: 0,
                            files_failed: 1,
                            bytes_done: 0,
                            elapsed: 0.0,
                            zip_path: None,
                            output_dir: job.cfg_snapshot.output_dir.clone(),
                            errors: vec![("plan".to_string(), e.to_string())],
                            failed_items: Vec::new(),
                        },
                    );
                    emit_queue_state(&state, &proxy);
                    continue;
                }
            };

            if cancel.is_cancelled() {
                emit_log(&proxy, "warn", format!("Cancelled #{} during scan.", job.id));
                push_history(
                    &state,
                    HistoryJob {
                        id: job.id,
                        label: job.label,
                        status: "cancelled".to_string(),
                        files_done: 0,
                        files_skipped: 0,
                        files_failed: 0,
                        bytes_done: 0,
                        elapsed: 0.0,
                        zip_path: None,
                        output_dir: job.cfg_snapshot.output_dir.clone(),
                        errors: Vec::new(),
                        failed_items: Vec::new(),
                    },
                );
                emit_queue_state(&state, &proxy);
                continue;
            }

            let dest_root = PathBuf::from(&job.cfg_snapshot.output_dir);
            let (filtered_items, pre_skipped) = browser.apply_plan_filters(items, &dest_root);
            if pre_skipped > 0 {
                emit_log(
                    &proxy,
                    "dim",
                    format!("  skipped {pre_skipped} already-complete file(s) (Missing Only)"),
                );
            }

            if filtered_items.is_empty() {
                let msg_text = if pre_skipped > 0 {
                    format!("All {pre_skipped} matching files are already on disk.")
                } else {
                    "Nothing matched current selection & file filters.".to_string()
                };
                emit_log(&proxy, "ok", format!("{}: {msg_text}", job.label));
                emit(&proxy, serde_json::json!({ "type": "toast", "msg": msg_text }));
                emit_status(&proxy, "ok", "Up to date");
                push_history(
                    &state,
                    HistoryJob {
                        id: job.id,
                        label: job.label,
                        status: "complete".to_string(),
                        files_done: 0,
                        files_skipped: pre_skipped,
                        files_failed: 0,
                        bytes_done: 0,
                        elapsed: 0.0,
                        zip_path: None,
                        output_dir: job.cfg_snapshot.output_dir.clone(),
                        errors: Vec::new(),
                        failed_items: Vec::new(),
                    },
                );
                emit_queue_state(&state, &proxy);
                continue;
            }

            let total_bytes: u64 = filtered_items.iter().map(|i| i.size).sum();
            emit_log(
                &proxy,
                "info",
                format!(
                    "{}: {} file(s), {}",
                    job.label,
                    filtered_items.len(),
                    human_bytes(total_bytes)
                ),
            );

            let opts = DownloaderOptions {
                workers: job.cfg_snapshot.workers,
                verify_md5: job.cfg_snapshot.verify_md5,
                resume: job.cfg_snapshot.resume,
                overwrite: job.cfg_snapshot.overwrite,
                chart_dirs: job.cfg_snapshot.chart_dirs.clone(),
                bandwidth_limit_kbps: job.cfg_snapshot.bandwidth_limit_kbps,
                make_zip: job.cfg_snapshot.make_zip,
                zip_label: job.label.clone(),
            };

            let proxy_dl = proxy.clone();
            let result = run_download(
                browser.api.clone(),
                dest_root.clone(),
                filtered_items,
                opts,
                cancel,
                move |ev| match ev {
                    DownloadEvent::Progress(stats) => {
                        emit_status(
                            &proxy_dl,
                            "busy",
                            format!("Downloading {:.0}%", stats.percent()),
                        );
                        emit(
                            &proxy_dl,
                            serde_json::json!({
                                "type": "xfer_progress",
                                "stats": stats,
                            }),
                        );
                    }
                    DownloadEvent::FileDone {
                        rel_display,
                        bytes,
                        skipped,
                    } => {
                        if !skipped {
                            emit_log(
                                &proxy_dl,
                                "dim",
                                format!("  saved {rel_display} ({})", human_bytes(bytes)),
                            );
                        }
                    }
                    DownloadEvent::FileError { rel_display, error } => {
                        emit_log(&proxy_dl, "error", format!("  FAILED {rel_display}: {error}"));
                    }
                    DownloadEvent::Done(_) => {}
                },
            )
            .await;

            for warn in &result.warnings {
                emit_log(&proxy, "warn", format!("  {warn}"));
            }
            if let Some(ref zp) = result.zip_path {
                emit_log(&proxy, "ok", format!("  created ZIP archive: {zp}"));
            }

            let status_state = if !result.errors.is_empty() {
                "err"
            } else if result.cancelled {
                "idle"
            } else {
                "ok"
            };
            let status_word = if result.cancelled {
                "cancelled"
            } else if !result.errors.is_empty() {
                "errors"
            } else {
                "complete"
            };
            let headline = if result.cancelled {
                "Cancelled"
            } else if !result.errors.is_empty() {
                "Finished with errors"
            } else {
                "Transfer complete"
            };

            emit_status(&proxy, status_state, headline);
            emit_log(
                &proxy,
                if result.errors.is_empty() { "ok" } else { "warn" },
                format!(
                    "{headline}: {} downloaded, {} skipped, {} failed",
                    result.files_done,
                    result.files_skipped + pre_skipped,
                    result.files_failed
                ),
            );
            emit(
                &proxy,
                serde_json::json!({
                    "type": "xfer_done",
                    "result": result,
                    "pre_skipped": pre_skipped,
                }),
            );

            push_history(
                &state,
                HistoryJob {
                    id: job.id,
                    label: job.label,
                    status: status_word.to_string(),
                    files_done: result.files_done,
                    files_skipped: result.files_skipped + pre_skipped,
                    files_failed: result.files_failed,
                    bytes_done: result.bytes_done,
                    elapsed: result.elapsed,
                    zip_path: result.zip_path.clone(),
                    output_dir: job.cfg_snapshot.output_dir.clone(),
                    errors: result.errors.clone(),
                    failed_items: result.failed_items.clone(),
                },
            );
            emit_queue_state(&state, &proxy);

            spawn_refresh_local_status(state.clone(), proxy.clone());
            spawn_local_audit(state.clone(), proxy.clone());

            if job.cfg_snapshot.open_after && result.bytes_done > 0 {
                open_in_os(&dest_root);
            }
        }
    });
}

fn push_history(state: &Arc<Mutex<BackendState>>, entry: HistoryJob) {
    if let Ok(mut st) = state.lock() {
        st.transfer_history.insert(0, entry);
        if st.transfer_history.len() > 30 {
            st.transfer_history.truncate(30);
        }
    }
}

fn emit_songs_loaded(
    browser: &StashBrowser,
    out_dir: &Path,
    dlc: &Dlc,
    folders: &[FolderInfo],
    songs: &[Song],
    preview_index: &HashMap<String, SongPreviewEntry>,
    proxy: &EventLoopProxy<GuiEvent>,
) {
    let song_payloads = serialize_songs(browser, out_dir, songs, preview_index);
    let dlc_local = inspect_dlc(browser, out_dir, dlc, folders, Some(songs));
    emit(
        proxy,
        serde_json::json!({
            "type": "songs_loaded",
            "dlc_name": dlc.name,
            "songs": song_payloads,
            "dlc_local": dlc_local,
        }),
    );
}

fn serialize_songs(
    browser: &StashBrowser,
    out_dir: &Path,
    songs: &[Song],
    preview_index: &HashMap<String, SongPreviewEntry>,
) -> Vec<serde_json::Value> {
    songs
        .iter()
        .map(|s| {
            let loc = inspect_song(browser, out_dir, s);
            let media = resolve_song_media(browser.cfg(), s, preview_index, None);
            serde_json::json!({
                "id": s.id(),
                "dlc": s.dlc,
                "title": s.title,
                "prefix": s.prefix,
                "chart_prefix": s.chart_prefix,
                "chart_dir": s.chart_dir,
                "preview_prefix": s.preview_prefix,
                "has_preview": s.has_preview,
                "has_chart": s.has_chart_folder(),
                "song_id_num": s.song_id_num(),
                "subfolders": s.subfolders,
                "local": loc,
                "media": media,
            })
        })
        .collect()
}

fn build_song_from_objs(dlc_name: &str, title: &str, prefix: &str, objs: &[RemoteObject]) -> Song {
    let mut chart_prefix: Option<String> = None;
    let mut chart_dir: Option<String> = None;
    let mut preview_prefix: Option<String> = None;
    let mut sub_set: HashSet<String> = HashSet::new();
    let norm_p = normalise_prefix(prefix);

    for obj in objs {
        if let Some(rest) = obj.key.strip_prefix(&norm_p) {
            if let Some((first, _)) = rest.split_once('/') {
                if !first.is_empty() {
                    sub_set.insert(first.to_string());
                    let nk = norm_key(first);
                    if chart_prefix.is_none()
                        && (nk == "chartogg" || nk == "chartandogg" || nk == "chart")
                    {
                        chart_prefix = Some(format!("{norm_p}{first}/"));
                        chart_dir = Some(first.to_string());
                    } else if preview_prefix.is_none() && nk == "preview" {
                        preview_prefix = Some(format!("{norm_p}{first}/"));
                    }
                }
            }
        }
    }
    let mut subfolders: Vec<String> = sub_set.into_iter().collect();
    subfolders.sort_by(|a, b| natural_cmp(a, b));
    let has_preview = preview_prefix.is_some();
    let song_id_num = parse_song_id_num(title);
    Song {
        dlc: dlc_name.to_string(),
        title: title.to_string(),
        prefix: norm_p,
        chart_prefix,
        chart_dir,
        subfolders,
        song_id_num,
        preview_prefix,
        has_preview,
    }
}

fn classify_song_file(rel: &str) -> (&'static str, &'static str) {
    let lower = rel.to_ascii_lowercase();
    let fname = name_from_key(&lower);
    let group = if lower.starts_with("preview/") || lower.contains("/preview/") {
        "preview"
    } else if lower.starts_with("chart") || is_full_video_key(&lower) {
        "chart"
    } else {
        "root"
    };
    let tag = if is_full_video_key(&lower) {
        "MV"
    } else if fname.ends_with(".pt") {
        "CHART"
    } else if fname.ends_with("_mv.bin") {
        "BIN"
    } else if fname == "eyecatch.png" {
        "EYECATCH"
    } else if fname.starts_with("song_pic_f_") && fname.ends_with(".png") {
        "COVER"
    } else if fname.ends_with(".png") || fname.ends_with(".jpg") || fname.ends_with(".webp") {
        "IMG"
    } else if fname.ends_with("_preview.ogg") || (group == "preview" && fname.ends_with(".ogg")) {
        "OGG"
    } else if fname.ends_with("_preview.webm") || fname.ends_with(".webm") {
        "WEBM"
    } else if fname.ends_with(".ogg") || fname.ends_with(".wav") || fname.ends_with(".mp3") {
        "AUDIO"
    } else if fname.ends_with(".json") {
        "JSON"
    } else {
        "FILE"
    };
    (group, tag)
}

fn serialize_song_files(
    browser: &StashBrowser,
    out_dir: &Path,
    prefix: &str,
    objs: &[RemoteObject],
) -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = objs
        .iter()
        .filter(|o| !o.key.ends_with('/'))
        .map(|o| {
            let rel = rel_to_slash(&browser.local_rel_path(&o.key));
            let display_name = o.key.strip_prefix(prefix).unwrap_or(&o.key).to_string();
            let (group, tag) = classify_song_file(&display_name);
            let st = inspect_remote_file(browser, out_dir, o);
            serde_json::json!({
                "key": o.key,
                "name": name_from_key(&o.key),
                "display_name": display_name,
                "rel_path": rel,
                "size": o.size,
                "etag": o.etag,
                "local": st.as_str(),
                "group": group,
                "tag": tag,
                "matches_filter": browser.cfg().matches_file_filter(&o.key),
            })
        })
        .collect();
    out.sort_by(|a, b| {
        let ga = a["group"].as_str().unwrap_or("");
        let gb = b["group"].as_str().unwrap_or("");
        ga.cmp(gb).then_with(|| {
            natural_cmp(
                a["display_name"].as_str().unwrap_or(""),
                b["display_name"].as_str().unwrap_or(""),
            )
        })
    });
    out
}

fn infer_song_prefix_from_index(
    cfg: &Config,
    song_id: u32,
    preview_index: &HashMap<String, SongPreviewEntry>,
) -> Option<(String, String)> {
    let entry = preview_index.get(&song_id.to_string())?;
    let sample = entry
        .eyecatch
        .as_deref()
        .or(entry.cover.as_deref())
        .or(entry.preview_ogg.as_deref())
        .or(entry.preview_webm.as_deref())?;
    let full = asset_key(cfg, sample);
    let (song_base, _) = full.split_once("/Preview/").or_else(|| full.split_once("/preview/"))?;
    let prefix = normalise_prefix(song_base);
    let dlc_root = cfg.dlc_root_prefix();
    let dlc = prefix
        .strip_prefix(&dlc_root)
        .unwrap_or(&prefix)
        .split('/')
        .next()
        .unwrap_or("")
        .to_string();
    Some((prefix, dlc))
}

fn find_matching_dlc(dlcs: &[Dlc], sheet_dlc: &str) -> Option<Dlc> {
    let norm_sheet = norm_key(sheet_dlc);
    let trimmed = norm_sheet.strip_suffix("pack").unwrap_or(&norm_sheet);
    dlcs.iter()
        .find(|d| {
            let nd = norm_key(&d.name);
            nd == norm_sheet || nd == trimmed
        })
        .cloned()
}

fn rematch_sheet_with_songs_and_index(
    workbook: &mut SheetWorkbook,
    songs: &[Song],
    preview_index: &HashMap<String, SongPreviewEntry>,
    cfg: &Config,
) {
    match_sheet_to_songs(workbook, songs);
    for tab in &mut workbook.sheets {
        for row in &mut tab.rows {
            if row.matched_prefix.is_none() {
                if let Some(sid) = row.song_id {
                    if let Some((pfx, dlc_name)) =
                        infer_song_prefix_from_index(cfg, sid, preview_index)
                    {
                        let title = name_from_key(&pfx).to_string();
                        row.matched_prefix = Some(pfx);
                        row.matched_dlc = Some(dlc_name.clone());
                        row.matched_song_id = Some(format!("{dlc_name}/{title}"));
                    }
                }
            }
        }
    }
}

fn classify_gear_file_tag(name: &str) -> &'static str {
    let l = name.to_ascii_lowercase();
    if l.ends_with(".json") {
        "JSON"
    } else if l.contains("judge") {
        "JUDGE"
    } else if l.contains("bg") || l.contains("background") {
        "BG"
    } else if l.contains("frame") || l.contains("line") {
        "FRAME"
    } else if l.contains("cue") {
        "CUE"
    } else if l.contains("score") || l.contains("slot") || l.contains("hud") {
        "HUD"
    } else if l.contains("note") {
        "NOTE"
    } else if l.contains("deco") || l.contains("char") {
        "DECO"
    } else if l.ends_with(".png") || l.ends_with(".jpg") || l.ends_with(".webp") {
        "IMG"
    } else {
        "FILE"
    }
}

async fn load_gears_assets_full(
    browser: &StashBrowser,
    output_dir: &Path,
    dlcs: &[Dlc],
    folders_by_dlc: &HashMap<String, Vec<FolderInfo>>,
) -> crate::core::error::StashResult<Vec<GearAssetEntry>> {
    let mut entries = load_gears_assets(browser, output_dir, dlcs, Some(folders_by_dlc)).await?;
    let cfg = browser.cfg();
    let index_key = asset_key(cfg, "Assets/LocalAssets/index.json");
    if let Ok(resp) = browser.api.open_object(&index_key, 0).await {
        if resp.status() == reqwest::StatusCode::OK || resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            if let Ok(bytes) = resp.bytes().await {
                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    if let Some(obj) = val.as_object() {
                        let existing_prefixes: HashSet<String> =
                            entries.iter().map(|e| e.prefix.clone()).collect();
                        let mut seen = existing_prefixes;
                        for (arr_key, cat_name, default_color) in [
                            ("technikaSkins", "Technika Skins", "#4CA6FF"),
                            ("technikaThemes", "Technika Themes", "#5AB2FF"),
                        ] {
                            if let Some(arr) = obj.get(arr_key).and_then(|v| v.as_array()) {
                                for item in arr {
                                    let raw_prefix = item
                                        .get("prefix")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or_default();
                                    if raw_prefix.is_empty() {
                                        continue;
                                    }
                                    let prefix = normalise_prefix(&asset_key(cfg, raw_prefix));
                                    if !seen.insert(prefix.clone()) {
                                        continue;
                                    }
                                    let id = item
                                        .get("id")
                                        .and_then(|v| v.as_str())
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or_else(|| name_from_key(&prefix))
                                        .to_string();
                                    let display_name = item
                                        .get("displayName")
                                        .and_then(|v| v.as_str())
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or(&id)
                                        .to_string();
                                    let accent_color = item
                                        .get("accentColor")
                                        .and_then(|v| v.as_str())
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or(default_color)
                                        .to_string();
                                    let file_count = item
                                        .get("fileCount")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0)
                                        as usize;
                                    let thumbnail_key = item
                                        .get("previewLayerKey")
                                        .and_then(|v| v.as_str())
                                        .filter(|s| !s.trim().is_empty())
                                        .map(|k| asset_key(cfg, k));
                                    let local_status =
                                        inspect_folder(browser, output_dir, &prefix, None);
                                    entries.push(GearAssetEntry {
                                        id,
                                        display_name,
                                        category: cat_name.to_string(),
                                        accent_color,
                                        file_count,
                                        prefix,
                                        thumbnail_key,
                                        preview_type: "skin".to_string(),
                                        preview_layers: Vec::new(),
                                        preview_audio_key: None,
                                        files: Vec::new(),
                                        local_status,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Also load Assets/Organized/index.json (Gears, Notes, Skins, Fonts, Emoticons, UI, VFX, etc.)
    let org_key = asset_key(cfg, "Assets/Organized/index.json");
    if let Ok(resp) = browser.api.open_object(&org_key, 0).await {
        if resp.status() == reqwest::StatusCode::OK || resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            if let Ok(bytes) = resp.bytes().await {
                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    if let Some(arr) = val.get("items").and_then(|v| v.as_array()) {
                        let mut seen: HashSet<String> = entries.iter().map(|e| e.prefix.clone()).collect();
                        for item in arr {
                            let raw_prefix = item.get("prefix").and_then(|v| v.as_str()).unwrap_or_default();
                            if raw_prefix.is_empty() {
                                continue;
                            }
                            let prefix = normalise_prefix(&asset_key(cfg, raw_prefix));
                            if !seen.insert(prefix.clone()) {
                                continue;
                            }
                            let id = item.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or_else(|| name_from_key(&prefix)).to_string();
                            let display_name = item.get("displayName").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(&id).to_string();
                            let category = item.get("category").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("Assets").to_string();
                            let preview_type = item.get("previewType").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let accent_color = item.get("accentColor").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("#4EA8DE").to_string();
                            let file_count = item.get("fileCount").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                            let thumbnail_key = item.get("thumbnailKey").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()).map(|k| asset_key(cfg, k));
                            let preview_audio_key = item.get("previewAudioKey").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()).map(|k| asset_key(cfg, k));
                            let preview_layers: Vec<String> = item
                                .get("previewLayers")
                                .and_then(|v| v.as_array())
                                .map(|a| a.iter().filter_map(|x| x.as_str()).map(|k| asset_key(cfg, k)).collect())
                                .unwrap_or_default();
                            let local_status = inspect_folder(browser, output_dir, &prefix, None);
                            entries.push(GearAssetEntry {
                                id,
                                display_name,
                                category,
                                accent_color,
                                file_count,
                                prefix,
                                thumbnail_key,
                                preview_type,
                                preview_layers,
                                preview_audio_key,
                                files: Vec::new(),
                                local_status,
                            });
                        }
                    }
                }
            }
        }
    }
    entries.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| natural_cmp(&a.display_name, &b.display_name))
    });
    Ok(entries)
}

#[allow(clippy::too_many_arguments)]
async fn emit_gear_inspector(
    browser: &StashBrowser,
    out_dir: &Path,
    proxy: &EventLoopProxy<GuiEvent>,
    prefix: &str,
    gear_id: &str,
    category: &str,
    display_name: &str,
    accent_color: &str,
) {
    let rel_path = rel_to_slash(&browser.local_rel_path(prefix));
    match browser.api.list_objects(prefix).await {
        Ok(objs) => {
            let total_bytes: u64 = objs.iter().map(|o| o.size).sum();
            let local = inspect_folder(browser, out_dir, prefix, Some(total_bytes));

            let mut resolved_display = display_name.to_string();
            let mut resolved_accent = accent_color.to_string();
            let mut modes: Vec<String> = Vec::new();
            let mut preview_layers: Vec<String> = Vec::new();
            let mut gear_manifest: Option<serde_json::Value> = None;
            let mut gear_animations: Option<serde_json::Value> = None;

            for o in &objs {
                let n = name_from_key(&o.key).to_ascii_lowercase();
                if n.ends_with(".webp") || n.ends_with(".gif") || n.ends_with(".mp4") {
                    preview_layers.push(o.key.clone());
                }
            }

            let file_keys: HashSet<&str> = objs.iter().map(|o| o.key.as_str()).collect();
            let manifest_obj = objs.iter().find(|o| {
                let n = name_from_key(&o.key).to_ascii_lowercase();
                n == "manifest.json" || n == "theme.json"
            });

            if let Some(m_obj) = manifest_obj {
                if m_obj.size <= 512 * 1024 {
                    if let Ok(resp) = browser.api.open_object(&m_obj.key, 0).await {
                        if resp.status() == reqwest::StatusCode::OK || resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
                            if let Ok(bytes) = resp.bytes().await {
                                if let Ok(val) =
                                    serde_json::from_slice::<serde_json::Value>(&bytes)
                                {
                                    gear_manifest = Some(val.clone());
                                    if let Some(dn) =
                                        val.get("displayName").and_then(|v| v.as_str())
                                    {
                                        if !dn.is_empty() {
                                            resolved_display = dn.to_string();
                                        }
                                    }
                                    if let Some(ac) =
                                        val.get("accentColor").and_then(|v| v.as_str())
                                    {
                                        if !ac.is_empty() {
                                            resolved_accent = ac.to_string();
                                        }
                                    }
                                    if let Some(m_obj) = val.get("modes").and_then(|v| v.as_object())
                                    {
                                        modes = m_obj.keys().cloned().collect();
                                        modes.sort();
                                    }
                                    let push_rel = |rel: &str, out: &mut Vec<String>| {
                                        let cand = format!("{prefix}{rel}");
                                        if file_keys.contains(cand.as_str()) && !out.contains(&cand)
                                        {
                                            out.push(cand);
                                        }
                                    };
                                    if let Some(bg_f) = val
                                        .get("bg")
                                        .and_then(|v| v.get("file"))
                                        .and_then(|v| v.as_str())
                                    {
                                        push_rel(bg_f, &mut preview_layers);
                                    }
                                    if let Some(layers) =
                                        val.get("frameLayers").and_then(|v| v.as_array())
                                    {
                                        for l in layers {
                                            if let Some(f) =
                                                l.get("file").and_then(|v| v.as_str())
                                            {
                                                push_rel(f, &mut preview_layers);
                                            }
                                        }
                                    }
                                    if let Some(jl_f) = val
                                        .get("judgmentLine")
                                        .and_then(|v| v.get("file"))
                                        .and_then(|v| v.as_str())
                                    {
                                        push_rel(jl_f, &mut preview_layers);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if let Some(a_obj) = objs
                .iter()
                .find(|o| name_from_key(&o.key).eq_ignore_ascii_case("animations.json"))
            {
                if a_obj.size <= 2 * 1024 * 1024 {
                    if let Ok(resp) = browser.api.open_object(&a_obj.key, 0).await {
                        if resp.status() == reqwest::StatusCode::OK
                            || resp.status() == reqwest::StatusCode::PARTIAL_CONTENT
                        {
                            if let Ok(bytes) = resp.bytes().await {
                                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes)
                                {
                                    gear_animations = Some(val);
                                }
                            }
                        }
                    }
                }
            }

            if preview_layers.is_empty() {
                for o in &objs {
                    let lower = o.key.to_ascii_lowercase();
                    if lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".webp") {
                        preview_layers.push(o.key.clone());
                        if preview_layers.len() >= 4 {
                            break;
                        }
                    }
                }
            }

            let files_json: Vec<serde_json::Value> = objs
                .iter()
                .filter(|o| !o.key.ends_with('/'))
                .map(|o| {
                    let rel = rel_to_slash(&browser.local_rel_path(&o.key));
                    let disp = o.key.strip_prefix(prefix).unwrap_or(&o.key).to_string();
                    let st = inspect_remote_file(browser, out_dir, o);
                    serde_json::json!({
                        "key": o.key,
                        "name": name_from_key(&o.key),
                        "display_name": disp,
                        "rel_path": rel,
                        "size": o.size,
                        "etag": o.etag,
                        "local": st.as_str(),
                        "tag": classify_gear_file_tag(&disp),
                        "matches_filter": browser.cfg().matches_file_filter(&o.key),
                    })
                })
                .collect();

            emit(
                proxy,
                serde_json::json!({
                    "type": "inspector_loaded",
                    "kind": "gear",
                    "gear_id": gear_id,
                    "category": category,
                    "display_name": if resolved_display.is_empty() { name_from_key(prefix) } else { &resolved_display },
                    "accent_color": if resolved_accent.is_empty() { "#7aa8e8" } else { &resolved_accent },
                    "prefix": prefix,
                    "rel_path": rel_path,
                    "local": local,
                    "folders": [],
                    "files": files_json,
                    "total_bytes": total_bytes,
                    "preview_layers": preview_layers,
                    "modes": modes,
                    "gear_manifest": gear_manifest,
                    "gear_animations": gear_animations,
                }),
            );
        }
        Err(e) => {
            emit_log(proxy, "warn", format!("Gear inspector error: {e}"));
        }
    }
}

fn spawn_connect(
    state: Arc<Mutex<BackendState>>,
    proxy: EventLoopProxy<GuiEvent>,
    rt: Handle,
) {
    let (cfg, size_sem, cancel) = {
        let mut st = state.lock().unwrap();
        if st.scan_busy {
            return;
        }
        st.scan_busy = true;
        let cancel = CancellationToken::new();
        st.scan_cancel = Some(cancel.clone());
        st.dlcs.clear();
        st.folders_by_dlc.clear();
        st.songs_by_dlc.clear();
        st.eyecatch_map = DlcEyecatchMap::default();
        st.preview_index.clear();
        st.sheet_workbook = None;
        st.gear_entries.clear();
        (st.cfg.clone(), st.size_sem.clone(), cancel)
    };

    emit_busy_state(&state, &proxy);
    emit(
        &proxy,
        serde_json::json!({ "type": "scan_reset", "url": cfg.api_url }),
    );
    emit_status(&proxy, "busy", "Connecting...");
    emit_log(&proxy, "info", format!("Connecting to {}...", cfg.api_url));

    rt.spawn(async move {
        let api = match StashApi::new(cfg.clone()).await {
            Ok(a) => a,
            Err(e) => {
                emit_status(&proxy, "err", "Auth / setup required");
                emit_log(&proxy, "error", format!("Connection failed: {e}"));
                if let Ok(mut st) = state.lock() {
                    st.scan_busy = false;
                    st.scan_cancel = None;
                }
                emit_busy_state(&state, &proxy);
                return;
            }
        };

        let info = match api.ping().await {
            Ok(i) => i,
            Err(e) => {
                emit_status(&proxy, "err", "Connection failed");
                emit_log(
                    &proxy,
                    "error",
                    format!("Worker unreachable or rejected request: {e}"),
                );
                if let Ok(mut st) = state.lock() {
                    st.scan_busy = false;
                    st.scan_cancel = None;
                }
                emit_busy_state(&state, &proxy);
                return;
            }
        };

        let email = api.signed_in_email.clone();
        emit_log(
            &proxy,
            "ok",
            format!(
                "Connected to Worker v{} (scope {:?}){}",
                if info.version.is_empty() { "?" } else { &info.version },
                info.scope,
                if email.is_empty() {
                    String::new()
                } else {
                    format!(" as {email}")
                }
            ),
        );
        emit_status(&proxy, "busy", "Scanning DLCs...");

        let browser = StashBrowser::new(api);
        let (dlcs_res, eyecatch_map, preview_index) = tokio::join!(
            browser.dlcs(true),
            fetch_dlc_eyecatch_map(&browser.api),
            fetch_song_preview_index(&browser.api),
        );
        let dlcs = match dlcs_res {
            Ok(d) => d,
            Err(e) => {
                emit_status(&proxy, "err", "Scan failed");
                emit_log(&proxy, "error", format!("Failed listing DLCs: {e}"));
                if let Ok(mut st) = state.lock() {
                    st.scan_busy = false;
                    st.scan_cancel = None;
                }
                emit_busy_state(&state, &proxy);
                return;
            }
        };

        {
            let mut st = state.lock().unwrap();
            st.browser = Some(browser.clone());
            st.dlcs = dlcs.clone();
            st.eyecatch_map = eyecatch_map.clone();
            st.preview_index = preview_index.clone();
        }

        emit(
            &proxy,
            serde_json::json!({
                "type": "assets_meta_loaded",
                "root_prefix": cfg.root_prefix,
                "eyecatch_map": eyecatch_map,
                "preview_index": preview_index,
            }),
        );

        let total = dlcs.len();
        let out_dir = PathBuf::from(&cfg.output_dir);

        let fetched: Vec<(Dlc, Vec<FolderInfo>)> = stream::iter(dlcs.clone())
            .map(|dlc| {
                let b = browser.clone();
                async move {
                    let folders = b.dlc_folders(&dlc).await.unwrap_or_default();
                    (dlc, folders)
                }
            })
            .buffered(12)
            .collect()
            .await;

        let mut size_prefixes = Vec::new();

        for (idx, (dlc, folders)) in fetched.into_iter().enumerate() {
            if cancel.is_cancelled() {
                break;
            }
            let dlc_local = inspect_dlc(&browser, &out_dir, &dlc, &folders, None);
            let folders_json: Vec<serde_json::Value> = folders
                .iter()
                .map(|f| {
                    let f_loc = inspect_folder(&browser, &out_dir, &f.prefix, None);
                    if !f.is_song_container {
                        size_prefixes.push(f.prefix.clone());
                    }
                    serde_json::json!({
                        "name": f.name,
                        "prefix": f.prefix,
                        "parent": f.parent,
                        "is_song_container": f.is_song_container,
                        "local": f_loc,
                    })
                })
                .collect();

            size_prefixes.push(dlc.prefix.clone());

            if let Ok(mut st) = state.lock() {
                st.folders_by_dlc.insert(dlc.name.clone(), folders);
            }

            let eyecatch_key = dlc_eyecatch_key(browser.cfg(), &dlc.name, &eyecatch_map);
            emit_status(
                &proxy,
                "busy",
                format!("Scanning {}/{total} · {}", idx + 1, dlc.name),
            );
            emit(
                &proxy,
                serde_json::json!({
                    "type": "dlc_added",
                    "index": idx + 1,
                    "total": total,
                    "dlc": {
                        "name": dlc.name,
                        "prefix": dlc.prefix,
                        "eyecatch_key": eyecatch_key,
                        "local": dlc_local,
                        "folders": folders_json,
                    }
                }),
            );
        }

        let status_label = if !email.is_empty() {
            format!("{total} DLCs · {email}")
        } else {
            format!("Connected · {total} DLCs")
        };
        emit_status(&proxy, "ok", status_label);
        emit_log(&proxy, "ok", format!("Scan complete: {total} DLC(s)"));
        emit(
            &proxy,
            serde_json::json!({
                "type": "scan_done",
                "count": total,
                "signed_in_email": email,
            }),
        );
        if let Ok(mut st) = state.lock() {
            st.scan_busy = false;
            st.scan_cancel = None;
        }
        emit_busy_state(&state, &proxy);
        spawn_local_audit(state.clone(), proxy.clone());

        for prefix in size_prefixes {
            let sem = size_sem.clone();
            let b = browser.clone();
            let p_cl = proxy.clone();
            tokio::spawn(async move {
                let Ok(_permit) = sem.acquire().await else {
                    return;
                };
                if let Ok(bytes) = b.prefix_size(&prefix, true).await {
                    emit(
                        &p_cl,
                        serde_json::json!({
                            "type": "size_updated",
                            "prefix": prefix,
                            "bytes": bytes,
                        }),
                    );
                }
            });
        }
    });
}

fn spawn_local_audit(state: Arc<Mutex<BackendState>>, proxy: EventLoopProxy<GuiEvent>) {
    let (browser, out_dir, chart_dirs, dlcs, folders_map, songs_map) = {
        let st = state.lock().unwrap();
        (
            st.browser.clone(),
            PathBuf::from(&st.cfg.output_dir),
            st.cfg.chart_dirs.clone(),
            st.dlcs.clone(),
            st.folders_by_dlc.clone(),
            st.songs_by_dlc.clone(),
        )
    };

    tokio::task::spawn_blocking(move || {
        let report = audit_local_library(
            browser.as_ref(),
            &out_dir,
            &chart_dirs,
            &dlcs,
            &folders_map,
            &songs_map,
        );
        emit(
            &proxy,
            serde_json::json!({
                "type": "local_audit_loaded",
                "report": report,
            }),
        );
    });
}

fn spawn_refresh_local_status(state: Arc<Mutex<BackendState>>, proxy: EventLoopProxy<GuiEvent>) {
    let (browser, out_dir, dlcs, folders_map, songs_map) = {
        let st = state.lock().unwrap();
        (
            st.browser.clone(),
            PathBuf::from(&st.cfg.output_dir),
            st.dlcs.clone(),
            st.folders_by_dlc.clone(),
            st.songs_by_dlc.clone(),
        )
    };
    let Some(browser) = browser else {
        return;
    };

    tokio::task::spawn_blocking(move || {
        let mut dlc_statuses: HashMap<String, LocalSummary> = HashMap::new();
        let mut folder_statuses: HashMap<String, LocalSummary> = HashMap::new();
        let mut song_statuses: HashMap<String, LocalSummary> = HashMap::new();

        for dlc in &dlcs {
            let folders = folders_map.get(&dlc.name).cloned().unwrap_or_default();
            let songs = songs_map.get(&dlc.name);
            dlc_statuses.insert(
                dlc.name.clone(),
                inspect_dlc(
                    &browser,
                    &out_dir,
                    dlc,
                    &folders,
                    songs.map(|v| v.as_slice()),
                ),
            );
            for f in &folders {
                folder_statuses.insert(
                    f.prefix.clone(),
                    inspect_folder(&browser, &out_dir, &f.prefix, None),
                );
            }
            if let Some(song_list) = songs {
                for s in song_list {
                    song_statuses.insert(s.id(), inspect_song(&browser, &out_dir, s));
                }
            }
        }

        emit(
            &proxy,
            serde_json::json!({
                "type": "local_status_refreshed",
                "dlcs": dlc_statuses,
                "folders": folder_statuses,
                "songs": song_statuses,
            }),
        );
    });
}

fn open_in_os(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

fn reveal_in_os(path: &Path) {
    #[cfg(windows)]
    {
        if path.is_file() {
            let arg = format!("/select,{}", path.to_string_lossy());
            let _ = std::process::Command::new("explorer").arg(arg).spawn();
        } else {
            let _ = std::process::Command::new("explorer").arg(path).spawn();
        }
    }
    #[cfg(not(windows))]
    {
        open_in_os(path.parent().unwrap_or(path));
    }
}
