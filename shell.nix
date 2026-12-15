{ pkgs ? import <nixpkgs> { } }:

# puregotk has no cgo and loads GTK at runtime. In the dev shell pkg-config
# exposes the Nix store library paths, which puregotk uses as its fallback.
pkgs.mkShell {
  nativeBuildInputs = [
    pkgs.pkg-config
    pkgs.go
    pkgs.appstream
    pkgs.dbus
    pkgs.glib
  ];
  buildInputs = [
    pkgs.gtk4
    pkgs.libadwaita
    pkgs.glib
    pkgs.pango
    pkgs.gdk-pixbuf
    pkgs.gst_all_1.gstreamer
    pkgs.gst_all_1.gst-plugins-base
    pkgs.gst_all_1.gst-plugins-good
    pkgs.gst_all_1.gst-plugins-bad
    pkgs.gst_all_1.gst-libav
    pkgs.gst_all_1.gst-plugins-rs
    pkgs.pipewire
    pkgs.ffmpeg
  ];
  shellHook = ''
    unset GOROOT
    export GOCACHE="''${XDG_CACHE_HOME:-$HOME/.cache}/go-build-clip"
  '';
}
