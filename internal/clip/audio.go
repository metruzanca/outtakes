package clip

import (
	"fmt"
	"strings"
)

// TrackSpec is one GSR audio source track before the derived mix is added.
type TrackSpec struct {
	Name string
	Arg  string // value passed after -a
}

// BuildAudioTracks returns the source tracks configured in gsr_args order.
// Track 1 of the final file is a mix generated at finalize time, so these are
// always the individual source tracks.
func BuildAudioTracks(cfg AudioConfig) []TrackSpec {
	var tracks []TrackSpec
	if cfg.MicEnabled {
		if strings.TrimSpace(cfg.MicDevice) == "" {
			tracks = append(tracks, TrackSpec{Name: "Mic", Arg: "name:Mic|default_input"})
		} else {
			device := strings.TrimSpace(cfg.MicDevice)
			device = strings.TrimPrefix(device, "device:")
			tracks = append(tracks, TrackSpec{Name: "Mic", Arg: "name:Mic|device:" + device})
		}
	}
	if cfg.GameEnabled {
		parts := []string{"name:Game"}
		exclusions := normalizeNames(cfg.Exclusions)
		if len(exclusions) == 0 {
			// GSR needs at least one inverted pattern to create an inverse link.
			exclusions = []string{"__clip_no_such_application__"}
		}
		for _, name := range exclusions {
			parts = append(parts, "app-inverse:"+name)
		}
		tracks = append(tracks, TrackSpec{Name: "Game", Arg: strings.Join(parts, "|")})
	}
	if cfg.DiscordEnabled {
		app := sanitizeAppName(cfg.DiscordApp)
		if app == "" {
			app = "discord"
		}
		tracks = append(tracks, TrackSpec{Name: "Discord", Arg: "name:Discord|app:" + app})
	}
	for _, extra := range cfg.ExtraTracks {
		name := strings.TrimSpace(extra.Name)
		app := sanitizeAppName(extra.App)
		if name == "" || app == "" {
			continue
		}
		name = strings.ReplaceAll(name, "|", " ")
		tracks = append(tracks, TrackSpec{Name: name, Arg: "name:" + name + "|app:" + app})
	}
	return tracks
}

// BuildAudioArgs returns the flat GSR arguments (repeated -a pairs).
func BuildAudioArgs(cfg AudioConfig) []string {
	var args []string
	for _, track := range BuildAudioTracks(cfg) {
		args = append(args, "-a", track.Arg)
	}
	return args
}

// TrackNames returns the source track labels in file order.
func TrackNames(cfg AudioConfig) []string {
	tracks := BuildAudioTracks(cfg)
	names := make([]string, 0, len(tracks))
	for _, track := range tracks {
		names = append(names, track.Name)
	}
	return names
}

// ParseExtraTracksInline parses "Name=app; Name2=app2" from Settings.
func ParseExtraTracksInline(text string) ([]ExtraTrack, error) {
	text = strings.TrimSpace(text)
	if text == "" {
		return []ExtraTrack{}, nil
	}
	var out []ExtraTrack
	for _, part := range strings.Split(text, ";") {
		part = strings.TrimSpace(part)
		if part == "" {
			continue
		}
		name, app, ok := strings.Cut(part, "=")
		name = strings.TrimSpace(name)
		app = sanitizeAppName(app)
		if !ok || name == "" || app == "" {
			return nil, fmt.Errorf("extra track %q must be Name=app", part)
		}
		out = append(out, ExtraTrack{Name: name, App: app})
	}
	return out, nil
}

// FormatExtraTracksInline renders extra tracks for the Settings entry.
func FormatExtraTracksInline(tracks []ExtraTrack) string {
	parts := make([]string, 0, len(tracks))
	for _, t := range tracks {
		if strings.TrimSpace(t.Name) == "" || strings.TrimSpace(t.App) == "" {
			continue
		}
		parts = append(parts, strings.TrimSpace(t.Name)+"="+sanitizeAppName(t.App))
	}
	return strings.Join(parts, "; ")
}
