//! Local network path descriptors and pure validation shared by desktop and
//! Android. OS adapters supply interface/route snapshots; this crate never
//! changes routing, VPN, firewall, tethering or audio settings.
use bm_domain::TransportKind;
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddrV4};

pub const DEFAULT_USB_PORT: u16 = 47619;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceClass {
    Ethernet,
    Wifi,
    Usb,
    Vpn,
    Loopback,
    Virtual,
    Unknown,
}
impl InterfaceClass {
    pub fn classify_name(name: &str) -> Self {
        let n = name.to_ascii_lowercase();
        if n == "lo" || n.starts_with("loopback") {
            Self::Loopback
        } else if n.starts_with("tun")
            || n.starts_with("tap")
            || n.starts_with("wg")
            || n.starts_with("tailscale")
            || n.starts_with("zt")
            || n.starts_with("ppp")
            || n.contains("vpn")
        {
            Self::Vpn
        } else if n.starts_with("rndis")
            || n.starts_with("usb")
            || n.starts_with("ncm")
            || n.starts_with("enx")
        {
            Self::Usb
        } else if n.starts_with("wl") || n.starts_with("wlan") || n.starts_with("wifi") {
            Self::Wifi
        } else if n.starts_with("en")
            || n.starts_with("eth")
            || n.contains("ethernet")
            || n.contains("wi-fi")
        {
            Self::Ethernet
        } else if n.starts_with("vmnet")
            || n.starts_with("vbox")
            || n.starts_with("virbr")
            || n.starts_with("docker")
            || n.starts_with("br-")
            || n.starts_with("veth")
        {
            Self::Virtual
        } else {
            Self::Unknown
        }
    }
}

/// How strongly the platform established that this network device sits on a
/// USB bus. A name such as "rndis0" alone is never `Confirmed`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbOrigin {
    Confirmed,
    #[default]
    Unconfirmed,
    NotUsb,
}

