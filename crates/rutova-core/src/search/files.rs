//! The list of file names behind Search Files:

use super::rank::fold;
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::sync::Arc;

pub const MOST_FOUND: usize = 100;

// ---- Kinds ----

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FileKind {
    #[default]
    All,
    Folders,
    Documents,
    Images,
    Videos,
    Audio,
    Archives,
}

impl FileKind {
    pub const EVERY: [Self; 7] =
        [Self::All, Self::Folders, Self::Documents, Self::Images, Self::Videos, Self::Audio, Self::Archives];

    pub fn title(self) -> &'static str {
        match self {
            Self::All => "All Files",
            Self::Folders => "Folders",
            Self::Documents => "Documents",
            Self::Images => "Images",
            Self::Videos => "Videos",
            Self::Audio => "Audio",
            Self::Archives => "Archives",
        }
    }

    /// The endings that belong to it, in small letters.
    pub fn endings(self) -> &'static [&'static str] {
        match self {
            Self::All | Self::Folders => &[],
            Self::Documents => &[
                "pdf", "doc", "docx", "docm", "dot", "dotx", "rtf", "odt", "ods", "odp", "xls", "xlsx", "xlsm", "xlsb",
                "csv", "tsv", "ppt", "pptx", "pptm", "pps", "ppsx", "txt", "md", "tex", "epub", "mobi", "azw3", "xps",
                "pages", "numbers", "key", "one",
            ],
            Self::Images => &[
                "png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "ico", "tif", "tiff", "heic", "heif", "avif", "svg",
                "psd", "ai", "raw", "cr2", "cr3", "nef", "arw", "dng", "xcf", "kra",
            ],
            Self::Videos => &[
                "mp4", "m4v", "mkv", "mov", "avi", "wmv", "webm", "flv", "mpg", "mpeg", "3gp", "m2ts", "mts", "vob", "ogv",
            ],
            Self::Audio => &["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma", "aif", "aiff", "mid", "midi"],
            Self::Archives => {
                &["zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst", "lz4", "iso", "cab"]
            }
        }
    }

    /// What a file is by its ending.
    pub fn of(path: &str, folder: bool) -> Self {
        if folder {
            return Self::Folders;
        }
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
        match name.rsplit_once('.') {
            Some((stem, ending)) if !stem.is_empty() => Self::EVERY
                .into_iter()
                .find(|kind| kind.endings().iter().any(|known| known.eq_ignore_ascii_case(ending)))
                .unwrap_or_default(),
            _ => Self::All,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub path: String,
    pub folder: bool,
    pub changed: i64,
}

/// `C:\` and `name` make `C:\name`, without a second backslash.
pub fn join(folder: &str, name: &str) -> String {
    let mut path = String::with_capacity(folder.len() + name.len() + 1);
    path.push_str(folder);
    if !folder.ends_with('\\') {
        path.push('\\');
    }
    path.push_str(name);
    path
}

/// `path` without `folder` in front of it.
fn inside<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let folder = folder.trim_end_matches('\\');
    let (start, rest) = (path.get(..folder.len())?, &path[folder.len()..]);
    if start != folder && start.to_lowercase() != folder.to_lowercase() {
        return None;
    }
    if rest.is_empty() { Some(rest) } else { rest.strip_prefix('\\') }
}

// ---- What is left out ----

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Letter(char),
    One,
    Star,
    Folders,
    Rest,
    Set { not: bool, ranges: Vec<(char, char)>, named: Vec<String> },
}

#[derive(Debug, Clone, PartialEq)]
enum Shape {
    Name(String),
    Ending(String),
    Tokens(Vec<Token>),
}

#[derive(Debug, Clone, PartialEq)]
struct Rule {
    shape: Shape,
    whole_path: bool,
    folders_only: bool,
    keeps: bool,
}

/// The rules of one `.gitignore` file, with git's own meaning.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rules(Vec<Rule>);

impl Rules {
    pub fn parse(text: &str) -> Self {
        Self(text.strip_prefix('\u{feff}').unwrap_or(text).split('\n').filter_map(rule).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What the last fitting rule says about a path in small letters, with `/` between its parts.
    fn verdict(&self, path: &str, folder: bool) -> Option<bool> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let mut letters: [Option<Vec<char>>; 2] = [None, None];
        let fits = |rule: &&Rule| {
            if rule.folders_only && !folder {
                return false;
            }
            let text = if rule.whole_path { path } else { name };
            match &rule.shape {
                Shape::Name(want) => want == text,
                Shape::Ending(want) => text.ends_with(want.as_str()),
                Shape::Tokens(tokens) => {
                    fits_tokens(tokens, letters[usize::from(rule.whole_path)].get_or_insert_with(|| text.chars().collect()))
                }
            }
        };
        self.0.iter().rev().find(fits).map(|rule| !rule.keeps)
    }
}

fn rule(line: &str) -> Option<Rule> {
    let mut line = line.strip_suffix('\r').unwrap_or(line);
    if line.starts_with('#') {
        return None;
    }
    while let Some(shorter) = line.strip_suffix(' ') {
        let slashes = shorter.len() - shorter.trim_end_matches('\\').len();
        if slashes % 2 == 1 {
            break;
        }
        line = shorter;
    }
    let keeps = line.starts_with('!');
    line = line.strip_prefix('!').unwrap_or(line);
    let folders_only = line.ends_with('/');
    line = line.strip_suffix('/').unwrap_or(line);
    let whole_path = line.contains('/');
    line = line.strip_prefix('/').unwrap_or(line);
    if line.is_empty() {
        return None;
    }
    let plain = |text: &str| !text.contains(['*', '?', '[', '\\']);
    let shape = if plain(line) {
        Shape::Name(line.to_lowercase())
    } else if let Some(ending) = line.strip_prefix('*').filter(|rest| !whole_path && plain(rest)) {
        Shape::Ending(ending.to_lowercase())
    } else {
        Shape::Tokens(tokens(line)?)
    };
    Some(Rule { shape, whole_path, folders_only, keeps })
}

/// None for a pattern that git calls broken:
fn tokens(line: &str) -> Option<Vec<Token>> {
    let all: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < all.len() {
        match all[at] {
            '\\' => {
                at += 1;
                out.extend(all.get(at)?.to_lowercase().map(Token::Letter));
            }
            '?' => out.push(Token::One),
            '*' => {
                let first = at;
                while all.get(at + 1) == Some(&'*') {
                    at += 1;
                }
                let own_part = first == 0 || all[first - 1] == '/';
                if at - first == 1 && own_part && at + 1 == all.len() {
                    out.push(Token::Rest);
                } else if at - first == 1 && own_part && all.get(at + 1) == Some(&'/') {
                    out.push(Token::Folders);
                    at += 1;
                } else {
                    out.push(Token::Star);
                }
            }
            '[' => {
                let (set, end) = set(&all, at + 1)?;
                out.push(set);
                at = end;
            }
            letter => out.extend(letter.to_lowercase().map(Token::Letter)),
        }
        at += 1;
    }
    Some(out)
}

/// Reads `[...]` from the letter after the bracket.
fn set(all: &[char], mut at: usize) -> Option<(Token, usize)> {
    let not = matches!(all.get(at), Some('!' | '^'));
    at += usize::from(not);
    let (mut ranges, mut named) = (Vec::new(), Vec::new());
    let first = at;
    loop {
        let mut letter = *all.get(at)?;
        if letter == ']' && at > first {
            return Some((Token::Set { not, ranges, named }, at));
        }
        if letter == '[' && all.get(at + 1) == Some(&':') {
            let end = (at + 2..all.len()).find(|end| all[*end] == ']')?;
            if end > at + 2 && all[end - 1] == ':' {
                named.push(all[at + 2..end - 1].iter().collect());
                at = end + 1;
                continue;
            }
        }
        if letter == '\\' {
            at += 1;
            letter = *all.get(at)?;
        }
        at += 1;
        if all.get(at) == Some(&'-') && all.get(at + 1).is_some_and(|c| *c != ']') {
            at += 1;
            if all[at] == '\\' {
                at += 1;
            }
            ranges.push((letter, *all.get(at)?));
            at += 1;
        } else {
            ranges.push((letter, letter));
        }
    }
}

fn in_set(letter: char, not: bool, ranges: &[(char, char)], named: &[String]) -> bool {
    let upper = letter.to_uppercase().next().unwrap_or(letter);
    let has = ranges.iter().any(|(from, to)| (*from..=*to).contains(&letter) || (*from..=*to).contains(&upper))
        || named.iter().any(|name| match name.as_str() {
            "alnum" => letter.is_ascii_alphanumeric(),
            "alpha" | "lower" | "upper" => letter.is_ascii_alphabetic(),
            "digit" => letter.is_ascii_digit(),
            "xdigit" => letter.is_ascii_hexdigit(),
            "space" => letter.is_ascii_whitespace() || letter == '\u{b}',
            "blank" => matches!(letter, ' ' | '\t'),
            "punct" => letter.is_ascii_punctuation(),
            "graph" => letter.is_ascii_graphic(),
            "print" => letter.is_ascii_graphic() || letter == ' ',
            "cntrl" => letter.is_ascii_control(),
            _ => false,
        });
    has != not
}

/// Goes over the text once for each token, so no pattern can make it slow.
fn fits_tokens(tokens: &[Token], text: &[char]) -> bool {
    let mut here = vec![false; text.len() + 1];
    here[0] = true;
    for token in tokens {
        let mut next = vec![false; text.len() + 1];
        let mut any = false;
        for j in 0..=text.len() {
            let before = j > 0 && here[j - 1];
            next[j] = match token {
                Token::Letter(want) => before && text[j - 1] == *want,
                Token::One => before && text[j - 1] != '/',
                Token::Set { not, ranges, named } => {
                    before && text[j - 1] != '/' && in_set(text[j - 1], *not, ranges, named)
                }
                Token::Star => here[j] || (j > 0 && next[j - 1] && text[j - 1] != '/'),
                Token::Folders => here[j] || (any && text[j - 1] == '/'),
                Token::Rest => here[j] || any,
            };
            any |= here[j];
        }
        if !next.contains(&true) {
            return false;
        }
        here = next;
    }
    here[text.len()]
}

#[derive(Debug)]
struct Chain {
    folder: String,
    rules: Rules,
    up: Option<Arc<Chain>>,
}

/// What is not kept:
#[derive(Debug, Clone, Default)]
pub struct Ignore {
    paths: Arc<HashSet<String>>,
    chain: Option<Arc<Chain>>,
}

const NEVER: [&str; 3] = ["node_modules", "$Recycle.Bin", "System Volume Information"];

/// A name that is left out wherever it is.
pub fn never(name: &str) -> bool {
    name.starts_with('.') || NEVER.iter().any(|never| never.eq_ignore_ascii_case(name))
}

impl Ignore {
    pub fn new(paths: impl IntoIterator<Item = String>) -> Self {
        let small = |path: String| path.replace('/', "\\").trim_end_matches('\\').to_lowercase();
        Self { paths: Arc::new(paths.into_iter().map(small).filter(|path| !path.is_empty()).collect()), chain: None }
    }

