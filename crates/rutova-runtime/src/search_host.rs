//! Starts the search program, watches it and ends it.

use rutova_core::search::SearchSettings;
use rutova_core::{Json, Result};
use rutova_win::error::hr;
use rutova_win::handles::OwnedHandle;
use rutova_win::strings::to_wide;
use rutova_win::{fileio, paths};
use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcessId, TerminateProcess, WaitForSingleObject,
    PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTF_FORCEOFFFEEDBACK, STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

const PANEL_CLASS: &str = "RutovaSearchPanel";
const MAX_RESTARTS: usize = 3;
const RESTART_PERIOD: Duration = Duration::from_secs(600);
const RESTART_DELAY: Duration = Duration::from_secs(1);
const QUIT_GRACE: Duration = Duration::from_secs(2);
const MESSAGE_TIMEOUT_MS: u32 = 200;
const RELOAD_TRIES: u8 = 3;

const NOTE_MISSING: &str = "The search program is not in Rutova's folder";
const NOTE_NOT_STARTED: &str = "The search program could not be started";
const NOTE_GAVE_UP: &str = "Search stopped several times and stays off for now";

/// A missing or damaged file means the defaults, and those are on.
pub fn saved_settings(directory: &Path) -> SearchSettings {
    let path = directory.join("search.json");
    if !path.is_file() {
        return SearchSettings::default();
    }
    fileio::read_json(&path, fileio::MESSAGE_LIMIT)
        .and_then(|value| SearchSettings::parse(&value))
        .unwrap_or_default()
}

/// Allows a few restarts in a sliding period.
#[derive(Debug, Default)]
struct RestartLimit {
    times: VecDeque<Instant>,
}

impl RestartLimit {
    fn allow(&mut self, now: Instant) -> bool {
        while self
            .times
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= RESTART_PERIOD)
        {
            self.times.pop_front();
        }
        if self.times.len() >= MAX_RESTARTS {
            return false;
        }
        self.times.push_back(now);
        true
    }

    fn clear(&mut self) {
        self.times.clear();
    }
}

struct Child {
    process: OwnedHandle,
    pid: u32,
    end_at: Option<Instant>,
}

impl Child {
    fn ended(&self, wait: Duration) -> bool {
        let wait = u32::try_from(wait.as_millis()).unwrap_or(0);
        unsafe { WaitForSingleObject(self.process.get(), wait) == WAIT_OBJECT_0 }
    }

    fn end_now(&self) {
        unsafe {
            let _ = TerminateProcess(self.process.get(), 1);
        }
    }

    /// False when its window is not there yet or it did not answer.
    fn tell(&self, text: &str) -> bool {
        let Some(window) = panel_window(self.pid) else {
            return false;
        };
        #[repr(C)]
        struct CopyData {
            kind: usize,
            bytes: u32,
            data: *const u8,
        }
        let data = CopyData {
            kind: 0,
            bytes: text.len() as u32,
            data: text.as_ptr(),
        };
        let sent = unsafe {
            SendMessageTimeoutW(
                window,
                WM_COPYDATA,
                WPARAM(0),
                LPARAM(&data as *const CopyData as isize),
                SMTO_ABORTIFHUNG,
                MESSAGE_TIMEOUT_MS,
                None,
            )
        };
        sent.0 != 0
    }
}

/// The panel window of that process only, never of another copy.
fn panel_window(pid: u32) -> Option<HWND> {
    let class = to_wide(PANEL_CLASS);
    let mut previous: Option<HWND> = None;
    loop {
        let window = unsafe {
            FindWindowExW(None, previous, PCWSTR(class.as_ptr()), PCWSTR::null())
        }
        .ok()
        .filter(|window| !window.0.is_null())?;
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(window, Some(&mut owner)) };
        if owner == pid {
            return Some(window);
        }
        previous = Some(window);
    }
}

