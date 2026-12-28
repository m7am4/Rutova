//! Weather, translations, the schedule and the cards inside the panel.

use crate::online::{Card, Entry, Need, Source};
use crate::pages::{Field, Form, FormFor, Page};
use crate::state::{Act, Effect, Go, Row, State};
use crate::tools::NoteDo;
use rutova_core::search::calc::{Answer, Clock};
use rutova_core::search::calendar::date_of;
use rutova_core::search::fuzzy;
use rutova_core::search::online::{self, amount, ask, degrees, sky, Ask, LANGUAGES};

const WAIT: &str = "Looking it up...";
const PAUSE: u32 = 350;
const LONG_PAUSE: u32 = 500;
const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

pub fn month_name(month: u32) -> &'static str {
    MONTHS[(month.clamp(1, 12) - 1) as usize]
}

/// The first of 1970 was a Thursday.
pub fn weekday(day: i64) -> &'static str {
    DAYS[(day + 4).rem_euclid(7) as usize]
}

/// "Today", "Tomorrow" or "Friday 1 January".
pub fn day_name(day: i64, today: i64) -> String {
    match day - today {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        _ => {
            let (_, month, date) = date_of(day);
            format!("{} {date} {}", weekday(day), month_name(month))
        }
    }
}

pub fn clock_time(seconds: i64) -> String {
    let rest = seconds.rem_euclid(86_400);
    format!("{:02}:{:02}", rest / 3600, rest / 60 % 60)
}

/// "09:00 to 10:00" or "All day".
pub fn span(entry: &Entry) -> String {
    if entry.event.all_day {
        return "All day".into();
    }
    if entry.end <= entry.start {
        return clock_time(entry.start);
    }
    format!("{} to {}", clock_time(entry.start), clock_time(entry.end))
}

fn on_board(page: Page) -> bool {
    matches!(page, Page::Weather | Page::Translate | Page::Schedule | Page::Cards)
}

impl State {
    fn today(&self, now: i64) -> i64 {
        self.local(now / 1000).div_euclid(86_400)
    }

    // ----- Answers while typing -----

    /// An answer that needs the internet, or a line that says it is on its way.
    pub fn online_answer(&mut self, text: &str) -> Option<Answer> {
        self.asked = if self.settings.online { ask(text, &self.web.home) } else { None };
        let card = |question: String, answer: String, copy: String| Some(Answer { question, answer, copy });
        let waiting = |need: &Need, question: String| {
            let answer = self.web.problem(need).unwrap_or(WAIT);
            (!answer.is_empty()).then(|| Answer { question, answer: answer.into(), copy: String::new() })
        };
        match self.asked.as_ref()? {
            Ask::Money { amount: sum, from, to } => {
                let question = amount(*sum, from);
                match &self.web.rates {
                    Some((rates, _)) => {
                        let (answer, copy) = rates.change(*sum, from, to)?;
                        card(question, format!("{answer} {to}"), copy)
                    }
                    None => waiting(&Need::Rates, question),
                }
            }
            Ask::Weather(place) => match self.web.weather_of(place) {
                Some(weather) => {
                    let (sky, sign) = sky(weather.code, weather.night);
                    let now = degrees(weather.now, self.web.fahrenheit);
                    card(weather.place.clone(), format!("{sign} {now} {sky}"), format!("{}: {now}, {sky}", weather.place))
                }
                None => waiting(&Need::Weather(place.clone()), if place.is_empty() { "Weather".into() } else { title_case(place) }),
            },
            Ask::Share(name) => match self.web.shares.iter().find(|share| share.0 == *name) {
                Some((_, share, _)) => card(share.name.clone(), share.text(), share.copy()),
                None => waiting(&Need::Share(name.clone()), name.clone()),
            },
        }
    }

