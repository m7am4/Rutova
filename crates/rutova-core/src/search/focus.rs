//! Focus sessions:

use super::clips::file_name;
use crate::{Error, Json, Result};

pub const MINUTES: [Option<u32>; 7] = [Some(15), Some(25), Some(45), Some(60), Some(90), Some(120), None];
pub const SNOOZES: [u32; 4] = [1, 3, 5, 10];

const DAY: i64 = 24 * 60 * 60;
const MOST_GROUPS: usize = 100;
const MOST_ENTRIES: usize = 200;
const LONGEST_GOAL: usize = 200;

// ---- Web sites ----

/// Letters of other alphabets the way the internet writes them (RFC 3492), without the "xn--".
fn punycode(label: &str) -> Option<String> {
    let mut out: String = label.chars().filter(char::is_ascii).collect();
    let basic = out.len() as u32;
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias, mut done) = (128u32, 0u32, 72u32, basic);
    let total = label.chars().count() as u32;
    while done < total {
        let next = label.chars().map(u32::from).filter(|c| *c >= n).min()?;
        delta = delta.checked_add((next - n).checked_mul(done + 1)?)?;
        n = next;
        for c in label.chars().map(u32::from) {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c != n {
                continue;
            }
            let (mut q, mut k) = (delta, 36);
            loop {
                let t = if k <= bias { 1 } else { (k - bias).min(26) };
                let digit = if q < t { q } else { t + (q - t) % (36 - t) };
                out.push(char::from(if digit < 26 { b'a' + digit as u8 } else { b'0' + (digit - 26) as u8 }));
                if q < t {
                    break;
                }
                q = (q - t) / (36 - t);
                k += 36;
            }
            delta = if done == basic { delta / 700 } else { delta / 2 };
            delta += delta / (done + 1);
            let mut steps = 0;
            while delta > 455 {
                delta /= 35;
                steps += 36;
            }
            bias = steps + 36 * delta / (delta + 38);
            delta = 0;
            done += 1;
        }
        delta += 1;
        n += 1;
    }
    Some(out)
}

/// The name of the site in an address:
pub fn site(address: &str) -> Option<String> {
    let address = address.trim();
    if address.is_empty() || address.len() > 100_000 {
        return None;
    }
    let address = address.strip_prefix("view-source:").unwrap_or(address);
    let (scheme, rest) = match address.split_once("://") {
        Some((scheme, rest)) if ["http", "https"].iter().any(|web| scheme.eq_ignore_ascii_case(web)) => (true, rest),
        Some((before, _)) if before.contains(['/', '?', '#']) => (false, address),
        Some(_) => return None,
        None => (false, address),
    };
    let place = rest.split(['/', '\\', '?', '#']).next()?;
    if !scheme && place.contains('@') {
        return None;
    }
    let place = place.rsplit('@').next()?;
    let host = match place.split_once(':') {
        Some((host, port)) if port.is_empty() || port.parse::<u16>().is_ok() => host,
        Some(_) => return None,
        None => place,
    };
    let host: String = host.chars().map(|c| if "\u{3002}\u{ff0e}\u{ff61}".contains(c) { '.' } else { c }).collect();
    let host = host.strip_suffix('.').unwrap_or(&host).to_lowercase();
    let mut labels = Vec::new();
    for label in host.split('.') {
        let clean = label.chars().all(|c| {
            c.is_ascii_alphanumeric() || c == '-' || c == '_' || !(c.is_ascii() || c.is_control() || c.is_whitespace())
        });
        if label.is_empty() || label.len() > 250 || !clean {
            return None;
        }
        labels.push(if label.is_ascii() { label.to_string() } else { format!("xn--{}", punycode(label)?) });
    }
    if labels.len() < 2 && !(scheme || host == "localhost") {
        return None;
    }
    if labels.len() > 2 && labels[0] == "www" {
        labels.remove(0);
    }
    Some(labels.join("."))
}

/// Whether `site` is the one of the rule or a part of it:
pub fn matches(site: &str, rule: &str) -> bool {
    let (Some(site), Some(rule)) = (self::site(site), site_rule(rule)) else {
        return false;
    };
    site.strip_suffix(rule.as_str()).is_some_and(|before| before.is_empty() || before.ends_with('.'))
}

/// A site as the user writes it.
fn site_rule(text: &str) -> Option<String> {
    let text = text.trim();
    site(text.strip_prefix("*.").unwrap_or(text))
}

// ---- Apps ----

/// The name of the program, or the id of a Store app, in small letters.
fn app_name(app: &str) -> String {
    let app = app.trim();
    if app.contains('!') && !app.contains(['\\', '/']) {
        return app.to_lowercase();
    }
    file_name(app).to_lowercase()
}

/// `names` are all names of one app:
fn app_matches(names: &[String], rule: &str) -> bool {
    let rule = app_name(rule);
    let is_package = !rule.contains('!') && rule.contains('_');
    !rule.is_empty()
        && names.iter().map(|name| app_name(name)).any(|name| {
            name == rule || (is_package && name.split_once('!').is_some_and(|(package, _)| package == rule))
        })
}

