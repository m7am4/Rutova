use crate::build::safe_link;
use crate::json::Json;

/// In the background, and while the app is in front.
pub const CHECK_INTERVAL_SECS: u64 = 60 * 60;
pub const APP_CHECK_SECS: u64 = 5 * 60;
pub const SETUP_NAME: &str = "Rutova-Setup.exe";

/// The installer that belongs to a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupFile {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub notes: String,
    pub details: Vec<String>,
    pub setup: Option<SetupFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateState {
    pub last_checked_unix: u64,
    pub last_notified_version: String,
    pub available: Option<UpdateInfo>,
}

/// Parse `major.minor[.patch]` strictly (no pre-release or build metadata suffixes).
pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw.trim();
    let body = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    if body.is_empty() {
        return None;
    }
    let mut parts = body.split('.');
    let major_s = parts.next()?;
    let minor_s = parts.next()?;
    let patch_s = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let parse_num = |s: &str| -> Option<u32> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok()
    };
    let major = parse_num(major_s)?;
    let minor = parse_num(minor_s)?;
    let patch = match patch_s {
        Some(s) => parse_num(s)?,
        None => 0,
    };
    Some((major, minor, patch))
}

pub fn normalize_version(raw: &str) -> Option<String> {
    let (maj, min, pat) = parse_semver(raw)?;
    Some(format!("{maj}.{min}.{pat}"))
}

pub fn short_version(raw: &str) -> String {
    match parse_semver(raw) {
        Some((maj, min, 0)) => format!("{maj}.{min}"),
        Some((maj, min, pat)) => format!("{maj}.{min}.{pat}"),
        None => raw
            .trim()
            .trim_start_matches(['v', 'V'])
            .to_string(),
    }
}

pub fn is_newer(current: &str, remote: &str) -> bool {
    matches!(
        (parse_semver(remote), parse_semver(current)),
        (Some(r), Some(c)) if r > c
    )
}

fn strip_inline_markdown(raw: &str) -> String {
    let clean_raw = raw.trim_start_matches('\u{feff}');
    let mut unlinked = String::with_capacity(clean_raw.len());
    let mut rest = clean_raw;
    while let Some(open) = rest.find('[') {
        unlinked.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(mid) = after_open.find("](") {
            let label = &after_open[..mid];
            let after_mid = &after_open[mid + 2..];
            if let Some(close) = after_mid.find(')') {
                let target = after_mid[..close].trim();
                if !label.is_empty()
                    && (target.starts_with("http://")
                        || target.starts_with("https://")
                        || target.starts_with('#')
                        || target.ends_with(".md"))
                {
                    unlinked.push_str(label);
                    rest = &after_mid[close + 1..];
                    continue;
                }
            }
        }
        unlinked.push('[');
        rest = after_open;
    }
    unlinked.push_str(rest);

    let mut collapsed = String::with_capacity(unlinked.len());
    let mut last_space = true;
    for ch in unlinked.chars() {
        if ch.is_control() || matches!(ch, '*' | '`') {
            if ch == '`' || ch == '*' {
                continue;
            }
            if !last_space {
                collapsed.push(' ');
                last_space = true;
            }
            continue;
        }
        if ch.is_whitespace() {
            if !last_space {
                collapsed.push(' ');
                last_space = true;
            }
        } else {
            collapsed.push(ch);
            last_space = false;
        }
    }
    collapsed.trim().to_string()
}

fn truncate_clean(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(3);
    let mut prefix: String = chars[..keep].iter().collect();
    if let Some(space) = prefix.rfind(' ') {
        if space >= keep / 2 {
            prefix.truncate(space);
        }
    }
    format!("{}...", prefix.trim_end_matches([' ', '.', ',', ';', ':']))
}

fn is_version_only_heading(cleaned: &str) -> bool {
    let lower = cleaned.trim().to_ascii_lowercase();
    let rest = lower
        .strip_prefix("rutova")
        .unwrap_or(lower.as_str())
        .trim_start_matches([' ', '-', '—', ':', 'v']);
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '.')
}

