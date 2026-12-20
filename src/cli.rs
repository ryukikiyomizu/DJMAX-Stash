use crate::core::api::StashApi;
use crate::core::auth::uses_cloudflare_access;
use crate::core::browser::{auto_detect_layout, Dlc, DownloadItem, DownloadPlan, Song, StashBrowser};
use crate::core::config::{load_config, save_config, Config, ConfigOverrides};
use crate::core::downloader::{run_download, DownloadEvent, DownloadStats, DownloaderOptions};
use crate::core::error::StashError;
use crate::core::library::{inspect_dlc, inspect_song};
use crate::core::util::{
    human_bytes, human_duration, normalise_prefix, APP_NAME, APP_VERSION, DEFAULT_DLC_DIR,
    DEFAULT_SONG_DIR,
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use clap::{Args, Parser, Subcommand};
use rand::RngCore;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;

#[derive(Parser, Debug, Clone)]
#[command(
    name = "DJMAX-Stash",
    version = APP_VERSION,
    about = "DJMAX Stash — Native Rust desktop & CLI downloader for Cloudflare R2 + Zero Trust Access"
)]
pub struct AppCli {
    #[command(flatten)]
    pub common: CommonFlags,

    /// Point at the local mock server (starts an in-process demo server automatically if none is running)
    #[arg(long)]
    pub demo: bool,

    /// Start GUI without automatically connecting
    #[arg(long)]
    pub no_autoconnect: bool,

    /// Print deployment setup instructions and exit
    #[arg(long)]
    pub setup_help: bool,

    /// Run headless self-test checks and exit (no window)
    #[arg(long)]
    pub selftest: bool,

    #[command(subcommand)]
    pub command: Option<CliCommand>,
}

#[derive(Args, Debug, Clone, Default)]
pub struct CommonFlags {
    /// Worker URL (e.g. https://fursekai.app)
    #[arg(long, global = true)]
    pub api_url: Option<String>,

    /// App bearer token (for self-hosted non-Access deployments)
    #[arg(long, global = true)]
    pub token: Option<String>,

    /// Root prefix inside bucket (e.g. "djmax/" or "")
    #[arg(long, global = true, num_args = 0..=1, default_missing_value = "")]
    pub root_prefix: Option<String>,

    /// Folder holding DLC directories (e.g. "By_DLC")
    #[arg(long, global = true)]
    pub dlc_dir: Option<String>,

    /// Song container folder inside each DLC (e.g. "Songs")
    #[arg(long, global = true)]
    pub song_dir: Option<String>,

    /// Local output directory where files are saved
    #[arg(short = 'o', long = "output", global = true)]
    pub output_dir: Option<String>,

    /// Parallel download workers (1..16)
    #[arg(short = 'j', long = "jobs", global = true)]
    pub workers: Option<usize>,

    /// Explicit config.json file path
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,

    /// Skip MD5 checksum verification
    #[arg(long, global = true)]
    pub no_verify: bool,

    /// Re-download existing files even if sizes match
    #[arg(long, global = true)]
    pub overwrite: bool,

    /// Skip files that already exist with matching size on disk
    #[arg(long, global = true)]
    pub missing_only: bool,

    /// File type filter preset (all, charts_audio, charts_only, audio_only, videos_only)
    #[arg(long, global = true)]
    pub filter: Option<String>,

    /// Exclude file extensions (repeatable or comma-separated, e.g. --exclude-ext mp4,bik)
    #[arg(long, global = true)]
    pub exclude_ext: Vec<String>,

    /// Cap download bandwidth in KB/s (0 = unlimited)
    #[arg(long, global = true)]
    pub max_speed_kbps: Option<u64>,

    /// Output folder mapping mode (preserve, dlc_root, flat_songs, flat_all_songs)
    #[arg(long, global = true)]
    pub path_mode: Option<String>,

    /// Bundle downloaded files into a ZIP archive upon completion
    #[arg(long, global = true)]
    pub zip: bool,

    /// Reduce progress bar output
    #[arg(short = 'q', long, global = true)]
    pub quiet: bool,
}

