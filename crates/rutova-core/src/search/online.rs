//! Questions that need the internet:

use super::calc::{whole_and_parts, with_commas};
use crate::Json;
use std::collections::BTreeMap;

const MONEY: &[(&str, &str)] = &[
    ("USD", "$ us$ dollar dollars buck bucks"),
    ("EUR", "€ euro euros"),
    ("GBP", "£ pound pounds sterling quid"),
    ("SAR", "﷼ riyal riyals saudi-riyal saudi-riyals"),
    ("AED", "dirham dirhams"),
    ("QAR", "qatari-riyal qatari-riyals"),
    ("KWD", "dinar dinars kuwaiti-dinar kuwaiti-dinars"),
    ("BHD", "bahraini-dinar bahraini-dinars"),
    ("OMR", "omani-rial omani-rials"),
    ("JOD", "jordanian-dinar jordanian-dinars"),
    ("EGP", "egyptian-pound egyptian-pounds"),
    ("LBP", "lebanese-pound lebanese-pounds"),
    ("IQD", "iraqi-dinar iraqi-dinars"),
    ("MAD", "moroccan-dirham moroccan-dirhams"),
    ("TND", "tunisian-dinar tunisian-dinars"),
    ("DZD", "algerian-dinar algerian-dinars"),
    ("YER", "yemeni-rial yemeni-rials"),
    ("MYR", "ringgit ringgits"),
    ("SGD", "s$ singapore-dollar singapore-dollars"),
    ("IDR", "rupiah rupiahs"),
    ("THB", "฿ baht"),
    ("PHP", "₱ peso pesos philippine-peso philippine-pesos"),
    ("VND", "₫ dong"),
    ("INR", "₹ rupee rupees indian-rupee indian-rupees"),
    ("PKR", "pakistani-rupee pakistani-rupees"),
    ("BDT", "taka"),
    ("LKR", "sri-lankan-rupee sri-lankan-rupees"),
    ("NPR", "nepalese-rupee nepalese-rupees"),
    ("JPY", "¥ yen"),
    ("CNY", "yuan renminbi rmb"),
    ("KRW", "₩ won"),
    ("HKD", "hk$ hong-kong-dollar hong-kong-dollars"),
    ("TWD", "nt$ taiwan-dollar taiwan-dollars"),
    ("AUD", "a$ australian-dollar australian-dollars"),
    ("NZD", "nz$ new-zealand-dollar new-zealand-dollars"),
    ("CAD", "c$ canadian-dollar canadian-dollars"),
    ("CHF", "franc francs swiss-franc swiss-francs"),
    ("SEK", "swedish-krona swedish-kronor"),
    ("NOK", "norwegian-krone norwegian-kroner"),
    ("DKK", "danish-krone danish-kroner"),
    ("ISK", ""),
    ("PLN", "zloty zlotys"),
    ("CZK", "koruna"),
    ("HUF", "forint forints"),
    ("RON", "leu lei"),
    ("BGN", "lev"),
    ("TRY", "₺ lira liras turkish-lira"),
    ("RUB", "₽ ruble rubles rouble roubles"),
    ("UAH", "₴ hryvnia"),
    ("GEL", "lari"),
    ("KZT", "tenge"),
    ("ILS", "₪ shekel shekels"),
    ("ZAR", "rand"),
    ("NGN", "₦ naira"),
    ("KES", "kenyan-shilling kenyan-shillings"),
    ("GHS", "cedi cedis"),
    ("ETB", "birr"),
    ("BRL", "r$ real reais"),
    ("MXN", "mexican-peso mexican-pesos"),
    ("ARS", "argentine-peso argentine-pesos"),
    ("CLP", "chilean-peso chilean-pesos"),
    ("COP", "colombian-peso colombian-pesos"),
    ("PEN", "sol soles"),
    ("TTD", "tt$"),
    ("BTC", "₿ bitcoin bitcoins"),
    ("ETH", "ether ethereum"),
    ("SOL", "solana"),
    ("XRP", "ripple"),
    ("DOGE", "dogecoin"),
    ("ADA", "cardano"),
    ("LTC", "litecoin"),
    ("USDT", "tether"),
];

pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("ar", "Arabic"),
    ("ms", "Malay"),
    ("bn", "Bengali"),
    ("bg", "Bulgarian"),
    ("zh-CN", "Chinese (Simplified)"),
    ("zh-TW", "Chinese (Traditional)"),
    ("hr", "Croatian"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("nl", "Dutch"),
    ("et", "Estonian"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("de", "German"),
    ("el", "Greek"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hu", "Hungarian"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("lv", "Latvian"),
    ("lt", "Lithuanian"),
    ("no", "Norwegian"),
    ("fa", "Persian"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sr", "Serbian"),
    ("sk", "Slovak"),
    ("es", "Spanish"),
    ("sv", "Swedish"),
    ("tl", "Tagalog"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("vi", "Vietnamese"),
];

pub const MOST_LETTERS: usize = 2_000;
const PIECE: usize = 480;

#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    Money { amount: f64, from: String, to: String },
    Weather(String),
    Share(String),
}

/// A question for the internet, when the text surely is one.
pub fn ask(text: &str, home: &str) -> Option<Ask> {
    if text.len() > 120 {
        return None;
    }
    let lower = text.trim().trim_end_matches(['?', '=', ' ']).to_lowercase();
    let mut words: Vec<&str> = lower.split_whitespace().collect();
    for start in [["what", "is", "the"].as_slice(), &["what", "is"], &["what's", "the"], &["what's"], &["how", "much", "is"]] {
        if words.len() > start.len() && words.starts_with(start) {
            words.drain(..start.len());
            break;
        }
    }
    money(&words, home).or_else(|| weather(&words)).or_else(|| share(&words))
}

fn money(words: &[&str], home: &str) -> Option<Ask> {
    let middle = words.iter().rposition(|word| matches!(*word, "in" | "to" | "into" | "as" | "="));
    let (left, right) = match middle {
        Some(at) if at > 0 => (&words[..at], &words[at + 1..]),
        _ => (words, [].as_slice()),
    };
    let (amount, from) = sum(left)?;
    let to = if middle.is_none() {
        let (_, home) = (amount?, home);
        if home == from { if from == "USD" { "EUR" } else { "USD" } } else { home }.to_string()
    } else {
        code(&right.join("-"))?.to_string()
    };
    (from != to).then(|| Ask::Money { amount: amount.unwrap_or(1.0), from: from.to_string(), to })
}

/// "100 usd", "$100", "2.5k euros" or only "usd".
fn sum(words: &[&str]) -> Option<(Option<f64>, &'static str)> {
    let text = words.join("-");
    let split = |text: &str| -> Option<(f64, usize)> {
        let end = text.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ','))).unwrap_or(text.len());
        let digits = text[..end].replace(',', "");
        if digits.is_empty() || !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
            return None;
        }
        let amount: f64 = digits.parse().ok()?;
        let rest = &text[end..];
        let (times, more) = match rest.chars().next() {
            Some('k') if rest[1..].is_empty() || rest[1..].starts_with('-') => (1e3, 1),
            Some('m') if rest[1..].is_empty() || rest[1..].starts_with('-') => (1e6, 1),
            _ => (1.0, 0),
        };
        Some((amount * times, end + more))
    };
    if let Some((amount, end)) = split(&text) {
        return Some((Some(amount), code(text[end..].trim_start_matches('-'))?));
    }
    if let Some(at) = text.find(|c: char| c.is_ascii_digit()) {
        let (amount, end) = split(&text[at..])?;
        return (at + end == text.len()).then_some(())
            .and_then(|()| Some((Some(amount), code(text[..at].trim_end_matches('-'))?)));
    }
    Some((None, code(&text)?))
}

fn code(name: &str) -> Option<&'static str> {
    let known = MONEY.iter().find(|money| money.0.eq_ignore_ascii_case(name));
    known.or_else(|| MONEY.iter().find(|money| money.1.split(' ').any(|word| !word.is_empty() && word == name))).map(|money| money.0)
}

