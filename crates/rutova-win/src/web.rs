//! Reads one thing from the internet with Windows' own means.

use crate::strings::to_wide;
use rutova_core::{Error, Result};
use std::ffi::c_void;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

const LOST: &str = "no connection";

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() { Err(Error::new(LOST)) } else { Ok(Self(raw)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// Server, port and path of an https address.
fn split(url: &str) -> Option<(&str, u16, String)> {
    if url.len() > 8_000 || url.chars().any(|c| c.is_control() || c == ' ') {
        return None;
    }
    let rest = url.get(..8).filter(|start| start.eq_ignore_ascii_case("https://")).map(|start| &url[start.len()..])?;
    let rest = rest.split('#').next()?;
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    if host.contains('@') {
        return None;
    }
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (host, 443),
    };
    let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
    (!host.is_empty()).then_some((host, port, path))
}

const TRIES: usize = 4;
const AGAIN: [u64; TRIES - 1] = [0, 200, 800];
const SILENT: Duration = Duration::from_millis(900);

enum Word {
    Answers,
    Done(Result<Vec<u8>>),
}

/// The answer to one request, tried again when the connection breaks or stays silent.
pub fn get(url: &str, accept: &str, most: usize) -> Result<Vec<u8>> {
    let (url, accept) = (url.to_string(), accept.to_string());
    first(SILENT, move |answers| once("GET", &url, &accept, most, answers))
}

/// Opens the connection to a server ahead of a question, so that the question itself is answered sooner.
pub fn warm(url: &'static str) {
    std::thread::spawn(move || {
        let _ = once("HEAD", url, "*/*", 1024, &|| {});
    });
}

/// The first good answer of a few tries.
fn first(silent: Duration, ask: impl Fn(&dyn Fn()) -> Result<Vec<u8>> + Send + Sync + 'static) -> Result<Vec<u8>> {
    let ask = Arc::new(ask);
    let (say, hear) = channel();
    let start = |pause: u64| {
        let (ask, say) = (ask.clone(), say.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(pause));
            let _ = say.send(Word::Done(ask(&|| {
                let _ = say.send(Word::Answers);
            })));
        });
    };
    start(0);
    let (mut started, mut running, mut answers) = (1, 1, false);
    loop {
        let word = if answers || started == TRIES {
            hear.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            hear.recv_timeout(silent)
        };
        let pause = match word {
            Ok(Word::Answers) => {
                answers = true;
                continue;
            }
            Ok(Word::Done(Err(error))) if error.message() == LOST || error.message().starts_with("HTTP 5") => {
                running -= 1;
                answers = false;
                if started == TRIES {
                    if running == 0 {
                        return Err(error);
                    }
                    continue;
                }
                AGAIN[started - 1]
            }
            Ok(Word::Done(got)) => return got,
            Err(RecvTimeoutError::Timeout) => 0,
            Err(RecvTimeoutError::Disconnected) => return Err(Error::new(LOST)),
        };
        start(pause);
        started += 1;
        running += 1;
    }
}

fn once(verb: &str, url: &str, accept: &str, most: usize, answers: &dyn Fn()) -> Result<Vec<u8>> {
    let (host, port, path) = split(url).ok_or_else(|| Error::new("not an https address"))?;
    let (agent, host, path) = (to_wide("Rutova"), to_wide(host), to_wide(&path));
    let (verb, headers) = (to_wide(verb), to_wide(&format!("Accept: {accept}\r\n")));
    let lost = |_| Error::new(LOST);
    unsafe {
        let session = Handle::new(WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        let _ = WinHttpSetTimeouts(session.0, 6_000, 6_000, 6_000, 10_000);
        let server = Handle::new(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            server.0,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, Some(&headers[..headers.len() - 1]), None, 0, 0, 0).map_err(lost)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(lost)?;
        let (mut code, mut size, mut index) = (0u32, 4u32, 0u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut code).cast()),
            &mut size,
            &mut index,
        )
        .map_err(lost)?;
        if code != 200 {
            return Err(Error::new(format!("HTTP {code}")));
        }
        answers();
        let mut body = Vec::new();
        let mut part = vec![0u8; 16 * 1024];
        loop {
            let mut read = 0u32;
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut read).map_err(lost)?;
            if read == 0 {
                return Ok(body);
            }
            body.extend_from_slice(&part[..read as usize]);
            if body.len() > most {
                return Err(Error::new("too long"));
            }
        }
    }
}

/// A text as part of an address.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    /// Runs `first` with these answers, one for each try:
    fn tries(answers: &'static [(u64, &'static str)]) -> (Option<u8>, usize, Duration) {
        let count = Arc::new(AtomicUsize::new(0));
        let (counted, begin) = (count.clone(), Instant::now());
        let got = first(Duration::from_millis(100), move |_| {
            let at = counted.fetch_add(1, Ordering::SeqCst);
            let (time, problem) = answers[at.min(answers.len() - 1)];
            std::thread::sleep(Duration::from_millis(time));
            if problem.is_empty() { Ok(vec![at as u8 + 1]) } else { Err(Error::new(problem)) }
        });
        (got.ok().map(|body| body[0]), count.load(Ordering::SeqCst), begin.elapsed())
    }

    #[test]
    fn a_broken_connection_is_tried_again_and_a_clear_answer_is_not() {
        assert_eq!(tries(&[(0, LOST), (0, LOST), (0, "")]).0, Some(3));
        assert_eq!(tries(&[(0, "HTTP 503"), (0, "")]).0, Some(2));
        let (got, count, _) = tries(&[(0, "HTTP 404"), (0, "")]);
        assert_eq!((got, count), (None, 1));
        let (got, count, _) = tries(&[(0, LOST)]);
        assert_eq!((got, count), (None, TRIES));
    }

    #[test]
    fn a_silent_connection_does_not_hold_up_the_answer() {
        let (got, _, time) = tries(&[(3_000, LOST), (0, "")]);
        assert!(got == Some(2) && time < Duration::from_millis(1_500), "{time:?}");
        assert_eq!(tries(&[(150, ""), (3_000, "")]).0, Some(1));
    }

    #[test]
    fn a_long_answer_that_has_begun_is_not_asked_twice() {
        let count = Arc::new(AtomicUsize::new(0));
        let counted = count.clone();
        let got = first(Duration::from_millis(100), move |answers| {
            counted.fetch_add(1, Ordering::SeqCst);
            answers();
            std::thread::sleep(Duration::from_millis(400));
            Ok(vec![7])
        });
        assert_eq!((got.unwrap(), count.load(Ordering::SeqCst)), (vec![7], 1));
    }

    #[test]
    fn only_https_addresses_are_read() {
        assert_eq!(split("https://a.example/x?y=1#z"), Some(("a.example", 443, "/x?y=1".into())));
        assert_eq!(split("HTTPS://a.example"), Some(("a.example", 443, "/".into())));
        assert_eq!(split("https://a.example:8443?q"), Some(("a.example", 8443, "/?q".into())));
        for bad in ["http://a.example", "https://", "https://me@a.example", "https://a b", "https://a:99999", "file:///c:/x", "é", ""] {
            assert_eq!(split(bad), None, "{bad}");
        }
        assert_eq!(escaped("a b/é&"), "a%20b%2F%C3%A9%26");
    }
}
