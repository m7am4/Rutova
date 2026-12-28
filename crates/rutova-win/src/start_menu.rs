//! Windows 11 Start Menu Customizer via in-process XAML Diagnostics TAP (`Rutova.TaskbarTap.dll` started with `"start|<map>|<event>"`).

use crate::session::windows_build;
use crate::strings::to_wide;
use crate::taskbar::{
    invoke_initialize_xaml_diagnostics, is_policy_block_hr, is_transient_xaml_attach_result,
    resolve_tap_dll_path, TapStatus,
};
use rutova_core::start_menu::{start_menu_size_code, start_menu_style_code, StartMenuSettings};
use rutova_core::Json;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, DuplicateHandle, DUPLICATE_HANDLE_OPTIONS, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenAppContainerSid, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
    TOKEN_APPCONTAINER_INFORMATION, TOKEN_QUERY,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetCurrentProcessId, OpenEventW, OpenProcess,
    OpenProcessToken, QueryFullProcessImageNameW, SetEvent, TerminateProcess, EVENT_MODIFY_STATE,
    PROCESS_DUP_HANDLE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetForegroundWindow, GetWindowThreadProcessId,
};

const START_TAP_SHARED_MAGIC: u32 = 0x4C57_534D;
const START_TAP_SHARED_VERSION: u32 = 18;

const START_HOST: &str = "StartMenuExperienceHost.exe";
const SEARCH_HOST: &str = "SearchHost.exe";
const XAML_NOT_READY: HRESULT = HRESULT(-2147023728);

#[repr(C)]
struct StartTapSharedState {
    magic: u32,
    version: AtomicU32,
    seq: AtomicU32,
    enabled: AtomicU32,
    style: AtomicU32,
    opacity: AtomicU32,
    corner_radius: AtomicU32,
    size: AtomicU32,
    hide_recommended: AtomicU32,
    hide_all_apps: AtomicU32,
    hide_search: AtomicU32,
    hide_footer: AtomicU32,
    shutdown: AtomicU32,
    tap_attached: AtomicU32,
    styled_surfaces: AtomicU32,
    applied_seq: AtomicU32,
    last_hr: AtomicI32,
    runtime_pid: AtomicU32,
    vtc_calls: AtomicU32,
    vtc_apply_ok: AtomicU32,
    diag_advise_hr: AtomicI32,
    runtime_handle: AtomicU32,
    _reserved: [u32; 10],
}
const _: () = assert!(std::mem::size_of::<StartTapSharedState>() == 128);

#[derive(Clone, PartialEq, Eq)]
struct StartTapConfigParams {
    enabled: bool,
    style: u32,
    opacity: u32,
    corner_radius: u32,
    size: u32,
    hide_recommended: bool,
    hide_all_apps: bool,
    hide_search: bool,
    hide_footer: bool,
}

impl StartTapConfigParams {
    fn from_settings(s: &StartMenuSettings) -> Self {
        Self {
            enabled: s.enabled,
            style: start_menu_style_code(&s.style),
            opacity: u32::from(s.opacity.min(100)),
            corner_radius: u32::from(s.corner_radius.min(28)),
            size: start_menu_size_code(&s.size),
            hide_recommended: s.hide_recommended,
            hide_all_apps: s.hide_all_apps,
            hide_search: s.hide_search,
            hide_footer: s.hide_footer,
        }
    }

    /// The colours, edge and corners without the size and the hidden parts of Start.
    fn look_only(&self) -> Self {
        Self {
            size: start_menu_size_code("windows"),
            hide_recommended: false,
            hide_all_apps: false,
            hide_search: false,
            hide_footer: false,
            ..self.clone()
        }
    }

    /// True when `next` shows a Start section that `self` keeps hidden.
    fn reveals_section(&self, next: &Self) -> bool {
        (self.hide_recommended && !next.hide_recommended)
            || (self.hide_all_apps && !next.hide_all_apps)
            || (self.hide_search && !next.hide_search)
            || (self.hide_footer && !next.hide_footer)
    }
}

/// Start was styled by a Rutova process that is gone.
fn is_leftover_host(tap_attached: u32, styled_by: u32, own_pid: u32) -> bool {
    tap_attached != 0 && styled_by != own_pid
}

/// Process id of a program in the user's own session, or 0.
fn find_process(image: &str) -> u32 {
    unsafe {
        let mut own_session = 0u32;
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut own_session);
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return 0;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = 0u32;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                if name.eq_ignore_ascii_case(image) {
                    let mut sess = u32::MAX;
                    if ProcessIdToSessionId(entry.th32ProcessID, &mut sess).is_ok()
                        && sess == own_session
                    {
                        found = entry.th32ProcessID;
                        break;
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

fn is_search_host_image(path: &str) -> bool {
    path.rsplit(['\\', '/'])
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case(SEARCH_HOST))
}

fn is_search_process(pid: u32) -> bool {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let named = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
        .is_ok();
        let _ = CloseHandle(process);
        named && is_search_host_image(&String::from_utf16_lossy(&buffer[..length as usize]))
    }
}

/// Windows search runs in a sandbox with its own list of named objects.
fn sandbox_sid(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        let _ = CloseHandle(process);
        opened.ok()?;
        let mut buffer = [0u64; 16];
        let mut length = 0u32;
        let read = GetTokenInformation(
            token,
            TokenAppContainerSid,
            Some(buffer.as_mut_ptr().cast()),
            std::mem::size_of_val(&buffer) as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        read.ok()?;
        let sid = (*buffer.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>()).TokenAppContainer;
        if sid.0.is_null() {
            return None;
        }
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).ok()?;
        let sid = text.to_string().ok();
        windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            text.0.cast(),
        )));
        sid
    }
}