fn weather(words: &[&str]) -> Option<Ask> {
    const NAMES: [&str; 3] = ["weather", "forecast", "temperature"];
    let place = match words {
        [name, "in" | "for" | "at", place @ ..] if NAMES.contains(name) => place,
        [name, place @ ..] if NAMES.contains(name) => place,
        [place @ .., name] if NAMES.contains(name) => place,
        _ => return None,
    };
    let place = match place {
        ["weather" | "forecast", ..] | [] => return None,
        ["here" | "now" | "today" | "outside"] => String::new(),
        place => place.join(" "),
    };
    (place.is_empty() || place.chars().count() > 2 && place.chars().any(char::is_alphabetic) && !place.contains("setting"))
        .then_some(Ask::Weather(place))
}

fn share(words: &[&str]) -> Option<Ask> {
    let name = match words {
        ["stock" | "share" | "shares", "price", "of", name] | ["price", "of", name, "stock" | "shares"] => name,
        ["stock" | "share" | "shares", name] | [name, "stock" | "share" | "shares"] => name,
        [name, "stock" | "share", "price"] => name,
        _ => return None,
    };
    let fine = name.len() <= 10
        && name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '^')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '^'));
    (fine && !matches!(*name, "price" | "market" | "photos")).then(|| Ask::Share(name.to_uppercase()))
}

/// "translate good morning to arabic":
pub fn translate(text: &str) -> Option<(String, Option<&'static str>)> {
    let text = text.trim();
    let start = text.get(..10).filter(|start| start.eq_ignore_ascii_case("translate "))?;
    let rest = text[start.len()..].trim();
    if rest.is_empty() {
        return None;
    }
    let lower = rest.to_lowercase();
    if lower.len() == rest.len() {
        for middle in [" to ", " into ", " in "] {
            if let Some(at) = lower.rfind(middle) {
                let name = lower[at + middle.len()..].trim();
                let known = LANGUAGES.iter().find(|language| {
                    language.1.to_lowercase() == name || (name == "chinese" && language.0 == "zh-CN")
                });
                if let Some(language) = known {
                    return Some((rest[..at].trim().to_string(), Some(language.0)));
                }
            }
        }
    }
    Some((rest.to_string(), None))
}

pub fn language(code: &str) -> &'static str {
    let short = code.split('-').next().unwrap_or(code);
    let known = LANGUAGES.iter().find(|language| language.0.eq_ignore_ascii_case(code));
    known.or_else(|| LANGUAGES.iter().find(|language| language.0 == short)).map_or("", |language| language.1)
}

/// How much of each money one dollar buys.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rates {
    of: BTreeMap<String, f64>,
    pub day: String,
}

impl Rates {
    pub fn parse(value: &Json) -> Option<Self> {
        let mut out = Rates::default();
        for row in value.as_array()? {
            let (Some(name), Some(rate)) = (row.str_field("quote"), row.num_field("rate")) else {
                continue;
            };
            if rate > 0.0 && rate.is_finite() {
                out.of.insert(name.to_string(), rate);
                let day = row.str_field("date").unwrap_or_default();
                if day.len() == 10 && day > out.day.as_str() {
                    out.day = day.to_string();
                }
            }
        }
        out.of.insert("USD".into(), 1.0);
        (out.of.len() > 10).then_some(out)
    }

    /// In the form of the service, so that `parse` reads it again.
    pub fn json(&self) -> Json {
        let mut list = Json::array();
        for (name, rate) in &self.of {
            let mut row = Json::object();
            row.set("quote", name.as_str());
            row.set("rate", *rate);
            row.set("date", self.day.as_str());
            list.push(row);
        }
        list
    }

    /// The sum in the other money:
    pub fn change(&self, amount: f64, from: &str, to: &str) -> Option<(String, String)> {
        let value = amount / self.of.get(from)? * self.of.get(to)?;
        let text = money_text(value)?;
        Some((with_commas(&text), text))
    }
}

/// Two decimals, or as many as a small sum needs.
fn money_text(value: f64) -> Option<String> {
    if !value.is_finite() || value.abs() >= 1e15 {
        return None;
    }
    let size = value.abs();
    if size >= 1.0 || size == 0.0 {
        let text = format!("{value:.2}");
        return Some(text.strip_suffix(".00").map(String::from).unwrap_or(text));
    }
    let lead = -size.log10().floor() as usize;
    let text = format!("{value:.*}", (lead + 3).min(12));
    Some(text.trim_end_matches('0').trim_end_matches('.').to_string())
}

