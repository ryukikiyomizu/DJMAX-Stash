use crate::core::api::StashApi;
use crate::core::config::Config;
use crate::core::util::name_from_key;
use md5::{Digest, Md5};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use url::Url;
use wry::http::{header, Method, Request, Response, StatusCode};

pub const MAX_CACHE_BYTES: u64 = 15 * 1024 * 1024;
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn default_asset_cache_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".djmax_stash")
        .join("cache")
        .join("assets")
}

pub fn asset_cache_stats(cache_dir: &Path) -> (usize, u64) {
    let Ok(rd) = std::fs::read_dir(cache_dir) else {
        return (0, 0);
    };
    let mut files = 0usize;
    let mut bytes = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Ok(meta) = entry.metadata() {
                files += 1;
                bytes += meta.len();
            }
        }
    }
    (files, bytes)
}

pub fn clear_asset_cache(cache_dir: &Path) -> (usize, u64) {
    let Ok(rd) = std::fs::read_dir(cache_dir) else {
        return (0, 0);
    };
    let mut removed = 0usize;
    let mut freed = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_file() {
            let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(&p).is_ok() {
                removed += 1;
                freed += sz;
            }
        }
    }
    (removed, freed)
}

pub fn prune_asset_cache(cache_dir: &Path, limit_bytes: u64) {
    if limit_bytes == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(cache_dir) else {
        return;
    };
    let mut items: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            let len = meta.len();
            let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
            total = total.saturating_add(len);
            items.push((p, len, mtime));
        }
    }
    if total <= limit_bytes {
        return;
    }
    items.sort_by_key(|(_, _, mtime)| *mtime);
    for (p, len, _) in items {
        if total <= limit_bytes {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Validate an R2 key requested via `http://stash.localhost/asset?key=...`.
/// Rejects `..`, `\`, leading `/`, null bytes/control characters, and keys outside allowed prefixes.
pub fn validate_asset_key<'a>(key: &'a str, cfg: Option<&Config>) -> Result<&'a str, &'static str> {
    if key.is_empty() {
        return Err("Missing key parameter");
    }
    if key.starts_with('/') || key.contains('\\') || key.contains("..") {
        return Err("Invalid key path");
    }
    if key.chars().any(|c| (c as u32) < 32) {
        return Err("Invalid control characters in key");
    }
    for seg in key.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err("Invalid key segment");
        }
    }

    let mut allowed = vec![
        "By_DLC/".to_string(),
        "Assets/".to_string(),
        "djmax/By_DLC/".to_string(),
        "djmax/Assets/".to_string(),
    ];
    if let Some(c) = cfg {
        if !c.root_prefix.is_empty() {
            allowed.push(format!("{}Assets/", c.root_prefix));
        }
        let dlc_root = c.dlc_root_prefix();
        if !dlc_root.is_empty() {
            allowed.push(dlc_root);
        }
    }

    if allowed.iter().any(|p| key.starts_with(p.as_str())) {
        Ok(key)
    } else {
        Err("Key is outside allowed prefixes")
    }
}

