//! Runs what was picked in the search bar.

use crate::apps::{app_item, parse, App, Com};
use rutova_core::search::commands::SETTINGS_PAGES;
use rutova_core::{Command, Error, Result};
use rutova_win::strings::to_wide;
use rutova_win::OwnedHandle;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, LPARAM, LUID, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eRender, EDataFlow, ERole, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, CLSCTX_LOCAL_SERVER};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Power::{
    GetPwrCapabilities, IsPwrHibernateAllowed, SetSuspendState, SYSTEM_POWER_CAPABILITIES,
};
use windows::Win32::System::Registry::{
    RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_DWORD, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ,
};
use windows::Win32::System::Shutdown::{
    ExitWindowsEx, LockWorkStation, EWX_HYBRID_SHUTDOWN, EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT, EWX_SHUTDOWN,
    EXIT_WINDOWS_FLAGS, SHTDN_REASON_FLAG_PLANNED,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, IsWindowEnabled, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LBUTTON, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE,
    VK_MEDIA_PREV_TRACK, VK_RETURN,
};
use windows::Win32::UI::Shell::{
    IShellDispatch4, IShellWindows, IWebBrowser2, SHEmptyRecycleBinW, SHGetIDListFromObject,
    SHOpenFolderAndSelectItems, SHQueryRecycleBinW, Shell, ShellExecuteExW, ShellWindows, SEE_MASK_FLAG_NO_UI,
    SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHERB_NOCONFIRMATION, SHQUERYRBINFO, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, EnumChildWindows, EnumWindows,
    GetAncestor, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
    PostMessageW, SendMessageTimeoutW, ASFW_ANY, GA_ROOTOWNER, GWL_EXSTYLE, GW_OWNER, HWND_BROADCAST,
    SC_MONITORPOWER, SMTO_ABORTIFHUNG, SW_SHOWNORMAL, WINDOW_EX_STYLE, WM_CLOSE, WM_SETTINGCHANGE, WM_SYSCOMMAND,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

/// The app that was in front before the bar opened.
#[derive(Clone, Copy)]
pub struct Front(pub HWND);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action<'a> {
    Lock,
    Sleep,
    Hibernate,
    SleepDisplays,
    Restart,
    ShutDown,
    LogOut,
    ScreenSaver,
    Media(u16),
    Mute,
    VolumeBy(f32),
    VolumeTo(f32),
    MuteMicrophone,
    ShowDesktop,
    DarkMode,
    OpenBin,
    EmptyBin,
    HiddenFiles,
    QuitAll,
    QuitOthers,
    RestartFront,
    Wallpaper(&'static str),
    PauseWallpaper,
    Rutova(Option<&'a str>),
    Settings(&'static str),
}

fn action(id: &str) -> Option<Action<'_>> {
    use Action::*;
    Some(match id {
        "cmd:lock" => Lock,
        "cmd:sleep" => Sleep,
        "cmd:hibernate" => Hibernate,
        "cmd:sleep-displays" => SleepDisplays,
        "cmd:restart" => Restart,
        "cmd:shut-down" => ShutDown,
        "cmd:log-out" => LogOut,
        "cmd:screen-saver" => ScreenSaver,
        "cmd:play-pause" => Media(VK_MEDIA_PLAY_PAUSE.0),
        "cmd:next-track" => Media(VK_MEDIA_NEXT_TRACK.0),
        "cmd:previous-track" => Media(VK_MEDIA_PREV_TRACK.0),
        "cmd:mute" => Mute,
        "cmd:volume-up" => VolumeBy(0.05),
        "cmd:volume-down" => VolumeBy(-0.05),
        "cmd:volume-0" => VolumeTo(0.0),
        "cmd:volume-25" => VolumeTo(0.25),
        "cmd:volume-50" => VolumeTo(0.5),
        "cmd:volume-75" => VolumeTo(0.75),
        "cmd:volume-100" => VolumeTo(1.0),
        "cmd:mute-microphone" => MuteMicrophone,
        "cmd:show-desktop" => ShowDesktop,
        "cmd:dark-mode" => DarkMode,
        "cmd:open-bin" => OpenBin,
        "cmd:empty-bin" => EmptyBin,
        "cmd:hidden-files" => HiddenFiles,
        "cmd:quit-all" => QuitAll,
        "cmd:quit-others" => QuitOthers,
        "cmd:restart-front" => RestartFront,
        "rutova:next" => Wallpaper("next"),
        "rutova:previous" => Wallpaper("previous"),
        "rutova:mute" => Wallpaper("mute-toggle"),
        "rutova:wheel" => Wallpaper("radial-toggle"),
        "rutova:pause" => PauseWallpaper,
        "rutova:open" => Rutova(None),
        _ => {
            if let Some(page) = id.strip_prefix("rutova:page:") {
                let fine = (1..=24).contains(&page.len()) && page.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
                return (fine && !page.starts_with('-')).then_some(Rutova(Some(page)));
            }
            return SETTINGS_PAGES.iter().find(|page| page.0 == id).map(|page| Settings(page.0));
        }
    })
}

/// Says if `run` can do this.
#[cfg(test)]
pub fn known(id: &str) -> bool {
    action(id).is_some()
}

pub fn run(id: &str, front: Front) -> Result<()> {
    use Action::*;
    match action(id).ok_or_else(|| Error::new("This command is not there any more."))? {
        Lock => unsafe { LockWorkStation() }.map_err(|_| Error::new("Windows did not lock the screen.")),
        Sleep => briefly(|| suspend(false)),
        Hibernate if !can_hibernate() => Err(Error::new("This PC cannot hibernate.")),
        Hibernate => briefly(|| suspend(true)),
        SleepDisplays => {
            system_command(SC_MONITORPOWER, 2);
            Ok(())
        }
        ScreenSaver => {
            if read_text(r"Control Panel\Desktop", "SCRNSAVE.EXE").is_none_or(|name| name.is_empty()) {
                return Err(Error::new("No screen saver is set in Windows."));
            }
            const SC_SCREENSAVE: u32 = 0xF140;
            system_command(SC_SCREENSAVE, 0);
            Ok(())
        }
        Restart => leave_windows(EWX_REBOOT),
        ShutDown => {
            let key = r"SYSTEM\CurrentControlSet\Control\Session Manager\Power";
            let fast = can_hibernate() && read_number(HKEY_LOCAL_MACHINE, key, "HiberbootEnabled") == Some(1);
            let off = EWX_SHUTDOWN | EWX_POWEROFF;
            if fast && leave_windows(off | EWX_HYBRID_SHUTDOWN).is_ok() {
                return Ok(());
            }
            leave_windows(off)
        }
        LogOut => leave_windows(EWX_LOGOFF),
        Media(key) => press(VIRTUAL_KEY(key)),
        Mute => {
            let sound = endpoint(eRender, eConsole)?;
            let muted = unsafe { sound.0.GetMute() }.map_err(sound_failed)?.as_bool();
            unsafe { sound.0.SetMute(!muted, std::ptr::null()) }.map_err(sound_failed)
        }
        VolumeBy(step) => {
            let sound = endpoint(eRender, eConsole)?;
            let now = unsafe { sound.0.GetMasterVolumeLevelScalar() }.map_err(sound_failed)?;
            set_volume(&sound.0, now + step, step > 0.0)
        }
        VolumeTo(level) => set_volume(&endpoint(eRender, eConsole)?.0, level, level > 0.0),
        MuteMicrophone => {
            let first = endpoint(eCapture, eConsole)?;
            let mute = !unsafe { first.0.GetMute() }.map_err(sound_failed)?.as_bool();
            unsafe { first.0.SetMute(mute, std::ptr::null()) }.map_err(sound_failed)?;
            if let Ok(calls) = endpoint(eCapture, eCommunications) {
                unsafe { calls.0.SetMute(mute, std::ptr::null()) }.map_err(sound_failed)?;
            }
            Ok(())
        }
        ShowDesktop => {
            let _com = Com::new();
            unsafe { CoCreateInstance::<_, IShellDispatch4>(&Shell, None, CLSCTX_ALL).and_then(|s| s.ToggleDesktop()) }
                .map_err(|_| Error::new("Windows did not show the desktop."))
        }
        DarkMode => dark_mode(),
        OpenBin => shell_open("shell:RecycleBinFolder", "", false, "The Recycle Bin did not open."),
        EmptyBin => briefly(empty_bin),
        HiddenFiles => hidden_files(),
        QuitAll => {
            quit(None);
            Ok(())
        }
        QuitOthers => {
            let front = facts(root(front.0)).filter(|f| !f.program.is_empty());
            let front = front.filter(|f| !is_shell(f)).ok_or_else(|| Error::new("No app is in front."))?;
            quit(Some(&front));
            Ok(())
        }
        RestartFront => restart(front),
        Wallpaper(verb) => briefly(move || tell_rutova(verb)),
        PauseWallpaper => briefly(|| {
            let status = tell(&Command::default())?;
            let paused = status.num_field("gates").is_some_and(|gates| gates as u32 & 1 != 0);
            tell_rutova(if paused { "resume" } else { "pause" })
        }),
        Rutova(page) => open_rutova(page),
        Settings(address) => shell_open(address, "", false, "Windows Settings did not open."),
    }
}

// ---- Opening things ----

/// Opens like a double click does.
fn shell_open(file: &str, arguments: &str, admin: bool, failed: &str) -> Result<()> {
    let _com = Com::new();
    let (wide_file, wide_arguments) = (to_wide(file), to_wide(arguments));
    let folder = Path::new(file).parent().filter(|p| p.is_absolute()).map(|p| to_wide(&p.to_string_lossy()));
    let window = unsafe { GetForegroundWindow() };
    let mut process = 0u32;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    let ours = admin && process == unsafe { GetCurrentProcessId() };
    let mut info = SHELLEXECUTEINFOW {
        hwnd: if ours { window } else { HWND::default() },
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: if admin { w!("runas") } else { PCWSTR::null() },
        lpFile: PCWSTR(wide_file.as_ptr()),
        lpParameters: if arguments.is_empty() { PCWSTR::null() } else { PCWSTR(wide_arguments.as_ptr()) },
        lpDirectory: folder.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let done = unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteExW(&mut info)
    };
    match done.map_err(|error| rutova_win::error::error_win32(&error)) {
        Ok(()) | Err(1223) => Ok(()),
        Err(2 | 3) => Err(Error::new("This app is no longer there.")),
        Err(5 | 577 | 1260 | 4551) => Err(Error::new("Windows blocked this app.")),
        Err(_) => Err(Error::new(failed)),
    }
}

pub fn open_app(app: &App, admin: bool) -> Result<()> {
    if admin && app.store {
        return Err(Error::new("Store apps cannot run as administrator."));
    }
    let _com = Com::new();
    app_item(&app.target)?;
    if app.path.as_deref().is_some_and(|path| !path.starts_with("\\\\") && !Path::new(path).exists()) {
        return Err(Error::new("This app is no longer there."));
    }
    shell_open(&format!("shell:AppsFolder\\{}", app.target), "", admin, "Windows could not open this app.")
}

/// Opens a link or path, with the program at `with` when there is one.
pub fn open_with(link: &str, with: Option<&str>) -> Result<()> {
    let failed = "Windows could not open this.";
    match with {
        None => shell_open(link, "", false, failed),
        Some(_) if link.contains('"') => Err(Error::new("This link cannot be opened.")),
        Some(program) => shell_open(program, &format!("\"{}\"", link.trim_end_matches('\\')), false, failed),
    }
}

pub fn show_in_folder(app: &App) -> Result<()> {
    let path = app.path.as_deref().filter(|_| !app.store);
    let path = path.ok_or_else(|| Error::new("Windows does not show the folder of this app."))?;
    show_path(path)
}

pub fn show_path(path: &str) -> Result<()> {
    let _com = Com::new();
    let item = parse(path)?;
    let failed = |_| Error::new("The folder did not open.");
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let id = SHGetIDListFromObject(&item).map_err(failed)?;
        let opened = SHOpenFolderAndSelectItems(id, None, 0);
        CoTaskMemFree(Some(id as *const c_void));
        opened.map_err(failed)
    }
}

pub fn uninstall_page() -> Result<()> {
    shell_open("ms-settings:appsfeatures", "", false, "Windows Settings did not open.")
}

fn is_web(address: &str) -> bool {
    let small = address.get(..8).unwrap_or(address).to_ascii_lowercase();
    let start = if small.starts_with("https://") { 8 } else { 7 };
    (small.starts_with("https://") || small.starts_with("http://"))
        && address.len() > start
        && address.len() <= 4_000
        && !address.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"')
}

pub fn open_address(address: &str) -> Result<()> {
    if !is_web(address) {
        return Err(Error::new("This is not a web address."));
    }
    shell_open(address, "", false, "The browser did not open.")
}

// ---- Rutova ----

fn tell(command: &Command) -> Result<rutova_core::Json> {
    let failed = |_| Error::new("Rutova did not answer.");
    let who = rutova_win::ipc::local_identity().map_err(failed)?;
    if !rutova_win::ipc::pipe_present(&who) {
        return Err(Error::new("Rutova is not running."));
    }
    rutova_win::ipc::send_command(&who, command).map_err(failed)
}

fn tell_rutova(verb: &str) -> Result<()> {
    let reply = tell(&Command { verb: verb.into(), ..Default::default() })?;
    if reply.bool_field("ok") == Some(false) {
        return Err(Error::new("Rutova could not do that right now."));
    }
    Ok(())
}

fn open_rutova(page: Option<&str>) -> Result<()> {
    let program: Option<PathBuf> = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("Rutova.exe")));
    let program = program.filter(|p| p.is_file()).ok_or_else(|| Error::new("Rutova.exe is missing."))?;
    let arguments = page.map(|page| format!("--page {page}")).unwrap_or_default();
    shell_open(&program.to_string_lossy(), &arguments, false, "Rutova did not open.")
}

