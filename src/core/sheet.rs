use crate::core::api::StashApi;
use crate::core::browser::Song;
use crate::core::config::Config;
use crate::core::error::{StashError, StashResult};
use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
use md5::{Digest, Md5};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetWorkbook {
    pub sheets: Vec<SheetTab>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetTab {
    pub name: String,
    pub headers: Vec<String>,
    pub rows: Vec<SheetRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetRow {
    pub row_index: usize,
    pub song_id: Option<u32>,
    pub song_code: String,
    pub title_kr: String,
    pub title_en: String,
    pub dlc: String,
    pub artist: String,
    pub cells: Vec<String>,
    pub matched_song_id: Option<String>,
    pub matched_dlc: Option<String>,
    pub matched_prefix: Option<String>,
}

/// Strip outer CSV wrapping double-quotes (e.g. `"\"PPPP\""` -> `PPPP`) and unescape `""`.
pub fn strip_wrapping_quotes(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    loop {
        let trimmed = s.trim();
        if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
            let inner = &trimmed[1..trimmed.len() - 1];
            s = inner.replace("\"\"", "\"");
        } else {
            return trimmed.to_string();
        }
    }
}

/// Resolve the R2 key for `djmax_songs_with_code.xlsx` via `cfg.dlc_root_prefix()`.
pub fn sheet_r2_key(cfg: &Config) -> String {
    format!("{}djmax_songs_with_code.xlsx", cfg.dlc_root_prefix())
}

pub fn sheet_cache_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".djmax_stash")
        .join("cache")
}

pub fn sheet_cache_path(cfg: &Config) -> PathBuf {
    let key = sheet_r2_key(cfg);
    if cfg.root_prefix.is_empty() && !cfg.api_url.contains("127.0.0.1") {
        sheet_cache_dir().join("djmax_songs_with_code.xlsx")
    } else {
        let mut h = Md5::new();
        h.update(cfg.api_url.as_bytes());
        h.update(b"|");
        h.update(key.as_bytes());
        let hex = format!("{:x}", h.finalize());
        sheet_cache_dir().join(format!("djmax_songs_with_code_{}.xlsx", &hex[..12]))
    }
}

fn cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => strip_wrapping_quotes(s),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.is_finite() && (*f - f.round()).abs() < 1e-9 && f.abs() < 1e15 {
                (*f as i64).to_string()
            } else {
                f.to_string()
            }
        }
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => dt.to_string(),
        Data::DateTimeIso(s) | Data::DurationIso(s) => strip_wrapping_quotes(s),
        Data::Error(e) => format!("{e:?}"),
    }
}

fn parse_u32_cell(s: &str) -> Option<u32> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<u32>().ok().or_else(|| {
        t.parse::<f64>()
            .ok()
            .filter(|f| f.is_finite() && *f >= 0.0 && (*f - f.round()).abs() < 1e-9)
            .map(|f| f.round() as u32)
    })
}

