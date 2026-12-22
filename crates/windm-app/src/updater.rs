use std::path::{Path, PathBuf};
use std::process::Command;

use http::{HeaderMap, HeaderValue};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use windm_core::{AppSettings, ProxyMode};
use windm_engine_http::{ProxyConfig, download_http_to_file_with_progress, fetch_http_bytes_with_headers};
use windm_platform::resolve_system_proxy;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_SLUG: &str = "yzbh007/WinDM";
pub const RELEASES_PAGE_URL: &str = "https://github.com/yzbh007/WinDM/releases/latest";
const LATEST_API_URL: &str = "https://api.github.com/repos/yzbh007/WinDM/releases/latest";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMode {
    Installer,
    Portable,
}

impl InstallMode {
    pub fn detect() -> Self {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
            && dir.join("unins000.exe").exists()
        {
            return Self::Installer;
        }
        Self::Portable
    }
}

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    pub asset_name: String,
    pub asset_url: String,
    pub checksums_url: Option<String>,
    pub mode: InstallMode,
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading { received: u64, total: Option<u64> },
    Verifying,
    ReadyToApply { info: ReleaseInfo, artifact_path: PathBuf },
    Error(String),
}

enum UpdaterEvent {
    State(UpdateState),
}

pub struct UpdaterHandle {
    pub state: UpdateState,
    tx: mpsc::UnboundedSender<UpdaterEvent>,
    rx: mpsc::UnboundedReceiver<UpdaterEvent>,
    tokio_handle: tokio::runtime::Handle,
    pub install_mode: InstallMode,
}

impl UpdaterHandle {
    pub fn new(tokio_handle: tokio::runtime::Handle) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            state: UpdateState::Idle,
            tx,
            rx,
            tokio_handle,
            install_mode: InstallMode::detect(),
        }
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.state,
            UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Verifying
        )
    }

    pub fn poll(&mut self) -> Option<UpdateState> {
        let mut latest = None;
        while let Ok(UpdaterEvent::State(s)) = self.rx.try_recv() {
            latest = Some(s);
        }
        if let Some(s) = latest {
            self.state = s.clone();
            return Some(s);
        }
        None
    }

    pub fn check_for_updates(&mut self, settings: &AppSettings, wake_ctx: egui::Context) {
        if self.is_busy() {
            return;
        }
        self.state = UpdateState::Checking;
        let tx = self.tx.clone();
        let proxy = build_proxy_config(settings);
        let mode = self.install_mode;

        self.tokio_handle.spawn(async move {
            let res = check_latest_release(&proxy, mode).await;
            let next = match res {
                Ok(Some(info)) => UpdateState::Available(info),
                Ok(None) => UpdateState::UpToDate,
                Err(msg) => UpdateState::Error(msg),
            };
            let _ = tx.send(UpdaterEvent::State(next));
            wake_ctx.request_repaint();
        });
    }

    pub fn start_download(&mut self, info: ReleaseInfo, settings: &AppSettings, wake_ctx: egui::Context) {
        if self.is_busy() {
            return;
        }
        self.state = UpdateState::Downloading {
            received: 0,
            total: None,
        };
        let tx = self.tx.clone();
        let proxy = build_proxy_config(settings);

        self.tokio_handle.spawn(async move {
            let res = download_and_verify(&info, &proxy, &tx, &wake_ctx).await;
            let next = match res {
                Ok(path) => UpdateState::ReadyToApply {
                    info,
                    artifact_path: path,
                },
                Err(msg) => UpdateState::Error(msg),
            };
            let _ = tx.send(UpdaterEvent::State(next));
            wake_ctx.request_repaint();
        });
    }
}

pub fn old_exe_path(exe: &Path) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    exe.with_file_name(name)
}

pub fn staged_exe_path(exe: &Path) -> PathBuf {
    exe.with_file_name(".windm.new")
}

pub fn open_releases_page() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", RELEASES_PAGE_URL])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(RELEASES_PAGE_URL).spawn();
    }
}

fn build_proxy_config(settings: &AppSettings) -> ProxyConfig {
    match settings.proxy_mode {
        ProxyMode::System => {
            if let Some(sys) = resolve_system_proxy() {
                ProxyConfig {
                    mode: ProxyMode::Http,
                    host: sys.host,
                    port: sys.port,
                    user: String::new(),
                    pass: String::new(),
                    bypass: sys.bypass,
                }
            } else {
                ProxyConfig::from_settings(ProxyMode::None, "", "", "", "")
            }
        }
        mode => ProxyConfig::from_settings(
            mode,
            &settings.proxy_host,
            &settings.proxy_port,
            &settings.proxy_user,
            &settings.proxy_pass,
        ),
    }
}