// ---- Small helpers ----

/// Runs a job on its own thread and waits a moment for a quick error.
pub(crate) fn briefly(job: impl FnOnce() -> Result<()> + Send + 'static) -> Result<()> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(job());
    });
    receive.recv_timeout(Duration::from_millis(600)).unwrap_or(Ok(()))
}

pub fn windows_is_light() -> bool {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    read_number(HKEY_CURRENT_USER, key, "AppsUseLightTheme") != Some(0)
}

pub(crate) fn read_number(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let (key, name) = (to_wide(key), to_wide(name));
    let (mut value, mut size) = (0u32, 4u32);
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(value)
}

fn read_text(key: &str, name: &str) -> Option<String> {
    let (key, name) = (to_wide(key), to_wide(name));
    let mut buffer = [0u16; 520];
    let mut size = size_of_val(&buffer) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    status.is_ok().then(|| rutova_win::strings::from_buffer(&buffer))
}

fn write_number(key: &str, name: &str, value: u32) -> Result<()> {
    let (key, name) = (to_wide(key), to_wide(name));
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            REG_DWORD.0,
            Some(&value as *const u32 as *const c_void),
            4,
        )
    };
    status.ok().map_err(|_| Error::new("Windows did not save this setting."))
}

/// A window nobody sees, for calls that need one.
struct HiddenWindow(HWND);