/// "100 USD", as it stands on the left of the card.
pub fn amount(value: f64, code: &str) -> String {
    let text = whole_and_parts(value).unwrap_or_else(|| value.to_string());
    format!("{} {code}", with_commas(&text))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub date: String,
    pub code: i32,
    pub high: f64,
    pub low: f64,
    pub rain: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    pub place: String,
    pub now: f64,
    pub feels: f64,
    pub code: i32,
    pub night: bool,
    pub humidity: f64,
    pub wind: f64,
    pub days: Vec<Day>,
}

/// A place the weather service knows.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// The first place in the answer to a name.
pub fn spot(value: &Json) -> Option<Spot> {
    let first = value.array_field("results")?.first()?;
    let (name, country) = (first.str_field("name")?, first.str_field("country").unwrap_or_default());
    let name = if country.is_empty() || country == name { name.to_string() } else { format!("{name}, {country}") };
    Some(Spot { name, latitude: first.num_field("latitude")?, longitude: first.num_field("longitude")? })
}

/// The place that belongs to this PC's internet address.
pub fn here(value: &Json) -> Option<Spot> {
    let number = |key: &str| value.num_field(key).or_else(|| value.str_field(key)?.parse().ok());
    let name = value.str_field("city").filter(|city| !city.is_empty()).unwrap_or("Here");
    Some(Spot { name: name.into(), latitude: number("latitude")?, longitude: number("longitude")? })
}

impl Weather {
    pub fn parse(value: &Json, place: &str) -> Option<Self> {
        let now = value.get("current")?;
        let days = value.get("daily")?;
        let row = |key: &str| days.array_field(key).map_or([].as_slice(), Vec::as_slice);
        let (codes, highs, lows, rains) = (
            row("weather_code"),
            row("temperature_2m_max"),
            row("temperature_2m_min"),
            row("precipitation_probability_max"),
        );
        let list = row("time").iter().enumerate().filter_map(|(at, day)| {
            Some(Day {
                date: day.as_str()?.to_string(),
                code: codes.get(at)?.as_f64()? as i32,
                high: highs.get(at)?.as_f64()?,
                low: lows.get(at)?.as_f64()?,
                rain: rains.get(at).and_then(Json::as_f64),
            })
        });
        Some(Weather {
            place: place.to_string(),
            now: now.num_field("temperature_2m")?,
            feels: now.num_field("apparent_temperature").or_else(|| now.num_field("temperature_2m"))?,
            code: now.num_field("weather_code")? as i32,
            night: now.num_field("is_day") == Some(0.0),
            humidity: now.num_field("relative_humidity_2m").unwrap_or(0.0),
            wind: now.num_field("wind_speed_10m").unwrap_or(0.0),
            days: list.take(6).collect(),
        })
    }
}

/// "31°"
pub fn degrees(celsius: f64, fahrenheit: bool) -> String {
    let value = if fahrenheit { celsius * 9.0 / 5.0 + 32.0 } else { celsius };
    format!("{}°", value.round() as i64)
}

