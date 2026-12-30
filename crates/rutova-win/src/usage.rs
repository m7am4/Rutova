//! Asks Windows how much each process uses.

use rutova_core::usage::{Usage, User};
use std::collections::HashMap;
use std::ffi::c_void;
use std::time::Instant;
use windows::core::{s, w, PCWSTR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, MIB_TCP_STATE_ESTAB, TCP_TABLE_OWNER_PID_CONNECTIONS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
};

struct Process {
    id: u32,
    name: String,
    /// In units of 100 ns.
    busy: u64,
    memory: u64,
    moved: u64,
}

type Ask = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;

/// Every process with its numbers, in one question. It works for processes of other users too.
fn processes() -> Vec<Process> {
    const PROCESSES: u32 = 5;
    const TOO_SMALL: i32 = 0xC000_0004u32 as i32;
    let ask: Ask = unsafe {
        let Ok(module) = GetModuleHandleW(w!("ntdll.dll")) else { return Vec::new() };
        let Some(found) = GetProcAddress(module, s!("NtQuerySystemInformation")) else { return Vec::new() };
        std::mem::transmute::<unsafe extern "system" fn() -> isize, Ask>(found)
    };
    let mut data: Vec<u64> = vec![0; 64 * 1024];
    let mut length = 0u32;
    for _ in 0..4 {
        let room = (data.len() * 8) as u32;
        match unsafe { ask(PROCESSES, data.as_mut_ptr().cast(), room, &mut length) } {
            0 => break,
            TOO_SMALL => data.resize((length.max(room) as usize + 128 * 1024) / 8, 0),
            _ => return Vec::new(),
        }
    }
    let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), data.len() * 8) };
    let number = |at: usize| bytes.get(at..at + 8).map_or(0, |part| u64::from_le_bytes(part.try_into().unwrap_or_default()));
    let start = bytes.as_ptr() as usize;
    let (mut all, mut at) = (Vec::new(), 0usize);
    while at + 256 <= bytes.len() {
        let id = number(at + 80) as u32;
        let letters = (number(at + 56) & 0xFFFF) as usize;
        let place = (number(at + 64) as usize).wrapping_sub(start);
        let name = match bytes.get(place..place.saturating_add(letters)) {
            Some(text) if letters > 0 => {
                let units: Vec<u16> = text.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
                String::from_utf16_lossy(&units)
            }
            _ => "System".into(),
        };
        if id != 0 {
            all.push(Process {
                id,
                name,
                busy: number(at + 40) + number(at + 48),
                memory: number(at + 8),
                moved: number(at + 232) + number(at + 240),
            });
        }
        let next = (number(at) & 0xFFFF_FFFF) as usize;
        if next == 0 {
            break;
        }
        at += next;
    }
    all
}

