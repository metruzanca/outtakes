package clip

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"reflect"
	"strings"
	"sync"
	"syscall"
	"time"

	"github.com/godbus/dbus/v5"
)

// Status is the daemon snapshot shown in the tray and UI.
type Status struct {
	Healthy       bool   `json:"healthy"`
	Recording     bool   `json:"recording"`
	Saving        bool   `json:"saving"`
	Error         string `json:"error,omitempty"`
	LastClipID    string `json:"last_clip_id,omitempty"`
	LastClipError string `json:"last_clip_error,omitempty"`
	ClipDir       string `json:"clip_dir"`
	Hotkey        string `json:"hotkey"`
	Tray          bool   `json:"tray"`
	Version       string `json:"version"`
}

// SettingsView is returned by GetSettings.
type SettingsView struct {
	Config       Config        `json:"config"`
	S3AccessKey  string        `json:"s3_access_key"`
	S3SecretKey  string        `json:"s3_secret_key"`
	AudioDevices []AudioDevice `json:"audio_devices"`
	AppStreams   []string      `json:"app_streams"`
}

// SettingsUpdate is sent by the UI to SetSettings.
type SettingsUpdate struct {
	Config      Config  `json:"config"`
	S3AccessKey *string `json:"s3_access_key,omitempty"`
	S3SecretKey *string `json:"s3_secret_key,omitempty"`
}

// Daemon owns the tray, recorder supervisor, hotkey listener, library and jobs.
type Daemon struct {
	logf func(string, ...any)

	cfgMu    sync.RWMutex
	cfg      Config
	secrets  Secrets
	clipsDir string
	cacheDir string

	recMu      sync.Mutex
	rec        *GSRProcess
	recErr     string
	recRestart chan struct{}

	stateMu       sync.Mutex
	saving        bool
	lastClipID    string
	lastClipError string
	trayUp        bool

	opMu      sync.Mutex
	hotkey    *HotkeyWatcher
	shareMu   sync.Mutex
	shareJobs map[string]bool

	ctx          context.Context
	cancel       context.CancelFunc
	quit         chan struct{}
	shutdownOnce sync.Once
	jobs         sync.WaitGroup
}

func NewDaemon(logf func(string, ...any)) (*Daemon, error) {
	if logf == nil {
		logf = func(format string, args ...any) { log.Printf(format, args...) }
	}
	cfg, err := LoadConfig()
	if err != nil {
		logf("config: %v; using defaults", err)
		cfg = DefaultConfig()
		cfg.Normalize()
	}
	secrets, err := LoadSecrets()
	if err != nil {
		logf("secrets: %v", err)
	}
	clipsDir := cfg.Output.Directory
	cacheDir, _ := CacheDir()
	if cacheDir == "" {
		cacheDir = filepath.Join(clipsDir, ".cache")
	}
	for _, dir := range []string{clipsDir, cacheDir, filepath.Join(clipsDir, ".clip", "gsr")} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			return nil, fmt.Errorf("create %s: %w", dir, err)
		}
	}
	ctx, cancel := context.WithCancel(context.Background())
	return &Daemon{
		logf:       logf,
		cfg:        cfg,
		secrets:    secrets,
		clipsDir:   clipsDir,
		cacheDir:   cacheDir,
		recRestart: make(chan struct{}, 1),
		shareJobs:  map[string]bool{},
		ctx:        ctx,
		cancel:     cancel,
		quit:       make(chan struct{}),
	}, nil
}

func (d *Daemon) Config() Config {
	d.cfgMu.RLock()
	defer d.cfgMu.RUnlock()
	return d.cfg
}

func (d *Daemon) Secrets() Secrets {
	d.cfgMu.RLock()
	defer d.cfgMu.RUnlock()
	return d.secrets
}

func (d *Daemon) dirs() (string, string) {
	d.cfgMu.RLock()
	defer d.cfgMu.RUnlock()
	return d.clipsDir, d.cacheDir
}

