package clip

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"
)

// MediaInfo is the subset of ffprobe output Clip needs.
type MediaInfo struct {
	Duration     float64
	Width        int
	Height       int
	AudioStreams int
	Tracks       []string
}

type ffprobeOutput struct {
	Format struct {
		Duration string `json:"duration"`
	} `json:"format"`
	Streams []struct {
		CodecType string            `json:"codec_type"`
		Width     int               `json:"width"`
		Height    int               `json:"height"`
		Duration  string            `json:"duration"`
		Tags      map[string]string `json:"tags"`
	} `json:"streams"`
}

// ProbeMedia runs ffprobe and extracts duration, dimensions, and audio track
// titles.
func ProbeMedia(ctx context.Context, path string) (MediaInfo, error) {
	cmd := HostCommand(ctx, "ffprobe", "-v", "error", "-print_format", "json", "-show_format", "-show_streams", path)
	var stdout, stderr bytes.Buffer
	cmd.Stdout = &stdout
	cmd.Stderr = &stderr
	if err := cmd.Run(); err != nil {
		return MediaInfo{}, fmt.Errorf("ffprobe %s: %w: %s", filepath.Base(path), err, summarizeStderr(stderr.String()))
	}
	var raw ffprobeOutput
	if err := json.Unmarshal(stdout.Bytes(), &raw); err != nil {
		return MediaInfo{}, fmt.Errorf("decode ffprobe output: %w", err)
	}
	info := MediaInfo{}
	if d, err := strconv.ParseFloat(raw.Format.Duration, 64); err == nil {
		info.Duration = d
	}
	audioN := 0
	for _, stream := range raw.Streams {
		if info.Duration == 0 {
			if d, err := strconv.ParseFloat(stream.Duration, 64); err == nil {
				info.Duration = d
			}
		}
		switch stream.CodecType {
		case "video":
			if info.Width == 0 {
				info.Width = stream.Width
				info.Height = stream.Height
			}
		case "audio":
			audioN++
			title := strings.TrimSpace(stream.Tags["title"])
			if title == "" {
				handler := strings.TrimSpace(stream.Tags["handler_name"])
				if handler != "" && handler != "SoundHandler" {
					title = handler
				}
			}
			if title == "" {
				title = strings.TrimSpace(stream.Tags["name"])
			}
			if title == "" {
				title = fmt.Sprintf("Audio %d", audioN)
			}
			info.Tracks = append(info.Tracks, title)
		}
	}
	info.AudioStreams = audioN
	return info, nil
}

func summarizeStderr(raw string) string {
	raw = strings.TrimSpace(raw)
	if len(raw) > 1200 {
		raw = raw[len(raw)-1200:]
	}
	return raw
}

func runFFmpeg(ctx context.Context, args ...string) error {
	cmd := HostCommand(ctx, "ffmpeg", args...)
	var stderr bytes.Buffer
	cmd.Stderr = &stderr
	cmd.Stdout = &bytes.Buffer{}
	if err := cmd.Run(); err != nil {
		return fmt.Errorf("ffmpeg: %w: %s", err, summarizeStderr(stderr.String()))
	}
	return nil
}

func audioTitleArgs(index int, title string) []string {
	return []string{
		fmt.Sprintf("-metadata:s:a:%d", index), "title=" + title,
		fmt.Sprintf("-metadata:s:a:%d", index), "handler_name=" + title,
	}
}

func runFFmpegEncoderFallback(ctx context.Context, build func(nvenc bool) []string) error {
	err := runFFmpeg(ctx, build(true)...)
	if err == nil {
		return nil
	}
	if retryErr := runFFmpeg(ctx, build(false)...); retryErr != nil {
		return fmt.Errorf("%v; fallback also failed: %w", err, retryErr)
	}
	return nil
}