impl HiddenWindow {
    fn new() -> Option<Self> {
        let none = WINDOW_EX_STYLE(0);
        unsafe { CreateWindowExW(none, w!("STATIC"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None) }.ok().map(Self)
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

pub fn copy_text(text: &str) -> Result<()> {
    let failed = || Error::new("The clipboard is busy. Try again.");
    let owner = HiddenWindow::new().ok_or_else(failed)?;
    let tries = Instant::now();
    while unsafe { OpenClipboard(Some(owner.0)) }.is_err() {
        if tries.elapsed() > Duration::from_millis(250) {
            return Err(failed());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let wide = to_wide(text);
    let done = unsafe {
        EmptyClipboard().and_then(|()| GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)).and_then(|memory| {
            let place = GlobalLock(memory) as *mut u16;
            let set = if place.is_null() {
                Err(windows::core::Error::from_thread())
            } else {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), place, wide.len());
                let _ = GlobalUnlock(memory);
                SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0)))
            };
            if set.is_err() {
                let _ = GlobalFree(Some(memory));
            }
            set
        })
    };
    unsafe {
        let _ = CloseClipboard();
    }
    done.map(|_| ()).map_err(|_| failed())
}

// ---- Power ----

pub fn can_hibernate() -> bool {
    unsafe { IsPwrHibernateAllowed() }
}

