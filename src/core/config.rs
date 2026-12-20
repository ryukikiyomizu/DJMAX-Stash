use crate::core::auth::uses_cloudflare_access;
use crate::core::error::{StashError, StashResult};
use crate::core::util::{
    deobfuscate, name_from_key, normalise_prefix, obfuscate, DEFAULT_CHART_DIRS, DEFAULT_DLC_DIR,
    DEFAULT_ROOT, DEFAULT_SONG_DIR,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub api_url: String,
    #[serde(default)]
    pub token: String,

    #[serde(default = "default_root_prefix")]
    pub root_prefix: String,
    #[serde(default = "default_dlc_dir")]
    pub dlc_dir: String,
    #[serde(default = "default_song_dir")]
    pub song_dir: String,
    #[serde(default = "default_chart_dirs")]
    pub chart_dirs: Vec<String>,

    #[serde(default)]
    pub output_dir: String,
    #[serde(default = "default_workers")]
    pub workers: usize,
    #[serde(default = "default_timeout")]
    pub timeout: f64,
    #[serde(default = "default_retries")]
    pub retries: usize,
    #[serde(default = "default_true")]
    pub verify_md5: bool,
    #[serde(default = "default_true")]
    pub resume: bool,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub make_zip: bool,
    #[serde(default)]
    pub open_after: bool,
    #[serde(default)]
    pub missing_only: bool,
    #[serde(default = "default_file_filter")]
    pub file_filter: String,
    #[serde(default)]
    pub exclude_extensions: Vec<String>,
    #[serde(default)]
    pub include_extensions: Vec<String>,
    #[serde(default)]
    pub bandwidth_limit_kbps: u64,
    #[serde(default = "default_path_mode")]
    pub path_mode: String,
    #[serde(default = "default_ui_density")]
    pub ui_density: String,
    #[serde(default = "default_sort_mode")]
    pub default_sort: String,
    #[serde(default = "default_true")]
    pub asset_cache_enabled: bool,
    #[serde(default = "default_asset_cache_limit_mb")]
    pub asset_cache_limit_mb: u64,

    #[serde(skip)]
    pub source_path: String,
    #[serde(skip)]
    pub save_path: String,
}

fn default_file_filter() -> String {
    "all".to_string()
}
fn default_path_mode() -> String {
    "preserve".to_string()
}
fn default_ui_density() -> String {
    "compact".to_string()
}
fn default_sort_mode() -> String {
    "name_asc".to_string()
}

