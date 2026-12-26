//! UDP discovery (`answerDiscovery`) and the mDNS service
//! (`CrossPointWebServerActivity.cpp`).

use std::net::SocketAddr;
use std::sync::Arc;

use mdns_sd::{ServiceDaemon, ServiceInfo};
use tokio::net::UdpSocket;

use crate::server::State;

/// The reader's discovery port.
pub const DISCOVERY_PORT: u16 = 8134;
/// The only datagram the reader answers.
pub const DISCOVERY_REQUEST: &[u8] = b"hello";
pub const MDNS_SERVICE_TYPE: &str = "_crosspoint._tcp.local.";
pub const MDNS_INSTANCE: &str = "crosspoint";

/// The reader's discovery reply: `crosspoint (on <hostname>);<ws port>`, no
/// newline. It names no board, version or serial.
pub fn discovery_reply(hostname: &str, ws_port: u16) -> String {
    let hostname = if hostname.is_empty() {
        "crosspoint"
    } else {
        hostname
    };
    format!("crosspoint (on {hostname});{ws_port}")
}

/// Answers `hello` to its sender. Waits while a request runs, as the reader
/// only reads the socket between requests.
pub(crate) async fn answer(socket: UdpSocket, reply: String, state: Arc<State>) {
    let mut buf = [0u8; 1500];
    loop {
        let Ok((len, from)) = socket.recv_from(&mut buf).await else {
            // On Windows a reply to a closed port fails the next read; back off.
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            continue;
        };
        // The reader reads 15 bytes into a C string and compares with strcmp.
        let read = &buf[..len.min(15)];
        let text = read.split(|&b| b == 0).next().unwrap_or_default();
        if text != DISCOVERY_REQUEST {
            continue;
        }
        let _busy = state.busy.lock().await;
        let _ = socket.send_to(reply.as_bytes(), from).await;
    }
}

/// The `_crosspoint._tcp` advertisement; withdrawn on drop.
pub(crate) struct Mdns {
    daemon: ServiceDaemon,
}

impl Mdns {
    pub fn advertise(hostname: &str, http: SocketAddr, ws_port: u16) -> mdns_sd::Result<Self> {
        let daemon = ServiceDaemon::new()?;
        daemon.register(service_info(hostname, http, ws_port)?)?;
        Ok(Self { daemon })
    }
}

impl Drop for Mdns {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

fn service_info(hostname: &str, http: SocketAddr, ws_port: u16) -> mdns_sd::Result<ServiceInfo> {
    let ws = ws_port.to_string();
    let properties = [("ws", ws.as_str())];
    let host = format!("{hostname}.local.");
    let info = if http.ip().is_unspecified() {
        ServiceInfo::new(
            MDNS_SERVICE_TYPE,
            MDNS_INSTANCE,
            &host,
            "",
            http.port(),
            &properties[..],
        )?
        .enable_addr_auto()
    } else {
        ServiceInfo::new(
            MDNS_SERVICE_TYPE,
            MDNS_INSTANCE,
            &host,
            http.ip(),
            http.port(),
            &properties[..],
        )?
    };
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_names_host_and_ws_port() {
        assert_eq!(
            discovery_reply("crosspoint", 81),
            "crosspoint (on crosspoint);81"
        );
        assert_eq!(discovery_reply("", 81), "crosspoint (on crosspoint);81");
    }

    #[test]
    fn service_matches_the_reader() {
        let info = service_info("crosspoint", "127.0.0.1:8080".parse().unwrap(), 81).unwrap();
        assert_eq!(info.get_type(), MDNS_SERVICE_TYPE);
        assert_eq!(info.get_fullname(), "crosspoint._crosspoint._tcp.local.");
        assert_eq!(info.get_hostname(), "crosspoint.local.");
        assert_eq!(info.get_port(), 8080);
        assert_eq!(info.get_property_val_str("ws"), Some("81"));
    }
}