pub fn infer_mime(key: &str) -> &'static str {
    let ext = name_from_key(key)
        .rsplit_once('.')
        .map(|(_, e)| e.trim().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "webm" => "video/webm",
        "mp4" => "video/mp4",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

pub fn asset_cache_path(cache_dir: &Path, key: &str) -> PathBuf {
    let mut hasher = Md5::new();
    hasher.update(key.as_bytes());
    let hex = format!("{:x}", hasher.finalize());

    let ext = name_from_key(key)
        .rsplit_once('.')
        .map(|(_, e)| e.trim().to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_else(|| "bin".to_string());

    cache_dir.join(format!("{hex}.{ext}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub start: u64,
    pub end_inclusive: Option<u64>,
}

/// Parse an HTTP `Range: bytes=...` header.
pub fn parse_range_header(raw: &str) -> Option<ByteRange> {
    let rest = raw.trim().strip_prefix("bytes=")?;
    let first = rest.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;
    let start_s = start_s.trim();
    let end_s = end_s.trim();
    if start_s.is_empty() {
        return None;
    }
    let start = start_s.parse::<u64>().ok()?;
    let end_inclusive = if end_s.is_empty() {
        None
    } else {
        let end = end_s.parse::<u64>().ok()?;
        if end < start {
            return None;
        }
        Some(end)
    };
    Some(ByteRange {
        start,
        end_inclusive,
    })
}

fn cors_builder(status: StatusCode) -> wry::http::response::Builder {
    Response::builder()
        .status(status)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "Range")
        .header(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            "Content-Range, Content-Length, Accept-Ranges",
        )
        .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
}

fn text_response(status: StatusCode, msg: &str) -> Response<Vec<u8>> {
    cors_builder(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(msg.as_bytes().to_vec())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn extract_key_from_uri(uri_str: &str) -> Option<String> {
    // Handle both `http://stash.localhost/asset?key=...` and `stash://localhost/asset?key=...`
    let parsed = Url::parse(uri_str).ok().or_else(|| {
        let path_part = uri_str.trim_start_matches('/');
        Url::parse(&format!("http://stash.localhost/{path_part}")).ok()
    })?;
    let path = parsed.path().trim_end_matches('/');
    if path != "/asset" && !path.is_empty() {
        return None;
    }
    for (k, v) in parsed.query_pairs() {
        if k == "key" {
            return Some(v.into_owned());
        }
    }
    None
}

fn serve_cached_file(
    path: &Path,
    mime: &'static str,
    range: Option<ByteRange>,
    is_head: bool,
) -> std::io::Result<Response<Vec<u8>>> {
    let mut file = std::fs::File::open(path)?;
    let total = file.metadata()?.len();

    if let Some(r) = range {
        if r.start >= total {
            return Ok(cors_builder(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                .header(header::CONTENT_LENGTH, "0")
                .body(Vec::new())
                .unwrap());
        }
        let end = r.end_inclusive.unwrap_or(total.saturating_sub(1)).min(total - 1);
        let len = end - r.start + 1;
        let body = if is_head {
            Vec::new()
        } else {
            file.seek(SeekFrom::Start(r.start))?;
            let mut buf = vec![0u8; len as usize];
            file.read_exact(&mut buf)?;
            buf
        };
        return Ok(cors_builder(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_TYPE, mime)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_RANGE, format!("bytes {}-{end}/{total}", r.start))
            .header(header::CONTENT_LENGTH, len.to_string())
            .body(body)
            .unwrap());
    }

    let body = if is_head {
        Vec::new()
    } else {
        let mut buf = Vec::with_capacity(total as usize);
        file.read_to_end(&mut buf)?;
        buf
    };
    Ok(cors_builder(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, total.to_string())
        .body(body)
        .unwrap())
}

/// Handle a `stash` custom protocol request asynchronously.
pub async fn handle_stash_request(
    request: Request<Vec<u8>>,
    api_opt: Option<StashApi>,
    cache_dir: &Path,
) -> Response<Vec<u8>> {
    handle_stash_request_with_limit(request, api_opt, cache_dir, MAX_CACHE_BYTES).await
}

pub async fn handle_stash_request_with_limit(
    request: Request<Vec<u8>>,
    api_opt: Option<StashApi>,
    cache_dir: &Path,
    max_cache_bytes: u64,
) -> Response<Vec<u8>> {
    if request.method() == Method::OPTIONS {
        return cors_builder(StatusCode::NO_CONTENT)
            .body(Vec::new())
            .unwrap_or_else(|_| Response::new(Vec::new()));
    }

    let is_head = request.method() == Method::HEAD;
    if request.method() != Method::GET && !is_head {
        return text_response(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed");
    }

    let uri_str = request.uri().to_string();
    let Some(raw_key) = extract_key_from_uri(&uri_str) else {
        return text_response(StatusCode::BAD_REQUEST, "Missing or invalid ?key=");
    };

    let cfg_ref = api_opt.as_ref().map(|a| &a.config);
    let key = match validate_asset_key(&raw_key, cfg_ref) {
        Ok(k) => k,
        Err(msg) => return text_response(StatusCode::FORBIDDEN, msg),
    };

    let mime = infer_mime(key);
    let req_range = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_range_header);

    let cache_path = asset_cache_path(cache_dir, key);
    if cache_path.is_file() {
        if let Ok(resp) = serve_cached_file(&cache_path, mime, req_range, is_head) {
            return resp;
        }
    }

    let Some(api) = api_opt else {
        return text_response(StatusCode::SERVICE_UNAVAILABLE, "Not connected to stash");
    };

    let upstream = if let Some(r) = req_range {
        api.open_object_range(key, r.start, r.end_inclusive).await
    } else {
        api.open_object(key, 0).await
    };

    let resp = match upstream {
        Ok(r) => r,
        Err(e) => return text_response(StatusCode::BAD_GATEWAY, &format!("Upstream error: {e}")),
    };

    let status_u16 = resp.status().as_u16();
    let status = StatusCode::from_u16(status_u16).unwrap_or(StatusCode::BAD_GATEWAY);

    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return text_response(status, "Unauthorized");
    }
    if status == StatusCode::NOT_FOUND {
        return text_response(StatusCode::NOT_FOUND, "Asset not found");
    }
    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        let mut b = cors_builder(StatusCode::RANGE_NOT_SATISFIABLE);
        if let Some(cr) = resp.headers().get(reqwest::header::CONTENT_RANGE) {
            if let Ok(s) = cr.to_str() {
                b = b.header(header::CONTENT_RANGE, s);
            }
        }
        return b.body(Vec::new()).unwrap_or_else(|_| Response::new(Vec::new()));
    }
    if status != StatusCode::OK && status != StatusCode::PARTIAL_CONTENT {
        return text_response(status, &format!("Upstream HTTP {status_u16}"));
    }

    let content_range = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let content_len_hdr = resp
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());

    let bytes = if is_head {
        Vec::new()
    } else {
        match resp.bytes().await {
            Ok(b) => b.to_vec(),
            Err(e) => {
                return text_response(StatusCode::BAD_GATEWAY, &format!("Read error: {e}"));
            }
        }
    };

    // Only write-through to disk cache when non-ranged, 200 OK, and <= max_cache_bytes (15 MB).
    let actual_len = if is_head {
        content_len_hdr.unwrap_or(0)
    } else {
        bytes.len() as u64
    };
    if req_range.is_none()
        && (status == StatusCode::OK || status == StatusCode::PARTIAL_CONTENT)
        && !is_head
        && actual_len <= max_cache_bytes
        && content_len_hdr.map(|l| l <= max_cache_bytes).unwrap_or(true)
    {
        if let Some(parent) = cache_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let stem = cache_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("asset");
        let tmp = cache_path.with_file_name(format!(
            "{stem}.{}.{}.{nanos}.tmp",
            std::process::id(),
            seq
        ));
        if std::fs::write(&tmp, &bytes).is_ok() {
            if std::fs::rename(&tmp, &cache_path).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    let mut out = cors_builder(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, actual_len.to_string());
    if let Some(cr) = content_range {
        out = out.header(header::CONTENT_RANGE, cr);
    }
    out.body(bytes)
        .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "Response build error"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::demo::{spawn_mock_server, DemoObject};
    use std::collections::BTreeMap;

    #[test]
    fn test_validate_asset_key_blocks_traversal_and_outside_prefixes() {
        let cfg = Config {
            root_prefix: "djmax/".to_string(),
            ..Config::default()
        }
        .normalised();

        assert!(validate_asset_key("Assets/DLC_Eyecatches/map.json", Some(&cfg)).is_ok());
        assert!(validate_asset_key("djmax/Assets/song_preview_index.json", Some(&cfg)).is_ok());
        assert!(validate_asset_key("By_DLC/V Stage/Songs/A/Preview/eyecatch.png", Some(&cfg)).is_ok());

        assert!(validate_asset_key("../secret", Some(&cfg)).is_err());
        assert!(validate_asset_key("Assets/../secret", Some(&cfg)).is_err());
        assert!(validate_asset_key("Assets\\secret.png", Some(&cfg)).is_err());
        assert!(validate_asset_key("/Assets/a.png", Some(&cfg)).is_err());
        assert!(validate_asset_key("OtherRoot/secret.png", Some(&cfg)).is_err());
        assert!(validate_asset_key("", Some(&cfg)).is_err());
    }

    #[test]
    fn test_infer_mime_and_parse_range() {
        assert_eq!(infer_mime("a/b/eyecatch.png"), "image/png");
        assert_eq!(infer_mime("a/b/cover.JPG"), "image/jpeg");
        assert_eq!(infer_mime("a/b/ticket.webp"), "image/webp");
        assert_eq!(infer_mime("a/b/preview.ogg"), "audio/ogg");
        assert_eq!(infer_mime("a/b/preview.webm"), "video/webm");
        assert_eq!(infer_mime("a/b/mv.mp4"), "video/mp4");
        assert_eq!(infer_mime("a/b/index.json"), "application/json");

        assert_eq!(
            parse_range_header("bytes=0-1023"),
            Some(ByteRange {
                start: 0,
                end_inclusive: Some(1023)
            })
        );
        assert_eq!(
            parse_range_header("bytes=512-"),
            Some(ByteRange {
                start: 512,
                end_inclusive: None
            })
        );
        assert_eq!(parse_range_header("bytes=10-5"), None);
    }

    #[tokio::test]
    async fn test_protocol_cors_cache_and_range() {
        let mut objs = BTreeMap::new();
        let small = b"0123456789ABCDEF".to_vec();
        let large = vec![0x5Au8; 4096];
        objs.insert(
            "djmax/Assets/test.png".to_string(),
            DemoObject {
                data: small.clone(),
                etag: "deadbeef".to_string(),
            },
        );
        objs.insert(
            "djmax/By_DLC/V Stage/Songs/S [1]/Chart and OGG/mv.mp4".to_string(),
            DemoObject {
                data: large.clone(),
                etag: "cafebabe".to_string(),
            },
        );

        let srv = spawn_mock_server("127.0.0.1:0", "tok", "djmax/", objs)
            .await
            .unwrap();
        let cfg = Config {
            api_url: srv.url,
            token: srv.token,
            ..Config::default()
        }
        .normalised();
        let api = StashApi::new(cfg).await.unwrap();

        let cache_dir = std::env::temp_dir().join(format!(
            "djmax_stash_proto_test_{}_{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        let _ = std::fs::remove_dir_all(&cache_dir);

        // 1. OPTIONS preflight -> 204 + CORS headers
        let opt_req = Request::builder()
            .method(Method::OPTIONS)
            .uri("http://stash.localhost/asset?key=djmax/Assets/test.png")
            .body(Vec::new())
            .unwrap();
        let opt_resp = handle_stash_request(opt_req, Some(api.clone()), &cache_dir).await;
        assert_eq!(opt_resp.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            opt_resp.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
            "*"
        );

        // 2. Traversal key -> 403
        let bad_req = Request::builder()
            .method(Method::GET)
            .uri("http://stash.localhost/asset?key=djmax/Assets/../etc/passwd")
            .body(Vec::new())
            .unwrap();
        let bad_resp = handle_stash_request(bad_req, Some(api.clone()), &cache_dir).await;
        assert_eq!(bad_resp.status(), StatusCode::FORBIDDEN);

        // 3. Non-ranged small asset -> 200 + cached to disk
        let get_req = Request::builder()
            .method(Method::GET)
            .uri("http://stash.localhost/asset?key=djmax/Assets/test.png")
            .body(Vec::new())
            .unwrap();
        let get_resp = handle_stash_request(get_req, Some(api.clone()), &cache_dir).await;
        assert_eq!(get_resp.status(), StatusCode::OK);
        assert_eq!(get_resp.body(), &small);
        assert_eq!(
            get_resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/png"
        );
        let cp = asset_cache_path(&cache_dir, "djmax/Assets/test.png");
        assert!(cp.is_file());

        // 4. Range request on cached file -> 206 Partial Content
        let range_req = Request::builder()
            .method(Method::GET)
            .uri("http://stash.localhost/asset?key=djmax/Assets/test.png")
            .header(header::RANGE, "bytes=2-5")
            .body(Vec::new())
            .unwrap();
        let range_resp = handle_stash_request(range_req, Some(api.clone()), &cache_dir).await;
        assert_eq!(range_resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(range_resp.body(), &b"2345"[..]);
        assert_eq!(
            range_resp.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes 2-5/16"
        );

        // 5. Range request `bytes=0-` (open-ended from 0) on uncached mv.mp4 -> 206 Partial Content WITHOUT disk cache
        let mv_key = "djmax/By_DLC/V Stage/Songs/S [1]/Chart and OGG/mv.mp4";
        let mv_uri = "http://stash.localhost/asset?key=djmax%2FBy_DLC%2FV%20Stage%2FSongs%2FS%20%5B1%5D%2FChart%20and%20OGG%2Fmv.mp4";
        let mv_open_range_req = Request::builder()
            .method(Method::GET)
            .uri(mv_uri)
            .header(header::RANGE, "bytes=0-")
            .body(Vec::new())
            .unwrap();
        let mv_open_range_resp =
            handle_stash_request(mv_open_range_req, Some(api.clone()), &cache_dir).await;
        assert_eq!(mv_open_range_resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            mv_open_range_resp
                .headers()
                .get(header::CONTENT_RANGE)
                .unwrap(),
            "bytes 0-4095/4096"
        );
        assert_eq!(mv_open_range_resp.body().len(), 4096);
        assert!(!asset_cache_path(&cache_dir, mv_key).is_file());

        // 6. Bounded range request on uncached mv.mp4 -> 206 pass-through WITHOUT writing disk cache
        let mv_range_req = Request::builder()
            .method(Method::GET)
            .uri(mv_uri)
            .header(header::RANGE, "bytes=0-99")
            .body(Vec::new())
            .unwrap();
        let mv_range_resp =
            handle_stash_request(mv_range_req, Some(api.clone()), &cache_dir).await;
        assert_eq!(mv_range_resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(mv_range_resp.body().len(), 100);
        assert!(!asset_cache_path(&cache_dir, mv_key).is_file());

        // 7. Non-ranged asset exceeding limit (1024-byte test limit) -> 200 without disk cache
        let mv_full_req = Request::builder()
            .method(Method::GET)
            .uri(mv_uri)
            .body(Vec::new())
            .unwrap();
        let mv_full_resp =
            handle_stash_request_with_limit(mv_full_req, Some(api), &cache_dir, 1024).await;
        assert_eq!(mv_full_resp.status(), StatusCode::OK);
        assert_eq!(mv_full_resp.body().len(), 4096);
        assert!(!asset_cache_path(&cache_dir, mv_key).is_file());

        let _ = std::fs::remove_dir_all(&cache_dir);
    }
}
