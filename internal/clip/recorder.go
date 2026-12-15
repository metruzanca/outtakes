package clip

import (
	"bufio"
	"bytes"
	"context"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"
)

// GSRPaths returns the hidden working directory and IPC socket for GSR inside
// the clips directory. Keeping both under the clips directory makes them
// visible to host tools when running inside the Flatpak.
func GSRPaths(clipsDir string) (stagingDir, sockPath string) {
	base := filepath.Join(clipsDir, ".clip")
	return filepath.Join(base, "gsr"), filepath.Join(base, "gsr.sock")
}

// BuildGSRArgs builds the always-on replay buffer command.
func BuildGSRArgs(cfg Config, sockPath, stagingDir string) []string {
	display := cfg.Recording.Display
	if strings.TrimSpace(display) == "" {
		display = "screen"
	}
	args := []string{
		"-w", display,
		"-f", strconv.Itoa(cfg.Recording.FPS),
		"-r", strconv.Itoa(cfg.Recording.BufferSeconds),
		"-c", "mp4",
	}
	audioArgs := BuildAudioArgs(cfg.Audio)
	if len(audioArgs) > 0 {
		args = append(args, "-ac", "aac")
		args = append(args, audioArgs...)
	}
	args = append(args, "-ipc", sockPath, "-o", stagingDir)
	return args
}

// GSRProcess owns one gpu-screen-recorder child process.
type GSRProcess struct {
	cmd        *exec.Cmd
	sockPath   string
	stagingDir string
	done       chan struct{}

	mu      sync.Mutex
	tail    []string
	exitErr error
	stopped bool
}

// StartGSR launches GSR in replay mode and waits one second to catch startup
// failures.
func StartGSR(ctx context.Context, cfg Config, logf func(string, ...any)) (*GSRProcess, error) {
	clipsDir := cfg.Output.Directory
	if err := os.MkdirAll(clipsDir, 0o755); err != nil {
		return nil, err
	}
	stagingDir, sockPath := GSRPaths(clipsDir)
	if err := os.MkdirAll(stagingDir, 0o755); err != nil {
		return nil, err
	}
	_ = os.Remove(sockPath)

	args := BuildGSRArgs(cfg, sockPath, stagingDir)
	cmd := HostWatchCommand(ctx, "gpu-screen-recorder", args...)
	if !InFlatpak() {
		cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	}
	stderr, err := cmd.StderrPipe()
	if err != nil {
		return nil, err
	}
	cmd.Stdout = io.Discard
	if err := cmd.Start(); err != nil {
		return nil, fmt.Errorf("start gpu-screen-recorder: %w", err)
	}
	p := &GSRProcess{
		cmd:        cmd,
		sockPath:   sockPath,
		stagingDir: stagingDir,
		done:       make(chan struct{}),
	}
	go p.readStderr(stderr, logf)
	go func() {
		err := cmd.Wait()
		p.mu.Lock()
		p.exitErr = err
		p.mu.Unlock()
		close(p.done)
	}()

	select {
	case <-p.done:
		detail := p.LastOutput()
		if detail != "" {
			return nil, fmt.Errorf("gpu-screen-recorder exited during startup: %s", detail)
		}
		return nil, fmt.Errorf("gpu-screen-recorder exited during startup: %v", p.WaitErr())
	case <-time.After(time.Second):
		return p, nil
	case <-ctx.Done():
		p.Stop()
		return nil, ctx.Err()
	}
}

func (p *GSRProcess) readStderr(pipe io.Reader, logf func(string, ...any)) {
	scanner := bufio.NewScanner(pipe)
	scanner.Buffer(make([]byte, 0, 64*1024), 512*1024)
	for scanner.Scan() {
		line := strings.TrimSpace(scanner.Text())
		if line == "" {
			continue
		}
		p.mu.Lock()
		p.tail = append(p.tail, line)
		if len(p.tail) > 20 {
			p.tail = p.tail[len(p.tail)-20:]
		}
		p.mu.Unlock()
		lowered := strings.ToLower(line)
		if logf != nil && (strings.Contains(lowered, "error") ||
			strings.Contains(lowered, "failed") ||
			strings.Contains(lowered, "not found") ||
			strings.Contains(lowered, "unable") ||
			strings.Contains(lowered, "invalid")) {
			logf("gsr: %s", line)
		}
	}
}

