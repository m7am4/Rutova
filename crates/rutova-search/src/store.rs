//! The files of the search bar in Rutova's data folder.

use rutova_core::search::focus::Rooms;
use rutova_core::search::shelf::Shelf;
use rutova_core::search::tiles::Room;
use rutova_core::search::{SearchBook, SearchSettings};
use rutova_core::Json;
use rutova_win::fileio::{read_json, write_json};
use std::collections::BTreeMap;
use std::path::PathBuf;

const MOST: usize = 512 * 1024;

pub struct Store {
    folder: PathBuf,
}

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn settings(&self) -> SearchSettings {
        read_json(&self.folder.join("search.json"), MOST)
            .and_then(|value| SearchSettings::parse(&value))
            .unwrap_or_default()
    }

    /// A damaged book is put aside and a new one started.
    pub fn book(&self) -> SearchBook {
        let path = self.folder.join("search-book.json");
        if !path.exists() {
            return SearchBook::default();
        }
        read_json(&path, MOST).and_then(|value| SearchBook::parse(&value)).unwrap_or_else(|_| {
            let _ = std::fs::rename(&path, self.folder.join("search-book.bad.json"));
            SearchBook::default()
        })
    }

    pub fn folder(&self) -> PathBuf {
        self.folder.clone()
    }

    /// Snippets and quicklinks.
    pub fn shelf(&self) -> Shelf {
        let path = self.folder.join("search-shelf.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            if path.exists() {
                let _ = std::fs::rename(&path, self.folder.join("search-shelf.bad.json"));
            }
            return Shelf::default();
        };
        Json::parse(&text).ok().and_then(|value| Shelf::parse(&value).ok()).unwrap_or_else(|| {
            let _ = std::fs::rename(&path, self.folder.join("search-shelf.bad.json"));
            Shelf::default()
        })
    }

    pub fn save_shelf(&self, shelf: &Shelf) -> bool {
        write_json(&self.folder.join("search-shelf.json"), &shelf.json()).is_ok()
    }

    /// The user's window sizes and layouts.
    pub fn room(&self) -> Room {
        let path = self.folder.join("search-windows.json");
        if !path.exists() {
            return Room::default();
        }
        read_json(&path, 4 * MOST).and_then(|value| Room::parse(&value)).unwrap_or_else(|_| {
            let _ = std::fs::rename(&path, self.folder.join("search-windows.bad.json"));
            Room::default()
        })
    }

    pub fn save_room(&self, room: &Room) -> bool {
        write_json(&self.folder.join("search-windows.json"), &room.json()).is_ok()
    }

    /// The user's focus groups.
    pub fn rooms(&self) -> Rooms {
        let path = self.folder.join("search-focus.json");
        if !path.exists() {
            return Rooms::default();
        }
        read_json(&path, 4 * MOST).and_then(|value| Rooms::parse(&value)).unwrap_or_else(|_| {
            let _ = std::fs::rename(&path, self.folder.join("search-focus.bad.json"));
            Rooms::default()
        })
    }

    pub fn save_rooms(&self, rooms: &Rooms) -> bool {
        write_json(&self.folder.join("search-focus.json"), &rooms.json()).is_ok()
    }

    /// Which cards are shown and the languages of translations.
    pub fn online(&self) -> Json {
        read_json(&self.folder.join("search-online.json"), MOST).unwrap_or_else(|_| Json::object())
    }

    pub fn save_online(&self, value: &Json) -> bool {
        write_json(&self.folder.join("search-online.json"), value).is_ok()
    }

    /// The money rates of last time, for when there is no connection.
    pub fn rates(&self) -> Json {
        read_json(&self.folder.join("search-rates.json"), MOST).unwrap_or_else(|_| Json::object())
    }

    pub fn save_rates(&self, value: &Json) {
        let _ = write_json(&self.folder.join("search-rates.json"), value);
    }

    pub fn save_book(&self, book: &SearchBook) {
        let _ = write_json(&self.folder.join("search-book.json"), &book.json());
    }

    /// Tells the Rutova window whether Windows gave us the shortcut, and what the apps are called.
    pub fn save_state(&self, shortcut: &str, works: bool, names: BTreeMap<String, String>) {
        let mut value = Json::object();
        let mut known = Json::object();
        for (id, name) in &names {
            known.set(id, name.as_str());
        }
        value.set("names", known);
        value.set("shortcut", shortcut);
        value.set("works", works);
        let path = self.folder.join("search-state.json");
        if read_json(&path, MOST).ok().as_ref() != Some(&value) {
            let _ = write_json(&path, &value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_book_is_put_aside() {
        let folder = std::env::temp_dir().join(format!("rutova-search-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let store = Store::new(folder.clone());
        assert_eq!(store.book(), SearchBook::default());
        assert_eq!(store.settings(), SearchSettings::default());
        for broken in ["", "{\"aliases\":", "[1,2]", "\u{0}\u{0}"] {
            std::fs::write(folder.join("search-book.json"), broken).unwrap();
            assert_eq!(store.book(), SearchBook::default());
            assert!(folder.join("search-book.bad.json").exists());
            assert!(!folder.join("search-book.json").exists());
        }
        let mut book = SearchBook::default();
        book.used("app:a", 5);
        store.save_book(&book);
        assert_eq!(store.book(), book);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
