package clip

import (
	"os"
	"path/filepath"
	"testing"
	"time"
)

func writeDummy(t *testing.T, path, content string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestSlugify(t *testing.T) {
	cases := map[string]string{
		"Overwatch 2":         "Overwatch-2",
		"  Counter-Strike 2 ": "Counter-Strike-2",
		"":                    "",
		"!!!":                 "",
	}
	for in, want := range cases {
		if got := Slugify(in); got != want {
			t.Errorf("Slugify(%q) = %q, want %q", in, got, want)
		}
	}
}

func TestNewClipStemUnique(t *testing.T) {
	dir := t.TempDir()
	now := time.Date(2026, 12, 14, 19, 30, 0, 0, time.Local)
	if got := NewClipStem(dir, now, "Overwatch 2"); got != "Clip_2026-12-14_19-30-00_Overwatch-2" {
		t.Fatalf("stem = %q", got)
	}
	writeDummy(t, filepath.Join(dir, "Clip_2026-12-14_19-30-00_Overwatch-2.mp4"), "x")
	if got := NewClipStem(dir, now, "Overwatch 2"); got != "Clip_2026-12-14_19-30-00_Overwatch-2_2" {
		t.Fatalf("collision stem = %q", got)
	}
}

func TestClipMetaVersionsAndShares(t *testing.T) {
	clipsDir := t.TempDir()
	cacheDir := t.TempDir()
	id := "Clip_2026-12-14_19-30-00_Overwatch-2"
	orig := id + ".mp4"
	writeDummy(t, filepath.Join(clipsDir, orig), "original")

	meta := ClipMeta{
		ID:         id,
		CreatedAt:  "2026-12-14T19:30:00Z",
		ActiveFile: orig,
		Title:      "Overwatch 2",
		Game:       "Overwatch 2",
		Tags:       []string{"fav", "fav", "  clutch "},
		Duration:   30,
		Tracks:     []string{"Mix", "Mic", "Game", "Discord"},
		Versions: []VersionInfo{{
			File: orig, CreatedAt: "2026-12-14T19:30:00Z", Kind: "original",
			Duration: 30, Tracks: []string{"Mix", "Mic", "Game", "Discord"},
		}},
	}
	if err := WriteMeta(clipsDir, meta); err != nil {
		t.Fatal(err)
	}
	loaded, err := LoadClip(clipsDir, id)
	if err != nil {
		t.Fatal(err)
	}
	if len(loaded.Tags) != 2 || loaded.Tags[0] != "fav" || loaded.Tags[1] != "clutch" {
		t.Fatalf("tags = %v", loaded.Tags)
	}
	clips, err := ListClips(clipsDir)
	if err != nil || len(clips) != 1 {
		t.Fatalf("clips=%v err=%v", clips, err)
	}

	// A sidecar whose active file is missing is ignored by the library.
	orphan := meta
	orphan.ID = "Clip_orphan"
	orphan.ActiveFile = "missing.mp4"
	if err := WriteMeta(clipsDir, orphan); err != nil {
		t.Fatal(err)
	}
	clips, err = ListClips(clipsDir)
	if err != nil || len(clips) != 1 {
		t.Fatalf("orphan should be hidden, got %d err=%v", len(clips), err)
	}
	_ = os.Remove(SidecarPath(clipsDir, "Clip_orphan"))

	// Derived version replaces active; original remains on disk.
	v2 := NextVersionFile(clipsDir, id)
	writeDummy(t, filepath.Join(clipsDir, v2), "trimmed")
	if err := AddVersion(clipsDir, &loaded, v2, "trim", time.Now(), MediaInfo{
		Duration: 10, Width: 1920, Height: 1080, Tracks: []string{"Mix", "Mic", "Game", "Discord"},
	}); err != nil {
		t.Fatal(err)
	}
	if loaded.ActiveFile != v2 || loaded.Duration != 10 || len(loaded.Versions) != 2 {
		t.Fatalf("after trim: %+v", loaded)
	}
	if err := RestoreVersion(clipsDir, &loaded, orig); err != nil {
		t.Fatal(err)
	}
	if loaded.ActiveFile != orig || loaded.Duration != 30 {
		t.Fatalf("after restore: %+v", loaded)
	}

	// Share cache validity follows the active source file.
	sharePath := "shares/" + id + "/good.mp4"
	writeDummy(t, filepath.Join(clipsDir, sharePath), "share")
	size, mtime, err := CurrentSourceSignature(clipsDir, loaded)
	if err != nil {
		t.Fatal(err)
	}
	rec := ShareRecord{Preset: "good", Path: sharePath, Status: "done", SourceFile: orig, SourceSize: size, SourceMtime: mtime}
	if !HasCurrentShare(clipsDir, loaded, rec) {
		t.Fatal("expected share copy to be current")
	}
	writeDummy(t, filepath.Join(clipsDir, orig), "original-changed")
	if HasCurrentShare(clipsDir, loaded, rec) {
		t.Fatal("share copy should be stale after source changed")
	}

	view := ClipViewFor(clipsDir, cacheDir, loaded)
	if view.ActivePath != filepath.Join(clipsDir, orig) {
		t.Fatalf("view active path = %q", view.ActivePath)
	}

	// Deleting the clip removes versions, sidecar, share copies and thumbnails.
	thumb := ThumbPath(cacheDir, orig)
	writeDummy(t, thumb, "thumb")
	if err := DeleteClipChain(clipsDir, cacheDir, id); err != nil {
		t.Fatal(err)
	}
	for _, path := range []string{
		filepath.Join(clipsDir, orig),
		filepath.Join(clipsDir, v2),
		SidecarPath(clipsDir, id),
		ShareCopyPath(clipsDir, id, "good"),
		thumb,
	} {
		if pathExists(path) {
			t.Errorf("expected %s to be removed", path)
		}
	}
}

func TestRestoreVersionRejectsUnknown(t *testing.T) {
	dir := t.TempDir()
	meta := ClipMeta{ID: "x", CreatedAt: "now", ActiveFile: "x.mp4"}
	if err := RestoreVersion(dir, &meta, "other.mp4"); err == nil {
		t.Fatal("expected error for unknown version")
	}
}