// ---- Groups ----

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub apps: Vec<String>,
    pub sites: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub goal: String,
    pub minutes: Option<u32>,
    pub allow: bool,
    pub groups: Vec<String>,
}

fn one_line(text: &str, most: usize) -> String {
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

fn texts(list: &[String]) -> Json {
    Json::from(list.iter().map(|text| Json::from(text.as_str())).collect::<Vec<_>>())
}

fn read_texts(value: &Json, key: &str) -> Vec<String> {
    let list = value.array_field(key).into_iter().flatten().filter_map(Json::as_str);
    list.map(|text| one_line(text, 1_000)).filter(|text| !text.is_empty()).take(MOST_ENTRIES).collect()
}

impl Plan {
    fn tidy(mut self) -> Self {
        self.goal = one_line(&self.goal, LONGEST_GOAL);
        self.minutes = self.minutes.map(|minutes| minutes.clamp(1, 24 * 60));
        self
    }

    fn json(&self) -> Json {
        let mut out = Json::object();
        out.set("goal", self.goal.as_str());
        if let Some(minutes) = self.minutes {
            out.set("minutes", minutes);
        }
        out.set("allow", self.allow);
        out.set("groups", texts(&self.groups));
        out
    }

    fn parse(value: &Json) -> Option<Self> {
        value.is_object().then(|| {
            Self {
                goal: value.str_field("goal").unwrap_or_default().into(),
                minutes: value.num_field("minutes").filter(|n| (1.0..=1e6).contains(n)).map(|n| n as u32),
                allow: value.bool_field("allow").unwrap_or(false),
                groups: read_texts(value, "groups"),
            }
            .tidy()
        })
    }
}

const SOCIAL: (&str, &[&str], &[&str]) = (
    "Social Media",
    &[
        "Discord.exe",
        "Facebook.Facebook_8xx8rvfyw5nnt",
        "Facebook.InstagramBeta_8xx8rvfyw5nnt",
        "BytedancePte.Ltd.TikTok_6yccndn6064se",
    ],
    &[
        "facebook.com",
        "instagram.com",
        "tiktok.com",
        "x.com",
        "twitter.com",
        "reddit.com",
        "snapchat.com",
        "threads.com",
        "threads.net",
        "discord.com",
        "pinterest.com",
        "tumblr.com",
        "bsky.app",
    ],
);

const VIDEO: (&str, &[&str], &[&str]) = (
    "Video",
    &[
        "4DF9E0F8.Netflix_mcm4njqhnhss8",
        "AmazonVideo.PrimeVideo_pwbj9vvecjh7j",
        "Disney.37853FC22B2CE_6rarf9sa4v8jt",
    ],
    &[
        "youtube.com",
        "youtu.be",
        "netflix.com",
        "twitch.tv",
        "primevideo.com",
        "disneyplus.com",
        "hbomax.com",
        "max.com",
        "hulu.com",
        "crunchyroll.com",
        "dailymotion.com",
        "vimeo.com",
        "bilibili.com",
    ],
);

const GAMES: (&str, &[&str], &[&str]) = (
    "Games",
    &[
        "steam.exe",
        "steamwebhelper.exe",
        "EpicGamesLauncher.exe",
        "RobloxPlayerBeta.exe",
        "MinecraftLauncher.exe",
        "Minecraft.Windows.exe",
        "XboxPcApp.exe",
        "Battle.net.exe",
        "EADesktop.exe",
        "UbisoftConnect.exe",
        "upc.exe",
        "GalaxyClient.exe",
        "Riot Client.exe",
        "RiotClientUx.exe",
        "LeagueClientUx.exe",
        "League of Legends.exe",
        "VALORANT-Win64-Shipping.exe",
        "FortniteClient-Win64-Shipping.exe",
        "RocketLeague.exe",
        "cs2.exe",
        "dota2.exe",
        "GTA5.exe",
        "GTA5_Enhanced.exe",
        "Overwatch.exe",
        "GenshinImpact.exe",
    ],
    &[
        "store.steampowered.com",
        "steamcommunity.com",
        "epicgames.com",
        "chess.com",
        "lichess.org",
        "poki.com",
        "crazygames.com",
        "miniclip.com",
        "coolmathgames.com",
        "itch.io",
    ],
);

const NEWS: (&str, &[&str], &[&str]) = (
    "News",
    &["Microsoft.BingNews_8wekyb3d8bbwe"],
    &[
        "bbc.com",
        "bbc.co.uk",
        "cnn.com",
        "nytimes.com",
        "theguardian.com",
        "reuters.com",
        "apnews.com",
        "aljazeera.com",
        "washingtonpost.com",
        "foxnews.com",
        "msn.com",
        "news.google.com",
        "news.yahoo.com",
    ],
);

/// The user's groups, and what the last session was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rooms {
    pub groups: Vec<Group>,
    pub last: Option<Plan>,
    next: u64,
}

