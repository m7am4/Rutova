//! The picture of a YouTube video, for browsers that give Windows only their own logo.

use crate::imaging::{still_from_png, Still};
use crate::web;
use rutova_core::Json;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, IsWindowVisible};

const MOST_PAGE: usize = 6 * 1024 * 1024;
const MOST_PICTURE: usize = 2 * 1024 * 1024;

type Found = ((String, String), Arc<Still>);
static LAST: Mutex<Option<Found>> = Mutex::new(None);

/// A logo has see-through corners, a cover or a thumbnail does not.
pub fn is_logo(still: &Still) -> bool {
    let (w, h) = (still.width as usize, still.height as usize);
    if w == 0 || still.pixels.len() < w * h * 4 {
        return true;
    }
    [0, w - 1, (h - 1) * w, h * w - 1].iter().any(|at| still.pixels[at * 4 + 3] < 8)
}

// Only what a window shows to be a YouTube video is ever looked up:

fn names_video(window: &str, title: &str) -> bool {
    !title.trim().is_empty() && window.contains(&format!("{} - YouTube", title.trim()))
}

pub fn is_on_youtube(title: &str) -> bool {
    struct Look<'a> {
        title: &'a str,
        found: bool,
    }
    unsafe extern "system" fn each(window: HWND, l: LPARAM) -> BOOL {
        let look = &mut *(l.0 as *mut Look);
        let mut text = [0u16; 512];
        if IsWindowVisible(window).as_bool() {
            let length = GetWindowTextW(window, &mut text).max(0) as usize;
            look.found = names_video(&String::from_utf16_lossy(&text[..length]), look.title);
        }
        BOOL::from(!look.found)
    }
    let mut look = Look { title, found: false };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut look as *mut Look as isize));
    }
    look.found
}

// Finding the video

/// The text right after `mark`, which is written as in JSON.
fn text_after(page: &str, mark: &str) -> Option<String> {
    let rest = &page[page.find(mark)? + mark.len()..];
    let mut escaped = false;
    let end = rest.bytes().position(|byte| {
        let ends = byte == b'"' && !escaped;
        escaped = byte == b'\\' && !escaped;
        ends
    })?;
    let list = Json::parse(&format!("[\"{}\"]", &rest[..end])).ok()?;
    list.as_array()?.first()?.as_str().map(str::to_string)
}

/// The id of the video with this title, first of all the one from `artist`.
fn video_id(page: &str, title: &str, artist: &str) -> Option<String> {
    let same = |a: &str, b: &str| a.split_whitespace().eq(b.split_whitespace());
    let mut other = None;
    for part in page.split("\"videoRenderer\":{\"videoId\":\"").skip(1) {
        let id = part.get(..11).filter(|id| id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        let (Some(id), Some(name)) = (id, text_after(part, "\"title\":{\"runs\":[{\"text\":\"")) else {
            continue;
        };
        if !same(&name, title) {
            continue;
        }
        let from = text_after(part, "\"longBylineText\":{\"runs\":[{\"text\":\"").unwrap_or_default();
        if same(from.trim_end_matches(" - Topic"), artist) {
            return Some(id.to_string());
        }
        other.get_or_insert_with(|| id.to_string());
    }
    other
}

fn find(title: &str, artist: &str, size: u32) -> Option<Still> {
    let asked = web::escaped(&format!("{title} {artist}"));
    let page = web::get(&format!("https://www.youtube.com/results?search_query={asked}"), "text/html", MOST_PAGE).ok()?;
    let id = video_id(&String::from_utf8_lossy(&page), title, artist)?;
    ["hq720", "mqdefault"].iter().find_map(|name| {
        let file = web::get(&format!("https://i.ytimg.com/vi/{id}/{name}.jpg"), "image/jpeg", MOST_PICTURE).ok()?;
        still_from_png(&file, size, size).ok()
    })
}

/// Looks for the picture on its own thread. The last one found is kept.
pub fn look_up(title: &str, artist: &str, size: u32) -> Receiver<Arc<Still>> {
    let (say, hear) = channel();
    let song = (title.to_string(), artist.to_string());
    let kept = LAST.lock().ok().and_then(|last| last.clone()).filter(|last| last.0 == song);
    if let Some((_, still)) = kept {
        let _ = say.send(still);
        return hear;
    }
    std::thread::spawn(move || {
        let _com = crate::widget_providers::MtaComGuard::enter();
        if let Some(still) = find(&song.0, &song.1, size).map(Arc::new) {
            if let Ok(mut last) = LAST.lock() {
                *last = Some((song, still.clone()));
            }
            let _ = say.send(still);
        }
    });
    hear
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_window_that_shows_the_video_counts() {
        assert!(names_video("(3) My Trip - YouTube - Brave", "My Trip"));
        assert!(!names_video("My Trip - Other Site - Brave", "My Trip"));
        assert!(!names_video(" - YouTube", " "));
    }

    #[test]
    fn the_video_from_the_same_channel_is_chosen() {
        let video = |id: &str, title: &str, from: &str| {
            format!(
                r#""videoRenderer":{{"videoId":"{id}","title":{{"runs":[{{"text":"{title}"}}]}},"longBylineText":{{"runs":[{{"text":"{from}"}}]}}}},"#
            )
        };
        let page = [
            video("aaaaaaaaaaa", "Another", "Me"),
            video("bbbbbbbbbbb", r#"The \"Big\" Trip"#, "Someone"),
            video("ccccccccccc", r#"The \"Big\" Trip"#, "Me"),
        ]
        .concat();
        assert_eq!(video_id(&page, "The \"Big\" Trip", "Me").as_deref(), Some("ccccccccccc"));
        assert_eq!(video_id(&page, "The \"Big\" Trip", "Nobody").as_deref(), Some("bbbbbbbbbbb"));
        assert_eq!(video_id(&page, "Missing", "Me"), None);
    }

    #[test]
    fn a_logo_is_told_from_a_picture() {
        let still = |alpha: u8| Still { id: 0, width: 2, height: 2, premultiplied: true, pixels: [9, 9, 9, alpha].repeat(4) };
        assert!(is_logo(&still(0)) && !is_logo(&still(255)));
    }

    #[test]
    #[ignore = "asks YouTube"]
    fn live_picture_of_a_video() {
        let _com = crate::widget_providers::MtaComGuard::enter();
        let still = find("Big Buck Bunny 60fps 4K - Official Blender Foundation Short Film", "Blender", 480).unwrap();
        assert_eq!((still.width, still.height), (480, 270));
    }
}
