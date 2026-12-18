use crate::core::config::app_dir;
use crate::core::error::{StashError, StashResult};
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use url::Url;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Whether the URL is protected by the invited-account Cloudflare Access gate (`fursekai.app`).
pub fn uses_cloudflare_access(api_url: &str) -> bool {
    let Ok(parsed) = Url::parse(api_url.trim()) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "fursekai.app" || host.ends_with(".fursekai.app")
}

/// Locate bundled/sidecar `cloudflared` or a system installation.
pub fn find_cloudflared() -> StashResult<PathBuf> {
    let here = app_dir();
    let names: &[&str] = if cfg!(windows) {
        &["cloudflared-windows-amd64.exe", "cloudflared.exe"]
    } else {
        &["cloudflared"]
    };

    let mut candidates = Vec::new();
    for name in names {
        candidates.push(here.join(name));
        if let Some(parent) = here.parent() {
            candidates.push(parent.join(name));
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join(name));
        }
    }

    for candidate in candidates {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    // Check system PATH
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in names {
                let full = dir.join(name);
                if full.is_file() {
                    return Ok(full);
                }
            }
        }
    }

    Err(StashError::CloudflareAccess(
        "Cloudflare's sign-in helper (cloudflared) was not found. Keep cloudflared-windows-amd64.exe beside DJMAX-Stash.exe or install cloudflared in PATH.".to_string(),
    ))
}

/// Extract the `email` claim from a Cloudflare Access JWT for UI display.
pub fn extract_access_email(token: &str) -> String {
    let mut parts = token.split('.');
    let _header = parts.next();
    let Some(payload) = parts.next() else {
        return String::new();
    };
    let decoded = URL_SAFE_NO_PAD
        .decode(payload.as_bytes())
        .or_else(|_| {
            let mut padded = payload.to_string();
            while padded.len() % 4 != 0 {
                padded.push('=');
            }
            URL_SAFE.decode(padded.as_bytes())
        });
    let Ok(bytes) = decoded else {
        return String::new();
    };
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return String::new();
    };
    json.get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn configure_cmd(exe: &PathBuf) -> Command {
    let mut cmd = Command::new(exe);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Return `(access_jwt, email)` for an existing `cloudflared` Access session.
pub async fn cloudflare_access_token(api_url: &str) -> StashResult<(String, String)> {
    let exe = find_cloudflared()?;
    let mut cmd = configure_cmd(&exe);
    cmd.arg("access")
        .arg("token")
        .arg(format!("-app={}", api_url.trim_end_matches('/')));

    let output = tokio::time::timeout(Duration::from_secs(20), cmd.output())
        .await
        .map_err(|_| {
            StashError::CloudflareAccess(
                "Timed out checking Cloudflare Access token (20s).".to_string(),
            )
        })?
        .map_err(|e| {
            StashError::CloudflareAccess(format!("Could not check Cloudflare sign-in: {e}"))
        })?;

    let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !output.status.success() || token.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if !stderr.is_empty() {
            stderr
        } else if !token.is_empty() {
            token
        } else {
            "No active session".to_string()
        };
        let tail: String = detail
            .chars()
            .rev()
            .take(300)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return Err(StashError::CloudflareAccess(format!(
            "No active Cloudflare Access sign-in. Press Sign in and use an invited email. {tail}"
        )));
    }
    let email = extract_access_email(&token);
    Ok((token, email))
}

/// Launch `cloudflared access login <url>` (opens browser OTP flow) and return signed-in email.
pub async fn cloudflare_access_login(api_url: &str) -> StashResult<String> {
    let exe = find_cloudflared()?;
    let mut cmd = configure_cmd(&exe);
    cmd.arg("access")
        .arg("login")
        .arg(api_url.trim_end_matches('/'));

    let output = tokio::time::timeout(Duration::from_secs(300), cmd.output())
        .await
        .map_err(|_| {
            StashError::CloudflareAccess(
                "Cloudflare sign-in timed out. Finish the one-time PIN flow in your browser and try again."
                    .to_string(),
            )
        })?
        .map_err(|e| {
            StashError::CloudflareAccess(format!("Could not start Cloudflare sign-in: {e}"))
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            "Cloudflare sign-in was cancelled".to_string()
        };
        return Err(StashError::CloudflareAccess(detail));
    }

    let (token, email) = cloudflare_access_token(api_url).await?;
    if token.is_empty() {
        return Err(StashError::CloudflareAccess(
            "Cloudflare did not return a sign-in token.".to_string(),
        ));
    }
    Ok(email)
}
