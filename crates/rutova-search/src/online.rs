//! What the panel knows from the internet, when it needs something new, and how it is fetched.

use rutova_core::search::calc::Clock;
use rutova_core::search::calendar::{by_day, Calendar, Event};
use rutova_core::search::online::{self, Rates, Share, Spot, Weather};
use rutova_core::Json;
use rutova_win::media::Playing;
use rutova_win::web;

const MINUTE: i64 = 60_000;
const RATES: i64 = 12 * 60 * MINUTE;
const WEATHER: i64 = 20 * MINUTE;
const SHARE: i64 = 2 * MINUTE;
const SCHEDULE: i64 = 15 * MINUTE;
const PLAYING: i64 = 20_000;
pub const REST: i64 = 2_000;
const UNKNOWN: i64 = MINUTE;
const HERE: i64 = 60 * MINUTE;
const FORECAST: &str = "https://api.open-meteo.com/";
const KEPT: usize = 8;
pub const AHEAD: i64 = 14;
const MOST_EVENTS: usize = 600;
const OFFLINE: &str = "No connection. Trying again...";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Need {
    Rates,
    Weather(String),
    Share(String),
    Translate { text: String, from: String, to: String },
    Schedule,
    Playing,
}

pub enum Got {
    Rates(Rates),
    Weather(Weather),
    Share(Share),
    Translated(String, Option<String>),
    Schedule { events: Vec<Event>, problem: String },
    Playing(Option<Playing>),
}

/// A calendar the user added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub name: String,
    pub link: String,
}

/// Small boxes above the list of an empty bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    Weather,
    Events,
    Playing,
    Notes,
    Focus,
}

impl Card {
    pub const ALL: [Card; 5] = [Card::Weather, Card::Events, Card::Playing, Card::Notes, Card::Focus];
    pub const MOST: usize = 4;

    pub fn title(self) -> &'static str {
        match self {
            Card::Weather => "Weather",
            Card::Events => "Next Event",
            Card::Playing => "Now Playing",
            Card::Notes => "Notes",
            Card::Focus => "Focus",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Card::Weather => "weather",
            Card::Events => "events",
            Card::Playing => "playing",
            Card::Notes => "notes",
            Card::Focus => "focus",
        }
    }
}

/// One line of the schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub event: Event,
    pub start: i64,
    pub end: i64,
}

#[derive(Default)]
pub struct Web {
    pub home: String,
    pub fahrenheit: bool,
    pub first_day: u32,
    pub cards: Vec<Card>,
    pub from: String,
    pub to: String,
    pub sources: Vec<Source>,
    pub rates: Option<(Rates, i64)>,
    pub weather: Vec<(String, Weather, i64)>,
    pub shares: Vec<(String, Share, i64)>,
    pub translated: Option<(Need, String, Option<String>)>,
    pub entries: Vec<Entry>,
    pub days: Vec<(i64, Vec<usize>)>,
    pub schedule_at: Option<i64>,
    pub schedule_problem: String,
    pub playing: Option<Playing>,
    pub playing_at: Option<i64>,
    pub failed: Vec<(Need, String, i64)>,
    pub prefs_changed: bool,
    pub sources_changed: bool,
    pub rates_changed: bool,
}

/// Whether this problem can be over the next moment.
fn passes(problem: &str) -> bool {
    problem == OFFLINE || problem.ends_with("no connection")
}

impl Web {
    /// Something did not come because of the connection.
    pub fn waits(&self) -> bool {
        self.failed.iter().any(|failed| passes(&failed.1))
    }

    pub fn try_again(&mut self) {
        self.failed.retain(|failed| !passes(&failed.1));
    }

    pub fn prefs(&self) -> Json {
        let mut value = Json::object();
        let mut cards = Json::array();
        for card in &self.cards {
            cards.push(card.id());
        }
        value.set("cards", cards);
        value.set("from", self.from.as_str());
        value.set("to", self.to.as_str());
        value
    }

