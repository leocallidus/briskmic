//! Linux verified USB network path discovery. Evidence combines sysfs USB
//! parentage, driver/interface class, the interface's direct IPv4 route and
//! the peer address check; an interface name or private IPv4 is never enough.
use bm_desktop_common::migration::SlotError;
use bm_network::*;
use std::fs;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

fn read_trim(path: &str) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn iface_up(name: &str) -> bool {
    match read_trim(&format!("/sys/class/net/{name}/operstate")).as_deref() {
        Some("down") | Some("lowerlayerdown") | Some("notpresent") => false,
        Some("up") | Some("unknown") => true,
        _ => {
            // Virtual test interfaces may not expose operstate; check flags.
            let path = format!("/sys/class/net/{name}/flags");
            read_trim(&path)
                .and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
                .is_some_and(|f| f & 1 != 0)
        }
    }
}

fn confirmed_usb_net(driver: &str, class: Option<u8>, subclass: Option<u8>) -> bool {
    match driver {
        // RNDIS uses the Wireless Controller / Miscellaneous interface class.
        "rndis_host" => class == Some(0xE0),
        // Phone USB tethering commonly exposes CDC NCM (Pixel/Android 14+)
        // or CDC ECM. Require the exact CDC communications class/subclass and
        // the corresponding kernel driver; a bare interface name is not enough.
        "cdc_ncm" => class == Some(0x02) && subclass == Some(0x0D),
        "cdc_ether" => class == Some(0x02) && subclass == Some(0x06),
        _ => false,
    }
}

fn usb_origin(name: &str) -> (InterfaceClass, UsbOrigin, Option<String>) {
    let class = InterfaceClass::classify_name(name);
    let device = fs::canonicalize(format!("/sys/class/net/{name}/device")).ok();
    let Some(device) = device else {
        return (class, UsbOrigin::NotUsb, None);
    };
    let path = device.to_string_lossy();
    if class == InterfaceClass::Loopback {
        return (class, UsbOrigin::NotUsb, None);
    }
    if !path.contains("/usb") && !path.contains("/devices/pci") {
        return (class, UsbOrigin::NotUsb, None);
    }
    // A USB device must have an idVendor on some ancestor (the interface node
    // itself usually lacks it, so walk up a few sysfs parents).
    let iface_node = device.clone();
    let mut usb_device = None;
    let mut cur = device.as_path();
    for _ in 0..6 {
        if cur.join("idVendor").exists() {
            usb_device = Some(cur.to_path_buf());
            break;
        }
        match cur.parent() {
            Some(p) => cur = p,
            None => break,
        }
    }
    let Some(usb_dev) = usb_device else {
        return (InterfaceClass::Unknown, UsbOrigin::Unconfirmed, None);
    };
    let driver = read_trim(&format!("/sys/class/net/{name}/device/uevent"))
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("DRIVER=").map(str::to_string))
        })
        .unwrap_or_default();
    let iface_class = read_trim(&format!("{}/bInterfaceClass", iface_node.display()))
        .and_then(|v| u8::from_str_radix(v.trim_start_matches("0x"), 16).ok());
    let iface_subclass = read_trim(&format!("{}/bInterfaceSubClass", iface_node.display()))
        .and_then(|v| u8::from_str_radix(v.trim_start_matches("0x"), 16).ok());
    let product = read_trim(&format!("{}/product", usb_dev.display()));
    let tether_driver = matches!(
        driver.as_str(),
        "rndis_host" | "cdc_ncm" | "cdc_ether" | "rndis_wlan"
    );
    // USB bus parentage plus the exact kernel networking driver and CDC/RNDIS
    // interface class/subclass is hardware evidence. The direct subnet route
    // and the accepted peer address are still checked again before audio.
    let origin = if class == InterfaceClass::Vpn
        || class == InterfaceClass::Loopback
        || class == InterfaceClass::Virtual
    {
        UsbOrigin::NotUsb
    } else if confirmed_usb_net(&driver, iface_class, iface_subclass) {
        UsbOrigin::Confirmed
    } else if tether_driver || iface_class.is_some() {
        UsbOrigin::Unconfirmed
    } else {
        UsbOrigin::NotUsb
    };
    let new_class = if origin != UsbOrigin::NotUsb {
        InterfaceClass::Usb
    } else {
        class
    };
    (new_class, origin, product)
}

