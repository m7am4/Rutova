//! The commands, Windows settings pages and web searches the bar knows.

use super::tiles::TILES;
use super::{Item, ItemKind};

pub struct CommandInfo {
    pub id: &'static str,
    pub title: &'static str,
    pub words: &'static str,
    pub asks: Option<&'static str>,
}

const fn plain(id: &'static str, title: &'static str, words: &'static str) -> CommandInfo {
    CommandInfo { id, title, words, asks: None }
}

const fn asking(
    id: &'static str,
    title: &'static str,
    words: &'static str,
    question: &'static str,
) -> CommandInfo {
    CommandInfo { id, title, words, asks: Some(question) }
}

pub const COMMANDS: &[CommandInfo] = &[
    plain("cmd:lock", "Lock Screen", "win l"),
    plain("cmd:sleep", "Sleep", "suspend standby"),
    plain("cmd:hibernate", "Hibernate", ""),
    plain("cmd:sleep-displays", "Sleep Displays", "monitor screen off"),
    asking("cmd:restart", "Restart", "reboot", "Restart the PC?"),
    asking("cmd:shut-down", "Shut Down", "power off turn off", "Shut down the PC?"),
    asking("cmd:log-out", "Log Out", "sign out", "Log out of Windows?"),
    plain("cmd:screen-saver", "Screen Saver", ""),
    plain("cmd:play-pause", "Play or Pause", "music media"),
    plain("cmd:next-track", "Next Track", "music media skip"),
    plain("cmd:previous-track", "Previous Track", "music media back"),
    plain("cmd:mute", "Mute or Unmute Sound", "volume silent"),
    plain("cmd:volume-up", "Volume Up", "louder sound"),
    plain("cmd:volume-down", "Volume Down", "quieter sound"),
    plain("cmd:volume-0", "Volume 0%", "sound"),
    plain("cmd:volume-25", "Volume 25%", "sound"),
    plain("cmd:volume-50", "Volume 50%", "sound half"),
    plain("cmd:volume-75", "Volume 75%", "sound"),
    plain("cmd:volume-100", "Volume 100%", "sound full"),
    plain("cmd:mute-microphone", "Mute or Unmute Microphone", "mic"),
    plain("cmd:show-desktop", "Show Desktop", "minimise minimize windows"),
    plain("cmd:dark-mode", "Light or Dark Mode", "appearance theme"),
    plain("cmd:open-bin", "Open Recycle Bin", "trash"),
    asking("cmd:empty-bin", "Empty Recycle Bin", "trash", "Delete everything in the Recycle Bin for good?"),
    plain("cmd:hidden-files", "Show or Hide Hidden Files", "explorer"),
    asking("cmd:quit-all", "Quit All Apps", "close", "Close all open apps?"),
    asking("cmd:quit-others", "Quit All Apps Except the Front One", "close", "Close all other apps?"),
    plain("cmd:restart-front", "Restart the Front App", "reopen"),
];

pub const RUTOVA: &[CommandInfo] = &[
    plain("rutova:next", "Next Wallpaper", ""),
    plain("rutova:previous", "Previous Wallpaper", ""),
    plain("rutova:pause", "Pause or Resume Wallpaper", "stop play"),
    plain("rutova:mute", "Mute or Unmute Wallpaper", "sound"),
    plain("rutova:wheel", "Open App Wheel", "launcher"),
    plain("rutova:open", "Open Rutova", ""),
    plain("rutova:page:wallpaper", "Wallpaper Library", "rutova videos pictures"),
    plain("rutova:page:desktop", "Taskbar and Start Menu Styles", "rutova desktop app wheel"),
    plain("rutova:page:widgets", "Widgets", "rutova desktop clock weather"),
    plain("rutova:page:playlists", "Playlists", "rutova wallpaper"),
    plain("rutova:page:settings", "Rutova Settings", "preferences options"),
    plain("rutova:page:search", "Search Settings", "rutova shortcut alias hotkey"),
];

