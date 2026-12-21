use crate::core::api::{RemoteObject, StashApi};
use crate::core::browser::{is_full_video_key, Dlc, FolderInfo, Song, StashBrowser};
use crate::core::config::Config;
use crate::core::error::StashResult;
use crate::core::library::{inspect_folder, LocalSummary};
use crate::core::util::{name_from_key, natural_cmp, norm_key, normalise_prefix};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Resolve an `Assets/...` key relative to `cfg.root_prefix`.
pub fn asset_key(cfg: &Config, rel: &str) -> String {
    let clean = rel.trim_start_matches('/');
    if cfg.root_prefix.is_empty() {
        clean.to_string()
    } else if clean.starts_with(&cfg.root_prefix) {
        clean.to_string()
    } else {
        format!("{}{}", cfg.root_prefix, clean)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DlcEyecatchMap {
    pub dlcs: HashMap<String, Option<String>>,
    pub gear_packs: HashMap<String, Option<String>>,
}

impl DlcEyecatchMap {
    pub fn from_json_bytes(bytes: &[u8]) -> Option<Self> {
        let val: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let obj = val.as_object()?;

        // Support either structured `{ "dlcs": {...}, "gear_packs": {...} }`
        // or flat `{ "Arcaea": "Assets/DLC_Eyecatches/...", "Portable 1": null }`.
        if obj.contains_key("dlcs") || obj.contains_key("gear_packs") || obj.contains_key("gearPacks") {
            let mut out = Self::default();
            if let Some(dmap) = obj.get("dlcs").and_then(|v| v.as_object()) {
                for (k, v) in dmap {
                    out.dlcs.insert(k.clone(), v.as_str().map(|s| s.to_string()));
                }
            }
            if let Some(gmap) = obj
                .get("gear_packs")
                .or_else(|| obj.get("gearPacks"))
                .and_then(|v| v.as_object())
            {
                for (k, v) in gmap {
                    out.gear_packs
                        .insert(k.clone(), v.as_str().map(|s| s.to_string()));
                }
            }
            return Some(out);
        }

        let mut out = Self::default();
        for (k, v) in obj {
            out.dlcs.insert(k.clone(), v.as_str().map(|s| s.to_string()));
        }
        Some(out)
    }
}

/// Fetch `<root_prefix>Assets/DLC_Eyecatches/dlc_eyecatch_map.json`.
/// Returns an empty map cleanly on 404 or network failure (zero-404 tolerant).
pub async fn fetch_dlc_eyecatch_map(api: &StashApi) -> DlcEyecatchMap {
    let key = asset_key(&api.config, "Assets/DLC_Eyecatches/dlc_eyecatch_map.json");
    let Ok(resp) = api.open_object(&key, 0).await else {
        return DlcEyecatchMap::default();
    };
    if resp.status() != StatusCode::OK && resp.status() != StatusCode::PARTIAL_CONTENT {
        return DlcEyecatchMap::default();
    }
    let Ok(bytes) = resp.bytes().await else {
        return DlcEyecatchMap::default();
    };
    DlcEyecatchMap::from_json_bytes(&bytes).unwrap_or_default()
}

/// Resolve the eyecatch R2 key for a DLC name, or `None` for base/unmapped DLCs.
pub fn dlc_eyecatch_key(cfg: &Config, dlc_name: &str, map: &DlcEyecatchMap) -> Option<String> {
    if let Some(val_opt) = map.dlcs.get(dlc_name) {
        return val_opt
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|k| asset_key(cfg, k));
    }
    let target_norm = norm_key(dlc_name);
    for (k, val_opt) in &map.dlcs {
        if k.eq_ignore_ascii_case(dlc_name) || norm_key(k) == target_norm {
            return val_opt
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|v| asset_key(cfg, v));
        }
    }
    None
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SongPreviewEntry {
    #[serde(default)]
    pub eyecatch: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default, rename = "previewOgg", alias = "preview_ogg")]
    pub preview_ogg: Option<String>,
    #[serde(default, rename = "previewWebm", alias = "preview_webm")]
    pub preview_webm: Option<String>,
    #[serde(default, rename = "hasMv", alias = "has_mv")]
    pub has_mv: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SongMediaKeys {
    pub eyecatch_key: Option<String>,
    pub cover_key: Option<String>,
    pub preview_ogg_key: Option<String>,
    pub preview_webm_key: Option<String>,
    pub has_mv: bool,
}

