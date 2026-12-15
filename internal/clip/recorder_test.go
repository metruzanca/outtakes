package clip

import (
	"path/filepath"
	"strings"
	"testing"
)

func TestBuildGSRArgsDefaults(t *testing.T) {
	cfg := DefaultConfig()
	cfg.Output.Directory = "/tmp/clips"
	staging, sock := GSRPaths(cfg.Output.Directory)
	args := BuildGSRArgs(cfg, sock, staging)
	joined := strings.Join(args, " ")
	for _, want := range []string{
		"-w screen",
		"-f 60",
		"-r 120",
		"-c mp4",
		"-ac aac",
		"-a name:Mic|default_input",
		"-a name:Discord|app:discord",
		"-ipc " + sock,
		"-o " + staging,
	} {
		if !strings.Contains(joined, want) {
			t.Errorf("args missing %q: %s", want, joined)
		}
	}
	if staging != filepath.Join("/tmp/clips", ".clip", "gsr") {
		t.Fatalf("staging = %q", staging)
	}
	if sock != filepath.Join("/tmp/clips", ".clip", "gsr.sock") {
		t.Fatalf("sock = %q", sock)
	}
}

func TestBuildGSRArgsNoAudioOmitsAudioCodec(t *testing.T) {
	cfg := DefaultConfig()
	cfg.Audio = AudioConfig{}
	args := BuildGSRArgs(cfg, "/tmp/gsr.sock", "/tmp/staging")
	joined := strings.Join(args, " ")
	if strings.Contains(joined, "-ac") || strings.Contains(joined, "-a ") {
		t.Fatalf("unexpected audio args: %s", joined)
	}
}

func TestParseSavedPath(t *testing.T) {
	dir := t.TempDir()
	file := filepath.Join(dir, "clip.mp4")
	writeDummy(t, file, "video")
	if got := parseSavedPath("Saved replay to: "+file+"\n", dir); got != file {
		t.Fatalf("got %q", got)
	}
	if got := parseSavedPath("clip.mp4", dir); got != file {
		t.Fatalf("relative got %q", got)
	}
	if got := parseSavedPath("not a path", dir); got != "" {
		t.Fatalf("expected empty, got %q", got)
	}
}
