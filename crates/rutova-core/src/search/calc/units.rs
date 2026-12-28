//! Units, all worked out from fixed factors.

use super::{maths, plain_number, split_target, with_commas, Precision, Reply};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Length,
    Weight,
    Temperature,
    Area,
    Volume,
    Speed,
    Time,
    Data,
}
use Kind::*;

struct Unit {
    kind: Kind,
    factor: f64,
    symbol: &'static str,
    names: &'static str,
}

const fn unit(kind: Kind, factor: f64, symbol: &'static str, names: &'static str) -> Unit {
    Unit {
        kind,
        factor,
        symbol,
        names,
    }
}

const UNITS: &[Unit] = &[
    unit(
        Length,
        1e-9,
        "nm",
        "nm|nanometre|nanometres|nanometer|nanometers",
    ),
    unit(
        Length,
        1e-6,
        "µm",
        "um|µm|μm|micron|microns|micrometre|micrometres|micrometer|micrometers",
    ),
    unit(
        Length,
        0.001,
        "mm",
        "mm|millimetre|millimetres|millimeter|millimeters",
    ),
    unit(
        Length,
        0.01,
        "cm",
        "cm|centimetre|centimetres|centimeter|centimeters",
    ),
    unit(Length, 1.0, "m", "m|metre|metres|meter|meters"),
    unit(
        Length,
        1000.0,
        "km",
        "km|kms|kilometre|kilometres|kilometer|kilometers",
    ),
    unit(Length, 0.0254, "in", "in|inch|inches"),
    unit(Length, 0.3048, "ft", "ft|foot|feet"),
    unit(Length, 0.9144, "yd", "yd|yds|yard|yards"),
    unit(Length, 1609.344, "mi", "mi|mile|miles"),
    unit(Length, 1852.0, "nmi", "nmi|nautical mile|nautical miles"),
    unit(Weight, 1e-6, "mg", "mg|milligram|milligrams"),
    unit(Weight, 0.001, "g", "g|gram|grams|gramme|grammes"),
    unit(Weight, 1.0, "kg", "kg|kgs|kilo|kilos|kilogram|kilograms"),
    unit(Weight, 1000.0, "t", "t|tonne|tonnes|metric ton|metric tons"),
    unit(Weight, 0.028349523125, "oz", "oz|ounce|ounces"),
    unit(Weight, 0.45359237, "lb", "lb|lbs|pound|pounds"),
    unit(Weight, 6.35029318, "st", "st|stone|stones"),
    unit(
        Weight,
        907.18474,
        "short tons",
        "short ton|short tons|us ton|us tons",
    ),
    unit(
        Weight,
        1016.0469088,
        "long tons",
        "long ton|long tons|uk ton|uk tons",
    ),
    unit(
        Temperature,
        1.0,
        "°C",
        "c|°c|celsius|degrees c|degrees celsius",
    ),
    unit(
        Temperature,
        1.0,
        "°F",
        "f|°f|fahrenheit|degrees f|degrees fahrenheit",
    ),
    unit(Temperature, 1.0, "K", "k|kelvin"),
    unit(
        Area,
        1e-6,
        "mm²",
        "mm2|mm²|mm^2|sq mm|square millimetres|square millimeters",
    ),
    unit(
        Area,
        1e-4,
        "cm²",
        "cm2|cm²|cm^2|sq cm|square centimetres|square centimeters",
    ),
    unit(
        Area,
        1.0,
        "m²",
        "m2|m²|m^2|sqm|sq m|square metre|square metres|square meter|square meters",
    ),
    unit(
        Area,
        1e6,
        "km²",
        "km2|km²|km^2|sq km|square kilometres|square kilometers",
    ),
    unit(Area, 1e4, "ha", "ha|hectare|hectares"),
    unit(
        Area,
        0.00064516,
        "in²",
        "in2|in²|in^2|sq in|square inch|square inches",
    ),
    unit(
        Area,
        0.09290304,
        "ft²",
        "ft2|ft²|ft^2|sqft|sq ft|square foot|square feet",
    ),
    unit(
        Area,
        0.83612736,
        "yd²",
        "yd2|yd²|yd^2|sq yd|square yard|square yards",
    ),
    unit(Area, 4046.8564224, "acres", "ac|acre|acres"),
    unit(
        Area,
        2_589_988.110336,
        "mi²",
        "mi2|mi²|mi^2|sq mi|square mile|square miles",
    ),
    unit(
        Volume,
        0.001,
        "mL",
        "ml|millilitre|millilitres|milliliter|milliliters|cc|cm3|cm³|cm^3",
    ),
    unit(
        Volume,
        0.01,
        "cL",
        "cl|centilitre|centilitres|centiliter|centiliters",
    ),
    unit(Volume, 1.0, "L", "l|litre|litres|liter|liters"),
    unit(
        Volume,
        1000.0,
        "m³",
        "m3|m³|m^3|cubic metre|cubic metres|cubic meter|cubic meters",
    ),
    unit(
        Volume,
        0.016387064,
        "in³",
        "in3|in³|in^3|cu in|cubic inch|cubic inches",
    ),
    unit(
        Volume,
        28.316846592,
        "ft³",
        "ft3|ft³|ft^3|cu ft|cubic foot|cubic feet",
    ),
    unit(Volume, 0.00492892159375, "tsp", "tsp|teaspoon|teaspoons"),
    unit(
        Volume,
        0.01478676478125,
        "tbsp",
        "tbsp|tablespoon|tablespoons",
    ),
    unit(
        Volume,
        0.0295735295625,
        "fl oz",
        "fl oz|floz|fluid ounce|fluid ounces",
    ),
    unit(Volume, 0.2365882365, "cups", "cup|cups"),
    unit(
        Volume,
        0.473176473,
        "US pt",
        "pt|pint|pints|us pint|us pints",
    ),
    unit(
        Volume,
        0.946352946,
        "US qt",
        "qt|quart|quarts|us quart|us quarts",
    ),
    unit(
        Volume,
        3.785411784,
        "US gal",
        "gal|gallon|gallons|us gallon|us gallons",
    ),
    unit(
        Volume,
        0.56826125,
        "UK pt",
        "uk pint|uk pints|imperial pint|imperial pints",
    ),
    unit(
        Volume,
        4.54609,
        "UK gal",
        "uk gallon|uk gallons|imperial gallon|imperial gallons",
    ),
    unit(
        Speed,
        1.0,
        "m/s",
        "m/s|mps|metres per second|meters per second",
    ),
    unit(
        Speed,
        1.0 / 3.6,
        "km/h",
        "km/h|kmh|kph|kmph|kilometres per hour|kilometers per hour",
    ),
    unit(Speed, 0.44704, "mph", "mph|mi/h|miles per hour"),
    unit(Speed, 0.3048, "ft/s", "ft/s|fps|feet per second"),
    unit(Speed, 1852.0 / 3600.0, "kn", "kn|kt|kts|knot|knots"),
    unit(Time, 0.001, "ms", "ms|millisecond|milliseconds"),
    unit(Time, 1.0, "s", "s|sec|secs|second|seconds"),
    unit(Time, 60.0, "min", "min|mins|minute|minutes"),
    unit(Time, 3600.0, "h", "h|hr|hrs|hour|hours"),
    unit(Time, 86_400.0, "days", "d|day|days"),
    unit(Time, 604_800.0, "weeks", "wk|wks|week|weeks"),
    unit(Time, 31_536_000.0, "years", "yr|yrs|year|years"),
    unit(Data, 0.125, "bits", "bit|bits"),
    unit(Data, 125.0, "kbit", "kbit|kbits|kilobit|kilobits"),
    unit(Data, 125e3, "Mbit", "mbit|mbits|megabit|megabits"),
    unit(Data, 125e6, "Gbit", "gbit|gbits|gigabit|gigabits"),
    unit(Data, 1.0, "bytes", "b|byte|bytes"),
    unit(Data, 1e3, "KB", "kb|kilobyte|kilobytes"),
    unit(Data, 1e6, "MB", "mb|megabyte|megabytes"),
    unit(Data, 1e9, "GB", "gb|gigabyte|gigabytes"),
    unit(Data, 1e12, "TB", "tb|terabyte|terabytes"),
    unit(Data, 1e15, "PB", "pb|petabyte|petabytes"),
    unit(Data, 1024.0, "KiB", "kib|kibibyte|kibibytes"),
    unit(Data, 1_048_576.0, "MiB", "mib|mebibyte|mebibytes"),
    unit(Data, 1_073_741_824.0, "GiB", "gib|gibibyte|gibibytes"),
    unit(Data, 1_099_511_627_776.0, "TiB", "tib|tebibyte|tebibytes"),
];

