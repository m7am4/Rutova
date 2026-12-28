//! Reads what was copied, and puts things on the clipboard.
#![allow(dead_code)]

use crate::apps::Com;
use rutova_core::{Error, Result};
use rutova_win::strings::to_wide;
use rutova_win::OwnedHandle;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{GlobalFree, LocalFree, HANDLE, HGLOBAL, HLOCAL, HWND};
use windows::Win32::Graphics::Imaging::{
    GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use windows::Win32::System::Com::{STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, CountClipboardFormats, EmptyClipboard, GetClipboardData,
    GetClipboardOwner, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{DragQueryFileW, SHCreateMemStream, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetWindowThreadProcessId, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};

const TEXT: u32 = 13;
const FILES: u32 = 15;
const DIB: u32 = 8;
const DIB_V5: u32 = 17;

const MOST_TEXT: usize = 1 << 20;
const MOST_HTML: usize = 64 << 10;
const MOST_FILES: usize = 200;
const MOST_PIXELS: u64 = 40_000_000;
const MOST_DIB: usize = MOST_PIXELS as usize * 4 + (64 << 10);
const MOST_KEPT: usize = MOST_DIB;

pub enum Copied {
    Text { text: String, html: Option<Vec<u8>> },
    Files(Vec<String>),
    Image { png: Vec<u8>, width: u32, height: u32 },
}

pub struct Copy {
    pub what: Copied,
    pub program: Option<String>,
}

/// The formats Windows knows only by name.
struct Formats {
    ours: u32,
    png: u32,
    html: u32,
    rich_text: u32,
    drop_effect: u32,
    exclude: u32,
    in_history: u32,
    in_cloud: u32,
    ignore: u32,
}

fn formats() -> &'static Formats {
    static FORMATS: OnceLock<Formats> = OnceLock::new();
    let named = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
    FORMATS.get_or_init(|| Formats {
        ours: named(w!("Rutova Search")),
        png: named(w!("PNG")),
        html: named(w!("HTML Format")),
        rich_text: named(w!("Rich Text Format")),
        drop_effect: named(w!("Preferred DropEffect")),
        exclude: named(w!("ExcludeClipboardContentFromMonitorProcessing")),
        in_history: named(w!("CanIncludeInClipboardHistory")),
        in_cloud: named(w!("CanUploadToCloudClipboard")),
        ignore: named(w!("Clipboard Viewer Ignore")),
    })
}

fn busy() -> Error {
    Error::new("The clipboard is busy. Try again.")
}

// ---- The open clipboard ----

/// The clipboard, held open until this is dropped.
struct Open;

impl Open {
    fn new(window: HWND) -> Option<Self> {
        let tries = Instant::now();
        while unsafe { OpenClipboard(Some(window)) }.is_err() {
            if tries.elapsed() > Duration::from_millis(250) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Some(Self)
    }

    fn has(&self, format: u32) -> bool {
        unsafe { IsClipboardFormatAvailable(format) }.is_ok()
    }

    fn data(&self, format: u32) -> Option<HANDLE> {
        if !self.has(format) {
            return None;
        }
        unsafe { GetClipboardData(format) }.ok()
    }

    /// A copy of the data, or None when there is none or it is bigger than `most`.
    fn bytes(&self, format: u32, most: usize) -> Option<Vec<u8>> {
        if unsafe { GlobalSize(HGLOBAL(self.data(format)?.0)) } > most {
            return None;
        }
        self.first_bytes(format, most)
    }

    /// The data, cut off after `most` bytes.
    fn first_bytes(&self, format: u32, most: usize) -> Option<Vec<u8>> {
        let memory = HGLOBAL(self.data(format)?.0);
        unsafe {
            let size = GlobalSize(memory);
            let start = GlobalLock(memory) as *const u8;
            if start.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(start, size.min(most)).to_vec();
            let _ = GlobalUnlock(memory);
            (size > 0).then_some(bytes)
        }
    }

    fn set(&self, format: u32, bytes: &[u8]) -> Result<()> {
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).map_err(|_| busy())?;
            let start = GlobalLock(memory) as *mut u8;
            let set = !start.is_null() && {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), start, bytes.len());
                let _ = GlobalUnlock(memory);
                SetClipboardData(format, Some(HANDLE(memory.0))).is_ok()
            };
            if !set {
                let _ = GlobalFree(Some(memory));
                return Err(busy());
            }
        }
        Ok(())
    }

    /// Replaces everything.
    fn fill(&self, parts: &[(u32, Vec<u8>)]) -> Result<()> {
        unsafe { EmptyClipboard() }.map_err(|_| busy())?;
        self.set(formats().ours, &[1])?;
        parts.iter().try_for_each(|(format, bytes)| self.set(*format, bytes))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

/// A window nobody sees.
struct Owner(HWND);

impl Owner {
    fn new() -> Option<Self> {
        let (more, style) = (WINDOW_EX_STYLE(0), WINDOW_STYLE(0));
        unsafe { CreateWindowExW(more, w!("STATIC"), None, style, 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) }
            .ok()
            .map(Self)
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

pub fn listen(window: HWND) -> bool {
    unsafe { AddClipboardFormatListener(window) }.is_ok()
}

pub fn stop_listening(window: HWND) {
    let _ = unsafe { RemoveClipboardFormatListener(window) };
}

// ---- Private copies ----

fn is_password_manager(program: &str) -> bool {
    const STARTS: [&str; 11] = [
        "1password", "bitwarden", "keepass", "lastpass", "dashlane", "keeperpassword", "nordpass", "protonpass",
        "roboform", "robotaskbaricon", "enpass",
    ];
    let file = program.rsplit(['\\', '/']).next().unwrap_or(program).to_lowercase();
    let name: String = file.trim_end_matches(".exe").chars().filter(|c| c.is_alphanumeric()).collect();
    name == "keeper" || STARTS.iter().any(|start| name.starts_with(start))
}

/// What a copy says about being kept.
#[derive(Default)]
struct Marks {
    exclude: bool,
    ignore: bool,
    in_history: Option<Vec<u8>>,
}

fn is_private(marks: &Marks, program: Option<&str>) -> bool {
    let left_out = marks.in_history.as_ref().is_some_and(|value| match value.first_chunk::<4>() {
        Some(number) => u32::from_le_bytes(*number) == 0,
        None => true,
    });
    marks.exclude || marks.ignore || left_out || program.is_some_and(is_password_manager)
}

fn owner_program() -> Option<String> {
    let mut process = 0;
    let open = unsafe {
        GetWindowThreadProcessId(GetClipboardOwner().ok()?, Some(&mut process));
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?
    };
    let open = OwnedHandle::new(open)?;
    let mut path = vec![0u16; 4096];
    let mut length = path.len() as u32;
    unsafe { QueryFullProcessImageNameW(open.get(), PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length) }
        .ok()?;
    Some(String::from_utf16_lossy(&path[..length as usize]))
}

// ---- Reading ----

/// A picture is turned into PNG only after the clipboard is free again.
enum Raw {
    Ready(Copied),
    Dib(Vec<u8>),
}

/// What was just copied, or None when there is nothing to keep, the copy is marked private, or it is our own.
pub fn read(window: HWND) -> Option<Copy> {
    let names = formats();
    let (raw, program) = {
        let open = Open::new(window)?;
        if open.has(names.ours) {
            return None;
        }
        let program = owner_program();
        let marks = Marks {
            exclude: open.has(names.exclude),
            ignore: open.has(names.ignore),
            in_history: open.has(names.in_history).then(|| open.bytes(names.in_history, 1024).unwrap_or_default()),
        };
        if is_private(&marks, program.as_deref()) {
            return None;
        }
        (take(&open)?, program)
    };
    let what = match raw {
        Raw::Ready(what) => what,
        Raw::Dib(dib) => {
            let picture = read_dib(&dib)?;
            drop(dib);
            let png = to_png(&picture).ok()?;
            Copied::Image { png, width: picture.width, height: picture.height }
        }
    };
    Some(Copy { what, program })
}

/// Files first, then text, then a picture.
fn take(open: &Open) -> Option<Raw> {
    let names = formats();
    if open.has(FILES) {
        return files(open).map(|files| Raw::Ready(Copied::Files(files)));
    }
    let picture = open.has(names.png) || open.has(DIB_V5) || open.has(DIB);
    if open.has(TEXT) {
        let text = open.first_bytes(TEXT, 2 * MOST_TEXT + 2).map(|bytes| text_from(&bytes));
        match text {
            Some(Text::Fits(text)) if !(picture && text.trim().is_empty()) => {
                let html = open.bytes(names.html, 4 * MOST_HTML).and_then(|html| kept_html(&html));
                return Some(Raw::Ready(Copied::Text { text, html }));
            }
            Some(Text::TooLong) => return None,
            _ => {}
        }
    }
    if let Some(mut png) = open.bytes(names.png, MOST_DIB) {
        if let Some((width, height, length)) = png_facts(&png) {
            if !fits(width, height) {
                return None;
            }
            png.truncate(length);
            return Some(Raw::Ready(Copied::Image { png, width, height }));
        }
    }
    open.bytes(DIB_V5, MOST_DIB).or_else(|| open.bytes(DIB, MOST_DIB)).map(Raw::Dib)
}

#[derive(Debug, PartialEq)]
enum Text {
    Empty,
    Fits(String),
    TooLong,
}

fn text_from(bytes: &[u8]) -> Text {
    let units = bytes.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).take_while(|unit| *unit != 0);
    let units: Vec<u16> = units.take(MOST_TEXT + 1).collect();
    let text = String::from_utf16_lossy(&units);
    match text.len() {
        0 => Text::Empty,
        length if length > MOST_TEXT => Text::TooLong,
        _ => Text::Fits(text),
    }
}

/// None when there are too many:
fn files(open: &Open) -> Option<Vec<String>> {
    let list = HDROP(open.data(FILES)?.0);
    let count = unsafe { DragQueryFileW(list, u32::MAX, None) };
    if count == 0 || count as usize > MOST_FILES {
        return None;
    }
    (0..count)
        .map(|at| {
            let length = unsafe { DragQueryFileW(list, at, None) } as usize;
            let mut path = vec![0u16; length + 1];
            let length = unsafe { DragQueryFileW(list, at, Some(&mut path)) } as usize;
            (length > 0).then(|| String::from_utf16_lossy(&path[..length]))
        })
        .collect()
}

fn kept_html(bytes: &[u8]) -> Option<Vec<u8>> {
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    (1..=MOST_HTML).contains(&end).then(|| bytes[..end].to_vec())
}

fn fits(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && width as u64 * height as u64 <= MOST_PIXELS
}

/// Width, height and true length.
fn png_facts(bytes: &[u8]) -> Option<(u32, u32, usize)> {
    let number = |at: usize| Some(u32::from_be_bytes(*bytes.get(at..)?.first_chunk()?));
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let mut at = 8usize;
    loop {
        let kind = bytes.get(at + 4..at + 8)?;
        let next = at.checked_add(number(at)? as usize)?.checked_add(12)?;
        if next > bytes.len() {
            return None;
        }
        if kind == b"IEND" {
            return Some((number(16)?, number(20)?, next));
        }
        at = next;
    }
}

// ---- Pictures ----

/// Pixels as blue, green, red, alpha, from the top row down.
#[derive(Debug, PartialEq)]
struct Picture {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// One colour of a pixel, stretched to 0..=255.
fn part(pixel: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let (value, most) = ((pixel & mask) >> shift, mask >> shift);
    if most == 255 {
        value as u8
    } else {
        (value as u64 * 255 / most as u64) as u8
    }
}

fn read_dib(bytes: &[u8]) -> Option<Picture> {
    const PLAIN: u32 = 0;
    const WITH_MASKS: u32 = 3;
    let number = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    let header = number(0)? as usize;
    if !(40..=1024).contains(&header) {
        return None;
    }
    let (width, tall) = (number(4)? as i32, number(8)? as i32);
    let bits = number(12)? >> 16;
    let how = number(16)?;
    let (width, height) = (u32::try_from(width).ok()?, tall.unsigned_abs());
    if !fits(width, height) || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) {
        return None;
    }
    let mut start = header;
    let mut masks = match (how, bits) {
        (PLAIN, 16) => [0x7C00, 0x3E0, 0x1F, 0],
        (PLAIN, _) => [0xFF_0000, 0xFF00, 0xFF, if bits == 32 { 0xFF00_0000 } else { 0 }],
        (WITH_MASKS, 16 | 32) => {
            let alpha = if header >= 56 { number(52)? } else { 0 };
            [number(40)?, number(44)?, number(48)?, alpha]
        }
        _ => return None,
    };
    let row = (width as usize * bits as usize).div_ceil(32) * 4;
    let size = row * height as usize;
    let colours = match number(32)? as usize {
        0 if bits <= 8 => 1 << bits,
        used if used <= 256 => used,
        _ => return None,
    };
    if how == WITH_MASKS {
        let repeated = header >= 52
            && bytes.len() >= header + 12 + colours * 4 + size
            && bytes.get(header..header + 12) == bytes.get(40..52);
        if header < 52 || repeated {
            start += 12;
        }
    }
    let palette = bytes.get(start..start + colours * 4)?;
    let data = bytes.get(start + colours * 4..)?.get(..size)?;

    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    let mut any_alpha = false;
    for y in 0..height as usize {
        let from = if tall > 0 { height as usize - 1 - y } else { y };
        let line = &data[from * row..][..row];
        for x in 0..width as usize {
            let pixel = match bits {
                32 => u32::from_le_bytes([line[x * 4], line[x * 4 + 1], line[x * 4 + 2], line[x * 4 + 3]]),
                24 => u32::from_le_bytes([line[x * 3], line[x * 3 + 1], line[x * 3 + 2], 0]),
                16 => u16::from_le_bytes([line[x * 2], line[x * 2 + 1]]) as u32,
                _ => {
                    let bits = bits as usize;
                    let place = 8 - bits - (x * bits) % 8;
                    let index = (line[x * bits / 8] >> place) as usize & ((1 << bits) - 1);
                    match palette.get(index * 4..index * 4 + 3) {
                        Some(colour) => u32::from_le_bytes([colour[0], colour[1], colour[2], 0]),
                        None => 0,
                    }
                }
            };
            let alpha = part(pixel, masks[3]);
            any_alpha |= alpha != 0;
            pixels.extend([part(pixel, masks[2]), part(pixel, masks[1]), part(pixel, masks[0]), alpha]);
        }
    }
    if !any_alpha {
        masks[3] = 0;
    }
    if masks[3] == 0 {
        pixels.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 255);
    }
    Some(Picture { width, height, pixels })
}

/// The picture as CF_DIBV5.
fn write_dib(picture: &Picture) -> Vec<u8> {
    const S_RGB: u32 = 0x7352_4742;
    const KEEP_COLOURS: u32 = 4;
    let mut head = [0u32; 31];
    head[0] = 124;
    head[1] = picture.width;
    head[2] = picture.height;
    head[3] = 1 | 32 << 16;
    head[4] = 3;
    head[5] = picture.pixels.len() as u32;
    head[10..15].copy_from_slice(&[0xFF_0000, 0xFF00, 0xFF, 0xFF00_0000, S_RGB]);
    head[27] = KEEP_COLOURS;
    let mut bytes = Vec::with_capacity(124 + picture.pixels.len());
    head.iter().for_each(|number| bytes.extend(number.to_le_bytes()));
    picture.pixels.chunks_exact(picture.width as usize * 4).rev().for_each(|line| bytes.extend(line));
    bytes
}

fn no_picture<E>(_: E) -> Error {
    Error::new("This picture cannot be used.")
}

fn to_png(picture: &Picture) -> Result<Vec<u8>> {
    let _com = Com::new();
    let factory = rutova_win::imaging::factory()?;
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(|| no_picture(()))?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).map_err(no_picture)?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache).map_err(no_picture)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options).map_err(no_picture)?;
        let frame = frame.ok_or_else(|| no_picture(()))?;
        frame.Initialize(options.as_ref()).map_err(no_picture)?;
        frame.SetSize(picture.width, picture.height).map_err(no_picture)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format).map_err(no_picture)?;
        if format != GUID_WICPixelFormat32bppBGRA {
            return Err(no_picture(()));
        }
        frame.WritePixels(picture.height, picture.width * 4, &picture.pixels).map_err(no_picture)?;
        frame.Commit().map_err(no_picture)?;
        encoder.Commit().map_err(no_picture)?;

        let mut facts = STATSTG::default();
        stream.Stat(&mut facts, STATFLAG_NONAME).map_err(no_picture)?;
        stream.Seek(0, STREAM_SEEK_SET, None).map_err(no_picture)?;
        let mut png = vec![0u8; facts.cbSize as usize];
        let mut read = 0;
        stream.Read(png.as_mut_ptr().cast(), png.len() as u32, Some(&mut read)).ok().map_err(no_picture)?;
        if read as usize != png.len() || png.is_empty() {
            return Err(no_picture(()));
        }
        Ok(png)
    }
}