// WaitForFinalizedFile waits until size and mtime stop changing and ffprobe
// reports a positive duration.
func WaitForFinalizedFile(ctx context.Context, path string, maxWait, inactivity time.Duration) (MediaInfo, error) {
	if maxWait <= 0 {
		maxWait = 10 * time.Minute
	}
	if inactivity <= 0 {
		inactivity = 15 * time.Second
	}
	deadline := time.Now().Add(maxWait)
	var lastSize int64 = -1
	var lastMtime int64
	lastChange := time.Now()
	stable := 0
	for time.Now().Before(deadline) {
		select {
		case <-ctx.Done():
			return MediaInfo{}, ctx.Err()
		default:
		}
		st, err := os.Stat(path)
		if err == nil && st.Size() > 0 {
			if st.Size() != lastSize || st.ModTime().UnixNano() != lastMtime {
				lastSize = st.Size()
				lastMtime = st.ModTime().UnixNano()
				lastChange = time.Now()
				stable = 0
			} else {
				stable++
			}
			if stable >= 3 {
				if info, probeErr := ProbeMedia(ctx, path); probeErr == nil && info.Duration > 0 {
					return info, nil
				}
				stable = 0
			}
		}
		if time.Since(lastChange) > inactivity && lastSize > 0 {
			return MediaInfo{}, fmt.Errorf("file stopped growing but ffprobe cannot read it: %s", filepath.Base(path))
		}
		select {
		case <-ctx.Done():
			return MediaInfo{}, ctx.Err()
		case <-time.After(250 * time.Millisecond):
		}
	}
	return MediaInfo{}, fmt.Errorf("timed out waiting for %s", filepath.Base(path))
}

// FinalizeClip writes dst from GSR's raw replay file. When trimSeconds is
// positive and the raw file is longer, the last trimSeconds are cut with an
// exact re-encode (NVENC first, libx264 fallback). Track 1 becomes a derived
// mix of every source track, and the individual source tracks follow it with
// their names preserved.
func FinalizeClip(ctx context.Context, src, dst string, sourceNames []string, trimSeconds float64) (MediaInfo, error) {
	srcInfo, err := ProbeMedia(ctx, src)
	if err != nil {
		return MediaInfo{}, err
	}
	if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
		return MediaInfo{}, err
	}
	tmp := dst + ".tmp.mp4"
	defer os.Remove(tmp)

	trim := trimSeconds > 0 && srcInfo.Duration > trimSeconds+0.25
	start := 0.0
	if trim {
		start = srcInfo.Duration - trimSeconds
		if start < 0 {
			start = 0
		}
	}

	n := srcInfo.AudioStreams
	names := make([]string, n)
	for i := 0; i < n; i++ {
		switch {
		case i < len(sourceNames) && sourceNames[i] != "":
			names[i] = sourceNames[i]
		case i < len(srcInfo.Tracks) && srcInfo.Tracks[i] != "":
			names[i] = srcInfo.Tracks[i]
		default:
			names[i] = fmt.Sprintf("Source %d", i+1)
		}
	}
	var mixFilter string
	if n > 0 {
		var filter strings.Builder
		for i := 0; i < n; i++ {
			fmt.Fprintf(&filter, "[0:a:%d]aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[a%d];", i, i)
		}
		for i := 0; i < n; i++ {
			fmt.Fprintf(&filter, "[a%d]", i)
		}
		fmt.Fprintf(&filter, "amix=inputs=%d:normalize=1:dropout_transition=0[mix]", n)
		mixFilter = filter.String()
	}

	if trim {
		build := func(nvenc bool) []string {
			args := []string{"-hide_banner", "-loglevel", "error",
				"-ss", strconv.FormatFloat(start, 'f', 3, 64),
				"-i", src,
				"-t", strconv.FormatFloat(trimSeconds, 'f', 3, 64),
			}
			if n > 0 {
				args = append(args, "-filter_complex", mixFilter,
					"-map", "0:v:0?", "-map", "[mix]", "-map", "0:a?",
					"-c:a:0", "aac", "-b:a:0", "192k")
				args = append(args, audioTitleArgs(0, "Mix")...)
				for i := 1; i <= n; i++ {
					args = append(args, fmt.Sprintf("-c:a:%d", i), "aac", fmt.Sprintf("-b:a:%d", i), "192k")
					args = append(args, audioTitleArgs(i, names[i-1])...)
				}
			} else {
				args = append(args, "-map", "0:v:0?", "-map", "0:a?")
			}
			if nvenc {
				args = append(args, "-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "18", "-b:v", "0")
			} else {
				args = append(args, "-c:v", "libx264", "-preset", "veryfast", "-crf", "18")
			}
			args = append(args, "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-y", tmp)
			return args
		}
		if err := runFFmpegEncoderFallback(ctx, build); err != nil {
			return MediaInfo{}, err
		}
	} else if n == 0 {
		if err := runFFmpeg(ctx, "-hide_banner", "-loglevel", "error",
			"-i", src, "-map", "0:v:0?", "-map", "0:a?", "-c", "copy",
			"-movflags", "+faststart", "-y", tmp); err != nil {
			return MediaInfo{}, err
		}
	} else {
		args := []string{"-hide_banner", "-loglevel", "error", "-i", src,
			"-filter_complex", mixFilter,
			"-map", "0:v:0?", "-map", "[mix]", "-map", "0:a?",
			"-c:v", "copy",
			"-c:a:0", "aac", "-b:a:0", "192k",
		}
		args = append(args, audioTitleArgs(0, "Mix")...)
		for i := 1; i <= n; i++ {
			args = append(args, fmt.Sprintf("-c:a:%d", i), "copy")
			args = append(args, audioTitleArgs(i, names[i-1])...)
		}
		args = append(args, "-movflags", "+faststart", "-y", tmp)
		if err := runFFmpeg(ctx, args...); err != nil {
			return MediaInfo{}, err
		}
	}
	if err := os.Rename(tmp, dst); err != nil {
		return MediaInfo{}, err
	}
	info, err := ProbeMedia(ctx, dst)
	if err != nil {
		return MediaInfo{}, err
	}
	expected := append([]string{"Mix"}, sourceNames...)
	if len(info.Tracks) == 0 && len(expected) > 0 {
		info.Tracks = expected
	}
	return info, nil
}

