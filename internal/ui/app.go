package ui

import (
	"fmt"
	"log"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"runtime/debug"
	"sync"
	"syscall"
	"time"

	"codeberg.org/puregotk/puregotk/v4/adw"
	"codeberg.org/puregotk/puregotk/v4/gio"
	"codeberg.org/puregotk/puregotk/v4/glib"
	"codeberg.org/puregotk/puregotk/v4/gtk"

	"github.com/metruzanca/clip/internal/clip"
)

var (
	idleKeepMu sync.Mutex
	idleKeep   []any
)

// idle runs fn on the GTK main loop. Callbacks arrive on worker goroutines, so
// widget work must be marshalled back. The callback is kept alive because GLib
// only stores its C pointer.
func idle(fn func()) {
	var cb glib.SourceFunc
	cb = glib.SourceFunc(func(uintptr) bool {
		defer releaseIdle(&cb)
		fn()
		return false
	})
	idleKeepMu.Lock()
	idleKeep = append(idleKeep, &cb)
	idleKeepMu.Unlock()
	glib.IdleAdd(&cb, 0)
}

func releaseIdle(cb *glib.SourceFunc) {
	idleKeepMu.Lock()
	defer idleKeepMu.Unlock()
	for i, p := range idleKeep {
		if p == cb {
			idleKeep = append(idleKeep[:i], idleKeep[i+1:]...)
			return
		}
	}
}

// Run starts the GTK window and blocks until it closes. Closing the window
// exits this process; the tray daemon keeps recording unless there is no tray.
func Run() {
	if glib.Getenv("MALLOC_ARENA_MAX") == "" {
		glib.Setenv("MALLOC_ARENA_MAX", "2", true)
	}
	debug.SetGCPercent(50)

	client, err := ensureDaemon()
	if err != nil {
		log.Fatal(err)
	}
	defer client.Close()

	gapp := adw.NewApplication(clip.AppID, gio.GApplicationDefaultFlagsValue)
	var u *ui
	ensureUI := func() *ui {
		if u == nil {
			u = buildUI(client, gapp)
			u.quit = func() { gapp.Quit() }
			u.refreshSettings()
			u.tick()

			self := u
			var onClose func(gtk.Window) bool
			onClose = func(gtk.Window) bool {
				if !self.trayAvailable {
					_ = client.Quit()
				}
				gapp.Quit()
				return true
			}
			self.win.ConnectCloseRequest(&onClose)
			self.keep = append(self.keep, &onClose)
		}
		return u
	}
	onActivate := func(gio.Application) { ensureUI().present() }
	gapp.ConnectActivate(&onActivate)

	addAction(gapp, "save-clip", func() {
		go func() {
			if err := client.SaveClip(); err != nil {
				u.idle(func() { u.setError(err.Error()) })
			}
		}()
	})
	addAction(gapp, "quit", func() {
		_ = client.Quit()
		gapp.Quit()
	})
	gapp.SetAccelsForAction("app.save-clip", []string{"<Control>F9"})
	gapp.SetAccelsForAction("app.quit", []string{"<Control>q"})

	sig := make(chan os.Signal, 1)
	signal.Notify(sig, os.Interrupt, syscall.SIGTERM)
	go func() {
		<-sig
		idle(func() { gapp.Quit() })
	}()

	code := gapp.Run(1, os.Args[:1])
	if u != nil {
		u.destroy()
	}
	if code != 0 {
		os.Exit(int(code))
	}
}

func addAction(app *adw.Application, name string, fn func()) {
	action := gio.NewSimpleAction(name, nil)
	var onActivate func(gio.SimpleAction, uintptr)
	onActivate = func(gio.SimpleAction, uintptr) { fn() }
	action.ConnectActivate(&onActivate)
	app.AddAction(action)
}

// ensureDaemon connects to the tray daemon, starting clipd if it is absent.
func ensureDaemon() (*clip.Client, error) {
	if c, err := clip.ConnectRPC(); err == nil {
		return c, nil
	}
	spawnDaemon()
	deadline := time.Now().Add(5 * time.Second)
	for time.Now().Before(deadline) {
		time.Sleep(100 * time.Millisecond)
		if c, err := clip.ConnectRPC(); err == nil {
			return c, nil
		}
	}
	return nil, fmt.Errorf("could not reach the Clip daemon; is %s installed?", clip.DaemonBinaryPath())
}

func spawnDaemon() {
	bin := clip.DaemonBinaryPath()
	logDir := filepath.Join(stateDir(), "clip")
	_ = os.MkdirAll(logDir, 0o755)
	logPath := filepath.Join(logDir, "clipd.log")
	logFile, err := os.OpenFile(logPath, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o644)
	if err != nil {
		logFile = nil
	}
	cmd := exec.Command(bin)
	cmd.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
	if logFile != nil {
		cmd.Stdout = logFile
		cmd.Stderr = logFile
	}
	if err := cmd.Start(); err != nil {
		if logFile != nil {
			logFile.Close()
		}
		log.Printf("start clipd: %v", err)
		return
	}
	if logFile != nil {
		logFile.Close()
	}
}

func stateDir() string {
	if base, err := os.UserHomeDir(); err == nil {
		return filepath.Join(base, ".local", "share")
	}
	return os.TempDir()
}
