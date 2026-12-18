use crate::core::util::normalise_prefix;
use md5::{Digest, Md5};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

#[derive(Clone)]
pub struct DemoObject {
    pub data: Vec<u8>,
    pub etag: String,
}

#[derive(Clone)]
pub struct MockStashServer {
    pub addr: SocketAddr,
    pub url: String,
    pub token: String,
}

fn make_obj(data: Vec<u8>) -> DemoObject {
    let mut hasher = Md5::new();
    hasher.update(&data);
    let etag = format!("{:x}", hasher.finalize());
    DemoObject { data, etag }
}

pub fn default_demo_objects() -> BTreeMap<String, DemoObject> {
    let mut map = BTreeMap::new();
    let mut ogg = b"OggS\x00\x02demo-keysound-payload-".to_vec();
    ogg.resize(16 * 1024, 0x42);

    let pt_nm = b"PTFF-DEMO-NM-CHART-DATA-0123456789".repeat(64);
    let pt_hd = b"PTFF-DEMO-HD-CHART-DATA-9876543210".repeat(80);
    let pt_mx = b"PTFF-DEMO-MX-CHART-DATA-ABCDEF0123".repeat(96);
    let mut mv = b"\x00\x00\x00\x18ftypmp42demo-mv-video-".to_vec();
    mv.resize(512 * 1024, 0x7A);
    let gear = b"PNG-DEMO-GEAR-SKIN-TEXTURE".repeat(200);

    let entries: &[(&str, Vec<u8>)] = &[
        (
            "djmax/By_DLC/Arcaea/Songs/AI[UE]OON [737]/Chart and OGG/aiueoon.ogg",
            ogg.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Songs/AI[UE]OON [737]/Chart and OGG/aiueoon_4b_nm.pt",
            pt_nm.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Songs/AI[UE]OON [737]/Chart and OGG/aiueoon_6b_mx.pt",
            pt_mx.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Songs/AI[UE]OON [737]/MV/aiueoon_bga.mp4",
            mv.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Songs/Halcyon [222]/Chart and OGG/halcyon.ogg",
            ogg.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Songs/Halcyon [222]/Chart and OGG/halcyon_5b_hd.pt",
            pt_hd.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Gears/arcaea_gear_frame.png",
            gear.clone(),
        ),
        (
            "djmax/By_DLC/Arcaea/Other Assets/arcaea_plate.png",
            gear.clone(),
        ),
        (
            "djmax/By_DLC/Black Square/Songs/Fermion [104]/Chart & OGG/fermion.ogg",
            ogg.clone(),
        ),
        (
            "djmax/By_DLC/Black Square/Songs/Fermion [104]/Chart & OGG/fermion_8b_mx.pt",
            pt_mx.clone(),
        ),
        (
            "djmax/By_DLC/Black Square/Songs/Heart of Witch [109]/Chart & OGG/witch.ogg",
            ogg,
        ),
        (
            "djmax/By_DLC/Black Square/Songs/Heart of Witch [109]/Chart & OGG/witch_6b_hd.pt",
            pt_hd,
        ),
        ("djmax/By_DLC/Black Square/Gears/bs_gear.png", gear),
    ];

    for (k, v) in entries {
        map.insert((*k).to_string(), make_obj(v.clone()));
    }
    map
}

/// Start an in-process mock Worker HTTP server (used by `--demo` and automated tests).
pub async fn spawn_mock_server(
    bind_addr: &str,
    token: &str,
    allowed_prefix: &str,
    objects: BTreeMap<String, DemoObject>,
) -> std::io::Result<MockStashServer> {
    let listener = TcpListener::bind(bind_addr).await?;
    let addr = listener.local_addr()?;
    let url = format!("http://{addr}");
    let token_str = token.to_string();
    let scope = normalise_prefix(allowed_prefix);
    let objects = Arc::new(objects);
    let expected_token = token_str.clone();

    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let objs = objects.clone();
            let tok = expected_token.clone();
            let sc = scope.clone();
            tokio::spawn(async move {
                let _ = handle_conn(stream, objs, tok, sc).await;
            });
        }
    });

    Ok(MockStashServer {
        addr,
        url,
        token: token_str,
    })
}