pub const TOOLS: &[CommandInfo] = &[
    plain("page:files", "Search Files", "find documents folders pictures"),
    plain("page:shots", "Search Screenshots", "pictures screen captures"),
    plain("page:clips", "Clipboard History", "copied copy paste"),
    plain("page:weather", "Weather", "forecast temperature rain today"),
    plain("page:translate", "Translate", "language dictionary words"),
    plain("page:schedule", "My Schedule", "calendar events agenda meetings today"),
    plain("new:calendar", "Add Calendar", "ics ical link google outlook icloud"),
    plain("page:cards", "Manage Widgets", "cards search bar weather events notes playing"),
    plain("notes:toggle", "Notes", "note write text window"),
    plain("notes:new", "New Note", "create write"),
    plain("page:notes", "Search Notes", "find"),
    plain("focus:start", "Start Focus Session", "block distractions work study timer pomodoro"),
    plain("focus:toggle", "Start or Finish Focus", "toggle session block"),
    plain("focus:pause", "Pause Focus Session", "break"),
    plain("focus:resume", "Resume Focus Session", "continue"),
    plain("focus:edit", "Change Focus Session", "edit time"),
    plain("focus:finish", "Finish Focus Session", "stop end complete"),
    plain("page:groups", "Search Focus Groups", "block apps sites category"),
    plain("new:group", "Create Focus Group", "block apps sites category new"),
    plain("new:script", "Create Script", "command new powershell python batch"),
    plain("scripts:open", "Open Scripts Folder", "commands"),
    plain("page:snippets", "Search Snippets", "text expand keyword"),
    plain("new:snippet", "Create Snippet", "text new"),
    plain("page:links", "Search Quicklinks", "bookmark url"),
    plain("new:link", "Create Quicklink", "bookmark url new"),
    plain("page:emoji", "Search Emoji & Symbols", "emoticon smiley character"),
    plain("new:size", "Create Window Size", "custom new resize"),
    plain("new:layout", "Save Window Layout", "new arrange workspace"),
    plain("import:snippets", "Import Snippets", "json file"),
    plain("export:snippets", "Export Snippets", "json file backup"),
    plain("import:links", "Import Quicklinks", "json file"),
    plain("export:links", "Export Quicklinks", "json file backup"),
];

pub const SETTINGS_PAGES: &[(&str, &str, &str)] = &[
    ("ms-settings:", "Windows Settings", "control panel"),
    ("ms-settings:bluetooth", "Bluetooth Settings", "devices"),
    ("ms-settings:printers", "Printer Settings", "scanners"),
    ("ms-settings:mousetouchpad", "Mouse Settings", "touchpad cursor"),
    ("ms-settings:typing", "Typing Settings", "keyboard"),
    ("ms-settings:display", "Display Settings", "screen monitor resolution scale"),
    ("ms-settings:nightlight", "Night Light Settings", "screen blue"),
    ("ms-settings:sound", "Sound Settings", "audio speaker microphone volume"),
    ("ms-settings:notifications", "Notification Settings", "focus do not disturb"),
    ("ms-settings:powersleep", "Power Settings", "battery sleep energy"),
    ("ms-settings:storagesense", "Storage Settings", "disk space"),
    ("ms-settings:multitasking", "Multitasking Settings", "snap desktops"),
    ("ms-settings:clipboard", "Clipboard Settings", "copy"),
    ("ms-settings:about", "About This PC", "name processor version"),
    ("ms-settings:network-status", "Network Settings", "internet"),
    ("ms-settings:network-wifi", "Wi-Fi Settings", "wifi wireless internet"),
    ("ms-settings:network-vpn", "VPN Settings", ""),
    ("ms-settings:network-airplanemode", "Aeroplane Mode Settings", "airplane flight"),
    ("ms-settings:personalization", "Personalisation Settings", "personalization theme"),
    ("ms-settings:colors", "Colour Settings", "color dark light"),
    ("ms-settings:lockscreen", "Lock Screen Settings", ""),
    ("ms-settings:taskbar", "Taskbar Settings", ""),
    ("ms-settings:fonts", "Font Settings", ""),
    ("ms-settings:appsfeatures", "Installed Apps", "uninstall remove programs"),
    ("ms-settings:defaultapps", "Default Apps", "browser open with"),
    ("ms-settings:startupapps", "Startup Apps", "autostart"),
    ("ms-settings:yourinfo", "Account Settings", "user profile"),
    ("ms-settings:signinoptions", "Sign-in Settings", "password pin hello"),
    ("ms-settings:dateandtime", "Date and Time Settings", "clock"),
    ("ms-settings:regionlanguage", "Language Settings", "region"),
    ("ms-settings:gaming-gamebar", "Game Bar Settings", "xbox"),
    ("ms-settings:easeofaccess", "Accessibility Settings", "ease of access"),
    ("ms-settings:privacy", "Privacy Settings", "permissions"),
    ("ms-settings:windowsupdate", "Windows Update", "check for updates"),
    ("ms-settings:troubleshoot", "Troubleshoot Settings", "fix problems"),
];

