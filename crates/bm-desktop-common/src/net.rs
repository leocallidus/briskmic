//! DNS-SD advertisement and local IPv4 selection shared by both desktop OSes.
use anyhow::{Context, Result};
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use std::{
    fs,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket},
    sync::mpsc,
    thread,
    time::Duration,
};

pub const WIFI_PORT: u16 = 47619;
pub const SERVICE: &str = "_briskmic._udp.local.";
/// UDP port for bounded broadcast discovery of the PC on a verified USB
/// network adapter. Kept outside the QUIC/ADB port ranges.
pub const USB_DISCOVERY_PORT: u16 = 47628;
pub const USB_DISCOVERY_MAGIC: &str = "BRISKMIC_DISCOVERY_V1";
/// Extended discovery announcement carrying the PC hostname. The V1 magic is
/// still emitted alongside it so an older phone build can still find the PC.
pub const USB_DISCOVERY_MAGIC_V2: &str = "BRISKMIC_DISCOVERY_V2";

pub fn usb_discovery_packet(listen_port: u16) -> Vec<u8> {
    format!("{USB_DISCOVERY_MAGIC} {listen_port}\n").into_bytes()
}

/// Keep only printable hostname text: no whitespace controls/newlines and a
/// bounded length so the UDP datagram stays tiny and deterministic.
pub fn sanitize_hostname(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Best-effort local computer hostname for announcements and BM1 HELLO.
pub fn hostname() -> String {
    let raw = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else {
        std::env::var("HOSTNAME")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| fs::read_to_string("/etc/hostname").ok())
    }
    .or_else(|| std::env::var("HOSTNAME").ok())
    .or_else(|| std::env::var("COMPUTERNAME").ok())
    .unwrap_or_default();
    let clean = sanitize_hostname(&raw);
    if clean.is_empty() { "PC".into() } else { clean }
}

pub fn usb_discovery_packet_v2(listen_port: u16, hostname: &str) -> Vec<u8> {
    let host = sanitize_hostname(hostname);
    format!("{USB_DISCOVERY_MAGIC_V2} {listen_port} {host}\n").into_bytes()
}

fn directed_broadcast(ip: Ipv4Addr, netmask: Ipv4Addr) -> Ipv4Addr {
    Ipv4Addr::from(u32::from(ip) | !u32::from(netmask))
}

fn usb_broadcast_targets(ip: Ipv4Addr) -> Vec<Ipv4Addr> {
    let mut targets = vec![Ipv4Addr::BROADCAST];
    if let Ok(ifaces) = if_addrs::get_if_addrs() {
        for iface in ifaces {
            if let if_addrs::IfAddr::V4(v4) = &iface.addr
                && v4.ip == ip
            {
                let b = v4
                    .broadcast
                    .unwrap_or_else(|| directed_broadcast(v4.ip, v4.netmask));
                if b != Ipv4Addr::UNSPECIFIED && !targets.contains(&b) {
                    targets.insert(0, b);
                }
            }
        }
    }
    targets.truncate(2);
    targets
}

