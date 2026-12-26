//! A fake crossmx reader for tests and local runs.
//!
//! It serves the file transfer endpoints, UDP discovery and the mDNS service
//! the way the firmware does (`docs/webserver-endpoints.md` and
//! `src/network/CrossPointWebServer.cpp` in crossmx-reader), from a folder that
//! stands in for the SD card. Like the reader, it handles one request at a
//! time: while an upload or download runs, other requests and discovery wait.
//!
//! ```no_run
//! # async fn run() -> std::io::Result<()> {
//! use studio_fake_reader::{FakeReader, Fault, FaultRule, Profile};
//!
//! let reader = FakeReader::builder().profile(Profile::x3()).start().await?;
//! reader.inject(FaultRule::new(Fault::Status(500)).on("/upload").times(1));
//! println!("{} serves {}", reader.base_url(), reader.sd_root().display());
//! # Ok(())
//! # }
//! ```

mod discovery;
mod fault;
mod files;
mod fonts;
mod http;
mod manage;
mod profile;
mod sd;
mod server;
mod settings;
mod status;
mod upload;
mod wireless_update;

pub use discovery::{
    DISCOVERY_PORT, DISCOVERY_REQUEST, MDNS_INSTANCE, MDNS_SERVICE_TYPE, discovery_reply,
};
pub use fault::{Fault, FaultRule};
pub use profile::Profile;
pub use server::{FakeReader, FakeReaderBuilder};