fn allow_shutdown() -> Result<()> {
    let failed = |_| Error::new("Windows did not allow this.");
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).map_err(failed)?;
        let token = OwnedHandle::new(token).ok_or_else(|| Error::new("Windows did not allow this."))?;
        let mut id = LUID::default();
        LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut id).map_err(failed)?;
        let wanted = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES { Luid: id, Attributes: SE_PRIVILEGE_ENABLED }],
        };
        AdjustTokenPrivileges(token.get(), false, Some(&wanted), 0, None, None).map_err(failed)
    }
}

/// Never forced:
fn leave_windows(how: EXIT_WINDOWS_FLAGS) -> Result<()> {
    if how != EWX_LOGOFF {
        allow_shutdown()?;
    }
    unsafe { ExitWindowsEx(how, SHTDN_REASON_FLAG_PLANNED) }.map_err(|_| Error::new("Windows did not allow this."))
}

fn suspend(hibernate: bool) -> Result<()> {
    allow_shutdown()?;
    if unsafe { SetSuspendState(hibernate, false, false) } {
        return Ok(());
    }
    let mut can = SYSTEM_POWER_CAPABILITIES::default();
    if !hibernate && unsafe { GetPwrCapabilities(&mut can) } && can.AoAc {
        system_command(SC_MONITORPOWER, 2);
        return Ok(());
    }
    Err(Error::new("Windows did not go to sleep."))
}

