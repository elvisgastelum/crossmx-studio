//! Finds readers on the network and tells them apart.
//!
//! A reader in File Transfer answers `hello` on UDP 8134 with
//! `crosspoint (on <hostname>);<ws port>` and advertises `_crosspoint._tcp`
//! over mDNS (`docs/webserver-endpoints.md` in crossmx-reader). Neither names
//! the board, so every address found is then asked for `/api/status`.
//!
//! ```no_run
//! # async fn run() {
//! use studio_protocol::discovery::{Options, find_readers};
//!
//! for reader in find_readers(&Options::default()).await {
//!     println!("{} at {}", reader.status.device.as_deref().unwrap_or("?"), reader.http);
//! }
//! # }
//! ```

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use mdns_sd::{HostnameResolutionEvent, ServiceDaemon, ServiceEvent};
use tokio::net::UdpSocket;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout_at};

use crate::client::{Address, Client, ClientOptions, Error, HTTP_PORT};
use crate::status::{Board, Status, Support};

/// The reader's UDP discovery port.
pub const DISCOVERY_PORT: u16 = 8134;
/// The only datagram the reader answers.
pub const DISCOVERY_REQUEST: &[u8] = b"hello";
/// The reader's address in its own hotspot.
pub const HOTSPOT_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 4, 1);
pub const MDNS_SERVICE_TYPE: &str = "_crosspoint._tcp.local.";
/// The reader's mDNS hostname, also used in Calibre Wireless mode, which
/// advertises no service.
pub const MDNS_HOSTNAME: &str = "crosspoint.local.";

/// The reader names itself `CrossPoint-Reader-<MAC>` when it joins Wi-Fi
/// (`WifiSelectionActivity.cpp`).
const MAC_HOSTNAME_PREFIX: &str = "CrossPoint-Reader-";
const REPLY_PREFIX: &str = "crosspoint (on ";

/// How an address was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// Answered `hello` on UDP.
    Udp,
    /// Answered `hello` at the hotspot address.
    Hotspot,
    /// Found over mDNS.
    Mdns,
    /// Typed by the user.
    Typed,
}

/// A reader address found by discovery, before its status is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The HTTP server.
    pub http: SocketAddr,
    pub hostname: Option<String>,
    /// WebSocket upload port.
    pub ws_port: Option<u16>,
    pub source: Source,
}

/// One more address to send `hello` to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    /// Where to send `hello`.
    pub discovery: SocketAddr,
    /// The HTTP port of a reader that answers there.
    pub http_port: u16,
}

/// What a search tries.
#[derive(Clone, Debug)]
pub struct Options {
    /// How long to wait for replies.
    pub wait: Duration,
    /// Broadcast `hello` on every IPv4 network interface.
    pub interfaces: bool,
    /// Send `hello` to the hotspot address 192.168.4.1.
    pub hotspot: bool,
    /// Browse `_crosspoint._tcp` and look up `crosspoint.local`.
    pub mdns: bool,
    /// Further addresses to send `hello` to.
    pub probes: Vec<Probe>,
    /// For the status requests.
    pub client: ClientOptions,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            wait: Duration::from_secs(2),
            interfaces: true,
            hotspot: true,
            mdns: true,
            probes: Vec::new(),
            client: ClientOptions::default(),
        }
    }
}

/// What tells one reader from another, best first.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Identity {
    /// `deviceId` for this app's plugin name.
    DeviceId(String),
    /// The Wi-Fi MAC address from the discovery hostname.
    Mac([u8; 6]),
    /// The eFuse serial.
    Serial(String),
}

impl fmt::Display for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeviceId(id) => f.write_str(id),
            Self::Mac(mac) => {
                let hex: Vec<String> = mac.iter().map(|b| format!("{b:02x}")).collect();
                f.write_str(&hex.join(":"))
            }
            Self::Serial(serial) => f.write_str(serial),
        }
    }
}