/// Parse an `.xlsx` byte buffer read-only into a `SheetWorkbook`.
pub fn parse_xlsx_bytes(bytes: &[u8], source: &str) -> StashResult<SheetWorkbook> {
    let cursor = Cursor::new(bytes);
    let mut wb: Xlsx<_> = open_workbook_from_rs(cursor)
        .map_err(|e| StashError::Other(format!("Failed to parse xlsx workbook: {e}")))?;

    let sheet_names = wb.sheet_names().to_vec();
    let mut sheets = Vec::with_capacity(sheet_names.len());

    for name in sheet_names {
        let Ok(range) = wb.worksheet_range(&name) else {
            continue;
        };

        let mut rows_iter = range.rows();
        let Some(header_row) = rows_iter.next() else {
            sheets.push(SheetTab {
                name,
                headers: Vec::new(),
                rows: Vec::new(),
            });
            continue;
        };

        let headers: Vec<String> = header_row.iter().map(cell_to_string).collect();
        let norm_headers: Vec<String> = headers
            .iter()
            .map(|h| h.trim().to_ascii_lowercase())
            .collect();

        let idx_id = norm_headers
            .iter()
            .position(|h| h == "song id" || h == "id");
        let idx_code = norm_headers
            .iter()
            .position(|h| h == "song code" || h == "code");
        let idx_kr = norm_headers
            .iter()
            .position(|h| h == "song name (korean)" || h == "korean");
        let idx_en = norm_headers
            .iter()
            .position(|h| h == "song name (english)" || h == "english");
        let idx_dlc = norm_headers.iter().position(|h| h == "dlc");
        let idx_artist = norm_headers.iter().position(|h| h == "artist");

        let mut parsed_rows = Vec::new();
        for (i, row) in rows_iter.enumerate() {
            let mut cells: Vec<String> = row.iter().map(cell_to_string).collect();
            while cells.len() < headers.len() {
                cells.push(String::new());
            }
            if cells.iter().all(|c| c.is_empty()) {
                continue;
            }

            let get_col = |idx: Option<usize>| -> String {
                idx.and_then(|k| cells.get(k))
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default()
            };

            let song_id = idx_id
                .and_then(|k| cells.get(k))
                .and_then(|s| parse_u32_cell(s));
            let song_code = get_col(idx_code);
            let title_kr = strip_wrapping_quotes(&get_col(idx_kr));
            let title_en = strip_wrapping_quotes(&get_col(idx_en));
            let dlc = get_col(idx_dlc);
            let artist = get_col(idx_artist);

            parsed_rows.push(SheetRow {
                row_index: i + 2, // 1-based Excel row number (header is row 1)
                song_id,
                song_code,
                title_kr,
                title_en,
                dlc,
                artist,
                cells,
                matched_song_id: None,
                matched_dlc: None,
                matched_prefix: None,
            });
        }

        sheets.push(SheetTab {
            name,
            headers,
            rows: parsed_rows,
        });
    }

    Ok(SheetWorkbook {
        sheets,
        source: source.to_string(),
    })
}

/// Load `djmax_songs_with_code.xlsx` from R2 (with `~/.djmax_stash/cache/` caching and offline fallback).
pub async fn load_sheet_workbook(api: &StashApi, use_cache: bool) -> StashResult<SheetWorkbook> {
    load_sheet_workbook_with_cache_dir(api, use_cache, &sheet_cache_path(&api.config)).await
}

pub async fn load_sheet_workbook_with_cache_dir(
    api: &StashApi,
    use_cache: bool,
    cache_path: &Path,
) -> StashResult<SheetWorkbook> {
    let r2_key = sheet_r2_key(&api.config);

    if use_cache && cache_path.is_file() {
        if let Ok(bytes) = std::fs::read(cache_path) {
            if let Ok(wb) = parse_xlsx_bytes(&bytes, &format!("cache:{r2_key}")) {
                return Ok(wb);
            }
        }
    }

    match api.open_object(&r2_key, 0).await {
        Ok(resp) if resp.status() == StatusCode::OK || resp.status() == StatusCode::PARTIAL_CONTENT => {
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| StashError::Network(format!("Error reading {r2_key}: {e}")))?;
            let wb = parse_xlsx_bytes(&bytes, &r2_key)?;
            if let Some(parent) = cache_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(cache_path, &bytes);
            Ok(wb)
        }
        Ok(resp) => {
            let status = resp.status();
            if cache_path.is_file() {
                if let Ok(bytes) = std::fs::read(cache_path) {
                    if let Ok(wb) = parse_xlsx_bytes(&bytes, &format!("cache:{r2_key}")) {
                        return Ok(wb);
                    }
                }
            }
            if status == StatusCode::NOT_FOUND {
                Err(StashError::NotFound(format!("Sheet not found: {r2_key}")))
            } else {
                Err(StashError::Other(format!(
                    "HTTP {} fetching {r2_key}",
                    status.as_u16()
                )))
            }
        }
        Err(err) => {
            if cache_path.is_file() {
                if let Ok(bytes) = std::fs::read(cache_path) {
                    if let Ok(wb) = parse_xlsx_bytes(&bytes, &format!("cache:{r2_key}")) {
                        return Ok(wb);
                    }
                }
            }
            Err(err)
        }
    }
}