// TrimExact re-encodes the active clip to an exact range and writes dst. Every
// audio track is preserved. Video uses NVENC when available, falling back to
// libx264.
func TrimExact(ctx context.Context, src, dst string, start, end float64, info MediaInfo) (MediaInfo, error) {
	if start < 0 {
		start = 0
	}
	if end <= start {
		return MediaInfo{}, errors.New("trim end must be greater than start")
	}
	duration := end - start
	if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
		return MediaInfo{}, err
	}
	tmp := dst + ".trim.mp4"
	defer os.Remove(tmp)

	build := func(nvenc bool) []string {
		args := []string{"-hide_banner", "-loglevel", "error",
			"-ss", strconv.FormatFloat(start, 'f', 3, 64),
			"-i", src,
			"-t", strconv.FormatFloat(duration, 'f', 3, 64),
			"-map", "0:v:0?", "-map", "0:a?",
		}
		if nvenc {
			args = append(args, "-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "19", "-b:v", "0")
		} else {
			args = append(args, "-c:v", "libx264", "-preset", "veryfast", "-crf", "18")
		}
		args = append(args, "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k")
		for i, title := range info.Tracks {
			args = append(args, audioTitleArgs(i, title)...)
		}
		args = append(args, "-movflags", "+faststart", "-y", tmp)
		return args
	}
	if err := runFFmpegEncoderFallback(ctx, build); err != nil {
		return MediaInfo{}, err
	}
	if err := os.Rename(tmp, dst); err != nil {
		return MediaInfo{}, err
	}
	out, err := ProbeMedia(ctx, dst)
	if err != nil {
		return MediaInfo{}, err
	}
	if len(out.Tracks) == 0 {
		out.Tracks = append([]string(nil), info.Tracks...)
	}
	return out, nil
}

// SharePresets lists the share encoding choices in display order.
var SharePresets = []struct {
	ID      string
	Label   string
	MaxW    int
	Bitrate int
}{
	{ID: "good", Label: "Good (1080p, ~8 Mbps)", MaxW: 1920, Bitrate: 8_000_000},
	{ID: "small", Label: "Small (720p, ~4 Mbps)", MaxW: 1280, Bitrate: 4_000_000},
	{ID: "original", Label: "Original copy", MaxW: 0, Bitrate: 0},
}

