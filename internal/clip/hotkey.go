package clip

import (
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"path/filepath"
	"sync"
	"syscall"
	"time"

	"golang.org/x/sys/unix"
)

const (
	evKey       = 1
	keyPress    = 1
	eventSize64 = 24 // struct input_event on 64-bit Linux
)

// HotkeyWatcher listens to /dev/input/event* and calls onPress when the
// configured key is pressed. It never grabs devices, so keys keep reaching the
// focused application.
type HotkeyWatcher struct {
	key     uint16
	onPress func()
	logf    func(string, ...any)

	mu     sync.Mutex
	cancel context.CancelFunc
	done   chan struct{}
	active map[string]bool
}

func NewHotkeyWatcher(keyName string, onPress func(), logf func(string, ...any)) (*HotkeyWatcher, error) {
	code, ok := KeyCode(keyName)
	if !ok {
		return nil, fmt.Errorf("unsupported hotkey %q", keyName)
	}
	return &HotkeyWatcher{key: code, onPress: onPress, logf: logf}, nil
}

func (w *HotkeyWatcher) Start(parent context.Context) {
	w.mu.Lock()
	if w.cancel != nil {
		w.mu.Unlock()
		return
	}
	ctx, cancel := context.WithCancel(parent)
	w.cancel = cancel
	done := make(chan struct{})
	w.done = done
	w.active = map[string]bool{}
	w.mu.Unlock()
	go w.run(ctx, done)
}

func (w *HotkeyWatcher) Stop() {
	w.mu.Lock()
	cancel := w.cancel
	done := w.done
	w.cancel = nil
	w.done = nil
	w.mu.Unlock()
	if cancel != nil {
		cancel()
	}
	if done != nil {
		select {
		case <-done:
		case <-time.After(2 * time.Second):
		}
	}
}

func (w *HotkeyWatcher) run(ctx context.Context, done chan struct{}) {
	defer close(done)
	warnedPermission := false
	rescan := time.NewTicker(5 * time.Second)
	defer rescan.Stop()
	scan := func() {
		devices, _ := filepath.Glob("/dev/input/event*")
		for _, dev := range devices {
			w.mu.Lock()
			if w.active[dev] {
				w.mu.Unlock()
				continue
			}
			w.mu.Unlock()
			fd, err := unix.Open(dev, unix.O_RDONLY|unix.O_CLOEXEC, 0)
			if err != nil {
				if errors.Is(err, syscall.EACCES) && !warnedPermission {
					warnedPermission = true
					if w.logf != nil {
						w.logf("hotkey: cannot read %s: permission denied (add user to input group)", dev)
					}
				}
				continue
			}
			w.mu.Lock()
			w.active[dev] = true
			w.mu.Unlock()
			devCtx, cancel := context.WithCancel(ctx)
			go w.readDevice(devCtx, dev, fd, cancel)
		}
	}
	scan()
	for {
		select {
		case <-ctx.Done():
			return
		case <-rescan.C:
			scan()
		}
	}
}

func (w *HotkeyWatcher) readDevice(ctx context.Context, path string, fd int, cancel context.CancelFunc) {
	defer cancel()
	defer func() {
		_ = unix.Close(fd)
		w.mu.Lock()
		delete(w.active, path)
		w.mu.Unlock()
	}()
	buf := make([]byte, eventSize64*16)
	pollfds := []unix.PollFd{{Fd: int32(fd), Events: unix.POLLIN}}
	for {
		select {
		case <-ctx.Done():
			return
		default:
		}
		n, err := unix.Poll(pollfds, 500)
		if err != nil {
			if errors.Is(err, syscall.EINTR) {
				continue
			}
			return
		}
		if n == 0 {
			continue
		}
		revents := pollfds[0].Revents
		if revents&(unix.POLLERR|unix.POLLHUP|unix.POLLNVAL) != 0 {
			if w.logf != nil {
				w.logf("hotkey: device %s went away", path)
			}
			return
		}
		if revents&unix.POLLIN == 0 {
			continue
		}
		nread, err := unix.Read(fd, buf)
		if err != nil {
			if errors.Is(err, syscall.EAGAIN) || errors.Is(err, syscall.EINTR) {
				continue
			}
			return
		}
		for offset := 0; offset+eventSize64 <= nread; offset += eventSize64 {
			evType := binary.LittleEndian.Uint16(buf[offset+16 : offset+18])
			evCode := binary.LittleEndian.Uint16(buf[offset+18 : offset+20])
			evValue := int32(binary.LittleEndian.Uint32(buf[offset+20 : offset+24]))
			if evType == evKey && evCode == w.key && evValue == keyPress {
				if w.onPress != nil {
					go w.onPress()
				}
			}
		}
	}
}