fn from_png(png: &[u8]) -> Result<Picture> {
    let _com = Com::new();
    let factory = rutova_win::imaging::factory()?;
    unsafe {
        let stream = SHCreateMemStream(Some(png)).ok_or_else(|| no_picture(()))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .map_err(no_picture)?;
        let frame = decoder.GetFrame(0).map_err(no_picture)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).map_err(no_picture)?;
        if !fits(width, height) {
            return Err(no_picture(()));
        }
        let plain = factory.CreateFormatConverter().map_err(no_picture)?;
        let (how, colours) = (WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom);
        plain.Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, how, None, 0.0, colours).map_err(no_picture)?;
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        plain.CopyPixels(std::ptr::null(), width * 4, &mut pixels).map_err(no_picture)?;
        Ok(Picture { width, height, pixels })
    }
}

// ---- Writing ----

/// Line breaks the way Windows apps expect them.
fn windows_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n")
}

fn wide_bytes(text: &str) -> Vec<u8> {
    to_wide(text).iter().flat_map(|unit| unit.to_le_bytes()).collect()
}

/// The "HTML Format" block.
fn html_block(html: &[u8]) -> Vec<u8> {
    if html.starts_with(b"Version:") {
        return [html, b"\0"].concat();
    }
    const BEFORE: &[u8] = b"<html><body>\r\n<!--StartFragment-->";
    const AFTER: &[u8] = b"<!--EndFragment-->\r\n</body></html>";
    let head = |start: usize, first: usize, last: usize, end: usize| {
        format!(
            "Version:0.9\r\nStartHTML:{start:010}\r\nEndHTML:{end:010}\r\nStartFragment:{first:010}\r\nEndFragment:{last:010}\r\n"
        )
    };
    let start = head(0, 0, 0, 0).len();
    let first = start + BEFORE.len();
    let last = first + html.len();
    let head = head(start, first, last, last + AFTER.len());
    [head.as_bytes(), BEFORE, html, AFTER, b"\0"].concat()
}