fn read_routes() -> Vec<RouteSnapshot> {
    let Ok(text) = fs::read_to_string("/proc/net/route") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if i == 0 {
            continue;
        }
        let f: Vec<_> = line.split_whitespace().collect();
        if f.len() < 8 {
            continue;
        }
        let parse_hex = |s: &str| u32::from_str_radix(s, 16).ok().map(u32::swap_bytes);
        let Some(dest) = parse_hex(f[1]) else {
            continue;
        };
        let Some(gw) = parse_hex(f[2]) else { continue };
        let Some(mask) = parse_hex(f[7]) else {
            continue;
        };
        let prefix = mask.count_ones() as u8;
        if prefix > 32 {
            continue;
        }
        let gateway = (gw != 0).then(|| Ipv4Addr::from(gw));
        out.push(RouteSnapshot {
            interface: f[0].to_string(),
            network: Ipv4Addr::from(dest & mask),
            prefix_len: prefix,
            gateway,
        });
    }
    out
}

pub fn snapshot() -> HostPathSnapshot {
    let mut interfaces = Vec::new();
    let ifs = if_addrs::get_if_addrs().unwrap_or_default();
    for (idx, it) in ifs.into_iter().enumerate() {
        let if_addrs::IfAddr::V4(v4) = it.addr else {
            continue;
        };
        let name = it.name;
        let (class, origin, _product) = usb_origin(&name);
        let up = it.oper_status != if_addrs::IfOperStatus::Down && iface_up(&name);
        interfaces.push(InterfaceSnapshot {
            id: format!("lin-{idx}-{name}"),
            name,
            ipv4: v4.ip,
            prefix_len: v4.prefixlen,
            up,
            class,
            usb_origin: origin,
            generation: 1,
        });
    }
    let routes = read_routes();
    let vpn_active = interfaces
        .iter()
        .any(|i| i.up && i.class == InterfaceClass::Vpn);
    let mut snap = HostPathSnapshot {
        generation: 1,
        interfaces,
        routes,
        vpn_active,
    };
    let mut h = 0xcbf29ce484222325u64;
    for i in &snap.interfaces {
        for b in i.name.bytes().chain(i.ipv4.octets()).chain([
            i.prefix_len,
            i.up as u8,
            i.usb_origin as u8,
        ]) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    for r in &snap.routes {
        for b in r
            .interface
            .bytes()
            .chain(r.network.octets())
            .chain([r.prefix_len])
        {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    snap.generation = h.max(1);
    snap
}

pub fn verify_usb_path(local: SocketAddr, peer: Option<SocketAddr>) -> Result<(), PathIssue> {
    let snap = snapshot();
    let local_v4 = match local {
        SocketAddr::V4(v) => v,
        _ => return Err(PathIssue::UsbUnverified),
    };
    let candidates: Vec<_> = snap
        .interfaces
        .iter()
        .filter(|i| i.ipv4 == *local_v4.ip() && i.up)
        .collect();
    if candidates.len() != 1 {
        return Err(PathIssue::UsbUnverified);
    }
    let id = candidates[0].id.clone();
    // Confirm the bind address by running the same pure validator used by UI.
    let validated = validate_pc_usb_bind(&snap, &id)?;
    if validated.ip() != local_v4.ip() {
        return Err(PathIssue::UsbUnverified);
    }
    if let Some(peer) = peer {
        let SocketAddr::V4(p) = peer else {
            return Err(PathIssue::UsbUnverified);
        };
        validate_pc_peer(&snap, &id, SocketAddrV4::new(*p.ip(), p.port()))?;
    }
    Ok(())
}

pub fn candidates() -> Vec<InterfaceSnapshot> {
    usb_network_candidates(&snapshot())
        .into_iter()
        .cloned()
        .collect()
}

pub fn _slot_error_code(e: SlotError) -> &'static str {
    e.code()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirmed_usb_net_requires_exact_driver_and_interface_class() {
        assert!(confirmed_usb_net("rndis_host", Some(0xE0), None));
        assert!(confirmed_usb_net("cdc_ncm", Some(0x02), Some(0x0D)));
        assert!(confirmed_usb_net("cdc_ether", Some(0x02), Some(0x06)));
        assert!(!confirmed_usb_net("cdc_ncm", Some(0x02), Some(0x06)));
        assert!(!confirmed_usb_net("cdc_ncm", Some(0xE0), Some(0x0D)));
        assert!(!confirmed_usb_net("cdc_ether", Some(0x02), Some(0x0D)));
        assert!(!confirmed_usb_net("rndis_host", Some(0x02), Some(0x0D)));
        assert!(!confirmed_usb_net("cdc_mbim", Some(0x02), Some(0x0E)));
        assert!(!confirmed_usb_net("unknown", Some(0x02), Some(0x0D)));
    }

    #[test]
    fn snapshot_is_stable_and_does_not_trust_names_alone() {
        let a = snapshot();
        let b = snapshot();
        assert_eq!(a.generation, b.generation);
        // Virtual/bridge names are never Confirmed USB paths.
        for i in &a.interfaces {
            if i.name.starts_with("vmnet") || i.name.starts_with("tun") {
                assert_ne!(i.usb_origin, UsbOrigin::Confirmed);
            }
        }
    }
}