    pub fn read_prefs(&mut self, value: &Json) {
        let known = |code: &str| online::LANGUAGES.iter().any(|language| language.0 == code);
        self.cards.clear();
        for id in value.array_field("cards").into_iter().flatten().filter_map(Json::as_str) {
            if let Some(card) = Card::ALL.into_iter().find(|card| card.id() == id && !self.cards.contains(card)) {
                self.cards.push(card);
            }
        }
        self.cards.truncate(Card::MOST);
        self.from = value.str_field("from").filter(|code| known(code)).unwrap_or_default().into();
        self.to = value.str_field("to").filter(|code| known(code)).unwrap_or("en").into();
    }

    pub fn pack_sources(&self) -> String {
        let mut list = Json::array();
        for source in &self.sources {
            let mut one = Json::object();
            one.set("name", source.name.as_str());
            one.set("link", source.link.as_str());
            list.push(one);
        }
        list.dump()
    }

    pub fn read_sources(&mut self, text: &str) {
        let list = Json::parse(text).ok();
        self.sources = list.as_ref().and_then(Json::as_array).into_iter().flatten().filter_map(|one| {
            Some(Source { name: one.str_field("name")?.into(), link: one.str_field("link")?.into() })
        }).collect();
    }

    /// Rates from last time.
    pub fn read_rates(&mut self, value: &Json) {
        self.rates = Rates::parse(value).map(|rates| (rates, 0));
    }

    pub fn weather_of(&self, place: &str) -> Option<&Weather> {
        self.weather.iter().find(|known| known.0 == place).map(|known| &known.1)
    }

    pub fn problem(&self, need: &Need) -> Option<&str> {
        self.failed.iter().find(|failed| failed.0 == *need).map(|failed| failed.1.as_str())
    }

    /// Whether there is nothing to fetch for this now.
    pub fn has(&self, need: &Need, now: i64) -> bool {
        let young = |at: i64, most: i64| (0..most).contains(&(now - at));
        if self.failed.iter().any(|failed| failed.0 == *need && young(failed.2, if passes(&failed.1) { REST } else { UNKNOWN })) {
            return true;
        }
        match need {
            Need::Rates => self.rates.as_ref().is_some_and(|rates| young(rates.1, RATES)),
            Need::Weather(place) => self.weather.iter().any(|known| known.0 == *place && young(known.2, WEATHER)),
            Need::Share(name) => self.shares.iter().any(|known| known.0 == *name && young(known.2, SHARE)),
            Need::Translate { .. } => self.translated.as_ref().is_some_and(|known| known.0 == *need),
            Need::Schedule => self.sources.is_empty() || self.schedule_at.is_some_and(|at| young(at, SCHEDULE)),
            Need::Playing => self.playing_at.is_some_and(|at| young(at, PLAYING)),
        }
    }

    pub fn take(&mut self, need: Need, got: Result<Got, String>, now: i64, clock: &dyn Clock) {
        self.failed.retain(|failed| failed.0 != need && now - failed.2 < UNKNOWN);
        let got = match got {
            Ok(got) => got,
            Err(problem) => {
                self.failed.push((need, problem, now));
                return;
            }
        };
        match (got, &need) {
            (Got::Rates(rates), _) => {
                self.rates = Some((rates, now));
                self.rates_changed = true;
            }
            (Got::Weather(weather), Need::Weather(place)) => {
                self.weather.retain(|known| known.0 != *place);
                self.weather.insert(0, (place.clone(), weather, now));
                self.weather.truncate(KEPT);
            }
            (Got::Share(share), Need::Share(name)) => {
                self.shares.retain(|known| known.0 != *name);
                self.shares.insert(0, (name.clone(), share, now));
                self.shares.truncate(KEPT);
            }
            (Got::Translated(text, found), _) => self.translated = Some((need, text, found)),
            (Got::Schedule { events, problem }, _) => {
                self.place_events(events, now, clock);
                self.schedule_problem = problem;
                self.schedule_at = Some(now);
            }
            (Got::Playing(playing), _) => {
                self.playing = playing;
                self.playing_at = Some(now);
            }
            _ => {}
        }
    }