fn clean_notes(raw: &str) -> String {
    let clean_raw = raw.trim_start_matches('\u{feff}');
    let mut candidates = clean_raw.lines().filter_map(|line| {
        let stripped = line
            .trim()
            .trim_start_matches(['#', '*', '-', '>', ' '])
            .trim();
        let cleaned = strip_inline_markdown(stripped);
        if cleaned.is_empty()
            || cleaned.starts_with('|')
            || cleaned.chars().all(|c| c == '-' || c == '—' || c == '=')
        {
            None
        } else {
            Some(cleaned)
        }
    });
    let first = candidates.next().unwrap_or_default();
    let chosen = if is_version_only_heading(&first) {
        candidates.next().unwrap_or(first)
    } else {
        first
    };
    truncate_clean(&chosen, 150)
}

pub fn extract_highlights(raw: &str) -> Vec<String> {
    let clean_raw = raw.trim_start_matches('\u{feff}');
    let headline = clean_notes(clean_raw);
    let mut in_code = false;
    let mut out = Vec::new();
    for line in clean_raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.is_empty() || trimmed.starts_with('|') || trimmed.starts_with('>') {
            continue;
        }
        let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
            .or_else(|| trimmed.strip_prefix("• "))
        else {
            continue;
        };
        let lower = rest.to_ascii_lowercase();
        if lower.contains(".exe")
            || lower.contains(".zip")
            || lower.contains(".deb")
            || lower.contains(".tar.gz")
            || lower.contains(".appimage")
            || lower.contains("sha256sums")
        {
            continue;
        }
        let cleaned = strip_inline_markdown(rest);
        if cleaned.len() < 8
            || cleaned.eq_ignore_ascii_case(&headline)
            || out
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&cleaned))
        {
            continue;
        }
        out.push(truncate_clean(&cleaned, 110));
        if out.len() >= 6 {
            break;
        }
    }
    out
}

/// Rewrites raw GitHub API release URLs (`https://api.github.com/repos/<owner>/<repo>/...`) into the human-readable GitHub Releases webpage URL.
pub fn sanitize_release_url(raw: &str, version: &str) -> String {
    let trimmed = raw.trim();
    const API_PREFIX: &str = "https://api.github.com/repos/";
    if trimmed.len() >= API_PREFIX.len()
        && trimmed[..API_PREFIX.len()].eq_ignore_ascii_case(API_PREFIX)
    {
        let rest = &trimmed[API_PREFIX.len()..];
        let mut segments = rest.split('/').filter(|s| !s.is_empty());
        if let (Some(owner), Some(repo)) = (segments.next(), segments.next()) {
            let valid_seg = |s: &str| {
                !s.is_empty()
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            };
            if valid_seg(owner) && valid_seg(repo) {
                if let Some(norm) = normalize_version(version) {
                    return format!("https://github.com/{owner}/{repo}/releases/tag/v{norm}");
                }
                return format!("https://github.com/{owner}/{repo}/releases/latest");
            }
        }
    }
    trimmed.to_string()
}

fn setup_file(url: &str, digest: &str, size: f64) -> Option<SetupFile> {
    let sha256 = digest.trim().to_ascii_lowercase();
    let sha256 = sha256.strip_prefix("sha256:").unwrap_or(&sha256);
    let whole = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    (whole && size >= 1.0 && size <= MAX_SETUP_BYTES as f64).then(|| SetupFile {
        url: url.trim().to_string(),
        sha256: sha256.to_string(),
        size: size as u64,
    })
}

pub const MAX_SETUP_BYTES: u64 = 64 * 1024 * 1024;

/// Finds the installer among the files of a release.
fn find_setup(doc: &Json) -> Option<SetupFile> {
    let asset = doc
        .get("assets")?
        .as_array()?
        .iter()
        .find(|asset| asset.str_field("name") == Some(SETUP_NAME))?;
    setup_file(
        asset.str_field("browser_download_url")?,
        asset.str_field("digest")?,
        asset.num_field("size")?,
    )
}

/// Only files of this project's own releases may be installed.
pub fn is_own_release_file(url: &str, update_url: &str) -> bool {
    let Some(rest) = update_url.strip_prefix("https://api.github.com/repos/") else {
        return false;
    };
    let mut parts = rest.split('/');
    let (Some(owner), Some(repo)) = (parts.next(), parts.next()) else {
        return false;
    };
    safe_link(url)
        && !url.contains("..")
        && url.starts_with(&format!("https://github.com/{owner}/{repo}/releases/download/"))
}