fn launch(program: &Path) -> Result<Child> {
    let program_text = program.to_string_lossy();
    let file = to_wide(&program_text);
    let mut line = to_wide(&format!("{} --owner {}", paths::quote(&program_text), unsafe {
        GetCurrentProcessId()
    }));
    let folder = to_wide(
        &program
            .parent()
            .map(|parent| parent.to_string_lossy().to_string())
            .unwrap_or_default(),
    );
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_FORCEOFFFEEDBACK,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    hr(
        unsafe {
            CreateProcessW(
                PCWSTR(file.as_ptr()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                PROCESS_CREATION_FLAGS(0),
                None,
                PCWSTR(folder.as_ptr()),
                &startup,
                &mut info,
            )
        },
        "search program",
    )?;
    drop(OwnedHandle::new(info.hThread));
    let process = OwnedHandle::new(info.hProcess)
        .ok_or_else(|| rutova_core::Error::new("search program"))?;
    Ok(Child {
        process,
        pid: info.dwProcessId,
        end_at: None,
    })
}

#[derive(Default)]
pub struct SearchHost {
    wanted: bool,
    child: Option<Child>,
    restarts: RestartLimit,
    restart_at: Option<Instant>,
    reload_later: Option<(Instant, u8)>,
    note: &'static str,
}

impl SearchHost {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sync(&mut self, enabled: bool) {
        let now = Instant::now();
        self.wanted = enabled;
        self.restart_at = None;
        self.restarts.clear();
        self.note = "";
        if !enabled {
            self.reload_later = None;
            self.ask_to_quit(now);
        } else if self.child.is_none() {
            self.start(now);
        }
    }

    /// The settings file changed.
    pub fn reload(&mut self) {
        self.try_reload(Instant::now(), RELOAD_TRIES);
    }

    fn try_reload(&mut self, now: Instant, tries: u8) {
        self.reload_later = None;
        let Some(child) = self.child.as_ref().filter(|child| child.end_at.is_none()) else {
            return;
        };
        if !child.tell("reload") && tries > 1 {
            self.reload_later = Some((now + Duration::from_secs(1), tries - 1));
        }
    }

    /// Looks after the program.
    pub fn service(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if let Some(child) = &mut self.child {
            if child.ended(Duration::ZERO) {
                let asked = child.end_at.is_some();
                self.child = None;
                self.reload_later = None;
                changed = true;
                if self.wanted && asked {
                    self.start(now);
                } else if self.wanted {
                    self.start_again_later(now);
                }
            } else if child.end_at.is_some_and(|at| now >= at) {
                child.end_now();
                child.end_at = Some(now + QUIT_GRACE);
            }
        }
        if self.restart_at.is_some_and(|at| now >= at) {
            self.restart_at = None;
            self.start(now);
            changed = true;
        }
        if let Some((_, tries)) = self.reload_later.filter(|(at, _)| now >= *at) {
            self.try_reload(now, tries);
        }
        changed
    }

    /// Ends the program and waits for it, at most about two seconds.
    pub fn stop(&mut self) {
        self.sync(false);
        if let Some(child) = self.child.take() {
            let left = child
                .end_at
                .map_or(Duration::ZERO, |at| at.saturating_duration_since(Instant::now()));
            if !child.ended(left) {
                child.end_now();
            }
        }
    }

    /// Signalled when the program ends, for the controller's own wait.
    pub fn process(&self) -> Option<HANDLE> {
        self.child.as_ref().map(|child| child.process.get())
    }

    /// Only set while something is pending, so a quiet program costs no wake-ups.
    pub fn next_deadline(&self) -> Option<Instant> {
        [
            self.child.as_ref().and_then(|child| child.end_at),
            self.restart_at,
            self.reload_later.map(|(at, _)| at),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub fn status_json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("enabled", self.wanted)
            .set(
                "running",
                self.child.as_ref().is_some_and(|child| child.end_at.is_none()),
            )
            .set("note", self.note);
        value
    }

    fn start(&mut self, now: Instant) {
        let Ok(program) = paths::sibling_search() else {
            self.note = NOTE_MISSING;
            return;
        };
        match launch(&program) {
            Ok(child) => {
                self.child = Some(child);
                self.note = "";
            }
            Err(_) => {
                self.note = NOTE_NOT_STARTED;
                self.start_again_later(now);
            }
        }
    }

    fn start_again_later(&mut self, now: Instant) {
        if self.restarts.allow(now) {
            self.restart_at = Some(now + RESTART_DELAY);
        } else {
            self.note = NOTE_GAVE_UP;
        }
    }

    fn ask_to_quit(&mut self, now: Instant) {
        if let Some(child) = self.child.as_mut().filter(|child| child.end_at.is_none()) {
            child.tell("quit");
            child.end_at = Some(now + QUIT_GRACE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_restarts_in_ten_minutes_and_no_more() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut limit = RestartLimit::default();
        assert!(limit.allow(at(0)));
        assert!(limit.allow(at(60)));
        assert!(limit.allow(at(120)));
        assert!(!limit.allow(at(121)));
        assert!(!limit.allow(at(599)));
        assert!(limit.allow(at(600)));
        assert!(!limit.allow(at(601)));
        limit.clear();
        assert!(limit.allow(at(602)));
    }

    #[test]
    fn a_search_that_is_off_does_nothing() {
        let mut host = SearchHost::new();
        host.sync(false);
        host.reload();
        assert!(!host.service(Instant::now()));
        assert!(host.process().is_none() && host.next_deadline().is_none());
        let status = host.status_json();
        assert_eq!(status.bool_field("enabled"), Some(false));
        assert_eq!(status.bool_field("running"), Some(false));
        assert_eq!(status.str_field("note"), Some(""));
        host.stop();
    }

    #[test]
    fn crashes_are_retried_after_a_moment_until_the_limit() {
        let now = Instant::now();
        let mut host = SearchHost::new();
        for _ in 0..MAX_RESTARTS {
            host.restart_at = None;
            host.start_again_later(now);
            assert_eq!(host.next_deadline(), Some(now + RESTART_DELAY));
        }
        host.restart_at = None;
        host.start_again_later(now);
        assert_eq!(host.next_deadline(), None);
        assert_eq!(host.status_json().str_field("note"), Some(NOTE_GAVE_UP));
    }
}