/// A reader that answered `/api/status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reader {
    pub http: SocketAddr,
    pub hostname: Option<String>,
    pub ws_port: Option<u16>,
    /// Every way it was found, sorted.
    pub sources: Vec<Source>,
    pub status: Status,
}

impl Reader {
    /// `None` when the reader sends no `deviceId`, its hostname holds no MAC
    /// and it has no serial. Such readers are never merged with others.
    pub fn identity(&self) -> Option<Identity> {
        if let Some(id) = &self.status.device_id {
            return Some(Identity::DeviceId(id.clone()));
        }
        if let Some(mac) = self.hostname.as_deref().and_then(mac_from_hostname) {
            return Some(Identity::Mac(mac));
        }
        self.status.serial.clone().map(Identity::Serial)
    }

    pub fn board(&self) -> Board {
        self.status.board()
    }

    pub fn support(&self) -> Support {
        self.status.support()
    }

    /// A client whose lost connections mean File Transfer closed.
    pub fn client(&self, options: &ClientOptions) -> Result<Client, Error> {
        Client::for_reader(self.http, options)
    }

    fn absorb(&mut self, other: Reader) {
        if self
            .hostname
            .as_deref()
            .and_then(mac_from_hostname)
            .is_none()
            && other.hostname.is_some()
        {
            self.hostname = other.hostname;
        }
        self.ws_port = self.ws_port.or(other.ws_port);
        self.sources.extend(other.sources);
        self.sources.sort();
        self.sources.dedup();
    }
}

/// The MAC in a `CrossPoint-Reader-AABBCCDDEEFF` hostname.
pub fn mac_from_hostname(hostname: &str) -> Option<[u8; 6]> {
    let hex = hostname.strip_prefix(MAC_HOSTNAME_PREFIX)?;
    if hex.len() != 12 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut mac = [0u8; 6];
    for (i, byte) in mac.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(mac)
}

/// Reads a discovery reply: the hostname and WebSocket port.
pub fn parse_reply(reply: &[u8]) -> Option<(String, Option<u16>)> {
    let text = std::str::from_utf8(reply).ok()?;
    let rest = text.strip_prefix(REPLY_PREFIX)?;
    let (hostname, ws) = rest.rsplit_once(");")?;
    if hostname.is_empty() {
        return None;
    }
    Some((hostname.to_owned(), ws.trim().parse().ok()))
}

/// Searches for readers and reads each one's status. Readers with the same
/// identity, or at the same address, are merged; unreachable ones are left out.
pub async fn find_readers(options: &Options) -> Vec<Reader> {
    identify_all(discover(options).await, &options.client).await
}

/// Searches for reader addresses for `options.wait`. Each address is listed
/// once per way it was found.
pub async fn discover(options: &Options) -> Vec<Found> {
    let deadline = Instant::now() + options.wait;
    let mdns = async {
        if options.mdns {
            mdns_search(deadline).await
        } else {
            Vec::new()
        }
    };
    let (mut found, from_mdns) = tokio::join!(udp_search(options, deadline), mdns);
    found.extend(from_mdns);
    found
}

/// Reads the status of a typed address or name.
pub async fn identify_address(text: &str, options: &ClientOptions) -> Result<Reader, Error> {
    let address: Address = text.parse()?;
    let http = address.resolve().await?;
    let hostname = address
        .host
        .parse::<IpAddr>()
        .is_err()
        .then_some(address.host);
    identify(
        Found {
            http,
            hostname,
            ws_port: None,
            source: Source::Typed,
        },
        options,
    )
    .await
}

/// Reads the status at a found address.
pub async fn identify(found: Found, options: &ClientOptions) -> Result<Reader, Error> {
    let status = Client::new(found.http, options)?.status().await?;
    Ok(Reader {
        http: found.http,
        hostname: found.hostname,
        ws_port: found.ws_port,
        sources: vec![found.source],
        status,
    })
}

