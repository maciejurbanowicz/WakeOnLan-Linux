# Wake on LAN (Linux)

A small GTK 4 / libadwaita desktop app to:

- store a list of machines with MAC address and hostname/IP,
- send Wake-on-LAN magic packets to each one,
- show a green/red status indicator driven by a periodic **ICMP ping** *or*
  **TCP connect** probe (configurable per machine).

It is the Linux counterpart of the SwiftUI macOS project, with the same data
model and workflow. Persistent state is stored at
`$XDG_CONFIG_HOME/wakeonlan/machines.json` (usually
`~/.config/wakeonlan/machines.json`).

## Requirements

- Python 3.10+
- GTK 4 and libadwaita 1
- PyGObject 3 with GI typelibs for Gtk 4 and Adw 1
- `iputils` ping binary (for ICMP probes) -- already capability-enabled on
  every major distro, no setuid / no root needed

## Install and run

### NixOS

From the project root:

```sh
nix-shell
python -m wakeonlan
```

The provided `shell.nix` pulls `gtk4`, `libadwaita`, `pygobject3`,
`gobject-introspection`, and `iputils`, and wires up `GI_TYPELIB_PATH` so
PyGObject can discover the Gtk 4 and Adw 1 typelibs.

If you want it always available, add a wrapper as a home-manager or system
package later -- for a first iteration `nix-shell` is the simplest path.

### Ubuntu / Debian

```sh
sudo apt install python3-gi python3-gi-cairo gir1.2-gtk-4.0 gir1.2-adw-1 iputils-ping
pip install --user .
wakeonlan
```

`pip install --user .` installs a `wakeonlan` script into `~/.local/bin`, so
make sure that is on your `$PATH`. PyGObject is pulled from the distro
(`python3-gi`) rather than PyPI because the distro build ships the matching
typelibs and avoids a source build of the C extension.

### Fedora / Arch (for reference)

- Fedora: `sudo dnf install python3-gobject gtk4 libadwaita`
- Arch: `sudo pacman -S python-gobject gtk4 libadwaita`

## Usage

- **+** in the toolbar: add a machine (name, MAC, host, broadcast, WOL port,
  status probe).
- **Wake** on a row: send the magic packet and trigger a status recheck 8 s
  later.
- **Three-dot menu** on a row: ping now, edit, or delete.
- **Refresh** in the toolbar: probe every machine.

### Choosing the probe

- **ICMP ping** is the same behavior as the macOS app. It works on every
  distro I can think of out of the box, because `ping` has
  `cap_net_raw+ep` set and does not need root.
- **TCP connect** is the right choice when the target drops ICMP (common on
  Windows machines with the default firewall) or when you want a probe that
  confirms a specific service is up -- typical ports:
  - `22` for SSH on Linux
  - `445` for SMB on Windows file servers
  - `3389` for RDP on Windows
  - `5900` for VNC

You pick per machine, so you can mix and match across your fleet
(desktops, servers, the NAS, etc.).

## File layout

```
wakeonlan-linux/
|-- pyproject.toml
|-- shell.nix
|-- README.md
|-- packaging/
|   `-- space.murb.WakeOnLAN.desktop
`-- wakeonlan/
    |-- __init__.py
    |-- __main__.py        # `python -m wakeonlan` entry point
    |-- wol.py             # magic packet + UDP send
    |-- probe.py           # IcmpPing / TcpProbe
    |-- store.py           # Machine model + JSON store
    `-- ui.py              # GTK 4 / libadwaita UI
```

## A few design notes

- **Threading model.** The GTK main loop is single-threaded. The UDP send,
  ICMP ping, and TCP probes run on a short-lived background thread; results
  are marshaled back with `GLib.idle_add` before touching any widget.
- **No app sandbox to work around.** Unlike the macOS version, there's no
  entitlements file and no sandbox exception for `subprocess`. This keeps
  the code shorter and the packaging trivial.
- **Status storage.** `status` and `status_detail` on `Machine` are marked as
  runtime-only and are not written to disk. On startup every machine is in
  `UNKNOWN` until the first refresh completes.
- **Broadcast address.** Default is `255.255.255.255`, which works on a flat
  LAN. For a subnet-directed broadcast (via a WOL relay on another segment),
  set the per-machine broadcast to something like `192.168.1.255`.
