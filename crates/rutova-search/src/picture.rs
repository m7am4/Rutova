//! Draws one state of the panel into a file, to check how it looks.

use crate::state::{Extra, Go, Key, State};
use crate::view::{size, View};
use crate::finder::{Facts, Look};
use rutova_core::search::files::Found;
use rutova_core::radial::parse_trigger_binding;
use rutova_core::search::clips::Clip;
use rutova_core::search::shelf::{Link, Snippet};
use rutova_core::search::{commands, Item, ItemKind};
use rutova_core::{Error, Result};
use std::path::Path;
use windows::Win32::Foundation::RECT;

/// Something in every list, so that the pages have something to show.
fn samples(state: &mut State, now: i64) -> Result<()> {
    let text = |text: &str, program: &str, ago: i64| {
        Clip::text(text.into(), None, format!("C:\\{program}.exe"), now - ago)
    };
    let long = "The meeting moved to Tuesday at 10.\nPlease bring the printed report, and send the last numbers to the whole team before Monday evening so everyone can read them first.\n\nThank you!";
    let clips = [
        text("C++ data structures", "Code", 200_000),
        Clip::files(&["C:\\Users\\me\\Report.docx".into(), "C:\\Users\\me\\Plan.pdf".into()], "C:\\explorer.exe".into(), now - 90_000),
        text("#F2A33A", "Figma", 900),
        Clip::image(&[1; 48_000], 1200, 675, "C:\\SnippingTool.exe".into(), now - 600),
        text("https://github.com/rust-lang/rust", "chrome", 60),
        text(long, "Teams", 5),
    ];
    for clip in clips {
        state.clips.add(clip);
    }
    for (name, text, keyword) in [
        ("My address", "12 Garden Street, Kuala Lumpur", "!home"),
        ("Thank you", "Thank you for your help today. Have a nice evening!", "!ty"),
    ] {
        let new = Snippet { name: name.into(), text: text.into(), keyword: keyword.into(), ..Default::default() };
        state.shelf.save_snippet(new)?;
    }
    for (name, link) in [
        ("Downloads", "~\\Downloads"),
        ("Search GitHub", "https://github.com/search?q={argument name=\"words\"}&type={argument name=\"type\" options=\"code, issues\"}"),
    ] {
        state.shelf.save_link(Link { name: name.into(), link: link.into(), ..Default::default() })?;
    }
    for emoji in ["😂", "👍", "🔥"] {
        state.book.used(&format!("emoji:{emoji}"), now);
    }
    state.book.toggle_pin("❤️");
    state.place_shelf();
    Ok(())
}

