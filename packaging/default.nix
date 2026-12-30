# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Nix package for wiremix (Steelbore Standard §5.5). By itself it builds the
# release archive. The flake passes `localSrc` to build the working tree, and
# `withGui` to add the desktop app.
#
# Build:  nix-build -E 'with import <nixpkgs> { }; callPackage ./packaging { }'

{
  lib,
  rustPlatform,
  fetchurl,
  pkg-config,
  pipewire,
  texinfo,
  fontconfig,
  libx11,
  libxcb,
  libxcursor,
  libxi,
  libxkbcommon,
  libxrandr,
  wayland,
  localSrc ? null,
  withGui ? false,
}:
let
  # The desktop app loads these while it runs, so the linker does not see them.
  guiLibraries = [
    fontconfig
    libx11
    libxcb
    libxcursor
    libxi
    libxkbcommon
    libxrandr
    wayland
  ];
in
rustPlatform.buildRustPackage (finalAttrs: {
  pname = "wiremix";
  version = "0.12.1";

  src =
    if localSrc != null then
      localSrc
    else
      fetchurl {
        url = "https://github.com/Spacecraft-Software/wiremix/releases/download/v${finalAttrs.version}/wiremix-${finalAttrs.version}.tar.gz";
        # Written by scripts/release-archive.sh.
        hash = "sha256-YvVeGh0qvjjeGsE1CDNL8CsSWhFhz3dXOhn3HBBcJ64=";
      };

  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [
    pkg-config
    rustPlatform.bindgenHook
    texinfo
  ];
  buildInputs = [ pipewire ];

  buildFeatures = lib.optional withGui "gui";

  # Tests need overflow checks (Steelbore Standard §3.2.2).
  checkType = "debug";
  # Nobody debugs the test build, and this saves over a gigabyte.
  env.CARGO_PROFILE_DEV_DEBUG = "0";

  postBuild = ''
    make info
  '';

  postInstall = ''
    ln -s wiremix $out/bin/audio-mixer
    install -Dm644 doc/wiremix.info -t $out/share/info
    install -Dm644 wiremix.desktop -t $out/share/applications
    install -Dm644 README.md wiremix.toml -t $out/share/doc/wiremix
  '';

  postFixup = lib.optionalString withGui ''
    patchelf --add-rpath ${lib.makeLibraryPath guiLibraries} $out/bin/wiremix-gui
  '';

  meta = {
    description = "Mixer for PipeWire with a TUI and a command-line interface";
    homepage = "https://Wiremix.SpacecraftSoftware.org/";
    license = lib.licenses.gpl3Plus;
    mainProgram = "wiremix";
    platforms = lib.platforms.linux;
  };
})
