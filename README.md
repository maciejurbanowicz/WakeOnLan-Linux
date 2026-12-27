# WakeOnLAN for Linux

A small GTK 4 / libadwaita app, written in Rust, to:

- store a list of machines with MAC address and hostname/IP,
- send Wake-on-LAN magic packets to each one,
- show a green/red status indicator driven by a periodic ICMP ping or TCP
  connection.

It is the Linux counterpart of
[WakeOnLAN for macOS](https://github.com/maciejurbanowicz/WakeOnLAN).

> **Disclaimer:** This software is provided "as is", without warranty of any
> kind, express or implied. I give no guarantee that it works correctly, that
> it will wake your machines, or that it is fit for any particular purpose.
> You use it entirely at your own risk; the author is not liable for any
> damage, data loss or other consequences of using it. See [LICENSE](LICENSE).

## Install with Nix

The command is `wakeonlan-linux`, because nixpkgs already has an unrelated
`wakeonlan` (a Perl command-line tool).

Try it without installing:

```sh
nix run github:maciejurbanowicz/WakeOnLan-Linux
```

Install it for your user:

```sh
nix profile install github:maciejurbanowicz/WakeOnLan-Linux
```

### NixOS, `configuration.nix`

```nix
environment.systemPackages = [
  (pkgs.callPackage "${builtins.fetchGit {
    url = "https://github.com/maciejurbanowicz/WakeOnLan-Linux";
    ref = "main";
    # rev = "<commit>";  # pin a version; required for pure evaluation
  }}/package.nix" { })
];
```

### NixOS or home-manager, flake

```nix
{
  inputs.wakeonlan-linux.url = "github:maciejurbanowicz/WakeOnLan-Linux";
  inputs.wakeonlan-linux.inputs.nixpkgs.follows = "nixpkgs";

  # then, in a module:
  # nixpkgs.overlays = [ inputs.wakeonlan-linux.overlays.default ];
  # environment.systemPackages = [ pkgs.wakeonlan-linux ];
}
```

### Nix files

| File | Purpose |
| --- | --- |
| `package.nix` | The package itself, for `callPackage` |
| `flake.nix` | `packages`, `checks`, `devShells`, `overlays`, `formatter` |
| `default.nix` | `nix-build` without flakes |
| `shell.nix` | `nix-shell` / `nix develop` |

There is no `cargoHash` to maintain: dependency hashes come from `Cargo.lock`.

## Build from source

```sh
git clone https://github.com/maciejurbanowicz/WakeOnLan-Linux.git
cd WakeOnLan-Linux
nix develop   # or: nix-shell
cargo run
cargo test
```

Without Nix you need Rust 1.92+, `pkg-config`, GTK 4.12+ and libadwaita 1.6+
with their development files, and at run time `ping` (iputils) and the Adwaita
icon theme. Then `cargo build --release`.

The version is set in `Cargo.toml`; the Nix package reads it from there.

## Status polling

Each machine is polled independently, one second after its previous check
finished. A check times out after 900 ms, so one slow host never delays another.
To change the cadence, edit `POLL_INTERVAL` in `src/ui/window.rs`.

Polling pauses while the window is not visible and resumes, with an immediate
check, when it shows again. This relies on the compositor reporting it
(`xdg_wm_base` version 6, e.g. KDE Plasma). Where it doesn't, as in sway 1.12,
polling simply continues.

The check is chosen per machine:

- **ICMP ping**: the right default.
- **TCP connect**: for machines that drop pings (common on Windows), or to see
  that a particular service is up. Typical ports: 22 SSH, 445 SMB, 3389 RDP,
  5900 VNC.

A grey dot means the check itself could not run; hover over it for the reason.

## Data

The list is stored in `$XDG_CONFIG_HOME/wakeonlan/machines.json` (usually
`~/.config/wakeonlan/machines.json`), in the same format as the earlier Python
version, so existing lists carry over. If the file can't be read, it is kept as
`machines.json.unreadable-<timestamp>` rather than overwritten.

## Broadcast address

The default is `255.255.255.255`. Linux sends that out of one interface only,
normally the one with the default route. If the machine is on another interface
or subnet, use that subnet's broadcast address (e.g. `192.168.1.255`).

## Differences from the macOS app

| | macOS | Linux |
| --- | --- | --- |
| Status check | ICMP ping | ICMP ping or TCP connect, per machine |
| "Packet sent" message | alert | toast that disappears by itself |
| Saved list can't be read | logged, copy kept | message shown, copy kept |
| Saving fails | silent | message shown |
| `ping` can't be started | shown as offline | shown as unknown, with the reason |
| Shortcuts | | Ctrl+N add, Ctrl+W / Ctrl+Q quit |

## File layout

```
├── Cargo.toml, Cargo.lock
├── package.nix, flake.nix, default.nix, shell.nix
├── data/                desktop entry, AppStream metadata, icon
├── src/
│   ├── main.rs
│   ├── machine.rs       model and input validation
│   ├── store.rs         JSON storage
│   ├── wol.rs           magic packet
│   ├── probe.rs         ping / TCP check
│   └── ui/
│       ├── window.rs    list, polling, actions
│       ├── row.rs       one machine
│       └── editor.rs    add / edit dialog
└── legacy/python/       the original Python version
```

## License

Released under the [MIT License](LICENSE). Copyright (c) 2026 Maciej Urbanowicz.