/// Where an object that the sandbox calls `Local\\name` lives for everyone else.
fn seen_from_outside(name: &str, sandbox: Option<&str>) -> String {
    match (sandbox, name.strip_prefix("Local\\")) {
        (Some(sid), Some(rest)) => format!("AppContainerNamedObjects\\{sid}\\{rest}"),
        _ => name.to_string(),
    }
}

/// Lets this one sandbox in, next to the user, and marks the object as low trust so that the sandbox may write to it.
fn sandbox_sddl(own: &str, sid: &str) -> String {
    format!("{}(A;;GA;;;{sid})S:(ML;;NW;;;LW)", own.trim_end_matches('\0'))
}

/// A handle to this process that works inside `pid` and only allows waiting for the end.
fn lend_own_handle(pid: u32) -> u32 {
    unsafe {
        let Ok(target) = OpenProcess(PROCESS_DUP_HANDLE, false, pid) else {
            return 0;
        };
        let mut lent = HANDLE::default();
        let done = DuplicateHandle(
            GetCurrentProcess(),
            GetCurrentProcess(),
            target,
            &mut lent,
            PROCESS_SYNCHRONIZE.0,
            false,
            DUPLICATE_HANDLE_OPTIONS(0),
        );
        let _ = CloseHandle(target);
        if done.is_ok() {
            lent.0 as usize as u32
        } else {
            0
        }
    }
}

/// Process id of Windows search while it is the window in front, or 0.
fn search_pid_in_front() -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
    }
    if pid != 0 && is_search_process(pid) {
        pid
    } else {
        0
    }
}

/// Only the Windows Start menu host may ever be restarted by the bridge.
fn is_start_host_image(path: &str) -> bool {
    path.rsplit(['\\', '/'])
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("StartMenuExperienceHost.exe"))
}

#[derive(Clone, Debug)]
struct StartTapTelemetry {
    status: TapStatus,
    styled_surfaces: u32,
    last_hr: i32,
    vtc_calls: u32,
    vtc_apply_ok: u32,
    diag_advise_hr: i32,
}

struct StartMenuTapBridge {
    map_handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    config_event: HANDLE,
    map_name: String,
    event_name: String,
    host_pid: u32,
    init_result: Arc<Mutex<Option<(HRESULT, Instant)>>>,
    init_in_flight: bool,
    init_active: Arc<AtomicBool>,
    dll_missing: bool,
    retry_count: u32,
    next_retry_at: Option<Instant>,
    last_snapshot_at: Option<Instant>,
    seq: u32,
    last_pushed: Option<StartTapConfigParams>,
    search_try: Arc<Mutex<Option<(u32, HRESULT)>>>,
}

impl StartMenuTapBridge {
    fn new() -> Self {
        Self {
            map_handle: HANDLE::default(),
            view: MEMORY_MAPPED_VIEW_ADDRESS::default(),
            config_event: HANDLE::default(),
            map_name: String::new(),
            event_name: String::new(),
            host_pid: 0,
            init_result: Arc::new(Mutex::new(None)),
            init_in_flight: false,
            init_active: Arc::new(AtomicBool::new(false)),
            dll_missing: false,
            retry_count: 0,
            next_retry_at: None,
            last_snapshot_at: None,
            seq: 1,
            last_pushed: None,
            search_try: Arc::new(Mutex::new(None)),
        }
    }

    fn reset_retries(&mut self) {
        self.retry_count = 0;
        self.next_retry_at = None;
        if !self.init_active.load(Ordering::Acquire) {
            self.init_in_flight = false;
            *self.init_result.lock().unwrap() = None;
        }
    }

