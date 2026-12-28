//! Day counts and dates.

use super::{with_commas, Clock, Reply};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const SHORT_WEEKDAYS: [&[&str]; 7] = [
    &["mon"],
    &["tue", "tues"],
    &["wed"],
    &["thu", "thur", "thurs"],
    &["fri"],
    &["sat"],
    &["sun"],
];
const RANGE: std::ops::RangeInclusive<i64> = -719_162..=2_932_896;

pub(super) fn weekday(day: i64) -> &'static str {
    WEEKDAYS[weekday_index(day)]
}

/// Monday is 0.
fn weekday_index(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn month_length(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// None when there is no such day, such as 31 February.
fn day_number(year: i64, month: i64, day: i64) -> Option<i64> {
    let real = (1..=9999).contains(&year) && (1..=12).contains(&month);
    if !real || !(1..=month_length(year, month)).contains(&day) {
        return None;
    }
    let year = if month <= 2 { year - 1 } else { year };
    let in_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    Some(
        year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + in_year
            - 719_468,
    )
}

fn date_of(day: i64) -> (i64, i64, i64) {
    let day = day + 719_468;
    let era = day.div_euclid(146_097);
    let in_era = day.rem_euclid(146_097);
    let year = (in_era - in_era / 1_460 + in_era / 36_524 - in_era / 146_096) / 365;
    let in_year = in_era - (365 * year + year / 4 - year / 100);
    let part = (5 * in_year + 2) / 153;
    let month = (part + 2) % 12 + 1;
    (
        era * 400 + year + i64::from(month <= 2),
        month,
        in_year - (153 * part + 2) / 5 + 1,
    )
}

/// The day at a moment, in a place that is `offset` minutes ahead of UTC.
pub(super) fn day_at(utc: i64, offset: i32) -> Option<i64> {
    let day = utc.checked_add(i64::from(offset) * 60)?.div_euclid(86_400);
    RANGE.contains(&day).then_some(day)
}

fn long_date(day: i64) -> Reply {
    let (year, month, date) = date_of(day);
    let month = MONTHS[(month - 1) as usize];
    Reply::plain(format!("{}, {date} {month} {year}", weekday(day)))
}

fn counted(count: i64, name: &str) -> String {
    format!("{count} {name}{}", if count == 1 { "" } else { "s" })
}

fn count_reply(text: String) -> Reply {
    Reply::new(with_commas(&text), text)
}

pub(super) fn answer(text: &str, clock: &dyn Clock) -> Option<Reply> {
    let now = clock.now();
    let today = day_at(now, clock.local_offset(now))?;
    let text = text.strip_prefix("how many ").unwrap_or(text);
    let words: Vec<&str> = text.split(' ').collect();
    match words[..] {
        [unit @ ("days" | "weeks"), "until" | "till" | "to", ref rest @ ..] => {
            Some(until(date(rest, today, Year::Next)? - today, unit))
        }
        [unit @ ("days" | "weeks"), "since", ref rest @ ..] => {
            let gone = today - date(rest, today, Year::Last)?;
            (gone >= 0).then(|| until(gone, unit))
        }
        ["days", "between", ref rest @ ..] => {
            let middle = rest.iter().position(|word| *word == "and")?;
            let from = date(&rest[..middle], today, Year::This)?;
            let to = date(&rest[middle + 1..], today, Year::This)?;
            Some(count_reply(counted((to - from).abs(), "day")))
        }
        [ref count @ .., "ago"] => shift(today, count, -1).map(long_date),
        [ref count @ .., "from", "now" | "today"] => shift(today, count, 1).map(long_date),
        [name, "in", ref count @ ..] if weekday_named(name).is_some() => {
            let first = today + days_to_weekday(today, weekday_named(name)?);
            matches!(count.last(), Some(&("week" | "weeks"))).then_some(())?;
            shift(first, count, 1).map(long_date)
        }
        _ => moved_date(text, today),
    }
}

fn until(days: i64, unit: &str) -> Reply {
    let size = days.abs();
    let mut text = match (unit, size / 7, size % 7) {
        ("days", ..) => counted(size, "day"),
        (_, weeks, 0) => counted(weeks, "week"),
        (_, 0, rest) => counted(rest, "day"),
        (_, weeks, rest) => format!("{} {}", counted(weeks, "week"), counted(rest, "day")),
    };
    if days < 0 {
        text.push_str(" ago");
    }
    count_reply(text)
}

/// "today + 2 weeks - 1 day"
fn moved_date(text: &str, today: i64) -> Option<Reply> {
    let text = text.replace('+', " + ");
    let words: Vec<&str> = text.split_whitespace().collect();
    let sign = |word: &str| match word {
        "+" | "plus" => Some(1),
        "-" | "−" | "minus" => Some(-1),
        _ => None,
    };
    let mut at = words.iter().position(|word| sign(word).is_some())?;
    let mut day = date(&words[..at], today, Year::Next)?;
    while at < words.len() {
        let direction = sign(words[at])?;
        let start = at + 1;
        at = (start..words.len())
            .find(|&i| sign(words[i]).is_some())
            .unwrap_or(words.len());
        day = shift(day, &words[start..at], direction)?;
    }
    Some(long_date(day))
}

/// Moves a day by "3 weeks" or "45days".
fn shift(day: i64, words: &[&str], direction: i64) -> Option<i64> {
    let joined = words.concat();
    if words.len() > 2 {
        return None;
    }
    let (count, unit) = joined.split_at(joined.find(|c: char| !c.is_ascii_digit())?);
    let count = count
        .parse::<i64>()
        .ok()
        .filter(|count| *count <= 4_000_000)?
        * direction;
    let moved = match unit {
        "d" | "day" | "days" => day + count,
        "w" | "week" | "weeks" => day + count * 7,
        "month" | "months" => add_months(day, count)?,
        "y" | "year" | "years" => add_months(day, count * 12)?,
        _ => return None,
    };
    RANGE.contains(&moved).then_some(moved)
}

/// One month after 31 January is the last day of February.
fn add_months(day: i64, count: i64) -> Option<i64> {
    let (year, month, date) = date_of(day);
    let months = year * 12 + month - 1 + count;
    let (year, month) = (months.div_euclid(12), months.rem_euclid(12) + 1);
    day_number(year, month, date.min(month_length(year, month)))
}

fn weekday_named(name: &str) -> Option<usize> {
    (0..7).find(|&i| WEEKDAYS[i].eq_ignore_ascii_case(name) || SHORT_WEEKDAYS[i].contains(&name))
}

/// 0 to 6.
fn days_to_weekday(today: i64, wanted: usize) -> i64 {
    (wanted as i64 - weekday_index(today) as i64).rem_euclid(7)
}

fn month_named(name: &str) -> Option<i64> {
    let known = |month: &&str| {
        let month = month.to_ascii_lowercase();
        month == name || month.get(..3) == Some(name) || (name == "sept" && month == "september")
    };
    MONTHS.iter().position(known).map(|i| i as i64 + 1)
}

/// Which year a date without one belongs to.
#[derive(Clone, Copy, PartialEq)]
enum Year {
    Next,
    Last,
    This,
}

fn date(words: &[&str], today: i64, year: Year) -> Option<i64> {
    let joined = words.join(" ").replace(',', " ");
    let words: Vec<&str> = joined.split_whitespace().collect();
    let (day, month) = match words[..] {
        ["today" | "now"] => return Some(today),
        ["tomorrow"] => return Some(today + 1),
        ["yesterday"] => return Some(today - 1),
        ["christmas"] => (25, 12),
        ["new", "year" | "years" | "year's"] => (1, 1),
        [one] => {
            if let Some(wanted) = weekday_named(one) {
                return match (days_to_weekday(today, wanted), year) {
                    (0, Year::Last) => Some(today - 7),
                    (0, _) => Some(today + 7),
                    (ahead, Year::Last) => Some(today + ahead - 7),
                    (ahead, _) => Some(today + ahead),
                };
            }
            return written_date(one);
        }
        [a, b] => day_and_month(a, b)?,
        [a, b, full] => {
            let (day, month) = day_and_month(a, b)?;
            return day_number(whole(full, 4)?, month, day);
        }
        _ => return None,
    };
    let (this_year, ..) = date_of(today);
    let years = match year {
        Year::This => this_year..=this_year,
        Year::Next => this_year..=this_year + 8,
        Year::Last => this_year - 8..=this_year,
    };
    let mut days = years.filter_map(|y| day_number(y, month, day));
    match year {
        Year::Last => days.rfind(|&found| found <= today),
        _ => days.find(|&found| year == Year::This || found >= today),
    }
}

/// A number with exactly or, for days and months, at most so many digits.
fn whole(text: &str, digits: usize) -> Option<i64> {
    let fits = if digits == 4 {
        text.len() == 4
    } else {
        (1..=digits).contains(&text.len())
    };
    (fits && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok())?
}

/// "31 march", "march 31st"
fn day_and_month(a: &str, b: &str) -> Option<(i64, i64)> {
    let day = |text: &str| {
        let number = ["st", "nd", "rd", "th"]
            .iter()
            .find_map(|end| text.strip_suffix(end));
        whole(number.unwrap_or(text), 2)
    };
    match (day(a), month_named(b)) {
        (Some(day), Some(month)) => Some((day, month)),
        _ => Some((day(b)?, month_named(a)?)),
    }
}

/// "2027-03-31" or "31/3/2027".
fn written_date(text: &str) -> Option<i64> {
    let parts: Vec<&str> = text.split(['-', '/']).collect();
    let [a, b, c] = parts[..] else { return None };
    if a.len() == 4 {
        return day_number(whole(a, 4)?, whole(b, 2)?, whole(c, 2)?);
    }
    let (first, second, year) = (whole(a, 2)?, whole(b, 2)?, whole(c, 4)?);
    match (first > 12, second > 12) {
        (true, false) => day_number(year, second, first),
        (false, true) => day_number(year, first, second),
        _ if first == second => day_number(year, first, second),
        _ => None,
    }
}
