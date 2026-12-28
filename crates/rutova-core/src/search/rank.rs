//! Finding items by a few letters, and the order they are shown in.

use super::{Item, ItemKind, SearchBook};

pub const HOME_ROWS: usize = 8;

/// Small letters without accents, so that `eclair` finds "Éclair".
pub(super) fn fold(text: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            '\u{300}'..='\u{36f}' | '\u{64b}'..='\u{652}' | '\u{640}' => {}
            'à'..='å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => out.push('c'),
            'ď' | 'đ' => out.push('d'),
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => out.push('e'),
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => out.push('g'),
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => out.push('i'),
            'ł' | 'ĺ' | 'ļ' | 'ľ' => out.push('l'),
            'ñ' | 'ń' | 'ņ' | 'ň' => out.push('n'),
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => out.push('o'),
            'ŕ' | 'ŗ' | 'ř' => out.push('r'),
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => out.push('s'),
            'ţ' | 'ť' | 'ț' => out.push('t'),
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ź' | 'ż' | 'ž' => out.push('z'),
            'ß' => out.extend(['s', 's']),
            'æ' => out.extend(['a', 'e']),
            'œ' => out.extend(['o', 'e']),
            'أ' | 'إ' | 'آ' => out.push('ا'),
            'ى' => out.push('ي'),
            'ة' => out.push('ه'),
            c => out.push(c),
        }
    }
    out
}

/// How well one word fits, or nothing when its letters are not there in order.
fn fit_word(word: &[char], text: &[char], starts: &[bool]) -> Option<i32> {
    const NONE: i32 = i32::MIN / 2;
    if word.is_empty() || word.len() > text.len() {
        return None;
    }
    let mut ends = vec![NONE; text.len()];
    for (i, letter) in word.iter().enumerate() {
        let mut next = vec![NONE; text.len()];
        let mut far = NONE;
        for j in 0..text.len() {
            if *letter == text[j] {
                let place = if j == 0 {
                    12
                } else if starts[j] {
                    10
                } else {
                    1
                };
                next[j] = if i == 0 {
                    place
                } else {
                    let joined = if j > 0 { ends[j - 1] + place.max(8) } else { NONE };
                    joined.max(far + place)
                };
            }
            if i > 0 {
                far = (far - 1).max(ends[j] - 1);
            }
        }
        ends = next;
    }
    let best = *ends.iter().max()?;
    (best >= word.len() as i32 * 3).then_some(best)
}

/// How well `query` fits `text`.
pub fn fuzzy(query: &str, text: &str) -> Option<i32> {
    fit(&fold(query), text)
}

fn fit(query: &[char], text: &str) -> Option<i32> {
    let name = fold(text);
    let starts: Vec<bool> = (0..name.len())
        .map(|j| j == 0 || !name[j].is_alphanumeric() || !name[j - 1].is_alphanumeric())
        .collect();
    let mut sum = 0;
    let mut words = 0;
    for word in query.split(|c| c.is_whitespace()).filter(|w| !w.is_empty()) {
        sum += fit_word(word, &name, &starts)?;
        words += 1;
    }
    if words == 0 {
        return None;
    }
    if name == query {
        sum += 40;
    } else if name.starts_with(query) {
        sum += 20;
    }
    Some(sum - (name.len() as i32 / 8).min(10))
}

/// Every word starts a word of the name or of its other words, as in "new snippet" for Create Snippet.
fn fit_mixed(query: &[char], item: &Item) -> Option<i32> {
    let mut words = query.split(|c| c.is_whitespace()).filter(|word| !word.is_empty()).peekable();
    let mut letters = 0;
    words.peek()?;
    for word in words {
        let starts = |text: &String| fold(text).split(|c| !c.is_alphanumeric()).any(|have| have.starts_with(word));
        if !std::iter::once(&item.title).chain(&item.words).any(starts) {
            return None;
        }
        letters += word.len() as i32;
    }
    Some(letters * 8)
}