/// Reads the status of every address once, then merges the readers.
pub async fn identify_all(found: Vec<Found>, options: &ClientOptions) -> Vec<Reader> {
    // One request per address: the reader answers one request at a time.
    let mut by_addr: Vec<(Found, Vec<Source>)> = Vec::new();
    for f in found {
        match by_addr.iter_mut().find(|(seen, _)| seen.http == f.http) {
            Some((seen, sources)) => {
                if seen
                    .hostname
                    .as_deref()
                    .and_then(mac_from_hostname)
                    .is_none()
                    && f.hostname.is_some()
                {
                    seen.hostname = f.hostname;
                }
                seen.ws_port = seen.ws_port.or(f.ws_port);
                sources.push(f.source);
            }
            None => {
                let source = f.source;
                by_addr.push((f, vec![source]));
            }
        }
    }
    let mut tasks = JoinSet::new();
    for (f, sources) in by_addr {
        let options = options.clone();
        tasks.spawn(async move {
            let mut reader = identify(f, &options).await.ok()?;
            reader.sources = sources;
            reader.sources.sort();
            reader.sources.dedup();
            Some(reader)
        });
    }
    let mut readers = Vec::new();
    while let Some(result) = tasks.join_next().await {
        if let Ok(Some(reader)) = result {
            readers.push(reader);
        }
    }
    readers.sort_by_key(|r| r.http);
    merge(readers)
}

/// Merges entries for the same reader: the same identity or the same HTTP
/// address. Readers without an identity at different addresses stay apart.
pub fn merge(readers: Vec<Reader>) -> Vec<Reader> {
    let mut merged: Vec<Reader> = Vec::new();
    for reader in readers {
        let identity = reader.identity();
        let same = merged.iter_mut().find(|seen| {
            seen.http == reader.http || (identity.is_some() && seen.identity() == identity)
        });
        match same {
            Some(seen) => seen.absorb(reader),
            None => merged.push(reader),
        }
    }
    merged
}

/// Where one socket sends `hello`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    dest: SocketAddr,
    http_port: u16,
    source: Source,
    /// Replies come from other addresses than `dest`.
    broadcast: bool,
}

/// Sockets to open, by local address, and where each sends `hello`.
fn plan(options: &Options, interfaces: &[(Ipv4Addr, Ipv4Addr)]) -> Vec<(IpAddr, Vec<Target>)> {
    let any = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let mut plan: Vec<(IpAddr, Vec<Target>)> = Vec::new();
    if options.interfaces {
        for &(ip, broadcast) in interfaces {
            plan.push((
                IpAddr::V4(ip),
                vec![Target {
                    dest: SocketAddr::from((broadcast, DISCOVERY_PORT)),
                    http_port: HTTP_PORT,
                    source: Source::Udp,
                    broadcast: true,
                }],
            ));
        }
    }
    let mut direct = Vec::new();
    if options.hotspot {
        direct.push(Target {
            dest: SocketAddr::from((HOTSPOT_IP, DISCOVERY_PORT)),
            http_port: HTTP_PORT,
            source: Source::Hotspot,
            broadcast: false,
        });
    }
    direct.extend(options.probes.iter().map(|p| Target {
        dest: p.discovery,
        http_port: p.http_port,
        source: Source::Udp,
        broadcast: false,
    }));
    if !direct.is_empty() {
        plan.push((any, direct));
    }
    plan
}

/// IPv4 interfaces that can broadcast: (address, broadcast address).
fn broadcast_interfaces() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for interface in interfaces {
        if let if_addrs::IfAddr::V4(v4) = interface.addr
            && !v4.ip.is_loopback()
            && let Some(broadcast) = v4.broadcast
            && !out.contains(&(v4.ip, broadcast))
        {
            out.push((v4.ip, broadcast));
        }
    }
    out
}