// RunDaemon owns recording, the tray icon and the D-Bus API until Quit or a
// termination signal.
func (d *Daemon) RunDaemon() error {
	if err := VerifyTools(d.ctx); err != nil {
		d.logf("startup check: %v", err)
	}
	conn, err := dbus.ConnectSessionBus()
	if err != nil {
		return fmt.Errorf("connect to session bus: %w", err)
	}
	defer conn.Close()
	reply, err := conn.RequestName(DaemonBusName, dbus.NameFlagDoNotQueue)
	if err != nil {
		return fmt.Errorf("own %s: %w", DaemonBusName, err)
	}
	if reply != dbus.RequestNameReplyPrimaryOwner {
		return fmt.Errorf("another Clip daemon already owns %s", DaemonBusName)
	}
	stop := func() {
		d.Shutdown()
		select {
		case <-d.quit:
		default:
			close(d.quit)
		}
	}
	srv := &rpcServer{d: d, stop: stop}
	if err := conn.Export(srv, DaemonPath, DaemonIface); err != nil {
		return fmt.Errorf("export daemon: %w", err)
	}
	tr := &trayRunner{
		d: d,
		onShow: func() {
			go launchUI(d.logf)
		},
		onSave: func() { d.TriggerClip() },
		onQuit: stop,
	}
	tr.start()
	defer tr.close()

	go d.recorderLoop(d.ctx)
	d.restartHotkey(d.Config())

	sig := make(chan os.Signal, 1)
	signal.Notify(sig, os.Interrupt, syscall.SIGTERM)
	go func() {
		<-sig
		stop()
	}()

	<-d.quit
	return nil
}

// Shutdown stops hotkeys and recorder. It is safe to call more than once.
func (d *Daemon) Shutdown() {
	d.shutdownOnce.Do(func() {
		d.cancel()
		d.opMu.Lock()
		if d.hotkey != nil {
			d.hotkey.Stop()
			d.hotkey = nil
		}
		d.opMu.Unlock()
		d.recMu.Lock()
		rec := d.rec
		d.rec = nil
		d.recMu.Unlock()
		if rec != nil {
			rec.Stop()
		}
	})
}

func (d *Daemon) setRecorder(rec *GSRProcess, errMsg string) {
	d.recMu.Lock()
	d.rec = rec
	d.recErr = errMsg
	d.recMu.Unlock()
}

func (d *Daemon) currentRecorder() *GSRProcess {
	d.recMu.Lock()
	defer d.recMu.Unlock()
	return d.rec
}

func (d *Daemon) signalRecorderRestart() {
	select {
	case d.recRestart <- struct{}{}:
	default:
	}
}

func (d *Daemon) recorderLoop(ctx context.Context) {
	backoff := 2 * time.Second
	for {
		if ctx.Err() != nil {
			return
		}
		cfg := d.Config()
		rec, err := StartGSR(ctx, cfg, d.logf)
		if err != nil {
			d.setRecorder(nil, err.Error())
			d.logf("recorder start failed: %v", err)
			select {
			case <-ctx.Done():
				return
			case <-time.After(backoff):
			}
			backoff *= 2
			if backoff > 30*time.Second {
				backoff = 30 * time.Second
			}
			continue
		}
		backoff = 2 * time.Second
		d.setRecorder(rec, "")
		d.logf("recorder started (pid=%d)", rec.cmd.Process.Pid)
		select {
		case <-ctx.Done():
			rec.Stop()
			return
		case <-rec.Done():
			detail := rec.LastOutput()
			msg := "gpu-screen-recorder exited unexpectedly"
			if detail != "" {
				msg += ": " + detail
			} else if rec.WaitErr() != nil {
				msg += ": " + rec.WaitErr().Error()
			}
			d.setRecorder(nil, msg)
			d.logf("recorder exited: %s", msg)
			select {
			case <-ctx.Done():
				return
			case <-time.After(2 * time.Second):
			}
		case <-d.recRestart:
			d.setRecorder(nil, "restarting gpu-screen-recorder")
			rec.Stop()
			d.setRecorder(nil, "")
		}
	}
}

