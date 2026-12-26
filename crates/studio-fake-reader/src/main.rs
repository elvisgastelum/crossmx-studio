//! Runs a fake reader on the network until Enter is pressed.

use std::net::IpAddr;
use std::process::ExitCode;

use studio_fake_reader::{DISCOVERY_PORT, FakeReader, Profile};

const USAGE: &str = "\
Usage: studio-fake-reader [options]

  --profile x3|x4|x4pro|unknown  Board to act as (default x4)
  --bind IP                      Address to listen on (default 0.0.0.0)
  --port N                       HTTP port, 0 for a free one (default 0)
  --discovery-port N             UDP discovery port (default 8134)
  --hostname NAME                Name in discovery and mDNS (default crosspoint)
  --sd DIR                       Folder to serve as the SD card (default: a new temporary folder)
  --no-mdns                      Do not advertise _crosspoint._tcp";

#[tokio::main]
async fn main() -> ExitCode {
    let builder = match parse(std::env::args().skip(1)) {
        Ok(builder) => builder,
        Err(message) => {
            eprintln!("{message}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let reader = match builder.start().await {
        Ok(reader) => reader,
        Err(error) => {
            eprintln!("Could not start the fake reader: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "Fake {} reader at {}, discovery on UDP {}, SD card {}",
        reader.profile().device,
        reader.base_url(),
        reader.discovery_addr(),
        reader.sd_root().display()
    );
    println!("Press Enter to stop.");
    // Dropping the reader at the end removes a temporary SD folder.
    let _ = tokio::task::spawn_blocking(|| std::io::stdin().read_line(&mut String::new())).await;
    ExitCode::SUCCESS
}

fn parse(
    mut args: impl Iterator<Item = String>,
) -> Result<studio_fake_reader::FakeReaderBuilder, String> {
    let mut builder = FakeReader::builder()
        .bind(IpAddr::from([0, 0, 0, 0]))
        .discovery_port(DISCOVERY_PORT)
        .mdns(true);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        builder = match arg.as_str() {
            "--profile" => builder.profile(match value()?.as_str() {
                "x3" => Profile::x3(),
                "x4" => Profile::x4(),
                "x4pro" => Profile::x4_pro(),
                "unknown" => Profile::unknown(),
                other => return Err(format!("Unknown profile: {other}")),
            }),
            "--bind" => builder.bind(value()?.parse().map_err(|_| "Invalid --bind address")?),
            "--port" => builder.http_port(value()?.parse().map_err(|_| "Invalid --port")?),
            "--discovery-port" => {
                builder.discovery_port(value()?.parse().map_err(|_| "Invalid --discovery-port")?)
            }
            "--hostname" => builder.hostname(&value()?),
            "--sd" => builder.sd_root(value()?),
            "--no-mdns" => builder.mdns(false),
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("Unknown option: {other}")),
        };
    }
    Ok(builder)
}