    fn current_start_host_pid(&mut self) -> u32 {
        let cls = to_wide("Windows.UI.Core.CoreWindow");
        let title = to_wide("Start");
        let hwnd =
            unsafe { FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR(title.as_ptr())) }.unwrap_or_default();
        if !hwnd.0.is_null() {
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
            }
            if pid != 0 {
                return pid;
            }
        }
        if self
            .last_snapshot_at
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return self.host_pid;
        }
        self.last_snapshot_at = Some(Instant::now());
        find_process(START_HOST)
    }

    fn shared(&self) -> Option<&StartTapSharedState> {
        if self.view.Value.is_null() {
            None
        } else {
            let s = unsafe { &*(self.view.Value as *const StartTapSharedState) };
            if s.magic == START_TAP_SHARED_MAGIC
                && s.version.load(Ordering::Acquire) == START_TAP_SHARED_VERSION
            {
                Some(s)
            } else {
                None
            }
        }
    }

    fn ensure_mapping(&mut self, host_pid: u32) -> Option<(String, String, u32)> {
        let rt_pid = unsafe { GetCurrentProcessId() };
        if !self.view.Value.is_null()
            && !self.config_event.0.is_null()
            && !self.map_name.is_empty()
            && !self.event_name.is_empty()
            && self.host_pid == host_pid
        {
            return Some((self.map_name.clone(), self.event_name.clone(), rt_pid));
        }
        self.cleanup_ipc();
        let sandbox = sandbox_sid(host_pid);
        let sddl_wide = crate::ipc::local_identity().ok().map(|id| match &sandbox {
            Some(sid) => to_wide(&sandbox_sddl(&crate::strings::to_utf8_lossy(&id.sddl), sid)),
            None => id.sddl,
        });
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let mut sa = SECURITY_ATTRIBUTES::default();
        let sa_ptr = if let Some(ref sddl) = sddl_wide {
            if unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    PCWSTR(sddl.as_ptr()),
                    1,
                    &mut sd,
                    None,
                )
            }
            .is_ok()
            {
                sa.nLength = std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32;
                sa.lpSecurityDescriptor = sd.0;
                Some(&sa as *const SECURITY_ATTRIBUTES)
            } else {
                None
            }
        } else {
            None
        };

        let map_name = format!("Local\\RutovaStartTap-v{START_TAP_SHARED_VERSION}-{host_pid}");
        let event_name = format!("Local\\RutovaStartTapEvt-v{START_TAP_SHARED_VERSION}-{host_pid}");
        let map_w = to_wide(&seen_from_outside(&map_name, sandbox.as_deref()));
        let ev_w = to_wide(&seen_from_outside(&event_name, sandbox.as_deref()));

        let mapped = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                sa_ptr,
                PAGE_READWRITE,
                0,
                128,
                PCWSTR(map_w.as_ptr()),
            )
        };
        let already_exists =
            unsafe { windows::Win32::Foundation::GetLastError() }.0 == 183;
        let Ok(map_handle) = mapped else {
            if !sd.0.is_null() {
                unsafe {
                    windows::Win32::Foundation::LocalFree(Some(
                        windows::Win32::Foundation::HLOCAL(sd.0),
                    ));
                }
            }
            return None;
        };
        let view = unsafe { MapViewOfFile(map_handle, FILE_MAP_ALL_ACCESS, 0, 0, 128) };
        if view.Value.is_null() {
            unsafe {
                let _ = CloseHandle(map_handle);
            }
            if !sd.0.is_null() {
                unsafe {
                    windows::Win32::Foundation::LocalFree(Some(
                        windows::Win32::Foundation::HLOCAL(sd.0),
                    ));
                }
            }
            return None;
        }
        unsafe {
            let st = &*(view.Value as *const StartTapSharedState);
            let valid_existing = already_exists
                && st.magic == START_TAP_SHARED_MAGIC
                && st.version.load(Ordering::Acquire) == START_TAP_SHARED_VERSION;
            if valid_existing {
                self.seq = st.seq.load(Ordering::Acquire).max(1);
            } else {
                std::ptr::write_bytes(view.Value as *mut u8, 0, 128);
                std::ptr::write(view.Value as *mut u32, START_TAP_SHARED_MAGIC);
                st.version.store(START_TAP_SHARED_VERSION, Ordering::Release);
                self.seq = 1;
            }
            if sandbox.is_some() {
                st.runtime_handle
                    .store(lend_own_handle(host_pid), Ordering::Release);
            }
        }

        let created_ev = unsafe { CreateEventW(sa_ptr, false, false, PCWSTR(ev_w.as_ptr())) };
        if !sd.0.is_null() {
            unsafe {
                windows::Win32::Foundation::LocalFree(Some(
                    windows::Win32::Foundation::HLOCAL(sd.0),
                ));
            }
        }
        let Ok(config_event) = created_ev else {
            unsafe {
                let _ = UnmapViewOfFile(view);
                let _ = CloseHandle(map_handle);
            }
            return None;
        };
        self.map_handle = map_handle;
        self.view = view;
        self.config_event = config_event;
        self.map_name = map_name.clone();
        self.event_name = event_name.clone();
        self.host_pid = host_pid;
        Some((map_name, event_name, rt_pid))
    }

    fn sync(&mut self, enable_tap: bool, cfg: &StartTapConfigParams, force: bool) {
        if windows_build() < 22000 {
            return;
        }
        if !enable_tap {
            self.restore_only(0);
            return;
        }
        let host_pid = self.current_start_host_pid();
        if host_pid == 0 {
            self.host_pid = 0;
            return;
        }
        let Some(dll_path) = resolve_tap_dll_path() else {
            self.dll_missing = true;
            return;
        };
        self.dll_missing = false;
        if self.host_pid == host_pid
            && self
                .last_pushed
                .as_ref()
                .is_some_and(|old| old.reveals_section(cfg))
            && self.is_styling_host()
        {
            self.restore_only(150);
            self.restart_host();
            return;
        }
        if self.host_pid != host_pid {
            self.host_pid = host_pid;
            self.reset_retries();
            self.cleanup_ipc();
        }
        let Some((map_name, event_name, rt_pid)) = self.ensure_mapping(host_pid) else {
            return;
        };
        if self.last_pushed.is_none()
            && self.shared().is_some_and(|s| {
                is_leftover_host(
                    s.tap_attached.load(Ordering::Acquire),
                    s.runtime_pid.load(Ordering::Acquire),
                    rt_pid,
                )
            })
        {
            self.restart_host();
            return;
        }
        let already_attached = self
            .shared()
            .is_some_and(|s| s.tap_attached.load(Ordering::Acquire) != 0);
        if force || self.last_pushed.as_ref() != Some(cfg) || !already_attached {
            self.push(cfg, rt_pid);
        }
        if already_attached {
            self.init_in_flight = false;
            self.retry_count = 0;
            self.next_retry_at = None;
            return;
        }
        let vtc_active = self
            .shared()
            .is_some_and(|s| s.vtc_calls.load(Ordering::Acquire) > 0);
        let completed = *self.init_result.lock().unwrap();
        if self.init_in_flight {
            if let Some((hr, completed_at)) = completed {
                self.init_in_flight = false;
                if !(hr.is_ok() && vtc_active)
                    && !is_policy_block_hr(hr)
                    && is_transient_xaml_attach_result(hr, completed_at)
                    && self.retry_count < 90
                {
                    let backoff = Duration::from_millis(if self.retry_count < 30 {
                        20
                    } else if self.retry_count < 60 {
                        100
                    } else {
                        250
                    });
                    self.next_retry_at = Some(completed_at + backoff);
                } else {
                    self.next_retry_at = None;
                }
            } else {
                return;
            }
        }
        let pending_retry = *self.init_result.lock().unwrap();
        if let Some((hr, completed_at)) = pending_retry {
            if hr.is_ok() && vtc_active {
                self.next_retry_at = None;
                return;
            }
            if !is_policy_block_hr(hr)
                && is_transient_xaml_attach_result(hr, completed_at)
                && self.retry_count < 90
            {
                let backoff = Duration::from_millis(if self.retry_count < 30 {
                    20
                } else if self.retry_count < 60 {
                    100
                } else {
                    250
                });
                if completed_at.elapsed() >= backoff {
                    self.retry_count += 1;
                    *self.init_result.lock().unwrap() = None;
                    self.next_retry_at = None;
                } else {
                    self.next_retry_at = Some(completed_at + backoff);
                }
            }
        }
        if !self.init_in_flight
            && !self.init_active.load(Ordering::Acquire)
            && self.init_result.lock().unwrap().is_none()
        {
            self.init_in_flight = true;
            self.next_retry_at = None;
            let max_endpoints = if self.retry_count < 20 {
                64
            } else if self.retry_count < 45 {
                256
            } else {
                2000
            };
            let init_data = format!("start|{map_name}|{event_name}");
            let slot = Arc::clone(&self.init_result);
            let active_flag = Arc::clone(&self.init_active);
            active_flag.store(true, Ordering::Release);
            if std::thread::Builder::new()
                .name("rutova-start-tap-attach".into())
                .spawn(move || {
                    struct ClearOnDrop(Arc<AtomicBool>);
                    impl Drop for ClearOnDrop {
                        fn drop(&mut self) {
                            self.0.store(false, Ordering::Release);
                        }
                    }
                    let _clear_active = ClearOnDrop(active_flag);
                    shutdown_legacy_start_taps(host_pid);
                    let hr = invoke_initialize_xaml_diagnostics(
                        host_pid,
                        &dll_path,
                        &init_data,
                        max_endpoints,
                    );
                    *slot.lock().unwrap() = Some((hr, Instant::now()));
                })
                .is_err()
            {
                self.init_active.store(false, Ordering::Release);
                self.init_in_flight = false;
            }
        }
    }

    /// Hands new settings to the loaded part and wakes it.
    fn push(&mut self, cfg: &StartTapConfigParams, rt_pid: u32) {
        let next_seq = self.seq.wrapping_add(1).max(1);
        self.seq = next_seq;
        if let Some(s) = self.shared() {
            s.shutdown.store(0, Ordering::Release);
            s.runtime_pid.store(rt_pid, Ordering::Release);
            s.enabled.store(u32::from(cfg.enabled), Ordering::Release);
            s.style.store(cfg.style, Ordering::Release);
            s.opacity.store(cfg.opacity, Ordering::Release);
            s.corner_radius.store(cfg.corner_radius, Ordering::Release);
            s.size.store(cfg.size, Ordering::Release);
            s.hide_recommended
                .store(u32::from(cfg.hide_recommended), Ordering::Release);
            s.hide_all_apps
                .store(u32::from(cfg.hide_all_apps), Ordering::Release);
            s.hide_search
                .store(u32::from(cfg.hide_search), Ordering::Release);
            s.hide_footer
                .store(u32::from(cfg.hide_footer), Ordering::Release);
            s.seq.store(next_seq, Ordering::Release);
            if !self.config_event.0.is_null() {
                unsafe {
                    let _ = SetEvent(self.config_event);
                }
            }
            self.last_pushed = Some(cfg.clone());
        }
    }

    /// Windows search is a program of its own that shows up in the place of Start, so it gets the same look.
    fn sync_search(&mut self, cfg: &StartTapConfigParams, force: bool) {
        if windows_build() < 22000 {
            return;
        }
        let in_front = search_pid_in_front();
        let pid = if in_front != 0 {
            in_front
        } else if self.host_pid != 0 {
            self.host_pid
        } else if self
            .last_snapshot_at
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            0
        } else {
            self.last_snapshot_at = Some(Instant::now());
            find_process(SEARCH_HOST)
        };
        if pid == 0 {
            return;
        }
        let Some((map_name, event_name, rt_pid)) = self.ensure_mapping(pid) else {
            return;
        };
        let attached = self
            .shared()
            .is_some_and(|s| s.tap_attached.load(Ordering::Acquire) != 0);
        if force || !attached || self.last_pushed.as_ref() != Some(cfg) {
            self.push(cfg, rt_pid);
        }
        if attached || self.init_active.load(Ordering::Acquire) {
            return;
        }
        let last_try = *self.search_try.lock().unwrap();
        if last_try.is_some_and(|(tried, hr)| {
            tried == pid && (in_front == 0 || is_policy_block_hr(hr))
        }) || !is_search_process(pid)
        {
            return;
        }
        let Some(dll_path) = resolve_tap_dll_path() else {
            self.dll_missing = true;
            return;
        };
        let init_data = format!("start|{map_name}|{event_name}");
        let slot = Arc::clone(&self.search_try);
        let active_flag = Arc::clone(&self.init_active);
        active_flag.store(true, Ordering::Release);
        let started = std::thread::Builder::new()
            .name("rutova-search-attach".into())
            .spawn(move || {
                shutdown_legacy_start_taps(pid);
                let mut hr = XAML_NOT_READY;
                for round in 0..20 {
                    hr = invoke_initialize_xaml_diagnostics(pid, &dll_path, &init_data, 64);
                    if hr.is_ok() {
                        std::thread::sleep(Duration::from_millis(2500));
                        break;
                    }
                    let open = search_pid_in_front() == pid;
                    if is_policy_block_hr(hr) || (round >= 2 && !open) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(300));
                }
                *slot.lock().unwrap() = Some((pid, hr));
                active_flag.store(false, Ordering::Release);
            });
        if started.is_err() {
            self.init_active.store(false, Ordering::Release);
        }
    }

    fn restore_only(&mut self, wait_ms: u64) {
        self.last_pushed = None;
        let next_seq = self.seq.wrapping_add(1).max(1);
        self.seq = next_seq;
        if let Some(s) = self.shared() {
            s.enabled.store(0, Ordering::Release);
            s.hide_recommended.store(0, Ordering::Release);
            s.hide_all_apps.store(0, Ordering::Release);
            s.hide_search.store(0, Ordering::Release);
            s.hide_footer.store(0, Ordering::Release);
            s.seq.store(next_seq, Ordering::Release);
            if !self.config_event.0.is_null() {
                unsafe {
                    let _ = SetEvent(self.config_event);
                }
            }
            if wait_ms > 0 && s.tap_attached.load(Ordering::Acquire) != 0 {
                let deadline = Instant::now() + Duration::from_millis(wait_ms);
                while s.applied_seq.load(Ordering::Acquire) < next_seq
                    && s.tap_attached.load(Ordering::Acquire) != 0
                    && Instant::now() < deadline
                {
                    std::thread::sleep(Duration::from_millis(8));
                }
            }
        }
    }

    /// The helper is loaded in the current Start process and has styling switched on.
    fn is_styling_host(&self) -> bool {
        self.shared().is_some_and(|s| {
            s.tap_attached.load(Ordering::Acquire) != 0 && s.enabled.load(Ordering::Acquire) != 0
        })
    }

    /// Ends the Start menu host so Windows starts a clean one.
    fn restart_host(&mut self) {
        let pid = self.host_pid;
        self.cleanup_ipc();
        self.host_pid = 0;
        self.last_snapshot_at = None;
        self.reset_retries();
        if pid == 0 {
            return;
        }
        unsafe {
            let Ok(process) = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
                false,
                pid,
            ) else {
                return;
            };
            let mut buffer = [0u16; 1024];
            let mut length = buffer.len() as u32;
            let verified = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut length,
            )
            .is_ok()
                && is_start_host_image(&String::from_utf16_lossy(&buffer[..length as usize]));
            if verified {
                let _ = TerminateProcess(process, 0);
            }
            let _ = CloseHandle(process);
        }
    }

    fn cleanup_ipc(&mut self) {
        self.last_pushed = None;
        if !self.config_event.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.config_event);
            }
            self.config_event = HANDLE::default();
        }
        if !self.view.Value.is_null() {
            unsafe {
                let _ = UnmapViewOfFile(self.view);
            }
            self.view = MEMORY_MAPPED_VIEW_ADDRESS::default();
        }
        if !self.map_handle.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.map_handle);
            }
            self.map_handle = HANDLE::default();
        }
        self.map_name.clear();
        self.event_name.clear();
    }

    fn telemetry(&self, enable_tap: bool) -> StartTapTelemetry {
        let mut out = StartTapTelemetry {
            status: TapStatus::Disabled,
            styled_surfaces: 0,
            last_hr: 0,
            vtc_calls: 0,
            vtc_apply_ok: 0,
            diag_advise_hr: 0,
        };
        if windows_build() < 22000 {
            out.status = TapStatus::NotNeeded;
            return out;
        }
        if let Some(s) = self.shared() {
            out.styled_surfaces = s.styled_surfaces.load(Ordering::Acquire);
            out.last_hr = s.last_hr.load(Ordering::Acquire);
            out.vtc_calls = s.vtc_calls.load(Ordering::Acquire);
            out.vtc_apply_ok = s.vtc_apply_ok.load(Ordering::Acquire);
            out.diag_advise_hr = s.diag_advise_hr.load(Ordering::Acquire);
            if !enable_tap {
                out.status = TapStatus::Disabled;
                return out;
            }
            if s.tap_attached.load(Ordering::Acquire) != 0 {
                out.status = TapStatus::Attached;
                return out;
            }
        } else if !enable_tap {
            out.status = TapStatus::Disabled;
            return out;
        }
        if self.dll_missing {
            out.status = TapStatus::DllMissing;
            return out;
        }
        let vtc_active = out.vtc_calls > 0;
        let init_res = *self.init_result.lock().unwrap();
        if let Some((hr, completed_at)) = init_res {
            if is_policy_block_hr(hr) {
                out.status = TapStatus::PolicyBlocked;
                return out;
            }
            if (hr.is_ok() && vtc_active)
                || (is_transient_xaml_attach_result(hr, completed_at) && self.retry_count < 60)
            {
                out.status = TapStatus::Pending;
                return out;
            }
            if hr.is_err() {
                let code = hr.0;
                if code == -2147467259
                    || code == -2147023728
                    || code == -2147024713
                    || code == -2147024809
                {
                    out.status = TapStatus::SlotBusy;
                } else {
                    out.status = TapStatus::Failed(code);
                }
                return out;
            }
            if completed_at.elapsed() >= Duration::from_millis(3500) {
                out.status = TapStatus::SlotBusy;
                return out;
            }
        }
        out.status = if self.init_in_flight || self.next_retry_at.is_some() || enable_tap {
            TapStatus::Pending
        } else {
            TapStatus::Disabled
        };
        out
    }
}