func (d *Daemon) restartHotkey(cfg Config) {
	d.opMu.Lock()
	defer d.opMu.Unlock()
	if d.hotkey != nil {
		d.hotkey.Stop()
		d.hotkey = nil
	}
	w, err := NewHotkeyWatcher(cfg.Hotkey.Key, func() { d.TriggerClip() }, d.logf)
	if err != nil {
		d.logf("hotkey: %v", err)
		return
	}
	w.Start(d.ctx)
	d.hotkey = w
}

func (d *Daemon) setLastClipError(msg string) {
	if msg != "" {
		d.logf("%s", msg)
	}
	d.stateMu.Lock()
	d.lastClipError = msg
	d.stateMu.Unlock()
}

// Status returns a snapshot for the tray and UI.
func (d *Daemon) Status() Status {
	d.recMu.Lock()
	rec := d.rec
	recErr := d.recErr
	d.recMu.Unlock()
	d.stateMu.Lock()
	saving := d.saving
	lastID := d.lastClipID
	lastErr := d.lastClipError
	trayUp := d.trayUp
	d.stateMu.Unlock()
	cfg := d.Config()
	clipsDir, _ := d.dirs()
	healthy := rec != nil && recErr == ""
	return Status{
		Healthy:       healthy,
		Recording:     healthy,
		Saving:        saving,
		Error:         recErr,
		LastClipID:    lastID,
		LastClipError: lastErr,
		ClipDir:       clipsDir,
		Hotkey:        cfg.Hotkey.Key,
		Tray:          trayUp,
		Version:       Version,
	}
}

// TriggerClip starts saving a clip in the background. Concurrent presses while
// a save is in progress are ignored.
func (d *Daemon) TriggerClip() {
	d.stateMu.Lock()
	if d.saving {
		d.stateMu.Unlock()
		return
	}
	d.saving = true
	d.lastClipError = ""
	d.stateMu.Unlock()
	now := time.Now()
	d.jobs.Add(1)
	go func() {
		defer d.jobs.Done()
		d.saveClipJob(now)
	}()
}

func (d *Daemon) saveClipJob(now time.Time) {
	d.opMu.Lock()
	defer d.opMu.Unlock()
	defer func() {
		d.stateMu.Lock()
		d.saving = false
		d.stateMu.Unlock()
	}()

	cfg := d.Config()
	clipsDir, cacheDir := d.dirs()
	rec := d.currentRecorder()
	if rec == nil {
		d.setLastClipError("The recorder is not running. Check the daemon error.")
		return
	}
	game, err := DetectSingleGame(d.ctx, cfg.Games.Custom)
	if err != nil {
		d.logf("game tag detection: %v", err)
		game = ""
	}
	raw, err := rec.SaveClip(d.ctx, cfg.Recording.ClipSeconds)
	if err != nil {
		d.setLastClipError("Could not save clip: " + err.Error())
		return
	}
	if _, err := WaitForFinalizedFile(d.ctx, raw, 0, 0); err != nil {
		d.setLastClipError("The saved clip is unreadable: " + err.Error())
		return
	}
	stem := NewClipStem(clipsDir, now, game)
	finalName := stem + ".mp4"
	finalPath := filepath.Join(clipsDir, finalName)
	info, err := FinalizeClip(d.ctx, raw, finalPath, TrackNames(cfg.Audio), float64(cfg.Recording.ClipSeconds))
	if err != nil {
		d.setLastClipError("Could not finalize clip: " + err.Error())
		return
	}
	_ = os.Remove(raw)

	thumbPath := ThumbPath(cacheDir, finalName)
	if _, err := EnsureThumbnail(d.ctx, finalPath, thumbPath); err != nil {
		d.logf("thumbnail: %v", err)
	}
	created := now.UTC().Format(time.RFC3339)
	title := game
	if strings.TrimSpace(title) == "" {
		title = "Clip " + now.Format("2006-01-02 15:04:05")
	}
	meta := ClipMeta{
		SchemaVersion: clipSchemaVersion,
		ID:            stem,
		CreatedAt:     created,
		ActiveFile:    finalName,
		Title:         title,
		Game:          game,
		Tags:          []string{},
		Duration:      info.Duration,
		Width:         info.Width,
		Height:        info.Height,
		Tracks:        info.Tracks,
		Versions: []VersionInfo{{
			File: finalName, CreatedAt: created, Kind: "original",
			Duration: info.Duration, Width: info.Width, Height: info.Height, Tracks: info.Tracks,
		}},
		Shares: map[string]ShareRecord{},
	}
	if err := WriteMeta(clipsDir, meta); err != nil {
		d.setLastClipError("Could not write clip metadata: " + err.Error())
		return
	}
	d.stateMu.Lock()
	d.lastClipID = stem
	d.lastClipError = ""
	d.stateMu.Unlock()
	d.logf("clip saved: %s (%.1fs)", finalName, info.Duration)
	go PlayChime(d.ctx, cfg, cacheDir, d.logf)
}

