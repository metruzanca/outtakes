package clip

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestDefaultConfigNormalized(t *testing.T) {
	cfg := DefaultConfig()
	cfg.Normalize()
	if cfg.Recording.FPS != 60 || cfg.Recording.BufferSeconds != 120 || cfg.Recording.ClipSeconds != 30 {
		t.Fatalf("unexpected recording defaults: %+v", cfg.Recording)
	}
	if cfg.Hotkey.Key != "F9" {
		t.Fatalf("hotkey = %q", cfg.Hotkey.Key)
	}
	if len(cfg.Audio.Exclusions) == 0 {
		t.Fatal("expected default exclusions")
	}
	if cfg.Share.S3.Prefix != "clips" || cfg.Share.S3.Region != "us-east-1" {
		t.Fatalf("unexpected share defaults: %+v", cfg.Share.S3)
	}
	foundSpotify := false
	for _, name := range cfg.Audio.Exclusions {
		if name == "spotify" {
			foundSpotify = true
		}
	}
	if !foundSpotify {
		t.Fatal("spotify should be excluded from the Game track by default")
	}
}

func TestConfigRoundTripAndNormalize(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("XDG_CONFIG_HOME", dir)

	cfg := DefaultConfig()
	cfg.Recording.FPS = 999
	cfg.Recording.BufferSeconds = 60
	cfg.Recording.ClipSeconds = 120
	cfg.Audio.Exclusions = []string{" app:Spotify ", "spotify", "", "Brave"}
	cfg.Audio.DiscordApp = "app:discord"
	cfg.Audio.ExtraTracks = []ExtraTrack{{Name: " Steam ", App: "app:steam"}}
	cfg.Hotkey.Key = "key_f10"
	cfg.Normalize()

	if cfg.Recording.FPS != 240 {
		t.Fatalf("fps clamp = %d", cfg.Recording.FPS)
	}
	if cfg.Recording.ClipSeconds != 60 {
		t.Fatalf("clip clamp = %d", cfg.Recording.ClipSeconds)
	}
	if got := strings.Join(cfg.Audio.Exclusions, ","); got != "Spotify,Brave" {
		t.Fatalf("exclusions = %q", got)
	}
	if cfg.Audio.DiscordApp != "discord" {
		t.Fatalf("discord app = %q", cfg.Audio.DiscordApp)
	}
	if cfg.Audio.ExtraTracks[0].Name != "Steam" || cfg.Audio.ExtraTracks[0].App != "steam" {
		t.Fatalf("extra track = %+v", cfg.Audio.ExtraTracks[0])
	}
	if cfg.Hotkey.Key != "F10" {
		t.Fatalf("hotkey = %q", cfg.Hotkey.Key)
	}

	if err := SaveConfig(cfg); err != nil {
		t.Fatal(err)
	}
	loaded, err := LoadConfig()
	if err != nil {
		t.Fatal(err)
	}
	if loaded.Hotkey.Key != "F10" || loaded.Recording.ClipSeconds != 60 {
		t.Fatalf("loaded config mismatch: %+v", loaded)
	}
}

func TestLoadConfigMissingFileUsesDefaults(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("XDG_CONFIG_HOME", dir)
	loaded, err := LoadConfig()
	if err != nil {
		t.Fatal(err)
	}
	if loaded.Recording.ClipSeconds != 30 || !loaded.Sound.Enabled {
		t.Fatalf("unexpected defaults: %+v", loaded)
	}
}

func TestSecretsPermissions(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("XDG_CONFIG_HOME", dir)
	s := Secrets{S3AccessKey: "key", S3SecretKey: "secret"}
	if err := SaveSecrets(s); err != nil {
		t.Fatal(err)
	}
	path, err := SecretsPath()
	if err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o600 {
		t.Fatalf("secrets permissions = %o", info.Mode().Perm())
	}
	loaded, err := LoadSecrets()
	if err != nil {
		t.Fatal(err)
	}
	if loaded != s {
		t.Fatalf("secrets round trip: %+v", loaded)
	}
	_ = filepath.Join(dir, "missing")
}

func TestSecretsNotInConfig(t *testing.T) {
	cfg := DefaultConfig()
	data, err := json.Marshal(cfg)
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(string(data), "s3_secret_key") {
		t.Fatal("config must not contain secret keys")
	}
}