/// The files as CF_HDROP:
fn file_block(files: &[String]) -> Vec<u8> {
    let mut bytes = Vec::new();
    [20u32, 0, 0, 0, 1].iter().for_each(|number| bytes.extend(number.to_le_bytes()));
    files.iter().for_each(|file| bytes.extend(wide_bytes(file)));
    bytes.extend([0, 0]);
    bytes
}

/// Puts something on the clipboard.
pub fn put(what: &Copied, html: bool) -> Result<()> {
    const COPY: u32 = 1;
    let names = formats();
    let parts = match what {
        Copied::Text { text, html: block } => {
            let mut parts = vec![(TEXT, wide_bytes(&windows_lines(text)))];
            if let Some(block) = block.as_ref().filter(|_| html) {
                parts.push((names.html, html_block(block)));
            }
            parts
        }
        Copied::Files(files) if files.is_empty() => return Err(Error::new("There are no files to copy.")),
        Copied::Files(files) => {
            vec![(FILES, file_block(files)), (names.drop_effect, COPY.to_le_bytes().to_vec())]
        }
        Copied::Image { png, .. } => vec![(names.png, png.clone()), (DIB_V5, write_dib(&from_png(png)?))],
    };
    let owner = Owner::new().ok_or_else(busy)?;
    Open::new(owner.0).ok_or_else(busy)?.fill(&parts)
}