/// Places in `items` that fit `query`, the best first.
pub fn search(items: &[Item], query: &str, book: &SearchBook, now: i64, limit: usize) -> Vec<usize> {
    let letters = fold(query.trim());
    if letters.is_empty() {
        return Vec::new();
    }
    let typed = query.trim().to_lowercase();
    let mut hits: Vec<(f64, usize)> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if book.hidden.contains(&item.id) {
            continue;
        }
        let by_name = fit(&letters, &item.title).map(f64::from);
        let by_word = item
            .words
            .iter()
            .filter_map(|word| fit(&letters, word))
            .max()
            .map(|score| f64::from(score) * 0.8);
        let by_alias = book.aliases.get(&item.id).and_then(|alias| {
            if *alias == typed {
                Some(10_000.0)
            } else {
                alias.starts_with(&typed).then_some(1_000.0)
            }
        });
        let mixed = match by_name.or(by_word).or(by_alias) {
            None => fit_mixed(&letters, item).map(|score| f64::from(score) * 0.8),
            Some(_) => None,
        };
        let Some(best) = [by_name, by_word, by_alias, mixed]
            .into_iter()
            .flatten()
            .reduce(f64::max)
        else {
            continue;
        };
        let app = if item.kind == ItemKind::App { 8.0 } else { 0.0 };
        hits.push((best + app + book.liking(&item.id, now), index));
    }
    hits.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| items[a.1].title.len().cmp(&items[b.1].title.len()))
            .then_with(|| items[a.1].title.cmp(&items[b.1].title))
    });
    hits.truncate(limit);
    hits.into_iter().map(|hit| hit.1).collect()
}

/// What an empty search shows.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Home {
    pub favourites: Vec<usize>,
    pub suggestions: Vec<usize>,
}