impl Drop for StartMenuTapBridge {
    fn drop(&mut self) {
        self.restore_only(200);
        self.cleanup_ipc();
    }
}

const LEGACY_START_TAP_VERSIONS: &[u32] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17];

fn shutdown_legacy_start_taps(host_pid: u32) {
    let mut shut_any = false;
    let sandbox = sandbox_sid(host_pid);
    for &legacy_ver in LEGACY_START_TAP_VERSIONS {
        let map_w = to_wide(&seen_from_outside(
            &format!("Local\\RutovaStartTap-v{legacy_ver}-{host_pid}"),
            sandbox.as_deref(),
        ));
        let evt_w = to_wide(&seen_from_outside(
            &format!("Local\\RutovaStartTapEvt-v{legacy_ver}-{host_pid}"),
            sandbox.as_deref(),
        ));
        unsafe {
            let Ok(map) = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(map_w.as_ptr()))
            else {
                continue;
            };
            let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 128);
            if view.Value.is_null() {
                let _ = CloseHandle(map);
                continue;
            }
            let st = &*(view.Value as *const StartTapSharedState);
            if st.magic == START_TAP_SHARED_MAGIC
                && st.version.load(Ordering::Acquire) == legacy_ver
            {
                shut_any = true;
                st.enabled.store(0, Ordering::Release);
                st.shutdown.store(1, Ordering::Release);
                st.seq.fetch_add(1, Ordering::AcqRel);
                if let Ok(ev) = OpenEventW(
                    EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                    false,
                    PCWSTR(evt_w.as_ptr()),
                ) {
                    let _ = SetEvent(ev);
                    let _ = CloseHandle(ev);
                }
                let deadline = Instant::now() + Duration::from_millis(1500);
                while st.tap_attached.load(Ordering::Acquire) != 0 && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(12));
                }
            }
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(map);
        }
    }
    if shut_any {
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub struct StartMenuController {
    tap: StartMenuTapBridge,
    search: StartMenuTapBridge,
    active: bool,
    tap_wanted: bool,
    last_style: String,
    last_size: String,
    last_opacity: u8,
    force_reapply: bool,
}

impl Default for StartMenuController {
    fn default() -> Self {
        Self::new()
    }
}

impl StartMenuController {
    pub fn new() -> Self {
        Self {
            tap: StartMenuTapBridge::new(),
            search: StartMenuTapBridge::new(),
            active: false,
            tap_wanted: false,
            last_style: "clear".into(),
            last_size: "windows".into(),
            last_opacity: 0,
            force_reapply: false,
        }
    }

    pub fn mark_force_reapply(&mut self) {
        self.force_reapply = true;
    }

    pub fn reset_tap_retries(&mut self) {
        self.tap.reset_retries();
        *self.search.search_try.lock().unwrap() = None;
    }

    pub fn apply(&mut self, settings: &StartMenuSettings) {
        if !settings.enabled || !settings.win11_xaml_tap || windows_build() < 22000 {
            if self.active || self.tap_wanted {
                self.restore_live();
            }
            self.active = false;
            self.tap_wanted = false;
            self.last_style = settings.style.clone();
            self.last_size = settings.size.clone();
            self.last_opacity = settings.opacity;
            self.force_reapply = false;
            return;
        }
        self.active = true;
        self.tap_wanted = true;
        self.last_style = settings.style.clone();
        self.last_size = settings.size.clone();
        self.last_opacity = settings.opacity;
        let force = std::mem::take(&mut self.force_reapply);
        let params = StartTapConfigParams::from_settings(settings);
        self.tap.sync(true, &params, force);
        self.search.sync_search(&params.look_only(), force);
    }

    pub fn restore_live(&mut self) {
        self.restore_with_wait(0);
    }

    pub fn restore(&mut self) {
        self.restore_with_wait(200);
    }

    fn restore_with_wait(&mut self, wait_ms: u64) {
        let was_styling = self.tap.is_styling_host();
        self.tap.restore_only(wait_ms);
        self.search.restore_only(wait_ms);
        if was_styling {
            self.tap.restart_host();
        }
        self.active = false;
        self.tap_wanted = false;
        self.force_reapply = false;
        self.last_opacity = 0;
    }

    /// Returns a zero-allocation summary signature for the runtime polling loop.
    pub fn status_signature(&self) -> (bool, TapStatus, u32, u8) {
        let build = windows_build();
        let telem = self.tap.telemetry(self.tap_wanted);
        let style_tag = match self.last_style.as_str() {
            "glass" => 1,
            "prism" | "obsidian" => 2,
            _ => 0,
        };
        (
            self.active && build >= 22000,
            telem.status,
            telem.styled_surfaces,
            style_tag,
        )
    }

    pub fn status_json(&self) -> Json {
        let build = windows_build();
        let telem = self.tap.telemetry(self.tap_wanted);
        let tap_status = telem.status;
        let surfaces = telem.styled_surfaces;
        let style_name = match self.last_style.as_str() {
            "glass" => "Glass",
            "prism" | "obsidian" => "Prism",
            _ => "Clear",
        };
        let style_label = if self.last_opacity == 0 {
            style_name.to_string()
        } else {
            format!("{style_name} ({}%)", self.last_opacity)
        };
        let size_label = match self.last_size.as_str() {
            "compact" => "Compact",
            "wide" => "Wide",
            _ => "Windows size",
        };
        let note = if build < 22000 {
            "Windows 11 required · Native Windows 10 Start Menu is kept".to_string()
        } else if !self.active {
            "Default Windows Start Menu".to_string()
        } else {
            match tap_status {
                TapStatus::Attached => {
                    if surfaces > 0 {
                        format!("Active · {style_label} · {size_label}")
                    } else {
                        "Open Start once to apply layout".to_string()
                    }
                }
                TapStatus::SlotBusy => {
                    "Paused — another Start Menu styler is active".to_string()
                }
                TapStatus::PolicyBlocked => {
                    "Paused — blocked by Smart App Control (unsigned helper)".to_string()
                }
                TapStatus::DllMissing => "Rutova.TaskbarTap.dll missing".to_string(),
                TapStatus::Pending => "Waiting for Windows 11 Start Menu...".to_string(),
                TapStatus::Failed(hr) => format!("Attach failed (HRESULT=0x{:08X})", hr as u32),
                TapStatus::Disabled | TapStatus::NotNeeded => {
                    "Default Windows Start Menu".to_string()
                }
            }
        };
        let mut obj = Json::object();
        obj.set("enabled", self.active && build >= 22000)
            .set("style", self.last_style.clone())
            .set("size", self.last_size.clone())
            .set("tap_status", tap_status.as_str())
            .set("styled_surfaces", f64::from(surfaces))
            .set("tap_last_hr", f64::from(telem.last_hr))
            .set("vtc_calls", f64::from(telem.vtc_calls))
            .set("vtc_apply_ok", f64::from(telem.vtc_apply_ok))
            .set("diag_advise_hr", f64::from(telem.diag_advise_hr))
            .set("host_pid", f64::from(self.tap.host_pid))
            .set("status_note", note)
            .set("windows_build", f64::from(build));
        obj
    }
}

impl Drop for StartMenuController {
    fn drop(&mut self) {
        if self.active || self.tap_wanted {
            self.restore();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_shared_state_matches_tap_dll_contract() {
        assert_eq!(std::mem::size_of::<StartTapSharedState>(), 128);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, shutdown), 48);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, tap_attached), 52);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, styled_surfaces), 56);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, applied_seq), 60);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, runtime_pid), 68);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, diag_advise_hr), 80);
        assert_eq!(std::mem::offset_of!(StartTapSharedState, runtime_handle), 84);
    }

    #[test]
    fn search_takes_the_look_of_start_but_not_its_size_or_hidden_parts() {
        let start = StartTapConfigParams {
            enabled: true,
            style: 1,
            opacity: 40,
            corner_radius: 28,
            size: start_menu_size_code("wide"),
            hide_recommended: true,
            hide_all_apps: true,
            hide_search: true,
            hide_footer: true,
        };
        let search = start.look_only();
        assert_eq!((search.style, search.opacity, search.corner_radius), (1, 40, 28));
        assert_eq!(search.size, start_menu_size_code("windows"));
        assert!(!search.hide_search && !search.hide_footer);
        assert!(!search.hide_all_apps && !search.hide_recommended);
    }

    #[test]
    fn a_sandbox_gets_its_own_names_and_everyone_else_keeps_theirs() {
        assert_eq!(seen_from_outside(r"Local\X", None), r"Local\X");
        assert_eq!(
            seen_from_outside(r"Local\X", Some("S-1-15-2-1")),
            r"AppContainerNamedObjects\S-1-15-2-1\X"
        );
        assert_eq!(
            sandbox_sddl("D:P(A;;GA;;;SY)\0", "S-1-15-2-1"),
            "D:P(A;;GA;;;SY)(A;;GA;;;S-1-15-2-1)S:(ML;;NW;;;LW)"
        );
        assert_eq!(sandbox_sid(std::process::id()), None);
    }

    #[test]
    fn only_windows_search_counts_as_search() {
        assert!(is_search_host_image(r"C:\Windows\SystemApps\X\SearchHost.exe"));
        assert!(!is_search_host_image(r"C:\Windows\SearchHost.exe\other.exe"));
        assert!(!is_search_host_image(r"C:\Windows\FESearchHost.exe"));
    }

    #[test]
    fn start_menu_controller_status_shape_is_valid() {
        let ctrl = StartMenuController::new();
        let st = ctrl.status_json();
        assert_eq!(st.bool_field("enabled"), Some(false));
        assert!(st.str_field("status_note").is_some());
        assert!(st.str_field("tap_status").is_some());
        assert_eq!(st.num_field("styled_surfaces"), Some(0.0));
    }

    #[test]
    fn only_the_start_host_can_be_restarted() {
        assert!(is_start_host_image(
            r"C:\Windows\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"
        ));
        assert!(!is_start_host_image(r"C:\Windows\explorer.exe"));
        assert!(!is_start_host_image(r"C:\StartMenuExperienceHost.exe\other.exe"));
        assert!(!is_start_host_image(""));
    }

    #[test]
    fn showing_a_hidden_section_is_detected() {
        let hidden = StartTapConfigParams::from_settings(&StartMenuSettings {
            hide_all_apps: true,
            hide_recommended: false,
            ..StartMenuSettings::default()
        });
        let shown = StartTapConfigParams::from_settings(&StartMenuSettings {
            hide_all_apps: false,
            hide_recommended: false,
            ..StartMenuSettings::default()
        });
        assert!(hidden.reveals_section(&shown));
        assert!(!shown.reveals_section(&hidden));
        assert!(!hidden.reveals_section(&hidden));
    }

    #[test]
    fn start_left_by_an_older_rutova_is_restarted_once() {
        assert!(is_leftover_host(1, 0, 42));
        assert!(is_leftover_host(1, 7, 42));
        assert!(!is_leftover_host(1, 42, 42));
        assert!(!is_leftover_host(0, 0, 42));
    }

    #[test]
    fn start_menu_retry_backoff_clears_init_result_without_deadlock() {
        let mut bridge = StartMenuTapBridge::new();
        *bridge.init_result.lock().unwrap() = Some((
            HRESULT(-2147023728),
            Instant::now() - Duration::from_secs(1),
        ));
        let pending_retry = *bridge.init_result.lock().unwrap();
        if let Some((hr, completed_at)) = pending_retry {
            if is_transient_xaml_attach_result(hr, completed_at) {
                *bridge.init_result.lock().unwrap() = None;
                bridge.retry_count += 1;
            }
        }
        assert!(bridge.init_result.lock().unwrap().is_none());
        assert_eq!(bridge.retry_count, 1);
    }

    #[test]
    fn start_reset_retries_preserves_inflight_while_attach_thread_active() {
        let mut bridge = StartMenuTapBridge::new();
        bridge.init_in_flight = true;
        bridge.retry_count = 4;
        bridge.next_retry_at = Some(Instant::now() + Duration::from_secs(1));
        bridge.init_active.store(true, Ordering::Release);
        bridge.reset_retries();
        assert!(bridge.init_in_flight);
        assert_eq!(bridge.retry_count, 0);
        assert!(bridge.next_retry_at.is_none());

        bridge.init_active.store(false, Ordering::Release);
        bridge.reset_retries();
        assert!(!bridge.init_in_flight);
    }
}