#[derive(Subcommand, Debug, Clone)]
pub enum CliCommand {
    /// Show DLCs, local status badges, sizes, and optionally songs
    List {
        #[arg(long)]
        dlc: Vec<String>,
        #[arg(long)]
        songs: bool,
    },
    /// Download Chart and OGG folders (excludes MV)
    Songs {
        #[arg(long)]
        dlc: Vec<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        song: Vec<String>,
        /// Include the whole song folder (with MV)
        #[arg(long)]
        with_mv: bool,
    },
    /// Download Gears / Other Assets (excludes Songs)
    Assets {
        #[arg(long)]
        dlc: Vec<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        folder: Vec<String>,
    },
    /// Download whole DLC folders (assets + songs)
    Dlc {
        #[arg(long)]
        dlc: Vec<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        no_songs: bool,
    },
    /// Download an arbitrary bucket folder prefix
    Folder {
        prefix: String,
    },
    /// Diagnose connection, authentication, and auto-detect bucket layout
    Doctor {
        #[arg(long)]
        save_detected: bool,
    },
    /// Generate a strong random APP_TOKEN for self-hosted Cloudflare Workers
    NewToken {
        #[arg(long, default_value_t = 43)]
        length: usize,
    },
    /// Package a standalone Windows friends folder & ZIP (DJMAX-Stash.exe + cloudflared + config.json)
    Package {
        #[arg(long, default_value = "https://fursekai.app")]
        package_url: String,
        #[arg(long, default_value = "")]
        package_token: String,
        #[arg(long, default_value = "", num_args = 0..=1, default_missing_value = "")]
        package_root_prefix: String,
        #[arg(long, default_value = DEFAULT_DLC_DIR)]
        package_dlc_dir: String,
        #[arg(long, default_value = DEFAULT_SONG_DIR)]
        package_song_dir: String,
        #[arg(long, default_value = "dist/DJMAX-Stash-for-friends")]
        out_dir: PathBuf,
    },
}

pub fn build_config_from_cli(cli: &AppCli) -> Config {
    let ov = ConfigOverrides {
        api_url: cli.common.api_url.clone(),
        token: cli.common.token.clone(),
        root_prefix: cli.common.root_prefix.clone(),
        dlc_dir: cli.common.dlc_dir.clone(),
        song_dir: cli.common.song_dir.clone(),
        output_dir: cli.common.output_dir.clone(),
        workers: cli.common.workers,
        verify_md5: if cli.common.no_verify {
            Some(false)
        } else {
            None
        },
        overwrite: if cli.common.overwrite {
            Some(true)
        } else {
            None
        },
        missing_only: if cli.common.missing_only {
            Some(true)
        } else {
            None
        },
        file_filter: cli.common.filter.clone(),
        exclude_extensions: if cli.common.exclude_ext.is_empty() {
            None
        } else {
            Some(cli.common.exclude_ext.clone())
        },
        include_extensions: None,
        bandwidth_limit_kbps: cli.common.max_speed_kbps,
        path_mode: cli.common.path_mode.clone(),
        make_zip: if cli.common.zip { Some(true) } else { None },
    };
    let mut cfg = load_config(cli.common.config.as_deref(), Some(&ov), true);
    if cli.demo {
        if cli.common.api_url.is_none() {
            cfg.api_url = "http://127.0.0.1:8787".to_string();
        }
        if cli.common.token.is_none() {
            cfg.token = "dev-token".to_string();
        }
        if cli.common.root_prefix.is_none() {
            cfg.root_prefix = "djmax/".to_string();
        }
        if cli.common.dlc_dir.is_none() {
            cfg.dlc_dir = DEFAULT_DLC_DIR.to_string();
        }
        if cli.common.song_dir.is_none() {
            cfg.song_dir = DEFAULT_SONG_DIR.to_string();
        }
    }
    cfg.normalised()
}

pub fn setup_help_text() -> String {
    [
        "To connect DJMAX Stash:",
        "",
        "  Option A — Invited Friends (https://fursekai.app):",
        "    1. Ensure your email is on the Cloudflare Zero Trust Access invite list.",
        "    2. Open DJMAX-Stash.exe and click 'Sign in' (top right).",
        "    3. Enter your invited email in the browser and paste the one-time PIN.",
        "",
        "  Option B — Self-Hosted Cloudflare Worker:",
        "    1. Deploy worker/worker.js to Cloudflare Workers with an R2 binding named BUCKET.",
        "    2. Set APP_TOKEN via 'wrangler secret put APP_TOKEN' (generate one with 'DJMAX-Stash new-token').",
        "    3. Enter your Worker URL + APP_TOKEN in the Connection drawer and click 'Test & Connect'.",
    ]
    .join("\n")
}