    /// The same, with the rules of the `.gitignore` file in `folder`.
    pub fn below(&self, folder: &str, gitignore: &str) -> Self {
        let rules = Rules::parse(gitignore);
        if rules.is_empty() {
            return self.clone();
        }
        let chain = Chain { folder: folder.trim_end_matches('\\').to_string(), rules, up: self.chain.clone() };
        Self { paths: self.paths.clone(), chain: Some(Arc::new(chain)) }
    }

    /// `path` is a full path.
    pub fn leaves_out(&self, path: &str, folder: bool) -> bool {
        let name = path.rsplit('\\').next().unwrap_or(path);
        if never(name) {
            return true;
        }
        if self.paths.is_empty() && self.chain.is_none() {
            return false;
        }
        let small = path.to_lowercase();
        if self.paths.contains(&small) {
            return true;
        }
        let mut chain = self.chain.as_ref();
        while let Some(here) = chain {
            if let Some(rest) = inside(path, &here.folder) {
                let rest = rest.to_lowercase().replace('\\', "/");
                if let Some(out) = here.rules.verdict(&rest, folder) {
                    return out;
                }
            }
            chain = here.up.as_ref();
        }
        false
    }
}

// ---- The list ----

pub const NO_PARENT: u32 = u32::MAX;
const FOLDER: u8 = 1;
const GONE: u8 = 0x80;
const KIND_AT: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Entry {
    start: u32,
    parent: u32,
    changed: u32,
    length: u16,
    flags: u8,
    depth: u8,
}

const ENTRY_BYTES: usize = 16;

impl Entry {
    fn is_folder(&self) -> bool {
        self.flags & FOLDER != 0
    }

    fn is_gone(&self) -> bool {
        self.flags & GONE != 0
    }

    fn is_root(&self) -> bool {
        self.parent == NO_PARENT
    }

    fn kind(&self) -> usize {
        usize::from(self.flags >> KIND_AT & 7)
    }

    fn bytes(&self) -> [u8; ENTRY_BYTES] {
        let mut out = [0; ENTRY_BYTES];
        out[..4].copy_from_slice(&self.start.to_le_bytes());
        out[4..8].copy_from_slice(&self.parent.to_le_bytes());
        out[8..12].copy_from_slice(&self.changed.to_le_bytes());
        out[12..14].copy_from_slice(&self.length.to_le_bytes());
        out[14] = self.flags;
        out[15] = self.depth;
        out
    }

    fn from(bytes: &[u8]) -> Self {
        let number = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        Self {
            start: number(0),
            parent: number(4),
            changed: number(8),
            length: u16::from_le_bytes([bytes[12], bytes[13]]),
            flags: bytes[14],
            depth: bytes[15],
        }
    }
}

/// Every name once, in one long text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileIndex {
    base: u32,
    names: String,
    entries: Vec<Entry>,
}

/// Where a folder that was asked for is in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub at: u32,
    pub path: String,
    pub deep: bool,
    pub inside: Vec<u32>,
}

impl FileIndex {
    /// A piece that `join` puts behind a list of `base` entries.
    pub fn part(base: u32) -> Self {
        Self { base, ..Self::default() }
    }

