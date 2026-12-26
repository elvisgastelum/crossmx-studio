//! HTTP client for one reader.
//!
//! The reader serves one request at a time. While a transfer runs it answers
//! nothing else, so a status request then ends in [`Error::Timeout`]
//! (`docs/webserver-endpoints.md`, "Transfer progress and status polling").

use std::error::Error as StdError;
use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::time::Duration;

use crate::status::{PLUGIN_NAME, Status};

/// The reader's HTTP port.
pub const HTTP_PORT: u16 = 80;

/// A status reply is well under 1 KiB; anything larger is not a reader.
const MAX_STATUS_BYTES: usize = 16 * 1024;

/// Why a request to a reader failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The typed text is not an address or name.
    InvalidAddress(String),
    /// The name did not resolve to an address.
    NameNotFound(String),
    /// A reader that answered before can no longer be connected to. The
    /// reader leaves Wi-Fi when File Transfer closes.
    FileScreenClosed,
    /// No answer in time. A busy reader (a transfer is running) also ends here.
    Timeout,
    /// Nothing listens on that address.
    Refused,
    /// No route to that address.
    Unreachable,
    /// Something answered, but not as a reader does.
    NotAReader(String),
    /// A known reader answered with this HTTP status.
    HttpStatus(u16),
    /// Another network failure.
    Network(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAddress(text) => write!(f, "not an address: {text:?}"),
            Self::NameNotFound(name) => write!(f, "{name} was not found"),
            Self::FileScreenClosed => f.write_str("File Transfer is closed on the reader"),
            Self::Timeout => f.write_str("the reader did not answer in time"),
            Self::Refused => f.write_str("the connection was refused"),
            Self::Unreachable => f.write_str("the address cannot be reached"),
            Self::NotAReader(why) => write!(f, "not a reader: {why}"),
            Self::HttpStatus(code) => write!(f, "the reader answered with HTTP {code}"),
            Self::Network(why) => write!(f, "network error: {why}"),
        }
    }
}

impl StdError for Error {}

/// Request timeouts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientOptions {
    pub connect_timeout: Duration,
    /// Whole request, from connect to the last body byte.
    pub timeout: Duration,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(3),
            timeout: Duration::from_secs(5),
        }
    }
}

/// A typed address: an IP or a name, with an optional port and `http://`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub host: String,
    pub port: u16,
}

impl FromStr for Address {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        let invalid = || Error::InvalidAddress(text.to_owned());
        let rest = text.trim();
        let rest = match rest.get(..7) {
            Some(scheme) if scheme.eq_ignore_ascii_case("http://") => &rest[7..],
            _ => rest,
        };
        let authority = rest.split('/').next().unwrap_or_default();
        if authority.is_empty() {
            return Err(invalid());
        }
        if let Ok(addr) = authority.parse::<SocketAddr>() {
            return Ok(Self {
                host: addr.ip().to_string(),
                port: addr.port(),
            });
        }
        let bare = authority.trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = bare.parse::<IpAddr>() {
            return Ok(Self {
                host: ip.to_string(),
                port: HTTP_PORT,
            });
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().map_err(|_| invalid())?),
            None => (authority, HTTP_PORT),
        };
        let name_ok = !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
        if !name_ok || port == 0 {
            return Err(invalid());
        }
        Ok(Self {
            host: host.to_owned(),
            port,
        })
    }
}

impl Address {
    /// Resolves a name with the system resolver, which also answers `.local`
    /// names on most systems. Prefers IPv4, as the reader has no IPv6.
    pub async fn resolve(&self) -> Result<SocketAddr, Error> {
        if let Ok(ip) = self.host.parse::<IpAddr>() {
            return Ok(SocketAddr::new(ip, self.port));
        }
        let not_found = || Error::NameNotFound(self.host.clone());
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((self.host.as_str(), self.port))
            .await
            .map_err(|_| not_found())?
            .collect();
        addrs
            .iter()
            .find(|a| a.is_ipv4())
            .or_else(|| addrs.first())
            .copied()
            .ok_or_else(not_found)
    }
}