pub async fn run_selftest(cfg: &Config) -> i32 {
    println!("{APP_NAME} {APP_VERSION} self-test");
    println!(
        "  config      : {}",
        if cfg.source_path.is_empty() {
            "(defaults)"
        } else {
            &cfg.source_path
        }
    );
    println!("  output dir  : {}", cfg.output_dir);
    println!(
        "  api url     : {}",
        if cfg.api_url.is_empty() {
            "(not set)"
        } else {
            &cfg.api_url
        }
    );

    let mut failures = 0;

    let fake_dlc = Dlc {
        name: "Arcaea".to_string(),
        prefix: "djmax/By_DLC/Arcaea/".to_string(),
    };
    let fake_song = Song {
        dlc: "Arcaea".to_string(),
        title: "Halcyon [222]".to_string(),
        prefix: "djmax/By_DLC/Arcaea/Songs/Halcyon [222]/".to_string(),
        chart_prefix: Some("djmax/By_DLC/Arcaea/Songs/Halcyon [222]/Chart and OGG/".to_string()),
        chart_dir: Some("Chart and OGG".to_string()),
        subfolders: vec!["Chart and OGG".to_string()],
        song_id_num: Some(222),
        preview_prefix: None,
        has_preview: false,
    };

    let plans = [
        ("songs", DownloadPlan::songs_of(vec![fake_song.clone()], false)),
        ("song_folder", DownloadPlan::songs_of(vec![fake_song], true)),
        ("assets", DownloadPlan::assets_of(vec![fake_dlc.clone()])),
        ("dlc", DownloadPlan::dlc_of(vec![fake_dlc], true)),
        (
            "folder",
            DownloadPlan::folders_of(vec!["djmax/By_DLC/Arcaea/Gears/".to_string()]),
        ),
    ];
    for (name, plan) in plans {
        println!("  plan {name:<12}: ok - {}", plan.describe());
    }

    if !cfg.api_url.is_empty() {
        match StashApi::new(cfg.clone()).await {
            Ok(api) => match api.ping().await {
                Ok(_info) => {
                    let browser = StashBrowser::new(api);
                    match browser.dlcs(true).await {
                        Ok(dlcs) => {
                            println!("  connection  : ok - {} DLC(s)", dlcs.len());
                        }
                        Err(e) => {
                            failures += 1;
                            println!("  connection  : FAILED listing DLCs - {e}");
                        }
                    }
                }
                Err(e) => {
                    failures += 1;
                    println!("  connection  : FAILED ping - {e}");
                }
            },
            Err(e) => {
                failures += 1;
                println!("  connection  : FAILED init - {e}");
            }
        }
    } else {
        println!("  connection  : skipped (no api_url configured)");
    }

    if failures == 0 {
        println!("PASS");
        0
    } else {
        println!("{failures} FAILURE(S)");
        1
    }
}

pub async fn run_cli_command(cli: &AppCli, cmd: &CliCommand) -> i32 {
    let mut cfg = build_config_from_cli(cli);

    match cmd {
        CliCommand::NewToken { length } => {
            let byte_len = (*length).max(16);
            let mut raw = vec![0u8; byte_len];
            rand::thread_rng().fill_bytes(&mut raw);
            let mut tok = URL_SAFE_NO_PAD.encode(&raw);
            tok.truncate(*length);
            println!("Your new APP_TOKEN:\n\n  {tok}\n");
            println!("Set it on your Cloudflare Worker:");
            println!("  cd worker && wrangler secret put APP_TOKEN\n");
            println!("Then test with:");
            println!(
                "  DJMAX-Stash doctor --api-url https://YOUR-WORKER.workers.dev --token {tok}"
            );
            0
        }
        CliCommand::Doctor { save_detected } => cmd_doctor(&mut cfg, cli, *save_detected).await,
        CliCommand::List { dlc, songs } => cmd_list(&cfg, dlc, *songs).await,
        CliCommand::Songs {
            dlc,
            all,
            song,
            with_mv,
        } => cmd_songs(&cfg, dlc, *all, song, *with_mv, cli.common.quiet).await,
        CliCommand::Assets { dlc, all, folder } => {
            cmd_assets(&cfg, dlc, *all, folder, cli.common.quiet).await
        }
        CliCommand::Dlc { dlc, all, no_songs } => {
            cmd_dlc(&cfg, dlc, *all, *no_songs, cli.common.quiet).await
        }
        CliCommand::Folder { prefix } => cmd_folder(&cfg, prefix, cli.common.quiet).await,
        CliCommand::Package {
            package_url,
            package_token,
            package_root_prefix,
            package_dlc_dir,
            package_song_dir,
            out_dir,
        } => cmd_package(
            package_url,
            package_token,
            package_root_prefix,
            package_dlc_dir,
            package_song_dir,
            out_dir,
        ),
    }
}

