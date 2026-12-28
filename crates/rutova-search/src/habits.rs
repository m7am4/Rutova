//! How often apps are used.

use rutova_core::search::book::Used;
use std::collections::{BTreeMap, HashMap};
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
};

const MINUTES: f64 = 15.0;
const TO_1970: i64 = 11_644_473_600;

/// Windows keeps the names with every letter moved 13 places.
fn plain(name: &[u16]) -> String {
    let turn = |c: char, a: u8| char::from((c as u8 - a + 13) % 26 + a);
    char::decode_utf16(name.iter().copied())
        .map(|c| match c.unwrap_or('\u{fffd}') {
            c @ 'a'..='z' => turn(c, b'a'),
            c @ 'A'..='Z' => turn(c, b'A'),
            c => c,
        })
        .collect()
}

/// Starts, time in front and the last start.
fn count(data: &[u8]) -> Option<Used> {
    let number = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let ticks = i64::from_le_bytes(data.get(60..68)?.try_into().ok()?);
    let count = f64::from(number(4)?) + f64::from(number(12)?) / 60_000.0 / MINUTES;
    (ticks > 0 && count > 0.0).then_some(Used { count, last: ticks / 10_000_000 - TO_1970 })
}

/// What Windows knows about `apps`, given as their id here and their name there.
pub fn read<'a>(apps: impl Iterator<Item = (&'a str, &'a str)>) -> BTreeMap<String, Used> {
    let names: HashMap<String, &str> = apps.map(|(id, name)| (name.to_lowercase(), id)).collect();
    let mut found = BTreeMap::new();
    let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist\\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\\Count");
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path, None, KEY_QUERY_VALUE, &mut key) } != ERROR_SUCCESS {
        return found;
    }
    let mut name = [0u16; 1_024];
    for index in 0..10_000 {
        let (mut letters, mut data) = (name.len() as u32, [0u8; 128]);
        let mut size = data.len() as u32;
        let place = PWSTR(name.as_mut_ptr());
        let status = unsafe {
            RegEnumValueW(key, index, Some(place), &mut letters, None, None, Some(data.as_mut_ptr()), Some(&mut size))
        };
        if status == ERROR_MORE_DATA {
            continue;
        }
        if status != ERROR_SUCCESS {
            break;
        }
        let used = count(&data[..size as usize]);
        if let (Some(id), Some(used)) = (names.get(&plain(&name[..letters as usize]).to_lowercase()), used) {
            found.insert(id.to_string(), used);
        }
    }
    let _ = unsafe { RegCloseKey(key) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_counts_are_understood() {
        let hidden: Vec<u16> = "Oenir {7P5N}\\é.rkr".encode_utf16().collect();
        assert_eq!(plain(&hidden), "Brave {7C5A}\\é.exe");
        let mut data = [0u8; 72];
        data[4] = 2;
        data[12..16].copy_from_slice(&(30 * 60_000u32).to_le_bytes());
        assert_eq!(count(&data), None);
        data[60..68].copy_from_slice(&((TO_1970 + 50) * 10_000_000).to_le_bytes());
        assert_eq!(count(&data), Some(Used { count: 4.0, last: 50 }));
        assert_eq!(count(&data[..40]), None);
    }

    #[test]
    fn only_our_apps_are_kept() {
        let started = std::time::Instant::now();
        let found = read([("app:x", "No such app here")].into_iter());
        println!("read in {:?}", started.elapsed());
        assert!(found.is_empty());
    }

    /// Shows the order on this PC.
    #[test]
    #[ignore = "prints what is used on this PC"]
    fn live_habits() {
        let apps = crate::apps::list().unwrap();
        let found = read(apps.iter().map(|app| (&*app.item.id, &*app.target)));
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        let items: Vec<_> = apps.iter().map(|app| app.item.clone()).collect();
        let book = rutova_core::search::SearchBook { habits: found, ..Default::default() };
        let title = |index: &usize| items[*index].title.clone();
        println!("first screen: {:?}", rutova_core::search::home(&items, &book, now).suggestions.iter().map(title).collect::<Vec<_>>());
        for letter in 'a'..='z' {
            let best = rutova_core::search::search(&items, &letter.to_string(), &book, now, 3);
            println!("{letter}: {:?}", best.iter().map(title).collect::<Vec<_>>());
        }
    }
}