// Settings returns config, secrets, and discovered audio sources.
func (d *Daemon) Settings() SettingsView {
	cfg := d.Config()
	sec := d.Secrets()
	return SettingsView{
		Config:       cfg,
		S3AccessKey:  sec.S3AccessKey,
		S3SecretKey:  sec.S3SecretKey,
		AudioDevices: ListAudioDevices(d.ctx),
		AppStreams:   ListAppStreams(d.ctx),
	}
}

func captureAffectingChanged(a, b Config) bool {
	if a.Recording.FPS != b.Recording.FPS ||
		a.Recording.BufferSeconds != b.Recording.BufferSeconds ||
		a.Recording.Display != b.Recording.Display ||
		a.Output.Directory != b.Output.Directory {
		return true
	}
	return !reflect.DeepEqual(a.Audio, b.Audio)
}

// ApplySettings validates, persists, and applies settings. Capture-affecting
// changes restart GSR; hotkey changes restart the evdev watcher.
func (d *Daemon) ApplySettings(update SettingsUpdate) error {
	d.opMu.Lock()
	defer d.opMu.Unlock()

	newCfg := update.Config
	newCfg.Normalize()
	oldCfg := d.Config()
	oldSecrets := d.Secrets()
	newSecrets := oldSecrets
	if update.S3AccessKey != nil {
		newSecrets.S3AccessKey = *update.S3AccessKey
	}
	if update.S3SecretKey != nil {
		newSecrets.S3SecretKey = *update.S3SecretKey
	}
	if newCfg.Autostart != oldCfg.Autostart {
		if err := SetAutostart(d.ctx, newCfg.Autostart); err != nil {
			return err
		}
	}
	if err := SaveSecrets(newSecrets); err != nil {
		return err
	}
	if err := SaveConfig(newCfg); err != nil {
		return err
	}
	clipsDir := newCfg.Output.Directory
	cacheDir, _ := CacheDir()
	if cacheDir == "" {
		cacheDir = filepath.Join(clipsDir, ".cache")
	}
	for _, dir := range []string{clipsDir, cacheDir, filepath.Join(clipsDir, ".clip", "gsr")} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			return err
		}
	}
	d.cfgMu.Lock()
	d.cfg = newCfg
	d.secrets = newSecrets
	d.clipsDir = clipsDir
	d.cacheDir = cacheDir
	d.cfgMu.Unlock()

	if newCfg.Hotkey.Key != oldCfg.Hotkey.Key {
		// restartHotkey takes opMu, so stop the old watcher inline.
		if d.hotkey != nil {
			d.hotkey.Stop()
			d.hotkey = nil
		}
		w, err := NewHotkeyWatcher(newCfg.Hotkey.Key, func() { d.TriggerClip() }, d.logf)
		if err != nil {
			return err
		}
		w.Start(d.ctx)
		d.hotkey = w
	}
	if captureAffectingChanged(oldCfg, newCfg) {
		d.signalRecorderRestart()
	}
	return nil
}

// ListClips returns all library views.
func (d *Daemon) ListClips() ([]ClipView, error) {
	clipsDir, cacheDir := d.dirs()
	return ListClipViews(clipsDir, cacheDir)
}

