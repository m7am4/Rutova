//! The user's own snippets and quicklinks.

use super::commands::web_address;
use crate::{Error, Json, Result};

const MOST: usize = 2_000;
pub const MOST_TEXT: usize = 100_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snippet {
    pub id: String,
    pub name: String,
    pub text: String,
    pub keyword: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Link {
    pub id: String,
    pub name: String,
    pub link: String,
    pub app: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Web,
    Path,
    App,
}

/// What a link leads to, or nothing when Rutova should not open it.
pub fn link_kind(link: &str) -> Option<LinkKind> {
    let link = link.trim();
    if link.is_empty() || link.chars().count() > 4_000 || link.chars().any(|c| c.is_control()) {
        return None;
    }
    let small = link.to_ascii_lowercase();
    if small.starts_with("https://") || small.starts_with("http://") {
        let rest = small.split_once("://").map_or("", |parts| parts.1);
        return (!rest.is_empty() && !rest.starts_with('/')).then_some(LinkKind::Web);
    }
    let bytes = small.as_bytes();
    let drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/');
    if drive || small.starts_with("\\\\") || small.starts_with("~\\") || small.starts_with("~/") || small == "~" {
        return Some(LinkKind::Path);
    }
    let scheme = small.split_once(':')?.0;
    let fine = scheme.len() >= 2
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let risky = matches!(scheme, "javascript" | "vbscript" | "data" | "file" | "about" | "shell" | "res" | "mhtml" | "ms-msdt" | "search-ms");
    (fine && !risky).then_some(LinkKind::App)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shelf {
    pub snippets: Vec<Snippet>,
    pub links: Vec<Link>,
    next: u64,
}

fn one_line(text: &str, most: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

impl Shelf {
    fn new_id(&mut self, kind: &str) -> String {
        self.next += 1;
        format!("{kind}:{}", self.next)
    }

    pub fn snippet(&self, id: &str) -> Option<&Snippet> {
        self.snippets.iter().find(|snippet| snippet.id == id)
    }

    pub fn link(&self, id: &str) -> Option<&Link> {
        self.links.iter().find(|link| link.id == id)
    }

    /// Saves a snippet; one with an empty id is new.
    pub fn save_snippet(&mut self, mut new: Snippet) -> Result<String> {
        new.name = one_line(&new.name, 100);
        new.keyword = new.keyword.trim().to_string();
        if new.name.is_empty() {
            return Err(Error::new("Give it a name"));
        }
        if new.text.trim().is_empty() {
            return Err(Error::new("The text is empty"));
        }
        if new.text.chars().count() > MOST_TEXT {
            return Err(Error::new("The text is too long"));
        }
        if !new.keyword.is_empty() {
            let letters = new.keyword.chars().count();
            if new.keyword.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err(Error::new("A keyword has no spaces"));
            }
            if !(2..=32).contains(&letters) {
                return Err(Error::new("A keyword has 2 to 32 letters"));
            }
            if let Some(other) = self.snippets.iter().find(|s| s.keyword == new.keyword && s.id != new.id) {
                return Err(Error::new(format!("{} has this keyword", other.name)));
            }
        }
        let full = self.snippets.len() >= MOST;
        match self.snippets.iter_mut().find(|snippet| snippet.id == new.id) {
            Some(old) => *old = new.clone(),
            None if full => return Err(Error::new("There are too many snippets")),
            None => {
                new.id = self.new_id("snippet");
                self.snippets.push(new.clone());
            }
        }
        Ok(new.id)
    }

    pub fn save_link(&mut self, mut new: Link) -> Result<String> {
        new.name = one_line(&new.name, 100);
        new.link = new.link.trim().to_string();
        if new.link.is_empty() {
            return Err(Error::new("The link is empty"));
        }
        if link_kind(&new.link).is_none() {
            let start = new.link.split('{').next().unwrap_or_default();
            let start = start.split_whitespace().next().unwrap_or_default();
            if web_address(start).is_none() {
                return Err(Error::new("Use a web page, a folder, a file or an app link"));
            }
            new.link = format!("https://{}", new.link);
        }
        if new.name.is_empty() {
            return Err(Error::new("Give it a name"));
        }
        let full = self.links.len() >= MOST;
        match self.links.iter_mut().find(|link| link.id == new.id) {
            Some(old) => *old = new.clone(),
            None if full => return Err(Error::new("There are too many quicklinks")),
            None => {
                new.id = self.new_id("link");
                self.links.push(new.clone());
            }
        }
        Ok(new.id)
    }

    pub fn remove(&mut self, id: &str) {
        self.snippets.retain(|snippet| snippet.id != id);
        self.links.retain(|link| link.id != id);
    }

    /// Another one with the same content, without the keyword.
    pub fn duplicate(&mut self, id: &str) -> Option<String> {
        if let Some(old) = self.snippet(id).cloned() {
            let new = Snippet { id: String::new(), name: format!("{} copy", old.name), keyword: String::new(), ..old };
            return self.save_snippet(new).ok();
        }
        let old = self.link(id)?.clone();
        self.save_link(Link { id: String::new(), name: format!("{} copy", old.name), ..old }).ok()
    }

    /// Adds the snippets or links of an exported file.
    pub fn import(&mut self, value: &Json, links: bool) -> Result<usize> {
        let list = value.as_array().ok_or_else(|| Error::new("This file has no list in it"))?;
        let mut added = 0;
        for entry in list.iter().take(MOST) {
            let field = |key: &str| entry.str_field(key).unwrap_or_default().to_string();
            let saved = if links {
                let new = Link { name: field("name"), link: field("link"), ..Default::default() };
                let there = self.links.iter().any(|old| old.name == new.name && old.link == new.link);
                !there && self.save_link(new).is_ok()
            } else {
                let mut new =
                    Snippet { name: field("name"), text: field("text"), keyword: field("keyword"), ..Default::default() };
                let there = self.snippets.iter().any(|old| old.name == new.name && old.text == new.text);
                if self.snippets.iter().any(|old| old.keyword == new.keyword.trim()) {
                    new.keyword.clear();
                }
                !there && self.save_snippet(new).is_ok()
            };
            added += usize::from(saved);
        }
        Ok(added)
    }

    pub fn export(&self, links: bool) -> Json {
        let entry = |parts: &[(&str, &str)]| {
            let mut out = Json::object();
            for (key, text) in parts.iter().filter(|part| !part.1.is_empty()) {
                out.set(*key, *text);
            }
            out
        };
        if links {
            Json::from(self.links.iter().map(|l| entry(&[("name", &l.name), ("link", &l.link)])).collect::<Vec<_>>())
        } else {
            let list = self.snippets.iter();
            Json::from(
                list.map(|s| entry(&[("name", &s.name), ("text", &s.text), ("keyword", &s.keyword)])).collect::<Vec<_>>(),
            )
        }
    }

    pub fn json(&self) -> Json {
        let entry = |parts: [(&str, &str); 4]| {
            let mut out = Json::object();
            for (key, text) in parts {
                out.set(key, text);
            }
            out
        };
        let snippets = self.snippets.iter();
        let links = self.links.iter();
        let mut value = Json::object();
        value.set("schema", 1);
        value.set("next", self.next as f64);
        value.set(
            "snippets",
            snippets
                .map(|s| entry([("id", &s.id), ("name", &s.name), ("text", &s.text), ("keyword", &s.keyword)]))
                .collect::<Vec<_>>(),
        );
        value.set(
            "links",
            links
                .map(|l| entry([("id", &l.id), ("name", &l.name), ("link", &l.link), ("app", &l.app)]))
                .collect::<Vec<_>>(),
        );
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        if !value.is_object() {
            return Err(Error::new("The snippets are not readable"));
        }
        let mut out = Self::default();
        let number = |id: &str, kind: &str| id.strip_prefix(kind).and_then(|n| n.parse::<u64>().ok());
        for entry in value.array_field("snippets").into_iter().flatten().take(MOST) {
            let field = |key: &str| entry.str_field(key).unwrap_or_default().to_string();
            let new = Snippet { id: field("id"), name: field("name"), text: field("text"), keyword: field("keyword") };
            let Some(n) = number(&new.id, "snippet:").filter(|_| out.snippet(&new.id).is_none()) else {
                continue;
            };
            out.next = out.next.max(n);
            out.snippets.push(new);
        }
        for entry in value.array_field("links").into_iter().flatten().take(MOST) {
            let field = |key: &str| entry.str_field(key).unwrap_or_default().to_string();
            let new = Link { id: field("id"), name: field("name"), link: field("link"), app: field("app") };
            let known = out.link(&new.id).is_some() || link_kind(&new.link).is_none();
            let Some(n) = number(&new.id, "link:").filter(|_| !known) else {
                continue;
            };
            out.next = out.next.max(n);
            out.links.push(new);
        }
        out.next = out.next.max(value.num_field("next").filter(|n| *n >= 0.0 && *n < 1e15).unwrap_or(0.0) as u64);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippet(name: &str, text: &str, keyword: &str) -> Snippet {
        Snippet { id: String::new(), name: name.into(), text: text.into(), keyword: keyword.into() }
    }

    fn link(name: &str, link: &str) -> Link {
        Link { name: name.into(), link: link.into(), ..Default::default() }
    }

    #[test]
    fn only_harmless_links_are_opened() {
        use LinkKind::*;
        for (text, kind) in [
            ("https://a.com/?q={argument}", Some(Web)),
            ("HTTP://a", Some(Web)),
            ("C:\\Users\\me", Some(Path)),
            ("~/Documents", Some(Path)),
            ("\\\\server\\share", Some(Path)),
            ("spotify:track:1", Some(App)),
            ("ms-settings:display", Some(App)),
            ("javascript:alert(1)", None),
            ("JavaScript:alert(1)", None),
            ("file:///c:/x.exe", None),
            ("shell:startup", None),
            ("https://", None),
            ("hello", None),
            ("a b:c", None),
            ("", None),
            ("https://a.com/\n", Some(Web)),
            ("https://a.com/\nb", None),
        ] {
            assert_eq!(link_kind(text), kind, "{text}");
        }
    }

    #[test]
    fn snippets_are_checked_before_they_are_saved() {
        let mut shelf = Shelf::default();
        let id = shelf.save_snippet(snippet(" My  mail ", "me@x.com", "!mail")).unwrap();
        assert_eq!(shelf.snippet(&id).unwrap().name, "My mail");
        for bad in [
            snippet("", "x", ""),
            snippet("a", "  \n", ""),
            snippet("a", "x", "a b"),
            snippet("a", "x", "z"),
            snippet("a", "x", "!mail"),
        ] {
            assert!(shelf.save_snippet(bad).is_err());
        }
        let same = Snippet { text: "new".into(), ..shelf.snippet(&id).unwrap().clone() };
        assert_eq!(shelf.save_snippet(same).unwrap(), id);
        assert_eq!((shelf.snippets.len(), shelf.snippets[0].text.as_str()), (1, "new"));
        let copy = shelf.duplicate(&id).unwrap();
        assert_eq!(shelf.snippet(&copy).unwrap().keyword, "");
    }

    #[test]
    fn a_short_web_address_gets_its_start() {
        let mut shelf = Shelf::default();
        let id = shelf.save_link(link("Git", "github.com/{argument name=\"who\"}")).unwrap();
        assert_eq!(shelf.link(&id).unwrap().link, "https://github.com/{argument name=\"who\"}");
        assert!(shelf.save_link(link("x", "just words")).is_err());
        assert!(shelf.save_link(link("x", "javascript:alert(1)")).is_err());
        assert!(shelf.save_link(link("", "C:\\")).is_err());
    }

    #[test]
    fn the_shelf_comes_back_and_ids_are_never_used_twice() {
        let mut shelf = Shelf::default();
        let gone = shelf.save_snippet(snippet("a", "1\n2", "")).unwrap();
        shelf.save_link(link("b", "C:\\x")).unwrap();
        shelf.remove(&gone);
        let mut again = Shelf::parse(&Json::parse(&shelf.json().dump()).unwrap()).unwrap();
        assert_eq!(again, shelf);
        assert_ne!(again.save_snippet(snippet("c", "3", "")).unwrap(), gone);
        let odd = r#"{"snippets":[1,{"id":"x"},{"id":"snippet:4","name":"n","text":"t"}],"links":[{"id":"link:9","link":"javascript:1"}]}"#;
        let odd = Shelf::parse(&Json::parse(odd).unwrap()).unwrap();
        assert_eq!((odd.snippets.len(), odd.links.len()), (1, 0));
        assert!(Shelf::parse(&Json::Null).is_err());
    }

    #[test]
    fn an_exported_file_can_be_imported_once() {
        let mut shelf = Shelf::default();
        shelf.save_snippet(snippet("a", "1", "!a")).unwrap();
        shelf.save_link(link("b", "spotify:x")).unwrap();
        for links in [false, true] {
            let file = shelf.export(links);
            assert_eq!(shelf.import(&file, links).unwrap(), 0);
            assert_eq!(Shelf::default().import(&file, links).unwrap(), 1);
        }
        assert!(shelf.import(&Json::object(), true).is_err());
    }
}
