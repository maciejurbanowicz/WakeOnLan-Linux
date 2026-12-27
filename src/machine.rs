//! Machine model and validation of user input.

use std::net::{Ipv4Addr, Ipv6Addr};

use gtk::glib;
use serde::{Deserialize, Serialize};

use crate::wol::{format_mac, parse_mac};

pub const DEFAULT_BROADCAST: &str = "255.255.255.255";
pub const DEFAULT_WOL_PORT: u16 = 9;
pub const DEFAULT_PROBE_PORT: u16 = 22;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProbeKind {
    #[default]
    Icmp,
    Tcp,
}

/// Runtime-only state, never written to disk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Unknown,
    Checking,
    Online,
    Offline,
    /// The probe itself could not run (e.g. no `ping` binary), so nothing is
    /// known about the machine. Carries the reason.
    ProbeFailed(String),
}

// Every field that has a sensible default must keep its `serde(default)`, so
// that files saved before the field existed stay readable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    #[serde(default = "new_id")]
    pub id: String,
    pub name: String,
    pub mac: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_broadcast")]
    pub broadcast: String,
    #[serde(default = "default_wol_port")]
    pub port: u16,
    #[serde(default)]
    pub probe_kind: ProbeKind,
    #[serde(default = "default_probe_port")]
    pub probe_port: u16,
    #[serde(skip)]
    pub status: Status,
}

pub fn new_id() -> String {
    glib::uuid_string_random().into()
}
fn default_broadcast() -> String {
    DEFAULT_BROADCAST.into()
}
fn default_wol_port() -> u16 {
    DEFAULT_WOL_PORT
}
fn default_probe_port() -> u16 {
    DEFAULT_PROBE_PORT
}

/// The editor field a validation error belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Mac,
    Host,
    Broadcast,
    Port,
    ProbePort,
}

/// Raw text as typed into the editor.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub name: String,
    pub mac: String,
    pub host: String,
    pub broadcast: String,
    pub port: String,
    pub probe_kind: ProbeKind,
    pub probe_port: String,
}

impl Draft {
    /// Check and normalise the input. `id` is the machine being edited, or
    /// `None` when adding a new one.
    pub fn validate(&self, id: Option<&str>) -> Result<Machine, (Field, &'static str)> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err((Field::Name, "Name is required."));
        }
        let mac = parse_mac(&self.mac).ok_or((
            Field::Mac,
            "Invalid MAC address (expected 6 hex bytes, e.g. AA:BB:CC:DD:EE:FF).",
        ))?;
        let host = self.host.trim();
        if host.is_empty() {
            return Err((Field::Host, "Host/IP is required for the status check."));
        }
        if !is_valid_host(host) {
            return Err((
                Field::Host,
                "Host must be an IP address or hostname (letters, digits, dots, hyphens).",
            ));
        }
        let broadcast = match self.broadcast.trim() {
            "" => DEFAULT_BROADCAST,
            other => other,
        };
        if !is_valid_host(broadcast) {
            return Err((
                Field::Broadcast,
                "Broadcast must be an IPv4 address (e.g. 192.168.1.255) or hostname.",
            ));
        }
        let port = parse_port(&self.port)
            .ok_or((Field::Port, "Port must be a number between 1 and 65535."))?;
        let probe_port = match (parse_port(&self.probe_port), self.probe_kind) {
            (Some(p), _) => p,
            // The field is hidden for ICMP, so don't complain about it.
            (None, ProbeKind::Icmp) => DEFAULT_PROBE_PORT,
            (None, ProbeKind::Tcp) => {
                return Err((
                    Field::ProbePort,
                    "TCP port must be a number between 1 and 65535.",
                ));
            }
        };

        Ok(Machine {
            id: id.map_or_else(new_id, str::to_owned),
            name: name.into(),
            mac: format_mac(mac),
            host: host.into(),
            broadcast: broadcast.into(),
            port,
            probe_kind: self.probe_kind,
            probe_port,
            status: Status::Unknown,
        })
    }
}

fn parse_port(s: &str) -> Option<u16> {
    let s = s.trim();
    // u16::from_str would also accept a leading "+".
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok().filter(|p| *p > 0)
}

/// Accepts an IPv4 address, an IPv6 address, or a DNS hostname. Anything made
/// only of digits and dots must be a well-formed IPv4 address, so typos like
/// "192.168.1" or "192.168.1.256" are caught.
pub fn is_valid_host(s: &str) -> bool {
    if s.contains(':') {
        // IPv6 literal, optionally with a zone ("%eth0").
        let (addr, zone_ok) = match s.split_once('%') {
            Some((addr, zone)) => (
                addr,
                !zone.is_empty() && zone.bytes().all(|b| b.is_ascii_graphic()),
            ),
            None => (s, true),
        };
        return zone_ok && addr.parse::<Ipv6Addr>().is_ok();
    }
    if s.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return s.parse::<Ipv4Addr>().is_ok();
    }
    // Underscores are not legal DNS, but some LAN names use them. One trailing
    // dot (fully-qualified form) is allowed.
    let name = s.strip_suffix('.').unwrap_or(s);
    name.len() <= 253
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> Draft {
        Draft {
            name: " NAS ".into(),
            mac: "aabb.ccdd.eeff\n".into(),
            host: " nas.lan ".into(),
            broadcast: "".into(),
            port: " 9 ".into(),
            probe_kind: ProbeKind::Icmp,
            probe_port: "".into(),
        }
    }

    #[test]
    fn hosts() {
        for ok in [
            "192.168.1.10",
            "nas",
            "nas.lan",
            "nas.lan.",
            "my_box",
            "::1",
            "fe80::1%eth0",
        ] {
            assert!(is_valid_host(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "192.168.1",
            "192.168.1.256",
            "-f",
            "a-.lan",
            "a..b",
            "a b",
            "żółw",
            "fe80::1%",
            "fe80::zz",
        ] {
            assert!(!is_valid_host(bad), "{bad}");
        }
    }

    #[test]
    fn draft_is_normalised() {
        let m = draft().validate(Some("id-1")).unwrap();
        assert_eq!(m.id, "id-1");
        assert_eq!(m.name, "NAS");
        assert_eq!(m.mac, "AA:BB:CC:DD:EE:FF");
        assert_eq!(m.host, "nas.lan");
        assert_eq!(m.broadcast, DEFAULT_BROADCAST);
        assert_eq!((m.port, m.probe_port), (9, 22));
    }

    #[test]
    fn draft_errors_name_the_field() {
        let field = |f: fn(&mut Draft)| {
            let mut d = draft();
            f(&mut d);
            d.validate(None).unwrap_err().0
        };
        assert_eq!(field(|d| d.name = "  ".into()), Field::Name);
        assert_eq!(field(|d| d.mac = "nope".into()), Field::Mac);
        assert_eq!(field(|d| d.host = "-c5".into()), Field::Host);
        assert_eq!(field(|d| d.broadcast = "10.0.0".into()), Field::Broadcast);
        for port in ["0", "65536", "+9", ""] {
            let d = Draft {
                port: port.into(),
                ..draft()
            };
            assert_eq!(d.validate(None).unwrap_err().0, Field::Port, "{port}");
        }
        assert_eq!(field(|d| d.probe_kind = ProbeKind::Tcp), Field::ProbePort);
    }
}