/// Supports both raw GitHub Releases API JSON (`tag_name`, `html_url`, `body`) and the compact Cloudflare Worker JSON (`version`, `url`, `notes`).
pub fn parse_release_manifest(body: &str) -> Option<UpdateInfo> {
    let doc = Json::parse(body).ok()?;
    if !doc.is_object() {
        return None;
    }
    if doc.bool_field("draft") == Some(true) || doc.bool_field("prerelease") == Some(true) {
        return None;
    }
    let version_raw = doc
        .str_field("version")
        .or_else(|| doc.str_field("tag_name"))?;
    let version = normalize_version(version_raw)?;
    let raw_url = doc
        .str_field("html_url")
        .or_else(|| doc.str_field("url"))?;
    let url = sanitize_release_url(raw_url, &version);
    if !safe_link(&url) {
        return None;
    }
    let notes_raw = doc
        .str_field("notes")
        .or_else(|| doc.str_field("body"))
        .unwrap_or("");
    let notes = clean_notes(notes_raw);
    let details = extract_highlights(notes_raw);
    Some(UpdateInfo {
        version,
        url,
        notes,
        details,
        setup: find_setup(&doc),
    })
}

/// `every`: seconds between two checks. A clock that was set back never blocks them.
pub fn should_check(state: &UpdateState, now_unix: u64, every: u64) -> bool {
    now_unix < state.last_checked_unix || now_unix - state.last_checked_unix >= every
}

impl UpdateState {
    pub fn to_json(&self) -> Json {
        let mut root = Json::object();
        root.set("last_checked_unix", self.last_checked_unix as f64)
            .set("last_notified_version", self.last_notified_version.as_str());
        if let Some(info) = &self.available {
            let mut av = Json::object();
            av.set("version", info.version.as_str())
                .set("url", info.url.as_str())
                .set("notes", info.notes.as_str());
            if !info.details.is_empty() {
                let mut arr = Json::array();
                for item in info.details.iter().take(6) {
                    arr.push(Json::from(item.as_str()));
                }
                av.set("details", arr);
            }
            if let Some(setup) = &info.setup {
                let mut file = Json::object();
                file.set("url", setup.url.as_str())
                    .set("sha256", setup.sha256.as_str())
                    .set("size", setup.size as f64);
                av.set("setup", file);
            }
            root.set("available", av);
        } else {
            root.set("available", Json::Null);
        }
        root
    }