fn github_headers(accept: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let ua = format!("WinDM/{CURRENT_VERSION} (+https://github.com/{REPO_SLUG})");
    if let Ok(v) = HeaderValue::from_str(&ua) {
        headers.insert(http::header::USER_AGENT, v);
    }
    if let Ok(v) = HeaderValue::from_str(accept) {
        headers.insert(http::header::ACCEPT, v);
    }
    if let Ok(token) = std::env::var("WINDM_GITHUB_TOKEN") {
        let trimmed = token.trim();
        if !trimmed.is_empty()
            && let Ok(v) = HeaderValue::from_str(&format!("Bearer {trimmed}"))
        {
            headers.insert(http::header::AUTHORIZATION, v);
        }
    }
    headers
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

async fn check_latest_release(proxy: &ProxyConfig, mode: InstallMode) -> Result<Option<ReleaseInfo>, String> {
    let headers = github_headers("application/vnd.github+json");
    let (status, body) = fetch_http_bytes_with_headers(LATEST_API_URL, &headers, proxy, 2 * 1024 * 1024, 15).await?;

    if status == 404 || status == 401 {
        return Err("HTTP 404/401: repository may be private or no release published yet.".to_string());
    }
    if status == 403 {
        return Err("HTTP 403: GitHub API rate limit exceeded. Try again later.".to_string());
    }
    if !(200..300).contains(&status) {
        return Err(format!("GitHub API returned HTTP {status}"));
    }

    let rel: GhRelease =
        serde_json::from_slice(&body).map_err(|e| format!("Failed to parse GitHub release JSON: {e}"))?;
    let latest_ver = rel.tag_name.trim_start_matches(['v', 'V']).trim().to_string();

    if !is_newer_version(&latest_ver, CURRENT_VERSION) {
        return Ok(None);
    }

    let checksums_url = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|a| a.browser_download_url.clone());

    let asset = match mode {
        InstallMode::Installer => rel
            .assets
            .iter()
            .find(|a| a.name.contains("Setup") && a.name.ends_with(".exe")),
        InstallMode::Portable => rel
            .assets
            .iter()
            .find(|a| a.name.contains("portable") && a.name.ends_with(".zip")),
    };

    let Some(asset) = asset else {
        return Err(format!(
            "Release {} does not contain a matching Windows asset.",
            rel.tag_name
        ));
    };

    Ok(Some(ReleaseInfo {
        version: latest_ver,
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        checksums_url,
        mode,
    }))
}

async fn download_and_verify(
    info: &ReleaseInfo,
    proxy: &ProxyConfig,
    tx: &mpsc::UnboundedSender<UpdaterEvent>,
    wake_ctx: &egui::Context,
) -> Result<PathBuf, String> {
    let staging_dir = std::env::temp_dir().join(format!("windm-update-{}", info.version));
    let _ = tokio::fs::remove_dir_all(&staging_dir).await;
    tokio::fs::create_dir_all(&staging_dir)
        .await
        .map_err(|e| format!("Failed to create staging dir: {e}"))?;

    let artifact_path = staging_dir.join(&info.asset_name);
    let headers = github_headers("application/octet-stream");
    let mut last_notify = std::time::Instant::now();

    download_http_to_file_with_progress(&info.asset_url, &headers, proxy, &artifact_path, |received, total| {
        let should_send = received == 0
            || total.is_some_and(|t| received >= t)
            || last_notify.elapsed() >= std::time::Duration::from_millis(120);
        if should_send {
            last_notify = std::time::Instant::now();
            let _ = tx.send(UpdaterEvent::State(UpdateState::Downloading { received, total }));
            wake_ctx.request_repaint();
        }
    })
    .await?;

    let _ = tx.send(UpdaterEvent::State(UpdateState::Verifying));
    wake_ctx.request_repaint();

    if let Some(sums_url) = &info.checksums_url {
        let sums_headers = github_headers("text/plain");
        let (status, bytes) = fetch_http_bytes_with_headers(sums_url, &sums_headers, proxy, 512 * 1024, 20).await?;
        if !(200..300).contains(&status) {
            return Err(format!("Failed to download SHA256SUMS.txt (HTTP {status})"));
        }
        let sums_text = String::from_utf8_lossy(&bytes);
        let expected = parse_sha256sums(&sums_text, &info.asset_name)
            .ok_or_else(|| format!("SHA-256 entry for {} not found in SHA256SUMS.txt", info.asset_name))?;
        let actual = sha256_file_hex(&artifact_path)?;
        if !actual.eq_ignore_ascii_case(&expected) {
            let _ = tokio::fs::remove_file(&artifact_path).await;
            return Err(format!("SHA-256 mismatch! Expected {expected}, got {actual}"));
        }
    }

    Ok(artifact_path)
}