fn default_root_prefix() -> String {
    DEFAULT_ROOT.to_string()
}
fn default_dlc_dir() -> String {
    DEFAULT_DLC_DIR.to_string()
}
fn default_song_dir() -> String {
    DEFAULT_SONG_DIR.to_string()
}
fn default_chart_dirs() -> Vec<String> {
    DEFAULT_CHART_DIRS.iter().map(|s| (*s).to_string()).collect()
}
fn default_workers() -> usize {
    16
}
fn default_timeout() -> f64 {
    45.0
}
fn default_retries() -> usize {
    3
}
fn default_true() -> bool {
    true
}
fn default_asset_cache_limit_mb() -> u64 {
    512
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_url: String::new(),
            token: String::new(),
            root_prefix: default_root_prefix(),
            dlc_dir: default_dlc_dir(),
            song_dir: default_song_dir(),
            chart_dirs: default_chart_dirs(),
            output_dir: default_output_dir_string(),
            workers: default_workers(),
            timeout: default_timeout(),
            retries: default_retries(),
            verify_md5: true,
            resume: true,
            overwrite: false,
            make_zip: false,
            open_after: false,
            missing_only: false,
            file_filter: default_file_filter(),
            exclude_extensions: Vec::new(),
            include_extensions: Vec::new(),
            bandwidth_limit_kbps: 0,
            path_mode: default_path_mode(),
            ui_density: default_ui_density(),
            default_sort: default_sort_mode(),
            asset_cache_enabled: true,
            asset_cache_limit_mb: default_asset_cache_limit_mb(),
            source_path: String::new(),
            save_path: user_config_path().to_string_lossy().into_owned(),
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct ConfigOverrides {
    pub api_url: Option<String>,
    pub token: Option<String>,
    pub root_prefix: Option<String>,
    pub dlc_dir: Option<String>,
    pub song_dir: Option<String>,
    pub output_dir: Option<String>,
    pub workers: Option<usize>,
    pub verify_md5: Option<bool>,
    pub overwrite: Option<bool>,
    pub missing_only: Option<bool>,
    pub file_filter: Option<String>,
    pub exclude_extensions: Option<Vec<String>>,
    pub include_extensions: Option<Vec<String>>,
    pub bandwidth_limit_kbps: Option<u64>,
    pub path_mode: Option<String>,
    pub make_zip: Option<bool>,
}

pub fn normalise_ext_list(list: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for item in list {
        for part in item.split([',', ';', ' ']) {
            let cleaned = part.trim().trim_start_matches('.').to_ascii_lowercase();
            if !cleaned.is_empty() && !out.contains(&cleaned) {
                out.push(cleaned);
            }
        }
    }
    out
}

impl Config {
    pub fn normalised(mut self) -> Self {
        self.api_url = self.api_url.trim().trim_end_matches('/').to_string();
        self.root_prefix = normalise_prefix(&self.root_prefix);
        self.dlc_dir = self.dlc_dir.trim().trim_matches('/').to_string();
        let sd = self.song_dir.trim().trim_matches('/').to_string();
        self.song_dir = if sd.is_empty() {
            DEFAULT_SONG_DIR.to_string()
        } else {
            sd
        };
        self.chart_dirs = self
            .chart_dirs
            .into_iter()
            .map(|c| c.trim().trim_matches('/').to_string())
            .filter(|c| !c.is_empty())
            .collect();
        if self.chart_dirs.is_empty() {
            self.chart_dirs = default_chart_dirs();
        }
        self.workers = self.workers.clamp(1, 32);
        if !self.timeout.is_finite() || self.timeout < 5.0 {
            self.timeout = 45.0;
        }
        self.retries = self.retries.min(10);
        self.token = deobfuscate(&self.token);
        if uses_cloudflare_access(&self.api_url) {
            self.token.clear();
        }
        if self.output_dir.trim().is_empty() {
            self.output_dir = default_output_dir_string();
        }

        let ff = self.file_filter.trim().to_ascii_lowercase();
        self.file_filter = match ff.as_str() {
            "all" | "charts_audio" | "charts_only" | "audio_only" | "videos_only" | "custom" => ff,
            _ => default_file_filter(),
        };
        self.exclude_extensions = normalise_ext_list(self.exclude_extensions);
        self.include_extensions = normalise_ext_list(self.include_extensions);

        let pm = self.path_mode.trim().to_ascii_lowercase();
        self.path_mode = match pm.as_str() {
            "preserve" | "dlc_root" | "flat_songs" | "flat_all_songs" => pm,
            _ => default_path_mode(),
        };

        let ud = self.ui_density.trim().to_ascii_lowercase();
        self.ui_density = match ud.as_str() {
            "compact" | "comfortable" => ud,
            _ => default_ui_density(),
        };

        let ds = self.default_sort.trim().to_ascii_lowercase();
        self.default_sort = match ds.as_str() {
            "name_asc" | "name_desc" | "status" | "size_desc" => ds,
            _ => default_sort_mode(),
        };

        self
    }

    pub fn dlc_root_prefix(&self) -> String {
        if self.dlc_dir.is_empty() {
            self.root_prefix.clone()
        } else {
            format!("{}{}/", self.root_prefix, self.dlc_dir.trim_matches('/'))
        }
    }

    pub fn matches_file_filter(&self, key: &str) -> bool {
        let name = name_from_key(key);
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.trim().to_ascii_lowercase())
            .unwrap_or_default();

        if !ext.is_empty() && self.exclude_extensions.iter().any(|e| e == &ext) {
            return false;
        }

        match self.file_filter.as_str() {
            "all" => true,
            "charts_audio" => matches!(
                ext.as_str(),
                "ogg" | "wav" | "mp3" | "flac" | "pt" | "json" | "ini" | "txt"
            ),
            "charts_only" => ext == "pt",
            "audio_only" => matches!(ext.as_str(), "ogg" | "wav" | "mp3" | "flac"),
            "videos_only" => matches!(
                ext.as_str(),
                "mp4" | "webm" | "avi" | "bik" | "mov" | "mkv"
            ),
            "custom" => {
                self.include_extensions.is_empty()
                    || (!ext.is_empty() && self.include_extensions.iter().any(|e| e == &ext))
            }
            _ => true,
        }
    }
}