    /// The number the next entry gets.
    pub fn next(&self) -> u32 {
        self.base + self.entries.len() as u32
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Bytes in memory.
    pub fn weight(&self) -> usize {
        self.names.capacity() + self.entries.capacity() * size_of::<Entry>()
    }

    /// Adds something and gives back its number.
    pub fn add(&mut self, parent: u32, name: &str, folder: bool, changed: i64) -> Option<u32> {
        let at = self.next();
        let length = u16::try_from(name.len()).ok().filter(|length| *length > 0)?;
        let start = u32::try_from(self.names.len()).ok().filter(|start| start.checked_add(length.into()).is_some())?;
        if at >= NO_PARENT - 1 || (parent != NO_PARENT && parent >= at) {
            return None;
        }
        let kind = FileKind::of(name, folder) as u8;
        self.names.push_str(name);
        self.entries.push(Entry {
            start,
            parent,
            changed: changed.clamp(0, i64::from(u32::MAX)) as u32,
            length,
            flags: u8::from(folder) | kind << KIND_AT,
            depth: 0,
        });
        self.set_depth(self.entries.len() - 1);
        Some(at)
    }

    fn set_depth(&mut self, place: usize) {
        let parent = self.entries[place].parent;
        let up = parent.checked_sub(self.base).filter(|_| parent != NO_PARENT);
        let above = up.and_then(|up| self.entries.get(up as usize)).map(|up| up.depth);
        self.entries[place].depth = above.map_or(0, |depth| depth.saturating_add(1));
    }

    /// Puts a part behind this list.
    pub fn join(&mut self, part: &Self) -> bool {
        let shift = self.names.len();
        if part.base != self.next() || u32::try_from(shift + part.names.len()).is_err() {
            return false;
        }
        self.names.push_str(&part.names);
        for entry in &part.entries {
            self.entries.push(Entry { start: entry.start + shift as u32, ..*entry });
            self.set_depth(self.entries.len() - 1);
        }
        true
    }

    fn entry(&self, at: u32) -> Option<&Entry> {
        self.entries.get(at.checked_sub(self.base)? as usize)
    }

    fn name_of(&self, entry: &Entry) -> &str {
        let start = entry.start as usize;
        self.names.get(start..start + usize::from(entry.length)).unwrap_or_default()
    }

    pub fn name(&self, at: u32) -> &str {
        self.entry(at).map_or("", |entry| self.name_of(entry))
    }

    pub fn is_folder(&self, at: u32) -> bool {
        self.entry(at).is_some_and(Entry::is_folder)
    }

    pub fn path(&self, at: u32) -> String {
        let mut parts = Vec::new();
        let mut next = self.entry(at);
        while let Some(entry) = next {
            parts.push(self.name_of(entry));
            next = if entry.is_root() { None } else { self.entry(entry.parent) };
        }
        let mut path = parts.pop().unwrap_or_default().to_string();
        for part in parts.iter().rev() {
            if !path.ends_with('\\') {
                path.push('\\');
            }
            path.push_str(part);
        }
        path
    }

    fn found(&self, at: usize) -> Found {
        let entry = &self.entries[at];
        Found { path: self.path(self.base + at as u32), folder: entry.is_folder(), changed: entry.changed.into() }
    }

    /// A newer date.
    pub fn touch(&mut self, at: u32, changed: i64) -> bool {
        let changed = changed.clamp(0, i64::from(u32::MAX)) as u32;
        match at.checked_sub(self.base).and_then(|at| self.entries.get_mut(at as usize)) {
            Some(entry) if entry.changed != changed => {
                entry.changed = changed;
                true
            }
            _ => false,
        }
    }

    /// Takes something out.
    pub fn remove(&mut self, at: u32) {
        if let Some(entry) = at.checked_sub(self.base).and_then(|at| self.entries.get_mut(at as usize)) {
            entry.flags |= GONE;
        }
    }

    pub fn settle(&mut self) {
        for at in 0..self.entries.len() {
            let entry = self.entries[at];
            if !entry.is_root() && self.entry(entry.parent).is_some_and(Entry::is_gone) {
                self.entries[at].flags |= GONE;
            }
        }
    }

    /// Lets go of what was taken out.
    pub fn tidy(&mut self) {
        self.settle();
        if self.entries.iter().any(Entry::is_gone) {
            let mut new = Self::default();
            let mut numbers = vec![NO_PARENT; self.entries.len()];
            for (at, entry) in self.entries.iter().enumerate().filter(|(_, entry)| !entry.is_gone()) {
                let parent = if entry.is_root() { NO_PARENT } else { numbers[(entry.parent - self.base) as usize] };
                numbers[at] = new.entries.len() as u32;
                let start = new.names.len() as u32;
                new.names.push_str(self.name_of(entry));
                new.entries.push(Entry { start, parent, ..*entry });
            }
            *self = new;
        }
        self.names.shrink_to_fit();
        self.entries.shrink_to_fit();
    }

    /// Finds folders by their paths in one go over the list.
    pub fn spots(&self, folders: &HashMap<String, bool>) -> Vec<Spot> {
        const NONE: u32 = u32::MAX;
        #[derive(Default)]
        struct Node {
            below: HashMap<String, usize>,
            at: Option<u32>,
            up: usize,
            wanted: bool,
            deep: bool,
            inside: Vec<u32>,
        }
        let mut nodes: Vec<Node> = Vec::new();
        let mut roots: HashMap<u32, usize> = HashMap::new();
        for (place, entry) in self.entries.iter().enumerate().filter(|(_, entry)| entry.is_root() && !entry.is_gone()) {
            let mut wanted: Vec<(&str, bool)> = Vec::new();
            for (path, deep) in folders {
                wanted.extend(inside(path, self.name_of(entry)).map(|rest| (rest, *deep)));
            }
            if wanted.is_empty() {
                continue;
            }
            let root = nodes.len();
            nodes.push(Node { up: root, ..Node::default() });
            roots.insert(place as u32, root);
            for (rest, deep) in wanted {
                let mut node = root;
                for part in rest.split('\\').filter(|part| !part.is_empty()) {
                    let new = nodes.len();
                    let next = *nodes[node].below.entry(part.to_lowercase()).or_insert(new);
                    if next == new {
                        nodes.push(Node { up: node, ..Node::default() });
                    }
                    node = next;
                }
                nodes[node].wanted = true;
                nodes[node].deep |= deep;
            }
        }
        if nodes.is_empty() {
            return Vec::new();
        }
        let mut node_of = vec![NONE; self.entries.len()];
        for (place, entry) in self.entries.iter().enumerate().filter(|(_, entry)| !entry.is_gone()) {
            let number = self.base + place as u32;
            if entry.is_root() {
                if let Some(node) = roots.get(&(place as u32)) {
                    node_of[place] = *node as u32;
                    nodes[*node].at = Some(number);
                }
                continue;
            }
            let up = entry.parent.checked_sub(self.base).and_then(|up| node_of.get(up as usize)).copied().unwrap_or(NONE);
            if up == NONE {
                continue;
            }
            let up = up as usize;
            nodes[up].inside.push(number);
            if entry.is_folder() && !nodes[up].below.is_empty() {
                if let Some(node) = nodes[up].below.get(&self.name_of(entry).to_lowercase()).copied() {
                    node_of[place] = node as u32;
                    nodes[node].at = Some(number);
                }
            }
        }
        for at in (0..nodes.len()).rev() {
            if nodes[at].wanted && nodes[at].at.is_none() {
                let up = nodes[at].up;
                nodes[up].wanted = true;
            }
        }
        let spot = |node: Node| {
            let at = node.at.filter(|_| node.wanted)?;
            Some(Spot { at, path: self.path(at), deep: node.deep, inside: node.inside })
        };
        nodes.into_iter().filter_map(spot).collect()
    }

    /// Folders of the files that changed last.
    pub fn freshest_folders(&self, now: i64, most: usize) -> Vec<String> {
        let mut seen = HashSet::new();
        let last = self.last_changed(FileKind::All, now, most * 4);
        let parents = last.into_iter().map(|at| self.entries[at].parent).filter(|parent| seen.insert(*parent));
        parents.take(most).map(|parent| self.path(parent)).collect()
    }

    fn last_changed(&self, kind: FileKind, now: i64, most: usize) -> Vec<usize> {
        let latest = (now + 86_400).clamp(0, i64::from(u32::MAX)) as u32;
        let mut best = Best::new(most);
        for (at, entry) in self.entries.iter().enumerate() {
            let fits = if kind == FileKind::All { !entry.is_folder() } else { entry.kind() == kind as usize };
            if fits && !entry.is_gone() && !entry.is_root() {
                let changed = if entry.changed > latest { 0 } else { entry.changed };
                best.add((i64::from(changed), 0, at));
            }
        }
        best.done().into_iter().map(|hit| hit.2).collect()
    }
}

// ---- The file ----

const MAGIC: &[u8; 8] = b"RutFile1";
const HEAD: usize = 32;

/// Only has to notice damage.
struct Sum(u64);

impl Sum {
    fn add(&mut self, bytes: &[u8]) {
        let mut mix = |number: u64| self.0 = (self.0 ^ number).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
        let mut eights = bytes.chunks_exact(8);
        for eight in &mut eights {
            mix(u64::from_le_bytes([eight[0], eight[1], eight[2], eight[3], eight[4], eight[5], eight[6], eight[7]]));
        }
        let mut rest = [0u8; 8];
        rest[..eights.remainder().len()].copy_from_slice(eights.remainder());
        mix(u64::from_le_bytes(rest) ^ bytes.len() as u64);
    }
}

const BLOCK: usize = 4096;

impl FileIndex {
    /// Head, entries, names, check number.
    pub fn write(&self, mark: u64, listed: i64, out: &mut dyn Write) -> io::Result<()> {
        let mut sum = Sum(0);
        let mut put = |bytes: &[u8]| {
            sum.add(bytes);
            out.write_all(bytes)
        };
        let mut head = [0u8; HEAD];
        head[..8].copy_from_slice(MAGIC);
        head[8..16].copy_from_slice(&mark.to_le_bytes());
        head[16..24].copy_from_slice(&listed.to_le_bytes());
        head[24..28].copy_from_slice(&(self.entries.len() as u32).to_le_bytes());
        head[28..].copy_from_slice(&(self.names.len() as u32).to_le_bytes());
        put(&head)?;
        let mut block = Vec::with_capacity(BLOCK * ENTRY_BYTES);
        for entries in self.entries.chunks(BLOCK) {
            block.clear();
            entries.iter().for_each(|entry| block.extend_from_slice(&entry.bytes()));
            put(&block)?;
        }
        for names in self.names.as_bytes().chunks(BLOCK * ENTRY_BYTES) {
            put(names)?;
        }
        let sum = sum.0;
        out.write_all(&sum.to_le_bytes())
    }