impl Default for Rooms {
    /// With the ready groups.
    fn default() -> Self {
        let own = |list: &[&str]| list.iter().map(|text| text.to_string()).collect();
        let groups: Vec<Group> = [SOCIAL, VIDEO, GAMES, NEWS]
            .iter()
            .enumerate()
            .map(|(at, (name, apps, sites))| Group {
                id: format!("group:{}", at + 1),
                name: name.to_string(),
                apps: own(apps),
                sites: own(sites),
            })
            .collect();
        Self { next: groups.len() as u64, groups, last: None }
    }
}

/// Every app once, every site in its short form once.
fn tidy_lists(group: &mut Group) {
    let mut apps: Vec<String> = Vec::new();
    for app in std::mem::take(&mut group.apps) {
        let app = one_line(&app, 1_000);
        if !app.is_empty() && !apps.iter().any(|known| app_name(known) == app_name(&app)) {
            apps.push(app);
        }
    }
    let mut sites: Vec<String> = Vec::new();
    for site in group.sites.iter().filter_map(|site| site_rule(site)) {
        if !sites.contains(&site) {
            sites.push(site);
        }
    }
    apps.truncate(MOST_ENTRIES);
    sites.truncate(MOST_ENTRIES);
    (group.apps, group.sites) = (apps, sites);
}

impl Rooms {
    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|group| group.id == id)
    }

    pub fn name(&self, id: &str) -> Option<&str> {
        self.group(id).map(|group| group.name.as_str())
    }

    /// Saves a group; one with an id that is not known is new.
    pub fn save_group(&mut self, mut new: Group) -> Result<String> {
        new.name = one_line(&new.name, 100);
        if new.name.is_empty() {
            return Err(Error::new("Give it a name"));
        }
        for text in new.sites.iter().map(|text| text.trim()).filter(|text| !text.is_empty()) {
            if site_rule(text).is_none() {
                return Err(Error::new("Write web sites like youtube.com"));
            }
        }
        tidy_lists(&mut new);
        let full = self.groups.len() >= MOST_GROUPS;
        match self.groups.iter_mut().find(|group| group.id == new.id) {
            Some(old) => *old = new.clone(),
            None if full => return Err(Error::new("There are too many groups")),
            None => {
                self.next += 1;
                new.id = format!("group:{}", self.next);
                self.groups.push(new.clone());
            }
        }
        Ok(new.id)
    }

    pub fn remove(&mut self, id: &str) {
        self.groups.retain(|group| group.id != id);
        if let Some(last) = &mut self.last {
            last.groups.retain(|group| group != id);
        }
    }

    pub fn json(&self) -> Json {
        let groups = self.groups.iter().map(|group| {
            let mut out = Json::object();
            out.set("id", group.id.as_str());
            out.set("name", group.name.as_str());
            out.set("apps", texts(&group.apps));
            out.set("sites", texts(&group.sites));
            out
        });
        let mut value = Json::object();
        value.set("schema", 1);
        value.set("next", self.next as f64);
        value.set("groups", groups.collect::<Vec<_>>());
        if let Some(last) = &self.last {
            value.set("last", last.json());
        }
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        let list = value.array_field("groups").ok_or_else(|| Error::new("The focus groups are not readable"))?;
        let mut out = Self { groups: Vec::new(), last: None, next: 0 };
        for entry in list.iter().take(MOST_GROUPS) {
            let id = entry.str_field("id").unwrap_or_default();
            let number = id.strip_prefix("group:").and_then(|n| n.parse::<u64>().ok());
            let Some(n) = number.filter(|n| *n < 1_000_000_000_000_000 && format!("group:{n}") == id) else {
                continue;
            };
            let name = one_line(entry.str_field("name").unwrap_or_default(), 100);
            let mut group =
                Group { id: id.into(), name, apps: read_texts(entry, "apps"), sites: read_texts(entry, "sites") };
            tidy_lists(&mut group);
            if group.name.is_empty() || out.group(id).is_some() {
                continue;
            }
            out.next = out.next.max(n);
            out.groups.push(group);
        }
        out.next = out.next.max(value.num_field("next").filter(|n| *n >= 0.0 && *n < 1e15).unwrap_or(0.0) as u64);
        out.last = value.get("last").and_then(Plan::parse);
        Ok(out)
    }
}

// ---- The session ----

/// What the time brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Nothing,
    Again,
    Over,
}

/// Something that is blocked.
#[derive(Clone, PartialEq, Eq)]
pub enum Blocked {
    App(String),
    Site(String),
}

/// A running session.
#[derive(Clone)]
pub struct Session {
    pub plan: Plan,
    apps: Vec<String>,
    sites: Vec<String>,
    left: i64,
    since: i64,
    paused: Option<Option<i64>>,
    snoozes: Vec<(Blocked, i64)>,
    over: bool,
}

