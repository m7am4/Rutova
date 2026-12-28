//! The time on this PC and in other places, from Windows' own time zones.

use rutova_core::search::calc::Clock;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    EnumDynamicTimeZoneInformation, FileTimeToSystemTime, SystemTimeToFileTime,
    SystemTimeToTzSpecificLocalTimeEx, DYNAMIC_TIME_ZONE_INFORMATION,
};

const START: i64 = 11_644_473_600;

#[derive(Default)]
pub struct PcClock {
    zones: RefCell<HashMap<String, Option<DYNAMIC_TIME_ZONE_INFORMATION>>>,
}

fn system(utc: i64) -> Option<SYSTEMTIME> {
    let ticks = u64::try_from(utc.checked_add(START)?).ok()?.checked_mul(10_000_000)?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut time = SYSTEMTIME::default();
    unsafe { FileTimeToSystemTime(&file, &mut time) }.ok()?;
    Some(time)
}

fn unix(time: &SYSTEMTIME) -> Option<i64> {
    let mut file = FILETIME::default();
    unsafe { SystemTimeToFileTime(time, &mut file) }.ok()?;
    let ticks = (u64::from(file.dwHighDateTime) << 32) | u64::from(file.dwLowDateTime);
    Some((ticks / 10_000_000) as i64 - START)
}

fn offset(zone: Option<&DYNAMIC_TIME_ZONE_INFORMATION>, utc: i64) -> Option<i32> {
    let time = system(utc)?;
    let mut local = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTimeEx(zone.map(|z| z as *const _), &time, &mut local) }.ok()?;
    Some(((unix(&local)? - utc) / 60) as i32)
}

fn find(name: &str) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    let wanted: Vec<u16> = name.encode_utf16().collect();
    for index in 0..1_000 {
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        if unsafe { EnumDynamicTimeZoneInformation(index, &mut zone) } != 0 {
            return None;
        }
        let key = zone.TimeZoneKeyName;
        let end = key.iter().position(|unit| *unit == 0).unwrap_or(key.len());
        if key[..end] == wanted[..] {
            return Some(zone);
        }
    }
    None
}

impl Clock for PcClock {
    fn now(&self) -> i64 {
        crate::window::now_ms() / 1000
    }

    fn local_offset(&self, utc: i64) -> i32 {
        offset(None, utc).unwrap_or(0)
    }

    fn zone_offset(&self, windows_zone: &str, utc: i64) -> Option<i32> {
        let mut zones = self.zones.borrow_mut();
        let zone = zones.entry(windows_zone.into()).or_insert_with(|| find(windows_zone));
        offset(Some(zone.as_ref()?), utc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_follow_their_summer_time() {
        let clock = PcClock::default();
        let (winter, summer) = (1_798_000_000, 1_783_000_000);
        assert_eq!(clock.zone_offset("Tokyo Standard Time", winter), Some(540));
        assert_eq!(clock.zone_offset("GMT Standard Time", winter), Some(0));
        assert_eq!(clock.zone_offset("GMT Standard Time", summer), Some(60));
        assert_eq!(clock.zone_offset("Nowhere Standard Time", winter), None);
        assert_eq!(clock.zone_offset("Tokyo Standard Time", i64::MAX), None);
        assert!(clock.local_offset(winter).abs() <= 14 * 60);
    }
}