async fn udp_search(options: &Options, deadline: Instant) -> Vec<Found> {
    let interfaces = if options.interfaces {
        broadcast_interfaces()
    } else {
        Vec::new()
    };
    let mut tasks = JoinSet::new();
    for (local, targets) in plan(options, &interfaces) {
        tasks.spawn(ask(local, targets, deadline));
    }
    let mut found = Vec::new();
    while let Some(result) = tasks.join_next().await {
        if let Ok(mut list) = result {
            found.append(&mut list);
        }
    }
    found
}

/// Sends `hello` to each target from one socket and collects replies.
async fn ask(local: IpAddr, targets: Vec<Target>, deadline: Instant) -> Vec<Found> {
    let Ok(socket) = UdpSocket::bind((local, 0)).await else {
        return Vec::new();
    };
    if targets.iter().any(|t| t.broadcast) && socket.set_broadcast(true).is_err() {
        return Vec::new();
    }
    for target in &targets {
        // An address off this network fails to send; the rest still go out.
        let _ = socket.send_to(DISCOVERY_REQUEST, target.dest).await;
    }
    let mut found: Vec<Found> = Vec::new();
    let mut buf = [0u8; 256];
    loop {
        let (len, from) = match timeout_at(deadline, socket.recv_from(&mut buf)).await {
            Err(_) => break,
            Ok(Ok(reply)) => reply,
            // On Windows an ICMP "port unreachable" fails the next read.
            Ok(Err(_)) => continue,
        };
        let Some((hostname, ws_port)) = parse_reply(&buf[..len]) else {
            continue;
        };
        let target = targets.iter().find(|t| t.dest == from).or_else(|| {
            targets
                .iter()
                .find(|t| t.broadcast && t.dest.port() == from.port())
        });
        let Some(target) = target else {
            continue;
        };
        let entry = Found {
            http: SocketAddr::new(from.ip(), target.http_port),
            hostname: Some(hostname),
            ws_port,
            source: target.source,
        };
        if !found.contains(&entry) {
            found.push(entry);
        }
    }
    found
}

async fn mdns_search(deadline: Instant) -> Vec<Found> {
    let Ok(daemon) = ServiceDaemon::new() else {
        return Vec::new();
    };
    let found = mdns_collect(&daemon, deadline).await;
    let _ = daemon.shutdown();
    found
}

async fn mdns_collect(daemon: &ServiceDaemon, deadline: Instant) -> Vec<Found> {
    let mut services = daemon.browse(MDNS_SERVICE_TYPE).ok();
    let wait_ms = deadline
        .saturating_duration_since(Instant::now())
        .as_millis();
    let mut hosts = daemon
        .resolve_hostname(
            MDNS_HOSTNAME,
            Some(u64::try_from(wait_ms).unwrap_or(u64::MAX)),
        )
        .ok();
    let mut found = Vec::new();
    while services.is_some() || hosts.is_some() {
        let event = async {
            tokio::select! {
                event = next(services.as_ref()) => Event::Service(event),
                event = next(hosts.as_ref()) => Event::Host(event),
            }
        };
        let Ok(event) = timeout_at(deadline, event).await else {
            break;
        };
        match event {
            Event::Service(None) => services = None,
            Event::Host(None) => hosts = None,
            Event::Service(Some(ServiceEvent::ServiceResolved(service))) => {
                let ws = service.get_property_val_str("ws");
                let addrs = service.addresses.iter().map(|a| a.to_ip_addr());
                push_new(
                    &mut found,
                    from_mdns(&service.host, service.port, addrs, ws),
                );
            }
            Event::Host(Some(HostnameResolutionEvent::AddressesFound(host, addrs))) => {
                let addrs = addrs.iter().map(|a| a.to_ip_addr());
                push_new(&mut found, from_mdns(&host, HTTP_PORT, addrs, None));
            }
            Event::Service(Some(_)) | Event::Host(Some(_)) => {}
        }
    }
    found
}

