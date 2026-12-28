//! Native WinHTTP release update fetcher, local cache store, and HTTPS browser launcher.

use crate::fileio::{read_json, write_json, MESSAGE_LIMIT};
use crate::paths;
use crate::strings::to_wide;
use rutova_core::build;
use rutova_core::updates::{
    is_newer, is_own_release_file, parse_release_manifest, should_check, UpdateInfo, UpdateState,
    APP_CHECK_SECS, CHECK_INTERVAL_SECS, MAX_SETUP_BYTES,
};
use rutova_core::{Error, Result};
use std::ffi::c_void;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const MAX_MANIFEST_BYTES: usize = 512 * 1024;
const DEFAULT_TIMEOUT_MS: u32 = 5_000;

struct WinHttpHandle(*mut c_void);

impl WinHttpHandle {
    fn wrap(raw: *mut c_void, context: &str) -> Result<Self> {
        if raw.is_null() {
            Err(Error::new(context))
        } else {
            Ok(Self(raw))
        }
    }

    fn get(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedEndpoint {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_endpoint(url: &str, allow_local_http: bool) -> Result<ParsedEndpoint> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_control) {
        return Err(Error::new("invalid update URL"));
    }
    let (secure, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(Error::new("unsupported update URL scheme"));
    };

    let slash_idx = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..slash_idx];
    let path_part = &rest[slash_idx..];
    let path = if path_part.is_empty() {
        "/".to_string()
    } else if path_part.starts_with('/') {
        path_part.to_string()
    } else {
        format!("/{path_part}")
    };

    if authority.is_empty() || authority.contains('@') {
        return Err(Error::new("invalid update host"));
    }
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p
            .parse::<u16>()
            .map_err(|_| Error::new("invalid update port"))?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), if secure { 443 } else { 80 })
    };

    if host.is_empty() {
        return Err(Error::new("empty update host"));
    }
    if !secure {
        let local = host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost");
        if !(allow_local_http && local) {
            return Err(Error::new("non-HTTPS update URL rejected"));
        }
    } else if !build::safe_link(trimmed) {
        return Err(Error::new("unsafe HTTPS update URL"));
    }

    Ok(ParsedEndpoint {
        secure,
        host,
        port,
        path,
    })
}

pub fn resolve_endpoint() -> (String, bool) {
    if let Ok(overridden) = std::env::var("RUTOVA_UPDATE_URL") {
        let trimmed = overridden.trim();
        if !trimmed.is_empty() {
            return (trimmed.to_string(), true);
        }
    }
    (build::UPDATE_URL.to_string(), false)
}

pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn fetch_manifest(url: &str, allow_local_http: bool, timeout_ms: u32) -> Result<String> {
    let body = fetch(url, allow_local_http, timeout_ms, MAX_MANIFEST_BYTES, &mut |_| true)?;
    String::from_utf8(body).map_err(|_| Error::new("invalid UTF-8 update payload"))
}