    /// Sorts the events into days as this PC's clock counts them.
    pub fn place_events(&mut self, events: Vec<Event>, now: i64, clock: &dyn Clock) {
        let offset = |utc: i64| clock.local_offset(utc);
        let local = |utc: i64| utc + i64::from(clock.local_offset(utc)) * 60;
        let today = local(now / 1000).div_euclid(86_400);
        let from = now / 1000 - local(now / 1000).rem_euclid(86_400);
        self.days = by_day(&events, from, from + (AHEAD + 1) * 86_400, &offset);
        self.days.retain(|day| (today..=today + AHEAD).contains(&day.0));
        self.entries =
            events.into_iter().map(|event| Entry { start: local(event.start), end: local(event.end), event }).collect();
    }

    /// The event that runs or comes next, and nothing that lasts all day.
    pub fn next(&self, now: i64) -> Option<&Entry> {
        let mut coming: Vec<&Entry> =
            self.entries.iter().filter(|entry| !entry.event.all_day && entry.end > now && entry.start < now + AHEAD * 86_400).collect();
        coming.sort_by_key(|entry| (entry.start + 600 < now, entry.start));
        coming.first().copied()
    }
}

/// The town of this PC, asked once an hour.
fn here(now: i64, ask: impl FnOnce() -> Result<Spot, String>) -> Result<Spot, String> {
    static LAST: std::sync::Mutex<Option<(Spot, i64)>> = std::sync::Mutex::new(None);
    let known = LAST.lock().ok().and_then(|last| last.clone()).filter(|last| (0..HERE).contains(&(now - last.1)));
    if let Some((spot, _)) = known {
        return Ok(spot);
    }
    let spot = ask()?;
    if let Ok(mut last) = LAST.lock() {
        *last = Some((spot.clone(), now));
    }
    Ok(spot)
}

