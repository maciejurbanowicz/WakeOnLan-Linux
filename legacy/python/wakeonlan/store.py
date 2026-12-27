"""Machine model and persistent store.

Matches the macOS version's data model:

- name:       human-readable label
- mac:        MAC address in any common format
- host:       hostname or IP to probe
- broadcast:  where to send the magic packet (default 255.255.255.255)
- port:       UDP port for the packet (default 9, WOL also traditionally uses 7)
- probe_kind: "icmp" or "tcp" -- what we do to decide online/offline
- probe_port: only used when probe_kind == "tcp"

Stored as JSON under $XDG_CONFIG_HOME/wakeonlan/machines.json, which resolves
to ~/.config/wakeonlan/machines.json on a standard Linux setup.
"""

from __future__ import annotations

import json
import os
import uuid
from dataclasses import dataclass, field, asdict
from enum import Enum
from pathlib import Path


class Status(Enum):
    UNKNOWN = "unknown"
    CHECKING = "checking"
    ONLINE = "online"
    OFFLINE = "offline"


class ProbeKind(Enum):
    ICMP = "icmp"
    TCP = "tcp"


@dataclass
class Machine:
    name: str
    mac: str
    host: str
    broadcast: str = "255.255.255.255"
    port: int = 9
    probe_kind: ProbeKind = ProbeKind.ICMP
    probe_port: int = 22
    id: str = field(default_factory=lambda: str(uuid.uuid4()))
    # Runtime-only, not persisted:
    status: Status = field(default=Status.UNKNOWN, compare=False)
    status_detail: str = field(default="", compare=False)

    def to_dict(self) -> dict:
        d = asdict(self)
        # Persist enums as their string values; drop runtime fields.
        d["probe_kind"] = self.probe_kind.value
        d.pop("status", None)
        d.pop("status_detail", None)
        return d

    @classmethod
    def from_dict(cls, d: dict) -> "Machine":
        kind = ProbeKind(d.get("probe_kind", "icmp"))
        return cls(
            id=d.get("id", str(uuid.uuid4())),
            name=d["name"],
            mac=d["mac"],
            host=d["host"],
            broadcast=d.get("broadcast", "255.255.255.255"),
            port=int(d.get("port", 9)),
            probe_kind=kind,
            probe_port=int(d.get("probe_port", 22)),
        )


def _config_path() -> Path:
    base = os.environ.get("XDG_CONFIG_HOME") or str(Path.home() / ".config")
    return Path(base) / "wakeonlan" / "machines.json"


class MachineStore:
    """Simple JSON-backed store. Single-user, no concurrency assumptions."""

    def __init__(self, path: Path | None = None) -> None:
        self.path = path or _config_path()
        self.machines: list[Machine] = []
        self.load()

    def load(self) -> None:
        if not self.path.exists():
            self.machines = []
            return
        try:
            raw = json.loads(self.path.read_text())
        except (OSError, json.JSONDecodeError):
            # Corrupt or unreadable file -- start fresh rather than crashing.
            self.machines = []
            return
        self.machines = [Machine.from_dict(d) for d in raw.get("machines", [])]

    def save(self) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        payload = {"version": 1, "machines": [m.to_dict() for m in self.machines]}
        # Atomic-ish write: tmp file then rename.
        tmp = self.path.with_suffix(".json.tmp")
        tmp.write_text(json.dumps(payload, indent=2))
        tmp.replace(self.path)

    def add(self, machine: Machine) -> None:
        self.machines.append(machine)
        self.save()

    def update(self, machine: Machine) -> None:
        for i, existing in enumerate(self.machines):
            if existing.id == machine.id:
                # Preserve runtime fields from the caller's copy.
                self.machines[i] = machine
                break
        self.save()

    def remove(self, machine_id: str) -> None:
        self.machines = [m for m in self.machines if m.id != machine_id]
        self.save()

    def find(self, machine_id: str) -> Machine | None:
        for m in self.machines:
            if m.id == machine_id:
                return m
        return None