// UpdateClip edits title, game and comma separated tags.
func (d *Daemon) UpdateClip(id, title, game, tagsCSV string) (ClipView, error) {
	d.opMu.Lock()
	defer d.opMu.Unlock()
	clipsDir, cacheDir := d.dirs()
	meta, err := LoadClip(clipsDir, id)
	if err != nil {
		return ClipView{}, err
	}
	meta.Title = title
	meta.Game = game
	meta.Tags = normalizeTags(strings.Split(tagsCSV, ","))
	if err := UpdateMeta(clipsDir, &meta); err != nil {
		return ClipView{}, err
	}
	return ClipViewFor(clipsDir, cacheDir, meta), nil
}

// TrimClip creates a non-destructive exact trimmed version and hides the
// previous active version behind the versions control.
func (d *Daemon) TrimClip(id string, start, end float64) (ClipView, error) {
	d.opMu.Lock()
	defer d.opMu.Unlock()
	clipsDir, cacheDir := d.dirs()
	meta, err := LoadClip(clipsDir, id)
	if err != nil {
		return ClipView{}, err
	}
	info := MediaInfo{Duration: meta.Duration, Tracks: append([]string(nil), meta.Tracks...)}
	if info.Duration <= 0 {
		info, err = ProbeMedia(d.ctx, ActivePath(clipsDir, meta))
		if err != nil {
			return ClipView{}, err
		}
	}
	if start < 0 {
		start = 0
	}
	if end > info.Duration && end-info.Duration < 0.05 {
		end = info.Duration
	}
	if end > info.Duration {
		return ClipView{}, fmt.Errorf("trim end %.2fs is past clip duration %.2fs", end, info.Duration)
	}
	if end-start < 0.2 {
		return ClipView{}, errors.New("trimmed clip must be at least 0.2 seconds")
	}
	nextFile := NextVersionFile(clipsDir, meta.ID)
	nextPath := filepath.Join(clipsDir, nextFile)
	newInfo, err := TrimExact(d.ctx, ActivePath(clipsDir, meta), nextPath, start, end, info)
	if err != nil {
		_ = os.Remove(nextPath)
		return ClipView{}, err
	}
	if err := AddVersion(clipsDir, &meta, nextFile, "trim", time.Now(), newInfo); err != nil {
		return ClipView{}, err
	}
	if _, err := EnsureThumbnail(d.ctx, nextPath, ThumbPath(cacheDir, nextFile)); err != nil {
		d.logf("thumbnail: %v", err)
	}
	return ClipViewFor(clipsDir, cacheDir, meta), nil
}

// RestoreClipVersion makes an existing version active again.
func (d *Daemon) RestoreClipVersion(id, file string) (ClipView, error) {
	d.opMu.Lock()
	defer d.opMu.Unlock()
	clipsDir, cacheDir := d.dirs()
	meta, err := LoadClip(clipsDir, id)
	if err != nil {
		return ClipView{}, err
	}
	if err := RestoreVersion(clipsDir, &meta, file); err != nil {
		return ClipView{}, err
	}
	if _, err := EnsureThumbnail(d.ctx, ActivePath(clipsDir, meta), ThumbPath(cacheDir, meta.ActiveFile)); err != nil {
		d.logf("thumbnail: %v", err)
	}
	return ClipViewFor(clipsDir, cacheDir, meta), nil
}

// DeleteClip removes the whole clip chain including versions and share copies.
func (d *Daemon) DeleteClip(id string) error {
	d.opMu.Lock()
	defer d.opMu.Unlock()
	clipsDir, cacheDir := d.dirs()
	if err := DeleteClipChain(clipsDir, cacheDir, id); err != nil {
		return err
	}
	d.stateMu.Lock()
	if d.lastClipID == id {
		d.lastClipID = ""
	}
	d.stateMu.Unlock()
	return nil
}

// RevealClip opens the clip folder in the host file manager.
func (d *Daemon) RevealClip(id string) error {
	clipsDir, _ := d.dirs()
	meta, err := LoadClip(clipsDir, id)
	if err != nil {
		return err
	}
	dir := filepath.Dir(ActivePath(clipsDir, meta))
	cmd := HostCommand(d.ctx, "xdg-open", dir)
	return cmd.Start()
}