    /// The list and when it was made.
    pub fn read(bytes: &[u8], mark: u64) -> Option<(Self, i64)> {
        let eight = |at: usize| Some(u64::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
        let four = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?) as usize);
        if !bytes.starts_with(MAGIC) || eight(8)? != mark {
            return None;
        }
        let entries_end = four(24)?.checked_mul(ENTRY_BYTES)?.checked_add(HEAD)?;
        let names_end = entries_end.checked_add(four(28)?)?;
        if bytes.len() != names_end.checked_add(8)? {
            return None;
        }
        let mut sum = Sum(0);
        sum.add(&bytes[..HEAD]);
        bytes[HEAD..entries_end].chunks(BLOCK * ENTRY_BYTES).for_each(|block| sum.add(block));
        bytes[entries_end..names_end].chunks(BLOCK * ENTRY_BYTES).for_each(|block| sum.add(block));
        if sum.0 != eight(names_end)? {
            return None;
        }
        let names = std::str::from_utf8(&bytes[entries_end..names_end]).ok()?.to_string();
        let mut entries: Vec<Entry> = Vec::with_capacity(four(24)?);
        for (at, bytes) in bytes[HEAD..entries_end].chunks_exact(ENTRY_BYTES).enumerate() {
            let entry = Entry::from(bytes);
            let start = entry.start as usize;
            let fits = names.is_char_boundary(start)
                && names.is_char_boundary(start + usize::from(entry.length))
                && (entry.is_root() || ((entry.parent as usize) < at && entries[entry.parent as usize].is_folder()));
            if !fits {
                return None;
            }
            entries.push(entry);
        }
        Some((Self { base: 0, names, entries }, eight(16)? as i64))
    }
}

// ---- Finding ----

/// Keeps the best few without sorting all.
struct Best {
    most: usize,
    hits: Vec<(i64, u32, usize)>,
}

impl Best {
    fn new(most: usize) -> Self {
        Self { most: most.max(1), hits: Vec::new() }
    }

    fn cut(&mut self) {
        self.hits.sort_unstable_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then(a.2.cmp(&b.2)));
        self.hits.truncate(self.most);
    }

    fn add(&mut self, hit: (i64, u32, usize)) {
        self.hits.push(hit);
        if self.hits.len() >= self.most * 8 + 256 {
            self.cut();
        }
    }

    fn done(mut self) -> Vec<(i64, u32, usize)> {
        self.cut();
        self.hits
    }
}

#[derive(Debug, PartialEq)]
enum Need {
    Word(Vec<u8>),
    Ending(Vec<u8>),
    Above(Vec<u8>),
}

const MOST_WORDS: usize = 16;

struct Query {
    needs: Vec<Need>,
    whole: Vec<u8>,
    all: u16,
    by_name: u16,
    loose: bool,
}

fn folded(text: &str) -> Vec<u8> {
    fold(text).into_iter().collect::<String>().into_bytes()
}

impl Query {
    fn new(text: &str) -> Self {
        let mut needs = Vec::new();
        let mut whole: Vec<Vec<u8>> = Vec::new();
        for word in text.split_whitespace() {
            let mut parts: Vec<&str> = word.split(['\\', '/']).collect();
            let last = parts.pop().unwrap_or_default();
            needs.extend(parts.into_iter().map(folded).filter(|part| !part.is_empty()).map(Need::Above));
            let ending = last.strip_prefix('*').unwrap_or(last);
            let is_ending = ending.len() > 1 && ending.starts_with('.') && !ending[1..].contains(['*', '?']);
            let small = folded(if is_ending { ending } else { last.trim_matches('*') });
            if small.is_empty() {
                continue;
            }
            if is_ending {
                needs.push(Need::Ending(small));
            } else {
                whole.push(small.clone());
                needs.push(Need::Word(small));
            }
        }
        needs.truncate(MOST_WORDS);
        let (mut all, mut by_name) = (0, 0);
        for (at, need) in needs.iter().enumerate() {
            all |= 1 << at;
            by_name |= u16::from(!matches!(need, Need::Above(_))) << at;
        }
        let loose = matches!(&needs[..], [Need::Word(word)] if word.len() >= 3);
        Self { needs, whole: whole.join(&b' '), all, by_name, loose }
    }

    /// Which needs a name meets, and how well.
    fn name(&self, name: &Folded) -> (u16, i64) {
        let text = name.text;
        let (mut met, mut score) = (0, 0);
        for (at, need) in self.needs.iter().enumerate() {
            let points = match need {
                Need::Word(word) => name.word(word),
                Need::Ending(ending) => text.ends_with(ending).then_some(30),
                Need::Above(_) => None,
            };
            if let Some(points) = points {
                met |= 1 << at;
                score += points;
            }
        }
        if met == 0 {
            return match &self.needs[..] {
                [Need::Word(word)] if self.loose && name.in_order(word) => (1, -60),
                _ => (0, 0),
            };
        }
        if !self.whole.is_empty() && text.starts_with(&self.whole) {
            let rest = &text[self.whole.len()..];
            score += match rest {
                [] => 300,
                [b'.', ending @ ..] if !ending.contains(&b'.') => 280,
                _ => 100,
            };
        } else if self.whole.contains(&b' ') && find(text, &self.whole, 0).is_some() {
            score += 30;
        }
        (met, score - text.len().min(80) as i64 / 2)
    }

    /// Which needs the name of a folder meets for what is in it.
    fn above(&self, name: &Folded) -> u16 {
        let fits = |need: &Need| match need {
            Need::Word(word) => name.word(word).is_some_and(|points| points >= STARTS),
            Need::Above(word) => name.word(word).is_some(),
            Need::Ending(_) => false,
        };
        self.needs.iter().enumerate().filter(|(_, need)| fits(need)).fold(0, |met, (at, _)| met | 1 << at)
    }
}

fn find(text: &[u8], word: &[u8], from: usize) -> Option<usize> {
    let first = *word.first()?;
    let last = text.len().checked_sub(word.len())?;
    (from..=last).find(|at| text[*at] == first && text[*at..].starts_with(word))
}

const STARTS: i64 = 50;

/// A name in small letters without accents.
struct Folded<'a> {
    text: &'a [u8],
    shape: &'a [u8],
}

