# Development shell, for `nix-shell` or `nix develop`.
{
  pkgs ? import <nixpkgs> { },
}:

pkgs.mkShell {
  inputsFrom = [ (pkgs.callPackage ./package.nix { }) ];

  packages = with pkgs; [
    clippy
    rust-analyzer
    rustfmt
    iputils
  ];

  RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
}