// ---- Keeping what was there ----

/// What was on the clipboard before we used it.
pub struct Kept(Before);

enum Before {
    Nothing,
    Something(Vec<(u32, Vec<u8>)>),
    Unknown,
}

/// Changes with everything that is copied.
pub fn turn() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn keep() -> Kept {
    let Some(owner) = Owner::new() else { return Kept(Before::Unknown) };
    let Some(open) = Open::new(owner.0) else { return Kept(Before::Unknown) };
    if unsafe { CountClipboardFormats() } == 0 {
        return Kept(Before::Nothing);
    }
    let names = formats();
    let (mut parts, mut room) = (Vec::new(), MOST_KEPT);
    let mut add = |format: u32| match open.bytes(format, room) {
        Some(bytes) => {
            room -= bytes.len();
            parts.push((format, bytes));
            true
        }
        None => false,
    };
    let mut some = false;
    for format in [TEXT, FILES, names.html, names.rich_text, names.png] {
        some |= add(format);
    }
    some |= add(DIB_V5) || add(DIB);
    if !some {
        return Kept(Before::Unknown);
    }
    add(names.drop_effect);
    for mark in [names.exclude, names.in_history, names.in_cloud, names.ignore] {
        if open.has(mark) {
            parts.push((mark, open.bytes(mark, 1024).unwrap_or_else(|| vec![0; 4])));
        }
    }
    Kept(Before::Something(parts))
}

