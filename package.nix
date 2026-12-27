{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook4,
  gtk4,
  libadwaita,
  adwaita-icon-theme,
  iputils,
}:

let
  cargoToml = lib.importTOML ./Cargo.toml;
in
rustPlatform.buildRustPackage {
  pname = cargoToml.package.name;
  inherit (cargoToml.package) version;

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml
      ./Cargo.lock
      ./src
      ./data
      ./LICENSE
    ];
  };

  # Reads hashes from Cargo.lock, so there is no cargoHash to keep updated.
  cargoLock.lockFile = ./Cargo.lock;

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook4
  ];

  buildInputs = [
    gtk4
    libadwaita
  ];

  postInstall = ''
    install -Dm644 -t $out/share/applications data/space.murb.WakeOnLAN.desktop
    install -Dm644 -t $out/share/metainfo data/space.murb.WakeOnLAN.metainfo.xml
    install -Dm644 -t $out/share/icons/hicolor/scalable/apps data/space.murb.WakeOnLAN.svg
    install -Dm644 -t $out/share/licenses/wakeonlan-linux LICENSE
  '';

  # Suffixes, so the system's setcap'd ping and icon theme win if present.
  # Adwaita provides the edit icon, which is not built into GTK.
  preFixup = ''
    gappsWrapperArgs+=(
      --suffix PATH : ${lib.makeBinPath [ iputils ]}
      --suffix XDG_DATA_DIRS : ${adwaita-icon-theme}/share
    )
  '';

  meta = {
    inherit (cargoToml.package) description;
    license = lib.licenses.mit;
    platforms = lib.platforms.linux;
    mainProgram = "wakeonlan-linux";
  };
}
