# nix-shell -p ... would work too, but a shell.nix is tidier for a project.
#
# Usage from the project root:
#     nix-shell
#     python -m wakeonlan

{ pkgs ? import <nixpkgs> {} }:

pkgs.mkShell {
  packages = [
    pkgs.python3
    pkgs.python3Packages.pygobject3
    pkgs.gtk4
    pkgs.libadwaita
    pkgs.gobject-introspection
    pkgs.glib                        # for the default GSettings schemas
    pkgs.gsettings-desktop-schemas   # provides org.gnome.desktop.interface etc.
    # iputils gives us the capability-enabled `ping` binary on NixOS.
    pkgs.iputils
  ];

  # Two env fixes vs. the previous shell.nix:
  #
  # 1. GI_TYPELIB_PATH -- PyGObject needs this to discover Gtk 4 and Adw 1
  #    typelibs. mkShell usually composes it, but making it explicit avoids
  #    surprises on older nixpkgs pins.
  #
  # 2. XDG_DATA_DIRS -- libadwaita calls into GSettings on init to probe for
  #    a color-scheme preference. Without this, GIO can't find any compiled
  #    schema and prints `g_settings_schema_source_lookup: assertion
  #    'source != NULL' failed` at startup. The warning is harmless, but
  #    pointing XDG_DATA_DIRS at the right prefixes silences it.
  shellHook = ''
    export GI_TYPELIB_PATH="${pkgs.gtk4}/lib/girepository-1.0:${pkgs.libadwaita}/lib/girepository-1.0:$GI_TYPELIB_PATH"
    export XDG_DATA_DIRS="${pkgs.glib}/share/gsettings-schemas/${pkgs.glib.name}:${pkgs.gsettings-desktop-schemas}/share/gsettings-schemas/${pkgs.gsettings-desktop-schemas.name}:${pkgs.gtk4}/share:${pkgs.libadwaita}/share:$XDG_DATA_DIRS"
  '';
}
