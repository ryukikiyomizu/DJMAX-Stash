use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use djmax_stash::core::api::StashApi;
use djmax_stash::core::assets::{
    dlc_eyecatch_key, fetch_dlc_eyecatch_map, fetch_song_preview_index, load_gears_assets,
    resolve_song_media,
};
use djmax_stash::core::auth::{extract_access_email, uses_cloudflare_access};
use djmax_stash::core::browser::{auto_detect_layout, DownloadPlan, StashBrowser};
use djmax_stash::core::config::{load_config, save_config, Config, ConfigOverrides};
use djmax_stash::core::demo::{default_demo_objects, full_demo_objects, spawn_mock_server, DemoObject};
use djmax_stash::core::downloader::{run_download, DownloaderOptions};
use djmax_stash::core::error::StashError;
use djmax_stash::core::library::{
    audit_local_library, delete_part_files, inspect_dlc, inspect_folder, inspect_song, LocalStatus,
};
use djmax_stash::core::sheet::{load_sheet_workbook, match_sheet_to_songs, sheet_cache_path};
use djmax_stash::core::util::{
    deobfuscate, is_obfuscated, natural_cmp, norm_key, obfuscate, safe_name, safe_rel_path,
};
use djmax_stash::gui::protocol::handle_stash_request;
use wry::http::{header, Method, Request, StatusCode};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;

fn temp_test_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "djmax_stash_test_{label}_{}_{}",
        std::process::id(),
        rand::random::<u32>()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_norm_key_and_natural_sort() {
    assert_eq!(norm_key("Chart and OGG"), "chartogg");
    assert_eq!(norm_key("Chart & OGG"), "chartogg");
    assert_eq!(norm_key("Chart+OGG"), "chartogg");
    assert_eq!(norm_key("Chart_OGG"), "chartogg");
    assert_eq!(norm_key("Candy"), "candy");

    assert_eq!(natural_cmp("Song 2", "Song 10"), Ordering::Less);
    assert_eq!(natural_cmp("Track 10", "Track 2"), Ordering::Greater);
    assert_eq!(natural_cmp("arcaea", "Black Square"), Ordering::Less);
}

#[test]
fn test_path_sanitisation_and_obfuscation() {
    assert_eq!(safe_name("AI[UE]OON: *Test*?", "_"), "AI[UE]OON_ _Test__");
    assert_eq!(safe_name("CON.txt", "_"), "_CON.txt");
    assert_eq!(safe_name("nul", "_"), "_nul");
    assert_eq!(safe_name("trailing. . ", "_"), "trailing");

    let long_name = format!("{}.ogg", "a".repeat(160));
    let safe_long = safe_name(&long_name, "_");
    assert_eq!(safe_long.len(), 120);
    assert!(safe_long.ends_with(".ogg"));

    let rel = safe_rel_path("../../By_DLC/Arcaea/../Songs/Halcyon:1/track.ogg");
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        parts,
        vec!["By_DLC", "Arcaea", "Songs", "Halcyon_1", "track.ogg"]
    );

    let secret = "super-secret-worker-token-12345";
    let obf = obfuscate(secret);
    assert!(is_obfuscated(&obf));
    assert_ne!(obf, secret);
    assert_eq!(deobfuscate(&obf), secret);
    assert_eq!(deobfuscate("plain-token"), "plain-token");
}