async fn handle_conn(
    mut stream: TcpStream,
    objects: Arc<BTreeMap<String, DemoObject>>,
    expected_token: String,
    scope: String,
) -> std::io::Result<()> {
    let mut buf = vec![0u8; 16384];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let req_text = String::from_utf8_lossy(&buf[..n]);
    let mut lines = req_text.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");

    let mut auth = String::new();
    let mut range_hdr = String::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            if kl == "authorization" {
                auth = v.trim().to_string();
            } else if kl == "range" {
                range_hdr = v.trim().to_string();
            }
        }
    }

    if !expected_token.is_empty() {
        let provided = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
            .unwrap_or("")
            .trim();
        if provided != expected_token {
            return write_json(
                &mut stream,
                401,
                &serde_json::json!({"error": "Bad or missing token", "status": 401}),
            )
            .await;
        }
    }

    if method != "GET" && method != "HEAD" {
        return write_json(
            &mut stream,
            405,
            &serde_json::json!({"error": "Only GET and HEAD supported", "status": 405}),
        )
        .await;
    }

    let full_url = Url::parse(&format!("http://localhost{target}"))
        .unwrap_or_else(|_| Url::parse("http://localhost/").unwrap());
    let path = full_url.path().trim_end_matches('/');
    let path = if path.is_empty() { "/" } else { path };
    let qp: BTreeMap<String, String> = full_url.query_pairs().into_owned().collect();

    match path {
        "/" | "/api" | "/api/ping" => {
            let sample: Vec<String> = objects
                .keys()
                .filter(|k| scope.is_empty() || k.starts_with(&scope))
                .take(1)
                .cloned()
                .collect();
            write_json(
                &mut stream,
                200,
                &serde_json::json!({
                    "ok": true,
                    "app": "djmax-stash-worker",
                    "version": "2.0.0-mock",
                    "bucket_ok": true,
                    "scope": scope,
                    "sample_keys": sample,
                }),
            )
            .await
        }
        "/api/list" => {
            let prefix = normalise_prefix(qp.get("prefix").map(|s| s.as_str()).unwrap_or(&scope));
            if prefix.contains("..")
                || prefix.contains('\\')
                || (!scope.is_empty() && !prefix.starts_with(&scope))
            {
                return write_json(
                    &mut stream,
                    403,
                    &serde_json::json!({"error": "Prefix is outside the shared folder", "status": 403}),
                )
                .await;
            }
            let delimiter = qp.get("delimiter").map(|s| s.as_str()).unwrap_or("");
            let mut keys = Vec::new();
            let mut prefixes = std::collections::BTreeSet::new();

            for (k, obj) in objects.iter() {
                if !k.starts_with(&prefix) {
                    continue;
                }
                let rest = &k[prefix.len()..];
                if delimiter == "/" {
                    if let Some((folder, _)) = rest.split_once('/') {
                        prefixes.insert(format!("{prefix}{folder}/"));
                    } else if !rest.is_empty() {
                        keys.push(serde_json::json!({
                            "key": k,
                            "size": obj.data.len(),
                            "etag": obj.etag,
                            "uploaded": "2026-12-18T00:00:00Z"
                        }));
                    }
                } else {
                    keys.push(serde_json::json!({
                        "key": k,
                        "size": obj.data.len(),
                        "etag": obj.etag,
                        "uploaded": "2026-12-18T00:00:00Z"
                    }));
                }
            }

            write_json(
                &mut stream,
                200,
                &serde_json::json!({
                    "prefix": prefix,
                    "delimiter": if delimiter.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(delimiter.to_string()) },
                    "keys": keys,
                    "prefixes": prefixes.into_iter().collect::<Vec<_>>(),
                    "cursor": serde_json::Value::Null,
                    "truncated": false
                }),
            )
            .await
        }
        "/api/stats" => {
            let prefix = normalise_prefix(qp.get("prefix").map(|s| s.as_str()).unwrap_or(&scope));
            if !scope.is_empty() && !prefix.starts_with(&scope) {
                return write_json(
                    &mut stream,
                    403,
                    &serde_json::json!({"error": "Prefix outside scope", "status": 403}),
                )
                .await;
            }
            let mut files = 0u64;
            let mut bytes = 0u64;
            for (k, obj) in objects.iter() {
                if k.starts_with(&prefix) {
                    files += 1;
                    bytes += obj.data.len() as u64;
                }
            }
            write_json(
                &mut stream,
                200,
                &serde_json::json!({
                    "prefix": prefix,
                    "files": files,
                    "bytes": bytes,
                    "scanned": files,
                    "capped": false
                }),
            )
            .await
        }
        "/api/file" => {
            let key = qp.get("key").map(|s| s.as_str()).unwrap_or("");
            if key.is_empty()
                || key.contains("..")
                || key.contains('\\')
                || (!scope.is_empty() && !key.starts_with(&scope))
            {
                return write_json(
                    &mut stream,
                    403,
                    &serde_json::json!({"error": "Key outside scope", "status": 403}),
                )
                .await;
            }
            let Some(obj) = objects.get(key) else {
                return write_json(
                    &mut stream,
                    404,
                    &serde_json::json!({"error": "Not found", "status": 404}),
                )
                .await;
            };

            let total = obj.data.len();
            if let Some(rest) = range_hdr.strip_prefix("bytes=") {
                if let Some((start_s, end_s)) = rest.split_once('-') {
                    if let Ok(offset) = start_s.parse::<usize>() {
                        if offset >= total {
                            let hdr = format!(
                                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            );
                            stream.write_all(hdr.as_bytes()).await?;
                            return Ok(());
                        }
                        let end = if end_s.is_empty() {
                            total - 1
                        } else {
                            end_s.parse::<usize>().unwrap_or(total - 1).min(total - 1)
                        };
                        let slice = &obj.data[offset..=end];
                        let hdr = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\nETag: \"{}\"\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {offset}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            obj.etag,
                            slice.len()
                        );
                        stream.write_all(hdr.as_bytes()).await?;
                        if method != "HEAD" {
                            stream.write_all(slice).await?;
                        }
                        return Ok(());
                    }
                }
            }

            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nETag: \"{}\"\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                obj.etag, total
            );
            stream.write_all(hdr.as_bytes()).await?;
            if method != "HEAD" {
                stream.write_all(&obj.data).await?;
            }
            Ok(())
        }
        _ => {
            write_json(
                &mut stream,
                404,
                &serde_json::json!({"error": "Unknown route", "status": 404}),
            )
            .await
        }
    }
}

async fn write_json(
    stream: &mut TcpStream,
    status: u16,
    body: &serde_json::Value,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let payload = serde_json::to_vec(body).unwrap_or_default();
    let hdr = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(hdr.as_bytes()).await?;
    stream.write_all(&payload).await?;
    Ok(())
}