/// Join `SheetRow`s against indexed `Song`s by numeric `[Song ID]` suffix (`Song::song_id_num()`).
/// Rows absent from R2 cleanly keep `matched_* = None`.
pub fn match_sheet_to_songs(workbook: &mut SheetWorkbook, songs: &[Song]) {
    let mut by_id: HashMap<u32, &Song> = HashMap::with_capacity(songs.len());
    for song in songs {
        if let Some(id) = song.song_id_num() {
            by_id.entry(id).or_insert(song);
        }
    }

    for tab in &mut workbook.sheets {
        for row in &mut tab.rows {
            row.matched_song_id = None;
            row.matched_dlc = None;
            row.matched_prefix = None;

            if let Some(id) = row.song_id {
                if let Some(song) = by_id.get(&id) {
                    row.matched_song_id = Some(song.id());
                    row.matched_dlc = Some(song.dlc.clone());
                    row.matched_prefix = Some(song.prefix.clone());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::demo::build_demo_xlsx_bytes;

    #[test]
    fn test_strip_wrapping_quotes() {
        assert_eq!(
            strip_wrapping_quotes(r#""PPPP (feat. Hatsune Miku, Kasane Teto)""#),
            "PPPP (feat. Hatsune Miku, Kasane Teto)"
        );
        assert_eq!(
            strip_wrapping_quotes(r#"""NB RANGER : Eternal Promise (feat. A.MON, JUNGMATO)"""#),
            "NB RANGER : Eternal Promise (feat. A.MON, JUNGMATO)"
        );
        assert_eq!(strip_wrapping_quotes("  BlythE  "), "BlythE");
    }

    #[test]
    fn test_sheet_r2_key_respects_root_prefix() {
        let demo_cfg = Config {
            root_prefix: "djmax/".to_string(),
            dlc_dir: "By_DLC".to_string(),
            ..Config::default()
        }
        .normalised();
        assert_eq!(
            sheet_r2_key(&demo_cfg),
            "djmax/By_DLC/djmax_songs_with_code.xlsx"
        );

        let prod_cfg = Config {
            root_prefix: "".to_string(),
            dlc_dir: "By_DLC".to_string(),
            ..Config::default()
        }
        .normalised();
        assert_eq!(sheet_r2_key(&prod_cfg), "By_DLC/djmax_songs_with_code.xlsx");
    }

    #[test]
    fn test_parse_and_match_demo_xlsx() {
        let bytes = build_demo_xlsx_bytes();
        let mut wb = parse_xlsx_bytes(&bytes, "demo").expect("parse demo xlsx");
        assert!(wb.sheets.iter().any(|s| s.name == "Songs"));
        let songs_tab = wb.sheets.iter().find(|s| s.name == "Songs").unwrap();
        assert!(songs_tab.rows.iter().any(|r| r.song_id == Some(850)));
        assert!(songs_tab.rows.iter().any(|r| r.song_id == Some(218)));
        // Verify wrapping CSV quotes are stripped
        let ranger = songs_tab.rows.iter().find(|r| r.song_id == Some(857)).unwrap();
        assert!(!ranger.title_en.starts_with('"'));
        assert!(!ranger.title_en.ends_with('"'));

        let indexed = vec![Song {
            dlc: "V Stage".to_string(),
            title: "atashidesu (feat. Hatsune Miku) - Sobrem [850]".to_string(),
            prefix: "djmax/By_DLC/V Stage/Songs/atashidesu (feat. Hatsune Miku) - Sobrem [850]/"
                .to_string(),
            chart_prefix: None,
            chart_dir: None,
            subfolders: vec![],
            song_id_num: Some(850),
            preview_prefix: None,
            has_preview: false,
        }];
        match_sheet_to_songs(&mut wb, &indexed);

        let songs_tab = wb.sheets.iter().find(|s| s.name == "Songs").unwrap();
        let row_850 = songs_tab.rows.iter().find(|r| r.song_id == Some(850)).unwrap();
        assert_eq!(
            row_850.matched_song_id.as_deref(),
            Some("V Stage/atashidesu (feat. Hatsune Miku) - Sobrem [850]")
        );
        assert_eq!(row_850.matched_dlc.as_deref(), Some("V Stage"));

        let row_218 = songs_tab.rows.iter().find(|r| r.song_id == Some(218)).unwrap();
        assert!(row_218.matched_song_id.is_none());
        assert!(row_218.matched_prefix.is_none());
    }
}
