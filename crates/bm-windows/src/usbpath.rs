//! Windows verified USB network path discovery via PowerShell read-only queries.
//! No driver installation, firewall change, network profile change or physical
//! loopback capture is performed.
use bm_network::*;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SCRIPT: &str = r#"
$ErrorActionPreference='SilentlyContinue'
$adapters = @(Get-NetAdapter | ForEach-Object {
  [pscustomobject]@{ name=$_.Name; alias=$_.InterfaceAlias; status=[string]$_.Status; description=[string]$_.InterfaceDescription; pnp=[string]$_.PnPDeviceID }
})
$ips = @(Get-NetIPAddress -AddressFamily IPv4 | ForEach-Object {
  [pscustomobject]@{ alias=$_.InterfaceAlias; ip=[string]$_.IPAddress; prefix=[int]$_.PrefixLength }
})
$routes = @(Get-NetRoute -AddressFamily IPv4 | ForEach-Object {
  [pscustomobject]@{ alias=$_.InterfaceAlias; dest=[string]$_.DestinationPrefix; next=[string]$_.NextHop }
})
[pscustomobject]@{ adapters=$adapters; ips=$ips; routes=$routes } | ConvertTo-Json -Depth 4 -Compress
"#;

fn parse_prefix(s: &str) -> Option<(Ipv4Addr, u8)> {
    let (ip, prefix) = s.split_once('/')?;
    let ip: Ipv4Addr = ip.parse().ok()?;
    let prefix: u8 = prefix.parse().ok()?;
    (prefix <= 32).then_some((ip, prefix))
}

pub fn snapshot() -> HostPathSnapshot {
    let mut child = match Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            SCRIPT,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return HostPathSnapshot::default(),
    };
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return HostPathSnapshot::default();
            }
        }
    }
    let out = match child.wait_with_output() {
        Ok(o) if o.status.success() => o,
        _ => return HostPathSnapshot::default(),
    };
    let value: serde_json::Value = match serde_json::from_slice(&out.stdout) {
        Ok(v) => v,
        Err(_) => return HostPathSnapshot::default(),
    };
    let mut interfaces = Vec::new();
    let adapters = value
        .get("adapters")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let ips = value
        .get("ips")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for (idx, ad) in adapters.iter().enumerate() {
        let alias = ad.get("alias").and_then(|v| v.as_str()).unwrap_or("");
        let name = ad.get("name").and_then(|v| v.as_str()).unwrap_or(alias);
        let status = ad.get("status").and_then(|v| v.as_str()).unwrap_or("");
        let desc = ad
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let pnp = ad.get("pnp").and_then(|v| v.as_str()).unwrap_or("");
        let class = if desc.contains("vpn")
            || desc.contains("wireguard")
            || desc.contains("tailscale")
            || class_name_is_vpn(name)
        {
            InterfaceClass::Vpn
        } else if pnp.to_ascii_uppercase().starts_with("USB\\") {
            InterfaceClass::Usb
        } else {
            InterfaceClass::classify_name(name)
        };
        let up = status.eq_ignore_ascii_case("Up");
        for ipv in ips
            .iter()
            .filter(|i| i.get("alias").and_then(|v| v.as_str()) == Some(alias))
        {
            let Some(ip) = ipv
                .get("ip")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<Ipv4Addr>().ok())
            else {
                continue;
            };
            let prefix = ipv.get("prefix").and_then(|v| v.as_u64()).unwrap_or(24) as u8;
            // USB PnP parent plus a usable IPv4 is OS evidence; peer and direct
            // route validation still run before a socket/listener is trusted.
            let usb_origin =
                if pnp.to_ascii_uppercase().starts_with("USB\\") && class != InterfaceClass::Vpn {
                    UsbOrigin::Confirmed
                } else if class == InterfaceClass::Usb {
                    UsbOrigin::Unconfirmed
                } else {
                    UsbOrigin::NotUsb
                };
            interfaces.push(InterfaceSnapshot {
                id: format!("win-{idx}-{name}"),
                name: name.to_string(),
                ipv4: ip,
                prefix_len: prefix.min(32),
                up,
                class,
                usb_origin,
                generation: 1,
            });
        }
    }
    let mut routes = Vec::new();
    for r in value
        .get("routes")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
    {
        let alias = r.get("alias").and_then(|v| v.as_str()).unwrap_or("");
        // Match route alias to adapter name via interfaces: Get-NetRoute uses
        // InterfaceAlias, adapters carry both; best effort map by scanning ips
        // is not needed because validate compares interface names. Use alias
        // as route interface name if no adapter name matches.
        let iface = interfaces
            .iter()
            .find(|i| alias == i.name)
            .map(|i| i.name.clone())
            .unwrap_or_else(|| alias.to_string());
        let Some(dest) = r
            .get("dest")
            .and_then(|v| v.as_str())
            .and_then(parse_prefix)
        else {
            continue;
        };
        let next = r.get("next").and_then(|v| v.as_str()).unwrap_or("");
        let gateway = next
            .parse::<Ipv4Addr>()
            .ok()
            .filter(|ip| !ip.is_unspecified());
        routes.push(RouteSnapshot {
            interface: iface,
            network: dest.0,
            prefix_len: dest.1,
            gateway,
        });
    }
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
    snap.generation = h.max(1);
    snap
}

fn class_name_is_vpn(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("tun") || n.starts_with("wg") || n.contains("vpn") || n.contains("tailscale")
}

use std::os::windows::process::CommandExt;

pub fn candidates() -> Vec<InterfaceSnapshot> {
    usb_network_candidates(&snapshot())
        .into_iter()
        .cloned()
        .collect()
}

pub fn verify_usb_path(local: SocketAddr, peer: Option<SocketAddr>) -> Result<(), PathIssue> {
    let snap = snapshot();
    let SocketAddr::V4(local_v4) = local else {
        return Err(PathIssue::UsbUnverified);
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
    let checked = validate_pc_usb_bind(&snap, &id)?;
    if checked.ip() != local_v4.ip() {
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
