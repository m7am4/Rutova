//! The time in cities.

use super::dates::{day_at, weekday};
use super::{split_target, Clock, Reply};

pub(super) const CITIES: &[(&str, &str, &str)] = &[
    ("Kuala Lumpur", "Singapore Standard Time", "kl|malaysia"),
    ("Singapore", "Singapore Standard Time", "sg"),
    ("Jakarta", "SE Asia Standard Time", ""),
    ("Bangkok", "SE Asia Standard Time", "bkk|thailand"),
    ("Hanoi", "SE Asia Standard Time", "vietnam"),
    (
        "Ho Chi Minh City",
        "SE Asia Standard Time",
        "ho chi minh|saigon|hcmc",
    ),
    ("Bali", "Singapore Standard Time", ""),
    ("Manila", "Singapore Standard Time", "philippines"),
    ("Hong Kong", "China Standard Time", "hk"),
    ("Beijing", "China Standard Time", "china"),
    ("Shanghai", "China Standard Time", ""),
    ("Shenzhen", "China Standard Time", ""),
    ("Taipei", "Taipei Standard Time", "taiwan"),
    ("Tokyo", "Tokyo Standard Time", "japan"),
    ("Osaka", "Tokyo Standard Time", ""),
    ("Seoul", "Korea Standard Time", "south korea|korea"),
    ("Yangon", "Myanmar Standard Time", "myanmar"),
    ("Dhaka", "Bangladesh Standard Time", "bangladesh"),
    ("Kathmandu", "Nepal Standard Time", "nepal"),
    ("Colombo", "Sri Lanka Standard Time", "sri lanka"),
    ("Mumbai", "India Standard Time", "india|bombay"),
    ("Delhi", "India Standard Time", "new delhi"),
    ("Bangalore", "India Standard Time", "bengaluru"),
    ("Chennai", "India Standard Time", ""),
    ("Kolkata", "India Standard Time", "calcutta"),
    ("Hyderabad", "India Standard Time", ""),
    ("Karachi", "Pakistan Standard Time", "pakistan"),
    ("Lahore", "Pakistan Standard Time", ""),
    ("Islamabad", "Pakistan Standard Time", ""),
    ("Kabul", "Afghanistan Standard Time", "afghanistan"),
    ("Tashkent", "West Asia Standard Time", ""),
    ("Tehran", "Iran Standard Time", "iran"),
    ("Dubai", "Arabian Standard Time", "dxb|uae"),
    ("Abu Dhabi", "Arabian Standard Time", ""),
    ("Muscat", "Arabian Standard Time", "oman"),
    ("Baku", "Azerbaijan Standard Time", ""),
    ("Tbilisi", "Georgian Standard Time", ""),
    ("Yerevan", "Caucasus Standard Time", ""),
    ("Riyadh", "Arab Standard Time", "saudi arabia|ksa"),
    ("Jeddah", "Arab Standard Time", ""),
    ("Mecca", "Arab Standard Time", "makkah"),
    ("Medina", "Arab Standard Time", "madinah"),
    ("Kuwait City", "Arab Standard Time", "kuwait"),
    ("Doha", "Arab Standard Time", "qatar"),
    ("Manama", "Arab Standard Time", "bahrain"),
    ("Sanaa", "Arab Standard Time", "yemen"),
    ("Aden", "Arab Standard Time", ""),
    ("Baghdad", "Arabic Standard Time", "iraq"),
    ("Amman", "Jordan Standard Time", ""),
    ("Beirut", "Middle East Standard Time", "lebanon"),
    ("Damascus", "Syria Standard Time", "syria"),
    ("Jerusalem", "Israel Standard Time", ""),
    ("Tel Aviv", "Israel Standard Time", ""),
    ("Gaza", "West Bank Standard Time", ""),
    ("Istanbul", "Turkey Standard Time", ""),
    ("Ankara", "Turkey Standard Time", ""),
    ("Cairo", "Egypt Standard Time", "egypt"),
    ("Alexandria", "Egypt Standard Time", ""),
    ("Khartoum", "Sudan Standard Time", "sudan"),
    ("Addis Ababa", "E. Africa Standard Time", "ethiopia"),
    ("Nairobi", "E. Africa Standard Time", "kenya"),
    ("Mogadishu", "E. Africa Standard Time", "somalia"),
    (
        "Johannesburg",
        "South Africa Standard Time",
        "joburg|south africa",
    ),
    ("Cape Town", "South Africa Standard Time", ""),
    ("Lagos", "W. Central Africa Standard Time", "nigeria"),
    ("Algiers", "W. Central Africa Standard Time", "algeria"),
    ("Tunis", "W. Central Africa Standard Time", "tunisia"),
    ("Tripoli", "Libya Standard Time", "libya"),
    ("Casablanca", "Morocco Standard Time", "morocco"),
    ("Accra", "Greenwich Standard Time", "ghana"),
    ("Dakar", "Greenwich Standard Time", "senegal"),
    ("Reykjavik", "Greenwich Standard Time", "iceland"),
    ("London", "GMT Standard Time", "ldn|uk|england"),
    ("Manchester", "GMT Standard Time", ""),
    ("Edinburgh", "GMT Standard Time", "scotland"),
    ("Dublin", "GMT Standard Time", "ireland"),
    ("Lisbon", "GMT Standard Time", ""),
    ("Paris", "Romance Standard Time", "france"),
    ("Madrid", "Romance Standard Time", ""),
    ("Barcelona", "Romance Standard Time", ""),
    ("Brussels", "Romance Standard Time", "belgium"),
    ("Copenhagen", "Romance Standard Time", "denmark"),
    ("Berlin", "W. Europe Standard Time", "germany"),
    ("Munich", "W. Europe Standard Time", ""),
    ("Frankfurt", "W. Europe Standard Time", ""),
    ("Amsterdam", "W. Europe Standard Time", "ams|netherlands"),
    ("Rome", "W. Europe Standard Time", "italy"),
    ("Milan", "W. Europe Standard Time", ""),
    ("Zurich", "W. Europe Standard Time", "zürich|switzerland"),
    ("Vienna", "W. Europe Standard Time", "austria"),
    ("Stockholm", "W. Europe Standard Time", "sweden"),
    ("Oslo", "W. Europe Standard Time", "norway"),
    ("Prague", "Central Europe Standard Time", ""),
    ("Budapest", "Central Europe Standard Time", "hungary"),
    ("Belgrade", "Central Europe Standard Time", "serbia"),
    ("Warsaw", "Central European Standard Time", "poland"),
    ("Athens", "GTB Standard Time", "greece"),
    ("Bucharest", "GTB Standard Time", "romania"),
    ("Helsinki", "FLE Standard Time", "finland"),
    ("Kyiv", "FLE Standard Time", "kiev|ukraine"),
    ("Sofia", "FLE Standard Time", "bulgaria"),
    ("Moscow", "Russian Standard Time", ""),
    ("New York", "Eastern Standard Time", "nyc|new york city|ny"),
    ("Washington", "Eastern Standard Time", "washington dc|dc"),
    ("Boston", "Eastern Standard Time", ""),
    ("Miami", "Eastern Standard Time", ""),
    ("Atlanta", "Eastern Standard Time", ""),
    ("Philadelphia", "Eastern Standard Time", "philly"),
    ("Toronto", "Eastern Standard Time", ""),
    ("Montreal", "Eastern Standard Time", "montréal"),
    ("Chicago", "Central Standard Time", ""),
    ("Houston", "Central Standard Time", ""),
    ("Dallas", "Central Standard Time", ""),
    ("Austin", "Central Standard Time", ""),
    ("Denver", "Mountain Standard Time", ""),
    ("Phoenix", "US Mountain Standard Time", ""),
    ("Los Angeles", "Pacific Standard Time", "la"),
    ("San Francisco", "Pacific Standard Time", "sf"),
    ("Seattle", "Pacific Standard Time", ""),
    ("Las Vegas", "Pacific Standard Time", "vegas"),
    ("San Diego", "Pacific Standard Time", ""),
    ("Vancouver", "Pacific Standard Time", ""),
    ("Anchorage", "Alaskan Standard Time", ""),
    ("Honolulu", "Hawaiian Standard Time", "hawaii"),
    ("Mexico City", "Central Standard Time (Mexico)", ""),
    (
        "Port of Spain",
        "SA Western Standard Time",
        "pos|trinidad|trinidad and tobago",
    ),
    ("San Juan", "SA Western Standard Time", "puerto rico"),
    ("Santo Domingo", "SA Western Standard Time", ""),
    ("Bridgetown", "SA Western Standard Time", "barbados"),
    ("Kingston", "SA Pacific Standard Time", "jamaica"),
    ("Panama City", "SA Pacific Standard Time", "panama"),
    ("Bogota", "SA Pacific Standard Time", "bogotá|colombia"),
    ("Lima", "SA Pacific Standard Time", "peru"),
    ("Havana", "Cuba Standard Time", "cuba"),
    ("Caracas", "Venezuela Standard Time", "venezuela"),
    ("Santiago", "Pacific SA Standard Time", ""),
    ("Buenos Aires", "Argentina Standard Time", "argentina"),
    ("Sao Paulo", "E. South America Standard Time", "são paulo"),
    ("Rio de Janeiro", "E. South America Standard Time", "rio"),
    ("Sydney", "AUS Eastern Standard Time", ""),
    ("Melbourne", "AUS Eastern Standard Time", ""),
    ("Brisbane", "E. Australia Standard Time", ""),
    ("Perth", "W. Australia Standard Time", ""),
    ("Adelaide", "Cen. Australia Standard Time", ""),
    ("Auckland", "New Zealand Standard Time", "new zealand|nz"),
    ("UTC", "UTC", "gmt"),
];