impl<'a> Folded<'a> {
    fn new(name: &'a str, text: &'a mut Vec<u8>, shape: &'a mut Vec<u8>) -> Self {
        text.clear();
        if name.is_ascii() {
            text.extend_from_slice(name.as_bytes());
            text.make_ascii_lowercase();
            return Self { text, shape: name.as_bytes() };
        }
        shape.clear();
        for letter in name.chars() {
            let before = text.len();
            if letter.is_ascii() {
                text.push(letter.to_ascii_lowercase() as u8);
            } else {
                text.extend_from_slice(&folded(letter.encode_utf8(&mut [0; 4])));
            }
            let class = match letter {
                _ if letter.is_uppercase() => b'A',
                _ if letter.is_numeric() => b'0',
                _ if letter.is_alphanumeric() => b'a',
                _ => b' ',
            };
            for at in before..text.len() {
                shape.push(if at > before && class == b'A' { b'a' } else { class });
            }
        }
        Self { text, shape }
    }

    /// A new word begins here, as at the C in `myCar`.
    fn starts(&self, at: usize) -> bool {
        let Some(before) = at.checked_sub(1).and_then(|at| self.shape.get(at)) else {
            return at == 0;
        };
        let here = self.shape[at];
        if !here.is_ascii_alphanumeric() || !before.is_ascii_alphanumeric() {
            return true;
        }
        (here.is_ascii_uppercase() && !before.is_ascii_uppercase()) || here.is_ascii_digit() != before.is_ascii_digit()
    }

    fn word(&self, word: &[u8]) -> Option<i64> {
        let mut best = None;
        let mut from = 0;
        while let Some(at) = find(self.text, word, from) {
            let end = at + word.len();
            let ends = end == self.text.len() || self.starts(end);
            let place = if at == 0 { STARTS + 10 } else if self.starts(at) { STARTS } else { 15 };
            best = best.max(Some(place + if ends { 15 } else { 0 }));
            if at == 0 {
                break;
            }
            from = at + 1;
        }
        best
    }

    /// Every letter starts a word or follows the one before:
    fn in_order(&self, word: &[u8]) -> bool {
        let mut left = word.iter();
        let mut want = left.next();
        for letter in self.text {
            if Some(letter) == want {
                want = left.next();
            }
        }
        if want.is_some() {
            return false;
        }
        let mut here = vec![false; self.text.len()];
        for (i, letter) in word.iter().enumerate() {
            let mut next = vec![false; self.text.len()];
            let mut any = i == 0;
            for j in 0..self.text.len() {
                let follows = j > 0 && here[j - 1];
                next[j] = self.text[j] == *letter && (follows || (any && self.starts(j)));
                any |= here[j];
            }
            here = next;
        }
        here.contains(&true)
    }
}

/// Something new is more likely what is looked for.
fn freshness(changed: u32, now: i64) -> i64 {
    match now - i64::from(changed) {
        -86_400..=86_399 => 24,
        86_400..=604_799 => 18,
        604_800..=2_591_999 => 12,
        2_592_000..=31_535_999 => 5,
        _ => 0,
    }
}

impl FileIndex {
    /// The best fits first.
    pub fn search(&self, text: &str, kind: FileKind, now: i64, stop: &(dyn Fn() -> bool + Sync)) -> Option<Vec<Found>> {
        let query = Query::new(text);
        if query.needs.is_empty() {
            let last = self.last_changed(kind, now, MOST_FOUND);
            return (!stop()).then(|| last.into_iter().map(|at| self.found(at)).collect());
        }
        let above = if query.needs.len() > 1 || query.by_name == 0 { self.met_above(&query, stop)? } else { Vec::new() };
        let few = 20_000;
        let threads = std::thread::available_parallelism().map_or(1, usize::from).min(8);
        let threads = threads.min(self.entries.len() / few + 1);
        let size = self.entries.len().div_ceil(threads).max(1);
        let look = |from: usize| self.look(from..(from + size).min(self.entries.len()), &query, &above, kind, now, stop);
        let mut best = Best::new(MOST_FOUND);
        let parts: Vec<Option<Best>> = if threads == 1 {
            vec![look(0)]
        } else {
            std::thread::scope(|scope| {
                let look = &look;
                let others: Vec<_> = (1..threads).map(|part| scope.spawn(move || look(part * size))).collect();
                let mut parts = vec![look(0)];
                parts.extend(others.into_iter().map(|other| other.join().unwrap_or(None)));
                parts
            })
        };
        for part in parts {
            part?.hits.into_iter().for_each(|hit| best.add(hit));
        }
        Some(best.done().into_iter().map(|hit| self.found(hit.2)).collect())
    }

    /// For every folder the needs that it and the folders above it meet.
    fn met_above(&self, query: &Query, stop: &(dyn Fn() -> bool + Sync)) -> Option<Vec<u16>> {
        let mut met = vec![0u16; self.entries.len()];
        let (mut text, mut shape) = (Vec::new(), Vec::new());
        for (at, entry) in self.entries.iter().enumerate() {
            if at % 8192 == 0 && stop() {
                return None;
            }
            if entry.is_folder() && !entry.is_gone() && !entry.is_root() {
                let up = met.get(entry.parent as usize).copied().unwrap_or(0);
                met[at] = up;
                if up != query.all {
                    met[at] |= query.above(&Folded::new(self.name_of(entry), &mut text, &mut shape));
                }
            }
        }
        Some(met)
    }

    fn look(
        &self,
        range: std::ops::Range<usize>,
        query: &Query,
        above: &[u16],
        kind: FileKind,
        now: i64,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Best> {
        let mut best = Best::new(MOST_FOUND);
        let (mut text, mut shape) = (Vec::new(), Vec::new());
        for at in range {
            if at % 4096 == 0 && stop() {
                return None;
            }
            let entry = &self.entries[at];
            if entry.is_gone() || entry.is_root() || (kind != FileKind::All && entry.kind() != kind as usize) {
                continue;
            }
            let up = above.get(entry.parent as usize).copied().unwrap_or(0);
            if up | query.by_name != query.all && query.by_name != 0 {
                continue;
            }
            let (met, mut score) = query.name(&Folded::new(self.name_of(entry), &mut text, &mut shape));
            if met | up != query.all || (met == 0 && query.by_name != 0) {
                continue;
            }
            score += i64::from((up & !met).count_ones()) * 8;
            score += freshness(entry.changed, now) - 2 * i64::from(entry.depth.min(20));
            best.add((score, entry.changed, at));
        }
        Some(best)
    }
}

// ---- Typed paths ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    Folder { folder: String, rest: String },
    Unready,
}

/// None when the text is not a path at all.
pub fn typed_path(text: &str, home: &str) -> Option<Typed> {
    let text = text.trim_start().trim_start_matches('"').trim_end_matches('"').replace('/', "\\");
    let letters = text.as_bytes();
    let (root, rest) = if let Some(share) = text.strip_prefix("\\\\") {
        let mut parts = share.splitn(3, '\\');
        let (server, name, rest) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next());
        match rest {
            Some(rest) if !server.is_empty() && !matches!(server, "." | "?") && !name.is_empty() => {
                (format!("\\\\{server}\\{name}\\"), rest.to_string())
            }
            _ => return Some(Typed::Unready),
        }
    } else if text == "~" || text.starts_with("~\\") {
        (home.trim_end_matches('\\').to_string() + "\\", text[1..].trim_start_matches('\\').to_string())
    } else if letters.len() >= 2 && letters[0].is_ascii_alphabetic() && letters[1] == b':' {
        if letters.get(2).is_some_and(|c| *c != b'\\') {
            return None;
        }
        (format!("{}:\\", letters[0].to_ascii_uppercase() as char), text[2..].trim_start_matches('\\').to_string())
    } else {
        return None;
    };
    let (folders, rest) = rest.rsplit_once('\\').unwrap_or(("", &rest));
    let mut parts: Vec<&str> = Vec::new();
    for part in folders.split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let mut folder = root;
    folder.push_str(&parts.join("\\"));
    let short = folder.trim_end_matches('\\');
    let folder = if short.ends_with(':') { format!("{short}\\") } else { short.to_string() };
    Some(Typed::Folder { folder, rest: rest.to_string() })
}

