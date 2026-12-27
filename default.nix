# For `nix-build` without flakes.
{
  pkgs ? import <nixpkgs> { },
}:

pkgs.callPackage ./package.nix { }