async fn need_connection(cfg: &Config) -> Result<StashApi, i32> {
    if cfg.api_url.is_empty() {
        eprintln!(
            "! No API URL configured.\n  Run: DJMAX-Stash doctor --api-url https://fursekai.app\n  or launch DJMAX-Stash.exe and configure Connection."
        );
        return Err(2);
    }
    let api = match StashApi::new(cfg.clone()).await {
        Ok(a) => a,
        Err(StashError::Auth(e)) | Err(StashError::CloudflareAccess(e)) => {
            eprintln!("! {e}");
            return Err(3);
        }
        Err(e) => {
            eprintln!("! {e}");
            return Err(4);
        }
    };
    if let Err(e) = api.ping().await {
        match e {
            StashError::Auth(msg) => {
                eprintln!("! {msg}");
                return Err(3);
            }
            other => {
                eprintln!("! Cannot reach {}: {other}", cfg.api_url);
                return Err(4);
            }
        }
    }
    Ok(api)
}

async fn pick_dlcs(
    browser: &StashBrowser,
    wanted: &[String],
    all_flag: bool,
) -> Result<Vec<Dlc>, i32> {
    let dlcs = browser.dlcs(false).await.map_err(|e| {
        eprintln!("! {e}");
        1
    })?;
    if dlcs.is_empty() {
        eprintln!("! No DLC folders found. Run 'DJMAX-Stash doctor' to inspect bucket layout.");
        return Err(1);
    }
    if all_flag {
        return Ok(dlcs);
    }
    if wanted.is_empty() {
        println!("Available DLCs:");
        for (i, d) in dlcs.iter().enumerate() {
            println!("  {:3}. {}", i + 1, d.name);
        }
        print!("Which DLCs? (e.g. 1,3 or 'all'): ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line);
        let choice = line.trim();
        if choice.is_empty() || choice.eq_ignore_ascii_case("all") || choice == "*" {
            return Ok(dlcs);
        }
        let mut picked = Vec::new();
        for piece in choice.split([',', ' ']) {
            if let Ok(idx) = piece.trim().parse::<usize>() {
                if idx >= 1 && idx <= dlcs.len() {
                    picked.push(dlcs[idx - 1].clone());
                }
            }
        }
        if picked.is_empty() {
            eprintln!("! Nothing selected");
            return Err(1);
        }
        return Ok(picked);
    }

    let mut picked = Vec::new();
    let mut missing = Vec::new();
    for name in wanted {
        let lower = name.to_lowercase();
        if let Some(exact) = dlcs.iter().find(|d| d.name.to_lowercase() == lower) {
            picked.push(exact.clone());
            continue;
        }
        let partial: Vec<&Dlc> = dlcs
            .iter()
            .filter(|d| d.name.to_lowercase().contains(&lower))
            .collect();
        if partial.len() == 1 {
            picked.push(partial[0].clone());
        } else {
            missing.push(name.clone());
        }
    }
    if !missing.is_empty() {
        eprintln!("! Unknown DLC(s): {}", missing.join(", "));
        eprintln!(
            "  Available: {}",
            dlcs.iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        return Err(1);
    }
    Ok(picked)
}

fn render_bar(stats: &DownloadStats, width: usize) -> String {
    let pct = stats.percent();
    let filled = ((width as f64) * pct / 100.0).round() as usize;
    let filled = filled.min(width);
    let bar = format!("{}{}", "#".repeat(filled), ".".repeat(width - filled));
    let eta = human_duration(stats.eta_seconds);
    format!(
        "\r[{bar}] {:5.1}%  {}/{}  {}/s  ETA {}  files {}/{}  ",
        pct,
        human_bytes(stats.bytes_done),
        human_bytes(stats.bytes_total),
        human_bytes(stats.speed_bps.max(0.0) as u64),
        eta,
        stats.files_done + stats.files_skipped,
        stats.files_total
    )
}

async fn execute_cli_download(
    api: StashApi,
    cfg: &Config,
    items: Vec<DownloadItem>,
    label: &str,
    quiet: bool,
) -> i32 {
    let browser = StashBrowser::new(api.clone());
    let out_dir = PathBuf::from(&cfg.output_dir);
    let (items, pre_skipped) = browser.apply_plan_filters(items, &out_dir);
    if pre_skipped > 0 {
        println!("Skipped {pre_skipped} file(s) already complete on disk (--missing-only).");
    }
    if items.is_empty() {
        println!("Nothing to download (no matching files).");
        return 0;
    }
    let total_bytes: u64 = items.iter().map(|i| i.size).sum();
    println!(
        "\n{label}: {} files, {}",
        items.len(),
        human_bytes(total_bytes)
    );
    println!("Saving to: {}", cfg.output_dir);
    if !quiet {
        println!("Ctrl+C to stop — partial files are kept as .part and resume automatically.\n");
    }

    let cancel = CancellationToken::new();
    let cancel_ctrlc = cancel.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancel_ctrlc.cancel();
        }
    });

    let opts = DownloaderOptions {
        workers: cfg.workers,
        verify_md5: cfg.verify_md5,
        resume: cfg.resume,
        overwrite: cfg.overwrite,
        chart_dirs: cfg.chart_dirs.clone(),
        bandwidth_limit_kbps: cfg.bandwidth_limit_kbps,
        make_zip: cfg.make_zip,
        zip_label: label.to_string(),
    };

    let last_line = std::sync::Mutex::new(String::new());
    let result = run_download(
        api,
        out_dir,
        items,
        opts,
        cancel,
        move |event| {
            if quiet {
                return;
            }
            match event {
                DownloadEvent::Progress(stats) => {
                    let line = render_bar(&stats, 28);
                    if let Ok(mut guard) = last_line.lock() {
                        if *guard != line {
                            print!("{line}");
                            let _ = io::stdout().flush();
                            *guard = line;
                        }
                    }
                }
                DownloadEvent::FileError { rel_display, error } => {
                    print!("\r{}\r", " ".repeat(110));
                    println!("  ! {rel_display}: {error}");
                }
                _ => {}
            }
        },
    )
    .await;

    if !quiet {
        print!("\r{}\r", " ".repeat(110));
        let _ = io::stdout().flush();
    }

    if result.cancelled {
        println!("Cancelled.");
        return 130;
    }

    println!(
        "Done in {}: {} downloaded, {} already present, {} failed, {} transferred",
        human_duration(Some(result.elapsed)),
        result.files_done,
        result.files_skipped,
        result.files_failed,
        human_bytes(result.bytes_done)
    );
    if let Some(ref zp) = result.zip_path {
        println!("ZIP archive : {zp}");
    }
    for (key, msg) in result.errors.iter().take(10) {
        println!("  ! {key}: {msg}");
    }
    for warn in &result.warnings {
        println!("  ~ {warn}");
    }

    if result.ok() {
        0
    } else {
        1
    }
}

