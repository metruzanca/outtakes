package clip

import (
	"context"
	_ "embed"
	"os"
	"path/filepath"
	"strconv"
	"time"
)

//go:embed assets/clip.wav
var chimeWAV []byte

// PlayChime plays the bundled clip-saved chime through pw-play on the host.
func PlayChime(ctx context.Context, cfg Config, cacheDir string, logf func(string, ...any)) {
	if !cfg.Sound.Enabled || cfg.Sound.Volume <= 0 {
		return
	}
	if err := os.MkdirAll(cacheDir, 0o755); err != nil {
		if logf != nil {
			logf("chime: cache dir: %v", err)
		}
		return
	}
	path := filepath.Join(cacheDir, "chime.wav")
	if _, err := os.Stat(path); err != nil {
		if err := os.WriteFile(path, chimeWAV, 0o644); err != nil {
			if logf != nil {
				logf("chime: write wav: %v", err)
			}
			return
		}
	}
	playCtx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	cmd := HostCommand(playCtx, "pw-play", "--volume", strconv.FormatFloat(cfg.Sound.Volume, 'f', 2, 64), path)
	if out, err := cmd.CombinedOutput(); err != nil && logf != nil {
		logf("chime: pw-play: %v: %s", err, string(out))
	}
}