/// Runtime interface descriptor. `id` is stable for the attempt only and is
/// never stored in profiles, history, logs or diagnostics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceSnapshot {
    pub id: String,
    pub name: String,
    pub ipv4: Ipv4Addr,
    pub prefix_len: u8,
    pub up: bool,
    pub class: InterfaceClass,
    pub usb_origin: UsbOrigin,
    pub generation: u64,
}
impl InterfaceSnapshot {
    pub fn netmask(&self) -> Ipv4Addr {
        prefix_mask(self.prefix_len)
    }
    pub fn network(&self) -> Ipv4Addr {
        Ipv4Addr::from(u32::from(self.ipv4) & u32::from(self.netmask()))
    }
    pub fn broadcast(&self) -> Ipv4Addr {
        let mask = u32::from(self.netmask());
        Ipv4Addr::from((u32::from(self.ipv4) & mask) | !mask)
    }
    pub fn contains(&self, ip: Ipv4Addr) -> bool {
        self.prefix_len <= 32
            && (u32::from(ip) & u32::from(self.netmask())) == u32::from(self.network())
    }
    pub fn is_direct_host(&self, ip: Ipv4Addr) -> bool {
        self.contains(ip) && ip != self.network() && ip != self.broadcast()
    }
    pub fn overlaps(&self, other: &Self) -> bool {
        self.prefix_len <= 32
            && other.prefix_len <= 32
            && (self.contains(other.ipv4) || other.contains(self.ipv4))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteSnapshot {
    pub interface: String,
    pub network: Ipv4Addr,
    pub prefix_len: u8,
    pub gateway: Option<Ipv4Addr>,
}
impl RouteSnapshot {
    pub fn contains(&self, ip: Ipv4Addr) -> bool {
        self.prefix_len <= 32
            && (u32::from(ip) & u32::from(prefix_mask(self.prefix_len)))
                == (u32::from(self.network) & u32::from(prefix_mask(self.prefix_len)))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostPathSnapshot {
    pub generation: u64,
    pub interfaces: Vec<InterfaceSnapshot>,
    pub routes: Vec<RouteSnapshot>,
    pub vpn_active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathIssue {
    UsbWaiting,
    UsbUnverified,
    UsbMultiple,
    UsbLost,
    ManualAddress,
    NotLocal,
    Loopback,
    Multicast,
    Broadcast,
    Unspecified,
    OwnAddress,
    OutsideSubnet,
    AmbiguousSubnet,
    GatewayRoute,
    VpnRoute,
    NetworkPermission,
    PortBusy,
}
impl PathIssue {
    pub fn key(self) -> &'static str {
        match self {
            Self::UsbWaiting => "usb_net.waiting",
            Self::UsbUnverified => "usb_net.unverified",
            Self::UsbMultiple => "usb_net.multiple",
            Self::UsbLost => "usb_net.lost",
            Self::ManualAddress => "conn.manual_address",
            Self::NotLocal => "net.not_local",
            Self::Loopback => "net.loopback",
            Self::Multicast => "net.multicast",
            Self::Broadcast => "net.broadcast",
            Self::Unspecified => "net.unspecified",
            Self::OwnAddress => "net.own_address",
            Self::OutsideSubnet => "net.outside_subnet",
            Self::AmbiguousSubnet => "net.ambiguous_subnet",
            Self::GatewayRoute => "net.gateway_route",
            Self::VpnRoute => "net.vpn_route",
            Self::NetworkPermission => "net.permission",
            Self::PortBusy => "usb_net.port_busy",
        }
    }
}
impl std::fmt::Display for PathIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.key())
    }
}
impl std::error::Error for PathIssue {}

pub fn prefix_mask(prefix_len: u8) -> Ipv4Addr {
    let bits = if prefix_len >= 32 {
        u32::MAX
    } else if prefix_len == 0 {
        0
    } else {
        u32::MAX << (32 - prefix_len)
    };
    Ipv4Addr::from(bits)
}

pub fn is_usable_local(ip: Ipv4Addr) -> bool {
    !ip.is_unspecified()
        && !ip.is_loopback()
        && !ip.is_multicast()
        && ip != Ipv4Addr::BROADCAST
        && (ip.is_private() || ip.is_link_local())
}

/// Local interfaces for the Wi-Fi UI. No route/VPN decision is made from a
/// sort order; these entries are only offered for explicit user choice.
pub fn discover_local_interfaces() -> Vec<(String, Ipv4Addr, u8)> {
    let mut out = Vec::new();
    if let Ok(list) = if_addrs::get_if_addrs() {
        for a in list {
            if let if_addrs::IfAddr::V4(v4) = a.addr
                && is_usable_local(v4.ip)
                && InterfaceClass::classify_name(&a.name) != InterfaceClass::Loopback
            {
                out.push((a.name, v4.ip, v4.prefixlen));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    out
}

/// Basic snapshot of local interfaces without USB confirmation. Platform
/// adapters enrich entries with OS USB evidence before treating them as
/// verified USB paths.
pub fn local_snapshot() -> HostPathSnapshot {
    let interfaces = discover_local_interfaces()
        .into_iter()
        .enumerate()
        .map(|(i, (name, ipv4, prefix_len))| InterfaceSnapshot {
            id: format!("if-{i}"),
            class: InterfaceClass::classify_name(&name),
            name,
            ipv4,
            prefix_len,
            up: true,
            usb_origin: UsbOrigin::Unconfirmed,
            generation: 1,
        })
        .collect();
    HostPathSnapshot {
        generation: 1,
        interfaces,
        routes: Vec::new(),
        vpn_active: false,
    }
}

/// Return all interfaces that the OS explicitly confirmed as USB network
/// adapters and that currently carry a usable direct IPv4 address. Sorting is
/// deterministic but never selects or trusts a path on its own.
pub fn usb_network_candidates(snapshot: &HostPathSnapshot) -> Vec<&InterfaceSnapshot> {
    let mut out: Vec<_> = snapshot
        .interfaces
        .iter()
        .filter(|i| {
            i.up && i.usb_origin == UsbOrigin::Confirmed
                && i.class != InterfaceClass::Vpn
                && is_usable_local(i.ipv4)
                && !has_overlapping_vpn(snapshot, i)
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.ipv4.cmp(&b.ipv4)));
    out
}

fn has_overlapping_vpn(snapshot: &HostPathSnapshot, candidate: &InterfaceSnapshot) -> bool {
    snapshot.interfaces.iter().any(|other| {
        other.class == InterfaceClass::Vpn
            && other.up
            && other.id != candidate.id
            && candidate.overlaps(other)
    })
}

/// Validate the chosen PC USB adapter immediately before binding a socket.
/// The listener must bind this exact local address, never a wildcard address.
pub fn validate_pc_usb_bind(
    snapshot: &HostPathSnapshot,
    interface_id: &str,
) -> Result<SocketAddrV4, PathIssue> {
    let chosen = snapshot
        .interfaces
        .iter()
        .find(|i| i.id == interface_id)
        .ok_or(PathIssue::UsbLost)?;
    if !chosen.up {
        return Err(PathIssue::UsbLost);
    }
    if chosen.class == InterfaceClass::Vpn {
        return Err(PathIssue::VpnRoute);
    }
    if chosen.usb_origin != UsbOrigin::Confirmed || chosen.class == InterfaceClass::Loopback {
        return Err(PathIssue::UsbUnverified);
    }
    if !is_usable_local(chosen.ipv4) {
        return Err(PathIssue::NotLocal);
    }
    if has_overlapping_vpn(snapshot, chosen) {
        return Err(PathIssue::VpnRoute);
    }
    for other in &snapshot.interfaces {
        if other.id != chosen.id && other.up && chosen.overlaps(other) {
            return Err(if other.class == InterfaceClass::Vpn {
                PathIssue::VpnRoute
            } else {
                PathIssue::AmbiguousSubnet
            });
        }
    }
    // If the platform supplied a route table, the selected local subnet must
    // resolve to a direct on-link route on the same interface, not a gateway.
    if !snapshot.routes.is_empty() {
        let route = best_route(snapshot, chosen.ipv4).ok_or(PathIssue::GatewayRoute)?;
        if route.interface != chosen.name {
            return Err(PathIssue::VpnRoute);
        }
        if route.gateway.is_some_and(|gw| !gw.is_unspecified()) {
            return Err(PathIssue::GatewayRoute);
        }
        if route.prefix_len < chosen.prefix_len {
            return Err(PathIssue::GatewayRoute);
        }
    }
    Ok(SocketAddrV4::new(chosen.ipv4, DEFAULT_USB_PORT))
}

/// Validate a remote socket address for the selected PC USB adapter. Called
/// on accept: a peer outside the direct subnet is never allowed to open audio.
pub fn validate_pc_peer(
    snapshot: &HostPathSnapshot,
    interface_id: &str,
    peer: SocketAddrV4,
) -> Result<(), PathIssue> {
    let chosen = snapshot
        .interfaces
        .iter()
        .find(|i| i.id == interface_id)
        .ok_or(PathIssue::UsbLost)?;
    if !chosen.up || chosen.usb_origin != UsbOrigin::Confirmed {
        return Err(PathIssue::UsbUnverified);
    }
    if !chosen.is_direct_host(*peer.ip()) {
        return Err(PathIssue::OutsideSubnet);
    }
    if *peer.ip() == Ipv4Addr::BROADCAST || peer.ip().is_multicast() || peer.ip().is_loopback() {
        return Err(PathIssue::NotLocal);
    }
    if !snapshot.routes.is_empty() {
        let route = best_route(snapshot, *peer.ip()).ok_or(PathIssue::OutsideSubnet)?;
        if route.interface != chosen.name {
            return Err(PathIssue::VpnRoute);
        }
        if route.gateway.is_some_and(|gw| !gw.is_unspecified()) {
            return Err(PathIssue::GatewayRoute);
        }
    }
    Ok(())
}

fn best_route(snapshot: &HostPathSnapshot, ip: Ipv4Addr) -> Option<&RouteSnapshot> {
    snapshot
        .routes
        .iter()
        .filter(|r| r.contains(ip))
        .max_by_key(|r| r.prefix_len)
}

/// Parse `IPv4[:port]` with strict trimming and no DNS/URL/IPv6 syntax.
pub fn parse_manual_endpoint(input: &str) -> Result<SocketAddrV4, PathIssue> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(PathIssue::ManualAddress);
    }
    if trimmed.chars().any(|c| {
        c.is_whitespace()
            || c.is_ascii_alphabetic()
            || matches!(c, '/' | '?' | '#' | '@' | '[' | ']' | '_')
    }) || trimmed.contains("://")
    {
        return Err(PathIssue::ManualAddress);
    }
    let mut parts = trimmed.split(':');
    let host = parts.next().unwrap_or("");
    let port = match (parts.next(), parts.next()) {
        (None, None) => DEFAULT_USB_PORT,
        (Some(p), None) => {
            if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) {
                return Err(PathIssue::ManualAddress);
            }
            let v: u32 = p.parse().map_err(|_| PathIssue::ManualAddress)?;
            if v == 0 || v > 65535 {
                return Err(PathIssue::ManualAddress);
            }
            v as u16
        }
        _ => return Err(PathIssue::ManualAddress),
    };
    let ip: Ipv4Addr = host.parse().map_err(|_| PathIssue::ManualAddress)?;
    if ip.is_unspecified() {
        return Err(PathIssue::Unspecified);
    }
    if ip.is_loopback() {
        return Err(PathIssue::Loopback);
    }
    if ip.is_multicast() {
        return Err(PathIssue::Multicast);
    }
    if ip == Ipv4Addr::BROADCAST {
        return Err(PathIssue::Broadcast);
    }
    if !is_usable_local(ip) {
        return Err(PathIssue::NotLocal);
    }
    Ok(SocketAddrV4::new(ip, port))
}

/// Validate manual PC address entered on Android against the local interface
/// snapshot of the verified direct USB path.
pub fn validate_manual_endpoint(
    input: &str,
    snapshot: &HostPathSnapshot,
    require_verified_usb: bool,
) -> Result<SocketAddrV4, PathIssue> {
    let addr = parse_manual_endpoint(input)?;
    validate_remote_on_local_path(addr, snapshot, require_verified_usb)
}

pub fn validate_remote_on_local_path(
    addr: SocketAddrV4,
    snapshot: &HostPathSnapshot,
    require_verified_usb: bool,
) -> Result<SocketAddrV4, PathIssue> {
    if snapshot
        .interfaces
        .iter()
        .any(|i| i.up && i.ipv4 == *addr.ip())
    {
        return Err(PathIssue::OwnAddress);
    }
    let mut matches: Vec<&InterfaceSnapshot> = snapshot
        .interfaces
        .iter()
        .filter(|i| i.up && i.is_direct_host(*addr.ip()))
        .collect();
    if matches.is_empty() {
        return Err(PathIssue::OutsideSubnet);
    }
    if matches
        .iter()
        .any(|i| i.class == InterfaceClass::Vpn || i.class == InterfaceClass::Loopback)
    {
        return Err(
            if matches.iter().any(|i| i.class == InterfaceClass::Loopback) {
                PathIssue::Loopback
            } else {
                PathIssue::VpnRoute
            },
        );
    }
    if matches.len() > 1 {
        return Err(PathIssue::AmbiguousSubnet);
    }
    let chosen = matches.remove(0);
    if require_verified_usb && chosen.usb_origin != UsbOrigin::Confirmed {
        return Err(PathIssue::UsbUnverified);
    }
    if chosen.class == InterfaceClass::Vpn {
        return Err(PathIssue::VpnRoute);
    }
    if !snapshot.routes.is_empty() {
        let routes: Vec<_> = snapshot
            .routes
            .iter()
            .filter(|r| r.contains(*addr.ip()))
            .collect();
        let Some(route) = routes.iter().max_by_key(|r| r.prefix_len) else {
            return Err(PathIssue::OutsideSubnet);
        };
        if routes
            .iter()
            .filter(|r| r.prefix_len == route.prefix_len)
            .map(|r| r.interface.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            > 1
        {
            return Err(PathIssue::AmbiguousSubnet);
        }
        if route.interface != chosen.name {
            return Err(PathIssue::VpnRoute);
        }
        if route.gateway.is_some_and(|gw| !gw.is_unspecified()) {
            return Err(PathIssue::GatewayRoute);
        }
    }
    Ok(addr)
}

/// Validate the Android-side socket binding for direct USB network. The bind
/// address must be one of the phone's own addresses on the same direct subnet
/// as the PC endpoint. `0.0.0.0` is never accepted for this transport.
pub fn validate_phone_usb_bind(
    remote: SocketAddrV4,
    bind: Ipv4Addr,
    snapshot: &HostPathSnapshot,
) -> Result<SocketAddrV4, PathIssue> {
    if bind.is_unspecified() || bind.is_loopback() || bind.is_multicast() {
        return Err(PathIssue::NotLocal);
    }
    if remote.ip().is_unspecified()
        || remote.ip().is_loopback()
        || remote.ip().is_multicast()
        || *remote.ip() == Ipv4Addr::BROADCAST
    {
        return Err(PathIssue::NotLocal);
    }
    if !is_usable_local(*remote.ip()) || remote.port() == 0 {
        return Err(PathIssue::NotLocal);
    }
    if bind == *remote.ip() {
        return Err(PathIssue::OwnAddress);
    }
    let local = snapshot
        .interfaces
        .iter()
        .find(|i| i.up && i.ipv4 == bind)
        .ok_or(PathIssue::OutsideSubnet)?;
    if *remote.ip() == local.network() || *remote.ip() == local.broadcast() {
        return Err(PathIssue::Broadcast);
    }
    if !local.is_direct_host(*remote.ip()) {
        return Err(PathIssue::OutsideSubnet);
    }
    if local.class == InterfaceClass::Vpn || snapshot.vpn_active {
        return Err(PathIssue::VpnRoute);
    }
    if local.class == InterfaceClass::Loopback {
        return Err(PathIssue::Loopback);
    }
    if local.usb_origin != UsbOrigin::Confirmed {
        return Err(PathIssue::UsbUnverified);
    }
    Ok(remote)
}

/// Convenience transport properties used by tests and adapters.
pub fn transport_path_allowed(kind: TransportKind) -> bool {
    !kind.needs_adb() || kind == TransportKind::UsbAdb
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(
        id: &str,
        name: &str,
        ip: Ipv4Addr,
        prefix: u8,
        class: InterfaceClass,
        usb: UsbOrigin,
    ) -> InterfaceSnapshot {
        InterfaceSnapshot {
            id: id.into(),
            name: name.into(),
            ipv4: ip,
            prefix_len: prefix,
            up: true,
            class,
            usb_origin: usb,
            generation: 1,
        }
    }

    #[test]
    fn manual_address_table_accepts_only_unambiguous_local_targets() {
        let snap = HostPathSnapshot {
            generation: 1,
            interfaces: vec![
                iface(
                    "usb",
                    "usb1",
                    "192.168.42.129".parse().unwrap(),
                    24,
                    InterfaceClass::Usb,
                    UsbOrigin::Confirmed,
                ),
                iface(
                    "wifi",
                    "wlan0",
                    "192.168.1.20".parse().unwrap(),
                    24,
                    InterfaceClass::Wifi,
                    UsbOrigin::NotUsb,
                ),
                iface(
                    "vpn",
                    "tun0",
                    "10.8.0.2".parse().unwrap(),
                    24,
                    InterfaceClass::Vpn,
                    UsbOrigin::NotUsb,
                ),
            ],
            routes: vec![
                RouteSnapshot {
                    interface: "usb1".into(),
                    network: "192.168.42.0".parse().unwrap(),
                    prefix_len: 24,
                    gateway: None,
                },
                RouteSnapshot {
                    interface: "wlan0".into(),
                    network: "192.168.1.0".parse().unwrap(),
                    prefix_len: 24,
                    gateway: Some("192.168.1.1".parse().unwrap()),
                },
                RouteSnapshot {
                    interface: "tun0".into(),
                    network: "10.8.0.0".parse().unwrap(),
                    prefix_len: 24,
                    gateway: None,
                },
            ],
            vpn_active: true,
        };
        assert_eq!(
            validate_manual_endpoint(" 192.168.42.1 ", &snap, true).unwrap(),
            "192.168.42.1:47619".parse::<SocketAddrV4>().unwrap()
        );
        assert_eq!(
            validate_manual_endpoint("192.168.42.1:65535", &snap, true)
                .unwrap()
                .port(),
            65535
        );
        for bad in [
            "",
            "192.168.42.1:0",
            "192.168.42.1:65536",
            "192.168.,1:55",
            "192.168.42.1:abc",
            "pc.local:47619",
            "http://192.168.42.1",
            "127.0.0.1",
            "239.1.1.1",
            "255.255.255.255",
            "0.0.0.0",
            "8.8.8.8",
            "192.168.42.129",
            "192.168.42.255",
            "192.168.42.1 7",
        ] {
            assert!(
                validate_manual_endpoint(bad, &snap, true).is_err(),
                "{bad} accepted"
            );
        }
        // Same subnet on two interfaces is ambiguous until the user fixes it.
        let mut ambiguous = snap.clone();
        ambiguous.interfaces.push(iface(
            "usb2",
            "usb2",
            "192.168.42.50".parse().unwrap(),
            24,
            InterfaceClass::Usb,
            UsbOrigin::Confirmed,
        ));
        assert_eq!(
            validate_manual_endpoint("192.168.42.1", &ambiguous, true),
            Err(PathIssue::AmbiguousSubnet)
        );
        // A VPN overlapping the selected subnet closes the path.
        let mut vpn = snap.clone();
        vpn.interfaces[2].usb_origin = UsbOrigin::Confirmed;
        vpn.interfaces[2].ipv4 = "192.168.42.2".parse().unwrap();
        assert_eq!(
            validate_manual_endpoint("192.168.42.1", &vpn, true),
            Err(PathIssue::VpnRoute)
        );
        // Unconfirmed USB tether name and unverified route are closed.
        let mut unverified = snap.clone();
        unverified.interfaces[0].usb_origin = UsbOrigin::Unconfirmed;
        assert_eq!(
            validate_manual_endpoint("192.168.42.1", &unverified, true),
            Err(PathIssue::UsbUnverified)
        );
        let mut gateway = snap.clone();
        gateway.routes[0].gateway = Some("192.168.42.254".parse().unwrap());
        assert_eq!(
            validate_manual_endpoint("192.168.42.1", &gateway, true),
            Err(PathIssue::GatewayRoute)
        );
    }

    #[test]
    fn pc_path_selection_rejects_unconfirmed_vpn_and_ambiguous_subnets() {
        let mut snap = HostPathSnapshot {
            generation: 4,
            interfaces: vec![
                iface(
                    "a",
                    "usb0",
                    "192.168.42.10".parse().unwrap(),
                    24,
                    InterfaceClass::Usb,
                    UsbOrigin::Confirmed,
                ),
                iface(
                    "b",
                    "rndis0",
                    "192.168.43.10".parse().unwrap(),
                    24,
                    InterfaceClass::Usb,
                    UsbOrigin::Unconfirmed,
                ),
                iface(
                    "c",
                    "eno1",
                    "192.168.1.20".parse().unwrap(),
                    24,
                    InterfaceClass::Ethernet,
                    UsbOrigin::NotUsb,
                ),
            ],
            routes: vec![RouteSnapshot {
                interface: "usb0".into(),
                network: "192.168.42.0".parse().unwrap(),
                prefix_len: 24,
                gateway: None,
            }],
            vpn_active: false,
        };
        let cands = usb_network_candidates(&snap);
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].id, "a");
        assert_eq!(
            validate_pc_usb_bind(&snap, "b"),
            Err(PathIssue::UsbUnverified)
        );
        assert!(validate_pc_usb_bind(&snap, "a").is_ok());
        assert_eq!(
            validate_pc_peer(&snap, "a", "192.168.42.1:50000".parse().unwrap()),
            Ok(())
        );
        assert_eq!(
            validate_pc_peer(&snap, "a", "192.168.43.1:50000".parse().unwrap()),
            Err(PathIssue::OutsideSubnet)
        );
        // Two USB modems are both returned; no ordering-based trust.
        snap.interfaces.push(iface(
            "d",
            "usb1",
            "192.168.44.10".parse().unwrap(),
            24,
            InterfaceClass::Usb,
            UsbOrigin::Confirmed,
        ));
        assert_eq!(usb_network_candidates(&snap).len(), 2);
        snap.interfaces[1].usb_origin = UsbOrigin::Confirmed;
        snap.interfaces[1].ipv4 = "192.168.42.11".parse().unwrap();
        assert_eq!(
            validate_pc_usb_bind(&snap, "a"),
            Err(PathIssue::AmbiguousSubnet)
        );
        snap.interfaces[1].ipv4 = "192.168.43.11".parse().unwrap();
        snap.routes.push(RouteSnapshot {
            interface: "rndis0".into(),
            network: "192.168.43.0".parse().unwrap(),
            prefix_len: 24,
            gateway: None,
        });
        assert!(validate_pc_usb_bind(&snap, "a").is_ok());
        // A non-overlapping VPN must not block an otherwise direct USB path.
        snap.vpn_active = true;
        assert!(validate_pc_usb_bind(&snap, "a").is_ok());
        // An overlapping VPN/policy subnet blocks it before any socket exists.
        snap.interfaces.push(iface(
            "vpn2",
            "wg0",
            "192.168.42.2".parse().unwrap(),
            24,
            InterfaceClass::Vpn,
            UsbOrigin::NotUsb,
        ));
        assert_eq!(validate_pc_usb_bind(&snap, "a"), Err(PathIssue::VpnRoute));
    }

