package clip

import (
	"os"
	"strings"
)

var desktopEnvKeys = []string{"XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"}

func sessionDesktop() string {
	for _, key := range desktopEnvKeys {
		if v := os.Getenv(key); v != "" {
			return v
		}
	}
	return ""
}

// isGNOME reports whether the session is GNOME. GNOME's top bar stays dark in
// both color schemes, so the white tray icon reads better there.
func isGNOME() bool {
	for _, name := range strings.FieldsFunc(sessionDesktop(), func(r rune) bool {
		return r == ':' || r == ';'
	}) {
		if strings.HasPrefix(strings.ToLower(name), "gnome") {
			return true
		}
	}
	return false
}

// idleTrayIcon picks the icon shown while not recording. Panels on desktops
// other than GNOME recolor a "-symbolic" icon to match their style; a fixed
// white icon vanishes on a light panel.
func idleTrayIcon() string {
	if desktop := sessionDesktop(); desktop == "" || isGNOME() {
		return idleIconName
	}
	return idleSymbolicIconName
}
