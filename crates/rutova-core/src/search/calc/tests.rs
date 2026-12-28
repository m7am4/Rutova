use super::{answer, Clock};

/// A clock that stands still.
struct Fixed(i64);

fn at(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> i64 {
    let mut days = 0;
    let leap = |y: i64| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    for y in 1970..year {
        days += if leap(y) { 366 } else { 365 };
    }
    let lengths = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    for m in 1..month {
        days += lengths[m as usize - 1];
        if m == 2 && leap(year) {
            days += 1;
        }
    }
    (days + day - 1) * 86_400 + hour * 3_600 + minute * 60
}

impl Clock for Fixed {
    fn now(&self) -> i64 {
        self.0
    }
    fn local_offset(&self, _utc: i64) -> i32 {
        480
    }
    fn zone_offset(&self, zone: &str, utc: i64) -> Option<i32> {
        let within = |from: i64, to: i64| utc >= from && utc < to;
        match zone {
            "Tokyo Standard Time" => Some(540),
            "India Standard Time" => Some(330),
            "GMT Standard Time" => Some(if within(at(2027, 3, 28, 1, 0), at(2027, 10, 31, 1, 0)) {
                60
            } else {
                0
            }),
            "Eastern Standard Time" => {
                Some(if within(at(2027, 3, 14, 7, 0), at(2027, 11, 7, 6, 0)) {
                    -240
                } else {
                    -300
                })
            }
            _ => None,
        }
    }
}

/// Sunday, 27 December 2026, noon in UTC.
fn winter() -> Fixed {
    Fixed(at(2026, 12, 27, 12, 0))
}

fn check_at(clock: &Fixed, pairs: &[(&str, &str)]) {
    for (text, expected) in pairs {
        let got = answer(text, clock).map(|a| a.answer);
        assert_eq!(got.as_deref(), Some(*expected), "{text}");
    }
}

fn check(pairs: &[(&str, &str)]) {
    check_at(&winter(), pairs);
}

fn check_none(texts: &[&str]) {
    for text in texts {
        let got = answer(text, &winter()).map(|a| a.answer);
        assert_eq!(got, None, "{text}");
    }
}

#[test]
fn plain_maths() {
    check(&[
        ("2+2*3", "8"),
        ("(1+2)^3", "27"),
        ("0.1+0.2", "0.3"),
        ("0.1+0.2-0.3", "0"),
        ("2 power 10", "1,024"),
        ("2 to the power of 10", "1,024"),
        ("2^3^2", "512"),
        ("2**3", "8"),
        ("-2^2", "-4"),
        ("2^-2", "0.25"),
        ("3x4", "12"),
        ("3 x 4 =", "12"),
        ("6 × 7", "42"),
        ("9 ÷ 2", "4.5"),
        ("5 − 8", "-3"),
        ("10 divided by 4", "2.5"),
        ("7 mod 4", "3"),
        ("7 % 4", "3"),
        ("-7 mod 3", "2"),
        ("2(3+4)", "14"),
        ("5 squared", "25"),
        ("3²", "9"),
        ("1,000.5+1", "1,001.5"),
        ("1,234,567*2", "2,469,134"),
        ("1000000.25+0.5", "1,000,000.75"),
        ("10/3", "3.333333"),
        ("1/3000000", "0.000000333333"),
        ("2^64", "1.84467e19"),
        ("What is 2+2?", "4"),
        ("2*pi", "6.283185"),
    ]);
}

#[test]
fn functions() {
    check(&[
        ("sqrt 625", "25"),
        ("sqrt(625)", "25"),
        ("√625", "25"),
        ("square root of 625", "25"),
        ("sqrt(16)+9", "13"),
        ("log 1000", "3"),
        ("ln(e)", "1"),
        ("round 2.5", "3"),
        ("round(1.005, 2)", "1.01"),
        ("floor((0.1+0.7)*10)", "8"),
        ("min(4, 2, 9)", "2"),
        ("max(1,200)", "200"),
        ("max(100,200,50)", "200"),
        ("sin 30", "0.5"),
        ("sin 180", "0"),
        ("cos(60 deg)", "0.5"),
        ("sin(pi/2)", "1"),
        ("cos(1 rad)", "0.540302"),
        ("tan 45", "1"),
    ]);
    let assumed = answer("sin 30", &winter()).unwrap();
    assert_eq!(assumed.question, "sin 30 (degrees)");
}

#[test]
fn percentages() {
    check(&[
        ("52% of 900", "468"),
        ("52 percent of 900", "468"),
        ("20% off 80", "64"),
        ("15% tip on 80", "92"),
        ("100 + 10%", "110"),
        ("100 - 10%", "90"),
        ("200 * 10%", "20"),
        ("10 + 5% of 200", "20"),
    ]);
}

#[test]
fn units() {
    check(&[
        ("10ft in m", "3.048 m"),
        ("10 ft to metres", "3.048 m"),
        ("100 f in c", "37.7778 °C"),
        ("-40 c in f", "-40 °F"),
        ("0 k in c", "-273.15 °C"),
        ("1.5 gb in mb", "1,500 MB"),
        ("1 gib in mib", "1,024 MiB"),
        ("8 mbit in mb", "1 MB"),
        ("90 km/h in mph", "55.9234 mph"),
        ("60 miles per hour in km/h", "96.5606 km/h"),
        ("10 in in cm", "25.4 cm"),
        ("5 cm in in", "1.9685 in"),
        ("5 ft 10 in in cm", "177.8 cm"),
        ("5'10\" in cm", "177.8 cm"),
        ("1 mile in feet", "5,280 ft"),
        ("1 m in mi", "0.000621371 mi"),
        ("1,000 kg in lb", "2,204.62 lb"),
        ("2 acres in m2", "8,093.71 m²"),
        ("3 m^2 in sq ft", "32.2917 ft²"),
        ("1 gallon in litres", "3.78541 L"),
        ("90 minutes in hours", "1.5 h"),
        ("2 weeks in days", "14 days"),
        ("(2+3) km in m", "5,000 m"),
    ]);
}

#[test]
fn bases() {
    check(&[
        ("255 in hex", "0xFF"),
        ("0b1010", "10"),
        ("0xff", "255"),
        ("0xFF + 1", "256"),
        ("0o17", "15"),
        ("10 in binary", "0b1010"),
        ("0b11111111 in hex", "0xFF"),
        ("0xff in decimal", "255"),
        ("-255 to hex", "-0xFF"),
    ]);
}

#[test]
fn days() {
    check(&[
        ("days until 31 Mar", "94 days"),
        ("days until March 31st, 2027", "94 days"),
        ("days until 2027-03-31", "94 days"),
        ("how many days until 28 december?", "1 day"),
        ("days until 27 dec", "0 days"),
        ("days until sunday", "7 days"),
        ("days until 1 jan 2024", "1,091 days ago"),
        ("days since 25 dec", "2 days"),
        ("days between 1 jan and 31 mar", "89 days"),
        ("weeks until 31 mar", "13 weeks 3 days"),
        ("days until 29 feb", "429 days"),
        ("monday in 3 weeks", "Monday, 18 January 2027"),
        ("sunday in 1 week", "Sunday, 3 January 2027"),
        ("today + 45 days", "Wednesday, 10 February 2027"),
        ("today+45days", "Wednesday, 10 February 2027"),
        ("today - 1 year", "Saturday, 27 December 2025"),
        ("31 jan + 1 month", "Sunday, 28 February 2027"),
        ("today + 2 weeks - 1 day", "Saturday, 9 January 2027"),
        ("94 days from now", "Wednesday, 31 March 2027"),
        ("3 days ago", "Thursday, 24 December 2026"),
    ]);
    let late = Fixed(at(2026, 12, 27, 17, 0));
    check_at(&late, &[("days until 31 mar", "93 days")]);
}

#[test]
fn city_times() {
    check(&[
        ("time in tokyo", "9:00 PM, Sunday in Tokyo"),
        (
            "what time is it in New York?",
            "7:00 AM, Sunday in New York",
        ),
        ("time in nyc", "7:00 AM, Sunday in New York"),
        ("time in mumbai", "5:30 PM, Sunday in Mumbai"),
        ("5pm london in new york", "12:00 PM, Sunday in New York"),
        ("5:30 pm london to tokyo", "2:30 AM, Monday in Tokyo"),
        ("17:00 london in nyc", "12:00 PM, Sunday in New York"),
        ("12am london in nyc", "7:00 PM, Saturday in New York"),
        ("noon ldn in tokyo", "9:00 PM, Sunday in Tokyo"),
        ("5pm london in local time", "1:00 AM, Monday"),
        ("5pm here in london", "9:00 AM, Sunday in London"),
    ]);
}

#[test]
fn clock_changes() {
    let between = Fixed(at(2027, 3, 20, 12, 0));
    check_at(
        &between,
        &[("5pm london in new york", "1:00 PM, Saturday in New York")],
    );
    let summer = Fixed(at(2027, 6, 15, 12, 0));
    check_at(
        &summer,
        &[("5pm london in new york", "12:00 PM, Tuesday in New York")],
    );
    let change = Fixed(at(2027, 3, 28, 0, 30));
    check_at(
        &change,
        &[
            ("time in london", "12:30 AM, Sunday in London"),
            ("5pm london in new york", "12:00 PM, Sunday in New York"),
            (
                "12:30am london in new york",
                "8:30 PM, Saturday in New York",
            ),
        ],
    );
    assert!(answer("1:30am london in new york", &change).is_none());
}

#[test]
fn copy_has_no_commas() {
    for (text, copy) in [
        ("2 power 10", "1024"),
        ("1.5 gb in mb", "1500 MB"),
        ("days until 1 jan 2024", "1091 days ago"),
    ] {
        assert_eq!(answer(text, &winter()).unwrap().copy, copy, "{text}");
    }
}

#[test]
fn not_a_question() {
    check_none(&[
        "",
        " ",
        "7",
        "2026",
        "1,000.5",
        "-5",
        "(5)",
        "50%",
        "c++",
        "7-zip",
        "3d",
        "1/0",
        "word 2016",
        "time",
        "days",
        "in",
        "log",
        "pi",
        "e",
        "min",
        "x",
        "=",
        "?",
        "%",
        "+",
        "-",
        ".",
        ",",
        "to",
        "time in",
        "days until",
        "monday",
        "today",
        "may",
        "march 31",
        "5pm",
        "5 pm london",
        "10 ft",
        "10 ft in kg",
        "10 ft in",
        "in m",
        "(1+2",
        "1+2)",
        "1+",
        "2 3",
        "1.2.3",
        "1,5+1",
        "1,00+1",
        "time in nowhere",
        "9^9^9^9",
        "0^0",
        "sqrt -1",
        "log 0",
        "tan 90",
        "10^-400",
        "5 mod 0",
        "2026-12-27",
        "27/12/2026",
        "days until 31 feb",
        "days until 3/4/2027",
        "6/2(1+2)",
        "max(1,500, 2,300)",
        "max(1,500,2,000)",
        "255.5 in hex",
        "10 in decimal",
        "0x",
        "0b12",
        "13pm london in tokyo",
        "25:00 london in tokyo",
        "-300 c in f",
        "windows 11 x64",
        "2x",
        "x64",
        "120% off 80",
        "visual studio code",
        "4k video",
        "mp3 to mp4",
        "log2",
        "sin",
        "2 in 1",
        "today + 999999999999 days",
        "today + 200000 months",
        "day one",
        "add to in",
    ]);
}

#[test]
fn deep_and_long_texts() {
    let nested = |n: usize| format!("{}1+1{}", "(".repeat(n), ")".repeat(n));
    check(&[(nested(60).as_str(), "2")]);
    let texts = [
        nested(65),
        nested(5_000),
        "(".repeat(5_000),
        format!("{}5+1", "-".repeat(300)),
        format!("2{}", "^1".repeat(120)),
        "sqrt ".repeat(70) + "2",
        "9".repeat(5_000) + "+1",
    ];
    for text in &texts {
        assert!(answer(text, &winter()).is_none());
    }
}

#[test]
fn odd_texts_never_panic() {
    let pieces = [
        "5",
        "é",
        "مرحبا",
        "👩‍🚀",
        "°",
        "²",
        "%",
        " ",
        "in",
        "to",
        "km",
        "'",
        "\"",
        "0x",
        "0b",
        "e",
        "1e999",
        "(",
        ")",
        ",",
        ".",
        "-",
        "+",
        "^",
        "x",
        "pm",
        ":",
        "today",
        "days until",
        "monday",
        "london",
        "sqrt",
        "max(",
        "İ",
        "ß",
        "K",
        "٣",
        "\0",
        "\n",
        "of",
        "off",
        "tip on",
        "31 mar",
        "2027",
        "/",
        "1,000",
        "999999",
    ];
    let mut seed: u32 = 7;
    for _ in 0..50_000 {
        let mut text = String::new();
        for _ in 0..6 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            text.push_str(pieces[(seed >> 16) as usize % pieces.len()]);
            if seed & 0x8000 != 0 {
                text.push(' ');
            }
        }
        if let Some(found) = answer(&text, &winter()) {
            let bad = ["NaN", "inf"]
                .iter()
                .any(|word| found.answer.contains(word));
            assert!(
                !bad && !found.copy.contains(','),
                "{text} -> {}",
                found.copy
            );
        }
    }
    for now in [i64::MIN, i64::MAX, 0] {
        for text in [
            "time in tokyo",
            "today + 1 day",
            "days until 1 jan",
            "5pm london in tokyo",
        ] {
            let _ = answer(text, &Fixed(now));
        }
    }
}

#[test]
fn city_list_is_sound() {
    let cities = super::cities::CITIES;
    assert!(cities.len() >= 95);
    let mut seen = std::collections::BTreeSet::new();
    for (name, zone, short) in cities {
        assert!(zone.contains(" Time") || *zone == "UTC", "{zone}");
        for key in std::iter::once(name.to_lowercase())
            .chain(short.split_terminator('|').map(String::from))
        {
            assert!(seen.insert(key.clone()), "{key} twice");
        }
    }
}