    pub fn from_json(doc: &Json) -> Self {
        let last_checked_unix = doc
            .num_field("last_checked_unix")
            .filter(|v| *v >= 0.0 && v.is_finite())
            .map(|v| v as u64)
            .unwrap_or(0);
        let last_notified_version = doc
            .str_field("last_notified_version")
            .unwrap_or("")
            .trim()
            .to_string();
        let available = doc.get("available").and_then(|node| {
            let version = normalize_version(node.str_field("version")?)?;
            let url = sanitize_release_url(node.str_field("url")?, &version);
            if !safe_link(&url) {
                return None;
            }
            let notes = node.str_field("notes").unwrap_or("").trim().to_string();
            let details = node
                .get("details")
                .and_then(Json::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                        .map(str::to_string)
                        .take(6)
                        .collect()
                })
                .unwrap_or_default();
            let setup = node.get("setup").and_then(|file| {
                setup_file(file.str_field("url")?, file.str_field("sha256")?, file.num_field("size")?)
            });
            Some(UpdateInfo {
                version,
                url,
                notes,
                details,
                setup,
            })
        });
        Self {
            last_checked_unix,
            last_notified_version,
            available,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_installer_of_a_release_is_found_and_kept() {
        let sha = "ab".repeat(32);
        let body = |name: &str, digest: &str| {
            format!(
                r#"{{"tag_name":"v3.0.6","html_url":"https://github.com/m7am4/Rutova/releases/tag/v3.0.6","body":"x","assets":[{{"name":"{name}","size":4156416,"digest":"{digest}","browser_download_url":"https://github.com/m7am4/Rutova/releases/download/v3.0.6/Rutova-Setup.exe"}}]}}"#
            )
        };
        let info = parse_release_manifest(&body(SETUP_NAME, &format!("sha256:{sha}"))).unwrap();
        let setup = info.setup.clone().unwrap();
        assert_eq!((setup.sha256.as_str(), setup.size), (sha.as_str(), 4_156_416));
        for (name, digest) in [("Other.exe", sha.as_str()), (SETUP_NAME, "sha256:12"), (SETUP_NAME, "")] {
            assert_eq!(parse_release_manifest(&body(name, digest)).unwrap().setup, None);
        }
        let state = UpdateState { available: Some(info), ..Default::default() };
        let again = UpdateState::from_json(&Json::parse(&state.to_json().dump()).unwrap());
        assert_eq!(again, state);
    }

    #[test]
    fn only_our_own_release_files_are_accepted() {
        let api = "https://api.github.com/repos/m7am4/Rutova/releases/latest";
        let ok = "https://github.com/m7am4/Rutova/releases/download/v3.0.6/Rutova-Setup.exe";
        assert!(is_own_release_file(ok, api));
        for bad in [
            "https://github.com/someone/Rutova/releases/download/v3.0.6/Rutova-Setup.exe",
            "https://github.com/m7am4/Rutova/releases/download/../../../x/y.exe",
            "http://github.com/m7am4/Rutova/releases/download/v3.0.6/Rutova-Setup.exe",
            "https://github.com.example.com/m7am4/Rutova/releases/download/v3.0.6/a.exe",
        ] {
            assert!(!is_own_release_file(bad, api), "{bad}");
        }
        assert!(!is_own_release_file(ok, "https://example.com/latest.json"));
    }

    #[test]
    fn semver_parsing_and_ordering() {
        assert_eq!(parse_semver("2.1.0"), Some((2, 1, 0)));
        assert_eq!(parse_semver("v2.10.3"), Some((2, 10, 3)));
        assert_eq!(parse_semver("V2.2"), Some((2, 2, 0)));
        assert_eq!(parse_semver("2.2.0-rc1"), None);
        assert_eq!(parse_semver("invalid"), None);
        assert_eq!(short_version("2.1.0"), "2.1");
        assert_eq!(short_version("v2.2.0"), "2.2");
        assert_eq!(short_version("2.2.1"), "2.2.1");

        assert!(is_newer("2.1.0", "2.2.0"));
        assert!(is_newer("2.1.0", "v2.1.1"));
        assert!(is_newer("2.1.0", "2.10.0"));
        assert!(!is_newer("2.1.0", "2.1.0"));
        assert!(!is_newer("2.1.0", "2.0.9"));
        assert!(!is_newer("2.1.0", "2.2.0-beta.1"));
    }

    #[test]
    fn cloudflare_and_github_manifests_parse_safely() {
        let cf = r####"{"version":"2.2.0","url":"https://github.com/m7am4/Rutova/releases/latest","notes":"### Performance update\nFaster shader load"}"####;
        let info = parse_release_manifest(cf).expect("cf manifest");
        assert_eq!(info.version, "2.2.0");
        assert_eq!(
            info.url,
            "https://github.com/m7am4/Rutova/releases/latest"
        );
        assert_eq!(info.notes, "Performance update");

        let gh = r#"{"tag_name":"v3.0.0","url":"https://api.github.com/repos/m7am4/Rutova/releases/489976076","html_url":"https://github.com/m7am4/Rutova/releases/tag/v3.0.0","body":"\uFEFF## Rutova 3.0.0\nAdaptive CPU Engine, Glass Taskbar, 31 Widgets & Smooth Crossfade!\n\n### Highlights\n- **Adaptive Engine:** Auto-scales GPU/CPU budget on older laptops.\n- **Smooth Crossfade:** Hardware transition between wallpapers (#9).\n- `Rutova-3.0.0-Setup.exe` — Windows installer\n- See [CHANGELOG.md](https://github.com/m7am4/Rutova/blob/main/CHANGELOG.md) for more.","draft":false,"prerelease":false}"#;
        let info_gh = parse_release_manifest(gh).expect("gh manifest");
        assert_eq!(info_gh.version, "3.0.0");
        assert_eq!(
            info_gh.url,
            "https://github.com/m7am4/Rutova/releases/tag/v3.0.0"
        );
        assert_eq!(
            info_gh.notes,
            "Adaptive CPU Engine, Glass Taskbar, 31 Widgets & Smooth Crossfade!"
        );
        assert_eq!(info_gh.details.len(), 3);
        assert_eq!(
            info_gh.details[0],
            "Adaptive Engine: Auto-scales GPU/CPU budget on older laptops."
        );
        assert_eq!(
            info_gh.details[2],
            "See CHANGELOG.md for more."
        );

        let unsafe_url = r#"{"version":"2.9.0","url":"http://127.0.0.1/evil.exe"}"#;
        assert!(parse_release_manifest(unsafe_url).is_none());

        let draft = r#"{"tag_name":"v2.9.0","html_url":"https://github.com/m7am4/Rutova/releases","draft":true}"#;
        assert!(parse_release_manifest(draft).is_none());
    }

    #[test]
    fn update_state_json_round_trip() {
        let state = UpdateState {
            last_checked_unix: 1_796_750_000,
            last_notified_version: "2.2.0".into(),
            available: Some(UpdateInfo {
                version: "2.2.0".into(),
                url: "https://github.com/m7am4/Rutova/releases/latest".into(),
                notes: "New release".into(),
                details: vec![
                    "Smooth crossfade transitions".into(),
                    "Adaptive efficiency engine".into(),
                ],
                setup: None,
            }),
        };
        let dumped = state.to_json().dump();
        let parsed = UpdateState::from_json(&Json::parse(&dumped).unwrap());
        assert_eq!(parsed, state);
        assert!(!should_check(&parsed, 1_796_750_100, CHECK_INTERVAL_SECS));
        assert!(should_check(&parsed, 1_796_750_100 + CHECK_INTERVAL_SECS, CHECK_INTERVAL_SECS));
        assert!(should_check(&parsed, 1_796_750_100, 0));
    }

    #[test]
    fn v301_release_notes_parse_cleanly_for_v300_and_v210_clients() {
        let manifest = r###"{"tag_name":"v3.0.1","html_url":"https://github.com/m7am4/Rutova/releases/tag/v3.0.1","body":"## Bug-Fix Update: Start Menu & Phone Link Clipping, Multi-Monitor HUD & Stability\n\n### Fixes in 3.0.1\n- Start Menu & Phone Link (#17): Fixed left/right/bottom clipping across DPIs and companion panels.\n- Multi-Monitor HUD (#17): Live taskbar bounds prevent overlapping Start, Search, and Widgets.\n- Smart App Control (#17): Clean policy-block fallback, tray notice, and unblocked installs.\n- Single-Instance Activation: Reliable Studio window focus when runtime is already running.\n- Recent Fixes (#10-#12): RustyFiles compatibility, radial wheel auto-hide, and portrait displays.\n\n### Downloads\n| File | Platform / Purpose |\n| --- | --- |\n| `Rutova-3.0.1-Setup.exe` | Windows x64 installer |","draft":false,"prerelease":false}"###;
        let info = parse_release_manifest(manifest).expect("v3.0.1 manifest");
        assert_eq!(info.version, "3.0.1");
        assert!(is_newer("3.0.0", &info.version));
        assert!(is_newer("2.1.0", &info.version));
        assert_eq!(
            info.notes,
            "Bug-Fix Update: Start Menu & Phone Link Clipping, Multi-Monitor HUD & Stability"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#'));
        assert!(!info.notes.contains('*'));
        assert!(!info.notes.contains('`'));
        assert_eq!(info.details.len(), 5);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
    }

    #[test]
    fn v302_release_notes_parse_cleanly_for_v301_v300_and_v210_clients() {
        let manifest = r###"{"tag_name":"v3.0.2","html_url":"https://github.com/m7am4/Rutova/releases/tag/v3.0.2","body":"## Bug-Fix Update: Live Video Playback & Windows 10 Taskbar Fixes\n\n### Fixes in 3.0.2\n- Fixed live video & image startup when static wallpaper fails (#16).\n- Fixed black Windows 10 taskbar; all glass styles now work (#19).\n- Stored posters locally in AppData to avoid OneDrive & Spotlight blocks.\n- Clarified Windows 11 requirement on Start Menu controls in Studio (#19).\n- Includes all 3.0.1 fixes (Start Menu clipping, HUD overlap, stability).\n\n### Downloads\n| File | Platform / Purpose |\n| --- | --- |\n| `Rutova-3.0.2-Setup.exe` | Windows x64 installer |","draft":false,"prerelease":false}"###;
        let info = parse_release_manifest(manifest).expect("v3.0.2 manifest");
        assert_eq!(info.version, "3.0.2");
        assert!(is_newer("3.0.1", &info.version));
        assert!(is_newer("3.0.0", &info.version));
        assert!(is_newer("2.1.0", &info.version));
        assert_eq!(
            info.notes,
            "Bug-Fix Update: Live Video Playback & Windows 10 Taskbar Fixes"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#'));
        assert!(!info.notes.contains('*'));
        assert!(!info.notes.contains('`'));
        assert_eq!(info.details.len(), 5);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
    }

    #[test]
    fn github_api_url_never_overrides_html_url_and_cached_api_url_self_heals() {
        let gh_both = r###"{"tag_name":"v3.0.3","url":"https://api.github.com/repos/m7am4/Rutova/releases/489976076","html_url":"https://github.com/m7am4/Rutova/releases/tag/v3.0.3","body":"## Bug-Fix Update\n- Fixed update URL.","draft":false,"prerelease":false}"###;
        let info = parse_release_manifest(gh_both).expect("gh manifest with both urls");
        assert_eq!(
            info.url,
            "https://github.com/m7am4/Rutova/releases/tag/v3.0.3"
        );

        let gh_api_only = r###"{"tag_name":"v3.0.3","url":"https://api.github.com/repos/m7am4/Rutova/releases/489976076","body":"## Bug-Fix Update\n- Fixed update URL.","draft":false,"prerelease":false}"###;
        let info_api = parse_release_manifest(gh_api_only).expect("api-only manifest");
        assert_eq!(
            info_api.url,
            "https://github.com/m7am4/Rutova/releases/tag/v3.0.3"
        );

        let cached = Json::parse(r#"{"available":{"version":"3.0.2","url":"https://api.github.com/repos/m7am4/Rutova/releases/489976076","notes":"Update"},"last_checked_unix":1,"last_notified_version":"3.0.0"}"#).unwrap();
        let healed = UpdateState::from_json(&cached);
        assert_eq!(
            healed.available.expect("healed available").url,
            "https://github.com/m7am4/Rutova/releases/tag/v3.0.2"
        );

        assert_eq!(
            sanitize_release_url(
                "https://api.github.com/repos/m7am4/Rutova/releases/489976076",
                ""
            ),
            "https://github.com/m7am4/Rutova/releases/latest"
        );
    }

    #[test]
    fn v303_release_notes_parse_cleanly_for_v302_v301_v300_and_v210_clients() {
        let manifest = r###"{"tag_name":"v3.0.3","url":"https://api.github.com/repos/m7am4/Rutova/releases/999999","html_url":"https://github.com/m7am4/Rutova/releases/tag/v3.0.3","body":"## Bug-Fix Update: Update Link Fix, Live Video & Windows 10 Taskbar\n\n### Fixes in 3.0.3\n- Fixed Update button opening raw GitHub API JSON instead of release page.\n- Auto-heals cached update links so tray and Studio open GitHub Releases.\n- Includes all 3.0.2 fixes: live video startup (#16) and Win10 taskbar (#19).\n- Includes all 3.0.1 fixes: Start Menu clipping, HUD overlap, and stability.\n\n### Downloads\n| File | Platform / Purpose |\n| --- | --- |\n| `Rutova-3.0.3-Setup.exe` | Windows x64 installer |","draft":false,"prerelease":false}"###;
        let info = parse_release_manifest(manifest).expect("v3.0.3 manifest");
        assert_eq!(info.version, "3.0.3");
        assert_eq!(
            info.url,
            "https://github.com/m7am4/Rutova/releases/tag/v3.0.3"
        );
        assert!(is_newer("3.0.2", &info.version));
        assert!(is_newer("3.0.1", &info.version));
        assert!(is_newer("3.0.0", &info.version));
        assert!(is_newer("2.1.0", &info.version));
        assert_eq!(
            info.notes,
            "Bug-Fix Update: Update Link Fix, Live Video & Windows 10 Taskbar"
        );
        assert!(info.notes.chars().count() <= 117);
        assert!(!info.notes.contains("..."));
        assert!(!info.notes.contains('#'));
        assert!(!info.notes.contains('*'));
        assert!(!info.notes.contains('`'));
        assert_eq!(info.details.len(), 4);
        for d in &info.details {
            assert!(!d.contains("..."), "unexpected truncation: {d}");
            assert!(!d.starts_with('#') && !d.contains('*') && !d.contains('`'));
        }
    }
}