/// Screen off and screen saver.
fn system_command(command: u32, more: isize) {
    std::thread::spawn(move || {
        let held = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0;
        let started = Instant::now();
        while (held(VK_RETURN) || held(VK_LBUTTON)) && started.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(30));
        }
        std::thread::sleep(Duration::from_millis(400));
        if let Some(window) = HiddenWindow::new() {
            unsafe { DefWindowProcW(window.0, WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(more)) };
        }
    });
}

// ---- Sound ----

fn sound_failed(_: windows::core::Error) -> Error {
    Error::new("Windows did not change the sound.")
}

/// COM comes last, so that it ends after the sound device was let go.
struct Sound(IAudioEndpointVolume, #[allow(dead_code)] Com);

fn endpoint(flow: EDataFlow, role: ERole) -> Result<Sound> {
    let com = Com::new();
    let device = unsafe {
        CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .and_then(|all| all.GetDefaultAudioEndpoint(flow, role))
            .and_then(|device| device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None))
    };
    let missing = if flow == eCapture { "There is no microphone." } else { "There is no sound device." };
    device.map(|volume| Sound(volume, com)).map_err(|_| Error::new(missing))
}

fn set_volume(sound: &IAudioEndpointVolume, level: f32, unmute: bool) -> Result<()> {
    unsafe {
        sound.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null()).map_err(sound_failed)?;
        if unmute {
            sound.SetMute(false, std::ptr::null()).map_err(sound_failed)?;
        }
    }
    Ok(())
}

fn press(key: VIRTUAL_KEY) -> Result<()> {
    let one = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
    };
    let keys = [one(KEYEVENTF_EXTENDEDKEY), one(KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP)];
    let sent = unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
    if sent == 2 {
        Ok(())
    } else {
        Err(Error::new("Windows did not take the key."))
    }
}

// ---- Look and files ----

fn dark_mode() -> Result<()> {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    let light = windows_is_light();
    let next = u32::from(!light);
    write_number(key, "AppsUseLightTheme", next)?;
    write_number(key, "SystemUsesLightTheme", next)?;
    std::thread::spawn(|| tell_all_windows("ImmersiveColorSet"));
    Ok(())
}

fn tell_all_windows(what: &str) {
    let what = to_wide(what);
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(what.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            500,
            None,
        );
    }
}

fn empty_bin() -> Result<()> {
    let _com = Com::new();
    let mut about = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    if unsafe { SHQueryRecycleBinW(None, &mut about) }.is_ok() && about.i64NumItems == 0 {
        return Err(Error::new("The Recycle Bin is already empty."));
    }
    unsafe { SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION) }
        .map_err(|_| Error::new("The Recycle Bin could not be emptied."))
}

fn hidden_files() -> Result<()> {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    let shown = read_number(HKEY_CURRENT_USER, key, "Hidden") == Some(1);
    write_number(key, "Hidden", if shown { 2 } else { 1 })?;
    std::thread::spawn(|| {
        tell_all_windows("ShellState");
        let _com = Com::new();
        refresh_folders();
    });
    Ok(())
}

/// Every open folder window, each of its tabs, and the desktop.
fn refresh_folders() {
    let Ok(all) = (unsafe { CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_LOCAL_SERVER) }) else {
        return;
    };
    let refresh = |window: windows::Win32::System::Com::IDispatch| {
        if let Ok(window) = window.cast::<IWebBrowser2>() {
            unsafe {
                let _ = window.Refresh();
            }
        }
    };
    unsafe {
        for index in 0..all.Count().unwrap_or(0) {
            if let Ok(window) = all.Item(&VARIANT::from(index)) {
                refresh(window);
            }
        }
        let (nothing, mut handle) = (VARIANT::default(), 0);
        if let Ok(desktop) = all.FindWindowSW(&nothing, &nothing, SWC_DESKTOP, &mut handle, SWFO_NEEDDISPATCH) {
            refresh(desktop);
        }
    }
}

// ---- Closing apps ----