func (p *GSRProcess) Done() <-chan struct{} { return p.done }

func (p *GSRProcess) WaitErr() error {
	p.mu.Lock()
	defer p.mu.Unlock()
	return p.exitErr
}

func (p *GSRProcess) LastOutput() string {
	p.mu.Lock()
	defer p.mu.Unlock()
	return strings.Join(p.tail, "\n")
}

// Stop terminates GSR and its helper processes, escalating to SIGKILL after a
// short grace period.
func (p *GSRProcess) Stop() {
	p.mu.Lock()
	if p.stopped {
		p.mu.Unlock()
		return
	}
	p.stopped = true
	p.mu.Unlock()

	if p.cmd == nil || p.cmd.Process == nil {
		return
	}
	terminate := func(sig syscall.Signal) {
		if !InFlatpak() {
			_ = syscall.Kill(-p.cmd.Process.Pid, sig)
		}
		_ = p.cmd.Process.Signal(sig)
	}
	terminate(syscall.SIGTERM)
	select {
	case <-p.done:
		return
	case <-time.After(3 * time.Second):
	}
	terminate(syscall.SIGKILL)
	select {
	case <-p.done:
	case <-time.After(2 * time.Second):
	}
}

// SaveClip asks GSR over its IPC socket to save the last seconds and returns
// the path GSR wrote.
func (p *GSRProcess) SaveClip(ctx context.Context, seconds int) (string, error) {
	if seconds <= 0 {
		seconds = 30
	}
	before := mediaFilesIn(p.stagingDir)
	saveCtx, cancel := context.WithTimeout(ctx, 2*time.Minute)
	defer cancel()
	cmd := HostCommand(saveCtx, "gsr-cli", "-ipc", p.sockPath, "save-replay", strconv.Itoa(seconds))
	var stdout, stderr bytes.Buffer
	cmd.Stdout = &stdout
	cmd.Stderr = &stderr
	if err := cmd.Run(); err != nil {
		return "", fmt.Errorf("gsr-cli save-replay: %w: %s", err, summarizeStderr(stderr.String()))
	}
	if path := parseSavedPath(stdout.String(), p.stagingDir); path != "" {
		return path, nil
	}
	if newer := newestNewMedia(p.stagingDir, before); newer != "" {
		return newer, nil
	}
	return "", fmt.Errorf("gsr-cli did not report a saved clip path (output %q)", strings.TrimSpace(stdout.String()))
}

func parseSavedPath(output, stagingDir string) string {
	lines := strings.Split(strings.TrimSpace(output), "\n")
	for i := len(lines) - 1; i >= 0; i-- {
		line := strings.TrimSpace(lines[i])
		line = strings.Trim(line, `"`)
		if line == "" {
			continue
		}
		// Accept lines that are paths or contain a path token ending in .mp4.
		for _, field := range strings.Fields(line) {
			field = strings.Trim(field, `"'`)
			if !strings.HasSuffix(strings.ToLower(field), ".mp4") {
				continue
			}
			if !filepath.IsAbs(field) {
				field = filepath.Join(stagingDir, field)
			}
			if st, err := os.Stat(field); err == nil && st.Size() > 0 {
				return field
			}
		}
	}
	return ""
}

func mediaFilesIn(dir string) map[string]bool {
	out := map[string]bool{}
	entries, err := os.ReadDir(dir)
	if err != nil {
		return out
	}
	for _, e := range entries {
		if e.IsDir() || strings.HasPrefix(e.Name(), ".") {
			continue
		}
		if strings.HasSuffix(strings.ToLower(e.Name()), ".mp4") {
			out[e.Name()] = true
		}
	}
	return out
}

func newestNewMedia(dir string, before map[string]bool) string {
	entries, err := os.ReadDir(dir)
	if err != nil {
		return ""
	}
	var best string
	var bestTime time.Time
	for _, e := range entries {
		if e.IsDir() || strings.HasPrefix(e.Name(), ".") || before[e.Name()] {
			continue
		}
		if !strings.HasSuffix(strings.ToLower(e.Name()), ".mp4") {
			continue
		}
		info, err := e.Info()
		if err != nil {
			continue
		}
		if best == "" || info.ModTime().After(bestTime) {
			best = filepath.Join(dir, e.Name())
			bestTime = info.ModTime()
		}
	}
	return best
}
