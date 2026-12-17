{ lib
, rustPlatform
, pkg-config
, makeWrapper
, glib
, gst_all_1
, libGL
, libX11
, libXcursor
, libXrandr
, libXi
, libxcb
, libxkbcommon
, wayland
}:

let
  plugins = [
    gst_all_1.gst-plugins-base
    gst_all_1.gst-plugins-good
    gst_all_1.gst-plugins-bad
    gst_all_1.gst-libav
    gst_all_1.gst-plugins-rs
  ];
  runtimeLibs = [
    glib
    gst_all_1.gstreamer
    gst_all_1.gst-plugins-base
    libGL
    libX11
    libXcursor
    libXrandr
    libXi
    libxcb
    libxkbcommon
    wayland
  ];
in
rustPlatform.buildRustPackage {
  pname = "clip";
  version = "0.1.0";
  src = lib.cleanSource ../.;

  cargoLock = {
    lockFile = ../Cargo.lock;
    outputHashes = {
      "fastframe-tray-0.20.0" = "sha256-bv+/yP0IoraBBOQ2xraTxUIKByyb1qYo6ToXsG1pIKs=";
    };
  };

  nativeBuildInputs = [ pkg-config makeWrapper ];
  buildInputs = runtimeLibs ++ [
    gst_all_1.gstreamer.dev
    gst_all_1.gst-plugins-base.dev
    glib.dev
  ];

  cargoBuildFlags = [ "--workspace" ];
  doCheck = false;

  installPhase = ''
    runHook preInstall
    mkdir -p "$out/bin"
    cp target/*/release/clip "$out/bin/clip"
    cp target/*/release/clipd "$out/bin/clipd"
    runHook postInstall
  '';

  postInstall = ''
    install -Dm644 data/io.github.metruzanca.Clip.desktop \
      "$out/share/applications/io.github.metruzanca.Clip.desktop"
    install -Dm644 data/io.github.metruzanca.Clip.metainfo.xml \
      "$out/share/metainfo/io.github.metruzanca.Clip.metainfo.xml"
    for icon in data/icons/*.svg; do
      install -Dm644 "$icon" "$out/share/icons/hicolor/scalable/apps/$(basename "$icon")"
    done
  '';

  postFixup = ''
    pluginPath="${lib.makeSearchPath "lib/gstreamer-1.0" plugins}"
    libPath="${lib.makeLibraryPath runtimeLibs}"
    wrapProgram "$out/bin/clip" \
      --prefix GST_PLUGIN_SYSTEM_PATH_1_0 : "$pluginPath" \
      --prefix LD_LIBRARY_PATH : "$libPath"
  '';

  meta = with lib; {
    description = "Instant-replay game clipping with multi-track audio";
    homepage = "https://github.com/metruzanca/clip";
    license = licenses.mit;
    platforms = platforms.linux;
    mainProgram = "clip";
  };
}