/// What decides if a window may be closed.
#[derive(Debug, Clone, Default)]
struct Facts {
    window: isize,
    process: u32,
    program: String,
    class: String,
    visible: bool,
    owned: bool,
    tool: bool,
    cloaked: bool,
    blocked: bool,
}

const FRAME_HOST: &str = "applicationframehost.exe";

fn file_name(program: &str) -> &str {
    program.rsplit('\\').next().unwrap_or(program)
}

/// Desktop, taskbar, Start and the like.
fn is_shell(facts: &Facts) -> bool {
    match file_name(&facts.program) {
        "explorer.exe" => !["CabinetWClass", "ExploreWClass"].contains(&facts.class.as_str()),
        "searchhost.exe" | "startmenuexperiencehost.exe" | "shellexperiencehost.exe" | "shellhost.exe"
        | "textinputhost.exe" | "lockapp.exe" | "logonui.exe" | "sihost.exe" | "dwm.exe" => true,
        _ => facts.class == "Windows.UI.Core.CoreWindow",
    }
}

fn may_close(facts: &Facts, own_process: u32) -> bool {
    facts.visible
        && !facts.owned
        && !facts.tool
        && !facts.cloaked
        && !facts.blocked
        && !facts.program.is_empty()
        && facts.process != own_process
        && !file_name(&facts.program).starts_with("rutova")
        && !is_shell(facts)
}

fn same_app(one: &Facts, two: &Facts) -> bool {
    if file_name(&one.program) == FRAME_HOST {
        return one.window == two.window;
    }
    one.process == two.process || one.program == two.program
}

/// The windows that Quit All closes.
fn to_close(all: &[Facts], own_process: u32, keep: Option<&Facts>) -> Vec<isize> {
    all.iter()
        .filter(|facts| may_close(facts, own_process) && !keep.is_some_and(|front| same_app(front, facts)))
        .map(|facts| facts.window)
        .collect()
}

fn handle(window: isize) -> HWND {
    HWND(window as *mut c_void)
}

fn root(window: HWND) -> HWND {
    unsafe { GetAncestor(window, GA_ROOTOWNER) }
}

pub(crate) fn is_cloaked(window: HWND) -> bool {
    let mut cloaked = 0u32;
    let place = &mut cloaked as *mut u32 as *mut c_void;
    unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, place, 4) }.is_ok() && cloaked != 0
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 128];
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

fn program_of(process: u32) -> Option<String> {
    let open = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.ok()?;
    program_path(&OwnedHandle::new(open)?)
}

pub(crate) fn program_behind(window: HWND) -> Option<String> {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    program_of(process)
}

fn program_path(process: &OwnedHandle) -> Option<String> {
    let mut path = vec![0u16; 4096];
    let mut length = path.len() as u32;
    unsafe { QueryFullProcessImageNameW(process.get(), PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length) }
        .ok()?;
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

fn facts(window: HWND) -> Option<Facts> {
    if window.is_invalid() || !unsafe { IsWindow(Some(window)) }.as_bool() {
        return None;
    }
    let mut process = 0u32;
    let style = unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
        GetWindowLongPtrW(window, GWL_EXSTYLE) as u32
    };
    let silent = style & WS_EX_NOACTIVATE.0 != 0 && style & WS_EX_APPWINDOW.0 == 0;
    Some(Facts {
        window: window.0 as isize,
        process,
        program: program_of(process).unwrap_or_default().to_lowercase(),
        class: class_of(window),
        visible: unsafe { IsWindowVisible(window) }.as_bool(),
        owned: unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid()),
        tool: style & WS_EX_TOOLWINDOW.0 != 0 || silent,
        cloaked: is_cloaked(window),
        blocked: !unsafe { IsWindowEnabled(window) }.as_bool(),
    })
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HWND>)).push(window);
    BOOL(1)
}

fn open_windows() -> Vec<Facts> {
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut windows as *mut Vec<HWND> as isize));
        windows.retain(|window| IsWindowVisible(*window).as_bool());
    }
    windows.into_iter().filter_map(facts).collect()
}

/// Programs and Store names of the apps that are open now, the front one first, in small letters.
pub fn running() -> Vec<(String, Option<String>)> {
    let own = unsafe { GetCurrentProcessId() };
    let mut seen = Vec::new();
    for facts in open_windows().iter().filter(|facts| may_close(facts, own)) {
        let framed = file_name(&facts.program) == FRAME_HOST;
        let id = if framed { framed_process(facts) } else { Some(facts.process) };
        let process = id
            .and_then(|id| unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) }.ok())
            .and_then(OwnedHandle::new);
        let store = process.as_ref().and_then(store_name).map(|name| name.to_lowercase());
        let program = if framed || needs_its_start_words(&facts.program) { String::new() } else { facts.program.clone() };
        let app = (program, store);
        if app != (String::new(), None) && !seen.contains(&app) {
            seen.push(app);
        }
    }
    seen
}