struct UsbAnnouncer {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Drop for UsbAnnouncer {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Periodically announces the verified PC listener on the local USB-network
/// link only. The socket is bound to the selected adapter source address; no
/// wildcard bind, router advertisement, DNS-SD or credentials are involved.
pub fn announce_usb(addr: SocketAddr) -> Result<Box<dyn Send>> {
    let SocketAddr::V4(v4) = addr else {
        anyhow::bail!("usb discovery requires IPv4");
    };
    let ip = *v4.ip();
    let socket = UdpSocket::bind(SocketAddrV4::new(ip, 0)).context("usb discovery bind")?;
    socket
        .set_broadcast(true)
        .context("usb discovery broadcast")?;
    let packet = usb_discovery_packet(v4.port());
    let packet_v2 = usb_discovery_packet_v2(v4.port(), &hostname());
    let targets: Vec<SocketAddrV4> = usb_broadcast_targets(ip)
        .into_iter()
        .map(|t| SocketAddrV4::new(t, USB_DISCOVERY_PORT))
        .collect();
    let (stop, rx) = mpsc::channel::<()>();
    let handle = thread::Builder::new()
        .name("briskmic-usb-discovery".into())
        .spawn(move || {
            loop {
                for target in &targets {
                    let _ = socket.send_to(&packet, target);
                    let _ = socket.send_to(&packet_v2, target);
                }
                match rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
        })
        .context("usb discovery thread")?;
    Ok(Box::new(UsbAnnouncer {
        stop: Some(stop),
        thread: Some(handle),
    }))
}

/// Only private/link-local IPv4 interfaces are offered. Virtual/VPN names are
/// sorted after physical-looking Ethernet/Wi-Fi names, never auto-published
/// on all interfaces.
pub fn interfaces() -> Vec<(String, Ipv4Addr)> {
    let mut v: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| {
            if let std::net::IpAddr::V4(ip) = a.ip()
                && (ip.is_private() || ip.is_link_local())
            {
                Some((a.name, ip))
            } else {
                None
            }
        })
        .collect();
    v.sort_by_key(|(name, _)| {
        let physical = name.starts_with("en")
            || name.starts_with("wl")
            || name.starts_with("eth")
            || name.starts_with("wlan")
            || name.to_ascii_lowercase().contains("ethernet")
            || name.to_ascii_lowercase().contains("wi-fi");
        !physical
    });
    v
}

pub struct Advert(ServiceDaemon, String);
impl Drop for Advert {
    fn drop(&mut self) {
        let _ = self.0.unregister(&self.1);
        let _ = self.0.shutdown();
    }
}

pub fn publish(addr: SocketAddr) -> Result<Box<dyn Send>> {
    let daemon = ServiceDaemon::new()?;
    daemon.disable_interface(IfKind::All)?;
    daemon.enable_interface(IfKind::Addr(addr.ip()))?;
    let service = ServiceInfo::new(
        SERVICE,
        "briskmic",
        "briskmic.local.",
        addr.ip(),
        addr.port(),
        &[("v", "1")][..],
    )?;
    let name = service.get_fullname().to_owned();
    daemon.register(service)?;
    Ok(Box::new(Advert(daemon, name)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_discovery_packet_is_bounded_and_contains_listener_port() {
        assert_eq!(
            usb_discovery_packet(47619),
            b"BRISKMIC_DISCOVERY_V1 47619\n"
        );
        assert!(usb_discovery_packet(65535).len() < 64);
        assert_eq!(
            usb_discovery_packet_v2(47619, " my-pc\n"),
            b"BRISKMIC_DISCOVERY_V2 47619 my-pc\n"
        );
        assert!(usb_discovery_packet_v2(65535, &"x".repeat(200)).len() < 100);
    }

    #[test]
    fn hostname_is_sanitized_and_bounded() {
        assert_eq!(sanitize_hostname("  work-pc\r\n  "), "work-pc");
        assert_eq!(sanitize_hostname("a\0b\tc"), "abc");
        assert_eq!(sanitize_hostname(&"z".repeat(100)).len(), 64);
        assert!(!hostname().is_empty());
    }
    #[test]
    fn usb_announcer_starts_and_stops_cleanly() {
        let owner = announce_usb("127.0.0.1:47619".parse().unwrap()).unwrap();
        drop(owner);
    }

    #[test]
    fn directed_broadcast_uses_interface_netmask() {
        assert_eq!(
            directed_broadcast(
                Ipv4Addr::new(192, 168, 42, 10),
                Ipv4Addr::new(255, 255, 255, 0)
            ),
            Ipv4Addr::new(192, 168, 42, 255)
        );
        assert_eq!(
            directed_broadcast(Ipv4Addr::new(10, 1, 2, 3), Ipv4Addr::new(255, 255, 0, 0)),
            Ipv4Addr::new(10, 1, 255, 255)
        );
    }
}
