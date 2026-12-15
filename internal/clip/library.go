package clip

import (
	"crypto/sha1"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"time"
	"unicode/utf8"
)

const clipSchemaVersion = 1

// VersionInfo describes one physical MP4 that belongs to a clip entry. The
// original and each trim are kept so trims are non-destructive.
type VersionInfo struct {
	File      string   `json:"file"`
	CreatedAt string   `json:"created_at"`
	Kind      string   `json:"kind"` // original | trim
	Duration  float64  `json:"duration,omitempty"`
	Width     int      `json:"width,omitempty"`
	Height    int      `json:"height,omitempty"`
	Tracks    []string `json:"tracks,omitempty"`
}

// ShareRecord is the cached share copy and upload state for one preset.
type ShareRecord struct {
	Preset      string `json:"preset"`
	Path        string `json:"path,omitempty"` // relative to the clips directory
	URL         string `json:"url,omitempty"`
	Status      string `json:"status,omitempty"` // encoding | uploading | done | error
	Error       string `json:"error,omitempty"`
	SourceFile  string `json:"source_file,omitempty"`
	SourceSize  int64  `json:"source_size,omitempty"`
	SourceMtime int64  `json:"source_mtime,omitempty"`
	UploadedAt  string `json:"uploaded_at,omitempty"`
}

// ClipMeta is the JSON sidecar next to the original clip. The sidecar filename
// is <ID>.json and stays stable for the life of the clip entry.
type ClipMeta struct {
	SchemaVersion int                    `json:"schema_version"`
	ID            string                 `json:"id"`
	CreatedAt     string                 `json:"created_at"`
	ActiveFile    string                 `json:"active_file"`
	Title         string                 `json:"title"`
	Game          string                 `json:"game,omitempty"`
	Tags          []string               `json:"tags,omitempty"`
	Duration      float64                `json:"duration,omitempty"`
	Width         int                    `json:"width,omitempty"`
	Height        int                    `json:"height,omitempty"`
	Tracks        []string               `json:"tracks,omitempty"`
	Versions      []VersionInfo          `json:"versions"`
	Shares        map[string]ShareRecord `json:"shares,omitempty"`
}

// ClipView is the UI/RPC representation of a clip with derived paths.
type ClipView struct {
	ClipMeta
	ActivePath string                 `json:"active_path"`
	ThumbPath  string                 `json:"thumb_path,omitempty"`
	Shares     map[string]ShareRecord `json:"shares,omitempty"`
}

func (m *ClipMeta) Normalize() {
	m.Title = strings.TrimSpace(m.Title)
	m.Game = strings.TrimSpace(m.Game)
	m.Tags = normalizeTags(m.Tags)
	if m.Shares == nil {
		m.Shares = map[string]ShareRecord{}
	}
}

func normalizeTags(tags []string) []string {
	out := make([]string, 0, len(tags))
	seen := map[string]bool{}
	for _, tag := range tags {
		tag = strings.TrimSpace(tag)
		if tag == "" {
			continue
		}
		key := strings.ToLower(tag)
		if seen[key] {
			continue
		}
		seen[key] = true
		out = append(out, tag)
	}
	return out
}

var slugUnsafe = regexp.MustCompile(`[^A-Za-z0-9]+`)

// Slugify turns arbitrary text into a filename-safe token.
func Slugify(text string) string {
	text = strings.TrimSpace(text)
	if text == "" {
		return ""
	}
	out := slugUnsafe.ReplaceAllString(text, "-")
	out = strings.Trim(out, "-")
	if len(out) > 48 {
		out = strings.Trim(out[:48], "-")
	}
	if !utf8.ValidString(out) {
		return ""
	}
	return out
}

// NewClipStem builds Clip_YYYY-MM-DD_HH-MM-SS[_Game] and makes it unique in dir.
func NewClipStem(dir string, now time.Time, game string) string {
	base := "Clip_" + now.Format("2006-01-02_15-04-05")
	if slug := Slugify(game); slug != "" {
		base += "_" + slug
	}
	return uniqueStem(dir, base)
}

func uniqueStem(dir, base string) string {
	stem := base
	for n := 2; ; n++ {
		if !pathExists(filepath.Join(dir, stem+".mp4")) && !pathExists(filepath.Join(dir, stem+".json")) {
			return stem
		}
		stem = fmt.Sprintf("%s_%d", base, n)
	}
}

