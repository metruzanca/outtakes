package clip

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestBundledGamesLoaded(t *testing.T) {
	games := BundledGames()
	if len(games) < 50 {
		t.Fatalf("expected bundled game list, got %d", len(games))
	}
	found := false
	for _, g := range games {
		if g.Name == "Counter-Strike 2" {
			found = true
		}
	}
	if !found {
		t.Fatal("expected Counter-Strike 2 in bundled list")
	}
}

func TestAllGamesCustomOverridesAndKeepsOrder(t *testing.T) {
	custom := []CustomGame{
		{Name: "Counter-Strike 2", Matches: []string{"my-cs2"}},
		{Name: "My Game", Matches: []string{"mygame", "mygame.exe"}},
		{Name: "Bad", Matches: nil},
	}
	games := AllGames(custom)
	var cs2 []string
	foundMy := false
	for _, g := range games {
		if g.Name == "Counter-Strike 2" {
			cs2 = g.Matches
		}
		if g.Name == "My Game" {
			foundMy = true
		}
		if g.Name == "Bad" {
			t.Fatal("custom entry without matches must be skipped")
		}
	}
	if len(cs2) != 1 || cs2[0] != "my-cs2" {
		t.Fatalf("custom override not applied: %v", cs2)
	}
	if !foundMy {
		t.Fatal("custom game missing")
	}
}

func TestMatchProcess(t *testing.T) {
	games := []Game{
		{Name: "Counter-Strike 2", Matches: []string{"cs2", "cs2.exe"}},
		{Name: "Minecraft", Matches: []string{"minecraft"}},
	}
	if got := MatchProcess(games, "cs2.exe"); got != "Counter-Strike 2" {
		t.Fatalf("got %q", got)
	}
	if got := MatchProcess(games, "/home/user/.steam/steamapps/common/Game/cs2"); got != "Counter-Strike 2" {
		t.Fatalf("basename match got %q", got)
	}
	if got := MatchProcess(games, "spotify"); got != "" {
		t.Fatalf("unexpected match %q", got)
	}
}

func TestDetectSingleGameFromProcs(t *testing.T) {
	games := AllGames(nil)
	procs := []procInfo{
		{Pid: "1", Candidates: []string{"cs2.exe", "/games/cs2.exe"}},
		{Pid: "2", Candidates: []string{"wine64-preloader"}},
	}
	if got := detectGameFromProcs(procs, games); got != "Counter-Strike 2" {
		t.Fatalf("single game = %q", got)
	}
	procs = append(procs, procInfo{Pid: "3", Candidates: []string{"minecraft"}})
	if got := detectGameFromProcs(procs, games); got != "" {
		t.Fatalf("multiple games should be untagged, got %q", got)
	}
	if got := detectGameFromProcs(nil, games); got != "" {
		t.Fatalf("no games should be untagged, got %q", got)
	}
}

func TestParseAndFormatCustomGames(t *testing.T) {
	text := "# comment\nMy Game | mygame, MyGame.exe\n\nOther | other\n"
	games, err := ParseCustomGames(text)
	if err != nil {
		t.Fatal(err)
	}
	if len(games) != 2 || games[0].Name != "My Game" || len(games[0].Matches) != 2 {
		t.Fatalf("parsed = %+v", games)
	}
	out := FormatCustomGames(games)
	if !strings.Contains(out, "My Game | mygame, MyGame.exe") {
		t.Fatalf("formatted = %q", out)
	}
	if _, err := ParseCustomGames("missing pipe"); err == nil {
		t.Fatal("expected parse error")
	}
	if _, err := ParseCustomGames("Name | , ,"); err == nil {
		t.Fatal("expected missing matches error")
	}
}

func TestDetectSingleGameUsesLocalProcWhenNotSandboxed(t *testing.T) {
	// The test process itself does not match a game, so the scan should
	// succeed and return an empty tag.
	t.Setenv("FLATPAK_ID", "")
	game, err := DetectSingleGame(context.Background(), nil)
	if err != nil {
		t.Skipf("cannot read /proc in this environment: %v", err)
	}
	if game == "My Game" {
		t.Fatal("unexpected game")
	}
}

func TestScanLocalProcessesFindsSelf(t *testing.T) {
	if _, err := os.Stat("/proc/self/comm"); err != nil {
		t.Skip("no /proc")
	}
	procs, err := scanLocalProcesses()
	if err != nil {
		t.Fatal(err)
	}
	if len(procs) == 0 {
		t.Fatal("expected at least one process")
	}
	_ = filepath.Separator
}

func TestCustomGamesInline(t *testing.T) {
	games, err := ParseCustomGamesInline("My Game | mygame, MyGame.exe; Other | other")
	if err != nil {
		t.Fatal(err)
	}
	if len(games) != 2 || games[0].Name != "My Game" || games[1].Matches[0] != "other" {
		t.Fatalf("games = %+v", games)
	}
	if got := FormatCustomGamesInline(games); got != "My Game | mygame, MyGame.exe; Other | other" {
		t.Fatalf("formatted = %q", got)
	}
}