fn rules(plan: &Plan, rooms: &Rooms) -> Result<(Vec<String>, Vec<String>)> {
    let groups: Vec<&Group> = plan.groups.iter().filter_map(|id| rooms.group(id)).collect();
    let apps: Vec<String> = groups.iter().flat_map(|group| group.apps.iter().cloned()).collect();
    let sites: Vec<String> = groups.iter().flat_map(|group| group.sites.iter().cloned()).collect();
    if groups.is_empty() {
        return Err(Error::new("Pick a group"));
    }
    if apps.is_empty() && sites.is_empty() {
        return Err(Error::new("Add an app or a web site to this group"));
    }
    Ok((apps, sites))
}

fn length(plan: &Plan) -> i64 {
    plan.minutes.map_or(DAY, |minutes| i64::from(minutes) * 60).clamp(60, DAY)
}

impl Session {
    pub fn new(plan: Plan, rooms: &Rooms, now: i64) -> Result<Self> {
        let plan = plan.tidy();
        let (apps, sites) = rules(&plan, rooms)?;
        let left = length(&plan);
        Ok(Self { plan, apps, sites, left, since: now, paused: None, snoozes: Vec::new(), over: false })
    }

    /// Another goal or group leaves the clock alone.
    pub fn change(&mut self, plan: Plan, rooms: &Rooms, now: i64) -> Result<()> {
        let plan = plan.tidy();
        let (apps, sites) = rules(&plan, rooms)?;
        self.settle(now);
        if plan.minutes != self.plan.minutes {
            self.left = length(&plan);
        }
        (self.apps, self.sites, self.plan) = (apps, sites, plan);
        self.snoozes.clear();
        Ok(())
    }

    /// Takes the time since the last call off what is left.
    fn settle(&mut self, now: i64) {
        let mut gone = now.saturating_sub(self.since).max(0);
        if now < self.since {
            self.snoozes.clear();
        }
        self.since = now;
        if let Some(pause) = &mut self.paused {
            let Some(rest) = pause else { return };
            if *rest > gone {
                *rest -= gone;
                return;
            }
            gone -= *rest;
            self.paused = None;
        }
        self.left = (self.left - gone).max(0);
    }

    pub fn step(&mut self, now: i64) -> Step {
        if self.over {
            return Step::Nothing;
        }
        let (paused, snoozes) = (self.paused.is_some(), self.snoozes.len());
        self.settle(now);
        self.snoozes.retain(|(_, until)| *until > now);
        if self.left == 0 {
            self.over = true;
            return Step::Over;
        }
        let again = paused != self.paused.is_some() || snoozes != self.snoozes.len();
        if again { Step::Again } else { Step::Nothing }
    }

    /// Without minutes it waits for `resume`.
    pub fn pause(&mut self, minutes: Option<u32>, now: i64) {
        self.settle(now);
        self.paused = Some(minutes.map(|minutes| i64::from(minutes.clamp(1, 24 * 60)) * 60));
    }

    pub fn resume(&mut self, now: i64) {
        self.settle(now);
        self.paused = None;
    }

    pub fn paused(&self) -> bool {
        self.paused.is_some()
    }

    /// Seconds left of a pause that ends by itself.
    pub fn pause_left(&self, now: i64) -> Option<i64> {
        self.paused.flatten().map(|rest| (rest - (now - self.since).max(0)).max(0))
    }

    /// Seconds left of the session.
    pub fn left(&self, now: i64) -> i64 {
        let gone = now.saturating_sub(self.since).max(0);
        let gone = match self.paused {
            Some(None) => 0,
            Some(Some(rest)) => (gone - rest).max(0),
            None => gone,
        };
        (self.left - gone).max(0)
    }

    /// Seconds a session without a limit has run.
    pub fn used(&self, now: i64) -> i64 {
        length(&self.plan) - self.left(now)
    }

    /// Whether addresses have to be read at all.
    pub fn has_sites(&self) -> bool {
        !self.sites.is_empty()
    }

    fn snoozed(&self, now: i64, same: impl Fn(&Blocked) -> bool) -> bool {
        self.snoozes.iter().any(|(what, until)| *until > now && same(what))
    }

    /// `names`:
    pub fn blocks_app(&self, names: &[String], browser: bool, now: i64) -> Option<Blocked> {
        let first = names.first()?;
        if self.paused() || self.over {
            return None;
        }
        let rule = self.apps.iter().find(|rule| app_matches(names, rule));
        let what = match (self.plan.allow, rule) {
            (false, None) | (true, Some(_)) => return None,
            (true, None) if browser && self.has_sites() => return None,
            (true, None) => first,
            (false, Some(rule)) => rule,
        };
        let snoozed = self.snoozed(now, |one| matches!(one, Blocked::App(app) if app_matches(names, app)));
        (!snoozed).then(|| Blocked::App(what.clone()))
    }