#[derive(Clone, Copy)]
enum Place {
    Here,
    City(&'static str, &'static str),
}

impl Place {
    fn named(words: &[&str]) -> Option<Place> {
        let name = words.join(" ");
        if matches!(name.as_str(), "here" | "local" | "local time" | "my time") {
            return Some(Place::Here);
        }
        let name = name.strip_suffix(" time").unwrap_or(&name);
        CITIES
            .iter()
            .find(|(city, _, short)| {
                city.to_lowercase() == name || short.split_terminator('|').any(|s| s == name)
            })
            .map(|(city, zone, _)| Place::City(city, zone))
    }

    fn offset(self, clock: &dyn Clock, utc: i64) -> Option<i32> {
        let offset = match self {
            Place::Here => clock.local_offset(utc),
            Place::City(_, zone) => clock.zone_offset(zone, utc)?,
        };
        (-1_440..=1_440).contains(&offset).then_some(offset)
    }

    /// "6:30 PM, Tuesday in Tokyo"
    fn shows(self, clock: &dyn Clock, utc: i64) -> Option<Reply> {
        let offset = self.offset(clock, utc)?;
        let day = day_at(utc, offset)?;
        let minutes = (utc + i64::from(offset) * 60).rem_euclid(86_400) / 60;
        let hour = match minutes / 60 % 12 {
            0 => 12,
            hour => hour,
        };
        let half = if minutes < 720 { "AM" } else { "PM" };
        let time = format!("{hour}:{:02} {half}, {}", minutes % 60, weekday(day));
        Some(Reply::plain(match self {
            Place::Here => time,
            Place::City(name, _) => format!("{time} in {name}"),
        }))
    }
}

