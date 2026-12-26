//! `CMD:SCREENSHOT` over the USB serial port.
//!
//! The firmware answers `SCREENSHOT_START:<N>\n`, N raw framebuffer bytes and
//! `SCREENSHOT_END\n` (crossmx-reader `src/main.cpp`, CMD:SCREENSHOT). Log
//! lines share the stream, so the reader skips lines until the start marker.
//! A capture is good only when exactly N bytes come before the end marker.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::time::{Duration, Instant};

const START: &str = "SCREENSHOT_START:";
const END: &str = "SCREENSHOT_END";
/// Lines longer than this are raw bytes from an earlier capture, not logs.
const MAX_LINE: usize = 4096;
/// Far above any panel; guards against a garbled header.
const MAX_FRAME: usize = 1 << 20;

/// 1-bit framebuffer sizes of the supported panels (FreeInkDisplay.h).
pub fn panel_for(len: usize) -> Option<(u32, u32, &'static str)> {
    match len {
        48_000 => Some((800, 480, "X4 or X4 Pro, 800x480")),
        52_272 => Some((792, 528, "X3, 792x528")),
        _ => None,
    }
}

fn timed_out(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// Reads one line; partial data survives read timeouts until the deadline.
fn read_line<P: Read>(port: &mut BufReader<P>, deadline: Instant) -> Result<String, String> {
    let mut buf = Vec::new();
    loop {
        if Instant::now() >= deadline {
            return Err("timed out waiting for a line".into());
        }
        match port
            .by_ref()
            .take((MAX_LINE - buf.len()) as u64)
            .read_until(b'\n', &mut buf)
        {
            Ok(0) => return Err("port closed".into()),
            Ok(_) if buf.ends_with(b"\n") => {
                return Ok(String::from_utf8_lossy(&buf).trim_end().to_string());
            }
            Ok(_) if buf.len() >= MAX_LINE => buf.clear(),
            Ok(_) => {}
            Err(e) if timed_out(&e) => {}
            Err(e) => return Err(format!("read error: {e} ({:?})", e.kind())),
        }
    }
}

fn read_exact<P: Read>(
    port: &mut BufReader<P>,
    n: usize,
    deadline: Instant,
) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; n];
    let mut got = 0;
    while got < n {
        if Instant::now() >= deadline {
            return Err(format!("timed out after {got} of {n} bytes"));
        }
        match port.read(&mut out[got..]) {
            Ok(0) => return Err(format!("port closed after {got} of {n} bytes")),
            Ok(k) => got += k,
            Err(e) if timed_out(&e) => {}
            Err(e) => {
                return Err(format!(
                    "read error after {got} bytes: {e} ({:?})",
                    e.kind()
                ));
            }
        }
    }
    Ok(out)
}

/// Sends one request and reads one frame.
pub fn capture<P: Read + Write>(
    port: &mut BufReader<P>,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    let deadline = Instant::now() + timeout;
    let w = port.get_mut();
    w.write_all(b"CMD:SCREENSHOT\n")
        .map_err(|e| format!("write error: {e}"))?;
    w.flush().map_err(|e| format!("write error: {e}"))?;
    let n = loop {
        let line = read_line(port, deadline)?;
        if let Some(pos) = line.find(START) {
            let n: usize = line[pos + START.len()..]
                .trim()
                .parse()
                .map_err(|_| format!("bad header: {line}"))?;
            if n == 0 || n > MAX_FRAME {
                return Err(format!("bad frame size {n}"));
            }
            break n;
        }
    };
    let frame = read_exact(port, n, deadline)?;
    let end = read_line(port, deadline)?;
    if end != END {
        return Err(format!(
            "expected {END} after {n} bytes, got {:?}",
            truncate(&end)
        ));
    }
    Ok(frame)
}

fn truncate(s: &str) -> String {
    s.chars().take(40).collect()
}

