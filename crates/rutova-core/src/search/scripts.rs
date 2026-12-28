//! Script commands:

use crate::Json;
use std::borrow::Cow;

pub const MOST_OUTPUT: usize = 1024 * 1024;
const MOST_TEXT: usize = 300;
const MOST_CHOICES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    pub path: String,
    pub title: String,
    pub words: String,
    pub package: String,
    pub mode: Mode,
    pub asks: bool,
    pub fields: Vec<Field>,
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Full,
    Compact,
    Silent,
    Inline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub hint: String,
    pub optional: bool,
    pub secret: bool,
    pub choices: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    PowerShell,
    Batch,
    Python,
    Node,
    Bash,
}

impl Kind {
    /// From an ending such as "ps1", or a whole path.
    pub fn of(path: &str) -> Option<Self> {
        let name = file_name(path);
        let ending = name.rsplit('.').next().unwrap_or(name).to_ascii_lowercase();
        Some(match ending.as_str() {
            "ps1" => Self::PowerShell,
            "bat" | "cmd" => Self::Batch,
            "py" => Self::Python,
            "js" | "mjs" => Self::Node,
            "sh" => Self::Bash,
            _ => return None,
        })
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

// ---- Reading ----

/// `key` and the rest of a line such as `# @rutova.key rest`.
fn entry(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    let inner = ["//", "::", "#", "'"].iter().find_map(|mark| line.strip_prefix(mark)).or_else(|| {
        let word = line.get(..3).filter(|word| word.eq_ignore_ascii_case("rem"))?;
        line[word.len()..].strip_prefix([' ', '\t'])
    })?;
    let (key, rest) = match inner.trim_start().strip_prefix('@')?.split_once(char::is_whitespace) {
        Some((key, rest)) => (key, rest.trim()),
        None => (inner.trim().strip_prefix('@')?, ""),
    };
    let (brand, key) = key.split_once('.')?;
    let fine = !brand.is_empty() && !key.is_empty() && brand.chars().all(|c| c.is_alphanumeric() || "-_".contains(c));
    fine.then_some((key, rest))
}

/// One line, not endless.
fn short(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(MOST_TEXT).collect::<String>().trim().to_string()
}

fn text_of(value: Option<&Json>) -> Option<String> {
    match value? {
        Json::String(text) => Some(text.clone()),
        number @ Json::Number(_) => Some(number.dump()),
        Json::Bool(yes) => Some(yes.to_string()),
        _ => None,
    }
}

fn is_yes(value: Option<&Json>) -> bool {
    text_of(value).is_some_and(|text| text.eq_ignore_ascii_case("true"))
}

fn field(json: &str, number: usize) -> Field {
    let about = Json::parse(json).ok().filter(Json::is_object);
    let mut field = Field { hint: format!("Argument {number}"), optional: false, secret: false, choices: Vec::new() };
    let Some(about) = about else {
        field.optional = true;
        return field;
    };
    if let Some(hint) = about.str_field("placeholder").map(short).filter(|hint| !hint.is_empty()) {
        field.hint = hint;
    }
    field.optional = is_yes(about.get("optional"));
    match about.str_field("type").unwrap_or_default().to_ascii_lowercase().as_str() {
        "password" => field.secret = true,
        "dropdown" => {
            let one = |choice: &Json| {
                let value = text_of(choice.get("value")).or_else(|| text_of(choice.get("title")))?;
                let title = text_of(choice.get("title")).map(|title| short(&title)).filter(|title| !title.is_empty());
                Some((title.unwrap_or_else(|| short(&value)), value))
            };
            let data = about.array_field("data").map(Vec::as_slice).unwrap_or_default();
            field.choices = data.iter().filter_map(one).take(MOST_CHOICES).collect();
        }
        _ => {}
    }
    field
}

/// Reads the comment lines at the start of a script.
pub fn read(path: &str, start: &str) -> Option<Script> {
    let name = file_name(path);
    Kind::of(path)?;
    if name.to_lowercase().contains(".template.") {
        return None;
    }
    let start = start.strip_prefix('\u{feff}').unwrap_or(start);
    let entries: Vec<(String, &str)> =
        start.lines().filter_map(entry).map(|(key, rest)| (key.to_ascii_lowercase(), rest)).collect();
    let get = |key: &str| entries.iter().find(|(name, _)| name == key).map(|(_, rest)| *rest);
    let text = |key: &str| get(key).map(short).filter(|text| !text.is_empty());

    let title = text("title")?;
    if let Some(platform) = get("platform") {
        let platform = platform.to_ascii_lowercase();
        let mut systems = platform.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).peekable();
        if systems.peek().is_some() && systems.all(|word| ["macos", "mac", "osx", "darwin"].contains(&word)) {
            return None;
        }
    }
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let words = [text("description"), text("keywords"), Some(stem.to_string())];
    Some(Script {
        path: path.to_string(),
        title,
        words: words.into_iter().flatten().collect::<Vec<_>>().join(" "),
        package: text("packagename").unwrap_or_default(),
        mode: match get("mode").unwrap_or_default().to_ascii_lowercase().as_str() {
            "compact" => Mode::Compact,
            "silent" => Mode::Silent,
            "inline" => Mode::Inline,
            _ => Mode::Full,
        },
        asks: get("needsconfirmation").is_some_and(|yes| yes.eq_ignore_ascii_case("true")),
        fields: (1..=3).filter_map(|n| get(&format!("argument{n}")).map(|json| field(json, n))).collect(),
        folder: text("currentdirectorypath"),
    })
}

/// A starting file.
pub fn template(title: &str, kind: &str) -> String {
    let Some(which) = Kind::of(kind) else { return String::new() };
    let mut title = short(title);
    if title.is_empty() {
        title = "New Script".into();
    }
    if which == Kind::Batch {
        title = title.replace("%~", "% ~").trim_end_matches('^').trim_end().to_string();
    }
    let (mark, first, rest) = match which {
        Kind::PowerShell => (
            "#",
            "",
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8\n\nWrite-Output \"Hello from Rutova\"\n# The fields arrive as $args[0], $args[1] and $args[2]\n",
        ),
        Kind::Batch => ("::", "@echo off\n", "echo Hello from Rutova\n:: The fields arrive as %1, %2 and %3\n"),
        Kind::Python => (
            "#",
            "",
            "import sys\n\nprint(\"Hello from Rutova\")\n# The fields arrive as sys.argv[1], sys.argv[2] and sys.argv[3]\n",
        ),
        Kind::Node => (
            "//",
            "",
            "console.log(\"Hello from Rutova\");\n// The fields arrive as process.argv[2], process.argv[3] and process.argv[4]\n",
        ),
        Kind::Bash => {
            ("#", "#!/usr/bin/env bash\n", "echo \"Hello from Rutova\"\n# The fields arrive as \"$1\", \"$2\" and \"$3\"\n")
        }
    };
    let field = r#"{ "type": "text", "placeholder": "Name", "optional": true }"#;
    let text = format!(
        "{first}{mark} @rutova.title {title}\n\
         {mark} @rutova.mode fullOutput\n\
         {mark} Other modes: compact, silent, inline\n\
         {mark} Take away the first {mark} of the next line for a field to fill in (up to argument3):\n\
         {mark} {mark} @rutova.argument1 {field}\n\n{rest}"
    );
    if which == Kind::Batch {
        text.replace('\n', "\r\n")
    } else {
        text
    }
}

// ---- Values ----

/// Quoted so that a program started by Windows gets exactly this as one argument.
pub fn quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    let mut slashes = 0;
    for c in value.chars() {
        if c == '"' {
            out.extend(std::iter::repeat_n('\\', slashes + 1));
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    out
}

/// Why a script of this kind cannot get this value.
pub fn refused(kind: Kind, value: &str) -> Option<&'static str> {
    if value.contains('\0') {
        return Some("This text has a sign that cannot be given to a script.");
    }
    match kind {
        Kind::Batch if value.chars().any(|c| "\"%!^&|<>()".contains(c) || c.is_control()) => {
            Some("Batch files cannot take these signs: \" % ! ^ & | < > ( )")
        }
        Kind::PowerShell => {
            let mut chars = value.chars();
            let dash = chars.next().is_some_and(|c| "-\u{2013}\u{2014}\u{2015}".contains(c));
            let option = dash && chars.next().is_some_and(|c| !c.is_ascii_digit() && !c.is_whitespace());
            option.then_some("PowerShell scripts cannot take a text that starts with a dash.")
        }
        _ => None,
    }
}

// ---- Output ----

/// Without colour codes, and with lines written over as a console would show them.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut line = 0;
    let mut again = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => skip_code(&mut chars),
                Some(']' | 'P' | 'X' | '^' | '_') => {
                    while let Some(c) = chars.next_if(|c| *c != '\n') {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                Some(' '..='/') => {
                    while chars.next_if(|c| (' '..='/').contains(c)).is_some() {}
                    chars.next_if(|c| *c != '\n');
                }
                Some('\n') => {
                    out.push('\n');
                    (line, again) = (out.len(), false);
                }
                _ => {}
            },
            '\u{9b}' => skip_code(&mut chars),
            '\n' => {
                out.push('\n');
                (line, again) = (out.len(), false);
            }
            '\r' => again = true,
            '\u{8}' => {
                if out.len() > line {
                    out.pop();
                }
            }
            '\t' => out.push('\t'),
            c if c.is_control() || c == '\u{feff}' => {}
            c => {
                if again {
                    out.truncate(line);
                    again = false;
                }
                out.push(c);
            }
        }
    }
    out
}