impl Kept {
    /// Brings it back, unless someone copied something new since our `put`.
    pub fn put_back(self, ours: u32) {
        let parts = match self.0 {
            Before::Nothing => Vec::new(),
            Before::Something(parts) => parts,
            Before::Unknown => return,
        };
        let Some(owner) = Owner::new() else { return };
        let Some(open) = Open::new(owner.0) else { return };
        let still_ours = turn() == ours && open.has(formats().ours);
        if !still_ours {
            return;
        }
        if parts.is_empty() {
            let _ = unsafe { EmptyClipboard() };
        } else {
            let _ = open.fill(&parts);
        }
    }
}

// ---- Locking what is saved ----

const EXTRA: &[u8] = b"Rutova Search history 1";

fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
    let size = u32::try_from(bytes.len()).map_err(|_| Error::new("This is too big to lock."))?;
    Ok(CRYPT_INTEGER_BLOB { cbData: size, pbData: bytes.as_ptr() as *mut u8 })
}

/// Copies what Windows gave, and frees it.
fn take_blob(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if blob.pbData.is_null() {
        return Vec::new();
    }
    unsafe {
        let bytes = std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(blob.pbData.cast())));
        bytes
    }
}

/// Locks bytes so only this Windows account can read them.
pub fn lock(bytes: &[u8]) -> Result<Vec<u8>> {
    let (plain, extra, mut locked) = (blob(bytes)?, blob(EXTRA)?, CRYPT_INTEGER_BLOB::default());
    unsafe {
        CryptProtectData(&plain, PCWSTR::null(), Some(&extra), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut locked)
    }
    .map_err(|_| Error::new("Windows could not lock this."))?;
    Ok(take_blob(locked))
}