async fn cmd_list(cfg: &Config, wanted_dlcs: &[String], list_songs: bool) -> i32 {
    let api = match need_connection(cfg).await {
        Ok(a) => a,
        Err(code) => return code,
    };
    let browser = StashBrowser::new(api);
    let out_dir = Path::new(&cfg.output_dir);
    let dlcs = match browser.dlcs(false).await {
        Ok(d) => d,
        Err(e) => {
            eprintln!("! {e}");
            return 1;
        }
    };

    if !wanted_dlcs.is_empty() {
        for name in wanted_dlcs {
            let Some(dlc) = dlcs.iter().find(|d| d.name.eq_ignore_ascii_case(name)) else {
                println!("! Unknown DLC {name}");
                continue;
            };
            let folders = browser.dlc_folders(dlc).await.unwrap_or_default();
            let songs = if list_songs {
                Some(browser.songs(dlc, false).await.unwrap_or_default())
            } else {
                None
            };
            let local = inspect_dlc(&browser, out_dir, dlc, &folders, songs.as_deref());
            println!("\n{}  [{}]", dlc.name, local.status.as_str().to_uppercase());
            for folder in &folders {
                let marker = if folder.is_song_container {
                    "songs"
                } else {
                    "assets"
                };
                let shown = browser
                    .prefix_size(&folder.prefix, true)
                    .await
                    .map(human_bytes)
                    .unwrap_or_else(|_| "?".to_string());
                println!("  [{marker:6}] {:<28} {shown}", folder.name);
                if folder.is_song_container {
                    if let Some(ref song_list) = songs {
                        for song in song_list {
                            let s_local = inspect_song(&browser, out_dir, song);
                            let chart = if song.has_chart_folder() {
                                "chart ok"
                            } else {
                                "NO CHART FOLDER"
                            };
                            println!(
                                "             - {:<36} [{}] ({chart})",
                                song.title,
                                s_local.status.as_str()
                            );
                        }
                    }
                }
            }
        }
        return 0;
    }

    for dlc in &dlcs {
        let folders = browser.dlc_folders(dlc).await.unwrap_or_default();
        let local = inspect_dlc(&browser, out_dir, dlc, &folders, None);
        let shown = browser
            .prefix_size(&dlc.prefix, true)
            .await
            .map(human_bytes)
            .unwrap_or_else(|_| "?".to_string());
        println!(
            "  {:<30} [{:<10}] {}",
            dlc.name,
            local.status.as_str().to_uppercase(),
            shown
        );
    }
    0
}