/// `heard` gets the size so far and stops the download by answering false.
fn fetch(
    url: &str,
    allow_local_http: bool,
    timeout_ms: u32,
    limit: usize,
    heard: &mut dyn FnMut(usize) -> bool,
) -> Result<Vec<u8>> {
    let ep = parse_endpoint(url, allow_local_http)?;
    let agent = to_wide(&format!("Rutova/{}", build::VERSION));
    let host_w = to_wide(&ep.host);
    let verb_w = to_wide("GET");
    let path_w = to_wide(&ep.path);
    let headers_w = to_wide("Accept: application/json, application/octet-stream\r\n");

    let session = WinHttpHandle::wrap(
        unsafe {
            WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        },
        "WinHttpOpen",
    )?;

    let to = i32::try_from(timeout_ms).unwrap_or(5_000);
    unsafe {
        let _ = WinHttpSetTimeouts(session.get(), to, to, to, to);
    }

    let connect = WinHttpHandle::wrap(
        unsafe { WinHttpConnect(session.get(), PCWSTR(host_w.as_ptr()), ep.port, 0) },
        "WinHttpConnect",
    )?;

    let flags = if ep.secure {
        WINHTTP_FLAG_SECURE
    } else {
        Default::default()
    };
    let request = WinHttpHandle::wrap(
        unsafe {
            WinHttpOpenRequest(
                connect.get(),
                PCWSTR(verb_w.as_ptr()),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                flags,
            )
        },
        "WinHttpOpenRequest",
    )?;

    unsafe {
        WinHttpSendRequest(
            request.get(),
            Some(&headers_w[..headers_w.len() - 1]),
            None,
            0,
            0,
            0,
        )
        .map_err(|_| Error::new("WinHttpSendRequest"))?;
        WinHttpReceiveResponse(request.get(), std::ptr::null_mut())
            .map_err(|_| Error::new("WinHttpReceiveResponse"))?;
    }

    let mut status_code: u32 = 0;
    let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
    let mut header_index: u32 = 0;
    unsafe {
        WinHttpQueryHeaders(
            request.get(),
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast::<c_void>()),
            &mut status_len,
            &mut header_index,
        )
        .map_err(|_| Error::new("WinHttpQueryHeaders status"))?;
    }
    if status_code != 200 {
        return Err(Error::new(format!("HTTP {status_code}")));
    }

    let mut body = Vec::with_capacity(4096);
    let mut chunk = vec![0u8; 32 * 1024];
    loop {
        let mut read: u32 = 0;
        unsafe {
            WinHttpReadData(
                request.get(),
                chunk.as_mut_ptr().cast::<c_void>(),
                chunk.len() as u32,
                &mut read,
            )
            .map_err(|_| Error::new("WinHttpReadData"))?;
        }
        if read == 0 {
            break;
        }
        if body.len() + read as usize > limit {
            return Err(Error::new("the answer is too large"));
        }
        body.extend_from_slice(&chunk[..read as usize]);
        if !heard(body.len()) {
            return Err(Error::new("stopped"));
        }
    }
    Ok(body)
}

pub fn load_state() -> UpdateState {
    let Ok(dir) = paths::data_directory() else {
        return UpdateState::default();
    };
    let path = dir.join("update-state.json");
    match read_json(&path, MESSAGE_LIMIT) {
        Ok(doc) => UpdateState::from_json(&doc),
        Err(_) => UpdateState::default(),
    }
}

pub fn save_state(state: &UpdateState) {
    if let Ok(dir) = paths::data_directory() {
        let _ = write_json(&dir.join("update-state.json"), &state.to_json());
    }
}

pub fn check_in_background() -> Option<UpdateInfo> {
    check_for_update(CHECK_INTERVAL_SECS)
}

pub fn check_from_app() -> Option<UpdateInfo> {
    check_for_update(APP_CHECK_SECS)
}

pub fn check_for_update(every: u64) -> Option<UpdateInfo> {
    let (endpoint, is_override) = resolve_endpoint();
    let now = current_unix_secs();
    let mut state = load_state();
    if !should_check(&state, now, if is_override { 0 } else { every }) {
        return state
            .available
            .clone()
            .filter(|info| is_newer(build::VERSION, &info.version));
    }

    match ask(&endpoint, is_override) {
        Ok(found) => {
            state.last_checked_unix = now;
            state.available = found;
            save_state(&state);
            state.available
        }
        Err(_) => state
            .available
            .filter(|info| is_newer(build::VERSION, &info.version)),
    }
}

/// Asks once for the newest version.
fn ask(endpoint: &str, is_override: bool) -> Result<Option<UpdateInfo>> {
    let raw = fetch_manifest(endpoint, is_override, DEFAULT_TIMEOUT_MS)?;
    let newest = parse_release_manifest(&raw).ok_or_else(|| Error::new("no version in the answer"))?;
    Ok(Some(newest).filter(|info| is_newer(build::VERSION, &info.version)))
}

/// What the update button does.
pub fn check_now() -> Result<Option<UpdateInfo>> {
    let (endpoint, is_override) = resolve_endpoint();
    let found = ask(&endpoint, is_override)?;
    save_state(&UpdateState {
        last_checked_unix: current_unix_secs(),
        available: found.clone(),
        ..load_state()
    });
    Ok(found)
}

// Installing an update

fn sha256_hex(bytes: &[u8]) -> Result<String> {
    let mut out = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut out) };
    if status.is_err() {
        return Err(Error::new("could not check the update"));
    }
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}

fn updates_folder() -> Result<PathBuf> {
    Ok(paths::data_directory()?.join("Updates"))
}