/// Fetch `<root_prefix>Assets/song_preview_index.json`. Returns empty map if missing.
pub async fn fetch_song_preview_index(api: &StashApi) -> HashMap<String, SongPreviewEntry> {
    let key = asset_key(&api.config, "Assets/song_preview_index.json");
    let Ok(resp) = api.open_object(&key, 0).await else {
        return HashMap::new();
    };
    if resp.status() != StatusCode::OK && resp.status() != StatusCode::PARTIAL_CONTENT {
        return HashMap::new();
    }
    let Ok(bytes) = resp.bytes().await else {
        return HashMap::new();
    };
    serde_json::from_slice::<HashMap<String, SongPreviewEntry>>(&bytes).unwrap_or_default()
}

/// Zero-404 song media resolver: checks `song_preview_index.json` first, then `files_opt` if inspected,
/// else returns `None` without triggering blind HTTP 404 probes.
pub fn resolve_song_media(
    cfg: &Config,
    song: &Song,
    preview_index: &HashMap<String, SongPreviewEntry>,
    files_opt: Option<&[RemoteObject]>,
) -> SongMediaKeys {
    if let Some(id) = song.song_id_num() {
        let id_str = id.to_string();
        if let Some(entry) = preview_index.get(&id_str) {
            let eyecatch_key = entry
                .eyecatch
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|k| asset_key(cfg, k))
                .or_else(|| {
                    entry
                        .cover
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(|k| asset_key(cfg, k))
                });
            let cover_key = entry
                .cover
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|k| asset_key(cfg, k));
            let preview_ogg_key = entry
                .preview_ogg
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|k| asset_key(cfg, k));
            let preview_webm_key = entry
                .preview_webm
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|k| asset_key(cfg, k));

            return SongMediaKeys {
                eyecatch_key,
                cover_key,
                preview_ogg_key,
                preview_webm_key,
                has_mv: entry.has_mv,
            };
        }
    }

    let Some(files) = files_opt else {
        return SongMediaKeys::default();
    };

    let mut eyecatch: Option<String> = None;
    let mut cover: Option<String> = None;
    let mut preview_ogg: Option<String> = None;
    let mut preview_webm: Option<String> = None;
    let mut has_mv = false;

    for obj in files {
        let lower = obj.key.to_ascii_lowercase();
        let fname = name_from_key(&lower);
        let in_preview = lower.contains("/preview/");
        if in_preview {
            if fname == "eyecatch.png" || fname == "eyecatch.jpg" || fname == "eyecatch.webp" {
                eyecatch = Some(obj.key.clone());
            } else if fname.starts_with("song_pic_f_") && fname.ends_with(".png") {
                if cover.is_none() || fname.ends_with("_01.png") {
                    cover = Some(obj.key.clone());
                }
            } else if fname.ends_with(".png") && cover.is_none() {
                cover = Some(obj.key.clone());
            } else if fname.ends_with("_preview.ogg") || (fname.ends_with(".ogg") && preview_ogg.is_none()) {
                preview_ogg = Some(obj.key.clone());
            } else if fname.ends_with("_preview.webm") || (fname.ends_with(".webm") && preview_webm.is_none()) {
                preview_webm = Some(obj.key.clone());
            }
        }
        if is_full_video_key(&obj.key) {
            has_mv = true;
        }
    }

    SongMediaKeys {
        eyecatch_key: eyecatch.or_else(|| cover.clone()),
        cover_key: cover,
        preview_ogg_key: preview_ogg,
        preview_webm_key: preview_webm,
        has_mv,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetFileEntry {
    pub key: String,
    pub name: String,
    pub rel_path: String,
    pub size: u64,
    pub etag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GearAssetEntry {
    pub id: String,
    pub display_name: String,
    pub category: String,
    pub accent_color: String,
    pub file_count: usize,
    pub prefix: String,
    pub thumbnail_key: Option<String>,
    #[serde(default)]
    pub preview_type: String,
    #[serde(default)]
    pub preview_layers: Vec<String>,
    #[serde(default)]
    pub preview_audio_key: Option<String>,
    pub files: Vec<AssetFileEntry>,
    pub local_status: LocalSummary,
}

#[derive(Debug, Clone, Deserialize)]
struct RawLocalAssetItem {
    #[serde(default)]
    id: String,
    #[serde(default, rename = "displayName", alias = "display_name")]
    display_name: String,
    #[serde(default)]
    category: String,
    #[serde(default, rename = "accentColor", alias = "accent_color", alias = "accent")]
    accent_color: String,
    #[serde(default, rename = "fileCount", alias = "file_count")]
    file_count: usize,
    #[serde(default, alias = "path")]
    prefix: String,
    #[serde(default, rename = "previewLayerKey", alias = "preview_layer_key", alias = "thumbnail_key", alias = "thumbnailKey", alias = "thumb")]
    preview_layer_key: Option<String>,
    #[serde(default, rename = "previewType", alias = "preview_type")]
    preview_type: String,
    #[serde(default, rename = "previewLayers", alias = "preview_layers")]
    preview_layers: Vec<String>,
    #[serde(default, rename = "previewAudioKey", alias = "preview_audio_key")]
    preview_audio_key: Option<String>,
}

fn local_asset_key(cfg: &Config, rel: &str) -> String {
    let clean = rel.trim_start_matches('/');
    if clean.starts_with("Assets/")
        || (!cfg.root_prefix.is_empty() && clean.starts_with(&cfg.root_prefix))
    {
        asset_key(cfg, clean)
    } else {
        asset_key(cfg, &format!("Assets/LocalAssets/{clean}"))
    }
}

fn normalise_asset_category(raw: &str, prefix: &str) -> String {
    let r = raw.trim().to_ascii_lowercase();
    let p = prefix.to_ascii_lowercase();
    if r.contains("coolbomb") || p.contains("/coolbombs") {
        "CoolBombs".to_string()
    } else if r.contains("combo") || p.contains("/combos") {
        "Combos".to_string()
    } else if r.contains("judgement") || r.contains("judgment") || p.contains("/judgements") {
        "Judgements".to_string()
    } else if r.contains("note") || p.contains("/notes") {
        "Notes".to_string()
    } else if r.contains("ui theme") || r == "uithemes" || p.contains("/uithemes") {
        "UI Themes".to_string()
    } else if r.contains("mode theme") || r == "modethemes" || p.contains("assets/themes/modes") {
        "Mode Themes".to_string()
    } else if r.contains("outgame") || r == "outgamevideos" || p.contains("assets/themes/outgame") {
        "Outgame BGAs".to_string()
    } else if r.contains("sfx") || r.contains("audio") || p.contains("assets/sfx") {
        "SFX & Audio".to_string()
    } else if r.contains("technika theme") || r.contains("theme") || p.contains("technikathemes") {
        "Technika Themes".to_string()
    } else if r.contains("technika skin") || p.contains("respectv_technika") {
        "Technika Skins".to_string()
    } else if r.contains("dlc") {
        "DLC In-Game Gears".to_string()
    } else {
        "RespectV Gears".to_string()
    }
}

fn parse_local_assets_index(cfg: &Config, bytes: &[u8]) -> Option<Vec<RawLocalAssetItem>> {
    let val: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let mut out = Vec::new();

    if let Some(arr) = val.as_array() {
        for item in arr {
            if let Ok(parsed) = serde_json::from_value::<RawLocalAssetItem>(item.clone()) {
                out.push(parsed);
            }
        }
        return Some(out);
    }

    let obj = val.as_object()?;
    for array_key in [
        "gears",
        "items",
        "entries",
        "packs",
        "notes",
        "coolbombs",
        "combos",
        "judgements",
        "skins",
        "technikaSkins",
        "technika_skins",
        "themes",
        "technikaThemes",
        "technika_themes",
        "uiThemes",
        "ui_themes",
        "modeThemes",
        "mode_themes",
        "outgameVideos",
        "outgame_videos",
        "sfx",
    ] {
        if let Some(arr) = obj.get(array_key).and_then(|v| v.as_array()) {
            let default_cat = match array_key {
                "notes" => "Notes",
                "coolbombs" => "CoolBombs",
                "combos" => "Combos",
                "judgements" => "Judgements",
                "skins" | "technikaSkins" | "technika_skins" => "Technika Skins",
                "themes" | "technikaThemes" | "technika_themes" => "Technika Themes",
                "uiThemes" | "ui_themes" => "UI Themes",
                "modeThemes" | "mode_themes" => "Mode Themes",
                "outgameVideos" | "outgame_videos" => "Outgame BGAs",
                "sfx" => "SFX & Audio",
                _ => "RespectV Gears",
            };
            for item in arr {
                if let Ok(mut parsed) = serde_json::from_value::<RawLocalAssetItem>(item.clone()) {
                    if parsed.category.is_empty() {
                        parsed.category = default_cat.to_string();
                    }
                    out.push(parsed);
                }
            }
        }
    }

    if out.is_empty() {
        // Also support `{ "RespectV": [...], ... }` or similar? Only return Some if keys existed.
        if obj.contains_key("gears") || obj.contains_key("items") {
            return Some(out);
        }
        return None;
    }

    let _ = cfg;
    Some(out)
}

/// Load `Assets/LocalAssets/index.json` (with fallback to `list_children`) plus `DLC In-Game Gears`.
pub async fn load_gears_assets(
    browser: &StashBrowser,
    output_dir: &Path,
    dlcs: &[Dlc],
    folders_by_dlc: Option<&HashMap<String, Vec<FolderInfo>>>,
) -> StashResult<Vec<GearAssetEntry>> {
    let cfg = browser.cfg();
    let index_key = asset_key(cfg, "Assets/LocalAssets/index.json");
    let mut entries: Vec<GearAssetEntry> = Vec::new();

    let mut loaded_from_index = false;
    if let Ok(resp) = browser.api.open_object(&index_key, 0).await {
        if resp.status() == StatusCode::OK || resp.status() == StatusCode::PARTIAL_CONTENT {
            if let Ok(bytes) = resp.bytes().await {
                if let Some(raw_items) = parse_local_assets_index(cfg, &bytes) {
                    loaded_from_index = true;
                    for raw in raw_items {
                        let prefix = if raw.prefix.is_empty() {
                            normalise_prefix(&asset_key(
                                cfg,
                                &format!("Assets/LocalAssets/RespectV/gears/{}/", raw.id),
                            ))
                        } else {
                            let resolved = local_asset_key(cfg, &raw.prefix);
                            if raw.prefix.ends_with(".mp4")
                                || raw.prefix.ends_with(".ogg")
                                || raw.prefix.ends_with(".json")
                            {
                                resolved
                            } else {
                                normalise_prefix(&resolved)
                            }
                        };
                        let id = if raw.id.is_empty() {
                            name_from_key(&prefix).to_string()
                        } else {
                            raw.id
                        };
                        let display_name = if raw.display_name.is_empty() {
                            id.clone()
                        } else {
                            raw.display_name
                        };
                        let category = normalise_asset_category(&raw.category, &prefix);
                        let accent_color = if raw.accent_color.is_empty() {
                            "#4cc9f0".to_string()
                        } else {
                            raw.accent_color
                        };
                        let thumbnail_key = raw
                            .preview_layer_key
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map(|k| local_asset_key(cfg, k));
                        let preview_layers: Vec<String> = raw
                            .preview_layers
                            .iter()
                            .filter(|s| !s.trim().is_empty())
                            .map(|k| local_asset_key(cfg, k))
                            .collect();
                        let preview_audio_key = raw
                            .preview_audio_key
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map(|k| local_asset_key(cfg, k));
                        let local_status = inspect_folder(browser, output_dir, &prefix, None);

                        entries.push(GearAssetEntry {
                            id,
                            display_name,
                            category,
                            accent_color,
                            file_count: raw.file_count,
                            prefix,
                            thumbnail_key,
                            preview_type: raw.preview_type,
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

    if !loaded_from_index {
        // Fallback: list_children under <root_prefix>Assets/LocalAssets/
        let local_assets_root = asset_key(cfg, "Assets/LocalAssets/");
        if let Ok((top_folders, _)) = browser.api.list_children(&local_assets_root).await {
            for folder in top_folders {
                let name = name_from_key(&folder).to_string();
                let lower = name.to_ascii_lowercase();
                if lower == "respectv" {
                    if let Ok((rv_folders, _)) = browser.api.list_children(&folder).await {
                        for rvf in rv_folders {
                            let rv_name = name_from_key(&rvf).to_ascii_lowercase();
                            if rv_name == "gears" {
                                if let Ok((gear_dirs, _)) = browser.api.list_children(&rvf).await {
                                    for gd in gear_dirs {
                                        let gid = name_from_key(&gd).to_string();
                                        let local_status =
                                            inspect_folder(browser, output_dir, &gd, None);
                                        entries.push(GearAssetEntry {
                                            id: gid.clone(),
                                            display_name: gid.strip_prefix("Gear").unwrap_or(&gid).to_string(),
                                            category: "RespectV Gears".to_string(),
                                            accent_color: "#4cc9f0".to_string(),
                                            file_count: 0,
                                            prefix: gd,
                                            thumbnail_key: None,
                                            preview_type: "gear".to_string(),
                                            preview_layers: Vec::new(),
                                            preview_audio_key: None,
                                            files: Vec::new(),
                                            local_status,
                                        });
                                    }
                                }
                            } else if rv_name == "notes" {
                                let local_status = inspect_folder(browser, output_dir, &rvf, None);
                                entries.push(GearAssetEntry {
                                    id: "RespectV_Notes".to_string(),
                                    display_name: "RespectV Notes (_common)".to_string(),
                                    category: "Notes".to_string(),
                                    accent_color: "#a78bfa".to_string(),
                                    file_count: 0,
                                    prefix: rvf,
                                    thumbnail_key: None,
                                    preview_type: "note".to_string(),
                                    preview_layers: Vec::new(),
                                    preview_audio_key: None,
                                    files: Vec::new(),
                                    local_status,
                                });
                            }
                        }
                    }
                } else if lower.starts_with("respectv_technika") {
                    let local_status = inspect_folder(browser, output_dir, &folder, None);
                    entries.push(GearAssetEntry {
                        id: name.clone(),
                        display_name: name.replace('_', " "),
                        category: "Technika Skins".to_string(),
                        accent_color: "#f59e0b".to_string(),
                        file_count: 0,
                        prefix: folder,
                        thumbnail_key: None,
                        preview_type: "skin".to_string(),
                        preview_layers: Vec::new(),
                        preview_audio_key: None,
                        files: Vec::new(),
                        local_status,
                    });
                } else if lower == "technikathemes" {
                    if let Ok((theme_dirs, _)) = browser.api.list_children(&folder).await {
                        for td in theme_dirs {
                            let tid = name_from_key(&td).to_string();
                            let local_status = inspect_folder(browser, output_dir, &td, None);
                            entries.push(GearAssetEntry {
                                id: tid.clone(),
                                display_name: tid,
                                category: "Technika Themes".to_string(),
                                accent_color: "#38bdf8".to_string(),
                                file_count: 0,
                                prefix: td,
                                thumbnail_key: None,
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

    // Add DLC In-Game Gears (`By_DLC/*/Gears/`)
    for dlc in dlcs {
        let gear_prefix_opt = if let Some(map) = folders_by_dlc {
            map.get(&dlc.name).and_then(|folders| {
                folders
                    .iter()
                    .find(|f| {
                        let nk = norm_key(&f.name);
                        nk == "gears" || nk == "gear"
                    })
                    .map(|f| f.prefix.clone())
            })
        } else {
            None
        };

        if let Some(gear_prefix) = gear_prefix_opt {
            let local_status = inspect_folder(browser, output_dir, &gear_prefix, None);
            entries.push(GearAssetEntry {
                id: format!("dlc_gear_{}", dlc.name),
                display_name: format!("{} Gears", dlc.name),
                category: "DLC In-Game Gears".to_string(),
                accent_color: "#fb7185".to_string(),
                file_count: 0,
                prefix: gear_prefix,
                thumbnail_key: None,
                preview_type: "gear".to_string(),
                preview_layers: Vec::new(),
                preview_audio_key: None,
                files: Vec::new(),
                local_status,
            });
        }
    }

    entries.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| natural_cmp(&a.display_name, &b.display_name))
    });

    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_asset_key_respects_root_prefix() {
        let demo_cfg = Config {
            root_prefix: "djmax/".to_string(),
            ..Config::default()
        }
        .normalised();
        assert_eq!(
            asset_key(&demo_cfg, "Assets/DLC_Eyecatches/dlc_eyecatch_map.json"),
            "djmax/Assets/DLC_Eyecatches/dlc_eyecatch_map.json"
        );
        assert_eq!(
            asset_key(&demo_cfg, "djmax/Assets/song_preview_index.json"),
            "djmax/Assets/song_preview_index.json"
        );

        let prod_cfg = Config {
            root_prefix: "".to_string(),
            ..Config::default()
        }
        .normalised();
        assert_eq!(
            asset_key(&prod_cfg, "Assets/song_preview_index.json"),
            "Assets/song_preview_index.json"
        );
    }

    #[test]
    fn test_dlc_eyecatch_map_and_fallback() {
        let raw = br#"{
            "dlcs": {
                "Arcaea": "Assets/DLC_Eyecatches/38_3966190_Arcaea_PACK.jpg",
                "Portable 1": null
            },
            "gear_packs": {
                "02": "Assets/DLC_Eyecatches/02_1117550_EXCLUSIVE_GEAR_PACK.jpg"
            }
        }"#;
        let map = DlcEyecatchMap::from_json_bytes(raw).unwrap();
        let cfg = Config {
            root_prefix: "djmax/".to_string(),
            ..Config::default()
        }
        .normalised();

        assert_eq!(
            dlc_eyecatch_key(&cfg, "Arcaea", &map).as_deref(),
            Some("djmax/Assets/DLC_Eyecatches/38_3966190_Arcaea_PACK.jpg")
        );
        assert_eq!(dlc_eyecatch_key(&cfg, "Portable 1", &map), None);
        assert_eq!(dlc_eyecatch_key(&cfg, "Respect", &map), None);
    }

    #[test]
    fn test_resolve_song_media_zero_404() {
        let cfg = Config {
            root_prefix: "".to_string(),
            ..Config::default()
        }
        .normalised();
        let mut idx = HashMap::new();
        idx.insert(
            "850".to_string(),
            SongPreviewEntry {
                eyecatch: Some("By_DLC/V Stage/Songs/850/Preview/eyecatch.png".to_string()),
                cover: Some("By_DLC/V Stage/Songs/850/Preview/song_pic_f_atashidesu_01.png".to_string()),
                preview_ogg: Some("By_DLC/V Stage/Songs/850/Preview/atashidesu_preview.ogg".to_string()),
                preview_webm: Some("By_DLC/V Stage/Songs/850/Preview/atashidesu_preview.webm".to_string()),
                has_mv: true,
            },
        );
        let song_850 = Song {
            dlc: "V Stage".to_string(),
            title: "atashidesu [850]".to_string(),
            prefix: "By_DLC/V Stage/Songs/atashidesu [850]/".to_string(),
            chart_prefix: None,
            chart_dir: None,
            subfolders: vec![],
            song_id_num: Some(850),
            preview_prefix: None,
            has_preview: true,
        };
        let m = resolve_song_media(&cfg, &song_850, &idx, None);
        assert_eq!(
            m.eyecatch_key.as_deref(),
            Some("By_DLC/V Stage/Songs/850/Preview/eyecatch.png")
        );
        assert!(m.has_mv);

        // Unindexed song without inspected files -> clean None (zero 404 probes)
        let song_unknown = Song {
            dlc: "Arcaea".to_string(),
            title: "Halcyon [222]".to_string(),
            prefix: "By_DLC/Arcaea/Songs/Halcyon [222]/".to_string(),
            chart_prefix: None,
            chart_dir: None,
            subfolders: vec![],
            song_id_num: Some(222),
            preview_prefix: None,
            has_preview: false,
        };
        let m2 = resolve_song_media(&cfg, &song_unknown, &idx, None);
        assert_eq!(m2.eyecatch_key, None);
    }

    #[test]
    fn test_parse_local_assets_index_r2_migrate_schema() {
        let cfg = Config {
            root_prefix: "".to_string(),
            ..Config::default()
        }
        .normalised();
        let raw = br##"{
            "gears": [
                {
                    "id": "GearAlice",
                    "displayName": "Alice",
                    "accentColor": "#C79855",
                    "fileCount": 15,
                    "prefix": "Assets/LocalAssets/RespectV/gears/GearAlice/",
                    "previewLayerKey": "Assets/LocalAssets/RespectV/gears/GearAlice/gear_bg_solid.png"
                }
            ],
            "notes": [
                {
                    "id": "RespectV_notes_common",
                    "displayName": "Respect V Common Notes",
                    "accentColor": "#4EA8DE",
                    "fileCount": 43,
                    "prefix": "Assets/LocalAssets/RespectV/notes/_common/"
                }
            ],
            "technikaSkins": [
                {
                    "id": "RespectV_Technika1",
                    "displayName": "Respect V Technika 1 Skin",
                    "accentColor": "#2058FC",
                    "fileCount": 12,
                    "prefix": "Assets/LocalAssets/RespectV_Technika1/"
                }
            ],
            "technikaThemes": [
                {
                    "id": "Technika1",
                    "displayName": "Technika 1 (Techlook)",
                    "accentColor": "#2058FC",
                    "fileCount": 20,
                    "prefix": "Assets/LocalAssets/TechnikaThemes/Technika1/"
                }
            ]
        }"##;

        let items = parse_local_assets_index(&cfg, raw).expect("parse LocalAssets index.json");
        assert_eq!(items.len(), 4);
        assert_eq!(items[0].id, "GearAlice");
        assert_eq!(
            normalise_asset_category(&items[0].category, &items[0].prefix),
            "RespectV Gears"
        );
        assert_eq!(items[1].id, "RespectV_notes_common");
        assert_eq!(
            normalise_asset_category(&items[1].category, &items[1].prefix),
            "Notes"
        );
        assert_eq!(items[2].id, "RespectV_Technika1");
        assert_eq!(
            normalise_asset_category(&items[2].category, &items[2].prefix),
            "Technika Skins"
        );
        assert_eq!(items[3].id, "Technika1");
        assert_eq!(
            normalise_asset_category(&items[3].category, &items[3].prefix),
            "Technika Themes"
        );
    }
}