pub fn command(id: &str) -> Option<&'static CommandInfo> {
    COMMANDS.iter().chain(RUTOVA).chain(TOOLS).find(|command| command.id == id)
}

/// The name of everything that is built in, also of the window commands.
pub fn title(id: &str) -> Option<&'static str> {
    let tile = TILES.iter().find(|tile| tile.0 == id).map(|tile| tile.1);
    tile.or_else(|| command(id).map(|command| command.title))
}

/// Commands whose hotkeys also work while a full-screen app is in front.
pub fn works_in_full_screen(id: &str) -> bool {
    id.starts_with("cmd:volume-")
        || matches!(
            id,
            "cmd:play-pause" | "cmd:next-track" | "cmd:previous-track" | "cmd:mute" | "cmd:mute-microphone"
                | "win:full-screen" | "win:restore"
        )
}

/// Every built-in thing as an item of the list.
pub fn items(can_hibernate: bool) -> Vec<Item> {
    let words = |text: &str| -> Vec<String> {
        if text.is_empty() {
            Vec::new()
        } else {
            vec![text.to_string()]
        }
    };
    let mut out = Vec::new();
    for (list, kind) in [(TOOLS, ItemKind::Tool), (COMMANDS, ItemKind::Command), (RUTOVA, ItemKind::Rutova)] {
        for command in list {
            if command.id == "cmd:hibernate" && !can_hibernate {
                continue;
            }
            out.push(Item {
                id: command.id.into(),
                title: command.title.into(),
                kind,
                words: words(command.words),
            });
        }
    }
    for (id, title, more) in TILES {
        out.push(Item { id: (*id).into(), title: (*title).into(), kind: ItemKind::Window, words: words(more) });
    }
    for (address, title, more) in SETTINGS_PAGES {
        out.push(Item {
            id: (*address).into(),
            title: (*title).into(),
            kind: ItemKind::Setting,
            words: words(more),
        });
    }
    out
}

const ENDINGS: &[&str] = &[
    "com", "net", "org", "edu", "gov", "io", "dev", "app", "ai", "co", "me", "tv", "gg", "xyz", "info", "biz",
    "online", "site", "tech", "store", "shop", "cloud", "link", "page", "wiki", "news", "blog", "games", "eu",
    "uk", "us", "ca", "au", "nz", "ie", "de", "fr", "es", "it", "nl", "be", "ch", "at", "se", "no", "dk", "fi",
    "pt", "cz", "gr", "tr", "ru", "ua", "in", "jp", "cn", "kr", "sg", "my", "id", "ph", "th", "vn", "hk", "tw",
    "ae", "sa", "qa", "kw", "eg", "jo", "ma", "za", "ng", "ke", "br", "mx", "ar", "cl", "tt", "to", "sh", "fm",
];

