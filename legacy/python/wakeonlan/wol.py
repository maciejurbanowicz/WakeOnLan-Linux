"""Wake-on-LAN magic packet construction and sending.

Mirrors the macOS project: a 102-byte magic packet (6 * 0xFF followed by the
6-byte MAC repeated 16 times), sent as a UDP datagram to a broadcast address
on a given port (9 by default).
"""

from __future__ import annotations

import re
import socket
from dataclasses import dataclass


class WOLError(Exception):
    """Raised when the magic packet cannot be built or sent."""


_MAC_RE = re.compile(r"^[0-9A-Fa-f]{12}$")


def parse_mac(mac: str) -> bytes:
    """Parse 'AA:BB:CC:DD:EE:FF', 'AA-BB-...', or 'AABBCCDDEEFF' into 6 bytes."""
    cleaned = mac.replace(":", "").replace("-", "").replace(" ", "")
    if not _MAC_RE.match(cleaned):
        raise WOLError(f"MAC address is not valid: {mac!r} (expected 6 hex bytes)")
    return bytes.fromhex(cleaned)


def build_magic_packet(mac_bytes: bytes) -> bytes:
    if len(mac_bytes) != 6:
        raise WOLError("MAC must be 6 bytes")
    return b"\xff" * 6 + mac_bytes * 16


@dataclass
class WOLTarget:
    mac: str
    broadcast: str = "255.255.255.255"
    port: int = 9


def send_magic_packet(target: WOLTarget) -> None:
    """Send a WOL magic packet. Raises WOLError on failure."""
    mac_bytes = parse_mac(target.mac)
    packet = build_magic_packet(mac_bytes)

    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
            # A short send timeout keeps the UI responsive if the route is bad.
            sock.settimeout(2.0)
            sock.sendto(packet, (target.broadcast, target.port))
    except OSError as e:
        raise WOLError(f"Failed to send magic packet: {e}") from e
