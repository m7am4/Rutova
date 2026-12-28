//! Draws the weather, the translations, the month and the small cards.

use crate::boards::{day_name, month_name, span, weekday};
use crate::look;
use crate::online::{Card, Entry, Need};
use crate::pages::Page;
use crate::state::State;
use crate::view::facts_box;
use rutova_core::search::calendar::{date_of, month_grid};
use rutova_core::search::online::{degrees, language, sky, Weather};
use rutova_draw::{Canvas, Rect};

fn is_symbol(sign: &str) -> Option<char> {
    let mut letters = sign.chars();
    let first = letters.next().filter(|sign| ('\u{E000}'..'\u{F8FF}').contains(sign))?;
    letters.next().is_none().then_some(first)
}

/// A Windows symbol or an emoji.
fn sign(c: &mut Canvas, sign: &str, place: Rect, size: f32) {
    match is_symbol(sign) {
        Some(symbol) => c.symbol(symbol, place, size * 0.8, look::now().soft),
        None => c.label(sign, place, size, look::now().text, false, true),
    }
}

/// One of the small boxes above the list.
pub fn card(c: &mut Canvas, state: &State, card: Card, rect: Rect, hover: bool, now: i64) {
    let colors = look::now();
    c.fill(rect, if hover { colors.line } else { colors.raised }, 10.0);
    let (picture, head, line) = state.card(card, now);
    let mut left = rect.x + 12.0;
    if !picture.is_empty() {
        sign(c, &picture, Rect::new(rect.x + 8.0, rect.y, 34.0, rect.h), 21.0);
        left = rect.x + 48.0;
    }
    let wide = rect.right() - left - 10.0;
    let middle = rect.y + rect.h / 2.0;
    c.label(&head, Rect::new(left, middle - 20.0, wide, 21.0), 13.5, colors.text, true, false);
    c.label(&line, Rect::new(left, middle + 1.0, wide, 18.0), 11.5, colors.soft, false, false);
}

/// A line in the middle of the page:
fn only(c: &mut Canvas, text: &str, list: Rect) {
    c.label(text, list, 14.0, look::now().soft, false, true);
}

pub fn weather(c: &mut Canvas, state: &State, list: Rect, now: i64) {
    let place = state.line.text().trim().to_lowercase();
    match state.web.weather_of(&place) {
        Some(weather) => sky_page(c, state, weather, list, now),
        None => only(c, state.web.problem(&Need::Weather(place)).unwrap_or("Looking at the sky..."), list),
    }
}

fn sky_page(c: &mut Canvas, state: &State, weather: &Weather, list: Rect, now: i64) {
    let colors = look::now();
    let warm = state.web.fahrenheit;
    let (words, picture) = sky(weather.code, weather.night);
    let top = Rect::new(list.x + 28.0, list.y + 20.0, list.w - 56.0, 120.0);
    c.label(picture, Rect::new(top.x, top.y, 96.0, 96.0), 58.0, colors.text, false, true);
    c.label(&degrees(weather.now, warm), Rect::new(top.x + 112.0, top.y - 2.0, 200.0, 62.0), 44.0, colors.text, true, false);
    let wide = top.w * 0.6 - 112.0;
    c.label(words, Rect::new(top.x + 114.0, top.y + 56.0, wide, 22.0), 14.5, colors.text, false, false);
    c.label(&weather.place, Rect::new(top.x + 114.0, top.y + 77.0, wide, 20.0), 13.0, colors.soft, false, false);
    let wind = if warm { format!("{} mph", (weather.wind / 1.609_34).round()) } else { format!("{} km/h", weather.wind.round()) };
    let facts = [
        ("Feels like", degrees(weather.feels, warm)),
        ("Humidity", format!("{}%", weather.humidity.round())),
        ("Wind", wind),
    ];
    let side = Rect::new(top.right() - 210.0, top.y + 6.0, 210.0, 28.0);
    for (at, (name, value)) in facts.iter().enumerate() {
        let line = Rect::new(side.x, side.y + at as f32 * 28.0, side.w, 28.0);
        c.label(name, line, 13.0, colors.soft, false, false);
        let wide = c.text_width(value, 13.5, true) + 2.0;
        c.label(value, Rect::new(line.right() - wide, line.y, wide, line.h), 13.5, colors.text, true, false);
    }
    let today = state.local(now / 1000).div_euclid(86_400);
    let count = weather.days.len().max(1) as f32;
    let row = Rect::new(list.x + 20.0, top.bottom() + 24.0, list.w - 40.0, (list.bottom() - top.bottom() - 42.0).min(190.0));
    let wide = (row.w - (count - 1.0) * 8.0) / count;
    for (at, day) in weather.days.iter().enumerate() {
        let tile = Rect::new(row.x + at as f32 * (wide + 8.0), row.y, wide, row.h);
        c.fill(tile, colors.raised, 10.0);
        let mut parts = day.date.split('-').filter_map(|part| part.parse::<i64>().ok());
        let number = match (parts.next(), parts.next(), parts.next()) {
            (Some(year), Some(month), Some(date)) => {
                rutova_core::search::calendar::days_of(year as i32, month as u32, date as u32)
            }
            _ => today + at as i64,
        };
        let name = if number == today { "Today" } else { &weekday(number)[..3] };
        let (_, picture) = sky(day.code, false);
        let step = tile.h / 5.0;
        let line = |from: f32, tall: f32| Rect::new(tile.x, tile.y + from * step, tile.w, tall * step);
        c.label(name, line(0.2, 1.0), 13.0, colors.soft, false, true);
        c.label(picture, line(1.2, 1.4), 27.0, colors.text, false, true);
        c.label(&degrees(day.high, warm), line(2.7, 0.9), 16.0, colors.text, true, true);
        c.label(&degrees(day.low, warm), line(3.5, 0.7), 13.0, colors.soft, false, true);
        if let Some(rain) = day.rain.filter(|rain| *rain >= 10.0) {
            c.label(&format!("{}% rain", rain.round()), line(4.15, 0.7), 11.5, colors.soft, false, true);
        }
    }
}