// ShareClip starts encoding/uploading a share copy asynchronously.
func (d *Daemon) ShareClip(id, preset string) error {
	if !ValidSharePreset(preset) {
		return fmt.Errorf("unknown share preset %q", preset)
	}
	clipsDir, _ := d.dirs()
	d.opMu.Lock()
	_, err := LoadClip(clipsDir, id)
	d.opMu.Unlock()
	if err != nil {
		return err
	}
	cfg := d.Config()
	sec := d.Secrets()
	if _, err := NewS3Uploader(cfg.Share.S3, sec); err != nil {
		return err
	}
	key := id + "|" + preset
	d.shareMu.Lock()
	if d.shareJobs[key] {
		d.shareMu.Unlock()
		return nil
	}
	d.shareJobs[key] = true
	d.shareMu.Unlock()
	d.jobs.Add(1)
	go func() {
		defer d.jobs.Done()
		defer func() {
			d.shareMu.Lock()
			delete(d.shareJobs, key)
			d.shareMu.Unlock()
		}()
		d.shareJob(id, preset)
	}()
	return nil
}

func (d *Daemon) updateShare(id, preset string, mutate func(*ClipMeta, *ShareRecord)) error {
	d.opMu.Lock()
	defer d.opMu.Unlock()
	clipsDir, _ := d.dirs()
	meta, err := LoadClip(clipsDir, id)
	if err != nil {
		return err
	}
	if meta.Shares == nil {
		meta.Shares = map[string]ShareRecord{}
	}
	rec := meta.Shares[preset]
	rec.Preset = preset
	mutate(&meta, &rec)
	meta.Shares[preset] = rec
	return WriteMeta(clipsDir, meta)
}

func (d *Daemon) shareJob(id, preset string) {
	cfg := d.Config()
	sec := d.Secrets()
	clipsDir, _ := d.dirs()

	d.opMu.Lock()
	meta, err := LoadClip(clipsDir, id)
	d.opMu.Unlock()
	if err != nil {
		d.logf("share %s: %v", id, err)
		return
	}
	rec := meta.Shares[preset]
	validCopy := shareCopyCurrent(clipsDir, meta, rec)
	if rec.Status == "done" && rec.URL != "" && validCopy {
		return
	}
	if !validCopy {
		sharePath := ShareCopyPath(clipsDir, id, preset)
		if err := d.updateShare(id, preset, func(_ *ClipMeta, r *ShareRecord) {
			r.Status = "encoding"
			r.Error = ""
			r.URL = ""
			r.UploadedAt = ""
		}); err != nil {
			return
		}
		if err := EncodeShare(d.ctx, ActivePath(clipsDir, meta), sharePath, preset); err != nil {
			_ = d.updateShare(id, preset, func(_ *ClipMeta, r *ShareRecord) {
				r.Status = "error"
				r.Error = "encode: " + err.Error()
			})
			return
		}
		size, mtime, err := CurrentSourceSignature(clipsDir, meta)
		if err != nil {
			_ = d.updateShare(id, preset, func(_ *ClipMeta, r *ShareRecord) {
				r.Status = "error"
				r.Error = err.Error()
			})
			return
		}
		relPath, err := filepath.Rel(clipsDir, sharePath)
		if err != nil {
			relPath = sharePath
		}
		if err := d.updateShare(id, preset, func(_ *ClipMeta, r *ShareRecord) {
			r.Path = filepath.ToSlash(relPath)
			r.SourceFile = meta.ActiveFile
			r.SourceSize = size
			r.SourceMtime = mtime
			r.Status = "uploading"
			r.Error = ""
		}); err != nil {
			return
		}
		rec.Path = filepath.ToSlash(relPath)
	} else {
		if err := d.updateShare(id, preset, func(_ *ClipMeta, r *ShareRecord) {
			r.Status = "uploading"
			r.Error = ""
		}); err != nil {
			return
		}
	}
	uploader, err := NewS3Uploader(cfg.Share.S3, sec)
	if err != nil {
		_ = d.updateShare(id, preset, func(_ *ClipMeta, r *ShareRecord) {
			r.Status = "error"
			r.Error = err.Error()
		})
		return
	}
	shareAbs := filepath.Join(clipsDir, filepath.FromSlash(rec.Path))
	key := uploader.ObjectKey(meta.ID, meta.ActiveFile, preset)
	url, err := uploader.PutFile(d.ctx, shareAbs, key)
	if err != nil {
		_ = d.updateShare(id, preset, func(_ *ClipMeta, r *ShareRecord) {
			r.Status = "error"
			r.Error = err.Error()
		})
		d.logf("share %s/%s failed: %v", id, preset, err)
		return
	}
	_ = d.updateShare(id, preset, func(_ *ClipMeta, r *ShareRecord) {
		r.Status = "done"
		r.URL = url
		r.Error = ""
		r.UploadedAt = time.Now().UTC().Format(time.RFC3339)
	})
	d.logf("shared %s (%s): %s", id, preset, url)
}

