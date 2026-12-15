{ lib
, buildGoModule
, runCommand
, wrapGAppsHook4
, pkg-config
, gtk4
, libadwaita
, glib
, pango
, gdk-pixbuf
, cairo
, graphene
, harfbuzz
, gst_all_1
, pipewire
}:

let
  runtimeDeps = [
    gtk4
    libadwaita
    glib
    pango
    gdk-pixbuf
    cairo
    graphene
    harfbuzz
    gst_all_1.gstreamer
    gst_all_1.gst-plugins-base
    gst_all_1.gst-plugins-good
    gst_all_1.gst-plugins-bad
    gst_all_1.gst-libav
    gst_all_1.gst-plugins-rs
    pipewire
  ];

  # puregotk loads GTK libraries by filename from one directory. Collect the
  # Nix store shared objects into a flat folder and point it at that.
  puregotkLibs = runCommand "clip-puregotk-libs" { } ''
    mkdir -p $out/lib
    IFS=: read -ra dirs <<< "${lib.makeLibraryPath runtimeDeps}"
    for d in "''${dirs[@]}"; do
      if [ -d "$d" ]; then
        for f in "$d"/*.so*; do
          if [ -e "$f" ]; then
            ln -sf "$f" "$out/lib/$(basename "$f")"
          fi
        done
      fi
    done
  '';
in
buildGoModule {
  pname = "clip";
  version = "0.1.0";
  src = lib.cleanSource ../.;
  vendorHash = "sha256-ltd6maOzhADG7vfeXHo3gT8Owxn+PGyEU6XD6BrA6GI=";

  nativeBuildInputs = [ pkg-config wrapGAppsHook4 ];
  buildInputs = runtimeDeps;

  subPackages = [ "cmd/clip" "cmd/clipd" ];
  ldflags = [ "-s" "-w" ];

  postInstall = ''
    install -Dm644 data/io.github.metruzanca.Clip.desktop \
      "$out/share/applications/io.github.metruzanca.Clip.desktop"
    install -Dm644 data/io.github.metruzanca.Clip.metainfo.xml \
      "$out/share/metainfo/io.github.metruzanca.Clip.metainfo.xml"
    for icon in data/icons/*.svg; do
      install -Dm644 "$icon" "$out/share/icons/hicolor/scalable/apps/$(basename "$icon")"
    done
  '';

  preFixup = ''
    gappsWrapperArgs+=(
      --set PUREGOTK_LIB_FOLDER "${puregotkLibs}/lib"
      --prefix GST_PLUGIN_SYSTEM_PATH_1_0 : "${lib.makeSearchPath "lib/gstreamer-1.0" [ gst_all_1.gst-plugins-base gst_all_1.gst-plugins-good gst_all_1.gst-plugins-bad gst_all_1.gst-libav gst_all_1.gst-plugins-rs ]}"
    )
  '';

  meta = with lib; {
    description = "Instant-replay game clipping with multi-track audio";
    homepage = "https://github.com/metruzanca/clip";
    license = licenses.mit;
    platforms = platforms.linux;
    mainProgram = "clip";
  };
}
