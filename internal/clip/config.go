package clip

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"strings"
)

// Config is the user-visible configuration stored in config.json.
type Config struct {
	Recording RecordingConfig `json:"recording"`
	Hotkey    HotkeyConfig    `json:"hotkey"`
	Output    OutputConfig    `json:"output"`
	Audio     AudioConfig     `json:"audio"`
	Share     ShareConfig     `json:"share"`
	Sound     SoundConfig     `json:"sound"`
	Games     GamesConfig     `json:"games"`
	Autostart bool            `json:"autostart,omitempty"`
}

type RecordingConfig struct {
	FPS           int    `json:"fps"`
	BufferSeconds int    `json:"buffer_seconds"`
	ClipSeconds   int    `json:"clip_seconds"`
	Display       string `json:"display,omitempty"`
}

type HotkeyConfig struct {
	Key string `json:"key"`
}

type OutputConfig struct {
	Directory string `json:"directory"`
}

type AudioConfig struct {
	MicEnabled     bool         `json:"mic_enabled"`
	MicDevice      string       `json:"mic_device,omitempty"`
	GameEnabled    bool         `json:"game_enabled"`
	Exclusions     []string     `json:"exclusions"`
	DiscordEnabled bool         `json:"discord_enabled"`
	DiscordApp     string       `json:"discord_app,omitempty"`
	ExtraTracks    []ExtraTrack `json:"extra_tracks,omitempty"`
}

type ExtraTrack struct {
	Name string `json:"name"`
	App  string `json:"app"`
}

type ShareConfig struct {
	S3 S3Config `json:"s3"`
}

type S3Config struct {
	Endpoint      string `json:"endpoint,omitempty"`
	Region        string `json:"region"`
	Bucket        string `json:"bucket,omitempty"`
	Prefix        string `json:"prefix,omitempty"`
	PublicBaseURL string `json:"public_base_url,omitempty"`
}

type SoundConfig struct {
	Enabled bool    `json:"enabled"`
	Volume  float64 `json:"volume"`
}

type GamesConfig struct {
	Custom []CustomGame `json:"custom,omitempty"`
}

// Secrets holds values that do not belong in config.json.
type Secrets struct {
	S3AccessKey string `json:"s3_access_key,omitempty"`
	S3SecretKey string `json:"s3_secret_key,omitempty"`
}

var defaultExclusions = []string{
	"discord",
	"spotify",
	"brave",
	"chromium",
	"chrome",
	"google-chrome",
	"firefox",
	"firefox-esr",
	"zen",
	"vivaldi",
	"opera",
	"microsoft-edge",
	"webrtc voiceengine",
}

func DefaultConfig() Config {
	return Config{
		Recording: RecordingConfig{
			FPS:           60,
			BufferSeconds: 120,
			ClipSeconds:   30,
			Display:       "screen",
		},
		Hotkey: HotkeyConfig{Key: "F9"},
		Output: OutputConfig{Directory: DefaultClipsDir()},
		Audio: AudioConfig{
			MicEnabled:     true,
			GameEnabled:    true,
			Exclusions:     append([]string(nil), defaultExclusions...),
			DiscordEnabled: true,
			DiscordApp:     "discord",
		},
		Share: ShareConfig{S3: S3Config{
			Region: "us-east-1",
			Prefix: "clips",
		}},
		Sound: SoundConfig{Enabled: true, Volume: 0.8},
	}
}

// Normalize clamps numeric fields, fills empty required fields, and cleans up
// audio names. It never mutates slices shared with defaults.
func (c *Config) Normalize() {
	if c.Recording.FPS < 1 {
		c.Recording.FPS = 60
	}
	if c.Recording.FPS > 240 {
		c.Recording.FPS = 240
	}
	if c.Recording.BufferSeconds < 1 {
		c.Recording.BufferSeconds = 120
	}
	if c.Recording.BufferSeconds > 600 {
		c.Recording.BufferSeconds = 600
	}
	if c.Recording.ClipSeconds < 1 {
		c.Recording.ClipSeconds = 30
	}
	if c.Recording.ClipSeconds > c.Recording.BufferSeconds {
		c.Recording.ClipSeconds = c.Recording.BufferSeconds
	}
	if strings.TrimSpace(c.Recording.Display) == "" {
		c.Recording.Display = "screen"
	}
	c.Hotkey.Key = NormalizeKeyName(c.Hotkey.Key)
	if c.Hotkey.Key == "" {
		c.Hotkey.Key = "F9"
	}
	if strings.TrimSpace(c.Output.Directory) == "" {
		c.Output.Directory = DefaultClipsDir()
	}
	c.Output.Directory = ExpandPath(c.Output.Directory)
	if strings.TrimSpace(c.Audio.DiscordApp) == "" {
		c.Audio.DiscordApp = "discord"
	}
	c.Audio.DiscordApp = sanitizeAppName(c.Audio.DiscordApp)
	c.Audio.Exclusions = normalizeNames(c.Audio.Exclusions)
	if c.Audio.ExtraTracks == nil {
		c.Audio.ExtraTracks = []ExtraTrack{}
	}
	for i := range c.Audio.ExtraTracks {
		c.Audio.ExtraTracks[i].Name = strings.TrimSpace(c.Audio.ExtraTracks[i].Name)
		c.Audio.ExtraTracks[i].App = sanitizeAppName(c.Audio.ExtraTracks[i].App)
	}
	if c.Share.S3.Region == "" {
		c.Share.S3.Region = "us-east-1"
	}
	c.Share.S3.Endpoint = strings.TrimSpace(c.Share.S3.Endpoint)
	c.Share.S3.Bucket = strings.TrimSpace(c.Share.S3.Bucket)
	c.Share.S3.Prefix = strings.Trim(strings.TrimSpace(c.Share.S3.Prefix), "/")
	c.Share.S3.PublicBaseURL = strings.TrimRight(strings.TrimSpace(c.Share.S3.PublicBaseURL), "/")
	if c.Sound.Volume < 0 {
		c.Sound.Volume = 0
	}
	if c.Sound.Volume > 1 {
		c.Sound.Volume = 1
	}
	if c.Games.Custom == nil {
		c.Games.Custom = []CustomGame{}
	}
	for i := range c.Games.Custom {
		c.Games.Custom[i] = normalizeCustomGame(c.Games.Custom[i])
	}
}