fn find(name: &str) -> Option<&'static Unit> {
    UNITS
        .iter()
        .find(|unit| unit.names.split('|').any(|known| known == name))
}

/// "10ft in m".
pub(super) fn answer(text: &str) -> Option<Reply> {
    let words: Vec<&str> = text.split(' ').collect();
    let (left, right) = split_target(&words)?;
    let to = find(&right.join(" "))?;
    let left = left.join(" ");
    let (amount, from) = simple(&left).or_else(|| parts(&left))?;
    if from.kind != to.kind {
        return None;
    }
    let result = if to.kind == Temperature {
        temperature(amount, from.symbol, to.symbol)?
    } else {
        amount * from.factor / to.factor
    };
    let copy = plain_number(result, Precision::Measure)?;
    let space = |number: &str| format!("{number} {}", to.symbol);
    Some(Reply::new(space(&with_commas(&copy)), space(&copy)))
}

/// A number or a sum, then one unit.
fn simple(text: &str) -> Option<(f64, &'static Unit)> {
    text.char_indices().skip(1).find_map(|(i, _)| {
        let (amount, name) = text.split_at(i);
        let unit = find(name.trim_start())?;
        maths::value(amount).map(|amount| (amount, unit))
    })
}

/// "5 ft 10 in", "5'10"" or "1 h 30 min", added up in the first unit.
fn parts(text: &str) -> Option<(f64, &'static Unit)> {
    let text = text.replace('\'', " ft ").replace('"', " in ");
    let mut rest = text.trim();
    let mut total: Option<(f64, &'static Unit)> = None;
    while !rest.is_empty() {
        let number_end = rest.find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','))?;
        let (number, after) = rest.split_at(number_end);
        let amount = maths::value(number)?;
        let name_end = after
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(after.len());
        let (name, next) = after.split_at(name_end);
        let unit = find(name.trim())?;
        total = match total {
            None => Some((amount, unit)),
            Some((sum, first)) if first.kind == unit.kind && unit.factor < first.factor => {
                Some((sum + amount * unit.factor / first.factor, first))
            }
            Some(_) => return None,
        };
        rest = next;
    }
    total.filter(|(_, unit)| unit.kind != Temperature)
}

fn temperature(amount: f64, from: &str, to: &str) -> Option<f64> {
    let celsius = match from {
        "°F" => (amount - 32.0) * 5.0 / 9.0,
        "K" => amount - 273.15,
        _ => amount,
    };
    if celsius < -273.15 - 1e-9 {
        return None;
    }
    let result = match to {
        "°F" => celsius * 9.0 / 5.0 + 32.0,
        "K" => celsius + 273.15,
        _ => celsius,
    };
    Some(if result.abs() < 1e-9 { 0.0 } else { result })
}
