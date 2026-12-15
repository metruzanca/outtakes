package clip

import (
	"context"
	"os"
	"os/exec"
)

// hostEnvKeys are variables host tools need to find the graphical session and
// audio server. The same list Vice forwards from its Flatpak.
var hostEnvKeys = []string{
	"WAYLAND_DISPLAY",
	"DISPLAY",
	"XDG_RUNTIME_DIR",
	"XDG_CURRENT_DESKTOP",
	"DBUS_SESSION_BUS_ADDRESS",
	"XAUTHORITY",
}

// InFlatpak reports whether this process runs inside the Clip Flatpak.
func InFlatpak() bool {
	return os.Getenv("FLATPAK_ID") == AppID
}

// HostArgv prefixes argv with flatpak-spawn when running inside the Flatpak.
// watch ties the host process to the sandbox's bus lifetime so GSR cannot
// outlive clipd.
func HostArgv(argv []string, watch bool) []string {
	if !InFlatpak() {
		return append([]string(nil), argv...)
	}
	prefix := []string{"flatpak-spawn", "--host"}
	if watch {
		prefix = append(prefix, "--watch-bus")
	}
	for _, key := range hostEnvKeys {
		if value := os.Getenv(key); value != "" {
			prefix = append(prefix, "--env="+key+"="+value)
		}
	}
	return append(prefix, argv...)
}

// HostCommand builds a command that runs on the host when sandboxed.
func HostCommand(ctx context.Context, name string, args ...string) *exec.Cmd {
	argv := HostArgv(append([]string{name}, args...), false)
	return exec.CommandContext(ctx, argv[0], argv[1:]...)
}

// HostWatchCommand is HostCommand with lifecycle tied to the sandbox bus.
func HostWatchCommand(ctx context.Context, name string, args ...string) *exec.Cmd {
	argv := HostArgv(append([]string{name}, args...), true)
	return exec.CommandContext(ctx, argv[0], argv[1:]...)
}
