use crate::core::api::RemoteObject;
use crate::core::browser::{Dlc, FolderInfo, Song, StashBrowser};
use crate::core::error::{StashError, StashResult};
use crate::core::util::{long_path, norm_key, rel_to_slash};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path};

/// Local disk availability state for a DLC, folder, song, or individual file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocalStatus {
    Downloaded,
    Partial,
    Missing,
}

impl LocalStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            LocalStatus::Downloaded => "downloaded",
            LocalStatus::Partial => "partial",
            LocalStatus::Missing => "missing",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalSummary {
    pub status: LocalStatus,
    pub detail: String,
    pub local_files: usize,
    pub local_bytes: u64,
    pub has_part: bool,
}

impl LocalSummary {
    pub fn missing() -> Self {
        Self {
            status: LocalStatus::Missing,
            detail: "Not on disk".to_string(),
            local_files: 0,
            local_bytes: 0,
            has_part: false,
        }
    }
}

/// Inspect a single remote file against `output_dir`.
pub fn inspect_remote_file(browser: &StashBrowser, output_dir: &Path, obj: &RemoteObject) -> LocalStatus {
    let rel = browser.local_rel_path(&obj.key);
    let dest = long_path(&output_dir.join(&rel));
    let part = dest.with_file_name(format!(
        "{}.part",
        dest.file_name().unwrap_or_default().to_string_lossy()
    ));

    if part.is_file() {
        return LocalStatus::Partial;
    }
    if let Ok(meta) = std::fs::metadata(&dest) {
        if meta.is_file() {
            if obj.size == 0 || meta.len() == obj.size {
                return LocalStatus::Downloaded;
            }
            return LocalStatus::Partial;
        }
    }
    LocalStatus::Missing
}

struct DirWalkStats {
    exists: bool,
    files: usize,
    part_files: usize,
    bytes: u64,
    has_audio: bool,
    has_chart: bool,
    immediate_subdirs: Vec<String>,
}

fn walk_local_dir(dir: &Path, max_files: usize) -> DirWalkStats {
    let lp = long_path(dir);
    if !lp.is_dir() {
        return DirWalkStats {
            exists: false,
            files: 0,
            part_files: 0,
            bytes: 0,
            has_audio: false,
            has_chart: false,
            immediate_subdirs: Vec::new(),
        };
    }

    let mut stats = DirWalkStats {
        exists: true,
        files: 0,
        part_files: 0,
        bytes: 0,
        has_audio: false,
        has_chart: false,
        immediate_subdirs: Vec::new(),
    };

    if let Ok(entries) = std::fs::read_dir(&lp) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if let Some(name) = p.file_name().map(|s| s.to_string_lossy().into_owned()) {
                    stats.immediate_subdirs.push(name);
                }
            }
        }
    }

    let mut stack = vec![lp];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.is_file() {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if name.ends_with(".part") {
                    stats.part_files += 1;
                } else {
                    stats.files += 1;
                    if let Ok(m) = entry.metadata() {
                        stats.bytes += m.len();
                    }
                    if name.ends_with(".ogg") || name.ends_with(".mp3") || name.ends_with(".wav") {
                        stats.has_audio = true;
                    }
                    if name.ends_with(".pt") {
                        stats.has_chart = true;
                    }
                }
                if stats.files + stats.part_files >= max_files {
                    return stats;
                }
            }
        }
    }
    stats
}