func shareCopyCurrent(clipsDir string, meta ClipMeta, rec ShareRecord) bool {
	if rec.Path == "" || rec.SourceFile != meta.ActiveFile {
		return false
	}
	shareAbs := filepath.Join(clipsDir, filepath.FromSlash(rec.Path))
	if st, err := os.Stat(shareAbs); err != nil || st.Size() == 0 {
		return false
	}
	size, mtime, err := CurrentSourceSignature(clipsDir, meta)
	if err != nil {
		return false
	}
	return rec.SourceSize == size && rec.SourceMtime == mtime
}

// launchUI starts the GTK process; GApplication activation re-presents an
// existing window if one is open.
func launchUI(logf func(string, ...any)) {
	cmd := exec.Command(UIBinaryPath())
	if err := cmd.Start(); err != nil && logf != nil {
		logf("launch ui: %v", err)
	}
}

type trayRunner struct {
	d      *Daemon
	onShow func()
	onSave func()
	onQuit func()

	mu     sync.Mutex
	t      *tray
	closed bool
}

const trayRetryEvery = 10 * time.Second

func (r *trayRunner) start() {
	if _, err := r.register(); err != nil {
		if r.d.logf != nil {
			r.d.logf("tray icon unavailable: %v; retrying every %s", err, trayRetryEvery)
		}
		go r.retry()
	}
}

func (r *trayRunner) retry() {
	tick := time.NewTicker(trayRetryEvery)
	defer tick.Stop()
	for {
		select {
		case <-r.d.quit:
			return
		case <-tick.C:
			if _, err := r.register(); err == nil {
				return
			}
		}
	}
}

func (r *trayRunner) register() (*tray, error) {
	t, err := startTray(r.onShow, r.onSave, r.onQuit)
	if err != nil {
		return nil, err
	}
	r.mu.Lock()
	if r.closed {
		r.mu.Unlock()
		t.Close()
		return nil, errors.New("tray already closed")
	}
	r.t = t
	r.mu.Unlock()
	r.d.stateMu.Lock()
	r.d.trayUp = true
	r.d.stateMu.Unlock()
	if r.d.logf != nil {
		r.d.logf("tray icon registered")
	}
	go trayTicker(t, r.d, r.d.quit)
	return t, nil
}

func (r *trayRunner) close() {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.closed = true
	if r.t != nil {
		r.t.Close()
		r.t = nil
	}
	r.d.stateMu.Lock()
	r.d.trayUp = false
	r.d.stateMu.Unlock()
}

func trayTicker(t *tray, d *Daemon, quit <-chan struct{}) {
	tick := time.NewTicker(time.Second)
	defer tick.Stop()
	update := func() {
		st := d.Status()
		detail := "Recording (buffer ready)"
		healthy := st.Healthy
		if st.Error != "" {
			healthy = false
			detail = "Recorder error: " + st.Error
		} else if st.Saving {
			detail = "Saving clip..."
		}
		if len(detail) > 120 {
			detail = detail[:120]
		}
		t.setState(healthy, st.Saving, detail)
	}
	update()
	for {
		select {
		case <-tick.C:
			update()
		case <-quit:
			return
		}
	}
}

// MarshalSettingsUpdate is a helper for tests and callers.
func MarshalSettingsUpdate(update SettingsUpdate) (string, error) {
	data, err := json.Marshal(update)
	return string(data), err
}
