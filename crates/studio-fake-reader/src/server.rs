use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use tempfile::TempDir;
use tokio::io::BufReader;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::task::JoinHandle;

use crate::discovery::{self, Mdns};
use crate::fault::{Fault, FaultRule, take_faults};
use crate::http::{self, Request, Response};
use crate::profile::Profile;
use crate::sd::Sd;
use crate::{files, manage, status, upload};

/// Settings for a fake reader. Defaults suit tests: loopback, free ports, a
/// new temporary SD folder, no mDNS.
#[derive(Clone, Debug)]
pub struct FakeReaderBuilder {
    profile: Profile,
    bind: IpAddr,
    http_port: u16,
    discovery_port: u16,
    ws_port: u16,
    hostname: String,
    sd_root: Option<PathBuf>,
    device_secret: [u8; 32],
    mdns: bool,
}

impl Default for FakeReaderBuilder {
    fn default() -> Self {
        Self {
            profile: Profile::default(),
            bind: IpAddr::V4(Ipv4Addr::LOCALHOST),
            http_port: 0,
            discovery_port: 0,
            ws_port: 81,
            hostname: "crosspoint".into(),
            sd_root: None,
            device_secret: [0x5a; 32],
            mdns: false,
        }
    }
}

impl FakeReaderBuilder {
    pub fn profile(mut self, profile: Profile) -> Self {
        self.profile = profile;
        self
    }

    /// Address to listen on. Default 127.0.0.1.
    pub fn bind(mut self, ip: IpAddr) -> Self {
        self.bind = ip;
        self
    }

    /// HTTP port; 0 picks a free one. Default 0.
    pub fn http_port(mut self, port: u16) -> Self {
        self.http_port = port;
        self
    }

    /// UDP discovery port; 0 picks a free one. The reader uses
    /// [`DISCOVERY_PORT`](crate::DISCOVERY_PORT). Default 0.
    pub fn discovery_port(mut self, port: u16) -> Self {
        self.discovery_port = port;
        self
    }

    /// WebSocket port sent in discovery replies and the mDNS TXT record. The
    /// fake does not serve WebSocket uploads. Default 81.
    pub fn ws_port(mut self, port: u16) -> Self {
        self.ws_port = port;
        self
    }

    /// Hostname in discovery replies and mDNS. Default "crosspoint".
    pub fn hostname(mut self, hostname: &str) -> Self {
        self.hostname = hostname.to_owned();
        self
    }

    /// Serves this folder as the SD card instead of a new temporary one.
    pub fn sd_root(mut self, path: impl Into<PathBuf>) -> Self {
        self.sd_root = Some(path.into());
        self
    }

    /// The device secret behind `deviceId`.
    pub fn device_secret(mut self, secret: [u8; 32]) -> Self {
        self.device_secret = secret;
        self
    }

    /// Advertises `_crosspoint._tcp` over mDNS, as the reader does while File
    /// Transfer runs. Default off.
    pub fn mdns(mut self, on: bool) -> Self {
        self.mdns = on;
        self
    }

    pub async fn start(self) -> io::Result<FakeReader> {
        let (root, temp) = match self.sd_root {
            Some(path) => (path, None),
            None => {
                let dir = tempfile::Builder::new()
                    .prefix("fake-reader-sd-")
                    .tempdir()?;
                (dir.path().to_path_buf(), Some(dir))
            }
        };
        let listener = TcpListener::bind((self.bind, self.http_port)).await?;
        let udp = UdpSocket::bind((self.bind, self.discovery_port)).await?;
        let http_addr = listener.local_addr()?;
        let discovery_addr = udp.local_addr()?;
        let mdns = if self.mdns {
            Some(
                Mdns::advertise(&self.hostname, http_addr, self.ws_port)
                    .map_err(io::Error::other)?,
            )
        } else {
            None
        };

        let state = Arc::new(State {
            profile: self.profile,
            sd: Sd::new(root),
            device_secret: self.device_secret,
            started: Instant::now(),
            faults: Mutex::new(Vec::new()),
            busy: tokio::sync::Mutex::new(()),
        });
        let reply = discovery::discovery_reply(&self.hostname, self.ws_port);
        let tasks = vec![
            tokio::spawn(accept_loop(listener, Arc::clone(&state))),
            tokio::spawn(discovery::answer(udp, reply, Arc::clone(&state))),
        ];
        Ok(FakeReader {
            http_addr,
            discovery_addr,
            state,
            tasks,
            _mdns: mdns,
            _temp: temp,
        })
    }
}

/// A running fake reader. Dropping it stops the server and removes its
/// temporary SD folder.
pub struct FakeReader {
    http_addr: SocketAddr,
    discovery_addr: SocketAddr,
    state: Arc<State>,
    tasks: Vec<JoinHandle<()>>,
    _mdns: Option<Mdns>,
    _temp: Option<TempDir>,
}