/// The next event; `None` once the channel closes. Waits forever without one.
async fn next<T>(receiver: Option<&mdns_sd::Receiver<T>>) -> Option<T> {
    match receiver {
        Some(receiver) => receiver.recv_async().await.ok(),
        None => std::future::pending().await,
    }
}

enum Event {
    Service(Option<ServiceEvent>),
    Host(Option<HostnameResolutionEvent>),
}

fn push_new(found: &mut Vec<Found>, entries: Vec<Found>) {
    for entry in entries {
        if !found.contains(&entry) {
            found.push(entry);
        }
    }
}

/// One entry per IPv4 address of an mDNS answer; the reader has no IPv6.
fn from_mdns(
    host: &str,
    port: u16,
    addrs: impl Iterator<Item = IpAddr>,
    ws: Option<&str>,
) -> Vec<Found> {
    let hostname = host.trim_end_matches('.').trim_end_matches(".local");
    let hostname = (!hostname.is_empty()).then(|| hostname.to_owned());
    let ws_port = ws.and_then(|ws| ws.parse().ok());
    let mut out: Vec<Found> = addrs
        .filter(IpAddr::is_ipv4)
        .map(|ip| Found {
            http: SocketAddr::new(ip, port),
            hostname: hostname.clone(),
            ws_port,
            source: Source::Mdns,
        })
        .collect();
    out.sort_by_key(|f| f.http);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(http: &str, hostname: Option<&str>, status: Status) -> Reader {
        Reader {
            http: http.parse().unwrap(),
            hostname: hostname.map(str::to_owned),
            ws_port: None,
            sources: vec![Source::Udp],
            status,
        }
    }

    fn with_id(id: &str) -> Status {
        Status {
            device_id: Some(id.into()),
            ..Status::default()
        }
    }

    #[test]
    fn reply_gives_hostname_and_ws_port() {
        assert_eq!(
            parse_reply(b"crosspoint (on CrossPoint-Reader-A1B2C3D4E5F6);81"),
            Some(("CrossPoint-Reader-A1B2C3D4E5F6".into(), Some(81)))
        );
        assert_eq!(
            parse_reply(b"crosspoint (on host (2));9001"),
            Some(("host (2)".into(), Some(9001)))
        );
        assert_eq!(
            parse_reply(b"crosspoint (on crosspoint);"),
            Some(("crosspoint".into(), None))
        );
        assert_eq!(parse_reply(b"hello"), None);
        assert_eq!(parse_reply(b"crosspoint (on );81"), None);
        assert_eq!(parse_reply(b"\xff\xfe"), None);
    }

    #[test]
    fn mac_only_from_reader_hostnames() {
        assert_eq!(
            mac_from_hostname("CrossPoint-Reader-A1B2C3D4E5F6"),
            Some([0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6])
        );
        assert_eq!(mac_from_hostname("crosspoint"), None);
        assert_eq!(mac_from_hostname("CrossPoint-Reader-A1B2"), None);
        assert_eq!(mac_from_hostname("CrossPoint-Reader-A1B2C3D4E5GG"), None);
        assert_eq!(
            Identity::Mac([0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6]).to_string(),
            "a1:b2:c3:d4:e5:f6"
        );
    }

    #[test]
    fn identity_prefers_device_id_then_mac_then_serial() {
        let mac = Some("CrossPoint-Reader-000000000001");
        let both = Status {
            device_id: Some("id".into()),
            serial: Some("SN".into()),
            ..Status::default()
        };
        assert_eq!(
            reader("1.1.1.1:80", mac, both).identity(),
            Some(Identity::DeviceId("id".into()))
        );
        let serial = Status {
            serial: Some("SN".into()),
            ..Status::default()
        };
        assert_eq!(
            reader("1.1.1.1:80", mac, serial.clone()).identity(),
            Some(Identity::Mac([0, 0, 0, 0, 0, 1]))
        );
        assert_eq!(
            reader("1.1.1.1:80", Some("crosspoint"), serial).identity(),
            Some(Identity::Serial("SN".into()))
        );
        assert_eq!(
            reader("1.1.1.1:80", None, Status::default()).identity(),
            None
        );
    }

    #[test]
    fn same_identity_merges_and_keeps_the_mac_hostname() {
        let mut udp = reader(
            "10.0.0.5:80",
            Some("CrossPoint-Reader-000000000001"),
            with_id("a"),
        );
        udp.ws_port = Some(81);
        let mut mdns = reader("10.0.0.6:80", Some("crosspoint"), with_id("a"));
        mdns.sources = vec![Source::Mdns];
        let merged = merge(vec![udp, mdns]);
        assert_eq!(merged.len(), 1);
        assert_eq!(
            merged[0].hostname.as_deref(),
            Some("CrossPoint-Reader-000000000001")
        );
        assert_eq!(merged[0].ws_port, Some(81));
        assert_eq!(merged[0].sources, [Source::Udp, Source::Mdns]);
    }

    #[test]
    fn readers_without_identity_stay_apart() {
        let a = reader("10.0.0.5:80", Some("crosspoint"), Status::default());
        let b = reader("10.0.0.6:80", Some("crosspoint"), Status::default());
        assert_eq!(merge(vec![a, b]).len(), 2);
    }

    #[test]
    fn different_identities_stay_apart_at_the_same_ip() {
        let a = reader("127.0.0.1:8001", None, with_id("a"));
        let b = reader("127.0.0.1:8002", None, with_id("b"));
        assert_eq!(merge(vec![a, b]).len(), 2);
    }

    #[test]
    fn plan_covers_interfaces_hotspot_and_probes() {
        let options = Options {
            probes: vec![Probe {
                discovery: "127.0.0.1:9000".parse().unwrap(),
                http_port: 8080,
            }],
            ..Options::default()
        };
        let interfaces = [
            (
                Ipv4Addr::new(192, 168, 1, 9),
                Ipv4Addr::new(192, 168, 1, 255),
            ),
            (Ipv4Addr::new(10, 0, 0, 2), Ipv4Addr::new(10, 0, 0, 255)),
        ];
        let plan = plan(&options, &interfaces);
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0].0, IpAddr::from([192, 168, 1, 9]));
        assert_eq!(
            plan[0].1,
            [Target {
                dest: "192.168.1.255:8134".parse().unwrap(),
                http_port: 80,
                source: Source::Udp,
                broadcast: true,
            }]
        );
        assert_eq!(plan[1].1[0].dest, "10.0.0.255:8134".parse().unwrap());
        let direct = &plan[2].1;
        assert_eq!(direct[0].dest, "192.168.4.1:8134".parse().unwrap());
        assert_eq!(direct[0].source, Source::Hotspot);
        assert_eq!(direct[1].dest, "127.0.0.1:9000".parse().unwrap());
        assert_eq!(direct[1].http_port, 8080);
    }

    #[test]
    fn plan_without_interfaces_or_hotspot() {
        let options = Options {
            interfaces: false,
            hotspot: false,
            ..Options::default()
        };
        let interfaces = [(Ipv4Addr::new(192, 168, 1, 9), Ipv4Addr::BROADCAST)];
        assert!(plan(&options, &interfaces).is_empty());
    }

    #[test]
    fn mdns_answer_keeps_ipv4_and_ws_port() {
        let addrs = [
            IpAddr::from([192, 168, 1, 9]),
            "fe80::1".parse::<IpAddr>().unwrap(),
        ];
        let found = from_mdns("crosspoint.local.", 80, addrs.into_iter(), Some("81"));
        assert_eq!(
            found,
            [Found {
                http: "192.168.1.9:80".parse().unwrap(),
                hostname: Some("crosspoint".into()),
                ws_port: Some(81),
                source: Source::Mdns,
            }]
        );
    }
}