async fn cmd_songs(
    cfg: &Config,
    wanted_dlcs: &[String],
    all: bool,
    song_filters: &[String],
    with_mv: bool,
    quiet: bool,
) -> i32 {
    let api = match need_connection(cfg).await {
        Ok(a) => a,
        Err(code) => return code,
    };
    let browser = StashBrowser::new(api.clone());
    let dlcs = match pick_dlcs(&browser, wanted_dlcs, all).await {
        Ok(d) => d,
        Err(code) => return code,
    };

    let mut all_items = Vec::new();
    for dlc in &dlcs {
        let songs = browser.songs(dlc, false).await.unwrap_or_default();
        if songs.is_empty() {
            println!("  - {}: no songs found", dlc.name);
            continue;
        }
        let selected: Vec<Song> = if song_filters.is_empty() {
            songs
        } else {
            let needles: Vec<String> = song_filters.iter().map(|s| s.to_lowercase()).collect();
            songs
                .into_iter()
                .filter(|s| {
                    let t = s.title.to_lowercase();
                    needles.iter().any(|n| t.contains(n))
                })
                .collect()
        };
        if selected.is_empty() {
            println!("  - {}: no matching song titles", dlc.name);
            continue;
        }
        println!("  - {}: {} song(s)", dlc.name, selected.len());
        match browser
            .plan_songs(&selected, with_mv, &mut |_, _| {})
            .await
        {
            Ok(items) => all_items.extend(items),
            Err(e) => {
                eprintln!("! Error planning {}: {e}", dlc.name);
                return 1;
            }
        }
    }

    let label = if with_mv {
        "Full song folders (with MV)"
    } else {
        "Chart + keysounds"
    };
    execute_cli_download(api, cfg, all_items, label, quiet).await
}

async fn cmd_assets(
    cfg: &Config,
    wanted_dlcs: &[String],
    all: bool,
    folders_filter: &[String],
    quiet: bool,
) -> i32 {
    let api = match need_connection(cfg).await {
        Ok(a) => a,
        Err(code) => return code,
    };
    let browser = StashBrowser::new(api.clone());
    let dlcs = match pick_dlcs(&browser, wanted_dlcs, all).await {
        Ok(d) => d,
        Err(code) => return code,
    };

    let mut all_items = Vec::new();
    for dlc in &dlcs {
        if !folders_filter.is_empty() {
            let wanted_set: Vec<String> = folders_filter.iter().map(|f| f.to_lowercase()).collect();
            let folders = browser.dlc_folders(dlc).await.unwrap_or_default();
            let prefixes: Vec<String> = folders
                .into_iter()
                .filter(|f| {
                    !f.is_song_container && wanted_set.contains(&f.name.to_lowercase())
                })
                .map(|f| f.prefix)
                .collect();
            if let Ok(items) = browser.plan_folders(&prefixes, &mut |_, _| {}).await {
                all_items.extend(items);
            }
        } else {
            match browser
                .plan_dlc(std::slice::from_ref(dlc), false, &mut |_, _| {})
                .await
            {
                Ok(items) => {
                    println!("  - {}: {} asset file(s)", dlc.name, items.len());
                    all_items.extend(items);
                }
                Err(e) => {
                    eprintln!("! {e}");
                    return 1;
                }
            }
        }
    }
    execute_cli_download(api, cfg, all_items, "Assets (no songs)", quiet).await
}

async fn cmd_dlc(
    cfg: &Config,
    wanted_dlcs: &[String],
    all: bool,
    no_songs: bool,
    quiet: bool,
) -> i32 {
    let api = match need_connection(cfg).await {
        Ok(a) => a,
        Err(code) => return code,
    };
    let browser = StashBrowser::new(api.clone());
    let dlcs = match pick_dlcs(&browser, wanted_dlcs, all).await {
        Ok(d) => d,
        Err(code) => return code,
    };

    let mut all_items = Vec::new();
    for dlc in &dlcs {
        match browser
            .plan_dlc(std::slice::from_ref(dlc), !no_songs, &mut |_, _| {})
            .await
        {
            Ok(items) => {
                println!("  - {}: {} file(s)", dlc.name, items.len());
                all_items.extend(items);
            }
            Err(e) => {
                eprintln!("! {e}");
                return 1;
            }
        }
    }
    execute_cli_download(api, cfg, all_items, "DLC (assets + songs)", quiet).await
}

