package clip

import (
	"context"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"time"
)

func makeTestVideo(t *testing.T, path string, seconds int) {
	t.Helper()
	if _, err := exec.LookPath("ffmpeg"); err != nil {
		t.Skip("ffmpeg not installed")
	}
	if _, err := exec.LookPath("ffprobe"); err != nil {
		t.Skip("ffprobe not installed")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	dur := fmt.Sprintf("duration=%d", seconds)
	cmd := HostCommand(ctx, "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
		"-f", "lavfi", "-i", "testsrc=size=320x180:rate=30:"+dur,
		"-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:"+dur,
		"-f", "lavfi", "-i", "sine=frequency=660:sample_rate=48000:"+dur,
		"-f", "lavfi", "-i", "sine=frequency=880:sample_rate=48000:"+dur,
		"-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:a",
		"-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
		"-c:a", "aac", "-b:a", "96k",
		"-metadata:s:a:0", "title=Mic",
		"-metadata:s:a:1", "title=Game",
		"-metadata:s:a:2", "title=Discord",
		path)
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Skipf("cannot generate test video with ffmpeg: %v: %s", err, out)
	}
}

func TestMediaPipeline(t *testing.T) {
	if testing.Short() {
		t.Skip("skipping ffmpeg integration test in short mode")
	}
	dir := t.TempDir()
	src := filepath.Join(dir, "raw.mp4")
	makeTestVideo(t, src, 4)
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()

	info, err := ProbeMedia(ctx, src)
	if err != nil {
		t.Fatal(err)
	}
	if info.AudioStreams != 3 || len(info.Tracks) != 3 {
		t.Fatalf("source info = %+v", info)
	}

	final := filepath.Join(dir, "final.mp4")
	out, err := FinalizeClip(ctx, src, final, []string{"Mic", "Game", "Discord"}, 2.0)
	if err != nil {
		t.Fatal(err)
	}
	if out.AudioStreams != 4 {
		t.Fatalf("final audio streams = %d (%+v)", out.AudioStreams, out)
	}
	wantTracks := []string{"Mix", "Mic", "Game", "Discord"}
	if len(out.Tracks) != len(wantTracks) {
		t.Fatalf("tracks = %v", out.Tracks)
	}
	for i, want := range wantTracks {
		if out.Tracks[i] != want {
			t.Fatalf("track %d = %q, want %q (%v)", i, out.Tracks[i], want, out.Tracks)
		}
	}
	if out.Duration < 1.75 || out.Duration > 2.25 {
		t.Fatalf("trimmed duration = %.2f", out.Duration)
	}

	noTrim := filepath.Join(dir, "notrim.mp4")
	out2, err := FinalizeClip(ctx, final, noTrim, []string{"Mic", "Game", "Discord"}, 10)
	if err != nil {
		t.Fatal(err)
	}
	if out2.Duration < 1.7 || out2.Duration > 2.3 {
		t.Fatalf("no-trim duration = %.2f", out2.Duration)
	}

	trimmed := filepath.Join(dir, "trim.mp4")
	trimInfo, err := TrimExact(ctx, final, trimmed, 0.25, 1.25, out)
	if err != nil {
		t.Fatal(err)
	}
	if trimInfo.AudioStreams != 4 {
		t.Fatalf("trim audio streams = %d", trimInfo.AudioStreams)
	}
	if trimInfo.Duration < 0.75 || trimInfo.Duration > 1.25 {
		t.Fatalf("trim duration = %.2f", trimInfo.Duration)
	}
	if len(trimInfo.Tracks) != 4 {
		t.Fatalf("trim tracks = %v", trimInfo.Tracks)
	}

	shareGood := filepath.Join(dir, "good.mp4")
	if err := EncodeShare(ctx, final, shareGood, "good"); err != nil {
		t.Fatal(err)
	}
	goodInfo, err := ProbeMedia(ctx, shareGood)
	if err != nil {
		t.Fatal(err)
	}
	if goodInfo.AudioStreams != 1 || goodInfo.Duration < 1.75 || goodInfo.Duration > 2.25 {
		t.Fatalf("share good = %+v", goodInfo)
	}
	if goodInfo.Width > 1920 {
		t.Fatalf("share width = %d", goodInfo.Width)
	}

	shareOriginal := filepath.Join(dir, "original.mp4")
	if err := EncodeShare(ctx, final, shareOriginal, "original"); err != nil {
		t.Fatal(err)
	}
	origInfo, err := ProbeMedia(ctx, shareOriginal)
	if err != nil {
		t.Fatal(err)
	}
	if origInfo.AudioStreams != 1 {
		t.Fatalf("original share audio streams = %d", origInfo.AudioStreams)
	}

	thumb := filepath.Join(dir, "thumb.jpg")
	if _, err := EnsureThumbnail(ctx, final, thumb); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(thumb); err != nil {
		t.Fatal(err)
	}

	waited, err := WaitForFinalizedFile(ctx, final, 5*time.Second, 2*time.Second)
	if err != nil || waited.Duration <= 0 {
		t.Fatalf("wait finalized: %+v err=%v", waited, err)
	}
}

func TestWaitForFinalizedFileMissing(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 50*time.Millisecond)
	defer cancel()
	if _, err := WaitForFinalizedFile(ctx, filepath.Join(t.TempDir(), "missing.mp4"), time.Second, time.Second); err == nil {
		t.Fatal("expected error for missing file")
	}
}

func TestSharePresetValidation(t *testing.T) {
	if !ValidSharePreset("good") || !ValidSharePreset("small") || !ValidSharePreset("original") {
		t.Fatal("expected built-in presets to be valid")
	}
	if ValidSharePreset("bogus") {
		t.Fatal("bogus preset should be invalid")
	}
}