/// Goes online.
pub fn fetch(need: &Need, sources: &[Source], now: i64, clock: &dyn Clock) -> Result<Got, String> {
    let json = |url: &str| -> Result<Json, String> {
        let body = web::get(url, "application/json", 512 * 1024).map_err(|error| error.message().to_string())?;
        Json::parse(&String::from_utf8_lossy(&body)).map_err(|_| "odd answer".into())
    };
    match need {
        Need::Rates => {
            let answer = json("https://api.frankfurter.dev/v2/rates?base=USD").map_err(|_| OFFLINE)?;
            Ok(Got::Rates(Rates::parse(&answer).ok_or("The rates could not be read.")?))
        }
        Need::Weather(place) => {
            web::warm(FORECAST);
            let spot: Spot = if place.is_empty() {
                here(now, || {
                    let near = json("https://get.geojs.io/v1/ip/geo.json").map_err(|_| OFFLINE)?;
                    online::here(&near).ok_or_else(|| "Your place was not found. Type a town.".into())
                })?
            } else {
                let name = web::escaped(place);
                let url = format!("https://geocoding-api.open-meteo.com/v1/search?name={name}&count=1&language=en&format=json");
                online::spot(&json(&url).map_err(|_| OFFLINE)?).ok_or("This place was not found.")?
            };
            let url = format!(
                "https://api.open-meteo.com/v1/forecast?latitude={:.2}&longitude={:.2}\
                 &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,is_day\
                 &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max\
                 &timezone=auto&forecast_days=6",
                spot.latitude, spot.longitude
            );
            let answer = json(&url).map_err(|_| OFFLINE)?;
            Ok(Got::Weather(Weather::parse(&answer, &spot.name).ok_or("The weather could not be read.")?))
        }
        Need::Share(name) => {
            let url = format!("https://query1.finance.yahoo.com/v8/finance/chart/{}?interval=1d&range=2d", web::escaped(name));
            let answer = json(&url).map_err(|problem| match problem.as_str() {
                "HTTP 429" => "Too many questions right now. Try again later.",
                code if code.starts_with("HTTP") => "",
                _ => OFFLINE,
            })?;
            Ok(Got::Share(Share::parse(&answer).ok_or("")?))
        }
        Need::Translate { text, from, to } => {
            let from = if from.is_empty() { "autodetect" } else { from };
            let (mut out, mut found) = (Vec::new(), None);
            for piece in online::pieces(text) {
                let url = format!("https://api.mymemory.translated.net/get?q={}&langpair={from}%7C{to}", web::escaped(&piece));
                let answer = json(&url).map_err(|problem| {
                    if problem == "HTTP 429" { "The free translations for today are used up. Try again tomorrow." } else { OFFLINE }
                })?;
                let (part, language) = online::translated(&answer)?;
                out.push(part);
                found = found.or(language);
            }
            Ok(Got::Translated(out.join(" "), found))
        }
        Need::Schedule => {
            let (mut events, mut problem) = (Vec::new(), String::new());
            let local = now / 1000 + i64::from(clock.local_offset(now / 1000)) * 60;
            let from = now / 1000 - local.rem_euclid(86_400) - 31 * 86_400;
            for (at, source) in sources.iter().enumerate() {
                match read_calendar(&source.link) {
                    Ok(calendar) => {
                        let offset = |utc: i64| clock.local_offset(utc);
                        let found = calendar.events(from, from + 100 * 86_400, MOST_EVENTS, &offset);
                        events.extend(found.into_iter().map(|event| Event { calendar: at, ..event }));
                    }
                    Err(why) => problem = format!("{}: {why}", source.name),
                }
            }
            if events.is_empty() && !problem.is_empty() {
                return Err(problem);
            }
            events.sort_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
            Ok(Got::Schedule { events, problem })
        }
        Need::Playing => Ok(Got::Playing(rutova_win::media::playing())),
    }
}

/// A calendar from an address or a file.
pub fn read_calendar(link: &str) -> Result<Calendar, String> {
    const MOST: usize = 12 * 1024 * 1024;
    let bytes = if link.starts_with("https://") {
        web::get(link, "text/calendar, */*", MOST).map_err(|error| match error.message() {
            "too long" => "This calendar is too big.",
            code if code.starts_with("HTTP") => "The link does not work any more.",
            _ => "no connection",
        })?
    } else {
        if std::fs::metadata(link).map_or(0, |file| file.len()) > MOST as u64 {
            return Err("This calendar is too big.".into());
        }
        std::fs::read(link).map_err(|_| "The file is not there any more.")?
    };
    Calendar::parse(&String::from_utf8_lossy(&bytes)).ok_or_else(|| "This is not a calendar. Use the iCal link.".into())
}

/// The link of a new calendar in the form that is kept, or what is wrong with it.
pub fn calendar_link(text: &str) -> Result<String, &'static str> {
    let text = text.trim().trim_matches('"');
    let lower = text.to_lowercase();
    if let Some(rest) = lower.strip_prefix("webcal://") {
        return Ok(format!("https://{}", &text[text.len() - rest.len()..]));
    }
    if lower.starts_with("https://") {
        return if text.contains(char::is_whitespace) { Err("This is not a link") } else { Ok(format!("https://{}", &text[8..])) };
    }
    if lower.starts_with("http://") {
        return Err("The link must start with https");
    }
    if lower.ends_with(".ics") && std::path::Path::new(text).is_absolute() {
        return Ok(text.into());
    }
    Err("Paste an iCal link or the path of an .ics file")
}