func pathExists(path string) bool {
	_, err := os.Stat(path)
	return err == nil
}

func SidecarPath(clipsDir, id string) string {
	return filepath.Join(clipsDir, id+".json")
}

func ActivePath(clipsDir string, meta ClipMeta) string {
	return filepath.Join(clipsDir, meta.ActiveFile)
}

func SharesDir(clipsDir, id string) string {
	return filepath.Join(clipsDir, "shares", id)
}

func ShareCopyPath(clipsDir, id, preset string) string {
	return filepath.Join(SharesDir(clipsDir, id), preset+".mp4")
}

func ThumbPath(cacheDir, activeFile string) string {
	sum := sha1.Sum([]byte(activeFile))
	name := strings.TrimSuffix(filepath.Base(activeFile), filepath.Ext(activeFile))
	return filepath.Join(cacheDir, "thumbs", name+"_"+hex.EncodeToString(sum[:4])+".jpg")
}

// WriteMeta writes a sidecar atomically.
func WriteMeta(clipsDir string, meta ClipMeta) error {
	meta.Normalize()
	if meta.ID == "" {
		return errors.New("clip id is required")
	}
	if meta.ActiveFile == "" {
		return errors.New("active file is required")
	}
	if meta.SchemaVersion == 0 {
		meta.SchemaVersion = clipSchemaVersion
	}
	if err := os.MkdirAll(clipsDir, 0o755); err != nil {
		return err
	}
	data, err := json.MarshalIndent(meta, "", "  ")
	if err != nil {
		return err
	}
	path := SidecarPath(clipsDir, meta.ID)
	tmp := path + ".tmp"
	if err := os.WriteFile(tmp, append(data, '\n'), 0o644); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

func ReadMeta(path string) (ClipMeta, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return ClipMeta{}, err
	}
	var meta ClipMeta
	if err := json.Unmarshal(data, &meta); err != nil {
		return ClipMeta{}, err
	}
	meta.Normalize()
	if meta.ID == "" {
		return ClipMeta{}, fmt.Errorf("sidecar %s has no id", filepath.Base(path))
	}
	return meta, nil
}

// LoadClip reads one clip entry by id.
func LoadClip(clipsDir, id string) (ClipMeta, error) {
	meta, err := ReadMeta(SidecarPath(clipsDir, id))
	if err != nil {
		return ClipMeta{}, err
	}
	if !pathExists(ActivePath(clipsDir, meta)) {
		return ClipMeta{}, fmt.Errorf("active clip file %s is missing", meta.ActiveFile)
	}
	return meta, nil
}

// ListClips scans top-level sidecars (ignoring hidden dirs and shares/).
func ListClips(clipsDir string) ([]ClipMeta, error) {
	entries, err := os.ReadDir(clipsDir)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return []ClipMeta{}, nil
		}
		return nil, err
	}
	var clips []ClipMeta
	for _, entry := range entries {
		if entry.IsDir() || strings.HasPrefix(entry.Name(), ".") || !strings.HasSuffix(entry.Name(), ".json") {
			continue
		}
		meta, err := ReadMeta(filepath.Join(clipsDir, entry.Name()))
		if err != nil {
			continue
		}
		if !pathExists(ActivePath(clipsDir, meta)) {
			continue
		}
		clips = append(clips, meta)
	}
	sort.SliceStable(clips, func(i, j int) bool {
		return clips[i].CreatedAt > clips[j].CreatedAt
	})
	return clips, nil
}

// ClipViewFor builds the view with computed paths.
func ClipViewFor(clipsDir, cacheDir string, meta ClipMeta) ClipView {
	view := ClipView{
		ClipMeta:   meta,
		ActivePath: ActivePath(clipsDir, meta),
		ThumbPath:  ThumbPath(cacheDir, meta.ActiveFile),
		Shares:     map[string]ShareRecord{},
	}
	for preset, rec := range meta.Shares {
		if rec.Path != "" && !filepath.IsAbs(rec.Path) {
			rec.Path = filepath.Join(clipsDir, rec.Path)
		}
		view.Shares[preset] = rec
	}
	if !pathExists(view.ThumbPath) {
		view.ThumbPath = ""
	}
	return view
}

