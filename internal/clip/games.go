package clip

import (
	"bufio"
	"context"
	_ "embed"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

//go:embed games.json
var bundledGamesJSON []byte

type Game struct {
	Name    string   `json:"name"`
	Matches []string `json:"matches"`
}

type CustomGame struct {
	Name    string   `json:"name"`
	Matches []string `json:"matches"`
}

func normalizeCustomGame(g CustomGame) CustomGame {
	g.Name = strings.TrimSpace(g.Name)
	var matches []string
	seen := map[string]bool{}
	for _, m := range g.Matches {
		m = strings.TrimSpace(m)
		if m == "" {
			continue
		}
		key := strings.ToLower(m)
		if seen[key] {
			continue
		}
		seen[key] = true
		matches = append(matches, m)
	}
	g.Matches = matches
	return g
}

// BundledGames returns the curated game list embedded in the binary.
func BundledGames() []Game {
	var games []Game
	if err := json.Unmarshal(bundledGamesJSON, &games); err != nil {
		return nil
	}
	return games
}

// AllGames returns bundled games followed by user custom games, with custom
// entries shadowing a bundled name when the names match.
func AllGames(custom []CustomGame) []Game {
	bundled := BundledGames()
	customNames := map[string]bool{}
	for _, c := range custom {
		customNames[strings.ToLower(strings.TrimSpace(c.Name))] = true
	}
	out := make([]Game, 0, len(bundled)+len(custom))
	for _, g := range bundled {
		if !customNames[strings.ToLower(strings.TrimSpace(g.Name))] {
			out = append(out, g)
		}
	}
	for _, c := range custom {
		c = normalizeCustomGame(c)
		if c.Name == "" || len(c.Matches) == 0 {
			continue
		}
		out = append(out, Game{Name: c.Name, Matches: c.Matches})
	}
	return out
}

// ProcessResult is one matched game process found during a scan.
type ProcessResult struct {
	Pid  string
	Game string
}

// MatchProcess returns the game whose match list contains one of the process
// identity strings. Matching is case-insensitive and exact.
func MatchProcess(games []Game, candidates ...string) string {
	normalized := make([]string, 0, len(candidates))
	for _, c := range candidates {
		c = strings.TrimSpace(c)
		if c == "" {
			continue
		}
		normalized = append(normalized, strings.ToLower(c))
		normalized = append(normalized, strings.ToLower(filepath.Base(c)))
	}
	if len(normalized) == 0 {
		return ""
	}
	for _, g := range games {
		for _, match := range g.Matches {
			m := strings.ToLower(strings.TrimSpace(match))
			if m == "" {
				continue
			}
			for _, c := range normalized {
				if c == m {
					return g.Name
				}
			}
		}
	}
	return ""
}

// DetectSingleGame scans processes and returns the game name when exactly one
// distinct game is running, or "" when none or several games are running.
func DetectSingleGame(ctx context.Context, custom []CustomGame) (string, error) {
	procs, err := scanProcesses(ctx)
	if err != nil {
		return "", err
	}
	return detectGameFromProcs(procs, AllGames(custom)), nil
}

type procInfo struct {
	Pid        string
	Candidates []string
}

func detectGameFromProcs(procs []procInfo, games []Game) string {
	names := map[string]bool{}
	for _, p := range procs {
		if game := MatchProcess(games, p.Candidates...); game != "" {
			names[game] = true
		}
	}
	if len(names) == 1 {
		for name := range names {
			return name
		}
	}
	return ""
}

func scanProcesses(ctx context.Context) ([]procInfo, error) {
	if InFlatpak() {
		return scanHostProcesses(ctx)
	}
	return scanLocalProcesses()
}

func scanLocalProcesses() ([]procInfo, error) {
	entries, err := os.ReadDir("/proc")
	if err != nil {
		return nil, err
	}
	var out []procInfo
	for _, entry := range entries {
		if !entry.IsDir() {
			continue
		}
		pid := entry.Name()
		if !isNumeric(pid) {
			continue
		}
		info := procInfo{Pid: pid}
		dir := filepath.Join("/proc", pid)
		if data, err := os.ReadFile(filepath.Join(dir, "comm")); err == nil {
			info.Candidates = append(info.Candidates, strings.TrimSpace(string(data)))
		}
		if target, err := os.Readlink(filepath.Join(dir, "exe")); err == nil {
			info.Candidates = append(info.Candidates, target)
		}
		if data, err := os.ReadFile(filepath.Join(dir, "cmdline")); err == nil {
			parts := strings.Split(strings.TrimRight(string(data), "\x00"), "\x00")
			if len(parts) > 0 && parts[0] != "" {
				info.Candidates = append(info.Candidates, parts[0])
			}
		}
		if len(info.Candidates) > 0 {
			out = append(out, info)
		}
	}
	return out, nil
}

// hostScanScript emits one line per process: pid<TAB>comm<TAB>exe<TAB>argv0.
// flatpak-spawn --host gives the sandbox a view of host /proc.
const hostScanScript = `for p in /proc/[0-9]*; do
  pid=${p#/proc/}
  comm=$(cat "$p/comm" 2>/dev/null) || continue
  exe=$(readlink "$p/exe" 2>/dev/null)
  argv0=$(tr '\0' '\n' < "$p/cmdline" 2>/dev/null | head -n1)
  printf '%s\t%s\t%s\t%s\n' "$pid" "$comm" "$exe" "$argv0"
done`

func scanHostProcesses(ctx context.Context) ([]procInfo, error) {
	cmd := HostCommand(ctx, "sh", "-c", hostScanScript)
	out, err := cmd.Output()
	if err != nil {
		return nil, fmt.Errorf("host process scan: %w", err)
	}
	var procs []procInfo
	sc := bufio.NewScanner(strings.NewReader(string(out)))
	for sc.Scan() {
		fields := strings.Split(sc.Text(), "\t")
		if len(fields) < 4 {
			continue
		}
		info := procInfo{Pid: fields[0]}
		for _, f := range fields[1:] {
			if strings.TrimSpace(f) != "" {
				info.Candidates = append(info.Candidates, f)
			}
		}
		procs = append(procs, info)
	}
	return procs, nil
}

func isNumeric(s string) bool {
	if s == "" {
		return false
	}
	for _, r := range s {
		if r < '0' || r > '9' {
			return false
		}
	}
	return true
}

// ParseCustomGames parses the Settings textarea format, one game per line:
// "Display Name | match1, match2".
func ParseCustomGames(text string) ([]CustomGame, error) {
	var out []CustomGame
	for i, line := range strings.Split(text, "\n") {
		line = strings.TrimSpace(line)
		if line == "" || strings.HasPrefix(line, "#") {
			continue
		}
		parts := strings.SplitN(line, "|", 2)
		if len(parts) != 2 {
			return nil, fmt.Errorf("line %d: expected Name | match1, match2", i+1)
		}
		name := strings.TrimSpace(parts[0])
		if name == "" {
			return nil, fmt.Errorf("line %d: missing game name", i+1)
		}
		var matches []string
		for _, m := range strings.Split(parts[1], ",") {
			if m = strings.TrimSpace(m); m != "" {
				matches = append(matches, m)
			}
		}
		if len(matches) == 0 {
			return nil, fmt.Errorf("line %d: missing match patterns", i+1)
		}
		out = append(out, CustomGame{Name: name, Matches: matches})
	}
	return out, nil
}

// FormatCustomGames renders custom games in the Settings textarea format.
func FormatCustomGames(games []CustomGame) string {
	var b strings.Builder
	for _, g := range games {
		if g.Name == "" || len(g.Matches) == 0 {
			continue
		}
		fmt.Fprintf(&b, "%s | %s\n", g.Name, strings.Join(g.Matches, ", "))
	}
	return b.String()
}

// ParseCustomGamesInline parses the single-line Settings form where entries
// are separated by semicolons: "Name | match1, match2; Other | match3".
func ParseCustomGamesInline(text string) ([]CustomGame, error) {
	text = strings.TrimSpace(text)
	if text == "" {
		return []CustomGame{}, nil
	}
	var sb strings.Builder
	for _, part := range strings.Split(text, ";") {
		part = strings.TrimSpace(part)
		if part == "" {
			continue
		}
		sb.WriteString(part)
		sb.WriteString("\n")
	}
	return ParseCustomGames(sb.String())
}

// FormatCustomGamesInline renders custom games for the single-line Settings
// entry.
func FormatCustomGamesInline(games []CustomGame) string {
	lines := strings.Split(strings.TrimSpace(FormatCustomGames(games)), "\n")
	out := make([]string, 0, len(lines))
	for _, line := range lines {
		if line = strings.TrimSpace(line); line != "" {
			out = append(out, line)
		}
	}
	return strings.Join(out, "; ")
}