/// Removes installers that have done their work.
pub fn clear_downloads() {
    let Some(files) = updates_folder().ok().and_then(|dir| std::fs::read_dir(dir).ok()) else {
        return;
    };
    for file in files.flatten() {
        if file.file_name().to_string_lossy().starts_with("Rutova-Setup-") {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// Downloads the installer of `info` and checks it. `percent` hears how far it is.
pub fn download_setup(info: &UpdateInfo, stop: &AtomicBool, percent: &dyn Fn(u32)) -> Result<PathBuf> {
    // A release can be seen a moment before its installer is there.
    let fresh = if info.setup.is_none() { check_now()? } else { None };
    let info = fresh.as_ref().unwrap_or(info);
    let setup = info
        .setup
        .as_ref()
        .ok_or_else(|| Error::new("The installer is not there yet. Try again later."))?;
    let local_test = cfg!(debug_assertions) && resolve_endpoint().1;
    if !local_test && !is_own_release_file(&setup.url, build::UPDATE_URL) {
        return Err(Error::new("The installer is not from Rutova."));
    }
    if setup.size > MAX_SETUP_BYTES {
        return Err(Error::new("The installer is too large."));
    }
    let mut last = u32::MAX;
    let bytes = fetch(&setup.url, local_test, 20_000, setup.size as usize, &mut |got| {
        let now = (got as u64 * 100 / setup.size.max(1)) as u32;
        if now != last {
            last = now;
            percent(now);
        }
        !stop.load(Ordering::Relaxed)
    })
    .map_err(|_| Error::new("The download stopped. Check your connection."))?;
    if bytes.len() as u64 != setup.size || sha256_hex(&bytes)? != setup.sha256 {
        return Err(Error::new("The download was damaged. Try again."));
    }
    let dir = updates_folder()?;
    std::fs::create_dir_all(&dir).map_err(|_| Error::new("The update could not be saved."))?;
    clear_downloads();
    let path = dir.join(format!("Rutova-Setup-{}.exe", info.version));
    std::fs::write(&path, &bytes).map_err(|_| Error::new("The update could not be saved."))?;
    run_setup(&path, &setup.sha256)?;
    Ok(path)
}

/// Checks the saved file once more and starts it while nothing else can change it.
fn run_setup(path: &Path, sha256: &str) -> Result<()> {
    const SHARE_READ: u32 = 1;
    let failed = |_| Error::new("Windows did not let the update start.");
    let mut held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(path)
        .map_err(failed)?;
    let mut bytes = Vec::new();
    held.read_to_end(&mut bytes).map_err(failed)?;
    if sha256_hex(&bytes)? != sha256 {
        return Err(Error::new("The download was damaged. Try again."));
    }
    std::process::Command::new(path).arg("--update").spawn().map_err(failed)?;
    Ok(())
}

pub fn open_https_url(hwnd: Option<HWND>, url: &str) -> bool {
    let cleaned = rutova_core::updates::sanitize_release_url(url, "");
    if !build::safe_link(&cleaned) {
        return false;
    }
    let op = to_wide("open");
    let target = to_wide(&cleaned);
    let res = unsafe {
        ShellExecuteW(
            hwnd,
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    res.0 as isize > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fingerprint_of_a_file_is_right() {
        assert_eq!(
            sha256_hex(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_changed_installer_never_starts() {
        let path = std::env::temp_dir().join(format!("Rutova-Setup-test-{}.exe", std::process::id()));
        std::fs::write(&path, b"not the installer").unwrap();
        let answer = run_setup(&path, &"0".repeat(64));
        let _ = std::fs::remove_file(&path);
        assert!(answer.unwrap_err().to_string().contains("damaged"));
    }

    #[test]
    fn parse_endpoint_enforces_https_or_explicit_local_override() {
        let https = parse_endpoint("https://updates.example.com/latest.json?v=1", false).unwrap();
        assert!(https.secure);
        assert_eq!(https.host, "updates.example.com");
        assert_eq!(https.port, 443);
        assert_eq!(https.path, "/latest.json?v=1");

        assert!(parse_endpoint("http://127.0.0.1:8080/latest.json", false).is_err());
        let local = parse_endpoint("http://127.0.0.1:8080/latest.json", true).unwrap();
        assert!(!local.secure);
        assert_eq!(local.host, "127.0.0.1");
        assert_eq!(local.port, 8080);
        assert_eq!(local.path, "/latest.json");

        assert!(parse_endpoint("http://example.com/latest.json", true).is_err());
        assert!(parse_endpoint("https://192.168.1.10/latest.json", false).is_err());
    }
}