pub fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn user_config_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".djmax_stash")
        .join("config.json")
}

pub fn default_output_dir_string() -> String {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("DJMAX Stash")
        .to_string_lossy()
        .into_owned()
}

pub fn config_paths() -> Vec<PathBuf> {
    let here = app_dir();
    let mut paths = vec![
        here.join("config.json"),
        here.join("stash_config.json"),
    ];
    if let Ok(cwd) = std::env::current_dir() {
        let cwd_cfg = cwd.join("config.json");
        if !paths.contains(&cwd_cfg) {
            paths.push(cwd_cfg);
        }
        let cwd_stash = cwd.join("stash_config.json");
        if !paths.contains(&cwd_stash) {
            paths.push(cwd_stash);
        }
    }
    paths.push(user_config_path());
    paths
}

fn apply_json_layer(target: &mut serde_json::Map<String, serde_json::Value>, path: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return false;
    };
    for (k, v) in map {
        if !v.is_null() {
            target.insert(k, v);
        }
    }
    true
}

pub fn load_config(
    explicit_path: Option<&Path>,
    overrides: Option<&ConfigOverrides>,
    include_user: bool,
) -> Config {
    let mut merged = serde_json::Map::new();
    let mut sources: Vec<String> = Vec::new();

    if let Some(exp) = explicit_path {
        if exp.exists() && apply_json_layer(&mut merged, exp) {
            sources.push(exp.to_string_lossy().into_owned());
        }
    } else {
        let user_cfg = user_config_path();
        for candidate in config_paths() {
            if !include_user && candidate == user_cfg {
                continue;
            }
            if candidate.exists() && apply_json_layer(&mut merged, &candidate) {
                sources.push(candidate.to_string_lossy().into_owned());
            }
        }
    }

    // Environment overrides
    let env_map = [
        ("api_url", "DJMAX_STASH_API_URL"),
        ("token", "DJMAX_STASH_TOKEN"),
        ("root_prefix", "DJMAX_STASH_ROOT_PREFIX"),
        ("dlc_dir", "DJMAX_STASH_DLC_DIR"),
        ("song_dir", "DJMAX_STASH_SONG_DIR"),
        ("output_dir", "DJMAX_STASH_OUTPUT_DIR"),
    ];
    for (key, var) in env_map {
        if let Ok(val) = std::env::var(var) {
            if !val.is_empty() {
                merged.insert(key.to_string(), serde_json::Value::String(val));
                sources.push(format!("env:{var}"));
            }
        }
    }
    if let Ok(val) = std::env::var("DJMAX_STASH_WORKERS") {
        if let Ok(n) = val.parse::<usize>() {
            merged.insert("workers".to_string(), serde_json::Value::from(n));
            sources.push("env:DJMAX_STASH_WORKERS".to_string());
        }
    }

    let mut cfg: Config = serde_json::from_value(serde_json::Value::Object(merged))
        .unwrap_or_default();

    if let Some(ov) = overrides {
        if let Some(v) = &ov.api_url {
            cfg.api_url = v.clone();
        }
        if let Some(v) = &ov.token {
            cfg.token = v.clone();
        }
        if let Some(v) = &ov.root_prefix {
            cfg.root_prefix = v.clone();
        }
        if let Some(v) = &ov.dlc_dir {
            cfg.dlc_dir = v.clone();
        }
        if let Some(v) = &ov.song_dir {
            cfg.song_dir = v.clone();
        }
        if let Some(v) = &ov.output_dir {
            cfg.output_dir = v.clone();
        }
        if let Some(v) = ov.workers {
            cfg.workers = v;
        }
        if let Some(v) = ov.verify_md5 {
            cfg.verify_md5 = v;
        }
        if let Some(v) = ov.overwrite {
            cfg.overwrite = v;
        }
        if let Some(v) = ov.missing_only {
            cfg.missing_only = v;
        }
        if let Some(v) = &ov.file_filter {
            cfg.file_filter = v.clone();
        }
        if let Some(v) = &ov.exclude_extensions {
            cfg.exclude_extensions = v.clone();
        }
        if let Some(v) = &ov.include_extensions {
            cfg.include_extensions = v.clone();
        }
        if let Some(v) = ov.bandwidth_limit_kbps {
            cfg.bandwidth_limit_kbps = v;
        }
        if let Some(v) = &ov.path_mode {
            cfg.path_mode = v.clone();
        }
        if let Some(v) = ov.make_zip {
            cfg.make_zip = v;
        }
    }

    cfg = cfg.normalised();
    cfg.source_path = sources.last().cloned().unwrap_or_default();
    cfg.save_path = explicit_path
        .map(|p| p.to_path_buf())
        .unwrap_or_else(user_config_path)
        .to_string_lossy()
        .into_owned();
    cfg
}

