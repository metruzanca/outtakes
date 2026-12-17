{ pkgs ? import <nixpkgs> { } }:

let
  gstPlugins = [
    pkgs.gst_all_1.gst-plugins-base
    pkgs.gst_all_1.gst-plugins-good
    pkgs.gst_all_1.gst-plugins-bad
    pkgs.gst_all_1.gst-libav
    pkgs.gst_all_1.gst-plugins-rs
  ];
  runtimeLibs = [
    pkgs.glib
    pkgs.gst_all_1.gstreamer
    pkgs.gst_all_1.gst-plugins-base
    pkgs.pipewire
    pkgs.libGL
    pkgs.libX11
    pkgs.libXcursor
    pkgs.libXrandr
    pkgs.libXi
    pkgs.libxkbcommon
    pkgs.wayland
    pkgs.vulkan-loader
  ];
in
pkgs.mkShell {
  nativeBuildInputs = [
    pkgs.pkg-config
    pkgs.appstream
    pkgs.dbus
  ];
  buildInputs = runtimeLibs ++ [ pkgs.glib.dev pkgs.gst_all_1.gstreamer.dev pkgs.gst_all_1.gst-plugins-base.dev ];
  shellHook = ''
    export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath runtimeLibs}:''${LD_LIBRARY_PATH:-}"
    export GST_PLUGIN_SYSTEM_PATH_1_0="${pkgs.lib.makeSearchPath "lib/gstreamer-1.0" gstPlugins}:''${GST_PLUGIN_SYSTEM_PATH_1_0:-}"
  '';
}