/// The sky in words, and as an emoji.
pub fn sky(code: i32, night: bool) -> (&'static str, &'static str) {
    match code {
        0 if night => ("Clear", "🌙"),
        0 => ("Sunny", "☀️"),
        1 if night => ("Mostly clear", "🌙"),
        1 => ("Mostly sunny", "🌤️"),
        2 => ("Partly cloudy", if night { "☁️" } else { "⛅" }),
        3 => ("Cloudy", "☁️"),
        45 | 48 => ("Fog", "🌫️"),
        51..=57 => ("Drizzle", "🌦️"),
        61..=67 => ("Rain", "🌧️"),
        71..=77 => ("Snow", "🌨️"),
        80..=82 => ("Showers", "🌧️"),
        85 | 86 => ("Snow showers", "🌨️"),
        95..=99 => ("Thunderstorm", "⛈️"),
        _ => ("Unknown", "🌡️"),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    pub name: String,
    pub price: f64,
    pub money: String,
    pub change: Option<f64>,
}

impl Share {
    pub fn parse(value: &Json) -> Option<Self> {
        let meta = value.get("chart")?.array_field("result")?.first()?.get("meta")?;
        let price = meta.num_field("regularMarketPrice")?;
        let before = meta.num_field("chartPreviousClose").or_else(|| meta.num_field("previousClose"));
        let name = meta.str_field("shortName").or_else(|| meta.str_field("longName")).or_else(|| meta.str_field("symbol"))?;
        Some(Share {
            name: name.to_string(),
            price,
            money: meta.str_field("currency").unwrap_or_default().to_string(),
            change: before.filter(|before| *before > 0.0).map(|before| (price / before - 1.0) * 100.0),
        })
    }

    pub fn text(&self) -> String {
        let price = money_text(self.price).map(|text| with_commas(&text)).unwrap_or_default();
        let change = self.change.map(|change| format!("  {change:+.1}%")).unwrap_or_default();
        format!("{price} {}{change}", self.money)
    }

    pub fn copy(&self) -> String {
        format!("{} {}", money_text(self.price).unwrap_or_default(), self.money)
    }
}

/// Cuts a text into pieces the service takes, after sentences or words where it can.
pub fn pieces(text: &str) -> Vec<String> {
    let end = text.char_indices().nth(MOST_LETTERS).map_or(text.len(), |cut| cut.0);
    let mut rest = text[..end].trim();
    let mut out = Vec::new();
    while !rest.is_empty() {
        if rest.len() <= PIECE {
            out.push(rest.to_string());
            break;
        }
        let mut most = PIECE;
        while !rest.is_char_boundary(most) {
            most -= 1;
        }
        let part = &rest[..most];
        let sentence = part.char_indices().rfind(|(_, c)| matches!(c, '.' | '!' | '?' | '\n' | '؟' | '。')).map(|(at, c)| at + c.len_utf8());
        let word = part.rfind(' ').map(|at| at + 1);
        let cut = sentence.filter(|at| *at > PIECE / 3).or(word).filter(|at| *at > 0).unwrap_or(most);
        out.push(rest[..cut].trim().to_string());
        rest = rest[cut..].trim_start();
    }
    out
}

/// The translation, and the language that was found when it was to be detected.
pub fn translated(value: &Json) -> Result<(String, Option<String>), &'static str> {
    const LATER: &str = "The free translations for today are used up. Try again tomorrow.";
    const ODD: &str = "This could not be translated.";
    let data = value.get("responseData").ok_or(ODD)?;
    let status = value.num_field("responseStatus").or_else(|| value.str_field("responseStatus")?.parse().ok());
    if value.bool_field("quotaFinished") == Some(true) || status == Some(429.0) {
        return Err(LATER);
    }
    let text = data.str_field("translatedText").unwrap_or_default();
    if text.starts_with("MYMEMORY WARNING") {
        return Err(LATER);
    }
    if status != Some(200.0) || text.is_empty() {
        return Err(ODD);
    }
    Ok((plain(text), data.str_field("detectedLanguage").map(String::from)))
}

