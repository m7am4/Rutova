//! The calculator of the search bar.

mod cities;
mod dates;
mod lexer;
mod maths;
#[cfg(test)]
mod tests;
mod units;

const MAX_BYTES: usize = 256;

pub struct Answer {
    pub question: String,
    pub answer: String,
    pub copy: String,
}

pub trait Clock {
    /// Seconds since 1970, UTC.
    fn now(&self) -> i64;
    /// Minutes to add to UTC for this PC's time at that moment.
    fn local_offset(&self, utc: i64) -> i32;
    /// The same for a Windows time zone such as "Tokyo Standard Time".
    fn zone_offset(&self, windows_zone: &str, utc: i64) -> Option<i32>;
}

/// What one part of the calculator found.
struct Reply {
    answer: String,
    copy: String,
    note: &'static str,
}

impl Reply {
    fn new(answer: String, copy: String) -> Self {
        Reply {
            answer,
            copy,
            note: "",
        }
    }

    fn plain(answer: String) -> Self {
        Reply::new(answer.clone(), answer)
    }
}

/// Gives None unless the text is surely a question for the calculator.
pub fn answer(text: &str, clock: &dyn Clock) -> Option<Answer> {
    if text.len() > MAX_BYTES {
        return None;
    }
    let question = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = question.to_lowercase();
    let asked = strip_question(&lower);
    if asked.is_empty() {
        return None;
    }
    let reply = units::answer(asked)
        .or_else(|| dates::answer(asked, clock))
        .or_else(|| cities::answer(asked, clock))
        .or_else(|| maths::answer(asked))?;
    Some(Answer {
        question: question + reply.note,
        answer: reply.answer,
        copy: reply.copy,
    })
}

fn strip_question(text: &str) -> &str {
    let text = text.trim_end_matches(['=', '?', ' ']);
    let text = text.strip_prefix('=').unwrap_or(text);
    ["what is ", "what's ", "how much is "]
        .iter()
        .find_map(|start| text.strip_prefix(start))
        .unwrap_or(text)
        .trim()
}

/// Splits "a in b" at the last "in", "to", "as" or "into" that has words on both sides.
fn split_target<'a>(words: &'a [&'a str]) -> Option<(&'a [&'a str], &'a [&'a str])> {
    let last = words.len().checked_sub(1)?;
    let middle = (1..last)
        .rev()
        .find(|&i| matches!(words[i], "in" | "to" | "as" | "into"))?;
    Some((&words[..middle], &words[middle + 1..]))
}

/// Puts a comma between thousands.
pub(crate) fn with_commas(plain: &str) -> String {
    let (sign, rest) = match plain.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", plain),
    };
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let (whole, tail) = rest.split_at(end);
    let mut out = String::from(sign);
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out + tail
}

#[derive(Clone, Copy, PartialEq)]
enum Precision {
    Sum,
    Measure,
}

/// A number as in a sum, without commas.
pub(crate) fn whole_and_parts(value: f64) -> Option<String> {
    plain_number(value, Precision::Sum)
}

/// Writes a number without thousands commas.
fn plain_number(value: f64, precision: Precision) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    let size = value.abs();
    if size == 0.0 {
        return Some("0".into());
    }
    if !(1e-12..1e15).contains(&size) {
        let text = format!("{value:.5e}");
        let (digits, power) = text.split_once('e')?;
        return Some(format!("{}e{power}", trim_zeros(digits)));
    }
    let lead = size.log10().floor() as i32;
    let decimals = match precision {
        _ if size < 0.001 => 5 - lead,
        Precision::Sum => (14 - lead).min(6),
        Precision::Measure => (5 - lead).max(2).min(14 - lead),
    };
    let text = format!("{value:.*}", decimals.max(0) as usize);
    Some(trim_zeros(&text).to_string())
}

fn trim_zeros(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}
