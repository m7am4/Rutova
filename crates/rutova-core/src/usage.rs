//! Which apps use most of the processor, memory and the like.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Usage {
    Cpu,
    Ram,
    Gpu,
    Net,
    Disk,
}

impl Usage {
    /// From the kind that a number on the taskbar carries.
    pub fn of(kind: u8) -> Option<Self> {
        use crate::taskbar_hud as hud;
        match kind {
            hud::ACCENT_CPU => Some(Self::Cpu),
            hud::ACCENT_RAM => Some(Self::Ram),
            hud::ACCENT_GPU => Some(Self::Gpu),
            hud::ACCENT_NET => Some(Self::Net),
            hud::ACCENT_SSD => Some(Self::Disk),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Cpu => "Processor",
            Self::Ram => "Memory",
            Self::Gpu => "Graphics",
            Self::Net => "Internet",
            Self::Disk => "Disk",
        }
    }

    pub fn nothing(self) -> &'static str {
        match self {
            Self::Net => "No app is connected",
            _ => "Nothing is using it right now",
        }
    }

    pub fn say(self, amount: f64) -> String {
        match self {
            Self::Cpu | Self::Gpu if amount < 0.95 => format!("{amount:.1}%"),
            Self::Cpu | Self::Gpu => format!("{amount:.0}%"),
            Self::Ram => size(amount),
            Self::Net if amount < 1.5 => "1 connection".into(),
            Self::Net => format!("{amount:.0} connections"),
            Self::Disk => format!("{}/s", size(amount)),
        }
    }

    /// Less than this is not worth a row.
    fn least(self) -> f64 {
        match self {
            Self::Cpu | Self::Gpu => 0.1,
            Self::Ram => 1024.0 * 1024.0,
            Self::Net => 1.0,
            Self::Disk => 1024.0,
        }
    }
}

pub fn size(bytes: f64) -> String {
    const STEP: f64 = 1024.0;
    match bytes {
        b if b >= STEP * STEP * STEP => format!("{:.1} GB", b / (STEP * STEP * STEP)),
        b if b >= STEP * STEP * 10.0 => format!("{:.0} MB", b / (STEP * STEP)),
        b if b >= STEP * STEP => format!("{:.1} MB", b / (STEP * STEP)),
        b => format!("{:.0} KB", b / STEP),
    }
}

/// Plain names for the parts of Windows that do a lot.
pub fn part_of_windows(program: &str) -> Option<&'static str> {
    Some(match program.to_ascii_lowercase().as_str() {
        "svchost.exe" => "Windows services",
        "system" | "ntoskrnl.exe" => "Windows",
        "registry" | "csrss.exe" | "wininit.exe" | "services.exe" | "lsass.exe" | "smss.exe" | "winlogon.exe" => "Windows system",
        "dwm.exe" => "Windows desktop",
        "memory compression" => "Compressed memory",
        "msmpeng.exe" | "mpdefendercoreservice.exe" | "nissrv.exe" => "Windows Security",
        "searchindexer.exe" | "searchprotocolhost.exe" => "Windows Search",
        "audiodg.exe" => "Windows sound",
        "wmiprvse.exe" => "Windows monitoring",
        "tiworker.exe" | "trustedinstaller.exe" => "Windows Update",
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct User {
    /// File name of the program, such as "brave.exe".
    pub program: String,
    pub process: u32,
    pub amount: f64,
}

/// Adds up the processes of each program. The biggest user comes first.
pub fn biggest(usage: Usage, all: impl IntoIterator<Item = User>, most: usize) -> Vec<User> {
    let mut sums: Vec<(User, f64)> = Vec::new();
    for one in all {
        match sums.iter_mut().find(|sum| sum.0.program.eq_ignore_ascii_case(&one.program)) {
            Some((sum, largest)) => {
                sum.amount += one.amount;
                if one.amount > *largest {
                    (sum.process, *largest) = (one.process, one.amount);
                }
            }
            None => {
                let amount = one.amount;
                sums.push((one, amount));
            }
        }
    }
    let mut list: Vec<User> = sums.into_iter().map(|sum| sum.0).filter(|one| one.amount >= usage.least()).collect();
    list.sort_by(|a, b| b.amount.total_cmp(&a.amount).then_with(|| a.program.cmp(&b.program)));
    list.truncate(most);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processes_of_one_program_count_together() {
        let one = |program: &str, process, amount| User { program: program.into(), process, amount };
        let all = vec![one("brave.exe", 1, 3.0), one("code.exe", 2, 4.0), one("Brave.exe", 3, 5.0), one("idle.exe", 4, 0.01)];
        let list = biggest(Usage::Cpu, all, 5);
        assert_eq!(list, vec![one("brave.exe", 3, 8.0), one("code.exe", 2, 4.0)]);
        assert_eq!(biggest(Usage::Cpu, list, 1).len(), 1);
    }

    #[test]
    fn amounts_read_well() {
        assert_eq!((Usage::Cpu.say(12.4), Usage::Gpu.say(0.44)), ("12%".into(), "0.4%".into()));
        assert_eq!(Usage::Ram.say(1.5 * 1024.0 * 1024.0 * 1024.0), "1.5 GB");
        assert_eq!((Usage::Net.say(1.0), Usage::Net.say(7.0)), ("1 connection".into(), "7 connections".into()));
        assert_eq!(Usage::Disk.say(2.0 * 1024.0 * 1024.0), "2.0 MB/s");
        assert_eq!((part_of_windows("SvcHost.exe"), part_of_windows("brave.exe")), (Some("Windows services"), None));
        assert!(Usage::of(9).is_none() && Usage::of(1) == Some(Usage::Ram));
    }
}