// ListClipViews returns all clips with computed paths.
func ListClipViews(clipsDir, cacheDir string) ([]ClipView, error) {
	clips, err := ListClips(clipsDir)
	if err != nil {
		return nil, err
	}
	views := make([]ClipView, 0, len(clips))
	for _, meta := range clips {
		views = append(views, ClipViewFor(clipsDir, cacheDir, meta))
	}
	return views, nil
}

// ActiveVersion returns the active version entry.
func (m ClipMeta) ActiveVersion() (VersionInfo, bool) {
	for _, v := range m.Versions {
		if v.File == m.ActiveFile {
			return v, true
		}
	}
	return VersionInfo{}, false
}

// NextVersionFile returns the next _vN.mp4 filename for a new derived version.
func NextVersionFile(clipsDir, id string) string {
	for n := 2; ; n++ {
		name := fmt.Sprintf("%s_v%d.mp4", id, n)
		if !pathExists(filepath.Join(clipsDir, name)) {
			return name
		}
	}
}

// AddVersion appends a derived version and makes it active.
func AddVersion(clipsDir string, meta *ClipMeta, file, kind string, now time.Time, info MediaInfo) error {
	meta.Versions = append(meta.Versions, VersionInfo{
		File:      file,
		CreatedAt: now.Format(time.RFC3339),
		Kind:      kind,
		Duration:  info.Duration,
		Width:     info.Width,
		Height:    info.Height,
		Tracks:    append([]string(nil), info.Tracks...),
	})
	meta.ActiveFile = file
	meta.Duration = info.Duration
	meta.Width = info.Width
	meta.Height = info.Height
	meta.Tracks = append([]string(nil), info.Tracks...)
	return WriteMeta(clipsDir, *meta)
}

// RestoreVersion makes file active again after checking it belongs to the
// clip and still exists.
func RestoreVersion(clipsDir string, meta *ClipMeta, file string) error {
	var found *VersionInfo
	for i := range meta.Versions {
		if meta.Versions[i].File == file {
			found = &meta.Versions[i]
			break
		}
	}
	if found == nil {
		return fmt.Errorf("version %q not found", file)
	}
	if !pathExists(filepath.Join(clipsDir, found.File)) {
		return fmt.Errorf("version file %s is missing", found.File)
	}
	meta.ActiveFile = found.File
	meta.Duration = found.Duration
	meta.Width = found.Width
	meta.Height = found.Height
	meta.Tracks = append([]string(nil), found.Tracks...)
	return WriteMeta(clipsDir, *meta)
}

// UpdateMeta lets callers edit title/game/tags then persists the sidecar.
func UpdateMeta(clipsDir string, meta *ClipMeta) error {
	return WriteMeta(clipsDir, *meta)
}

// DeleteClipChain removes every version file, the sidecar, cached share
// copies, and thumbnails for the entry.
func DeleteClipChain(clipsDir, cacheDir, id string) error {
	meta, err := ReadMeta(SidecarPath(clipsDir, id))
	if err == nil {
		for _, v := range meta.Versions {
			_ = os.Remove(filepath.Join(clipsDir, v.File))
			_ = os.Remove(ThumbPath(cacheDir, v.File))
		}
		_ = os.Remove(ThumbPath(cacheDir, meta.ActiveFile))
	}
	_ = os.RemoveAll(SharesDir(clipsDir, id))
	if err := os.Remove(SidecarPath(clipsDir, id)); err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	return nil
}

// CurrentSourceSignature returns the active file size and mtime used to decide
// whether a cached share copy is still current.
func CurrentSourceSignature(clipsDir string, meta ClipMeta) (int64, int64, error) {
	info, err := os.Stat(ActivePath(clipsDir, meta))
	if err != nil {
		return 0, 0, err
	}
	return info.Size(), info.ModTime().UnixNano(), nil
}

// HasCurrentShare reports whether rec matches the active source and the copy
// file still exists.
func HasCurrentShare(clipsDir string, meta ClipMeta, rec ShareRecord) bool {
	if rec.Status != "done" || rec.Path == "" || rec.SourceFile != meta.ActiveFile {
		return false
	}
	size, mtime, err := CurrentSourceSignature(clipsDir, meta)
	if err != nil {
		return false
	}
	if rec.SourceSize != size || rec.SourceMtime != mtime {
		return false
	}
	return pathExists(filepath.Join(clipsDir, rec.Path))
}