async fn cmd_folder(cfg: &Config, prefix: &str, quiet: bool) -> i32 {
    let api = match need_connection(cfg).await {
        Ok(a) => a,
        Err(code) => return code,
    };
    let browser = StashBrowser::new(api.clone());
    let norm = normalise_prefix(prefix);
    let items = match browser
        .plan_folders(std::slice::from_ref(&norm), &mut |_, _| {})
        .await
    {
        Ok(i) => i,
        Err(e) => {
            eprintln!("! {e}");
            return 1;
        }
    };
    execute_cli_download(api, cfg, items, &format!("Folder {norm}"), quiet).await
}

async fn cmd_doctor(cfg: &mut Config, cli: &AppCli, save_detected: bool) -> i32 {
    println!(
        "API URL     : {}",
        if cfg.api_url.is_empty() {
            "(not set)"
        } else {
            &cfg.api_url
        }
    );
    let auth_desc = if uses_cloudflare_access(&cfg.api_url) {
        "Cloudflare Zero Trust Access (one-time PIN)".to_string()
    } else if cfg.token.is_empty() {
        "(not set)".to_string()
    } else {
        format!("Bearer token ({} chars)", cfg.token.len())
    };
    println!("Auth mode   : {auth_desc}");
    println!("Root prefix : {:?}", cfg.root_prefix);
    println!("DLC dir     : {:?}", cfg.dlc_dir);
    println!("Song dir    : {:?}", cfg.song_dir);
    println!("Output dir  : {}", cfg.output_dir);
    println!(
        "Config file : {}",
        if cfg.source_path.is_empty() {
            "(defaults only)"
        } else {
            &cfg.source_path
        }
    );
    println!();

    let api = match StashApi::new(cfg.clone()).await {
        Ok(a) => a,
        Err(e) => {
            println!("! {e}");
            return 2;
        }
    };

    let info = match api.ping().await {
        Ok(i) => i,
        Err(StashError::Auth(e)) => {
            println!("! Auth rejected: {e}");
            return 3;
        }
        Err(e) => {
            println!("! Cannot reach Worker: {e}");
            return 4;
        }
    };

    println!(
        "Connection  : OK{}",
        if api.signed_in_email.is_empty() {
            String::new()
        } else {
            format!(" (signed in as {})", api.signed_in_email)
        }
    );
    println!("Worker      : v{}   scope: {:?}", info.version, info.scope);
    println!("Sample keys : {:?}", info.sample_keys);
    println!();

    let mut probe = cfg.clone();
    probe.root_prefix.clear();
    let det = auto_detect_layout(&probe, &api).await;
    for note in &det.notes {
        println!("  . {note}");
    }
    if det.ok {
        println!("\nDetected layout:");
        println!("  root_prefix = {:?}", det.root_prefix);
        println!("  dlc_dir     = {:?}", det.dlc_dir);
        println!("  song_dir    = {:?}", det.song_dir);

        if (
            det.root_prefix.as_str(),
            det.dlc_dir.as_str(),
            det.song_dir.as_str(),
        ) != (
            cfg.root_prefix.as_str(),
            cfg.dlc_dir.as_str(),
            cfg.song_dir.as_str(),
        ) {
            println!("\n  (differs from current config — pass --save-detected to save)");
            if save_detected {
                cfg.root_prefix = det.root_prefix.clone();
                cfg.dlc_dir = det.dlc_dir.clone();
                cfg.song_dir = det.song_dir.clone();
                if let Ok(saved) = save_config(cfg, cli.common.config.as_deref(), true) {
                    println!("  saved to {}", saved.display());
                }
            }
        }
    } else {
        println!("\n! Could not work out bucket layout automatically.");
        return 5;
    }

    let browser = StashBrowser::new(api);
    let dlcs = browser.dlcs(true).await.unwrap_or_default();
    println!("\nDLCs found: {}", dlcs.len());
    for dlc in dlcs.iter().take(20) {
        let folders = browser
            .dlc_folders(dlc)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|f| f.name)
            .collect::<Vec<_>>()
            .join(", ");
        let songs = browser.songs(dlc, true).await.unwrap_or_default().len();
        println!(
            "  {:<28} folders: {:<36} songs: {}",
            dlc.name,
            if folders.is_empty() { "-" } else { &folders },
            songs
        );
    }
    0
}

