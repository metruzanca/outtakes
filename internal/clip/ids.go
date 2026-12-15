package clip

import (
	"os"
	"path/filepath"

	"github.com/godbus/dbus/v5"
)

// AppID is both the GTK application id and the Flatpak id.
const AppID = "io.github.metruzanca.Clip"

const Version = "0.1.0"

// DaemonBusName is the well-known session bus name owned by clipd.
const DaemonBusName = AppID + ".Daemon"

const (
	DaemonPath  = dbus.ObjectPath("/io/github/metruzanca/Clip/Daemon")
	DaemonIface = DaemonBusName
)

// DaemonBinaryPath finds clipd next to the current executable, falling back to
// PATH for development builds.
func DaemonBinaryPath() string {
	if exe, err := os.Executable(); err == nil {
		cand := filepath.Join(filepath.Dir(exe), "clipd")
		if _, err := os.Stat(cand); err == nil {
			return cand
		}
	}
	return "clipd"
}

// UIBinaryPath finds clip next to clipd.
func UIBinaryPath() string {
	if exe, err := os.Executable(); err == nil {
		cand := filepath.Join(filepath.Dir(exe), "clip")
		if _, err := os.Stat(cand); err == nil {
			return cand
		}
	}
	return "clip"
}
