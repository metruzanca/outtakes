package clip

import (
	"reflect"
	"strings"
	"testing"
)

func TestBuildAudioTracksDefaults(t *testing.T) {
	cfg := DefaultConfig().Audio
	tracks := BuildAudioTracks(cfg)
	if len(tracks) != 3 {
		t.Fatalf("tracks = %d: %+v", len(tracks), tracks)
	}
	if tracks[0].Name != "Mic" || tracks[0].Arg != "name:Mic|default_input" {
		t.Fatalf("mic track = %+v", tracks[0])
	}
	if tracks[1].Name != "Game" {
		t.Fatalf("game track name = %q", tracks[1].Name)
	}
	if !strings.Contains(tracks[1].Arg, "app-inverse:spotify") || !strings.Contains(tracks[1].Arg, "app-inverse:discord") {
		t.Fatalf("game arg missing exclusions: %q", tracks[1].Arg)
	}
	if strings.Contains(tracks[1].Arg, "app:") {
		t.Fatalf("game track must only use app-inverse: %q", tracks[1].Arg)
	}
	if tracks[2].Name != "Discord" || tracks[2].Arg != "name:Discord|app:discord" {
		t.Fatalf("discord track = %+v", tracks[2])
	}
}

func TestBuildAudioTracksCustomConfig(t *testing.T) {
	cfg := AudioConfig{
		MicEnabled:     true,
		MicDevice:      "device:alsa_input.usb-mic",
		GameEnabled:    true,
		Exclusions:     []string{"app:Spotify", "Brave", "spotify"},
		DiscordEnabled: true,
		DiscordApp:     "app:discord-canary",
		ExtraTracks: []ExtraTrack{
			{Name: "Steam", App: "app:steam"},
			{Name: "", App: "ignored"},
		},
	}
	tracks := BuildAudioTracks(cfg)
	if len(tracks) != 4 {
		t.Fatalf("tracks = %+v", tracks)
	}
	if tracks[0].Arg != "name:Mic|device:alsa_input.usb-mic" {
		t.Fatalf("mic arg = %q", tracks[0].Arg)
	}
	wantExcl := []string{"name:Game", "app-inverse:Spotify", "app-inverse:Brave"}
	if !reflect.DeepEqual(strings.Split(tracks[1].Arg, "|"), wantExcl) {
		t.Fatalf("game arg = %q", tracks[1].Arg)
	}
	if tracks[2].Arg != "name:Discord|app:discord-canary" {
		t.Fatalf("discord arg = %q", tracks[2].Arg)
	}
	if tracks[3].Arg != "name:Steam|app:steam" {
		t.Fatalf("extra arg = %q", tracks[3].Arg)
	}
	args := BuildAudioArgs(cfg)
	if len(args) != 8 || args[0] != "-a" || args[2] != "-a" {
		t.Fatalf("args = %#v", args)
	}
}

func TestGameTrackWithoutExclusionsUsesSentinel(t *testing.T) {
	cfg := AudioConfig{GameEnabled: true, Exclusions: nil}
	tracks := BuildAudioTracks(cfg)
	if len(tracks) != 1 {
		t.Fatalf("tracks = %+v", tracks)
	}
	if !strings.Contains(tracks[0].Arg, "app-inverse:__clip_no_such_application__") {
		t.Fatalf("expected sentinel: %q", tracks[0].Arg)
	}
}

func TestBuildAudioTracksAllDisabled(t *testing.T) {
	cfg := AudioConfig{}
	if tracks := BuildAudioTracks(cfg); len(tracks) != 0 {
		t.Fatalf("expected no tracks, got %+v", tracks)
	}
	if args := BuildAudioArgs(cfg); len(args) != 0 {
		t.Fatalf("expected no args, got %+v", args)
	}
}

func TestNormalizeKeyName(t *testing.T) {
	cases := map[string]string{
		"F9": "F9", "key_f9": "F9", " f12 ": "F12", "Key_Q": "Q", "1": "1", "bogus": "",
	}
	for in, want := range cases {
		if got := NormalizeKeyName(in); got != want {
			t.Errorf("NormalizeKeyName(%q) = %q, want %q", in, got, want)
		}
	}
	if code, ok := KeyCode("F9"); !ok || code != 67 {
		t.Fatalf("F9 key code = %d, %v", code, ok)
	}
}

func TestExtraTracksInline(t *testing.T) {
	tracks, err := ParseExtraTracksInline("Steam=app:steam; Music=spotify")
	if err != nil {
		t.Fatal(err)
	}
	if len(tracks) != 2 || tracks[0].Name != "Steam" || tracks[0].App != "steam" || tracks[1].App != "spotify" {
		t.Fatalf("tracks = %+v", tracks)
	}
	if got := FormatExtraTracksInline(tracks); got != "Steam=steam; Music=spotify" {
		t.Fatalf("formatted = %q", got)
	}
	if _, err := ParseExtraTracksInline("broken"); err == nil {
		t.Fatal("expected error")
	}
}