pub fn home(items: &[Item], book: &SearchBook, now: i64) -> Home {
    let favourites: Vec<usize> = book
        .favourites
        .iter()
        .filter_map(|id| items.iter().position(|item| item.id == *id))
        .collect();
    let mut used: Vec<(f64, usize)> = items
        .iter()
        .enumerate()
        .filter(|(index, item)| !book.hidden.contains(&item.id) && !favourites.contains(index))
        .map(|(index, item)| (book.liking(&item.id, now), index))
        .filter(|(liking, _)| *liking > 0.0)
        .collect();
    used.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| items[a.1].title.cmp(&items[b.1].title)));
    used.truncate(HOME_ROWS.saturating_sub(favourites.len()));
    Home {
        favourites,
        suggestions: used.into_iter().map(|hit| hit.1).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::ItemKind;

    fn item(id: &str, title: &str, words: &[&str]) -> Item {
        Item {
            id: id.into(),
            title: title.into(),
            kind: ItemKind::App,
            words: words.iter().map(|w| w.to_string()).collect(),
        }
    }

    fn apps() -> Vec<Item> {
        vec![
            item("code", "Visual Studio Code", &[]),
            item("vs", "Visual Studio 2022", &[]),
            item("spot", "Spotify", &["music"]),
            item("slack", "Slack", &[]),
            item("cake", "Éclair", &[]),
            item("arab", "الإعدادات", &[]),
            item("smile", "😀 Party 🎉", &[]),
            item("lock", "Lock Screen", &["sign out of sight"]),
        ]
    }

    fn found(query: &str, book: &SearchBook) -> Vec<String> {
        let items = apps();
        search(&items, query, book, 0, 10)
            .into_iter()
            .map(|i| items[i].id.clone())
            .collect()
    }

    #[test]
    fn a_few_letters_find_the_right_app() {
        let book = SearchBook::default();
        assert_eq!(found("vsc", &book)[0], "code");
        assert_eq!(found("slk", &book)[0], "slack");
        assert_eq!(found("code visual", &book)[0], "code");
        assert_eq!(found("music", &book), ["spot"]);
        assert_eq!(found("eclair", &book), ["cake"]);
        assert_eq!(found("ÉCLAIR", &book), ["cake"]);
        assert_eq!(found("الاعدادات", &book), ["arab"]);
        assert_eq!(found("🎉", &book), ["smile"]);
        assert!(found("zzz", &book).is_empty());
        assert!(found("   ", &book).is_empty());
        assert_eq!(fuzzy("abc", "ab"), None);
    }

    #[test]
    fn words_may_come_from_the_name_and_from_its_other_words() {
        let mut items = Vec::new();
        for (id, title, words) in [
            ("a", "Create Snippet", ["text", "new"]),
            ("b", "Create Quicklink", ["url", "new"]),
            ("c", "Search Snippets", ["text", "expand"]),
        ] {
            items.push(item(id, title, &words));
        }
        let book = SearchBook::default();
        assert_eq!(search(&items, "new snippet", &book, 0, 9), [0]);
        assert_eq!(search(&items, "new qui", &book, 0, 9), [1]);
        assert!(search(&items, "new york", &book, 0, 9).is_empty());
    }

    #[test]
    fn a_whole_name_beats_a_longer_one() {
        let items = [item("a", "Notepad++", &[]), item("b", "Notepad", &[])];
        assert_eq!(search(&items, "notepad", &SearchBook::default(), 0, 9), [1, 0]);
    }

    #[test]
    fn an_alias_comes_first_and_use_moves_items_up() {
        let mut book = SearchBook::default();
        book.set_alias("lock", "spotify").unwrap();
        assert_eq!(found("spotify", &book)[0], "lock");
        let mut book = SearchBook::default();
        assert_eq!(found("visual studio", &book).len(), 2);
        for _ in 0..5 {
            book.used("vs", 0);
        }
        assert_eq!(found("visual", &book)[0], "vs");
    }

    #[test]
    fn apps_opened_elsewhere_move_up_too() {
        let mut book = SearchBook::default();
        assert_eq!(found("s", &book)[0], "slack");
        book.habits.insert("spot".into(), crate::search::book::Used { count: 9.0, last: 0 });
        assert_eq!(found("s", &book)[0], "spot");
        assert_eq!(home(&apps(), &book, 0).suggestions, [2]);
        assert!(!format!("{:?}", book.json()).contains("spot"));
    }

    #[test]
    fn hidden_items_and_unknown_ids_are_left_out() {
        let mut book = SearchBook::default();
        book.hidden.insert("spot".into());
        book.favourites = vec!["gone".into(), "slack".into()];
        for id in ["spot", "code", "gone"] {
            book.used(id, 0);
        }
        assert!(found("spotify", &book).is_empty());
        let shown = home(&apps(), &book, 0);
        assert_eq!(shown.favourites, [3]);
        assert_eq!(shown.suggestions, [0]);
    }

    #[test]
    fn an_empty_search_shows_at_most_eight() {
        let items: Vec<Item> = (0..20).map(|i| item(&i.to_string(), &format!("App {i}"), &[])).collect();
        let mut book = SearchBook::default();
        items.iter().for_each(|i| book.used(&i.id, 0));
        book.favourites = vec!["4".into(), "2".into()];
        let shown = home(&items, &book, 0);
        assert_eq!(shown.favourites, [4, 2]);
        assert_eq!(shown.suggestions.len(), 6);
    }

    #[test]
    fn a_thousand_items_take_less_than_one_frame() {
        let items: Vec<Item> = (0..1000)
            .map(|i| item(&i.to_string(), &format!("Some Quite Long Program Name {i}"), &["another word"]))
            .collect();
        let start = std::time::Instant::now();
        assert!(!search(&items, "long program", &SearchBook::default(), 0, 50).is_empty());
        let limit = if cfg!(debug_assertions) { 200 } else { 16 };
        assert!(start.elapsed().as_millis() < limit, "{:?}", start.elapsed());
    }

    #[test]
    fn a_letter_finds_an_app_before_a_command() {
        let make = |id: &str, title: &str, kind| Item { id: id.into(), title: title.into(), kind, words: vec![] };
        let items = [
            make("cmd:sleep", "Sleep", ItemKind::Command),
            make("app:s", "Snipping Tool", ItemKind::App),
            make("app:z", "Oversleep Alarm", ItemKind::App),
        ];
        let book = SearchBook::default();
        assert_eq!(search(&items, "s", &book, 0, 9)[0], 1);
        assert_eq!(search(&items, "sleep", &book, 0, 9)[0], 0);
        assert_eq!(search(&items, "sle", &book, 0, 9)[0], 0);
    }
}
