//! What placeholders are filled with:

use rutova_core::search::fill::{Stamp, World};
use rutova_core::search::shelf::Shelf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{
    GetDateFormatEx, GetTimeFormatEx, IsValidLocaleName, DATE_LONGDATE, TIME_NOSECONDS,
};
use windows::Win32::System::Time::FileTimeToSystemTime;

pub struct PcWorld<'a> {
    pub local: i64,
    pub copied: Vec<String>,
    pub shelf: &'a Shelf,
}

fn system(seconds: i64) -> Option<SYSTEMTIME> {
    let ticks = u64::try_from(seconds.checked_add(11_644_473_600)?).ok()?.checked_mul(10_000_000)?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut time = SYSTEMTIME::default();
    unsafe { FileTimeToSystemTime(&file, &mut time) }.ok()?;
    Some(time)
}

impl World for PcWorld<'_> {
    fn local_seconds(&self) -> i64 {
        self.local
    }

    fn written(&self, what: Stamp, local_seconds: i64, locale: Option<&str>) -> Option<String> {
        let time = system(local_seconds)?;
        let name = locale.map(rutova_win::strings::to_wide);
        if name.as_ref().is_some_and(|name| !unsafe { IsValidLocaleName(PCWSTR(name.as_ptr())) }.as_bool()) {
            return None;
        }
        let name = name.as_ref().map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr()));
        let mut text = [0u16; 160];
        let done = |length: i32, text: &[u16]| (length > 1).then(|| String::from_utf16_lossy(&text[..length as usize - 1]));
        let day = windows::core::w!("dddd");
        match what {
            Stamp::Date => {
                let length =
                    unsafe { GetDateFormatEx(name, DATE_LONGDATE, Some(&time), PCWSTR::null(), Some(&mut text), PCWSTR::null()) };
                done(length, &text)
            }
            Stamp::Day => {
                let length = unsafe {
                    GetDateFormatEx(name, Default::default(), Some(&time), day, Some(&mut text), PCWSTR::null())
                };
                done(length, &text)
            }
            Stamp::Time => {
                let length =
                    unsafe { GetTimeFormatEx(name, TIME_NOSECONDS, Some(&time), PCWSTR::null(), Some(&mut text)) };
                done(length, &text)
            }
            Stamp::DateTime => {
                let date = self.written(Stamp::Date, local_seconds, locale)?;
                Some(format!("{date} {}", self.written(Stamp::Time, local_seconds, locale)?))
            }
        }
    }

    fn copied(&self, back: usize) -> Option<String> {
        self.copied.get(back).cloned()
    }

    fn uuid(&self) -> String {
        let id = unsafe { windows::Win32::System::Com::CoCreateGuid() }.unwrap_or_default();
        format!("{id:?}").to_lowercase()
    }

    fn snippet(&self, name: &str) -> Option<String> {
        self.shelf.snippets.iter().find(|snippet| snippet.name == name).map(|snippet| snippet.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rutova_core::search::fill::{fill, Use};

    #[test]
    fn windows_writes_dates_and_numbers() {
        let shelf = Shelf::default();
        let world = PcWorld { local: 1_798_000_000, copied: vec!["new".into(), "old".into()], shelf: &shelf };
        let text = |template: &str| fill(template, &[], &world, Use::Snippet).text;
        assert_eq!(text("{clipboard}-{clipboard offset=1}"), "new-old");
        assert_eq!(text("{date format=\"yyyy-MM-dd\"}"), "2026-12-23");
        assert_eq!(text("{day locale=\"en-US\"}"), "Wednesday");
        assert_eq!(text("{day locale=\"fr-FR\"}"), "mercredi");
        assert!(text("{datetime}").len() > 8 && !text("{datetime}").contains('{'));
        let id = text("{uuid}");
        assert!(id.len() == 36 && id.matches('-').count() == 4, "{id}");
    }
}