pub fn unlock(bytes: &[u8]) -> Result<Vec<u8>> {
    let (locked, extra, mut plain) = (blob(bytes)?, blob(EXTRA)?, CRYPT_INTEGER_BLOB::default());
    unsafe { CryptUnprotectData(&locked, None, Some(&extra), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut plain) }
        .map_err(|_| Error::new("Windows could not unlock this."))?;
    Ok(take_blob(plain))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dib(header: &[u32], rest: &[u8]) -> Vec<u8> {
        let mut bytes: Vec<u8> = header.iter().flat_map(|number| number.to_le_bytes()).collect();
        bytes.extend(rest);
        bytes
    }

    /// The 40-byte header.
    fn old(width: i32, height: i32, bits: u32, how: u32) -> [u32; 10] {
        [40, width as u32, height as u32, 1 | bits << 16, how, 0, 0, 0, 0, 0]
    }

    #[test]
    fn a_marked_copy_is_private() {
        let history = |value: &[u8]| Marks { in_history: Some(value.to_vec()), ..Default::default() };
        assert!(!is_private(&Marks::default(), None));
        assert!(!is_private(&history(&[1, 0, 0, 0]), Some(r"C:\Windows\notepad.exe")));
        assert!(is_private(&history(&[0, 0, 0, 0]), None));
        assert!(is_private(&history(&[]), None));
        assert!(is_private(&Marks { exclude: true, ..Default::default() }, None));
        assert!(is_private(&Marks { ignore: true, ..Default::default() }, None));
    }

    #[test]
    fn copies_from_password_managers_are_private() {
        for file in [
            "1Password.exe", "Bitwarden.exe", "KeePass.exe", "KeePassXC.exe", "LastPass.exe", "Dashlane.exe",
            "keeperpasswordmanager.exe", "Keeper.exe", "NordPass.exe", "Proton Pass.exe", "ProtonPass.exe",
            "RoboForm.exe", "Enpass.exe",
        ] {
            assert!(is_private(&Marks::default(), Some(&format!(r"C:\Program Files\App\{file}"))), "{file}");
        }
        for path in [r"C:\Bitwarden\notepad.exe", r"C:\Games\TimeKeeper.exe", r"C:\Games\Keepers.exe", ""] {
            assert!(!is_private(&Marks::default(), Some(path)), "{path}");
        }
    }

    #[test]
    fn line_breaks_become_the_windows_ones() {
        assert_eq!(windows_lines("a\nb\r\nc\rd\n\n"), "a\r\nb\r\nc\r\nd\r\n\r\n");
        assert_eq!(windows_lines("one line"), "one line");
    }

    #[test]
    fn text_ends_at_the_first_zero_and_long_text_is_left_out() {
        assert_eq!(text_from(&wide_bytes("Grüße 🎉")), Text::Fits("Grüße 🎉".into()));
        let mut padded = wide_bytes("hi");
        padded.extend([7; 9]);
        assert_eq!(text_from(&padded), Text::Fits("hi".into()));
        assert_eq!(text_from(&[0, 0]), Text::Empty);
        assert_eq!(text_from(&[]), Text::Empty);
        assert!(matches!(text_from(&wide_bytes(&"a".repeat(MOST_TEXT))), Text::Fits(_)));
        assert_eq!(text_from(&wide_bytes(&"a".repeat(MOST_TEXT + 1))), Text::TooLong);
        assert_eq!(text_from(&wide_bytes(&"ü".repeat(MOST_TEXT / 2 + 1))), Text::TooLong);
    }

    #[test]
    fn html_gets_a_header_that_points_at_it() {
        let fragment = "<b>Grüße</b>";
        let block = html_block(fragment.as_bytes());
        let text = std::str::from_utf8(&block).unwrap();
        let at = |name: &str| -> usize {
            let from = text.find(name).unwrap() + name.len();
            text[from..from + 10].parse().unwrap()
        };
        assert_eq!(&text[at("StartFragment:")..at("EndFragment:")], fragment);
        assert!(text[at("StartHTML:")..at("EndHTML:")].starts_with("<html>"));
        assert!(text[at("StartHTML:")..at("EndHTML:")].ends_with("</html>"));
        assert_eq!(at("EndHTML:") + 1, block.len());
    }

    #[test]
    fn html_from_an_app_goes_back_unchanged() {
        let block = b"Version:0.9\r\nStartHTML:0000000097\r\n<p>x</p>";
        assert_eq!(kept_html(&[&block[..], &[0, 0, 5]].concat()).unwrap(), block);
        assert_eq!(html_block(block), [&block[..], &[0]].concat());
    }

    #[test]
    fn long_or_empty_html_is_dropped() {
        assert!(kept_html(&[b'a'; MOST_HTML]).is_some());
        assert!(kept_html(&[b'a'; MOST_HTML + 1]).is_none());
        assert!(kept_html(&[0, b'a']).is_none());
        assert!(kept_html(&[]).is_none());
    }

    #[test]
    fn a_file_list_ends_with_an_empty_path() {
        let block = file_block(&[r"C:\a.txt".into(), r"C:\ü b".into()]);
        assert_eq!(block[..20], [20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        let units: Vec<u16> = block[20..].chunks(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "C:\\a.txt\0C:\\ü b\0\0");
    }

    #[test]
    fn a_dib_with_empty_alpha_is_solid() {
        let picture = read_dib(&dib(&old(1, 2, 32, 0), &[1, 2, 3, 0, 4, 5, 6, 0])).unwrap();
        assert_eq!(picture, Picture { width: 1, height: 2, pixels: vec![4, 5, 6, 255, 1, 2, 3, 255] });
    }

    #[test]
    fn a_dib_with_some_alpha_keeps_it() {
        let picture = read_dib(&dib(&old(2, -1, 32, 0), &[1, 2, 3, 0, 4, 5, 6, 128])).unwrap();
        assert_eq!(picture.pixels, [1, 2, 3, 0, 4, 5, 6, 128]);
    }

    #[test]
    fn dibs_of_other_depths_are_read() {
        let picture = read_dib(&dib(&old(1, -2, 24, 0), &[1, 2, 3, 9, 4, 5, 6, 9])).unwrap();
        assert_eq!(picture.pixels, [1, 2, 3, 255, 4, 5, 6, 255]);
        let masks = [0xF800u32, 0x7E0, 0x1F].iter().flat_map(|m| m.to_le_bytes()).collect::<Vec<_>>();
        let rest = [&masks[..], &[0x00, 0xF8, 0xE0, 0x07]].concat();
        let picture = read_dib(&dib(&old(2, 1, 16, 3), &rest)).unwrap();
        assert_eq!(picture.pixels, [0, 0, 255, 255, 0, 255, 0, 255]);
        let picture = read_dib(&dib(&old(3, 1, 1, 0), &[0, 0, 0, 0, 7, 8, 9, 0, 0b1010_0000, 0, 0, 0])).unwrap();
        assert_eq!(picture.pixels, [7, 8, 9, 255, 0, 0, 0, 255, 7, 8, 9, 255]);
    }

    #[test]
    fn masks_that_windows_repeats_are_not_pixels() {
        let picture = Picture { width: 2, height: 2, pixels: (1..=16).collect() };
        let plain = write_dib(&picture);
        assert_eq!(read_dib(&plain).unwrap(), picture);
        let repeated = [&plain[..124], &plain[40..52], &plain[124..]].concat();
        assert_eq!(read_dib(&repeated).unwrap(), picture);
    }

    #[test]
    fn broken_and_huge_dibs_are_refused() {
        assert!(read_dib(&[]).is_none());
        assert!(read_dib(&dib(&old(2, 2, 32, 0), &[0; 15])).is_none());
        assert!(read_dib(&dib(&old(0, 2, 32, 0), &[0; 16])).is_none());
        assert!(read_dib(&dib(&old(-1, 2, 32, 0), &[0; 16])).is_none());
        assert!(read_dib(&dib(&old(i32::MAX, i32::MIN, 32, 0), &[0; 16])).is_none());
        assert!(read_dib(&dib(&old(1, 1, 32, 1), &[0; 16])).is_none());
        assert!(read_dib(&dib(&old(1, 1, 7, 0), &[0; 16])).is_none());
        assert!(fits(8000, 5000) && !fits(8001, 5000) && !fits(0, 5));
    }

    #[test]
    fn a_picture_survives_png_and_back() {
        let picture = Picture { width: 3, height: 2, pixels: (0..24).map(|n| n * 10).collect() };
        let png = to_png(&picture).unwrap();
        assert_eq!(png_facts(&png), Some((3, 2, png.len())));
        assert_eq!(png_facts(&[&png[..], &[0; 5]].concat()), Some((3, 2, png.len())));
        assert_eq!(png_facts(&png[..png.len() - 1]), None);
        assert_eq!(png_facts(b"not a picture"), None);
        assert_eq!(from_png(&png).unwrap(), picture);
        assert!(from_png(b"not a picture").is_err());
    }

    #[test]
    fn locked_bytes_open_again() {
        for bytes in [&b""[..], b"secret", &[7; 100_000]] {
            let locked = lock(bytes).unwrap();
            assert_ne!(locked, bytes);
            assert_eq!(unlock(&locked).unwrap(), bytes);
        }
        assert!(!lock(b"secret").unwrap().windows(6).any(|part| part == b"secret"));
    }

    #[test]
    fn damaged_bytes_do_not_open() {
        let mut locked = lock(b"secret").unwrap();
        assert!(unlock(&locked[..locked.len() / 2]).is_err());
        *locked.last_mut().unwrap() ^= 1;
        assert!(unlock(&locked).is_err());
        assert!(unlock(b"").is_err());
        assert!(unlock(b"plain text").is_err());
    }

    #[test]
    #[ignore = "uses the real clipboard"]
    fn our_own_copies_are_not_read_and_the_old_one_comes_back() {
        let window = Owner::new().unwrap();
        let kept = keep();
        put(&Copied::Text { text: "a\nb".into(), html: None }, false).unwrap();
        let bytes = Open::new(window.0).unwrap().bytes(TEXT, 100).unwrap();
        assert_eq!(text_from(&bytes), Text::Fits("a\r\nb".into()));
        assert!(read(window.0).is_none());
        kept.put_back(turn());
        assert!(read(window.0).is_none());
    }
}