    /// What the screen shows and is not known yet, each with the milliseconds to wait before asking.
    pub fn needs(&self, now: i64) -> Vec<(Need, u32)> {
        let mut out: Vec<(Need, u32)> = Vec::new();
        let on = self.settings.online;
        let text = self.line.text().trim();
        match self.page {
            Page::Root if self.cards_shown() => {
                for card in &self.web.cards {
                    match card {
                        Card::Weather if on => out.push((Need::Weather(String::new()), 10)),
                        Card::Events => out.push((Need::Schedule, 10)),
                        Card::Playing => out.push((Need::Playing, 10)),
                        _ => {}
                    }
                }
            }
            Page::Root => match &self.asked {
                Some(Ask::Money { .. }) => out.push((Need::Rates, 10)),
                Some(Ask::Weather(place)) => out.push((Need::Weather(place.clone()), PAUSE)),
                Some(Ask::Share(name)) => out.push((Need::Share(name.clone()), PAUSE)),
                None => {}
            },
            Page::Weather if on => {
                out.push((Need::Weather(text.to_lowercase()), if text.is_empty() { 10 } else { PAUSE }));
            }
            Page::Translate if on => out.extend(self.translation_wanted().map(|need| (need, LONG_PAUSE))),
            Page::Schedule => out.push((Need::Schedule, 10)),
            _ => {}
        }
        out.retain(|need| !self.web.has(&need.0, now));
        out
    }

    pub fn translation_wanted(&self) -> Option<Need> {
        let text = self.line.text().trim();
        (!text.is_empty()).then(|| Need::Translate { text: text.into(), from: self.web.from.clone(), to: self.web.to.clone() })
    }

    /// The finished translation of what is typed now.
    pub fn translation(&self) -> Option<(&str, Option<&str>)> {
        let wanted = self.translation_wanted()?;
        let known = self.web.translated.as_ref().filter(|known| known.0 == wanted)?;
        Some((&known.1, known.2.as_deref()))
    }

    /// Who the answer on the screen comes from.
    pub fn source(&self) -> String {
        const WEATHER: &str = "Weather by Open-Meteo.com";
        match (self.page, &self.asked, self.row()) {
            (Page::Weather, _, Some(Row::Board)) => WEATHER.into(),
            (Page::Translate, _, Some(Row::Board)) => "Translated by MyMemory".into(),
            (Page::Schedule, ..) => self.web.schedule_problem.clone(),
            (Page::Root, Some(Ask::Weather(_)), Some(Row::Answer)) => WEATHER.into(),
            (Page::Root, Some(Ask::Money { .. }), Some(Row::Answer)) => match &self.web.rates {
                Some((rates, _)) => {
                    let mut parts = rates.day.splitn(3, '-').skip(1).filter_map(|part| part.parse::<u32>().ok());
                    match (parts.next(), parts.next()) {
                        (Some(month), Some(day)) => format!("Rates of {day} {}, frankfurter.dev", month_name(month)),
                        _ => String::new(),
                    }
                }
                None => String::new(),
            },
            _ => String::new(),
        }
    }

    // ----- Pages -----

    pub fn list_board(&mut self, text: &str) {
        if matches!(self.page, Page::Weather | Page::Translate) {
            self.rows.push(if self.settings.online { Row::Board } else { Row::Off });
        } else if self.page == Page::Cards {
            let mut order = self.web.cards.clone();
            order.extend(Card::ALL.into_iter().filter(|card| !self.web.cards.contains(card)));
            order.retain(|card| text.is_empty() || fuzzy(text, card.title()).is_some());
            self.rows.extend(order.into_iter().map(Row::Card));
        } else {
            for (day, places) in &self.web.days {
                let fits = |at: &&usize| text.is_empty() || fuzzy(text, &self.web.entries[**at].event.title).is_some();
                let found: Vec<Row> = places.iter().filter(fits).map(|at| Row::Event(*at)).collect();
                if !found.is_empty() {
                    self.rows.push(Row::Date(*day));
                    self.rows.extend(found);
                }
            }
            self.rows.push(Row::New);
        }
    }