/// The rest of a code such as `ESC [ 31 m`.
fn skip_code(chars: &mut std::iter::Peekable<std::str::Chars>) {
    while chars.next_if(|c| (' '..='?').contains(c)).is_some() {}
    chars.next_if(|c| ('@'..='~').contains(c));
}

/// The end of a text, from the start of a line when there is one.
pub fn ending(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let mut from = text.len() - most;
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let end = &text[from..];
    match end.find('\n') {
        Some(at) if at + 1 < end.len() => &end[at + 1..],
        _ => end,
    }
}

/// The last line with something in it.
pub fn last_line(text: &str) -> &str {
    text.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default()
}

/// The line that tells best why a script failed.
pub fn error_line(kind: Kind, text: &str) -> &str {
    if kind == Kind::PowerShell {
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        let at = lines.iter().rposition(|line| line.starts_with("At ") && line.contains(" char:"));
        if let Some(reason) = at.and_then(|at| at.checked_sub(1)).map(|at| lines[at]) {
            return reason;
        }
    }
    last_line(text)
}

/// Takes secret values out of a text.
pub fn hidden<'a>(text: &'a str, secrets: &[String]) -> Cow<'a, str> {
    let mut secrets: Vec<&str> = secrets.iter().map(|secret| secret.trim()).filter(|secret| !secret.is_empty()).collect();
    secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    secrets.into_iter().fold(Cow::Borrowed(text), |text, secret| {
        if text.contains(secret) {
            Cow::Owned(text.replace(secret, "•••"))
        } else {
            text
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_comment_is_read() {
        for (name, mark) in [
            ("a.ps1", "#"),
            ("a.py", "# "),
            ("a.JS", "//"),
            ("a.mjs", "// "),
            ("a.bat", "::"),
            ("a.cmd", "REM "),
            ("a.bat", "rem\t"),
            ("a.sh", "  # "),
            ("a.ps1", "' "),
        ] {
            let text = format!("\u{feff}first line\r\n{mark}@rutova.title Hello There \r\n{mark}@raycast.mode compact\r\n");
            let script = read(&format!("C:\\s\\{name}"), &text).unwrap_or_else(|| panic!("{name} {mark}"));
            assert_eq!((script.title.as_str(), script.mode), ("Hello There", Mode::Compact), "{name}");
        }
    }

    #[test]
    fn everything_it_says_is_kept() {
        let text = r##"#!/usr/bin/env python3
# @raycast.schemaVersion 1
# @raycast.title Convert
# @raycast.title Second
# @raycast.mode SILENT
# @raycast.packageName My Tools
# @raycast.icon 🤖
# @raycast.author Somebody
# @raycast.description Turns one thing into another
# @raycast.needsConfirmation true
# @raycast.currentDirectoryPath ~/Documents
# @raycast.argument1 { "type": "text", "placeholder": "Name" }
# @raycast.argument2 {"type":"password","placeholder":"Key","optional":true}
# @raycast.argument3 {"type":"dropdown","placeholder":"Size","data":[{"title":"Big","value":"b"},{"value":3},{"title":"x"},7]}
print("x")
"##;
        let script = read("C:\\scripts\\conv.py", text).unwrap();
        assert_eq!(script.title, "Convert");
        assert_eq!(script.words, "Turns one thing into another conv");
        assert_eq!((script.package.as_str(), script.mode, script.asks), ("My Tools", Mode::Silent, true));
        assert_eq!(script.folder.as_deref(), Some("~/Documents"));
        let [name, key, size] = &script.fields[..] else { panic!() };
        assert_eq!(name, &Field { hint: "Name".into(), optional: false, secret: false, choices: vec![] });
        assert!(key.secret && key.optional && key.choices.is_empty());
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(size.choices, [pair("Big", "b"), pair("3", "3"), pair("x", "x")]);
    }

    #[test]
    fn others_are_left_out() {
        let good = "# @rutova.title A\n";
        assert!(read("a.py", good).is_some());
        for path in ["a.template.py", "a.TEMPLATE.py", "a.txt", "a.exe", "py", "", "C:\\x.py\\readme"] {
            assert_eq!(read(path, good).is_some(), path == "py", "{path}");
        }
        for text in ["", "print(1)", "# title A", "# @rutova.title", "# @rutova.title   ", "@rutova.title A", "# @.title A",
            "# # @rutova.title A", "remark @rutova.title A", "x = 1 # @rutova.title A"]
        {
            assert!(read("a.py", text).is_none(), "{text}");
        }
        let on = |systems: &str| read("a.sh", &format!("{good}# @rutova.platform {systems}\n")).is_some();
        assert!(!on("macos") && !on("macOS") && !on("[\"macos\"]"));
        assert!(on("windows") && on("macos, windows") && on("[\"macos\",\"linux\"]") && on(""));
    }

    #[test]
    fn broken_fields_stay_in_their_place() {
        let long = "x".repeat(5_000);
        for broken in ["", "{", "[]", "7", "null", "{\"type\":", "\"text\"", "{\"type\":7,\"data\":{}}", &long, &"[".repeat(3_000)] {
            let text = format!("# @rutova.title A\n# @rutova.argument1 {broken}\n# @rutova.argument2 {{\"placeholder\":\"B\"}}");
            let fields = read("a.py", &text).unwrap().fields;
            assert_eq!((fields[0].hint.as_str(), fields[1].hint.as_str()), ("Argument 1", "B"), "{broken}");
        }
        let odd = "# @rutova.title é\u{1b}[31m\n# @rutova.mode\n# @\n# @rutova.\n# @rutova.argument9 {}\nré\nre\u{301}m @a.b c\n";
        let script = read("a.py", odd).unwrap();
        assert_eq!((script.title.as_str(), script.mode, script.fields.len()), ("é[31m", Mode::Full, 0));
        assert!(read("a.py", &format!("# @a.title {long}")).unwrap().title.len() <= MOST_TEXT);
    }

    #[test]
    fn templates_can_be_read_again() {
        for kind in ["ps1", "bat", "cmd", "py", "js", "mjs", "sh"] {
            for title in ["My Script", "Ünï & \"x\" %~1 ^", "a\nb", ""] {
                let text = template(title, kind);
                let script = read(&format!("x.{kind}"), &text).unwrap_or_else(|| panic!("{kind} {title}"));
                assert!(script.fields.is_empty() && script.mode == Mode::Full, "{kind}");
                assert!(!script.title.is_empty());
                let mark = if text.contains("::") && kind != "ps1" { "::" } else if kind.ends_with("js") { "//" } else { "#" };
                let with_field = text.replace(&format!("{mark} {mark} @"), &format!("{mark} @"));
                assert_eq!(read(&format!("x.{kind}"), &with_field).unwrap().fields[0].hint, "Name", "{kind}");
            }
        }
        assert_eq!(read("x.py", &template("My Script", "py")).unwrap().title, "My Script");
        assert_eq!(template("x", "exe"), "");
        let batch = template("a %~1 b^^", "bat");
        assert!(!batch.contains("%~") && !batch.contains("^\r") && !batch.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn values_are_quoted_for_windows() {
        for (value, line) in [
            ("", r#""""#),
            ("a b", r#""a b""#),
            (r"C:\x\", r#""C:\x\\""#),
            (r#"a"b"#, r#""a\"b""#),
            (r#"a\"b"#, r#""a\\\"b""#),
            (r"a\\b", r#""a\\b""#),
        ] {
            assert_eq!(quoted(value), line);
        }
    }

    #[test]
    fn values_that_would_act_are_refused() {
        for sign in "\"%!^&|<>()\n\r\u{1}\0".chars() {
            assert!(refused(Kind::Batch, &format!("a{sign}b")).is_some(), "{sign:?}");
        }
        for fine in ["", "a b", "C:\\x\\", "it's", "a,b;c=d", "~*?", "ünï 🎉", "-x", "/q"] {
            assert!(refused(Kind::Batch, fine).is_none(), "{fine}");
        }
        for option in ["-Force", "–Force", "—x", "--", "-$x"] {
            assert!(refused(Kind::PowerShell, option).is_some(), "{option}");
        }
        for fine in ["-", "-5", "- a", "a -Force", "$(calc)", "\"; calc", ""] {
            assert!(refused(Kind::PowerShell, fine).is_none(), "{fine}");
        }
        assert!([Kind::Python, Kind::Node, Kind::Bash].iter().all(|kind| refused(*kind, "\"$(x) -a &").is_none()));
        assert!([Kind::Python, Kind::Node, Kind::Bash].iter().all(|kind| refused(*kind, "a\0").is_some()));
    }

    #[test]
    fn output_loses_its_codes() {
        for (raw, shown) in [
            ("\u{1b}[31mred\u{1b}[0m\r\nnext", "red\nnext"),
            ("\u{1b}[38;5;12mx\u{1b}[?25l\u{1b}[2K", "x"),
            ("\u{1b}]0;title\u{7}a\u{1b}]8;;http://x\u{1b}\\link", "alink"),
            ("\u{1b}(Bplain\u{1b}=", "plain"),
            ("10%\r50%\r100%\r\ndone\r", "100%\ndone"),
            ("abc\u{8}\u{8}d\n\u{8}e", "ad\ne"),
            ("w\0s\0l\0", "wsl"),
            ("a\u{1b}", "a"),
            ("a\u{1b}[3", "a"),
            ("\u{1b}]never closed\nstays", "\nstays"),
            ("\u{9b}1mb\tc", "b\tc"),
            ("ünï 🎉", "ünï 🎉"),
        ] {
            assert_eq!(clean(raw), shown, "{raw:?}");
        }
    }

    #[test]
    fn the_end_is_kept() {
        assert_eq!(ending("abc", 3), "abc");
        assert_eq!(ending("one\ntwo\nthree", 9), "three");
        assert_eq!(ending("ééé", 3), "é");
        assert_eq!(ending("aaaa\n", 3), "aa\n");
        assert_eq!(last_line("a\n  b  \n\n \n"), "b");
        assert_eq!(last_line(""), "");
    }

    #[test]
    fn an_error_says_its_reason() {
        let text = "hello\n\nit broke\nAt C:\\x.ps1:3 char:1\n+ throw 1\n    + CategoryInfo : x\n";
        assert_eq!(error_line(Kind::PowerShell, text), "it broke");
        assert_eq!(error_line(Kind::PowerShell, "a\nb\n"), "b");
        assert_eq!(error_line(Kind::Python, "Traceback\nValueError: x\n"), "ValueError: x");
        assert_eq!(error_line(Kind::PowerShell, "At x char:1"), "At x char:1");
    }

    #[test]
    fn secrets_are_taken_out() {
        let secrets = ["pw".to_string(), "my pw 1".into(), String::new(), " ".into()];
        assert_eq!(hidden("no my pw 1, no pw", &secrets), "no •••, no •••");
        assert_eq!(hidden("fine", &secrets), "fine");
    }
}
