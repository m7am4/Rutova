//! Everything the search bar knows that needs no Windows code.

pub mod book;
pub mod calc;
pub mod calendar;
pub mod clips;
pub mod commands;
pub mod edit;
pub mod emoji;
pub mod files;
pub mod focus;
pub mod idle;
pub mod keys;
pub mod notes;
pub mod online;
pub mod scripts;
pub mod winkey;
pub mod fill;
pub mod rank;
pub mod shelf;
pub mod tiles;

pub use book::{SearchBook, SearchSettings};
pub use rank::{fuzzy, home, search, Home};

/// Keys that may open the bar or run an item.
pub fn good_keys(keys: &crate::radial::TriggerBinding) -> bool {
    use crate::radial::{vk_allowed_standalone, TriggerKind};
    keys.ctrl || keys.alt || keys.win || matches!(keys.kind, TriggerKind::Key(vk) if vk_allowed_standalone(vk))
}

#[test]
fn shift_alone_takes_no_letter_away() {
    let keys = |ctrl, shift, vk| crate::radial::TriggerBinding::from_vk(ctrl, false, shift, false, vk).unwrap();
    assert!(!good_keys(&keys(false, true, 0x41)));
    assert!(!good_keys(&keys(false, true, 0x20)));
    assert!(good_keys(&keys(true, true, 0x41)));
    assert!(good_keys(&keys(false, true, 0x74)) && good_keys(&keys(false, false, 0x74)));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    App,
    Command,
    Rutova,
    Setting,
    Web,
    Tool,
    Snippet,
    Link,
    Window,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub kind: ItemKind,
    pub words: Vec<String>,
}
