use crate::core::api::{RemoteObject, StashApi};
use crate::core::config::Config;
use crate::core::error::{StashError, StashResult};
use crate::core::util::{
    long_path, name_from_key, natural_cmp, norm_key, normalise_prefix, rel_to_slash, safe_name,
    DEFAULT_CHART_DIRS, DEFAULT_DLC_DIR, DEFAULT_ROOT, DEFAULT_SONG_DIR,
};
use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dlc {
    pub name: String,
    pub prefix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Song {
    pub dlc: String,
    pub title: String,
    pub prefix: String,
    pub chart_prefix: Option<String>,
    pub chart_dir: Option<String>,
    pub subfolders: Vec<String>,
    #[serde(default)]
    pub song_id_num: Option<u32>,
    #[serde(default)]
    pub preview_prefix: Option<String>,
    #[serde(default)]
    pub has_preview: bool,
}

/// Extract a trailing `[123]` numeric song ID from a song folder/title string.
pub fn parse_song_id_num(title: &str) -> Option<u32> {
    let trimmed = title.trim().trim_end_matches('/');
    let rest = trimmed.strip_suffix(']')?;
    let (_, digits) = rest.rsplit_once('[')?;
    let digits = digits.trim();
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok()
}

pub fn is_full_video_key(key: &str) -> bool {
    let ext = name_from_key(key)
        .rsplit_once('.')
        .map(|(_, e)| e.trim().to_ascii_lowercase())
        .unwrap_or_default();
    matches!(ext.as_str(), "mp4" | "avi" | "mov" | "mkv" | "bik")
}

impl Song {
    pub fn has_chart_folder(&self) -> bool {
        self.chart_prefix.is_some()
    }

    pub fn id(&self) -> String {
        format!("{}/{}", self.dlc, self.title)
    }

    pub fn song_id_num(&self) -> Option<u32> {
        self.song_id_num.or_else(|| parse_song_id_num(&self.title))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderInfo {
    pub name: String,
    pub prefix: String,
    pub parent: String,
    pub is_song_container: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadItem {
    pub key: String,
    pub rel_path: PathBuf,
    pub rel_display: String,
    pub size: u64,
    pub etag: String,
}

impl DownloadItem {
    pub fn file_name(&self) -> String {
        self.rel_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| name_from_key(&self.key).to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PlanKind {
    Songs,
    SongFolder,
    Previews,
    Assets,
    Dlc,
    Folder,
    Files,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadPlan {
    pub kind: PlanKind,
    pub label: String,
    pub dlcs: Vec<Dlc>,
    pub songs: Vec<Song>,
    pub prefixes: Vec<String>,
    pub files: Vec<RemoteObject>,
    pub include_songs: bool,
}

impl DownloadPlan {
    pub fn describe(&self) -> String {
        match self.kind {
            PlanKind::Songs => format!("Songs ({})", self.label),
            PlanKind::SongFolder => format!("Full song folder ({})", self.label),
            PlanKind::Previews => format!("Previews ({})", self.label),
            PlanKind::Assets => format!("Assets ({})", self.label),
            PlanKind::Dlc => format!("DLC - assets + songs ({})", self.label),
            PlanKind::Folder => format!("Folder ({})", self.label),
            PlanKind::Files => format!("Files ({})", self.label),
        }
    }

    pub fn songs_of(songs: Vec<Song>, whole_folder: bool) -> Self {
        let label = summarize_names(songs.iter().map(|s| s.title.as_str()).collect());
        Self {
            kind: if whole_folder {
                PlanKind::SongFolder
            } else {
                PlanKind::Songs
            },
            label,
            dlcs: Vec::new(),
            songs,
            prefixes: Vec::new(),
            files: Vec::new(),
            include_songs: true,
        }
    }

    pub fn previews_of(songs: Vec<Song>) -> Self {
        let label = summarize_names(songs.iter().map(|s| s.title.as_str()).collect());
        Self {
            kind: PlanKind::Previews,
            label,
            dlcs: Vec::new(),
            songs,
            prefixes: Vec::new(),
            files: Vec::new(),
            include_songs: true,
        }
    }

    pub fn assets_of(dlcs: Vec<Dlc>) -> Self {
        let label = summarize_names(dlcs.iter().map(|d| d.name.as_str()).collect());
        Self {
            kind: PlanKind::Assets,
            label,
            dlcs,
            songs: Vec::new(),
            prefixes: Vec::new(),
            files: Vec::new(),
            include_songs: false,
        }
    }

    pub fn dlc_of(dlcs: Vec<Dlc>, include_songs: bool) -> Self {
        let label = summarize_names(dlcs.iter().map(|d| d.name.as_str()).collect());
        Self {
            kind: PlanKind::Dlc,
            label,
            dlcs,
            songs: Vec::new(),
            prefixes: Vec::new(),
            files: Vec::new(),
            include_songs,
        }
    }

    pub fn folders_of(prefixes: Vec<String>) -> Self {
        let normalised: Vec<String> = prefixes.iter().map(|p| normalise_prefix(p)).collect();
        let names: Vec<&str> = normalised.iter().map(|p| name_from_key(p)).collect();
        let label = summarize_names(names);
        Self {
            kind: PlanKind::Folder,
            label,
            dlcs: Vec::new(),
            songs: Vec::new(),
            prefixes: normalised,
            files: Vec::new(),
            include_songs: true,
        }
    }

    pub fn files_of(files: Vec<RemoteObject>) -> Self {
        let names: Vec<&str> = files.iter().map(|f| name_from_key(&f.key)).collect();
        let label = summarize_names(names);
        Self {
            kind: PlanKind::Files,
            label,
            dlcs: Vec::new(),
            songs: Vec::new(),
            prefixes: Vec::new(),
            files,
            include_songs: true,
        }
    }
}

fn summarize_names(names: Vec<&str>) -> String {
    if names.is_empty() {
        return "nothing selected".to_string();
    }
    let head = names.iter().take(2).copied().collect::<Vec<_>>().join(", ");
    if names.len() > 2 {
        format!("{head}, +{}", names.len() - 2)
    } else {
        head
    }
}

#[derive(Clone)]
pub struct StashBrowser {
    pub api: StashApi,
    dlc_cache: Arc<Mutex<Option<Vec<Dlc>>>>,
    song_cache: Arc<Mutex<HashMap<String, Vec<Song>>>>,
    size_cache: Arc<Mutex<HashMap<String, u64>>>,
}

impl StashBrowser {
    pub fn new(api: StashApi) -> Self {
        Self {
            api,
            dlc_cache: Arc::new(Mutex::new(None)),
            song_cache: Arc::new(Mutex::new(HashMap::new())),
            size_cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn cfg(&self) -> &Config {
        &self.api.config
    }

    pub fn clear_cache(&self) {
        if let Ok(mut g) = self.dlc_cache.lock() {
            *g = None;
        }
        if let Ok(mut g) = self.song_cache.lock() {
            g.clear();
        }
        if let Ok(mut g) = self.size_cache.lock() {
            g.clear();
        }
    }

    pub async fn dlcs(&self, force: bool) -> StashResult<Vec<Dlc>> {
        if !force {
            if let Ok(g) = self.dlc_cache.lock() {
                if let Some(ref cached) = *g {
                    return Ok(cached.clone());
                }
            }
        }
        let prefixes = self
            .api
            .list_folders(&self.cfg().dlc_root_prefix())
            .await?;
        let mut dlcs: Vec<Dlc> = prefixes
            .into_iter()
            .map(|prefix| {
                let name = name_from_key(&prefix).to_string();
                Dlc { name, prefix }
            })
            .collect();
        dlcs.sort_by(|a, b| natural_cmp(&a.name, &b.name));
        if let Ok(mut g) = self.dlc_cache.lock() {
            *g = Some(dlcs.clone());
        }
        Ok(dlcs)
    }

    pub async fn dlc_folders(&self, dlc: &Dlc) -> StashResult<Vec<FolderInfo>> {
        let prefixes = self.api.list_folders(&dlc.prefix).await?;
        let song_norm = norm_key(&self.cfg().song_dir);
        let mut out: Vec<FolderInfo> = prefixes
            .into_iter()
            .map(|prefix| {
                let name = name_from_key(&prefix).to_string();
                let is_song_container = norm_key(&name) == song_norm;
                FolderInfo {
                    name,
                    prefix,
                    parent: dlc.name.clone(),
                    is_song_container,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            (!a.is_song_container)
                .cmp(&(!b.is_song_container))
                .then_with(|| natural_cmp(&a.name, &b.name))
        });
        Ok(out)
    }

    pub async fn songs(&self, dlc: &Dlc, force: bool) -> StashResult<Vec<Song>> {
        if !force {
            if let Ok(g) = self.song_cache.lock() {
                if let Some(cached) = g.get(&dlc.name) {
                    return Ok(cached.clone());
                }
            }
        }
        let scanned = self.scan_songs(dlc).await?;
        if let Ok(mut g) = self.song_cache.lock() {
            g.insert(dlc.name.clone(), scanned.clone());
        }
        Ok(scanned)
    }

    async fn song_container(&self, dlc: &Dlc) -> StashResult<Option<String>> {
        let folders = self.api.list_folders(&dlc.prefix).await?;
        let target = norm_key(&self.cfg().song_dir);
        for prefix in folders {
            if norm_key(name_from_key(&prefix)) == target {
                return Ok(Some(prefix));
            }
        }
        Ok(None)
    }

    async fn scan_songs(&self, dlc: &Dlc) -> StashResult<Vec<Song>> {
        let Some(container) = self.song_container(dlc).await? else {
            return Ok(Vec::new());
        };
        let chart_norms: HashSet<String> = self
            .cfg()
            .chart_dirs
            .iter()
            .map(|c| norm_key(c))
            .collect();

        let prefixes = self.api.list_folders(&container).await?;
        let api = self.api.clone();

        let listed: Vec<StashResult<(String, Vec<String>)>> = stream::iter(prefixes)
            .map(|prefix| {
                let api = api.clone();
                async move {
                    let (sub_folders, _files) = api.list_children(&prefix).await?;
                    Ok((prefix, sub_folders))
                }
            })
            .buffer_unordered(10)
            .collect()
            .await;

        let mut songs = Vec::with_capacity(listed.len());
        for entry in listed {
            let (prefix, sub_folders) = entry?;
            let title = name_from_key(&prefix).to_string();
            let mut sub_names = Vec::with_capacity(sub_folders.len());
            let mut chart_prefix = None;
            let mut chart_dir = None;
            let mut preview_prefix = None;

            for full in sub_folders {
                let sub_name = name_from_key(&full).to_string();
                let nk = norm_key(&sub_name);
                if chart_prefix.is_none() && chart_norms.contains(&nk) {
                    chart_prefix = Some(full.clone());
                    chart_dir = Some(sub_name.clone());
                } else if preview_prefix.is_none() && nk == "preview" {
                    preview_prefix = Some(full.clone());
                }
                sub_names.push(sub_name);
            }
            sub_names.sort_by(|a, b| natural_cmp(a, b));
            let has_preview = preview_prefix.is_some();
            let song_id_num = parse_song_id_num(&title);

            songs.push(Song {
                dlc: dlc.name.clone(),
                title,
                prefix,
                chart_prefix,
                chart_dir,
                subfolders: sub_names,
                song_id_num,
                preview_prefix,
                has_preview,
            });
        }
        songs.sort_by(|a, b| natural_cmp(&a.title, &b.title));
        Ok(songs)
    }

    pub async fn prefix_size(&self, prefix: &str, use_server: bool) -> StashResult<u64> {
        if let Ok(g) = self.size_cache.lock() {
            if let Some(&cached) = g.get(prefix) {
                return Ok(cached);
            }
        }
        if use_server {
            if let Ok(stats) = self.api.stat_prefix(prefix).await {
                if let Ok(mut g) = self.size_cache.lock() {
                    g.insert(prefix.to_string(), stats.bytes);
                }
                return Ok(stats.bytes);
            }
        }
        let objs = self.api.list_objects(prefix).await?;
        let total: u64 = objs.iter().map(|o| o.size).sum();
        if let Ok(mut g) = self.size_cache.lock() {
            g.insert(prefix.to_string(), total);
        }
        Ok(total)
    }

    pub fn local_rel_path(&self, key: &str) -> PathBuf {
        let cfg = self.cfg();
        let root = &cfg.root_prefix;
        let stripped = if !root.is_empty() && key.starts_with(root) {
            &key[root.len()..]
        } else {
            key
        };

        let mut segs: Vec<&str> = stripped
            .split('/')
            .filter(|p| !p.is_empty() && *p != "." && *p != "..")
            .collect();

        let dlc_norm = norm_key(&cfg.dlc_dir);
        let song_norm = norm_key(&cfg.song_dir);
        let is_chart_or_mv = |seg: &str| {
            let nk = norm_key(seg);
            nk == "mv" || cfg.chart_dirs.iter().any(|c| norm_key(c) == nk)
        };

        match cfg.path_mode.as_str() {
            "dlc_root" => {
                if !dlc_norm.is_empty()
                    && segs.first().map(|s| norm_key(s) == dlc_norm).unwrap_or(false)
                {
                    segs.remove(0);
                }
            }
            "flat_songs" => {
                if !dlc_norm.is_empty()
                    && segs.first().map(|s| norm_key(s) == dlc_norm).unwrap_or(false)
                {
                    segs.remove(0);
                }
                if segs.len() >= 2 && norm_key(segs[1]) == song_norm {
                    segs.remove(1);
                    if segs.len() >= 3 && is_chart_or_mv(segs[2]) {
                        segs.remove(2);
                    }
                }
            }
            "flat_all_songs" => {
                if !dlc_norm.is_empty()
                    && segs.first().map(|s| norm_key(s) == dlc_norm).unwrap_or(false)
                {
                    segs.remove(0);
                }
                if segs.len() >= 2 && norm_key(segs[1]) == song_norm {
                    if segs.len() == 2 {
                        return PathBuf::new();
                    }
                    segs.remove(1); // Songs
                    segs.remove(0); // <DLC>
                    if segs.len() >= 2 && is_chart_or_mv(segs[1]) {
                        segs.remove(1);
                    }
                }
            }
            _ => {}
        }

        let mut out = PathBuf::new();
        for seg in segs {
            out.push(safe_name(seg, "_"));
        }
        out
    }

    pub fn apply_plan_filters(
        &self,
        items: Vec<DownloadItem>,
        output_dir: &Path,
    ) -> (Vec<DownloadItem>, usize) {
        let cfg = self.cfg();
        let mut kept = Vec::with_capacity(items.len());
        let mut pre_skipped = 0usize;

        for item in items {
            if !cfg.matches_file_filter(&item.key) {
                continue;
            }
            if cfg.missing_only && !cfg.overwrite {
                let dest = long_path(&output_dir.join(&item.rel_path));
                let part = dest.with_file_name(format!(
                    "{}.part",
                    dest.file_name().unwrap_or_default().to_string_lossy()
                ));
                if !part.is_file() {
                    if let Ok(meta) = std::fs::metadata(&dest) {
                        if meta.is_file() && (item.size == 0 || meta.len() == item.size) {
                            pre_skipped += 1;
                            continue;
                        }
                    }
                }
            }
            kept.push(item);
        }
        (kept, pre_skipped)
    }

    pub fn make_download_item(&self, obj: &RemoteObject) -> Option<DownloadItem> {
        if obj.key.ends_with('/') {
            return None;
        }
        let rel_path = self.local_rel_path(&obj.key);
        if rel_path.as_os_str().is_empty() {
            return None;
        }
        let rel_display = rel_to_slash(&rel_path);
        Some(DownloadItem {
            key: obj.key.clone(),
            rel_path,
            rel_display,
            size: obj.size,
            etag: obj.etag.clone(),
        })
    }

    pub async fn plan<F>(
        &self,
        plan: &DownloadPlan,
        mut on_progress: F,
    ) -> StashResult<Vec<DownloadItem>>
    where
        F: FnMut(usize, String),
    {
        match plan.kind {
            PlanKind::Songs | PlanKind::SongFolder => {
                let whole = matches!(plan.kind, PlanKind::SongFolder);
                self.plan_songs(&plan.songs, whole, &mut on_progress).await
            }
            PlanKind::Previews => self.plan_previews(&plan.songs, &mut on_progress).await,
            PlanKind::Assets => self.plan_dlc(&plan.dlcs, false, &mut on_progress).await,
            PlanKind::Dlc => {
                self.plan_dlc(&plan.dlcs, plan.include_songs, &mut on_progress)
                    .await
            }
            PlanKind::Folder => self.plan_folders(&plan.prefixes, &mut on_progress).await,
            PlanKind::Files => {
                let mut items = Vec::new();
                let mut seen = HashSet::new();
                for obj in &plan.files {
                    if seen.insert(obj.key.clone()) {
                        if let Some(item) = self.make_download_item(obj) {
                            items.push(item);
                        }
                    }
                }
                on_progress(items.len(), format!("{} file(s)", items.len()));
                Ok(items)
            }
        }
    }

    pub async fn plan_songs<F>(
        &self,
        songs: &[Song],
        whole_song_folder: bool,
        on_progress: &mut F,
    ) -> StashResult<Vec<DownloadItem>>
    where
        F: FnMut(usize, String),
    {
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let include_mv = whole_song_folder || self.cfg().file_filter == "videos_only";

        for song in songs {
            let prefix = if include_mv {
                song.prefix.as_str()
            } else {
                song.chart_prefix.as_deref().unwrap_or(song.prefix.as_str())
            };
            let objs = self.api.list_objects(prefix).await?;
            let mut count = 0usize;
            for obj in objs {
                if !include_mv && is_full_video_key(&obj.key) {
                    continue;
                }
                if seen.insert(obj.key.clone()) {
                    if let Some(item) = self.make_download_item(&obj) {
                        count += 1;
                        items.push(item);
                    }
                }
            }
            on_progress(items.len(), format!("{} ({count} files)", song.title));
        }
        Ok(items)
    }

    pub async fn plan_previews<F>(
        &self,
        songs: &[Song],
        on_progress: &mut F,
    ) -> StashResult<Vec<DownloadItem>>
    where
        F: FnMut(usize, String),
    {
        let mut items = Vec::new();
        let mut seen = HashSet::new();

        for song in songs {
            let Some(ref preview_prefix) = song.preview_prefix else {
                on_progress(items.len(), format!("{} (no preview folder)", song.title));
                continue;
            };
            let objs = self.api.list_objects(preview_prefix).await?;
            let mut count = 0usize;
            for obj in objs {
                if seen.insert(obj.key.clone()) {
                    if let Some(item) = self.make_download_item(&obj) {
                        count += 1;
                        items.push(item);
                    }
                }
            }
            on_progress(items.len(), format!("{} ({count} preview files)", song.title));
        }
        Ok(items)
    }

    pub async fn plan_dlc<F>(
        &self,
        dlcs: &[Dlc],
        include_songs: bool,
        on_progress: &mut F,
    ) -> StashResult<Vec<DownloadItem>>
    where
        F: FnMut(usize, String),
    {
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let song_norm = norm_key(&self.cfg().song_dir);

        for dlc in dlcs {
            let objs = self.api.list_objects(&dlc.prefix).await?;
            let mut kept = 0usize;
            for obj in objs {
                if !include_songs && is_song_key(&obj.key, &dlc.prefix, &song_norm) {
                    continue;
                }
                if seen.insert(obj.key.clone()) {
                    if let Some(item) = self.make_download_item(&obj) {
                        kept += 1;
                        items.push(item);
                    }
                }
            }
            on_progress(items.len(), format!("{} ({kept} files)", dlc.name));
        }
        Ok(items)
    }

    pub async fn plan_folders<F>(
        &self,
        prefixes: &[String],
        on_progress: &mut F,
    ) -> StashResult<Vec<DownloadItem>>
    where
        F: FnMut(usize, String),
    {
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        for prefix in prefixes {
            let norm = normalise_prefix(prefix);
            let objs = self.api.list_objects(&norm).await?;
            for obj in objs {
                if seen.insert(obj.key.clone()) {
                    if let Some(item) = self.make_download_item(&obj) {
                        items.push(item);
                    }
                }
            }
            on_progress(items.len(), norm);
        }
        Ok(items)
    }
}

fn is_song_key(key: &str, dlc_prefix: &str, song_norm: &str) -> bool {
    let rest = key.strip_prefix(dlc_prefix).unwrap_or(key);
    let first = rest.split('/').next().unwrap_or("");
    norm_key(first) == song_norm
}

#[derive(Debug, Clone)]
pub struct LayoutDetection {
    pub ok: bool,
    pub root_prefix: String,
    pub dlc_dir: String,
    pub song_dir: String,
    pub notes: Vec<String>,
}

pub async fn auto_detect_layout(cfg: &Config, api: &StashApi) -> LayoutDetection {
    let mut notes = Vec::new();
    let mut roots_to_try = Vec::new();
    if !cfg.root_prefix.is_empty() {
        roots_to_try.push(cfg.root_prefix.clone());
    } else {
        roots_to_try.push(String::new());
    }
    for extra in [DEFAULT_ROOT, ""] {
        if !roots_to_try.iter().any(|r| r == extra) {
            roots_to_try.push(extra.to_string());
        }
    }

    for raw_root in roots_to_try {
        let root_prefix = normalise_prefix(&raw_root);
        let root_label = if root_prefix.is_empty() {
            "<root>"
        } else {
            &root_prefix
        };
        let folders = match api.list_folders(&root_prefix).await {
            Ok(f) => f,
            Err(StashError::Auth(_)) => {
                notes.push(format!("{root_label} is outside this account/token scope"));
                continue;
            }
            Err(e) => {
                notes.push(format!("Could not list {root_label}: {e}"));
                continue;
            }
        };

        // Case 1: root/<dlc_dir>/<DLC>/...
        for folder in &folders {
            let name = name_from_key(folder);
            let nk = norm_key(name);
            if nk != norm_key(DEFAULT_DLC_DIR) && nk != "dlc" && nk != "dlcs" {
                continue;
            }
            let dlc_container = format!("{root_prefix}{name}/");
            if let Ok(dlcs) = api.list_folders(&dlc_container).await {
                if !dlcs.is_empty() {
                    let song_dir = guess_song_dir(api, &dlcs[0], &cfg.song_dir).await;
                    notes.push(format!("Layout: {root_prefix}{name}/<DLC>/{song_dir}/..."));
                    return LayoutDetection {
                        ok: true,
                        root_prefix,
                        dlc_dir: name.to_string(),
                        song_dir,
                        notes,
                    };
                }
            }
        }

        // Case 2: root itself holds DLC folders
        for folder in &folders {
            if looks_like_dlc(api, folder).await {
                let song_dir = guess_song_dir(api, folder, &cfg.song_dir).await;
                notes.push(format!(
                    "Layout: {root_prefix}<DLC>/{song_dir}/... (no DLC container folder)"
                ));
                return LayoutDetection {
                    ok: true,
                    root_prefix,
                    dlc_dir: String::new(),
                    song_dir,
                    notes,
                };
            }
        }

        notes.push(format!(
            "Nothing that looks like a DLC folder under {root_label}"
        ));
    }

    LayoutDetection {
        ok: false,
        root_prefix: cfg.root_prefix.clone(),
        dlc_dir: cfg.dlc_dir.clone(),
        song_dir: cfg.song_dir.clone(),
        notes,
    }
}

async fn looks_like_dlc(api: &StashApi, prefix: &str) -> bool {
    let Ok(children) = api.list_folders(prefix).await else {
        return false;
    };
    if children.is_empty() {
        return false;
    }
    let interesting: HashSet<String> = [
        norm_key(DEFAULT_SONG_DIR),
        "gears".to_string(),
        "assets".to_string(),
        "otherassets".to_string(),
        "gear".to_string(),
        "fonts".to_string(),
    ]
    .into_iter()
    .collect();

    for child in &children {
        if interesting.contains(&norm_key(name_from_key(child))) {
            return true;
        }
    }

    let chart_norms: HashSet<String> = DEFAULT_CHART_DIRS.iter().map(|c| norm_key(c)).collect();
    for child in children.iter().take(4) {
        if let Ok(grand) = api.list_folders(child).await {
            if grand
                .iter()
                .any(|g| chart_norms.contains(&norm_key(name_from_key(g))))
            {
                return true;
            }
        }
    }
    false
}

async fn guess_song_dir(api: &StashApi, dlc_prefix: &str, fallback: &str) -> String {
    let Ok(children) = api.list_folders(dlc_prefix).await else {
        return fallback.to_string();
    };
    for child in children {
        let name = name_from_key(&child);
        let nk = norm_key(name);
        if nk == norm_key(DEFAULT_SONG_DIR) || nk == "song" || nk == "songs" {
            return name.to_string();
        }
    }
    fallback.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::demo::{spawn_mock_server, DemoObject};
    use std::collections::BTreeMap;

    #[test]
    fn test_parse_song_id_num_and_video_ext() {
        assert_eq!(parse_song_id_num("AI[UE]OON [737]"), Some(737));
        assert_eq!(
            parse_song_id_num("atashidesu (feat. Hatsune Miku) - Sobrem [850]/"),
            Some(850)
        );
        assert_eq!(parse_song_id_num("No Id Here"), None);
        assert_eq!(parse_song_id_num("Bad [abc]"), None);

        assert!(is_full_video_key("By_DLC/V Stage/Songs/X/Chart and OGG/x.mp4"));
        assert!(is_full_video_key("a/b/c.MKV"));
        assert!(is_full_video_key("a/b/c.bik"));
        assert!(!is_full_video_key("a/b/Preview/x_preview.webm"));
        assert!(!is_full_video_key("a/b/Chart and OGG/x.ogg"));
    }

    #[tokio::test]
    async fn test_plan_songs_excludes_mv_inside_chart_folder() {
        let mut objs = BTreeMap::new();
        for key in [
            "djmax/By_DLC/V Stage/Songs/Test [850]/Chart and OGG/test.ogg",
            "djmax/By_DLC/V Stage/Songs/Test [850]/Chart and OGG/test_4b_nm.pt",
            "djmax/By_DLC/V Stage/Songs/Test [850]/Chart and OGG/test.mp4",
            "djmax/By_DLC/V Stage/Songs/Test [850]/Preview/eyecatch.png",
            "djmax/By_DLC/V Stage/Songs/Test [850]/Preview/test_preview.webm",
        ] {
            objs.insert(
                key.to_string(),
                DemoObject {
                    data: b"demo".to_vec(),
                    etag: "fe01ce2a7fbac8fafaed7c982a04e229".to_string(),
                },
            );
        }
        let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", objs)
            .await
            .unwrap();
        let cfg = Config {
            api_url: srv.url,
            token: srv.token,
            ..Config::default()
        }
        .normalised();
        let browser = StashBrowser::new(StashApi::new(cfg).await.unwrap());
        let dlcs = browser.dlcs(true).await.unwrap();
        let songs = browser.songs(&dlcs[0], true).await.unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].song_id_num, Some(850));
        assert!(songs[0].has_preview);
        assert!(songs[0].preview_prefix.is_some());

        // Chart + OGG only -> excludes .mp4 inside Chart and OGG/ and excludes Preview/
        let chart_only = browser
            .plan(&DownloadPlan::songs_of(songs.clone(), false), |_, _| {})
            .await
            .unwrap();
        assert_eq!(chart_only.len(), 2);
        assert!(!chart_only.iter().any(|i| i.key.ends_with(".mp4")));

        // Songs + MV -> includes Chart and OGG/*.mp4 and Preview/*
        let full = browser
            .plan(&DownloadPlan::songs_of(songs.clone(), true), |_, _| {})
            .await
            .unwrap();
        assert_eq!(full.len(), 5);
        assert!(full.iter().any(|i| i.key.ends_with(".mp4")));

        // Previews only -> includes Preview/*
        let previews = browser
            .plan(&DownloadPlan::previews_of(songs), |_, _| {})
            .await
            .unwrap();
        assert_eq!(previews.len(), 2);
        assert!(previews.iter().all(|i| i.key.contains("/Preview/")));
    }
}