impl FakeReader {
    pub fn builder() -> FakeReaderBuilder {
        FakeReaderBuilder::default()
    }

    /// Starts an X4 with the default settings.
    pub async fn start() -> io::Result<Self> {
        Self::builder().start().await
    }

    pub fn http_addr(&self) -> SocketAddr {
        self.http_addr
    }

    /// "http://<ip>:<port>".
    pub fn base_url(&self) -> String {
        format!("http://{}", self.http_addr)
    }

    pub fn discovery_addr(&self) -> SocketAddr {
        self.discovery_addr
    }

    /// The folder that stands in for the SD card.
    pub fn sd_root(&self) -> &Path {
        self.state.sd.root()
    }

    pub fn profile(&self) -> &Profile {
        &self.state.profile
    }

    pub fn inject(&self, rule: impl Into<FaultRule>) {
        self.state.faults().push(rule.into());
    }

    pub fn clear_faults(&self) {
        self.state.faults().clear();
    }
}

impl Drop for FakeReader {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

pub(crate) struct State {
    pub profile: Profile,
    pub sd: Sd,
    pub device_secret: [u8; 32],
    pub started: Instant,
    faults: Mutex<Vec<FaultRule>>,
    /// Held for each request, as the reader serves one at a time.
    pub busy: tokio::sync::Mutex<()>,
}

impl State {
    fn faults(&self) -> std::sync::MutexGuard<'_, Vec<FaultRule>> {
        self.faults.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a handler sees of one request.
pub(crate) struct Ctx<'a> {
    pub req: &'a Request,
    pub state: &'a State,
    pub faults: &'a [Fault],
    pub local_ip: IpAddr,
}

impl Ctx<'_> {
    pub fn has(&self, fault: &Fault) -> bool {
        self.faults.contains(fault)
    }
}

async fn accept_loop(listener: TcpListener, state: Arc<State>) {
    // Owns the connection tasks, so stopping this loop stops them too.
    let mut connections = tokio::task::JoinSet::new();
    loop {
        while connections.try_join_next().is_some() {}
        let Ok((stream, _)) = listener.accept().await else {
            // Out of file descriptors and the like: back off, then retry.
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            continue;
        };
        let state = Arc::clone(&state);
        connections.spawn(async move {
            let _busy = state.busy.lock().await;
            // A failed connection only affects its own client.
            let _ = serve(stream, &state).await;
        });
    }
}

async fn serve(stream: TcpStream, state: &State) -> io::Result<()> {
    let local_ip = stream.local_addr()?.ip();
    let mut reader = BufReader::new(stream);
    let head = http::read_head(&mut reader).await?;
    let faults = take_faults(&mut state.faults(), &head.path);

    let Ok(len) = head.content_length() else {
        return Response::text(411, "Length Required")
            .write(reader.get_mut(), None)
            .await;
    };
    if let Some(n) = faults.iter().find_map(|f| match f {
        Fault::CutRequestAt(n) => Some(*n),
        _ => None,
    }) {
        let _ = http::read_body(&mut reader, n.min(len)).await;
        return Ok(());
    }
    let body = http::read_body(&mut reader, len).await?;
    for fault in &faults {
        if let Fault::Slow(delay) = fault {
            tokio::time::sleep(*delay).await;
        }
    }

    let req = Request::new(head, body);
    let ctx = Ctx {
        req: &req,
        state,
        faults: &faults,
        local_ip,
    };
    let response = match faults.iter().find_map(|f| match f {
        Fault::Status(code) => Some(*code),
        _ => None,
    }) {
        Some(code) => Response::text(code, format!("Fault injected: {code}")),
        None => route(&ctx).await,
    };
    let cut = faults.iter().find_map(|f| match f {
        Fault::CutResponseAt(n) => Some(*n),
        _ => None,
    });
    response.write(reader.get_mut(), cut).await
}

async fn route(ctx: &Ctx<'_>) -> Response {
    let head = &ctx.req.head;
    match (head.method.as_str(), head.path.as_str()) {
        ("OPTIONS", _) => Response::text(204, ""),
        ("GET", "/api/status") => status::status(ctx),
        ("GET", "/api/files") => files::list(ctx).await,
        ("GET", "/download") => files::download(ctx).await,
        ("POST", "/upload") => upload::upload(ctx).await,
        ("POST", "/mkdir") => manage::mkdir(ctx).await,
        ("POST", "/rename") => manage::rename(ctx).await,
        ("POST", "/move") => manage::move_file(ctx).await,
        ("POST", "/delete") => manage::delete(ctx).await,
        (_, path) => Response::text(404, format!("404 Not Found\n\nURI: {path}\n")),
    }
}