    #[test]
    fn phone_bind_must_match_direct_usb_subnet_and_reject_wildcard() {
        let snap = HostPathSnapshot {
            generation: 2,
            interfaces: vec![
                iface(
                    "usb",
                    "usb0",
                    "192.168.42.129".parse().unwrap(),
                    24,
                    InterfaceClass::Usb,
                    UsbOrigin::Confirmed,
                ),
                iface(
                    "wifi",
                    "wlan0",
                    "192.168.1.20".parse().unwrap(),
                    24,
                    InterfaceClass::Wifi,
                    UsbOrigin::NotUsb,
                ),
            ],
            routes: vec![],
            vpn_active: false,
        };
        let remote: SocketAddrV4 = "192.168.42.1:47619".parse().unwrap();
        assert_eq!(
            validate_phone_usb_bind(remote, "192.168.42.129".parse().unwrap(), &snap).unwrap(),
            remote
        );
        assert_eq!(
            validate_phone_usb_bind(remote, "0.0.0.0".parse().unwrap(), &snap),
            Err(PathIssue::NotLocal)
        );
        assert_eq!(
            validate_phone_usb_bind(remote, "192.168.1.20".parse().unwrap(), &snap),
            Err(PathIssue::OutsideSubnet)
        );
        assert_eq!(
            validate_phone_usb_bind(
                "10.0.0.1:47619".parse().unwrap(),
                "192.168.42.129".parse().unwrap(),
                &snap
            ),
            Err(PathIssue::OutsideSubnet)
        );
        assert_eq!(
            validate_phone_usb_bind(
                "192.168.42.1:0".parse().unwrap(),
                "192.168.42.129".parse().unwrap(),
                &snap
            ),
            Err(PathIssue::NotLocal)
        );
    }
}