/// Throws away input until the port is quiet, so a retry starts clean.
pub fn drain<P: Read>(port: &mut BufReader<P>, limit: Duration) {
    let deadline = Instant::now() + limit;
    let mut sink = [0u8; 4096];
    while Instant::now() < deadline {
        match port.read(&mut sink) {
            Ok(0) => return,
            Ok(_) => {}
            Err(e) if timed_out(&e) => return,
            Err(_) => return,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub captures: usize,
    pub first_try: usize,
    pub after_retry: usize,
    pub failed: usize,
    /// (capture, try, reason) for every failed try.
    pub errors: Vec<(usize, usize, String)>,
}

impl Stats {
    /// WCA-39 is needed when any capture still fails after all tries.
    pub fn firmware_story_needed(&self) -> bool {
        self.failed > 0
    }
}

/// Runs `count` captures with up to `tries` tries each. Returns the stats and
/// the first good frame.
pub fn series<P: Read + Write>(
    port: &mut BufReader<P>,
    count: usize,
    tries: usize,
    timeout: Duration,
    mut on_capture: impl FnMut(usize, &Result<Vec<u8>, String>),
) -> (Stats, Option<Vec<u8>>) {
    let mut stats = Stats {
        captures: count,
        ..Stats::default()
    };
    let mut first = None;
    for i in 1..=count {
        let mut ok = false;
        for t in 1..=tries {
            let result = capture(port, timeout);
            on_capture(i, &result);
            match result {
                Ok(frame) => {
                    if t == 1 {
                        stats.first_try += 1;
                    } else {
                        stats.after_retry += 1;
                    }
                    first.get_or_insert(frame);
                    ok = true;
                    break;
                }
                Err(why) => {
                    stats.errors.push((i, t, why));
                    drain(port, timeout);
                }
            }
        }
        if !ok {
            stats.failed += 1;
        }
    }
    (stats, first)
}

/// Writes a frame as a binary PBM, as stored (landscape rows).
/// Assumes a set bit is white, which is unverified on hardware.
pub fn to_pbm(frame: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = format!("P4\n{width} {height}\n").into_bytes();
    out.extend(frame.iter().map(|b| !b));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Answers each request with the next scripted reply; empty input reads
    /// as a timeout, like a quiet serial port.
    struct FakePort {
        replies: VecDeque<Vec<u8>>,
        pending: VecDeque<u8>,
        sent: Vec<u8>,
        closed: bool,
    }

    impl FakePort {
        fn new(replies: Vec<Vec<u8>>) -> BufReader<FakePort> {
            BufReader::new(FakePort {
                replies: replies.into(),
                pending: VecDeque::new(),
                sent: Vec::new(),
                closed: false,
            })
        }
    }

    impl Read for FakePort {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.pending.is_empty() {
                if self.closed {
                    return Ok(0);
                }
                return Err(io::ErrorKind::TimedOut.into());
            }
            let n = buf.len().min(self.pending.len());
            for b in buf.iter_mut().take(n) {
                *b = self.pending.pop_front().unwrap();
            }
            Ok(n)
        }
    }

    impl Write for FakePort {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.sent.extend_from_slice(buf);
            if buf.ends_with(b"\n") {
                match self.replies.pop_front() {
                    Some(r) => self.pending.extend(r),
                    None => self.closed = true,
                }
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn reply(n_header: usize, payload: &[u8], end: &str) -> Vec<u8> {
        let mut v = b"[INF] log line\n".to_vec();
        v.extend(format!("SCREENSHOT_START:{n_header}\n").bytes());
        v.extend_from_slice(payload);
        v.extend(end.bytes());
        v
    }

    fn good() -> Vec<u8> {
        reply(48_000, &vec![0x5A; 48_000], "SCREENSHOT_END\n")
    }

    const T: Duration = Duration::from_millis(50);

    #[test]
    fn good_capture_skips_logs() {
        let mut port = FakePort::new(vec![good()]);
        let frame = capture(&mut port, T).unwrap();
        assert_eq!(frame.len(), 48_000);
        assert_eq!(port.get_ref().sent, b"CMD:SCREENSHOT\n");
        assert_eq!(panel_for(frame.len()).unwrap().0, 800);
    }

    #[test]
    fn crlf_end_is_accepted() {
        let mut port = FakePort::new(vec![reply(4, b"abcd", "SCREENSHOT_END\r\n")]);
        assert_eq!(capture(&mut port, T).unwrap(), b"abcd");
    }

    #[test]
    fn extra_or_missing_bytes_fail() {
        let mut extra = FakePort::new(vec![reply(4, b"abcde", "SCREENSHOT_END\n")]);
        assert!(capture(&mut extra, T).is_err());
        let mut short = FakePort::new(vec![reply(4, b"abc", "SCREENSHOT_END\n")]);
        assert!(capture(&mut short, T).is_err());
        let mut no_end = FakePort::new(vec![reply(4, b"abcd", "")]);
        assert!(capture(&mut no_end, T).is_err());
        let mut silent = FakePort::new(vec![Vec::new()]);
        assert!(capture(&mut silent, T).unwrap_err().contains("timed out"));
    }

    #[test]
    fn closed_port_is_reported() {
        let mut port = FakePort::new(vec![]);
        assert_eq!(capture(&mut port, T).unwrap_err(), "port closed");
    }

    #[test]
    fn series_counts_first_try_retry_and_failure() {
        let bad = reply(4, b"abc", "SCREENSHOT_END\n");
        let replies = vec![
            good(),
            bad.clone(),
            good(),
            bad.clone(),
            bad.clone(),
            bad.clone(),
        ];
        let mut port = FakePort::new(replies);
        let (stats, first) = series(&mut port, 3, 3, T, |_, _| {});
        assert_eq!(stats.first_try, 1);
        assert_eq!(stats.after_retry, 1);
        assert_eq!(stats.failed, 1);
        assert_eq!(stats.errors.len(), 4);
        assert!(stats.firmware_story_needed());
        assert_eq!(first.unwrap().len(), 48_000);
    }

    #[test]
    fn panels_and_pbm() {
        assert_eq!(panel_for(52_272).unwrap().1, 528);
        assert!(panel_for(1000).is_none());
        let pbm = to_pbm(&[0xFF, 0x00], 8, 2);
        assert_eq!(pbm, b"P4\n8 2\n\x00\xFF");
    }
}
