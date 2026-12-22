//! DNS-SD advertisement and local IPv4 selection shared by both desktop OSes.
use anyhow::Result;
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use std::net::{Ipv4Addr, SocketAddr};

pub const WIFI_PORT: u16 = 47619;
pub const SERVICE: &str = "_briskmic._udp.local.";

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