pub(super) fn answer(text: &str, clock: &dyn Clock) -> Option<Reply> {
    let text = text.strip_prefix("what ").unwrap_or(text);
    let words: Vec<&str> = text.split(' ').collect();
    match words[..] {
        ["time", "in", ref place @ ..] | ["time", "is", "it", "in", ref place @ ..] => {
            match Place::named(place)? {
                Place::Here => None,
                city => city.shows(clock, clock.now()),
            }
        }
        _ => {
            let (left, right) = split_target(&words)?;
            let to = Place::named(right)?;
            let (minutes, from) = time_of_day(left)?;
            let from = Place::named(from.strip_prefix(&["in"]).unwrap_or(from))?;
            to.shows(clock, moment(clock, from, minutes)?)
        }
    }
}

/// Reads "5pm", "5:30 pm", "17:00", "noon" or "midnight" as minutes, and gives the words after it.
fn time_of_day<'a>(words: &'a [&'a str]) -> Option<(i64, &'a [&'a str])> {
    let (first, mut rest) = words.split_first()?;
    match *first {
        "noon" => return Some((720, rest)),
        "midnight" => return Some((0, rest)),
        _ => {}
    }
    let (digits, mut half) = first.split_at(
        first
            .find(|c: char| c.is_alphabetic())
            .unwrap_or(first.len()),
    );
    if half.is_empty() && matches!(rest.first(), Some(&("am" | "pm"))) {
        half = rest[0];
        rest = &rest[1..];
    }
    let (hour, minute) = digits.split_once(':').unwrap_or((digits, "00"));
    let number = |text: &str| {
        let fits = (1..=2).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        fits.then(|| text.parse::<i64>().ok())?
    };
    let (hour, minutes) = (
        number(hour)?,
        number(minute).filter(|m| *m < 60 && minute.len() == 2)?,
    );
    let hour = match half {
        "am" if (1..=12).contains(&hour) => hour % 12,
        "pm" if (1..=12).contains(&hour) => hour % 12 + 12,
        "" if digits.contains(':') && hour < 24 => hour,
        _ => return None,
    };
    Some((hour * 60 + minutes, rest))
}

/// The moment when a clock in that place shows this time today.
fn moment(clock: &dyn Clock, place: Place, minutes: i64) -> Option<i64> {
    let now = clock.now();
    let shown = day_at(now, place.offset(clock, now)?)? * 86_400 + minutes * 60;
    [shown - 86_400, shown + 86_400].iter().find_map(|&near| {
        let offset = place.offset(clock, near)?;
        let utc = shown - i64::from(offset) * 60;
        (place.offset(clock, utc)? == offset).then_some(utc)
    })
}