pub fn save_config(
    cfg: &mut Config,
    explicit_path: Option<&Path>,
    obfuscate_token: bool,
) -> StashResult<PathBuf> {
    let target = explicit_path
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| {
            if cfg.save_path.is_empty() {
                user_config_path()
            } else {
                PathBuf::from(&cfg.save_path)
            }
        });

    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }

    if uses_cloudflare_access(&cfg.api_url) {
        cfg.token.clear();
    }

    let token_out = if obfuscate_token {
        obfuscate(&cfg.token)
    } else {
        cfg.token.clone()
    };

    let payload = serde_json::json!({
        "api_url": cfg.api_url,
        "bandwidth_limit_kbps": cfg.bandwidth_limit_kbps,
        "chart_dirs": cfg.chart_dirs,
        "default_sort": cfg.default_sort,
        "dlc_dir": cfg.dlc_dir,
        "exclude_extensions": cfg.exclude_extensions,
        "file_filter": cfg.file_filter,
        "include_extensions": cfg.include_extensions,
        "make_zip": cfg.make_zip,
        "missing_only": cfg.missing_only,
        "open_after": cfg.open_after,
        "output_dir": cfg.output_dir,
        "overwrite": cfg.overwrite,
        "path_mode": cfg.path_mode,
        "resume": cfg.resume,
        "retries": cfg.retries,
        "root_prefix": cfg.root_prefix,
        "song_dir": cfg.song_dir,
        "timeout": cfg.timeout,
        "token": token_out,
        "ui_density": cfg.ui_density,
        "verify_md5": cfg.verify_md5,
        "workers": cfg.workers,
    });

    let tmp = target.with_extension("json.tmp");
    let serialized = format!("{}\n", serde_json::to_string_pretty(&payload).map_err(|e| StashError::Config(e.to_string()))?);
    std::fs::write(&tmp, serialized)?;
    std::fs::rename(&tmp, &target)?;

    cfg.save_path = target.to_string_lossy().into_owned();
    Ok(target)
}