    pub fn blocks_site(&self, site: &str, now: i64) -> Option<Blocked> {
        if self.paused() || self.over || !self.has_sites() {
            return None;
        }
        let rule = self.sites.iter().find(|rule| matches(site, rule));
        let what = match (self.plan.allow, rule) {
            (false, None) | (true, Some(_)) => return None,
            (true, None) => self::site(site)?,
            (false, Some(rule)) => rule.clone(),
        };
        let snoozed = self.snoozed(now, |one| matches!(one, Blocked::Site(rule) if matches(site, rule)));
        (!snoozed).then_some(Blocked::Site(what))
    }

    pub fn snooze(&mut self, what: Blocked, minutes: u32, now: i64) {
        self.snoozes.retain(|(known, _)| *known != what);
        self.snoozes.push((what, now + i64::from(minutes.clamp(1, 60)) * 60));
    }

    /// `date` is the usual time in seconds since 1970.
    pub fn json(&self, now: i64, date: i64) -> Json {
        let mut state = self.clone();
        state.settle(now);
        let mut value = Json::object();
        value.set("schema", 1);
        value.set("saved", date);
        value.set("plan", state.plan.json());
        value.set("apps", texts(&state.apps));
        value.set("sites", texts(&state.sites));
        value.set("left", state.left);
        value.set("paused", state.paused.is_some());
        if let Some(rest) = state.paused.flatten() {
            value.set("pause_left", rest);
        }
        value
    }

    /// None for one that is over, or that was left alone for more than a day.
    pub fn parse(value: &Json, now: i64, date: i64) -> Result<Option<Self>> {
        let bad = || Error::new("The focus session is not readable");
        let plan = value.get("plan").and_then(Plan::parse).ok_or_else(bad)?;
        let number = |key: &str| value.num_field(key).filter(|n| n.is_finite());
        let left = number("left").ok_or_else(bad)?;
        let saved = number("saved").ok_or_else(bad)?;
        let (apps, sites) = (read_texts(value, "apps"), read_texts(value, "sites"));
        let paused = value.bool_field("paused").unwrap_or(false);
        if left < 1.0 || date as f64 - saved > DAY as f64 || (apps.is_empty() && sites.is_empty()) {
            return Ok(None);
        }
        Ok(Some(Self {
            left: left.min(length(&plan) as f64) as i64,
            plan,
            apps,
            sites,
            since: now,
            paused: paused.then(|| number("pause_left").map(|n| n.clamp(1.0, DAY as f64) as i64)),
            snoozes: Vec::new(),
            over: false,
        }))
    }
}