#[test]
fn test_cloudflare_access_detection_and_jwt_email() {
    assert!(uses_cloudflare_access("https://fursekai.app"));
    assert!(uses_cloudflare_access("https://stash.fursekai.app/api"));
    assert!(!uses_cloudflare_access("https://djmax-stash.user.workers.dev"));
    assert!(!uses_cloudflare_access("http://127.0.0.1:8787"));

    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    let payload = URL_SAFE_NO_PAD.encode(br#"{"email":"friend@example.com","aud":["abc"]}"#);
    let fake_jwt = format!("{header}.{payload}.sig");
    assert_eq!(extract_access_email(&fake_jwt), "friend@example.com");
}

#[test]
fn test_config_roundtrip() {
    let dir = temp_test_dir("cfg");
    let cfg_path = dir.join("config.json");

    let mut cfg = Config {
        api_url: "https://example.workers.dev/".to_string(),
        token: "my-app-token".to_string(),
        root_prefix: "/djmax".to_string(),
        dlc_dir: "By_DLC/".to_string(),
        song_dir: "Songs".to_string(),
        output_dir: dir.join("out").to_string_lossy().into_owned(),
        workers: 8,
        ..Config::default()
    }
    .normalised();

    save_config(&mut cfg, Some(&cfg_path), true).unwrap();
    let raw = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(raw.contains("\"obf:"));
    assert!(!raw.contains("my-app-token"));

    let loaded = load_config(Some(&cfg_path), None, false);
    assert_eq!(loaded.api_url, "https://example.workers.dev");
    assert_eq!(loaded.token, "my-app-token");
    assert_eq!(loaded.root_prefix, "djmax/");
    assert_eq!(loaded.dlc_dir, "By_DLC");
    assert_eq!(loaded.workers, 8);

    let ov = ConfigOverrides {
        workers: Some(12),
        ..Default::default()
    };
    let overridden = load_config(Some(&cfg_path), Some(&ov), false);
    assert_eq!(overridden.workers, 12);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_end_to_end_browse_download_resume_and_local_badges() {
    let srv = spawn_mock_server("127.0.0.1:0", "secret-tok", "djmax/", default_demo_objects())
        .await
        .unwrap();
    let out_dir = temp_test_dir("dl");

    // 1. Wrong token -> Auth error
    let bad_cfg = Config {
        api_url: srv.url.clone(),
        token: "wrong-token".to_string(),
        output_dir: out_dir.to_string_lossy().into_owned(),
        ..Config::default()
    }
    .normalised();
    let bad_api = StashApi::new(bad_cfg).await.unwrap();
    assert!(matches!(bad_api.ping().await, Err(StashError::Auth(_))));

    // 2. Valid token + layout auto-detection
    let cfg = Config {
        api_url: srv.url.clone(),
        token: srv.token.clone(),
        root_prefix: "djmax/".to_string(),
        dlc_dir: "By_DLC".to_string(),
        song_dir: "Songs".to_string(),
        output_dir: out_dir.to_string_lossy().into_owned(),
        workers: 4,
        ..Config::default()
    }
    .normalised();

    let api = StashApi::new(cfg.clone()).await.unwrap();
    let ping = api.ping().await.unwrap();
    assert!(ping.ok);

    let mut blank_cfg = cfg.clone();
    blank_cfg.root_prefix.clear();
    let det = auto_detect_layout(&blank_cfg, &api).await;
    assert!(det.ok);
    assert_eq!(det.root_prefix, "djmax/");
    assert_eq!(det.dlc_dir, "By_DLC");
    assert_eq!(det.song_dir, "Songs");

    // 3. Browse DLCs, folders, and songs
    let browser = StashBrowser::new(api.clone());
    let dlcs = browser.dlcs(true).await.unwrap();
    assert_eq!(dlcs.len(), 2);
    assert_eq!(dlcs[0].name, "Arcaea");
    assert_eq!(dlcs[1].name, "Black Square");

    let arcaea = &dlcs[0];
    let folders = browser.dlc_folders(arcaea).await.unwrap();
    assert_eq!(folders.len(), 3); // Songs, Gears, Other Assets
    assert!(folders[0].is_song_container);

    let songs = browser.songs(arcaea, true).await.unwrap();
    assert_eq!(songs.len(), 2);
    assert!(songs[0].has_chart_folder());

    // Initially Missing on disk
    assert_eq!(
        inspect_dlc(&browser, &out_dir, arcaea, &folders, Some(&songs)).status,
        LocalStatus::Missing
    );
    assert_eq!(
        inspect_song(&browser, &out_dir, &songs[0]).status,
        LocalStatus::Missing
    );

    // 4. Download ONLY first song (Chart + OGG, excluding MV)
    let plan_one = DownloadPlan::songs_of(vec![songs[0].clone()], false);
    let items_one = browser.plan(&plan_one, |_, _| {}).await.unwrap();
    assert_eq!(items_one.len(), 3); // 1 ogg + 2 pt, no mp4!
    assert!(!items_one.iter().any(|i| i.key.ends_with(".mp4")));

    // Pre-seed a `.part` file with the first 100 bytes of the .ogg to verify HTTP 206 Range Resume + full MD5 check!
    let ogg_item = items_one
        .iter()
        .find(|i| i.rel_display.ends_with(".ogg"))
        .unwrap();
    let ogg_dest = out_dir.join(&ogg_item.rel_path);
    std::fs::create_dir_all(ogg_dest.parent().unwrap()).unwrap();
    let ogg_part = ogg_dest.with_file_name("aiueoon.ogg.part");
    let orig_objs = default_demo_objects();
    let orig_ogg = &orig_objs.get(&ogg_item.key).unwrap().data;
    std::fs::write(&ogg_part, &orig_ogg[..100]).unwrap();

    // While `.part` exists, song badge is Partial!
    assert_eq!(
        inspect_song(&browser, &out_dir, &songs[0]).status,
        LocalStatus::Partial
    );

    let opts = DownloaderOptions {
        workers: 4,
        verify_md5: true,
        resume: true,
        overwrite: false,
        chart_dirs: cfg.chart_dirs.clone(),
        ..Default::default()
    };
    let res1 = run_download(
        api.clone(),
        out_dir.clone(),
        items_one,
        opts.clone(),
        CancellationToken::new(),
        |_| {},
    )
    .await;
    assert!(res1.ok());
    assert_eq!(res1.files_done, 3);
    assert!(!ogg_part.exists());
    assert_eq!(std::fs::read(&ogg_dest).unwrap(), *orig_ogg);

    // Now song[0] is Downloaded, song[1] is Missing, and Arcaea DLC is Partial!
    assert_eq!(
        inspect_song(&browser, &out_dir, &songs[0]).status,
        LocalStatus::Downloaded
    );
    assert_eq!(
        inspect_song(&browser, &out_dir, &songs[1]).status,
        LocalStatus::Missing
    );
    assert_eq!(
        inspect_dlc(&browser, &out_dir, arcaea, &folders, Some(&songs)).status,
        LocalStatus::Partial
    );

    // 5. Download full Arcaea DLC -> already-present files are skipped, remaining files download, DLC badge becomes Downloaded!
    let plan_full = DownloadPlan::dlc_of(vec![arcaea.clone()], true);
    let items_full = browser.plan(&plan_full, |_, _| {}).await.unwrap();
    let res2 = run_download(
        api.clone(),
        out_dir.clone(),
        items_full,
        opts,
        CancellationToken::new(),
        |_| {},
    )
    .await;
    assert!(res2.ok());
    assert_eq!(res2.files_skipped, 3);
    assert_eq!(res2.files_done, 5);

    assert_eq!(
        inspect_dlc(&browser, &out_dir, arcaea, &folders, Some(&songs)).status,
        LocalStatus::Downloaded
    );
    for f in &folders {
        if !f.is_song_container {
            assert_eq!(
                inspect_folder(&browser, &out_dir, &f.prefix, None).status,
                LocalStatus::Downloaded
            );
        }
    }

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[tokio::test]
async fn test_corrupted_etag_fails_md5_check() {
    let mut bad_map = BTreeMap::new();
    bad_map.insert(
        "djmax/By_DLC/Test/Gears/broken.bin".to_string(),
        DemoObject {
            data: b"actual-bytes-on-wire".to_vec(),
            etag: "00000000000000000000000000000000".to_string(),
        },
    );
    let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", bad_map)
        .await
        .unwrap();
    let out_dir = temp_test_dir("bad_md5");

    let cfg = Config {
        api_url: srv.url,
        token: srv.token,
        output_dir: out_dir.to_string_lossy().into_owned(),
        ..Config::default()
    }
    .normalised();

    let api = StashApi::new(cfg.clone()).await.unwrap();
    let browser = StashBrowser::new(api.clone());
    let items = browser
        .plan(
            &DownloadPlan::folders_of(vec!["djmax/By_DLC/Test/Gears/".to_string()]),
            |_, _| {},
        )
        .await
        .unwrap();
    assert_eq!(items.len(), 1);

    let res = run_download(
        api,
        out_dir.clone(),
        items,
        DownloaderOptions {
            workers: 1,
            verify_md5: true,
            resume: true,
            overwrite: false,
            chart_dirs: cfg.chart_dirs,
            ..Default::default()
        },
        CancellationToken::new(),
        |_| {},
    )
    .await;

    assert!(!res.ok());
    assert_eq!(res.files_failed, 1);
    assert!(res.errors[0].1.to_lowercase().contains("checksum"));

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[tokio::test]
async fn test_path_modes_and_flattened_local_badges() {
    let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", default_demo_objects())
        .await
        .unwrap();
    let sample_key = "djmax/By_DLC/Arcaea/Songs/Halcyon [222]/Chart and OGG/halcyon.ogg";

    for (mode, expected) in [
        (
            "preserve",
            "By_DLC/Arcaea/Songs/Halcyon [222]/Chart and OGG/halcyon.ogg",
        ),
        (
            "dlc_root",
            "Arcaea/Songs/Halcyon [222]/Chart and OGG/halcyon.ogg",
        ),
        ("flat_songs", "Arcaea/Halcyon [222]/halcyon.ogg"),
        ("flat_all_songs", "Halcyon [222]/halcyon.ogg"),
    ] {
        let cfg = Config {
            api_url: srv.url.clone(),
            token: srv.token.clone(),
            path_mode: mode.to_string(),
            ..Config::default()
        }
        .normalised();
        let browser = StashBrowser::new(StashApi::new(cfg).await.unwrap());
        let rel = browser
            .local_rel_path(sample_key)
            .to_string_lossy()
            .replace('\\', "/");
        assert_eq!(rel, expected, "mode={mode}");
    }

    // Download Arcaea songs with `flat_all_songs` and verify inspect_song + inspect_dlc report Downloaded!
    let out_dir = temp_test_dir("flat_all");
    let cfg = Config {
        api_url: srv.url.clone(),
        token: srv.token.clone(),
        path_mode: "flat_all_songs".to_string(),
        output_dir: out_dir.to_string_lossy().into_owned(),
        ..Config::default()
    }
    .normalised();
    let api = StashApi::new(cfg.clone()).await.unwrap();
    let browser = StashBrowser::new(api.clone());
    let dlcs = browser.dlcs(true).await.unwrap();
    let arcaea = &dlcs[0];
    let songs = browser.songs(arcaea, true).await.unwrap();
    let folders = browser.dlc_folders(arcaea).await.unwrap();

    let items = browser
        .plan(&DownloadPlan::songs_of(songs.clone(), false), |_, _| {})
        .await
        .unwrap();
    let res = run_download(
        api,
        out_dir.clone(),
        items,
        DownloaderOptions {
            workers: 4,
            verify_md5: true,
            resume: true,
            chart_dirs: cfg.chart_dirs,
            ..Default::default()
        },
        CancellationToken::new(),
        |_| {},
    )
    .await;
    assert!(res.ok());
    assert!(out_dir.join("Halcyon [222]").join("halcyon.ogg").is_file());
    assert_eq!(
        inspect_song(&browser, &out_dir, &songs[0]).status,
        LocalStatus::Downloaded
    );
    assert_eq!(
        inspect_song(&browser, &out_dir, &songs[1]).status,
        LocalStatus::Downloaded
    );
    // Gears/Other Assets aren't downloaded yet -> Partial; once we also download assets, DLC becomes Downloaded
    assert_eq!(
        inspect_dlc(&browser, &out_dir, arcaea, &folders, Some(&songs)).status,
        LocalStatus::Partial
    );

    let asset_items = browser
        .plan(&DownloadPlan::assets_of(vec![arcaea.clone()]), |_, _| {})
        .await
        .unwrap();
    let res_assets = run_download(
        browser.api.clone(),
        out_dir.clone(),
        asset_items,
        DownloaderOptions {
            workers: 2,
            verify_md5: true,
            ..Default::default()
        },
        CancellationToken::new(),
        |_| {},
    )
    .await;
    assert!(res_assets.ok());
    assert_eq!(
        inspect_dlc(&browser, &out_dir, arcaea, &folders, Some(&songs)).status,
        LocalStatus::Downloaded
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[tokio::test]
async fn test_file_filters_missing_only_and_zip_export() {
    let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", default_demo_objects())
        .await
        .unwrap();
    let out_dir = temp_test_dir("filters_zip");

    let cfg = Config {
        api_url: srv.url,
        token: srv.token,
        output_dir: out_dir.to_string_lossy().into_owned(),
        file_filter: "charts_only".to_string(),
        exclude_extensions: vec!["mp4".to_string()],
        missing_only: true,
        make_zip: true,
        ..Config::default()
    }
    .normalised();

    let api = StashApi::new(cfg.clone()).await.unwrap();
    let browser = StashBrowser::new(api.clone());
    let dlcs = browser.dlcs(true).await.unwrap();
    let songs = browser.songs(&dlcs[0], true).await.unwrap();
    let raw_items = browser
        .plan(&DownloadPlan::songs_of(songs.clone(), true), |_, _| {})
        .await
        .unwrap();
    let (filtered, pre_skipped) = browser.apply_plan_filters(raw_items, &out_dir);
    assert_eq!(pre_skipped, 0);
    assert!(!filtered.is_empty());
    assert!(filtered.iter().all(|i| i.key.ends_with(".pt")));

    let res = run_download(
        api.clone(),
        out_dir.clone(),
        filtered,
        DownloaderOptions {
            workers: 4,
            verify_md5: true,
            resume: true,
            chart_dirs: cfg.chart_dirs.clone(),
            make_zip: true,
            zip_label: "Arcaea Charts".to_string(),
            ..Default::default()
        },
        CancellationToken::new(),
        |_| {},
    )
    .await;
    assert!(res.ok());
    let zip_p = PathBuf::from(res.zip_path.expect("zip_path should be populated"));
    assert!(zip_p.is_file());

    let zf = std::fs::File::open(&zip_p).unwrap();
    let archive = zip::ZipArchive::new(zf).unwrap();
    assert_eq!(archive.len(), res.files_done);

    // Second pass with missing_only = true should pre-skip every already-downloaded .pt file!
    let raw_items2 = browser
        .plan(&DownloadPlan::songs_of(songs, true), |_, _| {})
        .await
        .unwrap();
    let (filtered2, pre_skipped2) = browser.apply_plan_filters(raw_items2, &out_dir);
    assert_eq!(pre_skipped2, res.files_done);
    assert!(filtered2.is_empty());

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[tokio::test]
async fn test_local_library_audit_and_part_cleanup() {
    let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", default_demo_objects())
        .await
        .unwrap();
    let out_dir = temp_test_dir("audit");
    let cfg = Config {
        api_url: srv.url,
        token: srv.token,
        output_dir: out_dir.to_string_lossy().into_owned(),
        ..Config::default()
    }
    .normalised();
    let browser = StashBrowser::new(StashApi::new(cfg.clone()).await.unwrap());
    let dlcs = browser.dlcs(true).await.unwrap();

    // Seed one `.part` file and one incomplete `Chart and OGG` folder (only .ogg, no .pt)
    let chart_dir = out_dir
        .join("By_DLC")
        .join("Arcaea")
        .join("Songs")
        .join("Halcyon [222]")
        .join("Chart and OGG");
    std::fs::create_dir_all(&chart_dir).unwrap();
    std::fs::write(chart_dir.join("halcyon.ogg"), b"OggS-audio").unwrap();
    std::fs::write(chart_dir.join("halcyon_5b_hd.pt.part"), b"partial").unwrap();

    let report = audit_local_library(
        Some(&browser),
        &out_dir,
        &cfg.chart_dirs,
        &dlcs,
        &HashMap::new(),
        &HashMap::new(),
    );
    assert!(report.exists);
    assert_eq!(report.total_files, 1);
    assert_eq!(report.part_files.len(), 1);
    assert_eq!(report.chart_issues.len(), 1);
    assert!(report.chart_issues[0].issue.contains(".pt"));

    // Clean that `.part` file without touching `halcyon.ogg`
    let removed = delete_part_files(&out_dir, Some(&report.part_files[0].rel_path)).unwrap();
    assert_eq!(removed, 1);
    assert!(chart_dir.join("halcyon.ogg").is_file());
    assert!(!chart_dir.join("halcyon_5b_hd.pt.part").exists());

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[tokio::test]
async fn test_bandwidth_limiter_and_cancellation() {
    let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", default_demo_objects())
        .await
        .unwrap();
    let out_dir = temp_test_dir("bw");
    let cfg = Config {
        api_url: srv.url,
        token: srv.token,
        output_dir: out_dir.to_string_lossy().into_owned(),
        bandwidth_limit_kbps: 2048,
        ..Config::default()
    }
    .normalised();

    let api = StashApi::new(cfg.clone()).await.unwrap();
    let browser = StashBrowser::new(api.clone());
    let dlcs = browser.dlcs(true).await.unwrap();
    let songs = browser.songs(&dlcs[0], true).await.unwrap();
    let items = browser
        .plan(&DownloadPlan::songs_of(vec![songs[0].clone()], false), |_, _| {})
        .await
        .unwrap();

    let res = run_download(
        api.clone(),
        out_dir.clone(),
        items.clone(),
        DownloaderOptions {
            workers: 2,
            verify_md5: true,
            bandwidth_limit_kbps: 2048,
            ..Default::default()
        },
        CancellationToken::new(),
        |_| {},
    )
    .await;
    assert!(res.ok());
    assert_eq!(res.files_done, 3);

    // Pre-cancelled token exits promptly
    let cancel = CancellationToken::new();
    cancel.cancel();
    let res_cancel = run_download(
        api,
        out_dir.clone(),
        items,
        DownloaderOptions {
            workers: 2,
            overwrite: true,
            bandwidth_limit_kbps: 64,
            ..Default::default()
        },
        cancel,
        |_| {},
    )
    .await;
    assert!(res_cancel.cancelled);

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[tokio::test]
async fn test_v_stage_mv_exclusion_and_preview_download() {
    let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", full_demo_objects())
        .await
        .unwrap();
    let out_dir = temp_test_dir("vstage_mv_preview");
    let cfg = Config {
        api_url: srv.url.clone(),
        token: srv.token.clone(),
        root_prefix: "djmax/".to_string(),
        dlc_dir: "By_DLC".to_string(),
        song_dir: "Songs".to_string(),
        output_dir: out_dir.to_string_lossy().into_owned(),
        ..Config::default()
    }
    .normalised();

    let api = StashApi::new(cfg.clone()).await.unwrap();
    let browser = StashBrowser::new(api.clone());
    let dlcs = browser.dlcs(true).await.unwrap();
    let v_stage = dlcs.iter().find(|d| d.name == "V Stage").expect("V Stage DLC present");
    let songs = browser.songs(v_stage, true).await.unwrap();
    assert_eq!(songs.len(), 2);

    let song_850 = songs
        .iter()
        .find(|s| s.song_id_num() == Some(850))
        .expect("song 850 present");
    assert!(song_850.has_preview);
    assert!(song_850.preview_prefix.is_some());

    // 1. plan_songs(..., false) MUST exclude `.mp4` MV inside `Chart and OGG/`!
    let chart_items = browser
        .plan(&DownloadPlan::songs_of(vec![song_850.clone()], false), |_, _| {})
        .await
        .unwrap();
    assert_eq!(chart_items.len(), 2); // atashidesu.ogg + atashidesu_4b_nm.pt
    assert!(
        !chart_items.iter().any(|i| i.key.ends_with(".mp4")),
        "Chart + OGG plan must exclude .mp4 MV inside Chart and OGG/"
    );

    // 2. plan_songs(..., true) includes the `.mp4` MV, `Preview/`, and `song.json`
    let full_items = browser
        .plan(&DownloadPlan::songs_of(vec![song_850.clone()], true), |_, _| {})
        .await
        .unwrap();
    assert!(full_items.iter().any(|i| i.key.ends_with("atashidesu.mp4")));
    assert!(full_items.iter().any(|i| i.key.contains("/Preview/")));

    // 3. `videos_only` filter causes `plan_songs(..., false)` to include `.mp4` inside `Chart and OGG/`
    let mut vid_cfg = cfg.clone();
    vid_cfg.file_filter = "videos_only".to_string();
    let vid_browser = StashBrowser::new(StashApi::new(vid_cfg).await.unwrap());
    let vid_raw = vid_browser
        .plan(&DownloadPlan::songs_of(vec![song_850.clone()], false), |_, _| {})
        .await
        .unwrap();
    let (vid_filtered, _) = vid_browser.apply_plan_filters(vid_raw, &out_dir);
    assert!(vid_filtered.iter().any(|i| i.key.ends_with("atashidesu.mp4")));

    // 4. DownloadPlan::previews_of / plan_previews downloads all Preview/ files cleanly
    let preview_items = browser
        .plan(&DownloadPlan::previews_of(vec![song_850.clone()]), |_, _| {})
        .await
        .unwrap();
    assert_eq!(preview_items.len(), 4);
    assert!(preview_items.iter().all(|i| i.key.contains("/Preview/")));

    let res = run_download(
        api,
        out_dir.clone(),
        preview_items,
        DownloaderOptions {
            workers: 2,
            verify_md5: true,
            resume: true,
            chart_dirs: cfg.chart_dirs.clone(),
            ..Default::default()
        },
        CancellationToken::new(),
        |_| {},
    )
    .await;
    assert!(res.ok());
    assert_eq!(res.files_done, 4);

    let preview_dir = out_dir
        .join("By_DLC")
        .join("V Stage")
        .join("Songs")
        .join("atashidesu (feat. Hatsune Miku) - Sobrem [850]")
        .join("Preview");
    for fname in [
        "eyecatch.png",
        "song_pic_f_atashidesu_01.png",
        "atashidesu_preview.ogg",
        "atashidesu_preview.webm",
    ] {
        assert!(preview_dir.join(fname).is_file(), "missing {fname}");
    }

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[tokio::test]
async fn test_sheet_load_and_match_against_mock_server() {
    let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", full_demo_objects())
        .await
        .unwrap();
    let cfg = Config {
        api_url: srv.url,
        token: srv.token,
        root_prefix: "djmax/".to_string(),
        dlc_dir: "By_DLC".to_string(),
        song_dir: "Songs".to_string(),
        ..Config::default()
    }
    .normalised();

    let api = StashApi::new(cfg.clone()).await.unwrap();
    let browser = StashBrowser::new(api.clone());

    let mut wb = load_sheet_workbook(&api, false).await.unwrap();
    let cache_file = sheet_cache_path(&cfg);
    let _ = std::fs::remove_file(&cache_file);

    assert_eq!(wb.sheets.len(), 4);
    assert!(wb.sheets.iter().any(|s| s.name == "Songs"));
    assert!(wb.sheets.iter().any(|s| s.name == "New_in_patch_2026-12-17"));
    assert!(wb.sheets.iter().any(|s| s.name == "Missing_Stars"));
    assert!(wb.sheets.iter().any(|s| s.name == "Sources"));

    // Collect all indexed songs across all DLCs and join
    let dlcs = browser.dlcs(true).await.unwrap();
    let mut all_songs = Vec::new();
    for dlc in &dlcs {
        all_songs.extend(browser.songs(dlc, true).await.unwrap());
    }
    match_sheet_to_songs(&mut wb, &all_songs);

    let songs_tab = wb.sheets.iter().find(|s| s.name == "Songs").unwrap();
    let row_850 = songs_tab.rows.iter().find(|r| r.song_id == Some(850)).unwrap();
    assert_eq!(row_850.matched_dlc.as_deref(), Some("V Stage"));
    assert!(row_850
        .matched_prefix
        .as_deref()
        .unwrap_or("")
        .contains("[850]/"));

    let row_857 = songs_tab.rows.iter().find(|r| r.song_id == Some(857)).unwrap();
    assert!(!row_857.title_en.starts_with('"') && !row_857.title_en.ends_with('"'));
    assert_eq!(
        row_857.title_en,
        "NB RANGER : Eternal Promise (feat. A.MON, JUNGMATO)"
    );
    assert_eq!(row_857.matched_dlc.as_deref(), Some("V Stage"));

    let row_218 = songs_tab.rows.iter().find(|r| r.song_id == Some(218)).unwrap();
    assert_eq!(row_218.title_en, "Only On");
    assert!(row_218.matched_song_id.is_none());
    assert!(row_218.matched_dlc.is_none());
    assert!(row_218.matched_prefix.is_none());
}

#[tokio::test]
async fn test_assets_eyecatch_preview_index_and_gears_loading() {
    let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", full_demo_objects())
        .await
        .unwrap();
    let out_dir = temp_test_dir("assets_gears");
    let cfg = Config {
        api_url: srv.url,
        token: srv.token,
        root_prefix: "djmax/".to_string(),
        dlc_dir: "By_DLC".to_string(),
        song_dir: "Songs".to_string(),
        output_dir: out_dir.to_string_lossy().into_owned(),
        ..Config::default()
    }
    .normalised();

    let api = StashApi::new(cfg.clone()).await.unwrap();
    let browser = StashBrowser::new(api.clone());

    let eye_map = fetch_dlc_eyecatch_map(&api).await;
    assert_eq!(
        dlc_eyecatch_key(&cfg, "V Stage", &eye_map).as_deref(),
        Some("djmax/Assets/DLC_Eyecatches/43_5684650_V_STAGE_PACK.png")
    );
    assert_eq!(dlc_eyecatch_key(&cfg, "Portable 1", &eye_map), None);

    let preview_idx = fetch_song_preview_index(&api).await;
    assert!(preview_idx.contains_key("850"));
    assert!(preview_idx.contains_key("857"));

    let dlcs = browser.dlcs(true).await.unwrap();
    let mut folders_by_dlc = HashMap::new();
    let mut all_songs = Vec::new();
    for dlc in &dlcs {
        folders_by_dlc.insert(dlc.name.clone(), browser.dlc_folders(dlc).await.unwrap());
        all_songs.extend(browser.songs(dlc, true).await.unwrap());
    }

    let s850 = all_songs.iter().find(|s| s.song_id_num() == Some(850)).unwrap();
    let m850 = resolve_song_media(&cfg, s850, &preview_idx, None);
    assert_eq!(
        m850.eyecatch_key.as_deref(),
        Some("djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/eyecatch.png")
    );
    assert!(m850.preview_ogg_key.as_deref().unwrap_or("").starts_with("djmax/"));
    assert!(m850.preview_webm_key.as_deref().unwrap_or("").starts_with("djmax/"));
    assert!(m850.has_mv);

    let s222 = all_songs.iter().find(|s| s.song_id_num() == Some(222)).unwrap();
    let m222 = resolve_song_media(&cfg, s222, &preview_idx, None);
    assert_eq!(m222.eyecatch_key, None);
    assert_eq!(m222.preview_ogg_key, None);

    let gears = load_gears_assets(&browser, &out_dir, &dlcs, Some(&folders_by_dlc))
        .await
        .unwrap();
    // Verify multi-key index.json schema (`gears`, `notes`, `technikaSkins`, `technikaThemes`)
    // plus DLC In-Game Gears all resolve cleanly.
    let demo_objs = full_demo_objects();
    let idx_bytes = &demo_objs
        .get("djmax/Assets/LocalAssets/index.json")
        .unwrap()
        .data;
    let idx_json: serde_json::Value = serde_json::from_slice(idx_bytes).unwrap();
    for key in ["gears", "notes", "technikaSkins", "technikaThemes"] {
        assert!(idx_json.get(key).is_some(), "expected key {key} in index.json");
    }
    for cat in [
        "RespectV Gears",
        "Notes",
        "Technika Skins",
        "Technika Themes",
        "DLC In-Game Gears",
    ] {
        assert!(
            gears.iter().any(|g| g.category == cat),
            "missing gear category: {cat}"
        );
    }
    assert!(gears.iter().any(|g| g.id == "GearAlice" && g.category == "RespectV Gears" && g.accent_color == "#C79855"));
    assert!(gears.iter().any(|g| g.id == "RespectV_Notes" && g.category == "Notes"));
    assert!(gears.iter().any(|g| g.id == "RespectV_Technika1" && g.category == "Technika Skins"));
    assert!(gears.iter().any(|g| g.id == "Technika1" && g.category == "Technika Themes"));

    // Download GearAlice into output_dir and verify local_status updates to Downloaded
    let alice = gears.iter().find(|g| g.id == "GearAlice").unwrap().clone();
    assert_eq!(alice.local_status.status, LocalStatus::Missing);
    let gear_items = browser
        .plan(&DownloadPlan::folders_of(vec![alice.prefix.clone()]), |_, _| {})
        .await
        .unwrap();
    assert_eq!(gear_items.len(), 2);
    let res = run_download(
        api,
        out_dir.clone(),
        gear_items,
        DownloaderOptions {
            workers: 2,
            verify_md5: true,
            ..Default::default()
        },
        CancellationToken::new(),
        |_| {},
    )
    .await;
    assert!(res.ok());
    assert_eq!(
        inspect_folder(&browser, &out_dir, &alice.prefix, None).status,
        LocalStatus::Downloaded
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[tokio::test]
async fn test_custom_protocol_security_cors_and_range() {
    let objs = full_demo_objects();
    let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", objs.clone())
        .await
        .unwrap();
    let cache_dir = temp_test_dir("proto_cache");
    let cfg = Config {
        api_url: srv.url,
        token: srv.token,
        root_prefix: "djmax/".to_string(),
        ..Config::default()
    }
    .normalised();
    let api = StashApi::new(cfg).await.unwrap();

    // 1. OPTIONS preflight -> 204 + CORS headers
    let opt_req = Request::builder()
        .method(Method::OPTIONS)
        .uri("http://stash.localhost/asset?key=djmax/Assets/DLC_Eyecatches/43_5684650_V_STAGE_PACK.png")
        .body(Vec::new())
        .unwrap();
    let opt_resp = handle_stash_request(opt_req, Some(api.clone()), &cache_dir).await;
    assert_eq!(opt_resp.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        opt_resp.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
        "*"
    );
    assert_eq!(
        opt_resp.headers().get(header::ACCESS_CONTROL_ALLOW_HEADERS).unwrap(),
        "Range"
    );

    // 2. Reject traversal `..`, backslash `\`, leading `/`, and outside prefixes with 403
    for bad_uri in [
        "http://stash.localhost/asset?key=djmax/Assets/../secret.png",
        "http://stash.localhost/asset?key=djmax%2FAssets%5Csecret.png",
        "http://stash.localhost/asset?key=%2Fdjmax%2FAssets%2Ftest.png",
        "http://stash.localhost/asset?key=OtherPrefix/secret.png",
    ] {
        let req = Request::builder()
            .method(Method::GET)
            .uri(bad_uri)
            .body(Vec::new())
            .unwrap();
        let resp = handle_stash_request(req, Some(api.clone()), &cache_dir).await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN, "uri={bad_uri}");
    }

    // 3. Serve PNG asset -> 200 OK + exact bytes
    let img_key = "djmax/Assets/DLC_Eyecatches/43_5684650_V_STAGE_PACK.png";
    let img_req = Request::builder()
        .method(Method::GET)
        .uri(format!("http://stash.localhost/asset?key={img_key}"))
        .body(Vec::new())
        .unwrap();
    let img_resp = handle_stash_request(img_req, Some(api.clone()), &cache_dir).await;
    assert_eq!(img_resp.status(), StatusCode::OK);
    assert_eq!(img_resp.headers().get(header::CONTENT_TYPE).unwrap(), "image/png");
    assert_eq!(img_resp.body(), &objs.get(img_key).unwrap().data);

    // 4. Range 206 support for `.ogg` preview streaming
    let ogg_key = "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/atashidesu_preview.ogg";
    let encoded_ogg: String = url::form_urlencoded::byte_serialize(ogg_key.as_bytes()).collect();
    let range_req = Request::builder()
        .method(Method::GET)
        .uri(format!("http://stash.localhost/asset?key={encoded_ogg}"))
        .header(header::RANGE, "bytes=0-127")
        .body(Vec::new())
        .unwrap();
    let range_resp = handle_stash_request(range_req, Some(api.clone()), &cache_dir).await;
    assert_eq!(range_resp.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        range_resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "audio/ogg"
    );
    assert_eq!(range_resp.body().len(), 128);
    assert_eq!(range_resp.body(), &objs.get(ogg_key).unwrap().data[..128]);

    // 5. Open-ended `Range: bytes=0-` against MockStashServer preserves `Range: bytes=0-` -> 206 Partial Content
    let webm_key = "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/Preview/atashidesu_preview.webm";
    let encoded_webm: String = url::form_urlencoded::byte_serialize(webm_key.as_bytes()).collect();
    let open_range_req = Request::builder()
        .method(Method::GET)
        .uri(format!("http://stash.localhost/asset?key={encoded_webm}"))
        .header(header::RANGE, "bytes=0-")
        .body(Vec::new())
        .unwrap();
    let open_range_resp = handle_stash_request(open_range_req, Some(api), &cache_dir).await;
    assert_eq!(open_range_resp.status(), StatusCode::PARTIAL_CONTENT);
    let webm_len = objs.get(webm_key).unwrap().data.len();
    assert_eq!(
        open_range_resp.headers().get(header::CONTENT_RANGE).unwrap(),
        &format!("bytes 0-{}/{webm_len}", webm_len - 1)
    );
    assert_eq!(open_range_resp.body(), &objs.get(webm_key).unwrap().data);

    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[tokio::test]
async fn test_library_audit_ignores_preview_folders() {
    let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", full_demo_objects())
        .await
        .unwrap();
    let out_dir = temp_test_dir("audit_preview_clean");
    let cfg = Config {
        api_url: srv.url,
        token: srv.token,
        root_prefix: "djmax/".to_string(),
        dlc_dir: "By_DLC".to_string(),
        song_dir: "Songs".to_string(),
        output_dir: out_dir.to_string_lossy().into_owned(),
        ..Config::default()
    }
    .normalised();

    let api = StashApi::new(cfg.clone()).await.unwrap();
    let browser = StashBrowser::new(api.clone());
    let dlcs = browser.dlcs(true).await.unwrap();
    let v_stage = dlcs.iter().find(|d| d.name == "V Stage").unwrap();
    let songs = browser.songs(v_stage, true).await.unwrap();
    let song_850 = songs.iter().find(|s| s.song_id_num() == Some(850)).unwrap().clone();

    // Download Preview/ ONLY first -> audit_local_library must NOT emit false missing-chart warnings!
    let prev_items = browser
        .plan(&DownloadPlan::previews_of(vec![song_850.clone()]), |_, _| {})
        .await
        .unwrap();
    let res_prev = run_download(
        api.clone(),
        out_dir.clone(),
        prev_items,
        DownloaderOptions {
            workers: 2,
            verify_md5: true,
            ..Default::default()
        },
        CancellationToken::new(),
        |_| {},
    )
    .await;
    assert!(res_prev.ok());

    let report_prev_only = audit_local_library(
        Some(&browser),
        &out_dir,
        &cfg.chart_dirs,
        &dlcs,
        &HashMap::new(),
        &HashMap::new(),
    );
    assert!(report_prev_only.exists);
    assert_eq!(report_prev_only.total_files, 4);
    assert!(
        report_prev_only.chart_issues.is_empty(),
        "Preview/ folder alone must not trigger chart warnings: {:?}",
        report_prev_only.chart_issues
    );

    // Download Chart and OGG/ too -> still zero chart issues, total 6 files
    let chart_items = browser
        .plan(&DownloadPlan::songs_of(vec![song_850], false), |_, _| {})
        .await
        .unwrap();
    let res_chart = run_download(
        api,
        out_dir.clone(),
        chart_items,
        DownloaderOptions {
            workers: 2,
            verify_md5: true,
            ..Default::default()
        },
        CancellationToken::new(),
        |_| {},
    )
    .await;
    assert!(res_chart.ok());

    let report_both = audit_local_library(
        Some(&browser),
        &out_dir,
        &cfg.chart_dirs,
        &dlcs,
        &HashMap::new(),
        &HashMap::new(),
    );
    assert_eq!(report_both.total_files, 6);
    assert!(report_both.chart_issues.is_empty());

    let _ = std::fs::remove_dir_all(&out_dir);
}
