//! USB spike: list readers, take screenshots, read chip security info and the
//! partition table, and flash an app image through the serial bootloader.
//! See README.md for usage and REPORT.md for what the owner still has to run.

mod flash;
mod image;
mod known;
mod partition;
mod real;
mod screenshot;

use flash::{Device, Stop};
use known::KnownBoards;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use std::{env, fs};

const USAGE: &str = "\
usage:
  usb-spike list
  usb-spike screenshot --port PORT [--count 50] [--tries 3] [--timeout-ms 5000] [--out screenshot.pbm]
  usb-spike info --port PORT [--known-boards known-boards.txt]
  usb-spike flash --port PORT --app APP.bin --boot-app0 boot_app0.bin
                  [--baud 460800] [--known-boards known-boards.txt]
                  [--dry-run | --i-read-the-usb-warning]";

const USB_WARNING: &str = "\
WARNING: the reader is locked to USB while it flashes.
- It sits in the ESP bootloader: the screen freezes and buttons do nothing.
- Do not unplug the cable, sleep the computer or close this tool until it
  prints `done`.
- If the write is cut, the reader may not start. Put it back in USB download
  mode (see REPORT.md for each model) and run the same command again.
- The tool stops before writing on secure boot, flash encryption, restricted
  download mode, a wrong chip, a different partition table, or a missing or
  different board tag.";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let opts = match Opts::parse(rest) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match cmd.as_str() {
        "list" => list(),
        "screenshot" => screenshot_cmd(&opts),
        "info" => info(&opts),
        "flash" => flash_cmd(&opts),
        _ => Err(Failure::Usage(format!("unknown command {cmd}"))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(e)) => {
            eprintln!("{e}\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Stop(s)) => {
            eprintln!("STOP: {s}");
            ExitCode::from(3)
        }
        Err(Failure::Error(e)) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

enum Failure {
    Usage(String),
    Stop(Stop),
    Error(String),
}

impl From<String> for Failure {
    fn from(e: String) -> Failure {
        Failure::Error(e)
    }
}

impl From<Stop> for Failure {
    fn from(s: Stop) -> Failure {
        Failure::Stop(s)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Opts {
    port: Option<String>,
    app: Option<PathBuf>,
    boot_app0: Option<PathBuf>,
    out: Option<PathBuf>,
    known_boards: Option<PathBuf>,
    count: Option<usize>,
    tries: Option<usize>,
    timeout_ms: Option<u64>,
    baud: Option<u32>,
    dry_run: bool,
    confirmed: bool,
}

impl Opts {
    fn parse(args: &[String]) -> Result<Opts, String> {
        let mut o = Opts::default();
        let mut it = args.iter();
        while let Some(flag) = it.next() {
            let mut value = || {
                it.next()
                    .cloned()
                    .ok_or_else(|| format!("{flag} needs a value"))
            };
            match flag.as_str() {
                "--port" => o.port = Some(value()?),
                "--app" => o.app = Some(value()?.into()),
                "--boot-app0" => o.boot_app0 = Some(value()?.into()),
                "--out" => o.out = Some(value()?.into()),
                "--known-boards" => o.known_boards = Some(value()?.into()),
                "--count" => o.count = Some(number(flag, &value()?)?),
                "--tries" => o.tries = Some(number(flag, &value()?)?),
                "--timeout-ms" => o.timeout_ms = Some(number(flag, &value()?)?),
                "--baud" => o.baud = Some(number(flag, &value()?)?),
                "--dry-run" => o.dry_run = true,
                "--i-read-the-usb-warning" => o.confirmed = true,
                other => return Err(format!("unknown option {other}")),
            }
        }
        if o.dry_run && o.confirmed {
            return Err("--dry-run writes nothing; drop --i-read-the-usb-warning".into());
        }
        Ok(o)
    }

    fn port(&self) -> Result<&str, Failure> {
        self.port
            .as_deref()
            .ok_or_else(|| Failure::Usage("--port is required".into()))
    }

    fn known_path(&self) -> PathBuf {
        self.known_boards
            .clone()
            .unwrap_or_else(|| "known-boards.txt".into())
    }
}

fn number<T: std::str::FromStr>(flag: &str, v: &str) -> Result<T, String> {
    v.parse().map_err(|_| format!("{flag}: not a number: {v}"))
}

fn list() -> Result<(), Failure> {
    let ports = real::ports()?;
    if ports.is_empty() {
        println!("no serial ports");
    }
    for p in ports {
        match p.usb {
            Some(u) => {
                let reader = u.vid == real::ESPRESSIF_VID && u.pid == real::USB_SERIAL_JTAG_PID;
                println!(
                    "{}  usb {:04x}:{:04x}  serial {}  manufacturer {}  product {}{}",
                    p.name,
                    u.vid,
                    u.pid,
                    u.serial_number.as_deref().unwrap_or("-"),
                    u.manufacturer.as_deref().unwrap_or("-"),
                    u.product.as_deref().unwrap_or("-"),
                    if reader {
                        "  <- Espressif USB-Serial/JTAG (likely a reader)"
                    } else {
                        ""
                    },
                );
            }
            None => println!("{}  not USB", p.name),
        }
    }
    Ok(())
}

fn screenshot_cmd(o: &Opts) -> Result<(), Failure> {
    let name = o.port()?;
    let count = o.count.unwrap_or(50);
    let tries = o.tries.unwrap_or(3).max(1);
    let timeout = Duration::from_millis(o.timeout_ms.unwrap_or(5000));
    let out = o.out.clone().unwrap_or_else(|| "screenshot.pbm".into());

    let port = real::open_console(name)?;
    let mut port = BufReader::new(port);
    // Boot log right after opening means opening the port reset the reader.
    let reset_seen = watch_for_boot(&mut port, Duration::from_millis(2000));
    println!(
        "opening the port reset the reader: {}",
        if reset_seen {
            "yes (boot log seen)"
        } else {
            "no boot log seen in 2 s"
        }
    );
    if reset_seen {
        println!("waiting 5 s for the app to start");
        screenshot::drain(&mut port, Duration::from_secs(5));
    }

    let started = Instant::now();
    let (stats, first) = screenshot::series(&mut port, count, tries, timeout, |i, r| match r {
        Ok(f) => println!("capture {i}: ok, {} bytes", f.len()),
        Err(e) => println!("capture {i}: failed: {e}"),
    });
    println!(
        "\n{} captures in {:.1} s: {} first try, {} after retry, {} failed after {tries} tries",
        stats.captures,
        started.elapsed().as_secs_f64(),
        stats.first_try,
        stats.after_retry,
        stats.failed
    );
    println!(
        "WCA-39 needed on this reader: {}",
        if stats.firmware_story_needed() {
            "yes"
        } else {
            "no"
        }
    );
    if let Some(frame) = first {
        match screenshot::panel_for(frame.len()) {
            Some((w, h, panel)) => {
                fs::write(&out, screenshot::to_pbm(&frame, w, h)).map_err(|e| e.to_string())?;
                println!("panel {panel}; saved {} as stored ({w}x{h})", out.display());
            }
            None => println!("unknown panel for {} bytes; nothing saved", frame.len()),
        }
    }
    Ok(())
}

fn watch_for_boot<P: std::io::Read>(port: &mut BufReader<P>, window: Duration) -> bool {
    use std::io::BufRead;
    let deadline = Instant::now() + window;
    let mut seen = false;
    let mut line = Vec::new();
    while Instant::now() < deadline {
        // A read timeout keeps the partial line, so split lines still match.
        match port.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) if line.ends_with(b"\n") => {
                let text = String::from_utf8_lossy(&line);
                print!("  boot? {text}");
                seen |= text.contains("ESP-ROM") || text.contains("rst:");
                line.clear();
            }
            _ => {}
        }
    }
    let rest = String::from_utf8_lossy(&line);
    seen | (rest.contains("ESP-ROM") || rest.contains("rst:"))
}

fn info(o: &Opts) -> Result<(), Failure> {
    let mut dev = real::connect(o.port()?, o.baud.unwrap_or(460_800))?;
    println!("chip {}", dev.chip());
    let sec = dev.security()?;
    println!(
        "security flags {:#x}  flash_crypt_cnt {:#x}\n  secure boot {}  flash encryption {}  restricted download {}",
        sec.flags,
        sec.flash_crypt_cnt,
        sec.secure_boot(),
        sec.flash_encryption(),
        sec.restricted_download()
    );
    if let Err(s) = flash::check_security(&sec) {
        println!("would STOP: {s}");
        dev.reset()?;
        return Ok(());
    }
    // After the security check: reading efuses fails in secure download mode.
    let di = dev.device_info()?;
    println!("revision {:?}  flash {:?}", di.revision, di.flash_size);
    println!("features {}", di.features.join(", "));
    println!("MAC {}", di.mac_address.as_deref().unwrap_or("unknown"));
    let table = dev.read(partition::TABLE_OFFSET, partition::TABLE_LEN)?;
    match partition::parse(&table) {
        Ok(entries) => {
            for e in &entries {
                println!("  {e}");
            }
            match partition::check(&entries) {
                Ok(()) => println!("partition table matches crossmx"),
                Err(e) => println!("would STOP: {e}"),
            }
        }
        Err(e) => println!("would STOP: {e}"),
    }
    let tag = flash::read_reader_tag(&mut dev)?;
    println!("board tag {}", tag.as_deref().unwrap_or("missing"));
    if let (Some(tag), Some(mac)) = (&tag, &di.mac_address) {
        record(&o.known_path(), mac, tag)?;
    }
    dev.reset()?;
    Ok(())
}

fn record(path: &Path, mac: &str, board: &str) -> Result<(), String> {
    let mut known = KnownBoards::load(path)?;
    known.record(mac, board);
    known.save(path)?;
    println!("recorded {mac} as {board} in {}", path.display());
    Ok(())
}

fn flash_cmd(o: &Opts) -> Result<(), Failure> {
    println!("{USB_WARNING}\n");
    if !o.dry_run && !o.confirmed {
        return Err(Stop::NotConfirmed.into());
    }
    let name = o.port()?;
    let app_path = o
        .app
        .as_ref()
        .ok_or_else(|| Failure::Usage("--app is required".into()))?;
    let boot_path = o
        .boot_app0
        .as_ref()
        .ok_or_else(|| Failure::Usage("--boot-app0 is required".into()))?;
    let read = |p: &Path| fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()));
    let image = image::AppImage::parse(read(app_path)?, partition::APP0_LEN)?;
    let boot = read(boot_path)?;
    flash::check_boot_app0(&boot)?;
    println!(
        "image: {} bytes, {}, board {}",
        image.bytes.len(),
        image.chip,
        image.board
    );

    let known_path = o.known_path();
    let mut known = KnownBoards::load(&known_path)?;
    let mut dev = real::connect(name, o.baud.unwrap_or(460_800))?;

    if o.dry_run {
        let result = flash::preflight(&mut dev, &image, &known);
        dev.reset()?;
        let checked = result?;
        println!(
            "dry run: all checks pass for MAC {} (reader tag {}); nothing written",
            checked.mac,
            checked
                .reader_tag
                .as_deref()
                .unwrap_or("missing, recorded MAC")
        );
        return Ok(());
    }

    match flash::flash(&mut dev, &image, &boot, &mut known, o.confirmed) {
        Ok(w) => {
            known.save(&known_path)?;
            let secs = w.app_time.as_secs_f64();
            println!(
                "app: {} bytes written and MD5-checked in {secs:.1} s ({:.0} KiB/s); boot_app0 written last",
                w.app_bytes,
                w.app_bytes as f64 / 1024.0 / secs.max(0.001)
            );
            dev.reset()?;
            println!("done");
            Ok(())
        }
        Err(s @ (Stop::Md5Mismatch { .. } | Stop::Device(_))) => {
            eprintln!(
                "The reader stays in the bootloader. Run the same command again; \
                 see REPORT.md to recover a cut write."
            );
            Err(s.into())
        }
        Err(s) => {
            dev.reset()?;
            Err(s.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn write_needs_the_confirmation_flag() {
        let o = Opts::parse(&args("--port p --app a --boot-app0 b")).unwrap();
        assert!(!o.confirmed && !o.dry_run);
        assert!(matches!(
            flash_cmd(&o),
            Err(Failure::Stop(Stop::NotConfirmed))
        ));
        let o = Opts::parse(&args("--port p --i-read-the-usb-warning")).unwrap();
        assert!(o.confirmed);
        assert!(Opts::parse(&args("--dry-run --i-read-the-usb-warning")).is_err());
        assert!(Opts::parse(&args("--yes")).is_err());
        assert!(Opts::parse(&args("--count x")).is_err());
    }

    /// Yields its chunks one per read, with a timeout between them.
    struct Chunks(Vec<&'static [u8]>, bool);

    impl std::io::Read for Chunks {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.1 = !self.1;
            if self.1 {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            if self.0.is_empty() {
                return Ok(0);
            }
            let c = self.0.remove(0);
            buf[..c.len()].copy_from_slice(c);
            Ok(c.len())
        }
    }

    #[test]
    fn boot_marker_split_by_a_timeout_is_seen() {
        let mut port = BufReader::new(Chunks(vec![b"ESP-R", b"OM:esp32c3\n"], false));
        assert!(watch_for_boot(&mut port, Duration::from_secs(1)));
        let mut port = BufReader::new(Chunks(vec![b"[INF] app\n"], false));
        assert!(!watch_for_boot(&mut port, Duration::from_secs(1)));
    }

    #[test]
    fn warning_says_usb_locked() {
        assert!(USB_WARNING.contains("locked to USB"));
    }
}