/// Answers as the services give them, for made-up questions.
fn online_samples(state: &mut State, now: i64, clock: &dyn rutova_core::search::calc::Clock) -> Result<()> {
    use crate::online::{Card, Got, Need, Source};
    use rutova_core::search::calendar::Event;
    use rutova_core::search::online::{Rates, Weather};
    let json = |text: &str| rutova_core::Json::parse(text).map_err(Error::new);
    let local = now / 1000 + i64::from(clock.local_offset(now / 1000)) * 60;
    let days: Vec<String> = (0..6)
        .map(|at| {
            let (year, month, day) = rutova_core::search::calendar::date_of(local.div_euclid(86_400) + at);
            format!("\"{year}-{month:02}-{day:02}\"")
        })
        .collect();
    let weather = json(&format!(
        "{{\"current\":{{\"temperature_2m\":29.4,\"apparent_temperature\":33.1,\"relative_humidity_2m\":74,\"weather_code\":2,\"wind_speed_10m\":11,\"is_day\":1}},\"daily\":{{\"time\":[{}],\"weather_code\":[2,61,95,3,1,0],\"temperature_2m_max\":[32,30,29,31,33,33],\"temperature_2m_min\":[24,24,23,24,25,25],\"precipitation_probability_max\":[5,70,85,20,0,0]}}}}",
        days.join(",")
    ))?;
    let row = |name: &str, rate: f64| format!("{{\"date\":\"2026-12-28\",\"quote\":\"{name}\",\"rate\":{rate}}}");
    let names = ["SAR", "EUR", "GBP", "AED", "EGP", "JPY", "INR", "MYR", "CAD", "AUD", "TRY"];
    let rates = json(&format!("[{}]", names.map(|name| row(name, 3.75)).join(",")))?;
    let web = &mut state.web;
    web.home = "SAR".into();
    web.to = "ar".into();
    web.first_day = 1;
    web.sources = vec![Source { name: "Work".into(), link: String::new() }, Source { name: "Family".into(), link: String::new() }];
    let place = Need::Weather(String::new());
    let sky = Weather::parse(&weather, "Kuala Lumpur, Malaysia").ok_or_else(|| Error::new("sample"))?;
    web.take(place, Ok(Got::Weather(sky)), now, clock);
    web.take(Need::Rates, Ok(Got::Rates(Rates::parse(&rates).ok_or_else(|| Error::new("sample"))?)), now, clock);
    let start = now / 1000 - local.rem_euclid(3_600);
    let event = |title: &str, hours: i64, long: i64, place: &str, call: bool, calendar: usize| Event {
        title: title.into(),
        start: start + hours * 3_600,
        end: start + hours * 3_600 + long * 60,
        all_day: false,
        place: place.into(),
        notes: String::new(),
        link: if call { "https://meet.google.com/abc-defg-hij".into() } else { String::new() },
        call,
        calendar,
    };
    let events = vec![
        event("Team call", 1, 30, "", true, 0),
        event("Lunch with Sara", 2, 60, "Garden Cafe", false, 1),
        event("Project review", 26, 45, "Room 4", true, 0),
        event("Dentist", 29, 30, "Smile Clinic", false, 1),
        event("Presentation", 74, 90, "Hall B", false, 0),
    ];
    web.take(Need::Schedule, Ok(Got::Schedule { events, problem: String::new() }), now, clock);
    let playing = rutova_win::media::Playing { title: "Evening Drive".into(), artist: "The Lanterns".into(), on: true };
    web.take(Need::Playing, Ok(Got::Playing(Some(playing))), now, clock);
    web.cards = vec![Card::Weather, Card::Events, Card::Playing, Card::Notes];
    state.notes = vec![(String::new(), "Shopping list".into(), true)];
    Ok(())
}

