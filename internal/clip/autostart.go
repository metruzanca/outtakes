package clip

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/godbus/dbus/v5"
)

const (
	portalBusName          = "org.freedesktop.portal.Desktop"
	portalObjectPath       = dbus.ObjectPath("/org/freedesktop/portal/desktop")
	portalRequestInterface = "org.freedesktop.portal.Request"
	portalBackgroundIface  = "org.freedesktop.portal.Background"
	portalRequestTimeout   = 2 * time.Minute
	portalResponseSuccess  = uint32(0)
)

var errAutostartDenied = errors.New("the desktop did not allow autostart to change")

// SetAutostart enables or disables starting clipd at login. Inside the
// Flatpak the Background portal writes the entry on the host.
func SetAutostart(ctx context.Context, enabled bool) error {
	if os.Getenv("FLATPAK_ID") == AppID {
		return setAutostartPortal(ctx, enabled)
	}
	return setAutostartFile(enabled)
}

func setAutostartPortal(ctx context.Context, enabled bool) error {
	conn, err := dbus.ConnectSessionBus()
	if err != nil {
		return fmt.Errorf("connect to session bus: %w", err)
	}
	defer conn.Close()
	names := conn.Names()
	if len(names) == 0 {
		return errors.New("session bus did not report a unique name")
	}
	sender := strings.ReplaceAll(strings.TrimPrefix(names[0], ":"), ".", "_")
	token := fmt.Sprintf("clip%d", time.Now().UnixNano())
	handle := dbus.ObjectPath("/org/freedesktop/portal/desktop/request/" + sender + "/" + token)
	if err := conn.AddMatchSignal(
		dbus.WithMatchObjectPath(handle),
		dbus.WithMatchInterface(portalRequestInterface),
		dbus.WithMatchMember("Response"),
	); err != nil {
		return fmt.Errorf("watch portal response: %w", err)
	}
	if err := conn.AddMatchSignal(
		dbus.WithMatchInterface(portalRequestInterface),
		dbus.WithMatchMember("Response"),
	); err != nil {
		return fmt.Errorf("watch portal responses: %w", err)
	}
	ch := make(chan *dbus.Signal, 4)
	conn.Signal(ch)
	options := map[string]dbus.Variant{
		"handle_token": dbus.MakeVariant(token),
		"reason":       dbus.MakeVariant("Start Clip automatically when you log in."),
		"autostart":    dbus.MakeVariant(enabled),
		"commandline":  dbus.MakeVariant([]string{"clipd"}),
	}
	obj := conn.Object(portalBusName, portalObjectPath)
	call := obj.CallWithContext(ctx, portalBackgroundIface+".RequestBackground", 0, "", options)
	if call.Err != nil {
		return fmt.Errorf("request background permission: %w", call.Err)
	}
	var returned dbus.ObjectPath
	if len(call.Body) > 0 {
		returned, _ = call.Body[0].(dbus.ObjectPath)
	}
	timer := time.NewTimer(portalRequestTimeout)
	defer timer.Stop()
	for {
		select {
		case sig, ok := <-ch:
			if !ok {
				return errors.New("portal response channel closed")
			}
			if sig.Path != handle && sig.Path != returned {
				continue
			}
			if len(sig.Body) < 2 {
				return errors.New("portal returned a malformed response")
			}
			code, _ := sig.Body[0].(uint32)
			results, _ := sig.Body[1].(map[string]dbus.Variant)
			switch code {
			case portalResponseSuccess:
			case 1:
				return errAutostartDenied
			default:
				return fmt.Errorf("desktop portal returned response %d", code)
			}
			if v, ok := results["autostart"]; ok {
				if got, ok := v.Value().(bool); ok && got == enabled {
					return nil
				}
			}
			if enabled {
				return errAutostartDenied
			}
			return nil
		case <-timer.C:
			return errors.New("timed out waiting for the desktop portal")
		case <-ctx.Done():
			return ctx.Err()
		}
	}
}

func setAutostartFile(enabled bool) error {
	config, err := os.UserConfigDir()
	if err != nil {
		return err
	}
	path := filepath.Join(config, "autostart", AppID+".desktop")
	if !enabled {
		if err := os.Remove(path); err != nil && !errors.Is(err, os.ErrNotExist) {
			return fmt.Errorf("remove autostart entry: %w", err)
		}
		return nil
	}
	exec := DaemonBinaryPath()
	if strings.ContainsAny(exec, " \t") {
		exec = `"` + strings.ReplaceAll(exec, `"`, `\"`) + `"`
	}
	entry := fmt.Sprintf(`[Desktop Entry]
Type=Application
Name=Clip
Comment=Instant-replay game clipping
Exec=%s
Hidden=false
X-GNOME-Autostart-enabled=true
X-KDE-autostart-after=panel
`, exec)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return fmt.Errorf("create autostart directory: %w", err)
	}
	if err := os.WriteFile(path, []byte(entry), 0o644); err != nil {
		return fmt.Errorf("write autostart entry: %w", err)
	}
	return nil
}