/// "24:59", or "1:05:09" from one hour on.
pub fn time_text(seconds: i64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// "12 min" or "1 h 5 min", for a session without a limit.
pub fn long_text(seconds: i64) -> String {
    let (h, m) = (seconds / 3600, seconds / 60 % 60);
    if h > 0 { format!("{h} h {m} min") } else { format!("{m} min") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(apps: &[&str], sites: &[&str]) -> (Rooms, Plan) {
        let list = |list: &[&str]| list.iter().map(|text| text.to_string()).collect();
        let mut rooms = Rooms::default();
        let new = Group { name: "Test".into(), apps: list(apps), sites: list(sites), ..Default::default() };
        let id = rooms.save_group(new).unwrap();
        (rooms, Plan { groups: vec![id], minutes: Some(25), ..Default::default() })
    }

    fn session(apps: &[&str], sites: &[&str], allow: bool) -> Session {
        let (rooms, plan) = group(apps, sites);
        Session::new(Plan { allow, ..plan }, &rooms, 100).unwrap()
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|text| text.to_string()).collect()
    }

    fn app(session: &Session, list: &[&str], now: i64) -> bool {
        session.blocks_app(&names(list), false, now).is_some()
    }

    #[test]
    fn the_site_of_an_address() {
        for (address, wanted) in [
            ("https://www.YouTube.com/watch?v=1", "youtube.com"),
            ("youtube.com", "youtube.com"),
            ("youtube.com/watch?to=https://other.com", "youtube.com"),
            ("HTTP://m.youtube.com:8080/", "m.youtube.com"),
            ("https://youtube.com./x", "youtube.com"),
            ("https://youtube.com:/x", "youtube.com"),
            ("https://youtube.com@other.com/", "other.com"),
            ("https://other.com\\@youtube.com/", "other.com"),
            ("https://other.com?youtube.com", "other.com"),
            ("https://other.com#youtube.com", "other.com"),
            ("view-source:https://a.com/", "a.com"),
            ("http://localhost:3000/a", "localhost"),
            ("localhost:3000", "localhost"),
            ("192.168.1.1/admin", "192.168.1.1"),
            ("https://www.com/", "www.com"),
            ("https://münchen.de/", "xn--mnchen-3ya.de"),
            ("https://MÜNCHEN.de/", "xn--mnchen-3ya.de"),
            ("https://xn--mnchen-3ya.de/", "xn--mnchen-3ya.de"),
            ("https://bücher.example", "xn--bcher-kva.example"),
            ("https://例え。テスト/", "xn--r8jz45g.xn--zckzah"),
            ("пример.рф", "xn--e1afmkfd.xn--p1ai"),
        ] {
            assert_eq!(site(address).as_deref(), Some(wanted), "{address}");
        }
        for nothing in [
            "", " ", "hello", "hello world", "what is youtube.com", "about:blank", "chrome://newtab/", "edge://settings",
            "file:///C:/youtube.com", "javascript:alert(1)", "data:text/html,youtube.com", "https://", "https:///x",
            "a..b", ".com", "youtube.com:99999", "[::1]:80", "C:\\youtube.com\\a", "mailto:me@youtube.com",
        ] {
            assert_eq!(site(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn a_rule_means_the_site_and_its_parts() {
        for (site, rule) in [
            ("youtube.com", "youtube.com"),
            ("www.youtube.com", "youtube.com"),
            ("youtube.com", "www.youtube.com"),
            ("m.youtube.com", "YouTube.com"),
            ("a.b.youtube.com", "https://www.youtube.com/feed"),
            ("m.youtube.com:443", "*.youtube.com"),
            ("xn--mnchen-3ya.de", "münchen.de"),
            ("www.MÜNCHEN.de", "xn--mnchen-3ya.de"),
        ] {
            assert!(matches(site, rule), "{site} {rule}");
        }
        for (site, rule) in [
            ("notyoutube.com", "youtube.com"),
            ("youtube.com.evil.net", "youtube.com"),
            ("youtube.com", "m.youtube.com"),
            ("youtube.co", "youtube.com"),
            ("youtube.com", ""),
            ("youtube.com", "com"),
            ("youtube.com", "."),
            ("", "youtube.com"),
            ("", ""),
        ] {
            assert!(!matches(site, rule), "{site} {rule}");
        }
    }

    #[test]
    fn odd_addresses_do_no_harm() {
        for text in ["\u{0}", "xn--", "https://xn--/", "\u{202e}moc.a", "é", &"ü".repeat(300), &"a.".repeat(5_000)] {
            let _ = site(text);
            let _ = matches(text, text);
        }
    }

    #[test]
    fn block_and_allow() {
        let block = session(&["Steam.exe", "Maker.App_hash", "Maker.Two_hash!One"], &["youtube.com"], false);
        assert!(app(&block, &["C:\\Games\\STEAM.exe"], 100) && app(&block, &["host.exe", "Maker.App_hash!Any"], 100));
        assert!(app(&block, &["maker.two_hash!one"], 100) && !app(&block, &["maker.two_hash!two"], 100));
        assert!(!app(&block, &["notsteam.exe"], 100) && !app(&block, &[], 100));
        assert!(block.blocks_site("m.youtube.com", 100).is_some() && block.blocks_site("github.com", 100).is_none());

        let allow = session(&["code.exe"], &["github.com"], true);
        assert!(!app(&allow, &["Code.exe"], 100) && app(&allow, &["steam.exe"], 100) && !app(&allow, &[], 100));
        assert!(allow.blocks_app(&names(&["chrome.exe"]), true, 100).is_none());
        assert!(allow.blocks_site("youtube.com", 100).is_some() && allow.blocks_site("docs.github.com", 100).is_none());
        assert!(allow.blocks_site("", 100).is_none());

        let no_sites = session(&["code.exe"], &[], true);
        assert!(no_sites.blocks_app(&names(&["chrome.exe"]), true, 100).is_some());
        assert!(!no_sites.has_sites() && no_sites.blocks_site("youtube.com", 100).is_none());
    }

    #[test]
    fn a_snooze_is_for_one_thing_and_ends() {
        let mut one = session(&["a.exe", "b.exe"], &["youtube.com", "x.com"], false);
        let what = one.blocks_app(&names(&["A.exe"]), false, 100).unwrap();
        one.snooze(what, 5, 100);
        assert!(!app(&one, &["a.exe"], 399) && app(&one, &["b.exe"], 399));
        let what = one.blocks_site("m.youtube.com", 100).unwrap();
        one.snooze(what, 1, 100);
        assert!(one.blocks_site("youtube.com", 159).is_none() && one.blocks_site("x.com", 159).is_some());
        assert_eq!(one.step(159), Step::Nothing);
        assert_eq!(one.step(160), Step::Again);
        assert!(one.blocks_site("youtube.com", 160).is_some());
        assert_eq!(one.step(400), Step::Again);
        assert!(app(&one, &["a.exe"], 400));
        assert_eq!(one.step(401), Step::Nothing);
    }

    #[test]
    fn a_snooze_in_allow_mode_is_for_the_visited_app_or_site() {
        let mut one = session(&["code.exe"], &["github.com"], true);
        let what = one.blocks_app(&names(&["C:\\steam.exe"]), false, 100).unwrap();
        one.snooze(what, 5, 100);
        assert!(!app(&one, &["D:\\steam.exe"], 200) && app(&one, &["other.exe"], 200));
        let what = one.blocks_site("youtube.com", 100).unwrap();
        one.snooze(what, 5, 100);
        assert!(one.blocks_site("youtube.com", 200).is_none() && one.blocks_site("x.com", 200).is_some());
        assert!(!one.json(200, 0).dump().contains("youtube"));
    }

    #[test]
    fn it_ends_once() {
        let mut one = session(&["a.exe"], &[], false);
        assert_eq!(one.left(100), 1500);
        assert_eq!(one.step(1599), Step::Nothing);
        assert_eq!(one.left(1599), 1);
        assert_eq!(one.step(1600), Step::Over);
        assert_eq!(one.step(1601), Step::Nothing);
        assert!(!app(&one, &["a.exe"], 1601));
        let mut late = session(&["a.exe"], &[], false);
        assert_eq!((late.step(i64::MAX), late.step(i64::MAX)), (Step::Over, Step::Nothing));
    }

    #[test]
    fn a_pause_keeps_the_time() {
        let mut one = session(&["a.exe"], &["x.com"], false);
        one.pause(None, 160);
        assert!(one.paused() && !app(&one, &["a.exe"], 160) && one.blocks_site("x.com", 160).is_none());
        assert_eq!((one.left(9_999_999), one.step(9_999_999)), (1440, Step::Nothing));
        one.resume(10_000_000);
        assert_eq!(one.left(10_000_010), 1430);

        one.pause(Some(5), 10_000_010);
        assert_eq!((one.left(10_000_300), one.pause_left(10_000_300)), (1430, Some(10)));
        assert_eq!(one.step(10_000_309), Step::Nothing);
        assert_eq!(one.left(10_000_312), 1428);
        assert_eq!(one.step(10_000_312), Step::Again);
        assert!(!one.paused() && one.left(10_000_312) == 1428);
    }

    #[test]
    fn a_clock_that_jumps_back_takes_nothing() {
        let mut one = session(&["a.exe"], &[], false);
        assert_eq!(one.step(200), Step::Nothing);
        assert_eq!(one.left(5), 1400);
        assert_eq!(one.step(5), Step::Nothing);
        assert_eq!(one.left(15), 1390);
    }

    #[test]
    fn it_goes_on_after_a_restart() {
        let mut one = session(&["a.exe"], &["youtube.com"], true);
        one.plan.goal = "Write".into();
        let saved = Json::parse(&one.json(400, 1_000).dump()).unwrap();
        let back = Session::parse(&saved, 7, 5_000).unwrap().unwrap();
        assert_eq!((back.left(7), back.left(17), &back.plan), (1200, 1190, &one.plan));
        assert!(back.blocks_site("x.com", 7).is_some() && !back.paused());
        assert!(Session::parse(&saved, 7, 10).unwrap().is_some());
        assert!(Session::parse(&saved, 7, 1_000 + DAY + 1).unwrap().is_none());

        one.pause(Some(5), 400);
        let back = Session::parse(&one.json(460, 0), 0, 0).unwrap().unwrap();
        assert_eq!((back.paused(), back.pause_left(0), back.left(0)), (true, Some(240), 1200));
        one.pause(None, 460);
        let back = Session::parse(&one.json(470, 0), 0, 0).unwrap().unwrap();
        assert_eq!((back.paused(), back.pause_left(0), back.left(99)), (true, None, 1200));
    }

    #[test]
    fn broken_sessions() {
        for text in ["{}", "[]", "1", "{\"plan\":{}}", "{\"plan\":{},\"left\":\"x\",\"saved\":0}", "{\"plan\":1,\"left\":5,\"saved\":0}"] {
            assert!(Session::parse(&Json::parse(text).unwrap(), 0, 0).is_err(), "{text}");
        }
        let text = |left: &str| format!("{{\"plan\":{{\"minutes\":30}},\"left\":{left},\"saved\":0,\"apps\":[\"a.exe\",5,\"\"]}}");
        let read = |left: &str| Session::parse(&Json::parse(&text(left)).unwrap(), 0, 0).unwrap();
        assert_eq!(read("1e300").unwrap().left(0), 1800);
        assert!(read("0").is_none() && read("-5").is_none());
    }

    #[test]
    fn at_most_a_day() {
        let (rooms, plan) = group(&["a.exe"], &[]);
        for minutes in [None, Some(u32::MAX), Some(1440)] {
            let mut one = Session::new(Plan { minutes, ..plan.clone() }, &rooms, 0).unwrap();
            assert_eq!(one.left(0), DAY);
            assert_eq!((one.used(120), one.step(DAY)), (120, Step::Over));
        }
        assert_eq!(Session::new(Plan { minutes: Some(0), ..plan }, &rooms, 0).unwrap().left(0), 60);
    }

    #[test]
    fn changing_a_running_session() {
        let (rooms, plan) = group(&["a.exe"], &[]);
        let mut one = Session::new(plan.clone(), &rooms, 0).unwrap();
        one.change(Plan { goal: " Read \n more ".into(), ..plan.clone() }, &rooms, 60).unwrap();
        assert_eq!((one.left(60), one.plan.goal.as_str()), (1440, "Read more"));
        one.change(Plan { minutes: Some(15), ..plan.clone() }, &rooms, 120).unwrap();
        assert_eq!(one.left(120), 900);
        assert!(one.change(Plan { groups: vec!["group:99".into()], ..plan }, &rooms, 120).is_err());
        assert_eq!(one.left(120), 900);
    }

    #[test]
    fn groups_are_saved_and_read_again() {
        let mut rooms = Rooms::default();
        assert_eq!(rooms.groups.len(), 4);
        for ready in rooms.groups.clone() {
            assert_eq!(rooms.save_group(ready.clone()).unwrap(), ready.id);
            assert_eq!(rooms.group(&ready.id), Some(&ready));
        }
        let new = Group {
            name: " My  group ".into(),
            apps: names(&["A.exe", "a.exe", " "]),
            sites: names(&["https://www.youtube.com/x", "youtube.com", "", "*.x.com"]),
            ..Default::default()
        };
        let id = rooms.save_group(new).unwrap();
        assert_eq!((id.as_str(), rooms.name(&id)), ("group:5", Some("My group")));
        let saved = rooms.group(&id).unwrap();
        assert_eq!((saved.apps.clone(), saved.sites.clone()), (names(&["A.exe"]), names(&["youtube.com", "x.com"])));
        rooms.last = Some(Plan { goal: "g".into(), minutes: None, allow: true, groups: vec![id.clone(), "group:1".into()] });
        assert_eq!(Rooms::parse(&Json::parse(&rooms.json().dump()).unwrap()).unwrap(), rooms);

        rooms.remove(&id);
        rooms.remove("group:2");
        assert_eq!(rooms.last.as_ref().unwrap().groups, ["group:1"]);
        let mut again = Rooms::parse(&rooms.json()).unwrap();
        assert_eq!(again.groups.len(), 3);
        let more = Group { name: "n".into(), apps: names(&["b.exe"]), ..Default::default() };
        assert_eq!(again.save_group(more).unwrap(), "group:6");
    }

    #[test]
    fn groups_that_are_not_right() {
        let mut rooms = Rooms::default();
        let mut save = |name: &str, apps: &[&str], sites: &[&str]| {
            rooms.save_group(Group { name: name.into(), apps: names(apps), sites: names(sites), ..Default::default() }).is_ok()
        };
        assert!(!save("", &["a.exe"], &[]));
        assert!(!save("a", &[], &["youtube"]) && !save("a", &[], &["you tube.com"]) && !save("a", &[], &["me@mail.com"]));
        assert!(save("a", &[], &["youtube.com"]));
    }

    #[test]
    fn an_empty_group_is_kept_but_starts_nothing() {
        let (mut rooms, plan) = group(&["a.exe"], &[]);
        let empty = rooms.save_group(Group { name: "Empty".into(), ..Default::default() }).unwrap();
        let rooms = Rooms::parse(&Json::parse(&rooms.json().dump()).unwrap()).unwrap();
        assert_eq!(rooms.name(&empty), Some("Empty"));
        let only = Plan { groups: vec![empty.clone()], ..plan.clone() };
        assert!(Session::new(only.clone(), &rooms, 0).is_err());
        let both = Plan { groups: vec![empty, plan.groups[0].clone()], ..plan };
        let mut one = Session::new(both, &rooms, 0).unwrap();
        assert!(one.change(only, &rooms, 0).is_err() && app(&one, &["a.exe"], 0));
        let one = session(&["zoo.exe", "name_hash!app"], &[], false);
        assert!(app(&one, &["C:\\Zoo.exe"], 100) && app(&one, &["host.exe", "Name_Hash!App"], 100));
    }

    #[test]
    fn broken_groups() {
        for text in ["{}", "[]", "null", "{\"groups\":{}}"] {
            assert!(Rooms::parse(&Json::parse(text).unwrap()).is_err(), "{text}");
        }
        let text = r#"{"groups":[1,{"id":"group:01","name":"a"},{"id":"x","name":"a"},{"id":"group:3","name":""},
            {"id":"group:7","name":"ok","apps":"no","sites":["a.com",3,"nothing"]},{"id":"group:7","name":"twice"}],
            "next":-4,"last":[]}"#;
        let rooms = Rooms::parse(&Json::parse(text).unwrap()).unwrap();
        assert_eq!((rooms.groups.len(), rooms.next, &rooms.last), (1, 7, &None));
        assert_eq!(rooms.groups[0].sites, ["a.com"]);
    }

    #[test]
    fn times() {
        assert_eq!([0, 59, 60, 3599, 3600, 86_400].map(time_text), ["0:00", "0:59", "1:00", "59:59", "1:00:00", "24:00:00"]);
        assert_eq!([0, 65, 3_900].map(long_text), ["0 min", "1 min", "1 h 5 min"]);
    }
}