func ValidSharePreset(preset string) bool {
	for _, p := range SharePresets {
		if p.ID == preset {
			return true
		}
	}
	return false
}

// EncodeShare produces a lower-quality single-audio-track MP4 for sharing, or
// remuxes the original when preset is "original".
func EncodeShare(ctx context.Context, src, dst, preset string) error {
	var spec struct {
		maxW    int
		bitrate int
	}
	found := false
	for _, p := range SharePresets {
		if p.ID == preset {
			spec.maxW, spec.bitrate = p.MaxW, p.Bitrate
			found = true
			break
		}
	}
	if !found {
		return fmt.Errorf("unknown share preset %q", preset)
	}
	if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
		return err
	}
	tmp := dst + ".share.mp4"
	defer os.Remove(tmp)

	if preset == "original" {
		if err := runFFmpeg(ctx, "-hide_banner", "-loglevel", "error",
			"-i", src, "-map", "0:v:0?", "-map", "0:a:0?", "-c", "copy",
			"-movflags", "+faststart", "-y", tmp); err != nil {
			return err
		}
		return os.Rename(tmp, dst)
	}

	scale := fmt.Sprintf("scale=w='min(iw,%d)':h=-2", spec.maxW)
	build := func(nvenc bool) []string {
		args := []string{"-hide_banner", "-loglevel", "error",
			"-i", src, "-map", "0:v:0?", "-map", "0:a:0?",
			"-vf", scale,
		}
		bw := strconv.Itoa(spec.bitrate)
		if nvenc {
			args = append(args, "-c:v", "h264_nvenc", "-preset", "p4",
				"-b:v", bw, "-maxrate", bw, "-bufsize", strconv.Itoa(spec.bitrate*2))
		} else {
			args = append(args, "-c:v", "libx264", "-preset", "veryfast",
				"-b:v", bw, "-maxrate", bw, "-bufsize", strconv.Itoa(spec.bitrate*2))
		}
		args = append(args, "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "128k", "-ac", "2",
			"-movflags", "+faststart", "-y", tmp)
		return args
	}
	if err := runFFmpegEncoderFallback(ctx, build); err != nil {
		return err
	}
	return os.Rename(tmp, dst)
}

// GenerateThumbnail extracts a small JPEG for the library row.
func GenerateThumbnail(ctx context.Context, src, dst string) error {
	if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
		return err
	}
	tmp := dst + ".tmp.jpg"
	defer os.Remove(tmp)
	cmd := HostCommand(ctx, "ffmpeg", "-hide_banner", "-loglevel", "error",
		"-ss", "0.3", "-i", src, "-frames:v", "1", "-vf", "scale=320:-2", "-q:v", "4", "-y", tmp)
	if out, err := cmd.CombinedOutput(); err != nil {
		return fmt.Errorf("thumbnail: %w: %s", err, summarizeStderr(string(out)))
	}
	return os.Rename(tmp, dst)
}

// EnsureThumbnail creates the cached thumbnail if missing.
func EnsureThumbnail(ctx context.Context, src, dst string) (string, error) {
	if st, err := os.Stat(dst); err == nil && st.Size() > 0 {
		return dst, nil
	}
	if err := GenerateThumbnail(ctx, src, dst); err != nil {
		return "", err
	}
	return dst, nil
}

// VerifyTools checks the host tools Clip relies on.
func VerifyTools(ctx context.Context) error {
	var missing []string
	for _, tool := range []string{"gpu-screen-recorder", "gsr-cli", "ffmpeg", "ffprobe"} {
		cmd := HostCommand(ctx, "sh", "-c", `command -v "$1" >/dev/null`, "sh", tool)
		if err := cmd.Run(); err != nil {
			missing = append(missing, tool)
		}
	}
	if len(missing) > 0 {
		return fmt.Errorf("missing required host tools: %s", strings.Join(missing, ", "))
	}
	return nil
}