/// Evaluate local disk status for a Song.
pub fn inspect_song(browser: &StashBrowser, output_dir: &Path, song: &Song) -> LocalSummary {
    let song_dir = output_dir.join(browser.local_rel_path(&song.prefix));
    let song_walk = walk_local_dir(&song_dir, 500);
    if !song_walk.exists || (song_walk.files == 0 && song_walk.part_files == 0) {
        return LocalSummary::missing();
    }
    if song_walk.part_files > 0 {
        return LocalSummary {
            status: LocalStatus::Partial,
            detail: format!("{} partial (.part) on disk", song_walk.part_files),
            local_files: song_walk.files,
            local_bytes: song_walk.bytes,
            has_part: true,
        };
    }

    if let Some(ref chart_prefix) = song.chart_prefix {
        let chart_dir = output_dir.join(browser.local_rel_path(chart_prefix));
        let chart_walk = walk_local_dir(&chart_dir, 500);
        if !chart_walk.exists || chart_walk.files == 0 {
            return LocalSummary {
                status: LocalStatus::Partial,
                detail: "Chart folder missing locally".to_string(),
                local_files: song_walk.files,
                local_bytes: song_walk.bytes,
                has_part: false,
            };
        }
        // Complete chart download has both audio and .pt chart(s) (or at least non-empty if chartless)
        if chart_walk.has_audio && chart_walk.has_chart {
            return LocalSummary {
                status: LocalStatus::Downloaded,
                detail: format!("{} files on disk", song_walk.files),
                local_files: song_walk.files,
                local_bytes: song_walk.bytes,
                has_part: false,
            };
        }
        return LocalSummary {
            status: LocalStatus::Partial,
            detail: if !chart_walk.has_audio {
                "Missing keysound (.ogg)".to_string()
            } else {
                "Missing chart (.pt)".to_string()
            },
            local_files: song_walk.files,
            local_bytes: song_walk.bytes,
            has_part: false,
        };
    }

    // Song without a chart folder: any complete files inside count as downloaded
    LocalSummary {
        status: LocalStatus::Downloaded,
        detail: format!("{} files on disk", song_walk.files),
        local_files: song_walk.files,
        local_bytes: song_walk.bytes,
        has_part: false,
    }
}

/// Evaluate local disk status for an asset folder (e.g. `Gears/`, `Other Assets/`).
pub fn inspect_folder(
    browser: &StashBrowser,
    output_dir: &Path,
    prefix: &str,
    known_remote_bytes: Option<u64>,
) -> LocalSummary {
    let dir = output_dir.join(browser.local_rel_path(prefix));
    let walk = walk_local_dir(&dir, 4000);
    if !walk.exists || (walk.files == 0 && walk.part_files == 0) {
        return LocalSummary::missing();
    }
    if walk.part_files > 0 {
        return LocalSummary {
            status: LocalStatus::Partial,
            detail: format!("{} partial (.part) on disk", walk.part_files),
            local_files: walk.files,
            local_bytes: walk.bytes,
            has_part: true,
        };
    }
    if let Some(remote_bytes) = known_remote_bytes {
        if remote_bytes > 0 && walk.bytes < remote_bytes {
            return LocalSummary {
                status: LocalStatus::Partial,
                detail: format!("{} files on disk (incomplete)", walk.files),
                local_files: walk.files,
                local_bytes: walk.bytes,
                has_part: false,
            };
        }
    }
    LocalSummary {
        status: LocalStatus::Downloaded,
        detail: format!("{} files on disk", walk.files),
        local_files: walk.files,
        local_bytes: walk.bytes,
        has_part: false,
    }
}

