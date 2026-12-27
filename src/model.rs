//! What we know about the user's Tailscale network.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::{collections::HashMap, net::Ipv4Addr};

/// `TaildropTarget` in Tailscale's status when a device is ready for files.
const TAILDROP_AVAILABLE: i64 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub os: String,
    pub address: String,
    pub online: bool,
    pub can_receive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub state: String,
    pub devices: Vec<Device>,
}

#[derive(Deserialize)]
struct Status {
    #[serde(rename = "BackendState")]
    state: String,
    #[serde(rename = "Peer")]
    peers: Option<HashMap<String, Peer>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Peer {
    #[serde(rename = "ID")]
    id: String,
    #[serde(rename = "HostName")]
    host_name: String,
    #[serde(rename = "DNSName")]
    dns_name: String,
    #[serde(rename = "OS")]
    os: String,
    #[serde(rename = "TailscaleIPs")]
    addresses: Option<Vec<String>>,
    #[serde(rename = "Online")]
    online: bool,
    #[serde(rename = "TaildropTarget")]
    taildrop: Option<i64>,
    #[serde(rename = "NoFileSharingReason")]
    refusal: String,
}

impl From<Peer> for Device {
    fn from(peer: Peer) -> Device {
        let label = peer.dns_name.split('.').next().unwrap_or_default();
        let name = if label.is_empty() {
            peer.host_name
        } else {
            label.to_string()
        };
        let address = peer
            .addresses
            .unwrap_or_default()
            .into_iter()
            .find(|a| a.parse::<Ipv4Addr>().is_ok())
            .unwrap_or_default();
        // Tailscale before 1.82 doesn't say, so let the user try.
        let ready = peer.taildrop.is_none_or(|t| t == TAILDROP_AVAILABLE);
        let can_receive = peer.online && ready && peer.refusal.is_empty() && !address.is_empty();
        Device {
            can_receive,
            id: peer.id,
            name,
            os: peer.os,
            address,
            online: peer.online,
        }
    }
}

/// Reads the output of `tailscale status --json`.
pub fn parse_status(json: &str) -> Result<Network> {
    let status: Status =
        serde_json::from_str(json).context("Couldn't understand Tailscale's status")?;
    let mut devices: Vec<Device> = status
        .peers
        .unwrap_or_default()
        .into_values()
        .map(Device::from)
        .collect();
    devices.sort_by(|a, b| (!a.online, &a.name, &a.id).cmp(&(!b.online, &b.name, &b.id)));
    Ok(Network {
        state: status.state,
        devices,
    })
}

/// Makes a name from outside safe to draw: control characters could move the
/// cursor or change the terminal's colours.
pub fn display_safe(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '�' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(name: &str, online: bool, target: u8) -> String {
        format!(
            r#""key-{name}": {{"ID": "id-{name}", "HostName": "Host {name}",
            "DNSName": "{name}.example.ts.net.", "OS": "linux",
            "TailscaleIPs": ["fd7a::1", "100.64.0.2"], "Online": {online},
            "TaildropTarget": {target}, "NoFileSharingReason": ""}}"#
        )
    }

    fn network(peers: &[String]) -> Network {
        let json = format!(
            r#"{{"BackendState": "Running", "Peer": {{{}}}}}"#,
            peers.join(",")
        );
        parse_status(&json).unwrap()
    }

    #[test]
    fn online_target_can_receive() {
        let network = network(&[peer("laptop", true, 1)]);
        assert_eq!(network.state, "Running");
        assert_eq!(
            network.devices,
            [Device {
                id: "id-laptop".into(),
                name: "laptop".into(),
                os: "linux".into(),
                address: "100.64.0.2".into(),
                online: true,
                can_receive: true,
            }]
        );
    }

    #[test]
    fn offline_target_cannot_receive() {
        assert!(!network(&[peer("phone", false, 5)]).devices[0].can_receive);
    }

    #[test]
    fn device_without_ipv4_cannot_receive() {
        let json = r#"{"BackendState": "Running", "Peer": {"k": {"ID": "1", "HostName": "tv",
            "DNSName": "", "Online": true, "TaildropTarget": 1, "TailscaleIPs": null}}}"#;
        let device = &parse_status(json).unwrap().devices[0];
        assert_eq!(device.name, "tv");
        assert!(!device.can_receive);
    }

    #[test]
    fn null_peers_is_empty() {
        let network = parse_status(r#"{"BackendState": "Stopped", "Peer": null}"#).unwrap();
        assert_eq!(network.state, "Stopped");
        assert!(network.devices.is_empty());
    }

    #[test]
    fn sorts_online_first_then_name() {
        let network = network(&[
            peer("alpha", false, 5),
            peer("zeta", true, 1),
            peer("beta", true, 1),
        ]);
        let names: Vec<_> = network.devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["beta", "zeta", "alpha"]);
    }

    #[test]
    fn control_characters_are_replaced() {
        assert_eq!(display_safe("a\u{1b}[31m"), "a�[31m");
    }

    #[test]
    fn older_tailscale_without_taildrop_field_can_still_try() {
        let peer = |reason: &str| {
            let json = format!(
                r#"{{"BackendState": "Running", "Peer": {{"k": {{"ID": "1", "HostName": "nas",
                "Online": true, "TailscaleIPs": ["100.64.0.9"], "NoFileSharingReason": "{reason}"}}}}}}"#
            );
            parse_status(&json).unwrap().devices.remove(0)
        };
        assert!(peer("").can_receive);
        assert!(!peer("owned by someone else").can_receive);
    }
}