/// The full address when `text` surely is one.
pub fn web_address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.len() > 2_000 || text.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"') {
        return None;
    }
    let small = text.to_ascii_lowercase();
    let (scheme, rest) = match small.split_once("://") {
        Some(("http" | "https", rest)) => (true, rest),
        Some(_) => return None,
        None => (false, small.as_str()),
    };
    let place = rest.split(['/', '?', '#']).next()?;
    if place.contains('@') || place.contains('\\') {
        return None;
    }
    let (host, port) = match place.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (place, None),
    };
    if port.is_some_and(|p| p.parse::<u16>().is_err()) {
        return None;
    }
    let parts: Vec<&str> = host.split('.').collect();
    let clean = parts.iter().all(|part| {
        !part.is_empty() && !part.starts_with('-') && part.chars().all(|c| c.is_alphanumeric() || c == '-')
    });
    if !clean {
        return None;
    }
    let known = parts.len() >= 2 && ENDINGS.contains(parts.last()?);
    if scheme {
        Some(text.to_string())
    } else if known {
        Some(format!("https://{text}"))
    } else if host == "localhost" && port.is_some() {
        Some(format!("http://{text}"))
    } else {
        None
    }
}

pub fn web_search(engine: &str, text: &str) -> String {
    let start = match engine {
        "bing" => "https://www.bing.com/search?q=",
        "duckduckgo" => "https://duckduckgo.com/?q=",
        "brave" => "https://search.brave.com/search?q=",
        _ => "https://www.google.com/search?q=",
    };
    let mut out = String::from(start);
    for byte in text.trim().chars().take(500).collect::<String>().bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_risky_commands_ask() {
        let asking: Vec<&str> = COMMANDS.iter().chain(RUTOVA).filter(|c| c.asks.is_some()).map(|c| c.id).collect();
        assert_eq!(
            asking,
            ["cmd:restart", "cmd:shut-down", "cmd:log-out", "cmd:empty-bin", "cmd:quit-all", "cmd:quit-others"]
        );
        assert!(asking.iter().all(|id| !works_in_full_screen(id)));
        assert!(works_in_full_screen("cmd:volume-up") && !works_in_full_screen("cmd:lock"));
    }

    #[test]
    fn ids_are_unique_and_hibernate_depends_on_the_pc() {
        let all = items(true);
        let ids: std::collections::BTreeSet<&str> = all.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids.len(), all.len());
        assert_eq!(items(false).len() + 1, all.len());
        assert!(command("cmd:lock").is_some() && command("cmd:nothing").is_none());
    }

    #[test]
    fn addresses_are_told_from_words_and_files() {
        assert_eq!(web_address("github.com").as_deref(), Some("https://github.com"));
        assert_eq!(web_address(" https://a.b/c ").as_deref(), Some("https://a.b/c"));
        assert_eq!(web_address("localhost:3000").as_deref(), Some("http://localhost:3000"));
        assert_eq!(web_address("bbc.co.uk/news?a=1").as_deref(), Some("https://bbc.co.uk/news?a=1"));
        for no in [
            "", "notes.", "file.txt", "main.rs", "3.5", "a b.com", "c:\\x.com", "file://x.com", "javascript://a.com",
            "me@site.com", ".com", "x.com\" /k calc", "https://", "..com",
        ] {
            assert_eq!(web_address(no), None, "{no}");
        }
    }

    #[test]
    fn a_web_search_is_escaped() {
        assert_eq!(web_search("google", "a b&c"), "https://www.google.com/search?q=a%20b%26c");
        assert_eq!(web_search("brave", "é\"").as_str(), "https://search.brave.com/search?q=%C3%A9%22");
        assert!(web_search("unknown", "x").starts_with("https://www.google.com/"));
        assert!(web_search("bing", &"ا".repeat(9_000)).len() < 4_000);
    }
}