fn sha256_file_hex(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("Failed to read file: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Apply the verified update artifact and launch the new version.
/// Caller should pause tasks, flush SQLite, and exit immediately upon `Ok(())`.
pub fn apply_update_and_spawn(info: &ReleaseInfo, artifact_path: &Path) -> Result<(), String> {
    match info.mode {
        InstallMode::Installer => {
            Command::new(artifact_path)
                .args([
                    "/VERYSILENT",
                    "/SUPPRESSMSGBOXES",
                    "/NORESTART",
                    "/SP-",
                    "/CLOSEAPPLICATIONS",
                    "/RESTARTAPPLICATIONS",
                ])
                .spawn()
                .map_err(|e| format!("Failed to launch installer: {e}"))?;
            Ok(())
        }
        InstallMode::Portable => {
            let current_exe = std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {e}"))?;
            let exe_dir = current_exe
                .parent()
                .ok_or_else(|| "Current executable has no parent directory".to_string())?;

            let extract_dir = artifact_path
                .parent()
                .ok_or_else(|| "Update artifact has no parent directory".to_string())?
                .join("extracted");
            let _ = std::fs::remove_dir_all(&extract_dir);
            std::fs::create_dir_all(&extract_dir).map_err(|e| format!("Failed to create extract dir: {e}"))?;

            extract_zip(artifact_path, &extract_dir)?;

            let extracted_exe = extract_dir.join("windm.exe");
            if !extracted_exe.exists() {
                return Err("windm.exe not found inside update archive".to_string());
            }

            let staged = staged_exe_path(&current_exe);
            let old = old_exe_path(&current_exe);

            // Stage in the same directory so the rename is atomic and same-volume.
            std::fs::copy(&extracted_exe, &staged)
                .map_err(|e| format!("No write permission in {} ({e})", exe_dir.display()))?;

            if old.exists() {
                let _ = std::fs::remove_file(&old);
            }
            if let Err(e) = std::fs::rename(&current_exe, &old) {
                let _ = std::fs::remove_file(&staged);
                return Err(format!("Failed to rename running executable: {e}"));
            }
            if let Err(e) = std::fs::rename(&staged, &current_exe) {
                // Roll back so the user is never left without windm.exe.
                let _ = std::fs::rename(&old, &current_exe);
                return Err(format!("Failed to place updated executable: {e}"));
            }

            let pid = std::process::id().to_string();
            Command::new(&current_exe)
                .args(["--wait-pid", &pid, "--cleanup-old"])
                .spawn()
                .map_err(|e| format!("Failed to restart WinDM: {e}"))?;
            Ok(())
        }
    }
}

fn extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let status = Command::new("tar.exe")
            .args(["-xf", &zip_path.to_string_lossy(), "-C", &dest_dir.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if status.is_ok_and(|s| s.success()) {
            return Ok(());
        }

        let ps_cmd = format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            zip_path.to_string_lossy().replace('\'', "''"),
            dest_dir.to_string_lossy().replace('\'', "''"),
        );
        let fallback = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &ps_cmd])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Failed to extract update zip: {e}"))?;
        if !fallback.success() {
            return Err("Failed to extract update zip archive".to_string());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let status = Command::new("unzip")
            .args(["-o", &zip_path.to_string_lossy(), "-d", &dest_dir.to_string_lossy()])
            .status()
            .map_err(|e| format!("Failed to extract update zip: {e}"))?;
        if !status.success() {
            return Err("unzip failed".to_string());
        }
        Ok(())
    }
}

/// Compare simple SemVer `major.minor.patch` strings (ignores optional `v` prefix and prerelease suffix).
pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let clean = s
            .trim()
            .trim_start_matches(['v', 'V'])
            .split(['-', '+'])
            .next()
            .unwrap_or("");
        let mut it = clean.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
    };
    parse(latest) > parse(current)
}

/// Parse standard `sha256sum` lines (`<hash>  <filename>`) and return the hash for `asset_name`.
pub fn parse_sha256sums(content: &str, asset_name: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name.eq_ignore_ascii_case(asset_name) && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_newer_version() {
        assert!(is_newer_version("0.2.0", "0.1.0"));
        assert!(is_newer_version("v1.0.0", "0.9.9"));
        assert!(is_newer_version("0.1.1", "0.1.0"));
        assert!(!is_newer_version("0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.0.9", "0.1.0"));
        assert!(!is_newer_version("v0.1.0-beta.1", "0.1.0"));
    }

    #[test]
    fn test_parse_sha256sums() {
        let sums = "\u{feff}aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  WinDM-0.2.0-windows-x64-portable.zip\n\
                    bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb *WinDM-Setup-0.2.0-windows-x64.exe\n";
        assert_eq!(
            parse_sha256sums(sums, "WinDM-0.2.0-windows-x64-portable.zip").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(
            parse_sha256sums(sums, "WinDM-Setup-0.2.0-windows-x64.exe").as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
        assert!(parse_sha256sums(sums, "missing.zip").is_none());
    }
}