func normalizeNames(names []string) []string {
	out := make([]string, 0, len(names))
	seen := map[string]bool{}
	for _, name := range names {
		name = strings.TrimSpace(name)
		name = strings.TrimPrefix(name, "app:")
		name = strings.TrimPrefix(name, "app-inverse:")
		if name == "" {
			continue
		}
		key := strings.ToLower(name)
		if seen[key] {
			continue
		}
		seen[key] = true
		out = append(out, name)
	}
	return out
}

// sanitizeAppName strips GSR's app: prefix so settings can accept either form.
func sanitizeAppName(app string) string {
	app = strings.TrimSpace(app)
	app = strings.TrimPrefix(app, "app:")
	app = strings.TrimPrefix(app, "app-inverse:")
	return strings.TrimSpace(app)
}

// ConfigDir returns the per-user configuration directory for Clip.
func ConfigDir() (string, error) {
	base, err := os.UserConfigDir()
	if err != nil {
		return "", err
	}
	return filepath.Join(base, "clip"), nil
}

func ConfigPath() (string, error) {
	dir, err := ConfigDir()
	if err != nil {
		return "", err
	}
	return filepath.Join(dir, "config.json"), nil
}

func SecretsPath() (string, error) {
	dir, err := ConfigDir()
	if err != nil {
		return "", err
	}
	return filepath.Join(dir, "secrets.json"), nil
}

// CacheDir returns the per-user cache directory.
func CacheDir() (string, error) {
	base, err := os.UserCacheDir()
	if err != nil {
		return "", err
	}
	return filepath.Join(base, "clip"), nil
}

// DefaultClipsDir returns ~/Videos/Clip.
func DefaultClipsDir() string {
	home, err := os.UserHomeDir()
	if err != nil {
		return filepath.Join(".", "Videos", "Clip")
	}
	return filepath.Join(home, "Videos", "Clip")
}

// ExpandPath expands a leading ~ and returns an absolute path when possible.
func ExpandPath(path string) string {
	path = strings.TrimSpace(path)
	if path == "~" || strings.HasPrefix(path, "~/") {
		if home, err := os.UserHomeDir(); err == nil {
			if path == "~" {
				path = home
			} else {
				path = filepath.Join(home, path[2:])
			}
		}
	}
	if abs, err := filepath.Abs(path); err == nil {
		return abs
	}
	return path
}

// LoadConfig reads config.json over the defaults. A missing file is not an
// error and returns defaults.
func LoadConfig() (Config, error) {
	cfg := DefaultConfig()
	path, err := ConfigPath()
	if err != nil {
		return cfg, err
	}
	data, err := os.ReadFile(path)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			cfg.Normalize()
			return cfg, nil
		}
		return cfg, err
	}
	if err := json.Unmarshal(data, &cfg); err != nil {
		return DefaultConfig(), err
	}
	cfg.Normalize()
	return cfg, nil
}

func SaveConfig(cfg Config) error {
	cfg.Normalize()
	path, err := ConfigPath()
	if err != nil {
		return err
	}
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	data, err := json.MarshalIndent(cfg, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(path, append(data, '\n'), 0o644)
}

func LoadSecrets() (Secrets, error) {
	var s Secrets
	path, err := SecretsPath()
	if err != nil {
		return s, err
	}
	data, err := os.ReadFile(path)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return s, nil
		}
		return s, err
	}
	if err := json.Unmarshal(data, &s); err != nil {
		return Secrets{}, err
	}
	return s, nil
}

func SaveSecrets(s Secrets) error {
	path, err := SecretsPath()
	if err != nil {
		return err
	}
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return err
	}
	data, err := json.MarshalIndent(s, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(path, append(data, '\n'), 0o600)
}