pub fn translation(c: &mut Canvas, state: &State, list: Rect) {
    let colors = look::now();
    let text = state.line.text().trim();
    let known = state.translation();
    let found = known.and_then(|known| known.1).map(language).unwrap_or_default();
    let from = match (state.web.from.as_str(), found) {
        ("", "") => "Language is found by itself".to_string(),
        ("", found) => format!("{found}, found by itself"),
        (code, _) => language(code).to_string(),
    };
    let half = list.w / 2.0;
    c.fill(Rect::new(list.x + half, list.y, 1.0, list.h), colors.line, 0.0);
    for (at, name) in [from.as_str(), language(&state.web.to)].into_iter().enumerate() {
        let place = Rect::new(list.x + at as f32 * half + 20.0, list.y + 12.0, half - 40.0, 20.0);
        c.label(name, place, 12.0, colors.soft, true, false);
    }
    let side = |c: &mut Canvas, text: &str, at: f32, rgb: u32| {
        let place = Rect::new(list.x + at * half + 20.0, list.y + 40.0, half - 40.0, list.h - 48.0);
        c.paragraph(text, place, 14.5, rgb);
    };
    if text.is_empty() {
        return;
    }
    side(c, text, 0.0, colors.soft);
    match known {
        Some((done, _)) => side(c, done, 1.0, colors.text),
        None => {
            let problem = state.translation_wanted().and_then(|need| state.web.problem(&need).map(String::from));
            side(c, problem.as_deref().unwrap_or("Translating..."), 1.0, colors.soft);
        }
    }
}

/// The month with marks at days that have events, and what is known about the picked one.
pub fn month(c: &mut Canvas, state: &State, rect: Rect, now: i64) {
    let colors = look::now();
    let today = state.local(now / 1000).div_euclid(86_400);
    let entry = state.entry();
    let picked = entry.map_or(today, |entry| entry.start.div_euclid(86_400).max(today));
    let place = match entry {
        Some(entry) => facts_box(c, &facts(state, entry, today), rect),
        None => Rect::new(rect.x + 16.0, rect.y + 12.0, rect.w - 32.0, rect.h - 28.0),
    };
    let (year, month, _) = date_of(picked);
    let head = Rect::new(place.x, place.y, place.w, 26.0);
    c.label(&format!("{} {year}", month_name(month)), head, 14.0, colors.text, true, false);
    let wide = place.w / 7.0;
    let tall = ((place.h - 54.0) / 6.0).clamp(20.0, 34.0);
    let first = place.y + 54.0;
    let busy = |day: i64| state.web.entries.iter().any(|entry| {
        (entry.start.div_euclid(86_400)..=(entry.end - 1).max(entry.start).div_euclid(86_400)).contains(&day)
    });
    for (row, week) in month_grid(year, month, state.web.first_day).iter().enumerate() {
        for (at, day) in week.iter().enumerate() {
            let x = place.x + at as f32 * wide;
            if row == 0 {
                let name = &weekday(*day)[..2];
                c.label(name, Rect::new(x, place.y + 32.0, wide, 18.0), 11.0, colors.faint, true, true);
            }
            let (_, own, date) = date_of(*day);
            let cell = Rect::new(x, first + row as f32 * tall, wide, tall);
            let round = Rect::new(cell.x + (wide - tall) / 2.0 + 1.0, cell.y + 1.0, tall - 2.0, tall - 2.0);
            let mut ink = if own == month { colors.text } else { colors.faint };
            if *day == today {
                c.fill(round, colors.main, round.h / 2.0);
                ink = colors.on_main;
            } else if *day == picked && entry.is_some() {
                c.border(round, colors.soft, 1.2, round.h / 2.0);
            }
            c.label(&date.to_string(), cell, 12.5, ink, *day == today, true);
            if own == month && busy(*day) {
                let ink = if *day == today { colors.on_main } else { colors.soft };
                c.dot(cell.x + wide / 2.0, cell.bottom() - 4.5, 1.6, ink);
            }
        }
    }
}

fn facts(state: &State, entry: &Entry, today: i64) -> Vec<(&'static str, String)> {
    let event = &entry.event;
    let mut out = vec![("When", format!("{}, {}", day_name(entry.start.div_euclid(86_400), today), span(entry)))];
    if !event.place.is_empty() && !event.place.starts_with("https://") {
        out.push(("Where", event.place.clone()));
    }
    if event.call {
        out.push(("Call", event.link.trim_start_matches("https://").split('/').next().unwrap_or_default().to_string()));
    }
    if state.web.sources.len() > 1 {
        out.extend(state.web.sources.get(event.calendar).map(|source| ("Calendar", source.name.clone())));
    }
    out
}

/// The page is filled by one board instead of rows.
pub fn fills(page: Page) -> bool {
    matches!(page, Page::Weather | Page::Translate)
}