/// Evaluate local disk status for a whole DLC (combining known folders & songs if loaded).
pub fn inspect_dlc(
    browser: &StashBrowser,
    output_dir: &Path,
    dlc: &Dlc,
    folders: &[FolderInfo],
    songs: Option<&[Song]>,
) -> LocalSummary {
    let path_mode = browser.cfg().path_mode.as_str();
    let dlc_dir = output_dir.join(browser.local_rel_path(&dlc.prefix));
    let walk = walk_local_dir(&dlc_dir, 8000);

    if walk.part_files > 0 {
        return LocalSummary {
            status: LocalStatus::Partial,
            detail: format!("{} files ({} .part)", walk.files, walk.part_files),
            local_files: walk.files,
            local_bytes: walk.bytes,
            has_part: true,
        };
    }

    // Check whether all expected DLC top-level folders exist locally
    let local_sub_norms: HashSet<String> = walk
        .immediate_subdirs
        .iter()
        .map(|s| norm_key(s))
        .collect();

    let mut missing_top_folders = 0usize;
    for f in folders {
        if f.is_song_container && (path_mode == "flat_songs" || path_mode == "flat_all_songs") {
            continue;
        }
        if !local_sub_norms.contains(&norm_key(&f.name)) {
            missing_top_folders += 1;
        }
    }

    if let Some(song_list) = songs {
        if !song_list.is_empty() {
            let mut dl_songs = 0usize;
            let mut partial_songs = 0usize;
            let mut song_files_sum = 0usize;
            let mut song_bytes_sum = 0u64;
            let mut any_part = false;
            for s in song_list {
                let ss = inspect_song(browser, output_dir, s);
                song_files_sum += ss.local_files;
                song_bytes_sum += ss.local_bytes;
                any_part |= ss.has_part;
                match ss.status {
                    LocalStatus::Downloaded => dl_songs += 1,
                    LocalStatus::Partial => partial_songs += 1,
                    LocalStatus::Missing => {}
                }
            }
            let total_files = if path_mode == "flat_all_songs" {
                walk.files + song_files_sum
            } else {
                walk.files
            };
            let total_bytes = if path_mode == "flat_all_songs" {
                walk.bytes + song_bytes_sum
            } else {
                walk.bytes
            };

            if total_files == 0 && !any_part {
                return LocalSummary::missing();
            }
            if dl_songs == song_list.len() && partial_songs == 0 && missing_top_folders == 0 {
                return LocalSummary {
                    status: LocalStatus::Downloaded,
                    detail: format!("{dl_songs}/{} songs on disk", song_list.len()),
                    local_files: total_files,
                    local_bytes: total_bytes,
                    has_part: any_part,
                };
            }
            return LocalSummary {
                status: LocalStatus::Partial,
                detail: format!("{dl_songs}/{} songs on disk", song_list.len()),
                local_files: total_files,
                local_bytes: total_bytes,
                has_part: any_part,
            };
        }
    }

    if !walk.exists || (walk.files == 0 && walk.part_files == 0) {
        return LocalSummary::missing();
    }

    // Songs haven't been expanded yet: compare top-level folders
    if missing_top_folders > 0 {
        return LocalSummary {
            status: LocalStatus::Partial,
            detail: format!("{} files on disk (partial DLC)", walk.files),
            local_files: walk.files,
            local_bytes: walk.bytes,
            has_part: false,
        };
    }

    LocalSummary {
        status: LocalStatus::Downloaded,
        detail: format!("{} files on disk", walk.files),
        local_files: walk.files,
        local_bytes: walk.bytes,
        has_part: false,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartFileEntry {
    pub rel_path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartIssueEntry {
    pub rel_dir: String,
    pub issue: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DlcAuditEntry {
    pub name: String,
    pub prefix: String,
    pub status: LocalStatus,
    pub detail: String,
    pub local_files: usize,
    pub local_bytes: u64,
    pub songs_done: usize,
    pub songs_total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalAuditReport {
    pub output_dir: String,
    pub exists: bool,
    pub total_files: usize,
    pub total_bytes: u64,
    pub dlcs_complete: usize,
    pub dlcs_partial: usize,
    pub dlcs_missing: usize,
    pub part_files: Vec<PartFileEntry>,
    pub chart_issues: Vec<ChartIssueEntry>,
    pub dlcs: Vec<DlcAuditEntry>,
}

pub fn audit_local_library(
    browser: Option<&StashBrowser>,
    output_dir: &Path,
    chart_dirs: &[String],
    dlcs: &[Dlc],
    folders_by_dlc: &HashMap<String, Vec<FolderInfo>>,
    songs_by_dlc: &HashMap<String, Vec<Song>>,
) -> LocalAuditReport {
    let root_lp = long_path(output_dir);
    let exists = root_lp.is_dir();

    let mut total_files = 0usize;
    let mut total_bytes = 0u64;
    let mut part_files = Vec::new();
    let mut chart_issues = Vec::new();

    if exists {
        let chart_norms: HashSet<String> = chart_dirs.iter().map(|c| norm_key(c)).collect();
        let mut stack = vec![root_lp.clone()];
        let mut visited = 0usize;

        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut file_names = Vec::new();
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if !p.is_file() {
                    continue;
                }
                visited += 1;
                if visited > 80_000 {
                    break;
                }
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let lower = name.to_ascii_lowercase();
                if lower.ends_with(".part") {
                    let rel = p
                        .strip_prefix(&root_lp)
                        .unwrap_or(&p);
                    part_files.push(PartFileEntry {
                        rel_path: rel_to_slash(rel),
                        bytes: size,
                    });
                } else {
                    total_files += 1;
                    total_bytes += size;
                    file_names.push(lower);
                }
            }

            if let Some(dir_name) = dir.file_name().and_then(|n| n.to_str()) {
                if chart_norms.contains(&norm_key(dir_name)) && !file_names.is_empty() {
                    let has_audio = file_names
                        .iter()
                        .any(|n| n.ends_with(".ogg") || n.ends_with(".mp3") || n.ends_with(".wav"));
                    let has_chart = file_names.iter().any(|n| n.ends_with(".pt"));
                    if !has_audio || !has_chart {
                        let rel_dir = rel_to_slash(dir.strip_prefix(&root_lp).unwrap_or(&dir));
                        let issue = match (has_audio, has_chart) {
                            (false, false) => "Missing keysound (.ogg) and chart (.pt)".to_string(),
                            (false, true) => "Missing keysound (.ogg)".to_string(),
                            (true, false) => "Missing chart (.pt)".to_string(),
                            _ => unreachable!(),
                        };
                        chart_issues.push(ChartIssueEntry { rel_dir, issue });
                    }
                }
            }

            if visited > 80_000 {
                break;
            }
        }
    }

    part_files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    chart_issues.sort_by(|a, b| a.rel_dir.cmp(&b.rel_dir));

    let mut dlcs_complete = 0usize;
    let mut dlcs_partial = 0usize;
    let mut dlcs_missing = 0usize;
    let mut dlc_entries = Vec::with_capacity(dlcs.len());

    if let Some(b) = browser {
        for dlc in dlcs {
            let folders = folders_by_dlc
                .get(&dlc.name)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            let songs = songs_by_dlc.get(&dlc.name).map(|v| v.as_slice());
            let summary = inspect_dlc(b, output_dir, dlc, folders, songs);
            match summary.status {
                LocalStatus::Downloaded => dlcs_complete += 1,
                LocalStatus::Partial => dlcs_partial += 1,
                LocalStatus::Missing => dlcs_missing += 1,
            }
            let (songs_done, songs_total) = if let Some(list) = songs {
                let done = list
                    .iter()
                    .filter(|s| inspect_song(b, output_dir, s).status == LocalStatus::Downloaded)
                    .count();
                (done, list.len())
            } else {
                (0, 0)
            };

            dlc_entries.push(DlcAuditEntry {
                name: dlc.name.clone(),
                prefix: dlc.prefix.clone(),
                status: summary.status,
                detail: summary.detail,
                local_files: summary.local_files,
                local_bytes: summary.local_bytes,
                songs_done,
                songs_total,
            });
        }
    }

    LocalAuditReport {
        output_dir: output_dir.to_string_lossy().into_owned(),
        exists,
        total_files,
        total_bytes,
        dlcs_complete,
        dlcs_partial,
        dlcs_missing,
        part_files,
        chart_issues,
        dlcs: dlc_entries,
    }
}

pub fn delete_part_files(output_dir: &Path, target_rel: Option<&str>) -> StashResult<usize> {
    let root_lp = long_path(output_dir);
    if !root_lp.is_dir() {
        return Ok(0);
    }

    if let Some(rel) = target_rel {
        let rel_path = Path::new(rel);
        for comp in rel_path.components() {
            if matches!(comp, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
                return Err(StashError::Config("Invalid .part file path".to_string()));
            }
        }
        if !rel.to_ascii_lowercase().ends_with(".part") {
            return Err(StashError::Config(
                "Only .part files can be removed from Library Cleanup".to_string(),
            ));
        }
        let target = long_path(&output_dir.join(rel_path));
        if target.is_file() {
            std::fs::remove_file(&target)?;
            return Ok(1);
        }
        return Ok(0);
    }

    let mut removed = 0usize;
    let mut stack = vec![root_lp];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.is_file() {
                let is_part = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase().ends_with(".part"))
                    .unwrap_or(false);
                if is_part && std::fs::remove_file(&p).is_ok() {
                    removed += 1;
                }
            }
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_preview_dir_does_not_trigger_chart_warning() {
        let dir = std::env::temp_dir().join(format!(
            "djmax_stash_lib_test_{}_{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let song_root = dir
            .join("By_DLC")
            .join("V Stage")
            .join("Songs")
            .join("atashidesu [850]");
        let chart_dir = song_root.join("Chart and OGG");
        let preview_dir = song_root.join("Preview");
        std::fs::create_dir_all(&chart_dir).unwrap();
        std::fs::create_dir_all(&preview_dir).unwrap();
        std::fs::write(chart_dir.join("atashidesu.ogg"), b"OggS").unwrap();
        std::fs::write(chart_dir.join("atashidesu_4b_nm.pt"), b"PTFF").unwrap();
        std::fs::write(preview_dir.join("eyecatch.png"), b"PNG").unwrap();
        std::fs::write(preview_dir.join("atashidesu_preview.webm"), b"WEBM").unwrap();

        let chart_dirs = vec!["Chart and OGG".to_string()];
        let report = audit_local_library(
            None,
            &dir,
            &chart_dirs,
            &[],
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(report.exists);
        assert_eq!(report.total_files, 4);
        assert!(report.chart_issues.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
