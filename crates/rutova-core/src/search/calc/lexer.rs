//! Cuts a sum into numbers, signs and words.

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Tok {
    Num(f64),
    BaseNum(f64),
    Op(char),
    Percent {
        even: bool,
    },
    Open,
    Close,
    Comma,
    Func(&'static str),
    Raised(u8),
    Pi,
    E,
    Of,
    Off,
    TipOn,
    Degrees,
    Radians,
}

const PHRASES: &[(&[&str], Tok)] = &[
    (&["to", "the", "power", "of"], Tok::Op('^')),
    (&["square", "root", "of"], Tok::Func("sqrt")),
    (&["square", "root"], Tok::Func("sqrt")),
    (&["cube", "root", "of"], Tok::Func("cbrt")),
    (&["cube", "root"], Tok::Func("cbrt")),
    (&["divided", "by"], Tok::Op('/')),
    (&["multiplied", "by"], Tok::Op('*')),
    (&["tip", "on"], Tok::TipOn),
    (&["power"], Tok::Op('^')),
    (&["plus"], Tok::Op('+')),
    (&["minus"], Tok::Op('-')),
    (&["times"], Tok::Op('*')),
    (&["mod"], Tok::Op('m')),
    (&["percent"], Tok::Percent { even: false }),
    (&["squared"], Tok::Raised(2)),
    (&["cubed"], Tok::Raised(3)),
    (&["of"], Tok::Of),
    (&["off"], Tok::Off),
    (&["pi"], Tok::Pi),
    (&["π"], Tok::Pi),
    (&["e"], Tok::E),
    (&["deg"], Tok::Degrees),
    (&["degrees"], Tok::Degrees),
    (&["rad"], Tok::Radians),
    (&["radians"], Tok::Radians),
    (&["sin"], Tok::Func("sin")),
    (&["cos"], Tok::Func("cos")),
    (&["tan"], Tok::Func("tan")),
    (&["sqrt"], Tok::Func("sqrt")),
    (&["cbrt"], Tok::Func("cbrt")),
    (&["log"], Tok::Func("log")),
    (&["ln"], Tok::Func("ln")),
    (&["abs"], Tok::Func("abs")),
    (&["floor"], Tok::Func("floor")),
    (&["ceil"], Tok::Func("ceil")),
    (&["round"], Tok::Func("round")),
    (&["min"], Tok::Func("min")),
    (&["max"], Tok::Func("max")),
];

/// An open bracket, and what its commas looked like.
struct Bracket {
    list: bool,
    spaced: bool,
    like_thousands: bool,
}

/// Expects small letters.
pub(super) fn lex(text: &str) -> Option<Vec<Tok>> {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    let space = |i: usize| chars.get(i).is_none_or(|c| c.is_whitespace());
    let mut tokens = Vec::new();
    let mut open: Vec<Bracket> = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let in_list = open.last().is_some_and(|bracket| bracket.list);
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && digit(i + 1)) {
            let (token, end) = match based_number(&chars, i) {
                Some(found) => found?,
                None => number(&chars, i, in_list)?,
            };
            tokens.push(token);
            i = end;
        } else if c == 'x' && !chars.get(i + 1).is_some_and(|next| next.is_alphabetic()) {
            tokens.push(Tok::Op('*'));
            i += 1;
        } else if c.is_alphabetic() {
            let (token, end) = word(&chars, i)?;
            tokens.push(token);
            i = end;
        } else {
            let token = match c {
                '*' if chars.get(i + 1) == Some(&'*') => {
                    i += 1;
                    Tok::Op('^')
                }
                '*' | '×' | '·' => Tok::Op('*'),
                '/' | '÷' => Tok::Op('/'),
                '-' | '−' => Tok::Op('-'),
                '+' | '^' => Tok::Op(c),
                '%' => Tok::Percent {
                    even: space(i + 1) == (i == 0 || space(i - 1)),
                },
                '√' => Tok::Func("sqrt"),
                '²' => Tok::Raised(2),
                '³' => Tok::Raised(3),
                '°' => Tok::Degrees,
                '(' => {
                    let list = matches!(tokens.last(), Some(Tok::Func("min" | "max" | "round")));
                    open.push(Bracket {
                        list,
                        spaced: false,
                        like_thousands: false,
                    });
                    Tok::Open
                }
                ')' => {
                    let bracket = open.pop()?;
                    if bracket.spaced && bracket.like_thousands {
                        return None;
                    }
                    Tok::Close
                }
                ',' if in_list => {
                    let bracket = open.last_mut()?;
                    bracket.spaced |= space(i + 1);
                    bracket.like_thousands |= i > 0 && digit(i - 1) && thousands(&chars, i);
                    Tok::Comma
                }
                _ => return None,
            };
            tokens.push(token);
            i += 1;
        }
    }
    Some(tokens)
}

/// Is there a comma here with exactly three digits after it?
fn thousands(chars: &[char], at: usize) -> bool {
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    chars.get(at) == Some(&',') && (1..=3).all(|n| digit(at + n)) && !digit(at + 4)
}

fn number(chars: &[char], start: usize, in_list: bool) -> Option<(Tok, usize)> {
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    let mut text = String::new();
    let mut i = start;
    while digit(i) {
        text.push(chars[i]);
        i += 1;
    }
    if text.len() > 1 && text.starts_with('0') {
        return None;
    }
    if !in_list && (1..=3).contains(&text.len()) {
        while thousands(chars, i) {
            text.extend(&chars[i + 1..i + 4]);
            i += 4;
        }
        if text.len() > 3 && text.starts_with('0') {
            return None;
        }
    }
    if chars.get(i) == Some(&'.') {
        if !digit(i + 1) {
            return None;
        }
        text.push('.');
        i += 1;
        while digit(i) {
            text.push(chars[i]);
            i += 1;
        }
        if chars.get(i) == Some(&'.') {
            return None;
        }
    }
    if chars.get(i) == Some(&'e') {
        let signed = matches!(chars.get(i + 1), Some('+' | '-'));
        let mut end = i + 1 + usize::from(signed);
        if digit(end) {
            while digit(end) {
                end += 1;
            }
            text.extend(&chars[i..end]);
            i = end;
        }
    }
    let value: f64 = text.parse().ok()?;
    value.is_finite().then_some((Tok::Num(value), i))
}

/// None:
fn based_number(chars: &[char], start: usize) -> Option<Option<(Tok, usize)>> {
    let base = match (chars.get(start), chars.get(start + 1)) {
        (Some('0'), Some('x')) => 16,
        (Some('0'), Some('b')) => 2,
        (Some('0'), Some('o')) => 8,
        _ => return None,
    };
    let text: String = chars[start + 2..]
        .iter()
        .take_while(|c| c.is_alphanumeric())
        .collect();
    let end = start + 2 + text.chars().count();
    let value = u64::from_str_radix(&text, base)
        .ok()
        .filter(|&value| value <= 1 << 53);
    Some(value.map(|value| (Tok::BaseNum(value as f64), end)))
}

fn word(chars: &[char], start: usize) -> Option<(Tok, usize)> {
    PHRASES.iter().find_map(|(words, token)| {
        let mut i = start;
        for (n, word) in words.iter().enumerate() {
            if n > 0 {
                if chars.get(i) != Some(&' ') {
                    return None;
                }
                i += 1;
            }
            for letter in word.chars() {
                if chars.get(i) != Some(&letter) {
                    return None;
                }
                i += 1;
            }
        }
        let ends = !chars.get(i).is_some_and(|c| c.is_alphanumeric());
        ends.then_some((*token, i))
    })
}