/// What a folder shows for the text after the last slash.
pub fn pick(list: Vec<(Found, bool)>, rest: &str, kind: FileKind) -> Vec<Found> {
    let query = Query::new(rest);
    let start = folded(rest.trim());
    let mut hits: Vec<(bool, i64, Vec<u8>, Found)> = Vec::new();
    let (mut text, mut shape) = (Vec::new(), Vec::new());
    for (found, hidden) in list {
        let name = found.path.rsplit('\\').next().unwrap_or_default();
        let name = Folded::new(name, &mut text, &mut shape);
        if hidden && (start.is_empty() || !name.text.starts_with(&start)) {
            continue;
        }
        if kind != FileKind::All && FileKind::of(&found.path, found.folder) != kind {
            continue;
        }
        let (met, mut score) = query.name(&name);
        let begins = !start.is_empty() && name.text.starts_with(&start);
        if met != query.all && !begins {
            continue;
        }
        if begins {
            score += 100;
        }
        let small = name.text.to_vec();
        hits.push((!found.folder, -score, small, found));
    }
    hits.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    hits.truncate(MOST_FOUND);
    hits.into_iter().map(|hit| hit.3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(rules: &str, path: &str, folder: bool) -> bool {
        Ignore::default().below("C:\\r", rules).leaves_out(&format!("C:\\r\\{}", path.replace('/', "\\")), folder)
    }

    #[test]
    fn kinds_come_from_the_ending() {
        assert_eq!(FileKind::of("C:\\a.b\\Report.PDF", false), FileKind::Documents);
        assert_eq!(FileKind::of("C:\\a.pdf", true), FileKind::Folders);
        for (name, kind) in [("x.jpeg", FileKind::Images), ("x.mkv", FileKind::Videos), ("x.flac", FileKind::Audio)] {
            assert_eq!(FileKind::of(name, false), kind);
        }
        assert_eq!(FileKind::of("a.tar.gz", false), FileKind::Archives);
        for name in ["pdf", ".pdf", "x.exe", "", "x."] {
            assert_eq!(FileKind::of(name, false), FileKind::All);
        }
        let titles: HashSet<&str> = FileKind::EVERY.iter().map(|kind| kind.title()).collect();
        assert_eq!(titles.len(), 7);
        assert_eq!(FileKind::EVERY.map(|kind| kind as usize), [0, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn gitignore_means_what_git_says() {
        let cases = [
            ("foo", "foo", false, true),
            ("foo", "a/b/foo", true, true),
            ("foo", "foobar", false, false),
            ("FOO", "a/Foo", false, true),
            ("foo/", "foo", false, false),
            ("foo/", "a/foo", true, true),
            ("/foo", "foo", false, true),
            ("/foo", "a/foo", false, false),
            ("doc/frotz", "doc/frotz", true, true),
            ("doc/frotz", "a/doc/frotz", true, false),
            ("doc/frotz/", "doc/frotz", false, false),
            ("*.log", "a/x.log", false, true),
            ("*.log", "x.logs", false, false),
            ("/*.c", "cat-file.c", false, true),
            ("/*.c", "mozilla-sha1/sha1.c", false, false),
            ("foo/*", "foo/test.json", false, true),
            ("foo/*", "foo/bar/hello.c", false, false),
            ("**/foo", "foo", false, true),
            ("**/foo", "a/b/foo", false, true),
            ("**/foo/bar", "x/foo/bar", false, true),
            ("**/foo/bar", "x/foo/a/bar", false, false),
            ("abc/**", "abc/x/y", false, true),
            ("abc/**", "abc", true, false),
            ("a/**/b", "a/b", false, true),
            ("a/**/b", "a/x/y/b", false, true),
            ("a/**/b", "ab", false, false),
            ("a/**/b", "a/xb", false, false),
            ("a**b/c", "axxb/c", false, true),
            ("a**b/c", "ax/xb/c", false, false),
            ("**", "a/b", false, true),
            ("a?c", "abc", false, true),
            ("a?c/d", "a/c/d", false, false),
            ("a[bx]c", "axc", false, true),
            ("a[!bx]c", "axc", false, false),
            ("a[^bx]c", "ayc", false, true),
            ("a[a-f]", "aE", false, true),
            ("a[a-f]", "ag", false, false),
            ("[]-]x", "]x", false, true),
            ("[]-]x", "-x", false, true),
            ("x[a-]", "x-", false, true),
            ("x[\\]]", "x]", false, true),
            ("x[[:digit:]]", "x7", false, true),
            ("x[[:digit:]]", "xd", false, false),
            ("x[ab", "xa", false, false),
            ("a[!b]c/d", "a/c/d", false, false),
            ("\\#x", "#x", false, true),
            ("#x", "#x", false, false),
            ("\\!x", "!x", false, true),
            ("a\\*b", "a*b", false, true),
            ("a\\*b", "axb", false, false),
            ("x\\", "x", false, false),
            ("foo  ", "foo", false, true),
            ("foo\\ ", "foo ", false, true),
            ("foo\\ ", "foo", false, false),
            ("foo\r", "foo", false, true),
            ("\u{feff}foo", "foo", false, true),
            ("/", "foo", true, false),
            ("!", "foo", true, false),
            ("*.log\n!keep.log", "keep.log", false, false),
            ("*.log\n!keep.log", "other.log", false, true),
            ("!keep.log\n*.log", "keep.log", false, true),
            ("/*\n!/foo\n/foo/*\n!/foo/bar", "foo", true, false),
            ("/*\n!/foo\n/foo/*\n!/foo/bar", "foo/x", true, true),
            ("/*\n!/foo\n/foo/*\n!/foo/bar", "foo/bar", true, false),
            ("تقرير*", "تقرير 2", false, true),
            ("Übung?", "übung😀", false, true),
        ];
        for (rules, path, folder, left_out) in cases {
            assert_eq!(out(rules, path, folder), left_out, "{rules:?} on {path:?}");
        }
    }

    #[test]
    fn a_lower_gitignore_wins_and_no_pattern_is_slow() {
        let top = Ignore::default().below("C:\\r", "*.log\nsecret");
        let low = top.below("C:\\r\\sub", "!*.log\n/only");
        assert!(top.leaves_out("C:\\r\\sub\\a.log", false));
        assert!(!low.leaves_out("C:\\r\\sub\\a.log", false));
        assert!(low.leaves_out("C:\\r\\sub\\deep\\secret", true));
        assert!(low.leaves_out("C:\\r\\sub\\only", true) && !low.leaves_out("C:\\r\\sub\\x\\only", true));
        let started = std::time::Instant::now();
        assert!(!out(&"a*".repeat(60), &("a".repeat(250) + "b/"), false));
        assert!(!out(&("**/a*/".repeat(20) + "x"), &"a/".repeat(100), false));
        assert!(started.elapsed().as_millis() < 500);
    }

    #[test]
    fn the_fixed_list_and_the_owners_list_are_left_out() {
        let ignore = Ignore::new(["C:\\Users\\me\\AppData".to_string(), "D:/Old/".to_string()]);
        for path in ["C:\\x\\.git", "C:\\x\\Node_Modules", "D:\\$RECYCLE.BIN", "c:\\users\\ME\\appdata", "D:\\old"] {
            assert!(ignore.leaves_out(path, true), "{path}");
        }
        for path in ["C:\\Users\\me\\AppData2", "C:\\Users\\you\\AppData", "D:\\Older", "C:\\a.b"] {
            assert!(!ignore.leaves_out(path, true), "{path}");
        }
    }

    const NOW: i64 = 1_800_000_000;

    fn never_stop() -> bool {
        false
    }

    /// Paths below `C:\me`, a folder when they end in a slash.
    fn index(paths: &[(&str, i64)]) -> FileIndex {
        let mut index = FileIndex::default();
        let root = index.add(NO_PARENT, "C:\\me", true, 0).unwrap();
        let mut folders: HashMap<String, u32> = HashMap::new();
        for (path, days) in paths {
            let mut up = root;
            let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
            for (at, part) in parts.iter().enumerate() {
                let folder = at + 1 < parts.len() || path.ends_with('/');
                let whole = parts[..=at].join("/");
                up = match folders.get(&whole) {
                    Some(known) => *known,
                    None => {
                        let new = index.add(up, part, folder, NOW - days * 86_400 - 10).unwrap();
                        if folder {
                            folders.insert(whole, new);
                        }
                        new
                    }
                };
            }
        }
        index
    }

    fn found(index: &FileIndex, text: &str, kind: FileKind) -> Vec<String> {
        let list = index.search(text, kind, NOW, &never_stop).unwrap();
        list.into_iter().map(|found| found.path.replace("C:\\me\\", "").replace('\\', "/")).collect()
    }

    fn tree() -> FileIndex {
        index(&[
            ("Documents/Annual Report 2026.pdf", 400),
            ("Documents/report.docx", 400),
            ("Documents/old/deep/er/report.docx", 400),
            ("Documents/myReport.txt", 400),
            ("Documents/unreported.txt", 400),
            ("Music/Été à Paris.mp3", 400),
            ("Music/أغنية جميلة.mp3", 400),
            ("Music/😀 party.mp3", 400),
            ("Code/Visual Studio Code.lnk", 400),
            ("Code/vs notes/", 400),
            ("Code/archive.tar.gz", 400),
            ("Code/pdf reader.exe", 400),
            ("Pictures/", 400),
            ("Pictures/cat.png", 1),
            ("Pictures/dog.png", 3),
        ])
    }

    #[test]
    fn words_find_names_in_a_sensible_order() {
        let index = tree();
        let all = |text| found(&index, text, FileKind::All);
        assert_eq!(
            all("report"),
            [
                "Documents/report.docx",
                "Documents/old/deep/er/report.docx",
                "Documents/myReport.txt",
                "Documents/Annual Report 2026.pdf",
                "Documents/unreported.txt",
            ]
        );
        assert_eq!(all("2026 REPORT"), ["Documents/Annual Report 2026.pdf"]);
        assert_eq!(all("ete paris"), ["Music/Été à Paris.mp3"]);
        assert_eq!(all("اغنيه"), ["Music/أغنية جميلة.mp3"]);
        assert_eq!(all("😀"), ["Music/😀 party.mp3"]);
        assert_eq!(all("vsc"), ["Code/Visual Studio Code.lnk"]);
        assert!(all("vscx").is_empty() && all("rpt").is_empty() && all("report zebra").is_empty());
        assert_eq!(all(".pdf"), ["Documents/Annual Report 2026.pdf"]);
        assert_eq!(all("*.PDF report"), ["Documents/Annual Report 2026.pdf"]);
        assert_eq!(all("*.tar.gz"), ["Code/archive.tar.gz"]);
    }

    #[test]
    fn folder_names_help_but_do_not_fill_the_list() {
        let index = tree();
        let all = |text| found(&index, text, FileKind::All);
        assert_eq!(all("pictures cat"), ["Pictures/cat.png"]);
        assert_eq!(all("pictures"), ["Pictures"]);
        assert_eq!(all("old\\report"), ["Documents/old/deep/er/report.docx"]);
        assert_eq!(all("old/report"), ["Documents/old/deep/er/report.docx"]);
        assert_eq!(all("pictures/"), ["Pictures/cat.png", "Pictures/dog.png"]);
        assert!(all("nothing/report").is_empty());
    }

    #[test]
    fn kinds_filter_and_no_text_shows_the_last_changes() {
        let index = tree();
        assert_eq!(found(&index, "", FileKind::All)[..2], ["Pictures/cat.png", "Pictures/dog.png"]);
        assert_eq!(found(&index, "  ", FileKind::Images), ["Pictures/cat.png", "Pictures/dog.png"]);
        assert!(found(&index, "", FileKind::All).iter().all(|path| path != "Pictures"));
        assert_eq!(found(&index, "p", FileKind::Folders), ["Pictures", "Documents/old/deep"]);
        assert_eq!(found(&index, "report", FileKind::Documents).len(), 5);
        assert_eq!(index.freshest_folders(NOW, 1), ["C:\\me\\Pictures"]);
        assert!(FileIndex::default().search("a", FileKind::All, NOW, &never_stop).unwrap().is_empty());
        assert!(index.search("a", FileKind::All, NOW, &|| true).is_none());
    }

    #[test]
    fn newer_shorter_and_higher_comes_first() {
        let new = index(&[("a/notes old.txt", 500), ("a/notes new.txt", 0)]);
        assert_eq!(found(&new, "notes", FileKind::All)[0], "a/notes new.txt");
        let deep = index(&[("a/b/c/plan.txt", 9), ("plan.txt", 9)]);
        assert_eq!(found(&deep, "plan", FileKind::All)[0], "plan.txt");
        let many: Vec<String> = (0..300).map(|i| format!("f{i}.txt")).collect();
        let many = index(&many.iter().map(|name| (name.as_str(), 1)).collect::<Vec<_>>());
        assert_eq!(found(&many, "txt", FileKind::All).len(), MOST_FOUND);
    }

    #[test]
    fn a_wrong_date_in_the_future_does_not_stay_on_top() {
        let index = index(&[("future.txt", -4000), ("today.txt", 0)]);
        assert_eq!(found(&index, "", FileKind::All), ["today.txt", "future.txt"]);
    }

    #[test]
    fn removing_a_folder_takes_what_is_in_it() {
        let mut index = tree();
        let before = index.len();
        let want = HashMap::from([("c:\\ME\\documents\\OLD".to_string(), true)]);
        let spots = index.spots(&want);
        assert_eq!((spots.len(), spots[0].path.as_str(), spots[0].deep), (1, "C:\\me\\Documents\\old", true));
        assert_eq!(index.name(spots[0].inside[0]), "deep");
        index.remove(spots[0].at);
        index.settle();
        assert_eq!(found(&index, "report", FileKind::All).len(), 4);
        index.tidy();
        assert_eq!(index.len(), before - 4);
        assert_eq!(found(&index, "report", FileKind::All).len(), 4);
        assert_eq!(found(&index, "cat", FileKind::All), ["Pictures/cat.png"]);
        assert_eq!(index, FileIndex::read(&saved(&index), 7).unwrap().0);
    }

    #[test]
    fn a_missing_folder_leads_to_the_one_above() {
        let index = tree();
        let want = |path: &str| index.spots(&HashMap::from([(path.to_string(), false)]));
        assert_eq!(want("C:\\me\\Music\\new\\newer")[0].path, "C:\\me\\Music");
        assert_eq!(want("C:\\me\\Music\\new\\newer")[0].inside.len(), 3);
        assert_eq!(want("C:\\me")[0].path, "C:\\me");
        assert!(want("C:\\men").is_empty() && want("D:\\me").is_empty());
        assert_eq!(want("C:\\me\\Pictures\\cat.png")[0].path, "C:\\me\\Pictures");
    }

    #[test]
    fn parts_join_into_the_same_list() {
        let mut one = FileIndex::default();
        let root = one.add(NO_PARENT, "C:\\", true, 0).unwrap();
        let mut part = FileIndex::part(one.next());
        let folder = part.add(root, "a", true, 1).unwrap();
        let file = part.add(folder, "b.txt", false, 2).unwrap();
        assert!(one.join(&part));
        assert!(!one.join(&part));
        assert_eq!(one.path(file), "C:\\a\\b.txt");
        assert_eq!(one.path(folder), "C:\\a");
        assert_eq!(one.entries.last().unwrap().depth, 2);
        assert_eq!(one.add(99, "x", false, 0), None);
        assert_eq!(one.add(root, "", false, 0), None);
        assert_eq!(one.add(root, &"x".repeat(70_000), false, 0), None);
        assert!(one.touch(file, 5) && !one.touch(file, 5) && !one.touch(77, 5));
    }

    fn saved(index: &FileIndex) -> Vec<u8> {
        let mut bytes = Vec::new();
        index.write(7, 123, &mut bytes).unwrap();
        bytes
    }

    #[test]
    fn a_damaged_file_is_never_read() {
        let index = tree();
        let good = saved(&index);
        assert_eq!(FileIndex::read(&good, 7), Some((index, 123)));
        assert!(FileIndex::read(&good, 8).is_none());
        for end in 0..good.len() {
            assert!(FileIndex::read(&good[..end], 7).is_none(), "cut at {end}");
        }
        let mut longer = good.clone();
        longer.push(0);
        assert!(FileIndex::read(&longer, 7).is_none());
        let mut random = 1u64;
        let mut next = || {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (random >> 33) as usize
        };
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= (next() % 255 + 1) as u8;
            assert!(FileIndex::read(&bad, 7).is_none(), "changed at {at}");
        }
        for size in 0..300 {
            let bytes: Vec<u8> = (0..size).map(|_| next() as u8).collect();
            assert!(FileIndex::read(&bytes, 7).is_none());
        }
        assert_eq!(FileIndex::read(&saved(&FileIndex::default()), 7), Some((FileIndex::default(), 123)));
    }

    #[test]
    fn wrong_numbers_with_a_right_check_number_are_not_read_either() {
        let good = saved(&tree());
        let names_end = good.len() - 8;
        let entries_end = HEAD + tree().len() * ENTRY_BYTES;
        let mut refused = 0;
        for at in HEAD..entries_end {
            for value in [0, 1, 0x7f, 0xff] {
                let mut bad = good.clone();
                bad[at] = value;
                let mut sum = Sum(0);
                sum.add(&bad[..HEAD]);
                sum.add(&bad[HEAD..entries_end]);
                sum.add(&bad[entries_end..names_end]);
                bad[names_end..].copy_from_slice(&sum.0.to_le_bytes());
                match FileIndex::read(&bad, 7) {
                    Some((index, _)) => {
                        index.search("report a", FileKind::All, NOW, &never_stop).unwrap();
                        index.search("", FileKind::All, NOW, &never_stop).unwrap();
                    }
                    None => refused += 1,
                }
            }
        }
        assert!(refused > 100);
    }

    #[test]
    fn typed_paths() {
        let typed = |text: &str| typed_path(text, "C:\\Users\\me");
        let folder = |folder: &str, rest: &str| Some(Typed::Folder { folder: folder.into(), rest: rest.into() });
        assert_eq!(typed("C:\\"), folder("C:\\", ""));
        assert_eq!(typed("c:"), folder("C:\\", ""));
        assert_eq!(typed("C:/Users"), folder("C:\\", "Users"));
        assert_eq!(typed("C:\\Users\\"), folder("C:\\Users", ""));
        assert_eq!(typed("\"C:\\Program Files\\a\""), folder("C:\\Program Files", "a"));
        assert_eq!(typed("~"), folder("C:\\Users\\me", ""));
        assert_eq!(typed("~\\Documents\\rep"), folder("C:\\Users\\me\\Documents", "rep"));
        assert_eq!(typed("C:\\a\\..\\b\\.\\c"), folder("C:\\b", "c"));
        assert_eq!(typed("C:\\..\\..\\"), folder("C:\\", ""));
        assert_eq!(typed("\\\\nas\\films\\new\\x"), folder("\\\\nas\\films\\new", "x"));
        assert_eq!(typed("//nas/films/"), folder("\\\\nas\\films", ""));
        for text in ["\\\\", "\\\\nas", "\\\\nas\\films", "\\\\?\\C:\\x", "\\\\.\\pipe\\x"] {
            assert_eq!(typed(text), Some(Typed::Unready), "{text}");
        }
        for text in ["", "report", "a/b", "c:x", "re:port", "~x", "\\x"] {
            assert_eq!(typed(text), None, "{text}");
        }
    }

    #[test]
    fn a_folder_shows_folders_first_and_hidden_things_only_by_name() {
        let list = || {
            [("b.txt", false, false), ("Zoo", true, false), ("AppData", true, true), ("a.txt", false, false), (".git", true, false)]
                .map(|(name, folder, hidden)| (Found { path: join("C:\\me", name), folder, changed: 0 }, hidden))
                .to_vec()
        };
        let names = |rest: &str, kind| -> Vec<String> {
            pick(list(), rest, kind).into_iter().map(|found| found.path[6..].to_string()).collect()
        };
        assert_eq!(names("", FileKind::All), [".git", "Zoo", "a.txt", "b.txt"]);
        assert_eq!(names("app", FileKind::All), ["AppData"]);
        assert!(names("data", FileKind::All).is_empty());
        assert_eq!(names(".g", FileKind::All), [".git"]);
        assert_eq!(names("txt", FileKind::All), ["a.txt", "b.txt"]);
        assert_eq!(names("*.txt", FileKind::Documents).len(), 2);
        assert_eq!(names("", FileKind::Folders), [".git", "Zoo"]);
    }

    fn big(count: usize) -> FileIndex {
        const WORDS: [&str; 16] = [
            "report", "invoice", "holiday", "IMG", "notes", "Module", "test", "readme", "config", "Texture", "index",
            "main", "Übung", "backup", "music", "draft",
        ];
        let mut index = FileIndex::default();
        let mut folders = vec![index.add(NO_PARENT, "C:\\", true, 0).unwrap()];
        let mut random = 7u64;
        for i in 0..count {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let pick = |shift: u32, most: usize| (random >> shift) as usize % most;
            let up = folders[pick(20, folders.len())];
            let folder = i % 10 == 0;
            let ending = if folder { "" } else { [".txt", ".png", ".rs", ".pdf"][pick(50, 4)] };
            let name = format!("{}_{}{i}{ending}", WORDS[pick(30, 16)], WORDS[pick(40, 16)]);
            let at = index.add(up, &name, folder, NOW - pick(25, 90_000_000) as i64).unwrap();
            if folder {
                folders.push(at);
            }
        }
        index
    }

    #[test]
    fn many_names_do_not_take_long() {
        let index = big(60_000);
        let started = std::time::Instant::now();
        assert_eq!(found(&index, "report notes", FileKind::All).len(), MOST_FOUND);
        let limit = if cfg!(debug_assertions) { 1500 } else { 50 };
        assert!(started.elapsed().as_millis() < limit, "{:?}", started.elapsed());
    }

    #[test]
    #[ignore = "speed, for cargo test --release"]
    fn six_hundred_thousand_names() {
        let index = big(600_000);
        for text in ["", "r", "report", "report notes 12", "IMG .png", "ubu", "rnt", "zzzz", "music/draft", "config test.pdf"] {
            let mut times: Vec<_> = (0..7)
                .map(|_| {
                    let started = std::time::Instant::now();
                    std::hint::black_box(index.search(text, FileKind::All, NOW, &never_stop));
                    started.elapsed()
                })
                .collect();
            times.sort();
            println!("{text:?}: middle {:?}, worst {:?}", times[3], times[6]);
            assert!(times[3].as_millis() < 50);
        }
        let started = std::time::Instant::now();
        let bytes = saved(&index);
        println!("{} MB written in {:?}", bytes.len() / 1_000_000, started.elapsed());
        let started = std::time::Instant::now();
        assert!(FileIndex::read(&bytes, 7).is_some());
        println!("read in {:?}", started.elapsed());
    }
}
