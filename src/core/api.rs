use crate::core::auth::{cloudflare_access_token, uses_cloudflare_access};
use crate::core::config::Config;
use crate::core::error::{StashError, StashResult};
use crate::core::util::USER_AGENT;
use rand::Rng;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, RANGE, RETRY_AFTER};
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteObject {
    pub key: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub etag: String,
    #[serde(default)]
    pub uploaded: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PingInfo {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub sample_keys: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListResponse {
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub keys: Vec<RemoteObject>,
    #[serde(default)]
    pub prefixes: Vec<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StatsResponse {
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub capped: bool,
}

#[derive(Clone)]
pub struct StashApi {
    pub config: Config,
    base_url: Url,
    client: Client,
    foreign_client: Client,
    auth_headers: HeaderMap,
    pub signed_in_email: String,
}

impl StashApi {
    pub async fn new(cfg: Config) -> StashResult<Self> {
        let trimmed = cfg.api_url.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return Err(StashError::Config(
                "No API URL configured. Open Connection in the toolbar or configure config.json."
                    .to_string(),
            ));
        }
        let parsed = Url::parse(&format!("{trimmed}/")).map_err(|e| {
            StashError::Config(format!(
                "API URL must start with http:// or https:// ({e})"
            ))
        })?;
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return Err(StashError::Config(format!(
                "API URL must start with http:// or https:// (got {:?})",
                cfg.api_url
            )));
        }

        let mut auth_headers = HeaderMap::new();
        auth_headers.insert(ACCEPT, HeaderValue::from_static("*/*"));

        let mut signed_in_email = String::new();
        if uses_cloudflare_access(trimmed) {
            let (jwt, email) = cloudflare_access_token(trimmed).await?;
            signed_in_email = email;
            if let Ok(hv) = HeaderValue::from_str(&jwt) {
                auth_headers.insert("cf-access-token", hv);
            }
        } else if !cfg.token.is_empty() {
            if let Ok(hv) = HeaderValue::from_str(&format!("Bearer {}", cfg.token)) {
                auth_headers.insert(AUTHORIZATION, hv);
            }
            if let Ok(hv) = HeaderValue::from_str(&cfg.token) {
                auth_headers.insert("x-stash-token", hv);
            }
        }

        let timeout = Duration::from_secs_f64(cfg.timeout.max(5.0));

        // Use HTTP/1.1 connection pooling (one TCP socket per parallel worker) instead of
        // multiplexing all workers over a single HTTP/2 connection, which throttles throughput
        // on high-latency links.
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .http1_only()
            .read_timeout(timeout)
            .connect_timeout(Duration::from_secs(15))
            .tcp_keepalive(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(60))
            .pool_max_idle_per_host(32)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| StashError::Network(format!("Failed to build HTTP client: {e}")))?;

        let foreign_client = Client::builder()
            .user_agent(USER_AGENT)
            .http1_only()
            .read_timeout(timeout)
            .connect_timeout(Duration::from_secs(15))
            .tcp_keepalive(Duration::from_secs(30))
            .pool_max_idle_per_host(32)
            .redirect(reqwest::redirect::Policy::limited(4))
            .build()
            .map_err(|e| StashError::Network(format!("Failed to build redirect client: {e}")))?;

        Ok(Self {
            config: cfg,
            base_url: parsed,
            client,
            foreign_client,
            auth_headers,
            signed_in_email,
        })
    }

    fn endpoint_url(&self, path: &str, params: &[(&str, String)]) -> StashResult<Url> {
        let clean_path = path.trim_start_matches('/');
        let mut url = self
            .base_url
            .join(clean_path)
            .map_err(|e| StashError::Config(format!("Invalid endpoint path {path}: {e}")))?;
        if !params.is_empty() {
            let mut qp = url.query_pairs_mut();
            for (k, v) in params {
                if !v.is_empty() {
                    qp.append_pair(k, v);
                }
            }
        }
        Ok(url)
    }

    async fn send_with_retries(
        &self,
        url: Url,
        extra_headers: Option<HeaderMap>,
    ) -> StashResult<Response> {
        let retries = self.config.retries;
        let mut last_err = String::new();

        for attempt in 0..=retries {
            let mut current_url = url.clone();
            let mut foreign = false;
            let mut redirect_hops = 0usize;

            let result = loop {
                let mut req = if foreign {
                    self.foreign_client.get(current_url.clone())
                } else {
                    self.client
                        .get(current_url.clone())
                        .headers(self.auth_headers.clone())
                };
                if let Some(ref extra) = extra_headers {
                    if let Some(range) = extra.get(RANGE) {
                        req = req.header(RANGE, range.clone());
                    }
                    if !foreign {
                        for (k, v) in extra.iter() {
                            if k != RANGE {
                                req = req.header(k, v.clone());
                            }
                        }
                    }
                }

                match req.send().await {
                    Ok(resp) => {
                        let status = resp.status();
                        if status.is_redirection() && redirect_hops < 4 {
                            if let Some(loc) = resp.headers().get(reqwest::header::LOCATION) {
                                if let Ok(loc_str) = loc.to_str() {
                                    if let Ok(next_url) = current_url.join(loc_str) {
                                        if next_url.host_str() != self.base_url.host_str() {
                                            foreign = true;
                                        }
                                        current_url = next_url;
                                        redirect_hops += 1;
                                        continue;
                                    }
                                }
                            }
                        }
                        break Ok(resp);
                    }
                    Err(err) => break Err(err),
                }
            };

            match result {
                Ok(resp) => {
                    let status = resp.status();
                    if matches!(
                        status,
                        StatusCode::TOO_MANY_REQUESTS
                            | StatusCode::INTERNAL_SERVER_ERROR
                            | StatusCode::BAD_GATEWAY
                            | StatusCode::SERVICE_UNAVAILABLE
                            | StatusCode::GATEWAY_TIMEOUT
                    ) && attempt < retries
                    {
                        let mut delay = (0.75 * 2f64.powi(attempt as i32)).min(15.0)
                            + rand::thread_rng().gen_range(0.0..0.4);
                        if let Some(ra) = resp
                            .headers()
                            .get(RETRY_AFTER)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.parse::<f64>().ok())
                        {
                            delay = delay.max(ra.min(30.0));
                        }
                        tokio::time::sleep(Duration::from_secs_f64(delay)).await;
                        continue;
                    }
                    return Ok(resp);
                }
                Err(err) => {
                    last_err = err.to_string();
                    if attempt >= retries {
                        break;
                    }
                    let delay = (0.5 * 2f64.powi(attempt as i32)).min(8.0)
                        + rand::thread_rng().gen_range(0.0..0.25);
                    tokio::time::sleep(Duration::from_secs_f64(delay)).await;
                }
            }
        }

        let host = self.base_url.host_str().unwrap_or(&self.config.api_url);
        Err(StashError::Network(if last_err.is_empty() {
            format!("Request to {host} failed after {} attempts", retries + 1)
        } else {
            format!("Could not reach {host}: {last_err}")
        }))
    }

    pub async fn get_json<T: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> StashResult<T> {
        let url = self.endpoint_url(path, params)?;
        let resp = self.send_with_retries(url, None).await?;
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| StashError::Network(format!("Error reading response from {path}: {e}")))?;

        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(StashError::Auth(auth_message(status, &bytes)));
        }
        if status == StatusCode::NOT_FOUND {
            return Err(StashError::NotFound(format!("Not found: {path}")));
        }
        if status != StatusCode::OK {
            return Err(StashError::Other(format!(
                "HTTP {} from {path}: {}",
                status.as_u16(),
                brief_body(&bytes)
            )));
        }

        serde_json::from_slice::<T>(&bytes).map_err(|e| {
            StashError::Other(format!(
                "Invalid JSON from {path} ({e}): {}",
                brief_body(&bytes)
            ))
        })
    }

    pub async fn ping(&self) -> StashResult<PingInfo> {
        self.get_json("/api/ping", &[]).await
    }

    pub async fn list_prefix(
        &self,
        prefix: &str,
        delimiter: Option<&str>,
        cursor: Option<&str>,
        limit: usize,
    ) -> StashResult<ListResponse> {
        // Note: prefix="" is meaningful (bucket root!), so always pass prefix explicitly
        let mut url = self.endpoint_url("/api/list", &[])?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("prefix", prefix);
            if let Some(d) = delimiter {
                if !d.is_empty() {
                    qp.append_pair("delimiter", d);
                }
            }
            if let Some(c) = cursor {
                if !c.is_empty() {
                    qp.append_pair("cursor", c);
                }
            }
            qp.append_pair("limit", &limit.to_string());
        }
        let resp = self.send_with_retries(url, None).await?;
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| StashError::Network(format!("Error reading /api/list: {e}")))?;

        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(StashError::Auth(auth_message(status, &bytes)));
        }
        if status == StatusCode::NOT_FOUND {
            return Err(StashError::NotFound(format!("Not found: {prefix}")));
        }
        if status != StatusCode::OK {
            return Err(StashError::Other(format!(
                "HTTP {} from /api/list: {}",
                status.as_u16(),
                brief_body(&bytes)
            )));
        }
        serde_json::from_slice::<ListResponse>(&bytes).map_err(|e| {
            StashError::Other(format!(
                "Invalid JSON from /api/list ({e}): {}",
                brief_body(&bytes)
            ))
        })
    }

    pub async fn list_objects(&self, prefix: &str) -> StashResult<Vec<RemoteObject>> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        for _page in 0..250 {
            let data = self
                .list_prefix(prefix, None, cursor.as_deref(), 1000)
                .await?;
            out.extend(data.keys);
            if !data.truncated || data.cursor.is_none() {
                break;
            }
            cursor = data.cursor;
        }
        Ok(out)
    }

    pub async fn list_folders(&self, prefix: &str) -> StashResult<Vec<String>> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        for _page in 0..60 {
            let data = self
                .list_prefix(prefix, Some("/"), cursor.as_deref(), 1000)
                .await?;
            out.extend(data.prefixes);
            if !data.truncated || data.cursor.is_none() {
                break;
            }
            cursor = data.cursor;
        }
        Ok(out)
    }

    pub async fn list_children(&self, prefix: &str) -> StashResult<(Vec<String>, Vec<RemoteObject>)> {
        let mut folders = Vec::new();
        let mut files = Vec::new();
        let mut cursor: Option<String> = None;
        for _page in 0..60 {
            let data = self
                .list_prefix(prefix, Some("/"), cursor.as_deref(), 1000)
                .await?;
            folders.extend(data.prefixes);
            files.extend(data.keys);
            if !data.truncated || data.cursor.is_none() {
                break;
            }
            cursor = data.cursor;
        }
        Ok((folders, files))
    }

    pub async fn stat_prefix(&self, prefix: &str) -> StashResult<StatsResponse> {
        let mut url = self.endpoint_url("/api/stats", &[])?;
        url.query_pairs_mut().append_pair("prefix", prefix);
        let resp = self.send_with_retries(url, None).await?;
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| StashError::Network(format!("Error reading /api/stats: {e}")))?;
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(StashError::Auth(auth_message(status, &bytes)));
        }
        if status == StatusCode::NOT_FOUND {
            return Err(StashError::NotFound(format!("Not found: {prefix}")));
        }
        if status != StatusCode::OK {
            return Err(StashError::Other(format!(
                "HTTP {} from /api/stats: {}",
                status.as_u16(),
                brief_body(&bytes)
            )));
        }
        serde_json::from_slice::<StatsResponse>(&bytes)
            .map_err(|e| StashError::Other(format!("Invalid JSON from /api/stats: {e}")))
    }

    pub async fn open_object(&self, key: &str, offset: u64) -> StashResult<Response> {
        if offset > 0 {
            self.open_object_range(key, offset, None).await
        } else {
            let url = self.endpoint_url("/api/file", &[("key", key.to_string())])?;
            self.send_with_retries(url, None).await
        }
    }

    pub async fn open_object_range(
        &self,
        key: &str,
        start: u64,
        end_inclusive: Option<u64>,
    ) -> StashResult<Response> {
        let url = self.endpoint_url("/api/file", &[("key", key.to_string())])?;
        let mut h = HeaderMap::new();
        let val = match end_inclusive {
            Some(end) => format!("bytes={start}-{end}"),
            None => format!("bytes={start}-"),
        };
        if let Ok(hv) = HeaderValue::from_str(&val) {
            h.insert(RANGE, hv);
        }
        self.send_with_retries(url, Some(h)).await
    }
}

pub fn auth_message(status: StatusCode, body: &[u8]) -> String {
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) {
        if let Some(msg) = v.get("error").and_then(|e| e.as_str()) {
            if !msg.is_empty() {
                return format!("{} ({})", msg, status.as_u16());
            }
        }
    }
    if status == StatusCode::FORBIDDEN {
        "Access denied (403). The token or invited account is not allowed to access this prefix."
            .to_string()
    } else {
        "Not authorized (401). Sign in with an invited account or check the access token."
            .to_string()
    }
}

pub fn brief_body(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.len() > 200 {
        format!("{}...", &compact[..200])
    } else {
        compact
    }
}