    /// Opens the page of translations with this text.
    pub fn open_translate(&mut self, text: &str, to: Option<&str>, now: i64, clock: &dyn Clock) -> Effect {
        if let Some(to) = to {
            self.web.to = to.into();
            self.web.prefs_changed = true;
        }
        let effect = self.visit(Page::Translate, now, clock);
        self.line.set(text);
        self.refresh(now, clock);
        effect
    }

    pub fn entry(&self) -> Option<&Entry> {
        match self.row()? {
            Row::Event(at) => self.web.entries.get(*at),
            _ => None,
        }
    }

    pub fn board_label(&self) -> &'static str {
        match (self.row(), self.entry()) {
            (_, Some(entry)) if entry.event.call => "Join Call",
            (_, Some(entry)) if !entry.event.link.is_empty() => "Open Link",
            (_, Some(_)) => "Copy Details",
            (Some(Row::Card(card)), _) => if self.web.cards.contains(card) { "Take Away" } else { "Show" },
            (Some(Row::AskTranslate(..)), _) => "Translate",
            _ if self.board_text().is_empty() => "",
            _ if self.page == Page::Translate => "Copy Translation",
            _ => "Copy",
        }
    }

    /// What the board can put on the clipboard.
    pub fn board_text(&self) -> String {
        match self.page {
            Page::Translate => self.translation().map_or(String::new(), |known| known.0.to_string()),
            Page::Weather => match self.web.weather_of(&self.line.text().trim().to_lowercase()) {
                Some(weather) => {
                    let mut text = format!("{}: {}, {}", weather.place, degrees(weather.now, self.web.fahrenheit), sky(weather.code, weather.night).0);
                    for day in &weather.days {
                        let (high, low) = (degrees(day.high, self.web.fahrenheit), degrees(day.low, self.web.fahrenheit));
                        text += &format!("\n{}: {high} / {low}, {}", day.date, sky(day.code, false).0);
                    }
                    text
                }
                None => String::new(),
            },
            _ => String::new(),
        }
    }

    pub fn details(&self, entry: &Entry) -> String {
        let event = &entry.event;
        let day = day_name(entry.start.div_euclid(86_400), i64::MIN / 4);
        let mut text = format!("{}\n{day}, {}", event.title, span(entry));
        for more in [&event.place, &event.link] {
            if !more.is_empty() {
                text += &format!("\n{more}");
            }
        }
        text
    }

    pub fn board_acts(&self) -> Vec<(Act, String, &'static str)> {
        let act = |act: Act, name: &str, keys: &'static str| (act, name.to_string(), keys);
        let mut acts = Vec::new();
        match self.row() {
            Some(Row::Board) if self.page == Page::Translate => {
                if !self.board_text().is_empty() {
                    acts.push(act(Act::Paste, "Paste Translation", "Ctrl Enter"));
                }
                acts.push(act(Act::FromMenu, "Translate From", "Ctrl O"));
                acts.push(act(Act::Turn, "Swap Languages", "Ctrl S"));
            }
            Some(Row::Event(_)) => {
                acts.push(act(Act::Copy, "Copy Details", "Ctrl Enter"));
                acts.push(act(Act::New, "Add Calendar", "Ctrl N"));
            }
            Some(Row::Card(card)) if self.web.cards.contains(card) => {
                acts.push(act(Act::FavouriteUp, "Move Left", ""));
                acts.push(act(Act::FavouriteDown, "Move Right", ""));
            }
            _ => {}
        }
        if self.page == Page::Schedule && !self.web.sources.is_empty() {
            acts.push(act(Act::DropMenu, "Take a Calendar Away", ""));
        }
        acts
    }

    /// Does what only these pages can.
    pub fn board_act(&mut self, act: Act, now: i64, clock: &dyn Clock) -> Option<Effect> {
        if let (Act::Main, Some(Row::AskTranslate(text, to))) = (act, self.row().cloned()) {
            return Some(self.open_translate(&text, to, now, clock));
        }
        if let (Act::Main, Some(Row::Answer), Some(Ask::Weather(place))) = (act, self.row(), &self.asked) {
            let place = place.clone();
            let effect = self.visit(Page::Weather, now, clock);
            self.line.set(&place);
            self.refresh(now, clock);
            return Some(effect);
        }
        if !on_board(self.page) {
            return None;
        }
        let copy = |text: String| if text.is_empty() { Effect::None } else { Effect::Run(Go::Copy(text)) };
        Some(match act {
            Act::FromMenu => {
                let mut acts = vec![(Act::From(None), "Find it out".to_string(), "")];
                acts.extend(LANGUAGES.iter().enumerate().map(|(at, language)| (Act::From(Some(at)), language.1.to_string(), "")));
                let picked = LANGUAGES.iter().position(|language| language.0 == self.web.from).map_or(0, |at| at + 1);
                self.show_menu(acts, picked, false)
            }
            Act::From(at) => {
                self.web.from = at.and_then(|at| LANGUAGES.get(at)).map_or(String::new(), |language| language.0.into());
                self.web.prefs_changed = true;
                Effect::Redraw
            }
            Act::Turn => {
                let known = self.translation().map(|known| (known.0.to_string(), known.1.map(String::from)));
                let found = known.as_ref().and_then(|known| known.1.clone()).unwrap_or_default();
                let short = found.split('-').next().unwrap_or_default().to_string();
                let from = if self.web.from.is_empty() { short } else { self.web.from.clone() };
                let Some(at) = LANGUAGES.iter().position(|language| language.0 == from) else {
                    self.say("Pick a language to translate from first", now);
                    return Some(Effect::Redraw);
                };
                self.web.from = std::mem::replace(&mut self.web.to, from);
                self.web.prefs_changed = true;
                self.filter = at;
                if let Some((text, _)) = known {
                    self.line.set(&text);
                }
                self.refresh(now, clock);
                Effect::Redraw
            }
            Act::Paste => {
                let text = self.board_text();
                if text.is_empty() { Effect::None } else { Effect::Run(Go::Type(text)) }
            }
            Act::DropMenu => {
                let names = self.web.sources.iter().enumerate();
                let acts = names.map(|(at, source)| (Act::Drop(at), source.name.clone(), "")).collect();
                self.show_menu(acts, 0, false)
            }
            Act::Drop(at) if at < self.web.sources.len() => {
                self.web.sources.remove(at);
                self.web.sources_changed = true;
                self.web.schedule_at = None;
                self.web.place_events(Vec::new(), now, clock);
                self.refresh(now, clock);
                self.say("Taken away", now);
                Effect::Redraw
            }
            Act::New => self.add_calendar(),
            Act::Main if matches!(self.row(), Some(Row::New)) => self.add_calendar(),
            Act::Main | Act::Copy if self.entry().is_some() => {
                let entry = self.entry().cloned()?;
                match act {
                    Act::Main if !entry.event.link.is_empty() => Effect::Run(Go::Address(entry.event.link)),
                    _ => copy(self.details(&entry)),
                }
            }
            Act::Main | Act::FavouriteUp | Act::FavouriteDown if matches!(self.row(), Some(Row::Card(_))) => {
                let Some(Row::Card(card)) = self.row().cloned() else {
                    return None;
                };
                let cards = &mut self.web.cards;
                let place = cards.iter().position(|known| *known == card);
                match (act, place) {
                    (Act::Main, Some(at)) => {
                        cards.remove(at);
                    }
                    (Act::Main, None) if cards.len() >= Card::MOST => {
                        self.say("Four cards fit. Take one away first.", now);
                        return Some(Effect::Redraw);
                    }
                    (Act::Main, None) => cards.push(card),
                    (Act::FavouriteUp, Some(at)) if at > 0 => cards.swap(at, at - 1),
                    (Act::FavouriteDown, Some(at)) if at + 1 < cards.len() => cards.swap(at, at + 1),
                    _ => {}
                }
                self.web.prefs_changed = true;
                self.refresh(now, clock);
                self.picked = self.rows.iter().position(|row| *row == Row::Card(card)).unwrap_or(0);
                Effect::Redraw
            }
            Act::Main if matches!(self.row(), Some(Row::Board)) => copy(self.board_text()),
            _ => return None,
        })
    }

    // ----- Calendars -----

    pub fn add_calendar(&mut self) -> Effect {
        let mut link = Field::link("Link", "", "Secret iCal address, or an .ics file");
        link.secret = false;
        self.show_form(Form {
            title: "Add Calendar".into(),
            fields: vec![Field::new("Name", "", "Work"), link],
            what: FormFor::Calendar,
            at: 0,
            problem: String::new(),
        })
    }

    pub fn save_calendar(&mut self, name: &str, link: &str, now: i64, clock: &dyn Clock) -> Result<Effect, (usize, String)> {
        let link = crate::online::calendar_link(link).map_err(|problem| (1, problem.to_string()))?;
        if self.web.sources.iter().any(|source| source.link == link) {
            return Err((1, "This calendar is there already".into()));
        }
        let name = if name.is_empty() { format!("Calendar {}", self.web.sources.len() + 1) } else { name.to_string() };
        self.web.sources.push(Source { name, link });
        self.web.sources_changed = true;
        self.web.schedule_at = None;
        self.web.failed.retain(|failed| failed.0 != Need::Schedule);
        self.layer = None;
        Ok(self.visit(Page::Schedule, now, clock))
    }

    // ----- Cards -----

    pub fn cards_shown(&self) -> bool {
        self.page == Page::Root && !self.web.cards.is_empty() && self.line.text().trim().is_empty() && !self.compact_now()
    }

    /// Sign, large line and small line of a card.
    pub fn card(&self, card: Card, now: i64) -> (String, String, String) {
        let made = |sign: &str, head: &str, line: &str| (sign.to_string(), head.to_string(), line.to_string());
        let local = self.local(now / 1000);
        match card {
            Card::Weather if !self.settings.online => made("", "Weather", "Online answers are off"),
            Card::Weather => match self.web.weather_of("") {
                Some(weather) => {
                    let (_, sign) = sky(weather.code, weather.night);
                    let place = weather.place.split(',').next().unwrap_or_default();
                    made(sign, &degrees(weather.now, self.web.fahrenheit), place)
                }
                None => made("", "Weather", self.web.problem(&Need::Weather(String::new())).unwrap_or(WAIT)),
            },
            Card::Events if self.web.sources.is_empty() => made("\u{E787}", "My Schedule", "Add a calendar"),
            Card::Events => match self.web.next(local) {
                Some(entry) => {
                    let away = entry.start - local;
                    let when = match away {
                        ..=0 => format!("Now, until {}", clock_time(entry.end)),
                        1..3_600 => format!("In {} min", (away + 59) / 60),
                        _ => {
                            let day = day_name(entry.start.div_euclid(86_400), local.div_euclid(86_400));
                            format!("{day}, {}", clock_time(entry.start))
                        }
                    };
                    made("\u{E787}", &entry.event.title, &when)
                }
                None if self.web.schedule_at.is_none() => {
                    made("\u{E787}", "My Schedule", self.web.problem(&Need::Schedule).unwrap_or(WAIT))
                }
                None => made("\u{E787}", "Nothing planned", "For the next two weeks"),
            },
            Card::Playing => match &self.web.playing {
                Some(playing) => {
                    let line = if playing.artist.is_empty() { if playing.on { "Playing" } else { "Paused" } } else { &playing.artist };
                    made(if playing.on { "\u{E769}" } else { "\u{E768}" }, &playing.title, line)
                }
                None => made("\u{E8D6}", "Now Playing", "Nothing plays"),
            },
            Card::Notes => match self.notes.first() {
                Some(note) => made("\u{E70B}", &note.1, if note.2 { "Pinned note" } else { "Last note" }),
                None => made("\u{E70B}", "Notes", "Write the first one"),
            },
            Card::Focus => match &self.focus {
                Some((plan, paused)) => {
                    let goal = if plan.goal.is_empty() { "Focus" } else { &plan.goal };
                    made("\u{F272}", goal, if *paused { "Paused" } else { "Running" })
                }
                None => made("\u{F272}", "Focus", "Start a session"),
            },
        }
    }

    /// A click on a card, or Ctrl with its number.
    pub fn open_card(&mut self, at: usize, now: i64, clock: &dyn Clock) -> Effect {
        let Some(card) = self.web.cards.get(at).copied().filter(|_| self.cards_shown()) else {
            return Effect::None;
        };
        match card {
            Card::Weather => self.visit(Page::Weather, now, clock),
            Card::Events if self.web.sources.is_empty() => self.add_calendar(),
            Card::Events => self.visit(Page::Schedule, now, clock),
            Card::Playing => Effect::Run(Go::PlayPause),
            Card::Notes => match self.notes.first() {
                Some(note) => Effect::Run(Go::Note(NoteDo::Open(note.0.clone()))),
                None => Effect::Run(Go::Note(NoteDo::New)),
            },
            Card::Focus => {
                let id = if self.focus.is_some() { "focus:edit" } else { "focus:start" };
                self.go(Go::Open(id.into()), now, clock)
            }
        }
    }

    /// What a screen reader says about the row of a board.
    pub fn board_spoken(&self, now: i64) -> String {
        match self.row() {
            Some(Row::Event(_)) => self.entry().map_or(String::new(), |entry| {
                let day = day_name(entry.start.div_euclid(86_400), self.today(now));
                format!("{} {day} {}", entry.event.title, span(entry))
            }),
            Some(Row::Card(card)) => {
                format!("{} {}", card.title(), if self.web.cards.contains(card) { "shown" } else { "not shown" })
            }
            Some(Row::AskTranslate(text, _)) => format!("Translate {text}"),
            _ => self.board_text(),
        }
    }
}