/// Some translations come with signs written as in a web page.
fn plain(text: &str) -> String {
    let mut text = text.to_string();
    for (name, sign) in [("&#39;", "'"), ("&quot;", "\""), ("&lt;", "<"), ("&gt;", ">"), ("&#10;", "\n"), ("&amp;", "&")] {
        text = text.replace(name, sign);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn money_of(text: &str) -> Option<(f64, String, String)> {
        match ask(text, "SAR") {
            Some(Ask::Money { amount, from, to }) => Some((amount, from, to)),
            _ => None,
        }
    }

    #[test]
    fn money_is_understood_the_way_people_write_it() {
        let is = |text: &str, amount: f64, from: &str, to: &str| {
            assert_eq!(money_of(text), Some((amount, from.into(), to.into())), "{text}");
        };
        is("100 usd in sar", 100.0, "USD", "SAR");
        is("$100 to eur", 100.0, "USD", "EUR");
        is("€ 50 in egp", 50.0, "EUR", "EGP");
        is("100usd", 100.0, "USD", "SAR");
        is("1,250.50 euros to dollars", 1250.5, "EUR", "USD");
        is("what is 5k yen in gbp?", 5000.0, "JPY", "GBP");
        is("5 krw in usd", 5.0, "KRW", "USD");
        is("5000 krw", 5000.0, "KRW", "SAR");
        is("usd to sar", 1.0, "USD", "SAR");
        is("10 canadian dollars in euro", 10.0, "CAD", "EUR");
        is("0.5 btc", 0.5, "BTC", "SAR");
        is("20 sar", 20.0, "SAR", "USD");
        is("2m idr in myr", 2e6, "IDR", "MYR");
        is("eur 30 in usd", 30.0, "EUR", "USD");
    }

    #[test]
    fn other_texts_are_not_money() {
        for text in ["usd", "try", "all", "100", "100 cats", "sol", "to usd", "in", "100 usd in cats", "5 usd to usd", "word in word", "€", "1.2.3 usd", ""] {
            assert_eq!(money_of(text), None, "{text}");
        }
    }

    #[test]
    fn weather_and_shares_are_understood() {
        let place = |text: &str| match ask(text, "USD") {
            Some(Ask::Weather(place)) => Some(place),
            _ => None,
        };
        assert_eq!(place("Weather in Kuala Lumpur"), Some("kuala lumpur".into()));
        assert_eq!(place("jeddah weather"), Some("jeddah".into()));
        assert_eq!(place("what's the weather in paris?"), Some("paris".into()));
        assert_eq!(place("forecast here"), Some(String::new()));
        for text in ["weather", "weather in", "weather i", "wea", "weather settings"] {
            assert_eq!(place(text), None, "{text}");
        }
        assert_eq!(ask("aapl stock", "USD"), Some(Ask::Share("AAPL".into())));
        assert_eq!(ask("stock price of brk-b", "USD"), Some(Ask::Share("BRK-B".into())));
        for text in ["stock", "stock photos", "stock market", "share this file", "stock a/b"] {
            assert_eq!(ask(text, "USD"), None, "{text}");
        }
    }

    #[test]
    fn a_text_to_translate_is_found_with_its_language() {
        assert_eq!(translate("translate good morning to Arabic"), Some(("good morning".into(), Some("ar"))));
        assert_eq!(translate("Translate where to go"), Some(("where to go".into(), None)));
        assert_eq!(translate("translate i go to school in german"), Some(("i go to school".into(), Some("de"))));
        assert_eq!(translate("translate"), None);
        assert_eq!(translate("translate صباح الخير to english"), Some(("صباح الخير".into(), Some("en"))));
        assert_eq!(translate("ترجم هذا النص الى"), None);
        assert_eq!((language("zh-CN"), language("en-GB"), language("xx")), ("Chinese (Simplified)", "English", ""));
    }

    fn rates() -> Rates {
        let mut rows: Vec<String> = ["AED", "EUR", "GBP", "SAR", "EGP", "BTC", "JPY", "KWD", "QAR", "MYR", "INR"]
            .iter()
            .zip([3.6725, 0.92, 0.79, 3.75, 53.884, 0.00001, 156.0, 0.31, 3.64, 4.16, 90.0])
            .map(|(name, rate)| format!("{{\"date\":\"2026-12-28\",\"base\":\"USD\",\"quote\":\"{name}\",\"rate\":{rate}}}"))
            .collect();
        rows.push("{\"quote\":\"BAD\",\"rate\":0}".into());
        Rates::parse(&Json::parse(&format!("[{}]", rows.join(","))).unwrap()).unwrap()
    }

    #[test]
    fn money_is_changed_through_the_dollar() {
        let rates = rates();
        assert_eq!(rates.day, "2026-12-28");
        assert_eq!(Rates::parse(&Json::parse(&rates.json().dump()).unwrap()), Some(rates.clone()));
        assert_eq!(rates.change(100.0, "USD", "SAR"), Some(("375".into(), "375".into())));
        assert_eq!(rates.change(1.0, "BTC", "USD"), Some(("100,000".into(), "100000".into())));
        assert_eq!(rates.change(10.0, "SAR", "BTC"), Some(("0.00002667".into(), "0.00002667".into())));
        assert_eq!(rates.change(7.5, "EUR", "GBP"), Some(("6.44".into(), "6.44".into())));
        assert_eq!(rates.change(1.0, "BAD", "USD"), None);
        assert_eq!(amount(1250.5, "EUR"), "1,250.5 EUR");
        assert_eq!(Rates::parse(&Json::parse("{\"error\":1}").unwrap()), None);
    }

    #[test]
    fn the_weather_is_read() {
        let text = r#"{"current":{"temperature_2m":10.6,"apparent_temperature":8.9,"relative_humidity_2m":81,"weather_code":3,"wind_speed_10m":12.4,"is_day":0},
            "daily":{"time":["2026-12-28","2026-12-29"],"weather_code":[3,61],"temperature_2m_max":[11.2,9.0],"temperature_2m_min":[6.1,-0.4],"precipitation_probability_max":[5,null]}}"#;
        let weather = Weather::parse(&Json::parse(text).unwrap(), "Paris, France").unwrap();
        assert_eq!((weather.days.len(), weather.night, weather.code), (2, true, 3));
        assert_eq!((weather.days[1].rain, weather.days[0].rain), (None, Some(5.0)));
        assert_eq!((degrees(weather.now, false), degrees(-0.4, false), degrees(0.0, true)), ("11°".into(), "0°".into(), "32°".into()));
        assert!(Weather::parse(&Json::parse("{\"error\":true}").unwrap(), "").is_none());
        let found = Json::parse(r#"{"results":[{"name":"Paris","country":"France","latitude":48.8,"longitude":2.3}]}"#).unwrap();
        assert_eq!(spot(&found).unwrap().name, "Paris, France");
        let near = Json::parse(r#"{"city":"Riyadh","latitude":"24.7","longitude":"46.7"}"#).unwrap();
        assert_eq!(here(&near).unwrap().latitude, 24.7);
        assert!((0..100).all(|code| !sky(code, code % 2 == 0).0.is_empty()));
    }

    #[test]
    fn a_share_is_read() {
        let text = r#"{"chart":{"result":[{"meta":{"currency":"USD","symbol":"AAPL","shortName":"Apple Inc.","regularMarketPrice":1212.5,"chartPreviousClose":1250.0}}]}}"#;
        let share = Share::parse(&Json::parse(text).unwrap()).unwrap();
        assert_eq!((share.text().as_str(), share.copy().as_str()), ("1,212.50 USD  -3.0%", "1212.50 USD"));
        assert!(Share::parse(&Json::parse(r#"{"chart":{"result":null}}"#).unwrap()).is_none());
    }

    #[test]
    fn long_texts_are_cut_where_it_does_not_hurt() {
        let text = "This is a sentence of some length. ".repeat(40);
        let parts = pieces(&text);
        assert!(parts.len() > 2 && parts.iter().all(|part| part.len() <= PIECE && part.ends_with('.')));
        assert_eq!(parts.join(" "), text.trim());
        let arabic = "كلمة ".repeat(900);
        let parts = pieces(&arabic);
        assert!(parts.iter().all(|part| part.len() <= PIECE && !part.is_empty()));
        assert!(pieces(&"x".repeat(5_000)).iter().map(String::len).sum::<usize>() == MOST_LETTERS);
        assert!(pieces("  ").is_empty());
    }

    #[test]
    fn a_translation_or_its_problem_is_read() {
        let read = |text: &str| translated(&Json::parse(text).unwrap());
        assert_eq!(
            read(r#"{"responseData":{"translatedText":"It&#39;s good","detectedLanguage":"de"},"quotaFinished":false,"responseStatus":200}"#),
            Ok(("It's good".into(), Some("de".into())))
        );
        assert!(read(r#"{"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL"},"responseStatus":"429"}"#).unwrap_err().contains("tomorrow"));
        assert!(read(r#"{"responseData":{"translatedText":"INVALID LANGUAGE PAIR"},"responseStatus":"403"}"#).is_err());
        assert!(read("{}").is_err());
    }
}