fn cmd_package(
    api_url: &str,
    token: &str,
    root_prefix: &str,
    dlc_dir: &str,
    song_dir: &str,
    out_dir: &Path,
) -> i32 {
    let exe_path = match std::env::current_exe() {
        Ok(p) => {
            let gui_sibling = p.with_file_name("DJMAX-Stash.exe");
            if gui_sibling.is_file() {
                gui_sibling
            } else {
                p
            }
        }
        Err(e) => {
            eprintln!("! Cannot determine current executable path: {e}");
            return 1;
        }
    };

    if out_dir.exists() {
        let _ = std::fs::remove_dir_all(out_dir);
    }
    if let Err(e) = std::fs::create_dir_all(out_dir) {
        eprintln!("! Failed to create {}: {e}", out_dir.display());
        return 1;
    }

    let target_exe = out_dir.join("DJMAX-Stash.exe");
    if let Err(e) = std::fs::copy(&exe_path, &target_exe) {
        eprintln!("! Failed to copy executable: {e}");
        return 1;
    }

    // Copy cloudflared helper beside DJMAX-Stash.exe if using Cloudflare Access
    let mut bundled_cf: Option<PathBuf> = None;
    if uses_cloudflare_access(api_url) {
        if let Ok(cf) = crate::core::auth::find_cloudflared() {
            let cf_dest = out_dir.join("cloudflared-windows-amd64.exe");
            if let Err(e) = std::fs::copy(&cf, &cf_dest) {
                eprintln!("! Failed to copy cloudflared helper from {}: {e}", cf.display());
                return 1;
            }
            bundled_cf = Some(cf_dest);
        } else {
            eprintln!(
                "! Warning: cloudflared-windows-amd64.exe not found; friends will need cloudflared installed for Access sign-in."
            );
        }
    }

    let mut ship_cfg = Config {
        api_url: api_url.to_string(),
        token: if uses_cloudflare_access(api_url) {
            String::new()
        } else {
            token.to_string()
        },
        root_prefix: normalise_prefix(root_prefix),
        dlc_dir: dlc_dir.to_string(),
        song_dir: song_dir.to_string(),
        output_dir: String::new(), // empty so it defaults to ~/DJMAX Stash on each friend's PC
        ..Config::default()
    };
    let cfg_path = out_dir.join("config.json");
    if let Err(e) = save_config(&mut ship_cfg, Some(&cfg_path), true) {
        eprintln!("! Failed to write config.json: {e}");
        return 1;
    }
    // Clear output_dir in shipped JSON so each friend's home directory is used
    if let Ok(raw) = std::fs::read_to_string(&cfg_path) {
        if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(obj) = val.as_object_mut() {
                obj.insert("output_dir".to_string(), serde_json::Value::String(String::new()));
            }
            let _ = std::fs::write(
                &cfg_path,
                format!("{}\n", serde_json::to_string_pretty(&val).unwrap_or(raw)),
            );
        }
    }

    let start_here = [
        "DJMAX Stash — Windows Quick Start",
        "=================================",
        "",
        "1. Send the stash owner the email address you want to sign in with.",
        "   They must add it to the private Cloudflare Access invite list first.",
        "2. Extract this entire ZIP into a folder (keep all files together).",
        "3. Double-click DJMAX-Stash.exe and click 'Sign in' in the top toolbar.",
        "4. Enter your invited email in the browser window and paste the one-time PIN",
        "   Cloudflare sends to your inbox.",
        "5. Return to DJMAX Stash — the DLC tree, local status badges, and file inspector",
        "   will load automatically.",
        "",
        "Standalone native Rust build — no Python or runtime install required.",
    ]
    .join("\r\n");
    let start_path = out_dir.join("START-HERE.txt");
    let _ = std::fs::write(&start_path, start_here);

    let zip_path = out_dir.with_extension("zip");
    if let Ok(zf_file) = std::fs::File::create(&zip_path) {
        let mut zip = zip::ZipWriter::new(zf_file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        let mut to_pack = vec![target_exe, cfg_path, start_path];
        if let Some(cf) = bundled_cf {
            to_pack.push(cf);
        }
        for file_path in to_pack {
            if let (Some(name), Ok(bytes)) = (
                file_path.file_name().and_then(|n| n.to_str()),
                std::fs::read(&file_path),
            ) {
                let _ = zip.start_file(name, options);
                let _ = zip.write_all(&bytes);
            }
        }
        let _ = zip.finish();
        let mb = std::fs::metadata(&zip_path)
            .map(|m| m.len() as f64 / 1024.0 / 1024.0)
            .unwrap_or(0.0);
        println!("Folder ready : {}", out_dir.display());
        println!("ZIP ready    : {} ({mb:.1} MB)", zip_path.display());
    }

    0
}