fn title_case(text: &str) -> String {
    let word = |word: &str| {
        let mut letters = word.chars();
        letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
    };
    text.split(' ').map(word).collect::<Vec<String>>().join(" ")
}

/// "Translate good morning to Arabic", as a row says it.
pub fn translate_title(text: &str, to: Option<&str>) -> String {
    let to = to.map(|to| format!(" to {}", online::language(to))).unwrap_or_default();
    format!("Translate \u{201c}{text}\u{201d}{to}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::Got;
    use crate::state::tests::Fixed;
    use crate::state::Key;
    use rutova_core::search::calendar::Event;
    use rutova_core::search::commands;
    use rutova_core::Json;

    const NOW: i64 = 1_798_000_000_000;

    fn ready() -> State {
        let mut state = State { items: commands::items(true), ..Default::default() };
        state.web.home = "SAR".into();
        state.web.to = "ar".into();
        state.open(NOW, &Fixed);
        state
    }

    fn write(state: &mut State, text: &str) {
        state.line.set("");
        state.type_text(text, NOW, &Fixed);
    }

    fn rates() -> online::Rates {
        let row = |name: &str, rate: f64| format!("{{\"date\":\"2026-12-28\",\"quote\":\"{name}\",\"rate\":{rate}}}");
        let names = ["SAR", "EUR", "GBP", "AED", "EGP", "JPY", "INR", "MYR", "CAD", "AUD", "TRY"];
        let list: Vec<String> = names.iter().map(|name| row(name, 3.75)).collect();
        online::Rates::parse(&Json::parse(&format!("[{}]", list.join(","))).unwrap()).unwrap()
    }

    fn event(title: &str, start: i64, call: bool) -> Event {
        Event {
            title: title.into(),
            start,
            end: start + 3_600,
            all_day: false,
            place: String::new(),
            notes: String::new(),
            link: if call { "https://meet.google.com/abc".into() } else { String::new() },
            call,
            calendar: 0,
        }
    }

    #[test]
    fn money_waits_for_the_rates_and_then_answers() {
        let mut state = ready();
        write(&mut state, "100 usd in sar");
        assert_eq!(state.rows[0], Row::Answer);
        assert_eq!(state.answer.as_ref().unwrap().answer, WAIT);
        assert_eq!(state.needs(NOW), [(Need::Rates, 10)]);
        assert_eq!(state.key(Key::Enter, NOW, &Fixed), Effect::None);
        state.web.take(Need::Rates, Ok(Got::Rates(rates())), NOW, &Fixed);
        state.refresh(NOW, &Fixed);
        assert_eq!(state.answer.as_ref().unwrap().answer, "375 SAR");
        assert!(state.needs(NOW).is_empty() && state.source().contains("28 December"));
        assert_eq!(state.key(Key::Enter, NOW, &Fixed), Effect::Run(Go::Copy("375".into())));
    }

    #[test]
    fn nothing_is_asked_when_it_is_switched_off() {
        let mut state = ready();
        state.settings.online = false;
        state.web.cards = vec![Card::Weather];
        for text in ["", "100 usd in sar", "weather in paris", "aapl stock", "translate hello"] {
            write(&mut state, text);
            assert!(state.needs(NOW).is_empty() && !matches!(state.rows[0], Row::Answer | Row::AskTranslate(..)), "{text}");
        }
        state.visit(Page::Translate, NOW, &Fixed);
        assert_eq!(state.rows, [Row::Off]);
        assert_eq!(state.key(Key::Enter, NOW, &Fixed), Effect::Run(Go::Preferences));
    }

    #[test]
    fn ordinary_typing_sends_nothing() {
        let mut state = ready();
        for text in ["w", "weather", "word", "translate hello to german", "my secret", "5 + 5", "usd", "stock", "time in tokyo"] {
            write(&mut state, text);
            assert!(state.needs(NOW).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_share_nobody_knows_shows_no_answer() {
        let mut state = ready();
        write(&mut state, "holiday stock");
        assert_eq!(state.rows[0], Row::Answer);
        state.web.take(Need::Share("HOLIDAY".into()), Err(String::new()), NOW, &Fixed);
        state.refresh(NOW, &Fixed);
        assert_ne!(state.rows[0], Row::Answer);
    }

    #[test]
    fn a_translation_belongs_to_its_text_and_languages() {
        let mut state = ready();
        write(&mut state, "translate good morning to german");
        assert_eq!(state.rows[0], Row::AskTranslate("good morning".into(), Some("de")));
        state.key(Key::Enter, NOW, &Fixed);
        assert_eq!((state.page, state.line.text(), state.web.to.as_str()), (Page::Translate, "good morning", "de"));
        assert_eq!(state.page.filters()[state.filter], "German");
        let need = state.needs(NOW).remove(0).0;
        state.web.take(need, Ok(Got::Translated("Guten Morgen".into(), Some("en".into()))), NOW, &Fixed);
        state.refresh(NOW, &Fixed);
        assert_eq!(state.key(Key::Second, NOW, &Fixed), Effect::Run(Go::Type("Guten Morgen".into())));
        assert_eq!(state.key(Key::Enter, NOW, &Fixed), Effect::Run(Go::Copy("Guten Morgen".into())));
        state.key(Key::Shortcut("Ctrl S"), NOW, &Fixed);
        assert_eq!((state.web.from.as_str(), state.web.to.as_str(), state.line.text()), ("de", "en", "Guten Morgen"));
        assert_eq!(state.board_text(), "");
        state.type_text("!", NOW, &Fixed);
        assert!(matches!(&state.needs(NOW)[0].0, Need::Translate { text, .. } if text == "Guten Morgen!"));
    }

    #[test]
    fn the_schedule_is_sorted_into_days_and_opens_calls() {
        let mut state = ready();
        state.visit(Page::Schedule, NOW, &Fixed);
        assert_eq!(state.rows, [Row::New]);
        state.key(Key::Enter, NOW, &Fixed);
        state.type_text("Work", NOW, &Fixed);
        state.key(Key::Tab, NOW, &Fixed);
        state.type_text("http://a.example/x", NOW, &Fixed);
        state.key(Key::Second, NOW, &Fixed);
        assert!(state.web.sources.is_empty() && state.layer.is_some());
        state.key(Key::SelectAll, NOW, &Fixed);
        state.type_text("https://a.example/x.ics", NOW, &Fixed);
        state.key(Key::Second, NOW, &Fixed);
        assert_eq!((state.web.sources.len(), state.needs(NOW).len()), (1, 1));
        let start = NOW / 1000;
        let events = vec![event("Stand-up", start + 600, true), event("Dentist", start + 86_400, false)];
        state.web.take(Need::Schedule, Ok(Got::Schedule { events, problem: String::new() }), NOW, &Fixed);
        state.refresh(NOW, &Fixed);
        assert_eq!(state.rows.iter().filter(|row| row.is_heading()).count(), 2);
        assert_eq!(state.main_label(), "Join Call");
        assert_eq!(state.key(Key::Enter, NOW, &Fixed), Effect::Run(Go::Address("https://meet.google.com/abc".into())));
        write(&mut state, "dent");
        assert!(matches!(state.key(Key::Enter, NOW, &Fixed), Effect::Run(Go::Copy(text)) if text.starts_with("Dentist\n")));
        assert_eq!(state.card(Card::Events, NOW).2, "In 10 min");
        state.board_act(Act::Drop(0), NOW, &Fixed);
        assert!(state.web.entries.is_empty() && state.web.sources.is_empty());
    }

    #[test]
    fn cards_are_chosen_and_open_what_they_show() {
        let mut state = ready();
        assert!(!state.cards_shown());
        state.visit(Page::Cards, NOW, &Fixed);
        for _ in Card::ALL {
            let next = state.rows.iter().position(|row| matches!(row, Row::Card(card) if !state.web.cards.contains(card)));
            state.picked = next.unwrap();
            state.key(Key::Enter, NOW, &Fixed);
        }
        assert_eq!(state.web.cards.len(), Card::MOST);
        assert!(state.note.is_some());
        let first = state.web.cards[0];
        state.picked = 0;
        state.board_act(Act::FavouriteDown, NOW, &Fixed);
        assert_eq!(state.web.cards[1], first);
        state.visit(Page::Root, NOW, &Fixed);
        assert!(state.cards_shown() && !state.needs(NOW).is_empty());
        let weather = state.web.cards.iter().position(|card| *card == Card::Weather).unwrap();
        state.key(Key::Card(weather), NOW, &Fixed);
        assert_eq!(state.page, Page::Weather);
        assert_eq!(state.key(Key::Card(0), NOW, &Fixed), Effect::None);
        for card in Card::ALL {
            let (_, head, line) = state.card(card, NOW);
            assert!(!head.is_empty() && !line.is_empty(), "{card:?}");
        }
    }

    #[test]
    fn days_and_times_read_well() {
        let day = 20_815;
        assert_eq!((day_name(day, day), day_name(day + 1, day)), ("Today".into(), "Tomorrow".into()));
        assert_eq!(day_name(0, day), "Thursday 1 January");
        assert_eq!(title_case("kuala lumpur"), "Kuala Lumpur");
        assert_eq!(translate_title("hi", Some("ar")), "Translate \u{201c}hi\u{201d} to Arabic");
    }
}
