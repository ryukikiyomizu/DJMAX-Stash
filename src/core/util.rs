use base64::engine::general_purpose::URL_SAFE;
use base64::Engine;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "DJMAX Stash";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const USER_AGENT: &str = concat!(
    "DJMAX-Stash/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/ryukikiyomizu/DJMAX-Stash)"
);

pub const DEFAULT_CHART_DIRS: &[&str] = &[
    "Chart and OGG",
    "Chart & OGG",
    "Chart+OGG",
    "Chart_OGG",
];
pub const DEFAULT_SONG_DIR: &str = "Songs";
pub const DEFAULT_DLC_DIR: &str = "By_DLC";
pub const DEFAULT_ROOT: &str = "djmax/";

const OBF_SALT: &[u8] = b"DJMAX-Stash/v1";
const ILLEGAL_PATH_CHARS: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Normalise a folder name for fuzzy comparison.
/// "Chart and OGG", "Chart & OGG", "Chart+OGG", "Chart_OGG" -> "chartogg".
/// Keeps titles like "Candy" -> "candy".
pub fn norm_key(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if !token.is_empty() && token != "and" {
            out.push_str(token);
        }
    }
    out
}

/// Natural sort comparison ("Song 2" < "Song 10", case-insensitive).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();

    while let (Some(&ca), Some(&cb)) = (ia.peek(), ib.peek()) {
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let mut na = String::new();
            let mut nb = String::new();
            while let Some(&c) = ia.peek() {
                if c.is_ascii_digit() {
                    na.push(c);
                    ia.next();
                } else {
                    break;
                }
            }
            while let Some(&c) = ib.peek() {
                if c.is_ascii_digit() {
                    nb.push(c);
                    ib.next();
                } else {
                    break;
                }
            }
            let ta = na.trim_start_matches('0');
            let tb = nb.trim_start_matches('0');
            match ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)) {
                Ordering::Equal => {
                    // Fewer leading zeros or identical digits: continue
                    match na.len().cmp(&nb.len()) {
                        Ordering::Equal => continue,
                        non_eq => return non_eq,
                    }
                }
                non_eq => return non_eq,
            }
        } else {
            let la = ca.to_lowercase().to_string();
            let lb = cb.to_lowercase().to_string();
            match la.cmp(&lb) {
                Ordering::Equal => {
                    ia.next();
                    ib.next();
                }
                non_eq => return non_eq,
            }
        }
    }
    ia.count().cmp(&ib.count())
}

pub fn human_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit_idx = 0;
    while value >= 1024.0 && unit_idx < UNITS.len() - 1 {
        value /= 1024.0;
        unit_idx += 1;
    }
    format!("{value:.1} {}", UNITS[unit_idx])
}

pub fn human_duration(seconds: Option<f64>) -> String {
    let Some(secs) = seconds else {
        return "--:--".to_string();
    };
    if !secs.is_finite() || secs < 0.0 {
        return "--:--".to_string();
    }
    let total = secs as u64;
    if total >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        )
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

fn is_reserved_windows_stem(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Make a single path segment safe across Windows, macOS, and Linux.
pub fn safe_name(name: &str, fallback: &str) -> String {
    let trimmed = name.trim();
    let mut cleaned: String = trimmed
        .chars()
        .map(|ch| {
            if ILLEGAL_PATH_CHARS.contains(&ch) || (ch as u32) < 32 {
                '_'
            } else {
                ch
            }
        })
        .collect();
    cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    if cleaned.is_empty() {
        cleaned = fallback.to_string();
    }
    let stem = cleaned.split('.').next().unwrap_or("");
    if is_reserved_windows_stem(stem) {
        cleaned = format!("_{cleaned}");
    }
    if cleaned.chars().count() > 120 {
        if let Some((s, ext)) = cleaned.rsplit_once('.') {
            let ext_len = ext.chars().count();
            if ext_len <= 8 {
                let keep = 120usize.saturating_sub(ext_len + 1);
                let truncated: String = s.chars().take(keep).collect();
                return format!("{truncated}.{ext}");
            }
        }
        cleaned = cleaned.chars().take(120).collect();
    }
    cleaned
}

/// Convert a bucket key into a sanitised relative local PathBuf.
pub fn safe_rel_path(key: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in key.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            continue;
        }
        out.push(safe_name(part, "_"));
    }
    out
}

///Convert a relative Path to forward-slash display string.
pub fn rel_to_slash(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Prefix long Windows paths with `\\?\` when > 240 chars so >260-char song paths succeed.
pub fn long_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    #[cfg(windows)]
    {
        let s = abs.to_string_lossy();
        if s.len() > 240 && !s.starts_with(r"\\?\") {
            if let Some(rest) = s.strip_prefix(r"\\") {
                return PathBuf::from(format!(r"\\?\UNC\{rest}"));
            }
            return PathBuf::from(format!(r"\\?\{s}"));
        }
    }
    abs
}

pub fn normalise_prefix(prefix: &str) -> String {
    let trimmed = prefix.trim().trim_start_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else if trimmed.ends_with('/') {
        trimmed.to_string()
    } else {
        format!("{trimmed}/")
    }
}

pub fn name_from_key(key: &str) -> &str {
    let trimmed = key.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

fn xor_bytes(data: &[u8], key: &[u8]) -> Vec<u8> {
    data.iter()
        .enumerate()
        .map(|(i, b)| b ^ key[i % key.len()])
        .collect()
}

/// Backward-compatible light token obfuscation (`obf:...`).
pub fn obfuscate(secret: &str) -> String {
    if secret.is_empty() {
        return String::new();
    }
    let raw = xor_bytes(secret.as_bytes(), OBF_SALT);
    format!("obf:{}", URL_SAFE.encode(raw))
}

pub fn deobfuscate(secret: &str) -> String {
    if secret.is_empty() {
        return String::new();
    }
    let Some(encoded) = secret.strip_prefix("obf:") else {
        return secret.to_string();
    };
    match URL_SAFE.decode(encoded.as_bytes()) {
        Ok(raw) => String::from_utf8(xor_bytes(&raw, OBF_SALT))
            .unwrap_or_else(|_| secret.to_string()),
        Err(_) => secret.to_string(),
    }
}

pub fn is_obfuscated(secret: &str) -> bool {
    secret.starts_with("obf:")
}