/// What Windows says about this country.
pub fn country(web: &mut Web) {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK, LOCALE_IMEASURE, LOCALE_SINTLSYMBOL};
    let ask = |what: u32| {
        let mut text = [0u16; 16];
        let length = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), what, Some(&mut text)) };
        String::from_utf16_lossy(&text[..(length.max(1) - 1) as usize])
    };
    web.home = ask(LOCALE_SINTLSYMBOL);
    web.fahrenheit = ask(LOCALE_IMEASURE) == "1" && web.home == "USD";
    web.first_day = ask(LOCALE_IFIRSTDAYOFWEEK).parse::<u32>().map_or(1, |day| (day + 1) % 7);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::Fixed;

    const NOW: i64 = 1_798_000_000_000;

    #[test]
    fn something_fresh_or_just_failed_is_not_asked_again() {
        let mut web = Web::default();
        let here = Need::Weather(String::new());
        assert!(!web.has(&here, NOW) && web.has(&Need::Schedule, NOW));
        web.take(here.clone(), Err(OFFLINE.into()), NOW, &Fixed);
        assert!(web.has(&here, NOW + REST - 1) && !web.has(&here, NOW + REST));
        assert!(web.waits() && web.problem(&here) == Some(OFFLINE));
        let odd = Need::Share("ODD".into());
        web.take(odd.clone(), Err(String::new()), NOW, &Fixed);
        web.try_again();
        assert!(!web.waits() && !web.has(&here, NOW) && web.has(&odd, NOW + 30_000));
        web.take(Need::Playing, Ok(Got::Playing(None)), NOW, &Fixed);
        assert!(web.has(&Need::Playing, NOW + 1_000) && !web.has(&Need::Playing, NOW + PLAYING));
        web.sources.push(Source { name: "Work".into(), link: "https://a.example/x.ics".into() });
        assert!(!web.has(&Need::Schedule, NOW));
    }

    #[test]
    fn choices_and_calendars_come_back() {
        let mut web = Web { cards: vec![Card::Notes, Card::Weather], from: "de".into(), to: "ar".into(), ..Web::default() };
        web.sources.push(Source { name: "Work".into(), link: "https://a.example/x.ics".into() });
        let mut other = Web::default();
        other.read_prefs(&web.prefs());
        other.read_sources(&web.pack_sources());
        assert_eq!((&other.cards, &other.from, &other.to, &other.sources), (&web.cards, &web.from, &web.to, &web.sources));
        other.read_prefs(&Json::parse(r#"{"cards":["notes","notes","x",3,"focus"],"to":"xx","from":7}"#).unwrap());
        assert_eq!((other.cards.len(), other.to.as_str(), other.from.as_str()), (2, "en", ""));
        other.read_sources("broken");
        assert!(other.sources.is_empty());
    }

    #[test]
    fn a_link_to_a_calendar_is_checked() {
        assert_eq!(calendar_link(" webcal://P.example/A.ics "), Ok("https://P.example/A.ics".into()));
        assert_eq!(calendar_link("HTTPS://p.example/A.ics"), Ok("https://p.example/A.ics".into()));
        assert_eq!(calendar_link("\"C:\\My Files\\work.ICS\""), Ok("C:\\My Files\\work.ICS".into()));
        for bad in ["http://p.example/a.ics", "work.ics", "", "https://a b", "C:\\x.txt"] {
            assert!(calendar_link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_next_event_is_the_one_to_care_about() {
        let event = |title: &str, start: i64, end: i64, all_day: bool| Entry {
            event: Event { title: title.into(), start, end, all_day, place: String::new(), notes: String::new(), link: String::new(), call: false, calendar: 0 },
            start,
            end,
        };
        let web = Web {
            entries: vec![event("Holiday", 0, 90_000, true), event("Course", 1_000, 9_000, false), event("Call", 5_200, 6_000, false)],
            ..Web::default()
        };
        assert_eq!(web.next(1_100).unwrap().event.title, "Course");
        assert_eq!(web.next(5_000).unwrap().event.title, "Call");
        assert_eq!(web.next(7_000).unwrap().event.title, "Course");
        assert!(web.next(9_000).is_none());
    }

    #[test]
    fn a_calendar_file_becomes_a_schedule() {
        let path = std::env::temp_dir().join(format!("rutova-calendar-{}.ics", std::process::id()));
        let text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Stand-up\r\n\
            DTSTART:20261201T060000Z\r\nDTEND:20261201T063000Z\r\nRRULE:FREQ=DAILY\r\n\
            LOCATION:https://meet.google.com/abc-defg-hij\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        std::fs::write(&path, text).unwrap();
        let sources = [Source { name: "Work".into(), link: path.to_string_lossy().into() }];
        let got = fetch(&Need::Schedule, &sources, NOW, &Fixed);
        let mut web = Web { sources: sources.to_vec(), ..Web::default() };
        web.take(Need::Schedule, got, NOW, &Fixed);
        assert_eq!(web.days.len(), AHEAD as usize + 1);
        let next = web.next(NOW / 1000 + 480 * 60).unwrap();
        assert!(next.event.call && next.event.title == "Stand-up" && next.start.rem_euclid(86_400) == 14 * 3_600);
        std::fs::write(&path, "hello").unwrap();
        assert!(matches!(fetch(&Need::Schedule, &sources, NOW, &Fixed), Err(problem) if problem.starts_with("Work: This is not")));
        std::fs::remove_file(&path).unwrap();
        assert!(fetch(&Need::Schedule, &sources, NOW, &Fixed).is_err());
    }

    #[test]
    fn the_town_of_this_pc_is_asked_once_an_hour() {
        let spot = |name: &str| Spot { name: name.into(), latitude: 1.0, longitude: 2.0 };
        assert!(here(NOW, || Err("lost".into())).is_err());
        assert_eq!(here(NOW, || Ok(spot("A"))).unwrap().name, "A");
        assert_eq!(here(NOW + HERE - 1, || Ok(spot("B"))).unwrap().name, "A");
        assert_eq!(here(NOW + HERE, || Ok(spot("B"))).unwrap().name, "B");
    }

    /// Counts how often a real network lets a request down:
    #[test]
    #[ignore]
    fn live_steady() {
        let clock = crate::clock::PcClock::default();
        let mut worst = std::time::Duration::ZERO;
        let bad = (0..30)
            .filter(|_| {
                let start = std::time::Instant::now();
                let bad = fetch(&Need::Rates, &[], crate::window::now_ms(), &clock).is_err();
                worst = worst.max(start.elapsed());
                bad
            })
            .count();
        println!("{bad} of 30 failed, the slowest took {worst:?}");
        assert_eq!(bad, 0);
    }

    /// Goes online with neutral examples:
    #[test]
    #[ignore]
    fn live_online() {
        let clock = crate::clock::PcClock::default();
        let now = crate::window::now_ms();
        let translate = Need::Translate { text: "Guten Morgen, wie geht es dir?".into(), from: String::new(), to: "en".into() };
        for need in [Need::Rates, Need::Weather("paris".into()), Need::Share("AAPL".into()), translate, Need::Playing] {
            let text = match fetch(&need, &[], now, &clock) {
                Ok(Got::Rates(rates)) => format!("{} {:?}", rates.day, rates.change(100.0, "USD", "SAR")),
                Ok(Got::Weather(weather)) => format!("{weather:?}"),
                Ok(Got::Share(share)) => share.text(),
                Ok(Got::Translated(text, found)) => format!("{text} {found:?}"),
                Ok(Got::Playing(playing)) => format!("something plays: {}", playing.is_some()),
                Ok(Got::Schedule { events, .. }) => events.len().to_string(),
                Err(problem) => format!("problem {problem}"),
            };
            println!("{need:?}\n  {text}");
            assert!(!text.starts_with("problem"), "{text}");
        }
        assert!(matches!(fetch(&Need::Weather("qqqxyzzy".into()), &[], now, &clock), Err(problem) if problem.contains("not found")));
        assert!(matches!(fetch(&Need::Share("QQQXYZZY".into()), &[], now, &clock), Err(problem) if problem.is_empty()));
    }
}
