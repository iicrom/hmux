use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Resolve an executable name or path against `PATH`.
///
/// Absolute paths (or paths containing `/`) are used as-is and must exist. Bare names are looked
/// up in `PATH` only — Hmux never scans user binary directories or unrelated install prefixes.
pub fn resolve_executable_in_path(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }

    let candidate = Path::new(trimmed);
    if candidate.is_absolute() || trimmed.contains('/') {
        return candidate.is_file().then(|| candidate.to_path_buf());
    }

    for dir in std::env::split_paths(&std::env::var_os("PATH")?) {
        let full = dir.join(trimmed);
        if full.is_file() {
            return Some(full);
        }
    }
    None
}

/// Discover proxy environment variables from the current process environment, falling back to
/// the macOS system proxy settings (`scutil --proxy`).
pub fn discover_system_proxy_env() -> HashMap<String, String> {
    let mut proxy_env = HashMap::new();
    let proxy_keys = [
        "https_proxy",
        "HTTPS_PROXY",
        "http_proxy",
        "HTTP_PROXY",
        "all_proxy",
        "ALL_PROXY",
        "no_proxy",
        "NO_PROXY",
    ];

    for key in proxy_keys {
        if let Ok(val) = std::env::var(key)
            && !val.trim().is_empty()
        {
            proxy_env.insert(key.to_string(), val);
        }
    }

    if !proxy_env.is_empty() {
        return proxy_env;
    }

    #[cfg(target_os = "macos")]
    if let Ok(output) = Command::new("scutil").arg("--proxy").output() {
        let text = String::from_utf8_lossy(&output.stdout);
        let mut http_enable = false;
        let mut http_host = None;
        let mut http_port = None;
        let mut https_enable = false;
        let mut https_host = None;
        let mut https_port = None;

        for line in text.lines() {
            let trimmed = line.trim();
            if let Some((k, v)) = trimmed.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "HTTPEnable" => http_enable = val == "1",
                    "HTTPProxy" => http_host = Some(val.to_string()),
                    "HTTPPort" => http_port = Some(val.to_string()),
                    "HTTPSEnable" => https_enable = val == "1",
                    "HTTPSProxy" => https_host = Some(val.to_string()),
                    "HTTPSPort" => https_port = Some(val.to_string()),
                    _ => {}
                }
            }
        }

        if https_enable && let (Some(h), Some(p)) = (https_host, https_port) {
            let url = format!("http://{h}:{p}");
            proxy_env.insert("https_proxy".to_string(), url.clone());
            proxy_env.insert("HTTPS_PROXY".to_string(), url);
        }
        if http_enable && let (Some(h), Some(p)) = (http_host, http_port) {
            let url = format!("http://{h}:{p}");
            proxy_env.insert("http_proxy".to_string(), url.clone());
            proxy_env.insert("HTTP_PROXY".to_string(), url);
        }
    }

    proxy_env
}
