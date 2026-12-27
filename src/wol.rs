//! Magic packet construction and sending.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs, UdpSocket};

/// Parses "AA:BB:CC:DD:EE:FF", "AA-BB-...", "aabb.ccdd.eeff" (Cisco) or
/// "AABBCCDDEEFF". Separators and whitespace are ignored; anything else that
/// isn't a hex digit makes the MAC invalid.
pub fn parse_mac(s: &str) -> Option<[u8; 6]> {
    let digits = s
        .chars()
        .filter(|c| !matches!(c, ':' | '-' | '.') && !c.is_whitespace())
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<Vec<u8>>>()?;
    if digits.len() != 12 {
        return None;
    }
    Some(std::array::from_fn(|i| {
        digits[2 * i] << 4 | digits[2 * i + 1]
    }))
}

/// Canonical display/storage form: "AA:BB:CC:DD:EE:FF".
pub fn format_mac(mac: [u8; 6]) -> String {
    mac.map(|b| format!("{b:02X}")).join(":")
}

/// 6 x 0xFF followed by the MAC repeated 16 times.
pub fn magic_packet(mac: [u8; 6]) -> [u8; 102] {
    std::array::from_fn(|i| if i < 6 { 0xFF } else { mac[i % 6] })
}

/// Sends one magic packet. Blocks while resolving `broadcast` if it is a
/// hostname, so call it off the main thread.
pub fn send(mac: &str, broadcast: &str, port: u16) -> io::Result<()> {
    let mac = parse_mac(mac)
        .ok_or_else(|| io::Error::other("MAC address is not valid (expected 6 hex bytes)"))?;
    let addrs: Vec<SocketAddr> = (broadcast, port).to_socket_addrs()?.collect();
    // Broadcast only exists in IPv4, so prefer it when a name has both.
    let addr = addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or(addrs.first())
        .ok_or_else(|| io::Error::other("broadcast address did not resolve"))?;

    let socket = if addr.is_ipv4() {
        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?
    } else {
        UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0))?
    };
    socket.set_broadcast(true)?;
    socket.send_to(&magic_packet(mac), addr)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const MAC: [u8; 6] = [0xDE, 0xAD, 0xBE, 0xEF, 0x12, 0x34];

    #[test]
    fn mac_formats() {
        for s in [
            "DE:AD:BE:EF:12:34",
            "de-ad-be-ef-12-34",
            "dead.beef.1234",
            "DEADBEEF1234",
            " de ad be ef 12 34\n",
        ] {
            assert_eq!(parse_mac(s), Some(MAC), "{s:?}");
        }
        for s in [
            "",
            "DE:AD:BE:EF:12",
            "DE:AD:BE:EF:12:34:56",
            "+E:AD:BE:EF:12:34",
            "ZZ:AD:BE:EF:12:34",
        ] {
            assert_eq!(parse_mac(s), None, "{s:?}");
        }
        assert_eq!(format_mac(MAC), "DE:AD:BE:EF:12:34");
    }

    #[test]
    fn packet_layout() {
        let p = magic_packet(MAC);
        assert_eq!(p[..6], [0xFF; 6]);
        assert!(p[6..].chunks(6).all(|c| c == MAC));
    }

    #[test]
    fn sends_over_udp() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let port = rx.local_addr().unwrap().port();
        send("dead.beef.1234", "127.0.0.1", port).unwrap();
        let mut buf = [0; 256];
        let n = rx.recv(&mut buf).unwrap();
        assert_eq!(buf[..n], magic_packet(MAC));
    }
}