/// `<state> <file> [scale in percent] [rgb behind the glass]`
pub fn save(args: &[String]) -> Result<()> {
    let (Some(kind), Some(file)) = (args.first(), args.get(1)) else {
        return Err(Error::new("--picture needs a state and a file"));
    };
    let _com = crate::apps::Com::new();
    let scale = args.get(2).and_then(|v| v.parse::<u32>().ok()).unwrap_or(100).clamp(50, 400);
    if let Ok(theme) = std::env::var("RUTOVA_THEME") {
        crate::look::choose(&theme, || true);
    }
    if let Some(note) = kind.strip_prefix("note:") {
        return crate::notes::picture(note, Path::new(file), scale);
    }
    if kind.starts_with("focus-") {
        return crate::focus::picture(kind, file, scale);
    }
    let behind = args.get(3).and_then(|v| u32::from_str_radix(v, 16).ok()).unwrap_or(0x6A6460);
    let mut state = State { items: commands::items(true), ..Default::default() };
    state.settings.scripts = "C:\\Scripts".into();
    state.extra = vec![Extra::default(); state.items.len()];
    let mut view = View { caret: true, ..Default::default() };
    for app in crate::apps::list()? {
        state.items.push(app.item.clone());
        state.extra.push(Extra { store: app.store, path: app.path.clone() });
    }
    let apps = crate::apps::list()?;
    state.running = crate::apps::open_apps(&apps, &crate::run::running());
    let first = state.items.iter().filter(|i| i.kind == ItemKind::App).take(3).cloned().collect::<Vec<Item>>();
    for item in first.iter().filter(|_| kind == "favourites") {
        state.book.toggle_favourite(&item.id);
    }
    let _ = state.book.set_alias("cmd:lock", "lk");
    state.book.hotkeys.insert("cmd:lock".into(), "Ctrl+Alt+L".into());
    let clock = crate::clock::PcClock::default();
    let now = crate::window::now_ms();
    samples(&mut state, now / 1000)?;
    if kind.starts_with("web-") {
        online_samples(&mut state, now, &clock)?;
    }
    state.settings.compact = kind == "compact";
    state.settings.large = kind == "large";
    state.open(now, &clock);
    let write = |state: &mut State, text: &str| {
        state.type_text(text, now, &clock);
    };
    match kind.as_str() {
        "results" | "large" => write(&mut state, "s"),
        "alias-row" => write(&mut state, "lk"),
        "sum" => write(&mut state, "20% off 80"),
        "time" => write(&mut state, "time in tokyo"),
        "web" => write(&mut state, "github.com"),
        "web-money" => write(&mut state, "250 usd in sar"),
        "web-translate-row" => write(&mut state, "translate good morning to arabic"),
        "actions" => {
            write(&mut state, "a");
            state.key(Key::Down, now, &clock);
            state.key(Key::Actions, now, &clock);
        }
        "question" => {
            state.go(Go::Open("cmd:shut-down".into()), now, &clock);
        }
        "alias" => {
            write(&mut state, "lock screen");
            state.key(Key::Configure, now, &clock);
            write(&mut state, "l+");
            state.key(Key::Enter, now, &clock);
        }
        "hotkey" => {
            write(&mut state, "sound settings");
            state.key(Key::Actions, now, &clock);
            write(&mut state, "hotkey");
            state.key(Key::Enter, now, &clock);
            if let Some(key) = parse_trigger_binding("Ctrl+Alt+S") {
                state.record(key, true, now - 700);
            }
        }
        other => {
            if let Some(text) = other.strip_prefix("type:") {
                write(&mut state, text);
            }
        }
    }
    let mut open = |id: &str| {
        state.go(Go::Open(id.into()), now, &clock);
    };
    match kind.as_str() {
        "clips" | "clips-large" | "clip-actions" | "clip-filter" | "clip-image" | "clip-color" => open("page:clips"),
        "emoji" | "emoji-search" | "emoji-actions" => open("page:emoji"),
        "snippets" | "snippet-ask" => open("page:snippets"),
        "links" => open("page:links"),
        "web-weather" => open("page:weather"),
        "web-translate" => open("page:translate"),
        "web-schedule" => open("page:schedule"),
        "web-manage" => open("page:cards"),
        "web-calendar" => open("new:calendar"),
        "focus" => open("focus:start"),
        "groups" | "group-apps" => open("page:groups"),
        "new-group" => open("new:group"),
        "new-script" => open("new:script"),
        "notes" => {
            state.notes = [("Shopping list", true), ("Essay ideas", false), ("Meeting with the team", false)]
                .map(|(title, pinned)| (String::new(), title.to_string(), pinned))
                .to_vec();
            state.go(Go::Open("page:notes".into()), now, &clock);
        }
        "output" => {
            let text = "# @rutova.title Free space\n# @rutova.mode fullOutput\n";
            if let Some(script) = rutova_core::search::scripts::read("C:\\Scripts\\space.ps1", text) {
                state.show_output(&script, Vec::new(), now, &clock);
            }
            state.output.text = "Looking at your drives...\n\nC:   210 GB free of 953 GB\nD:   1.2 TB free of 1.8 TB\n\nThe largest folder is C:\\Games with 340 GB.".into();
        }
        "files" | "file-actions" | "file-text" | "file-image" => open("page:files"),
        "new-size" => open("new:size"),
        "new-layout" => open("new:layout"),
        "new-snippet" => open("new:snippet"),
        "new-link" => open("new:link"),
        "fill" => open("link:4"),
        _ => {}
    }
    if kind.starts_with("file") {
        let list = [
            ("Documents\\Budget 2026.xlsx", false),
            ("Documents\\University", true),
            ("Pictures\\beach at sunset.png", false),
            ("Documents\\Meeting notes.txt", false),
            ("Videos\\Holiday film.mp4", false),
            ("Downloads\\photos.zip", false),
            ("Music\\Calm evening.mp3", false),
        ];
        view.home = "C:\\Users\\Robin".into();
        let found = |(at, (path, folder)): (usize, &(&str, bool))| Found {
            path: format!("C:\\Users\\Robin\\{path}"),
            folder: *folder,
            changed: now / 1000 - at as i64 * 9_000,
        };
        if let Some(wanted) = state.files_wanted() {
            state.place_files(wanted, list.iter().enumerate().map(found).collect(), true, now, &clock);
        }
        state.picked = if kind == "file-image" { 3 } else { 4 };
        if let Some(path) = state.file().map(|found| found.path.clone()) {
            let look = if kind == "file-image" {
                let png = std::fs::read(args.get(4).map_or("", String::as_str)).map_err(|_| Error::new("no sample picture"))?;
                Look::Picture(rutova_win::imaging::still_from_png(&png, 800, 600)?)
            } else {
                Look::Text("Monday\nBring the papers\nAsk about the room for the team, because the old one is too small\n\nTuesday\nCall the bank".into())
            };
            view.file = Some((path, Facts { size: Some(18_432), made: now / 1000 - 90_000, changed: now / 1000 - 27_000 }, look));
        }
    }
    let mut press = |keys: &[Key]| {
        for key in keys {
            state.key(*key, now, &clock);
        }
    };
    match kind.as_str() {
        "file-actions" => press(&[Key::Actions]),
        "group-apps" => press(&[Key::Shortcut("Ctrl O")]),
        "windows" => {
            state.type_text("half", now, &clock);
        }
        "clips-large" => state.settings.large = true,
        "clip-actions" => press(&[Key::Down, Key::Actions]),
        "clip-filter" => press(&[Key::Filter]),
        "clip-image" => {
            press(&[Key::Down, Key::Down]);
            if let Some(clip) = state.clip() {
                let png = std::fs::read(args.get(4).map_or("", String::as_str)).map_err(|_| Error::new("no sample picture"))?;
                view.previews.insert(clip.id, rutova_win::imaging::still_from_png(&png, 800, 600)?);
            }
        }
        "clip-color" => press(&[Key::Down, Key::Down, Key::Down]),
        "emoji-search" => {
            state.type_text("heart", now, &clock);
        }
        "emoji-actions" => {
            state.type_text("wave", now, &clock);
            state.key(Key::Actions, now, &clock);
        }
        "web-translate" => {
            state.type_text("The meeting moved to Tuesday at ten. Please bring the printed report and send the last numbers to the whole team before Monday evening.", now, &clock);
            if let Some(need) = state.translation_wanted() {
                let done = "تم نقل الاجتماع إلى يوم الثلاثاء الساعة العاشرة. يرجى إحضار التقرير المطبوع وإرسال آخر الأرقام إلى الفريق بأكمله قبل مساء الاثنين.";
                let got = crate::online::Got::Translated(done.into(), Some("en".into()));
                state.web.take(need, Ok(got), now, &clock);
                state.refresh(now, &clock);
            }
        }
        "snippet-ask" => press(&[Key::Shortcut("Ctrl X")]),
        "new-snippet" => {
            state.type_text("Meeting reply", now, &clock);
            state.key(Key::Tab, now, &clock);
            state.type_text("!meet", now, &clock);
            state.key(Key::Tab, now, &clock);
            let text = "Hi {argument name=\"who\"},\n\nThank you for your message. I can come on {date offset=\"+1d\"} and I will bring the papers with me, so we can go through them together.\n\nRobin{cursor}";
            state.type_text(text, now, &clock);
        }
        _ => {}
    }
    for (index, item) in state.items.iter().enumerate() {
        let shown = state.rows.iter().take(14).any(|row| *row == crate::state::Row::Item(index));
        if shown && item.kind == ItemKind::App {
            let target = item.id.trim_start_matches("app:");
            if let Some(still) = crate::apps::icon(target, 24 * scale / 100) {
                view.icons.insert(item.id.clone(), still);
            }
        }
    }
    view.follow(&state);
    let units = size(&state);
    let (w, h) = ((units.0 * scale as f32 / 100.0) as i32, (units.1 * scale as f32 / 100.0) as i32);
    view.canvas.see_through(true);
    if !view.canvas.begin((w, h), RECT { left: 0, top: 0, right: w, bottom: h }, 96 * scale / 100) {
        return Err(Error::new("cannot draw"));
    }
    view.draw(&state, now);
    view.canvas.end();
    let mut pixels = view.canvas.pixels().ok_or_else(|| Error::new("no picture"))?;
    for pixel in pixels.chunks_exact_mut(4) {
        let rest = 255 - pixel[3] as u32;
        for (part, shift) in [(0, 0), (1, 8), (2, 16)] {
            pixel[part] = (pixel[part] as u32 + ((behind >> shift) & 0xFF) * rest / 255).min(255) as u8;
        }
        pixel[3] = 255;
    }
    rutova_win::imaging::save_png_from_bgra(&pixels, w as u32, h as u32, Path::new(file), w as u32, h as u32)
}