/// Talks to the reader at one HTTP address.
#[derive(Clone, Debug)]
pub struct Client {
    http: reqwest::Client,
    addr: SocketAddr,
    /// The address answered as a reader before, so a lost connection means
    /// File Transfer closed.
    known_reader: bool,
}

impl Client {
    /// A client for an address that may not be a reader.
    pub fn new(addr: SocketAddr, options: &ClientOptions) -> Result<Self, Error> {
        Self::build(addr, options, false)
    }

    /// A client for an address that answered as a reader.
    pub fn for_reader(addr: SocketAddr, options: &ClientOptions) -> Result<Self, Error> {
        Self::build(addr, options, true)
    }

    fn build(addr: SocketAddr, options: &ClientOptions, known_reader: bool) -> Result<Self, Error> {
        let http = reqwest::Client::builder()
            // A reader is on the local network; a system proxy cannot reach it.
            .no_proxy()
            .connect_timeout(options.connect_timeout)
            .timeout(options.timeout)
            .build()
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(Self {
            http,
            addr,
            known_reader,
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// "http://<ip>:<port>".
    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// `GET /api/status?plugin=crossmx-studio`.
    pub async fn status(&self) -> Result<Status, Error> {
        let url = format!("{}/api/status?plugin={PLUGIN_NAME}", self.base_url());
        let mut response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| self.error(&e))?;
        let code = response.status();
        if !code.is_success() {
            return Err(if self.known_reader {
                Error::HttpStatus(code.as_u16())
            } else {
                Error::NotAReader(format!("/api/status answered HTTP {}", code.as_u16()))
            });
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| self.error(&e))? {
            if body.len() + chunk.len() > MAX_STATUS_BYTES {
                return Err(Error::NotAReader("the status reply is too large".into()));
            }
            body.extend_from_slice(&chunk);
        }
        Status::parse(&body).map_err(|why| Error::NotAReader(why.to_string()))
    }

    fn error(&self, error: &reqwest::Error) -> Error {
        // The reader's network stack accepts connections even during a
        // transfer, so a known reader that cannot be connected to has left
        // Wi-Fi. A busy one connects and then times out.
        if self.known_reader && error.is_connect() {
            return Error::FileScreenClosed;
        }
        classify(error)
    }
}

fn classify(error: &reqwest::Error) -> Error {
    if error.is_timeout() {
        return Error::Timeout;
    }
    let mut source = error.source();
    while let Some(cause) = source {
        if let Some(io) = cause.downcast_ref::<io::Error>() {
            match io.kind() {
                io::ErrorKind::ConnectionRefused => return Error::Refused,
                io::ErrorKind::HostUnreachable | io::ErrorKind::NetworkUnreachable => {
                    return Error::Unreachable;
                }
                io::ErrorKind::TimedOut => return Error::Timeout,
                _ => {}
            }
        }
        source = cause.source();
    }
    Error::Network(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(text: &str) -> Result<(String, u16), Error> {
        text.parse::<Address>().map(|a| (a.host, a.port))
    }

    #[test]
    fn typed_addresses() {
        let ok = |host: &str, port| Ok((host.to_owned(), port));
        assert_eq!(addr("192.168.1.9"), ok("192.168.1.9", 80));
        assert_eq!(addr(" 192.168.1.9:8080 "), ok("192.168.1.9", 8080));
        assert_eq!(addr("http://192.168.4.1/"), ok("192.168.4.1", 80));
        assert_eq!(addr("crosspoint.local"), ok("crosspoint.local", 80));
        assert_eq!(addr("http://crosspoint:81/files"), ok("crosspoint", 81));
        assert_eq!(addr("[fe80::1]:80"), ok("fe80::1", 80));
    }

    #[test]
    fn bad_addresses() {
        for text in ["", "  ", "http://", "host:port", "a b", "host:0", "x:99999"] {
            assert_eq!(
                addr(text),
                Err(Error::InvalidAddress(text.to_owned())),
                "{text:?}"
            );
        }
    }

    #[tokio::test]
    async fn ip_needs_no_lookup() {
        let a: Address = "10.0.0.2:81".parse().unwrap();
        assert_eq!(a.resolve().await.unwrap(), "10.0.0.2:81".parse().unwrap());
    }
}
