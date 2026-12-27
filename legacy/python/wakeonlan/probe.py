"""Host status probing.

Two independent probe strategies:

- ``IcmpPing``: shells out to ``/bin/ping`` (or ``/usr/bin/ping``). This works on
  any stock Linux distro without root, as long as ``ping`` has the
  ``cap_net_raw+ep`` capability set (the default on NixOS, Ubuntu, Debian,
  Fedora, Arch, ...).
- ``TcpProbe``: attempts a TCP connect to a configurable port. Useful for
  machines that drop ICMP, or when you want to confirm a specific service is
  up (22 for SSH, 445 for SMB, 3389 for RDP, 5900 for VNC).

Both probes are synchronous and have a short timeout, so they're safe to call
from a background thread.
"""

from __future__ import annotations

import shutil
import socket
import subprocess
from dataclasses import dataclass


def _find_ping() -> str | None:
    # Respect $PATH first, then fall back to common absolute locations (NixOS
    # puts coreutils/iputils under /run/current-system/sw/bin, which is already
    # on $PATH for logged-in users, so shutil.which handles it).
    which = shutil.which("ping")
    if which:
        return which
    for candidate in ("/bin/ping", "/usr/bin/ping", "/sbin/ping"):
        if shutil.which(candidate):
            return candidate
    return None


@dataclass
class ProbeResult:
    ok: bool
    detail: str = ""


class IcmpPing:
    """One ICMP echo, short deadline."""

    def __init__(self, timeout_seconds: float = 2.0) -> None:
        self.timeout_seconds = timeout_seconds

    def probe(self, host: str) -> ProbeResult:
        ping = _find_ping()
        if ping is None:
            return ProbeResult(False, "ping binary not found on PATH")

        # -c 1: one packet; -W: deadline in seconds (iputils); -n: numeric only.
        cmd = [ping, "-c", "1", "-W", str(int(self.timeout_seconds)), "-n", host]
        try:
            res = subprocess.run(
                cmd,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                # Hard wall-clock cap in case ping hangs on name resolution.
                timeout=self.timeout_seconds + 1.0,
            )
        except subprocess.TimeoutExpired:
            return ProbeResult(False, "ping timed out")
        except OSError as e:
            return ProbeResult(False, f"ping failed to start: {e}")

        return ProbeResult(res.returncode == 0,
                           "reply received" if res.returncode == 0 else "no reply")


class TcpProbe:
    """Try to open a TCP connection; success means the port is accepting."""

    def __init__(self, port: int, timeout_seconds: float = 2.0) -> None:
        self.port = port
        self.timeout_seconds = timeout_seconds

    def probe(self, host: str) -> ProbeResult:
        try:
            # socket.create_connection handles A/AAAA resolution and IPv4/IPv6.
            with socket.create_connection((host, self.port),
                                          timeout=self.timeout_seconds):
                return ProbeResult(True, f"tcp/{self.port} open")
        except (socket.timeout, TimeoutError):
            return ProbeResult(False, f"tcp/{self.port} timeout")
        except OSError as e:
            return ProbeResult(False, f"tcp/{self.port} {e.strerror or e}")