/// The share of the graphics card that each process uses, as Task Manager counts it.
struct Graphics {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Graphics {
    fn open() -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            (PdhOpenQueryW(PCWSTR::null(), 0, &mut query) == 0).then_some(())?;
            let mut counter = PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query);
            Some(Self { query, counter })
        }
    }

    fn read(&self) -> HashMap<u32, f64> {
        let mut engines: HashMap<(u32, String), f64> = HashMap::new();
        unsafe {
            PdhCollectQueryData(self.query);
            let (mut room, mut count) = (0u32, 0u32);
            let form = PDH_FMT_DOUBLE;
            PdhGetFormattedCounterArrayW(self.counter, form, &mut room, &mut count, None);
            if room == 0 {
                return HashMap::new();
            }
            let mut data: Vec<u64> = vec![0; room as usize / 8 + 1];
            let items = data.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(self.counter, form, &mut room, &mut count, Some(items)) != 0 {
                return HashMap::new();
            }
            for item in std::slice::from_raw_parts(items, count as usize) {
                let name = item.szName.to_string().unwrap_or_default();
                let amount = item.FmtValue.Anonymous.doubleValue;
                let Some(rest) = name.strip_prefix("pid_") else { continue };
                let Some((id, engine)) = rest.split_once('_') else { continue };
                if let (Ok(id), true) = (id.parse(), item.FmtValue.CStatus <= 1 && amount > 0.0) {
                    *engines.entry((id, engine.to_string())).or_default() += amount;
                }
            }
        }
        // The busiest part of the card counts.
        let mut all: HashMap<u32, f64> = HashMap::new();
        for ((id, _), amount) in engines {
            let most = all.entry(id).or_default();
            *most = most.max(amount);
        }
        all
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// How many connections to other computers each process has open.
fn connections() -> HashMap<u32, f64> {
    fn table(family: u32) -> Vec<u32> {
        let mut size = 0u32;
        let ask = |data: Option<*mut c_void>, size: &mut u32| unsafe {
            GetExtendedTcpTable(data, size, false, family, TCP_TABLE_OWNER_PID_CONNECTIONS, 0)
        };
        ask(None, &mut size);
        for _ in 0..3 {
            let mut data = vec![0u32; size as usize / 4 + 64];
            size = (data.len() * 4) as u32;
            if ask(Some(data.as_mut_ptr().cast()), &mut size) == 0 {
                return data;
            }
        }
        Vec::new()
    }
    let mut all: HashMap<u32, f64> = HashMap::new();
    let (four, six) = (table(2), table(23));
    let open = MIB_TCP_STATE_ESTAB.0 as u32;
    unsafe {
        if let Some(count) = four.first() {
            let room = (four.len() - 1) * 4 / std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
            let rows = std::slice::from_raw_parts(four.as_ptr().add(1).cast::<MIB_TCPROW_OWNER_PID>(), (*count as usize).min(room));
            for row in rows.iter().filter(|row| row.dwState == open && row.dwRemoteAddr & 0xFF != 127) {
                *all.entry(row.dwOwningPid).or_default() += 1.0;
            }
        }
        if let Some(count) = six.first() {
            let room = (six.len() - 1) * 4 / std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>();
            let rows = std::slice::from_raw_parts(six.as_ptr().add(1).cast::<MIB_TCP6ROW_OWNER_PID>(), (*count as usize).min(room));
            let itself: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
            for row in rows.iter().filter(|row| row.dwState == open && row.ucRemoteAddr != itself) {
                *all.entry(row.dwOwningPid).or_default() += 1.0;
            }
        }
    }
    all
}

/// Watches one kind of use. The first answer needs a moment, because use is counted between two looks.
pub struct Watch {
    usage: Usage,
    before: HashMap<u32, (u64, u64)>,
    looked: Option<Instant>,
    graphics: Option<Graphics>,
}

impl Watch {
    pub fn new(usage: Usage) -> Self {
        let mut new = Self { usage, before: HashMap::new(), looked: None, graphics: None };
        if usage == Usage::Gpu {
            new.graphics = Graphics::open();
        }
        new.look();
        new
    }

    pub fn needs_two_looks(&self) -> bool {
        !matches!(self.usage, Usage::Ram | Usage::Net)
    }

    pub fn look(&mut self) -> Vec<User> {
        let all = processes();
        let seconds = self.looked.map_or(0.0, |at| at.elapsed().as_secs_f64());
        self.looked = Some(Instant::now());
        let cores = std::thread::available_parallelism().map_or(1, |count| count.get()) as f64;
        let of_process = match self.usage {
            Usage::Gpu => self.graphics.as_ref().map(Graphics::read).unwrap_or_default(),
            Usage::Net => connections(),
            _ => HashMap::new(),
        };
        let users = all
            .iter()
            .map(|one| {
                let (busy, moved) = self.before.get(&one.id).copied().unwrap_or((one.busy, one.moved));
                let amount = match self.usage {
                    Usage::Cpu if seconds > 0.0 => one.busy.saturating_sub(busy) as f64 / 1e7 / seconds / cores * 100.0,
                    Usage::Disk if seconds > 0.0 => one.moved.saturating_sub(moved) as f64 / seconds,
                    Usage::Ram => one.memory as f64,
                    Usage::Gpu | Usage::Net => of_process.get(&one.id).copied().unwrap_or(0.0),
                    _ => 0.0,
                };
                User { program: one.name.clone(), process: one.id, amount }
            })
            .collect();
        self.before = all.into_iter().map(|one| (one.id, (one.busy, one.moved))).collect();
        users
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_is_found_with_its_memory_and_work() {
        let mut watch = Watch::new(Usage::Cpu);
        let started = Instant::now();
        let mut sum = 0u64;
        while started.elapsed().as_millis() < 250 {
            sum = sum.wrapping_mul(31).wrapping_add(7);
        }
        std::hint::black_box(sum);
        let own = std::process::id();
        let busy = watch.look().into_iter().find(|one| one.process == own).unwrap();
        assert!(busy.amount > 0.3 && busy.program.ends_with(".exe"), "{busy:?}");
        let memory = Watch::new(Usage::Ram).look().into_iter().find(|one| one.process == own).unwrap();
        assert!((300_000.0..4e9).contains(&memory.amount), "{memory:?}");
        assert!(!Watch::new(Usage::Ram).needs_two_looks());
    }

    #[test]
    #[ignore = "reads this PC"]
    fn live_who_uses_what() {
        for usage in [Usage::Cpu, Usage::Ram, Usage::Gpu, Usage::Net, Usage::Disk] {
            let mut watch = Watch::new(usage);
            std::thread::sleep(std::time::Duration::from_millis(900));
            let started = Instant::now();
            let users = watch.look();
            println!("{} in {:?}", usage.title(), started.elapsed());
            for one in rutova_core::usage::biggest(usage, users, 5) {
                println!("  {} {}", one.program, usage.say(one.amount));
            }
        }
    }
}