/// Asks as the X button does.
fn ask_to_close(window: isize) -> bool {
    unsafe { PostMessageW(Some(handle(window)), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
}

fn quit(keep: Option<&Facts>) {
    for window in to_close(&open_windows(), unsafe { GetCurrentProcessId() }, keep) {
        ask_to_close(window);
    }
}

/// These only do something with the words they were started with, which are not known here.
fn needs_its_start_words(program: &str) -> bool {
    [
        "java.exe", "javaw.exe", "python.exe", "pythonw.exe", "node.exe", "mmc.exe", "rundll32.exe", "wscript.exe",
        "mshta.exe", "explorer.exe", "conhost.exe", "electron.exe",
    ]
    .contains(&file_name(program))
}

/// The process of a Store app inside its shared frame.
fn framed_process(frame: &Facts) -> Option<u32> {
    let mut children: Vec<HWND> = Vec::new();
    unsafe {
        let list = LPARAM(&mut children as *mut Vec<HWND> as isize);
        let _ = EnumChildWindows(Some(handle(frame.window)), Some(collect), list);
    }
    children.into_iter().find_map(|child| {
        let mut process = 0u32;
        unsafe { GetWindowThreadProcessId(child, Some(&mut process)) };
        (process != 0 && process != frame.process).then_some(process)
    })
}

fn store_name(process: &OwnedHandle) -> Option<String> {
    let mut name = [0u16; 260];
    let mut length = name.len() as u32;
    let status = unsafe { GetApplicationUserModelId(process.get(), &mut length, Some(PWSTR(name.as_mut_ptr()))) };
    status.is_ok().then(|| rutova_win::strings::from_buffer(&name))
}

fn restart(front: Front) -> Result<()> {
    let own = unsafe { GetCurrentProcessId() };
    let front = facts(root(front.0)).filter(|f| !is_shell(f)).ok_or_else(|| Error::new("No app is in front."))?;
    if front.blocked {
        return Err(Error::new("This app is waiting for an answer first."));
    }
    let cannot = || Error::new("This app cannot be restarted from here.");
    if !may_close(&front, own) || needs_its_start_words(&front.program) {
        return Err(cannot());
    }
    let framed = file_name(&front.program) == FRAME_HOST;
    let id = if framed { framed_process(&front).ok_or_else(cannot)? } else { front.process };
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, id) };
    let process = process.ok().and_then(OwnedHandle::new).ok_or_else(cannot)?;
    let start = match store_name(&process) {
        Some(name) => format!("shell:AppsFolder\\{name}"),
        None => program_path(&process).ok_or_else(cannot)?,
    };
    if !ask_to_close(front.window) {
        return Err(Error::new("This app runs as administrator, so it cannot be closed from here."));
    }
    if !framed {
        for other in open_windows() {
            if other.process == id && other.window != front.window && may_close(&other, own) {
                ask_to_close(other.window);
            }
        }
    }
    let window = front.window;
    std::thread::spawn(move || {
        let limit = Instant::now() + Duration::from_secs(10);
        let ended = || unsafe {
            let window = handle(window);
            WaitForSingleObject(process.get(), 100) == WAIT_OBJECT_0
                || (framed && (!IsWindow(Some(window)).as_bool() || !IsWindowVisible(window).as_bool() || is_cloaked(window)))
        };
        while !ended() {
            if Instant::now() > limit {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(300));
        let _ = shell_open(&start, "", false, "");
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rutova_core::search::commands::{COMMANDS, RUTOVA};
    use rutova_core::search::{Item, ItemKind};

    #[test]
    fn every_listed_id_is_known() {
        for id in COMMANDS.iter().chain(RUTOVA).map(|c| c.id).chain(SETTINGS_PAGES.iter().map(|p| p.0)) {
            assert!(known(id), "{id}");
        }
        assert_eq!(action("rutova:page:start"), Some(Action::Rutova(Some("start"))));
        for id in [
            "", "cmd:", "cmd:format", "rutova:page:", "rutova:page:a b", "rutova:page:--capture", "rutova:page:x\" y",
            "ms-settings:nothing", "app:Chrome",
        ] {
            assert!(!known(id), "{id}");
        }
    }

    fn app(target: &str, store: bool, path: Option<&str>) -> App {
        let item = Item { id: format!("app:{target}"), title: "x".into(), kind: ItemKind::App, words: Vec::new() };
        App { item, target: target.into(), store, path: path.map(Into::into) }
    }

    #[test]
    fn a_missing_app_gives_a_plain_error() {
        let gone = "This app is no longer there.";
        let missing = "C:\\nothing here\\at all.exe";
        for target in ["", "Nothing.Here.At.All", "Nothing_8wekyb3d8bbwe!App", missing, "a\0b"] {
            assert_eq!(open_app(&app(target, false, None), false).unwrap_err().message(), gone);
            assert_eq!(open_app(&app(target, false, None), true).unwrap_err().message(), gone);
        }
        assert_eq!(show_in_folder(&app("x", false, Some(missing))).unwrap_err().message(), gone);
    }

    #[test]
    fn store_apps_have_no_admin_and_no_folder() {
        let store = app("Nothing_8wekyb3d8bbwe!App", true, Some("C:\\Windows"));
        assert!(open_app(&store, true).unwrap_err().message().contains("administrator"));
        assert!(show_in_folder(&store).unwrap_err().message().contains("folder"));
        assert!(show_in_folder(&app("steam://rungameid/1", false, None)).is_err());
    }

    #[test]
    fn only_web_addresses_open() {
        assert!(is_web("https://github.com/a?b=c") && is_web("HTTP://a.b"));
        for no in [
            "", "https://", "http://", "file:///c:/x", "ms-settings:", "calc.exe", "https://a b", "https://a\"b",
            "https://a\nb", "javascript:1", "éééééé",
        ] {
            assert!(!is_web(no), "{no}");
            assert!(open_address(no).is_err());
        }
    }

    fn window(number: isize, process: u32, program: &str, class: &str) -> Facts {
        Facts {
            window: number,
            process,
            program: format!("c:\\x\\{program}"),
            class: class.into(),
            visible: true,
            ..Default::default()
        }
    }

    #[test]
    fn quit_all_leaves_the_shell_rutova_and_hidden_windows_alone() {
        let normal = window(1, 10, "notepad.exe", "Notepad");
        let mut all = vec![
            normal.clone(),
            window(2, 20, "explorer.exe", "CabinetWClass"),
            window(3, 20, "explorer.exe", "Shell_TrayWnd"),
            window(4, 20, "explorer.exe", "Progman"),
            window(5, 20, "explorer.exe", "WorkerW"),
            window(6, 30, "rutova.exe", "RutovaControl"),
            window(7, 31, "rutova.runtime.exe", "x"),
            window(8, 32, "rutova.search.exe", "x"),
            window(9, 99, "something.exe", "x"),
            window(10, 40, "textinputhost.exe", "x"),
            window(11, 41, "other.exe", "Windows.UI.Core.CoreWindow"),
        ];
        let odd = [
            Facts { visible: false, ..normal.clone() },
            Facts { owned: true, ..normal.clone() },
            Facts { tool: true, ..normal.clone() },
            Facts { cloaked: true, ..normal.clone() },
            Facts { blocked: true, ..normal.clone() },
            Facts { program: String::new(), ..normal },
        ];
        all.extend(odd.into_iter().enumerate().map(|(i, facts)| Facts { window: 100 + i as isize, ..facts }));
        assert_eq!(to_close(&all, 99, None), [1, 2]);
    }

    #[test]
    fn quit_others_keeps_the_whole_front_app() {
        let all = [
            window(1, 10, "browser.exe", "x"),
            window(2, 10, "browser.exe", "x"),
            window(3, 11, "browser.exe", "x"),
            window(4, 12, "notepad.exe", "x"),
            window(5, 13, FRAME_HOST, "ApplicationFrameWindow"),
            window(6, 13, FRAME_HOST, "ApplicationFrameWindow"),
        ];
        assert_eq!(to_close(&all, 99, Some(&all[0])), [4, 5, 6]);
        assert_eq!(to_close(&all, 99, Some(&all[4])), [1, 2, 3, 4, 6]);
    }

    #[test]
    fn reading_the_pc_changes_nothing_and_does_not_fail() {
        println!("hibernate: {}", can_hibernate());
        assert!(facts(HWND::default()).is_none());
        assert!(needs_its_start_words("c:\\java\\bin\\javaw.exe") && !needs_its_start_words("c:\\x\\notepad.exe"));
    }
}
