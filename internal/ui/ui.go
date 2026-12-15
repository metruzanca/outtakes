package ui

import (
	"encoding/json"
	"fmt"
	"log"
	"runtime/debug"
	"strings"
	"sync/atomic"

	"codeberg.org/puregotk/puregotk/v4/adw"
	"codeberg.org/puregotk/puregotk/v4/gdk"
	"codeberg.org/puregotk/puregotk/v4/glib"
	"codeberg.org/puregotk/puregotk/v4/gobject"
	"codeberg.org/puregotk/puregotk/v4/gtk"
	"codeberg.org/puregotk/puregotk/v4/pango"

	"github.com/metruzanca/clip/internal/clip"
)

type ui struct {
	client *clip.Client
	win    *adw.ApplicationWindow
	stack  *adw.ViewStack
	quit   func()

	dead  atomic.Bool
	timer uint32
	keep  []any
	page  string

	// Clips page.
	statusLabel    *gtk.Label
	saveClipButton *gtk.Button
	trayHint       *gtk.Label
	search         *gtk.SearchEntry
	list           *gtk.ListBox
	clips          []clip.ClipView
	visibleClips   []clip.ClipView
	filter         string
	restoring      bool
	selectedID     string
	loadedKey      string
	lastClipID     string
	clipsSignature string
	statusErr      bool
	trayAvailable  bool
	lastClipError  string

	titleLabel *gtk.Label
	metaLabel  *gtk.Label
	mediaSlot  *gtk.Box
	video      *gtk.Video
	mediaKey   string

	titleRow *adw.EntryRow
	gameRow  *adw.EntryRow
	tagsRow  *adw.EntryRow

	trimStartRow    *adw.EntryRow
	trimEndRow      *adw.EntryRow
	trimTimeline    *gtk.Fixed
	trimTrack       *gtk.Box
	trimRegion      *gtk.Box
	trimStartHandle *gtk.Box
	trimEndHandle   *gtk.Box
	trimPlayhead    *gtk.Box
	trimSummary     *gtk.Label
	trimDuration    float64
	trimStart       float64
	trimEnd         float64
	trimSyncing     bool
	trimDragging    int
	trimDragOrigin  float64
	trimDragWidth   float64
	trimLastTrackW  int32
	trimLastRegionW int32
	trimLastPlayX   float64
	fastTimer       uint32
	versionDrop     *gtk.DropDown
	restoreButton   *gtk.Button
	versionChoices  []clip.VersionInfo
	shareDrop       *gtk.DropDown
	shareStatus     *gtk.Label
	shareLink       *gtk.Entry
	shareButton     *gtk.Button
	copyButton      *gtk.Button
	trimButton      *gtk.Button
	saveMetaButton  *gtk.Button
	deleteButton    *gtk.Button
	revealButton    *gtk.Button
	messageLabel    *gtk.Label

	// Settings page.
	settingsPage      *adw.PreferencesPage
	fpsRow            *adw.EntryRow
	bufferRow         *adw.EntryRow
	clipRow           *adw.EntryRow
	outputRow         *adw.EntryRow
	hotkeyRow         *adw.EntryRow
	autostartRow      *adw.SwitchRow
	soundRow          *adw.SwitchRow
	volumeRow         *adw.EntryRow
	micEnabledRow     *adw.SwitchRow
	micDeviceRow      *adw.ComboRow
	gameEnabledRow    *adw.SwitchRow
	exclusionsRow     *adw.EntryRow
	discordEnabledRow *adw.SwitchRow
	discordAppRow     *adw.EntryRow
	extrasRow         *adw.EntryRow
	customGamesRow    *adw.EntryRow
	audioGroup        *adw.PreferencesGroup
	s3EndpointRow     *adw.EntryRow
	s3RegionRow       *adw.EntryRow
	s3BucketRow       *adw.EntryRow
	s3PrefixRow       *adw.EntryRow
	s3PublicRow       *adw.EntryRow
	s3AccessRow       *adw.EntryRow
	s3SecretRow       *adw.PasswordEntryRow
	settingsMessage   *gtk.Label
	settingsSave      *gtk.Button
	settingsDevices   []clip.AudioDevice
	syncingSettings   bool
	currentConfig     clip.Config
}

func buildUI(client *clip.Client, gapp *adw.Application) *ui {
	u := &ui{client: client, trayAvailable: true}
	win := adw.NewApplicationWindow(&gapp.Application)
	win.SetTitle("Clip")
	win.SetDefaultSize(1180, 760)
	u.win = win
	u.installCSS()

	stack := adw.NewViewStack()
	u.stack = stack
	stack.AddTitled(u.buildClipsPage(), "clips", "Clips")
	u.settingsPage = u.buildSettingsPage()
	stack.AddTitled(&u.settingsPage.Widget, "settings", "Settings")

	switcher := adw.NewViewSwitcher()
	switcher.SetStack(stack)

	header := adw.NewHeaderBar()
	header.SetTitleWidget(&switcher.Widget)

	toolbar := adw.NewToolbarView()
	toolbar.AddTopBar(&header.Widget)
	toolbar.SetContent(&stack.Widget)
	win.SetContent(&toolbar.Widget)

	u.page = stack.GetVisibleChildName()
	var onNotify func(gobject.Object, uintptr)
	onNotify = func(gobject.Object, uintptr) {
		if u.dead.Load() {
			return
		}
		name := u.stack.GetVisibleChildName()
		if name == u.page {
			return
		}
		u.page = name
		if name == "settings" {
			u.refreshSettings()
		}
	}
	stack.ConnectNotify(&onNotify)
	u.keep = append(u.keep, &onNotify)
	u.installTimer()
	return u
}

func (u *ui) idle(fn func()) {
	idle(func() {
		if u.dead.Load() {
			return
		}
		fn()
	})
}

func (u *ui) present() {
	if u.win != nil {
		u.win.Present()
	}
}

func (u *ui) installTimer() {
	cb := glib.SourceFunc(func(uintptr) bool {
		u.tick()
		return !u.dead.Load()
	})
	u.keep = append(u.keep, &cb)
	u.timer = glib.TimeoutAdd(1000, &cb, 0)
	fast := glib.SourceFunc(func(uintptr) bool {
		u.syncTimeline()
		return !u.dead.Load()
	})
	u.keep = append(u.keep, &fast)
	u.fastTimer = glib.TimeoutAdd(100, &fast, 0)
}

func (u *ui) destroy() {
	if u.dead.Swap(true) {
		return
	}
	if u.timer != 0 {
		glib.SourceRemove(u.timer)
		u.timer = 0
	}
	if u.fastTimer != 0 {
		glib.SourceRemove(u.fastTimer)
		u.fastTimer = 0
	}
	u.releaseMedia()
	u.video = nil
	u.clips = nil
	u.visibleClips = nil
	u.keep = nil
	if u.win != nil {
		u.win.Destroy()
		u.win = nil
	}
	go debug.FreeOSMemory()
}

func (u *ui) buildClipsPage() *gtk.Widget {
	box := gtk.NewBox(gtk.OrientationHorizontalValue, 0)

	sidebar := gtk.NewBox(gtk.OrientationVerticalValue, 8)
	sidebar.SetSizeRequest(330, -1)
	sidebar.SetMarginTop(10)
	sidebar.SetMarginBottom(10)
	sidebar.SetMarginStart(10)
	sidebar.SetMarginEnd(10)
	u.search = gtk.NewSearchEntry()
	u.search.SetPlaceholderText("Search clips, games, tags")
	var onSearch func(gtk.SearchEntry)
	onSearch = func(gtk.SearchEntry) {
		u.filter = strings.TrimSpace(u.search.GetText())
		u.rebuildList()
	}
	u.keep = append(u.keep, &onSearch)
	u.search.ConnectSearchChanged(&onSearch)
	sidebar.Append(&u.search.Widget)

	scroll := gtk.NewScrolledWindow()
	scroll.SetVexpand(true)
	u.list = gtk.NewListBox()
	u.list.AddCssClass("navigation-sidebar")
	var onRowSelected func(gtk.ListBox, uintptr)
	onRowSelected = func(lb gtk.ListBox, _ uintptr) {
		if u.restoring {
			return
		}
		row := lb.GetSelectedRow()
		if row == nil {
			return
		}
		idx := int(row.GetIndex())
		if idx < 0 || idx >= len(u.visibleClips) {
			return
		}
		view := u.visibleClips[idx]
		if view.ID == u.selectedID {
			return
		}
		u.selectedID = view.ID
		u.loadDetail(view)
	}
	u.keep = append(u.keep, &onRowSelected)
	u.list.ConnectRowSelected(&onRowSelected)
	scroll.SetChild(&u.list.Widget)
	sidebar.Append(&scroll.Widget)
	box.Append(&sidebar.Widget)
	box.Append(&gtk.NewSeparator(gtk.OrientationVerticalValue).Widget)

	rightScroll := gtk.NewScrolledWindow()
	rightScroll.SetHexpand(true)
	rightScroll.SetVexpand(true)
	detail := gtk.NewBox(gtk.OrientationVerticalValue, 10)
	detail.SetMarginTop(16)
	detail.SetMarginBottom(16)
	detail.SetMarginStart(18)
	detail.SetMarginEnd(18)
	rightScroll.SetChild(&detail.Widget)

	statusRow := gtk.NewBox(gtk.OrientationHorizontalValue, 8)
	u.statusLabel = gtk.NewLabel("Connecting...")
	u.statusLabel.SetXalign(0)
	u.statusLabel.SetHexpand(true)
	u.statusLabel.SetEllipsize(pango.EllipsizeEndValue)
	statusRow.Append(&u.statusLabel.Widget)
	u.saveClipButton = gtk.NewButtonWithLabel("Save clip now")
	u.saveClipButton.AddCssClass("suggested-action")
	var onSaveClip func(gtk.Button)
	onSaveClip = func(gtk.Button) {
		u.setMessage("Saving clip...")
		go func() {
			if err := u.client.SaveClip(); err != nil {
				u.idle(func() { u.setError("Save clip: " + err.Error()) })
			}
		}()
	}
	u.keep = append(u.keep, &onSaveClip)
	u.saveClipButton.ConnectClicked(&onSaveClip)
	statusRow.Append(&u.saveClipButton.Widget)
	detail.Append(&statusRow.Widget)

	u.trayHint = gtk.NewLabel("No tray icon on this desktop, so closing this window stops the recorder.")
	u.trayHint.AddCssClass("caption")
	u.trayHint.AddCssClass("dim-label")
	u.trayHint.SetWrap(true)
	u.trayHint.SetXalign(0)
	u.trayHint.SetVisible(false)
	detail.Append(&u.trayHint.Widget)

	u.titleLabel = gtk.NewLabel("Select a clip")
	u.titleLabel.AddCssClass("title-3")
	u.titleLabel.SetXalign(0)
	u.titleLabel.SetEllipsize(pango.EllipsizeEndValue)
	detail.Append(&u.titleLabel.Widget)

	u.metaLabel = gtk.NewLabel("")
	u.metaLabel.AddCssClass("caption")
	u.metaLabel.AddCssClass("dim-label")
	u.metaLabel.SetXalign(0)
	u.metaLabel.SetWrap(true)
	detail.Append(&u.metaLabel.Widget)

	u.mediaSlot = gtk.NewBox(gtk.OrientationVerticalValue, 0)
	u.mediaSlot.SetSizeRequest(-1, 360)
	detail.Append(&u.mediaSlot.Widget)

	metaGroup := adw.NewPreferencesGroup()
	metaGroup.SetTitle("Details")
	u.titleRow = adw.NewEntryRow()
	u.titleRow.SetTitle("Title")
	u.titleRow.SetShowApplyButton(false)
	metaGroup.Add(&u.titleRow.Widget)
	u.gameRow = adw.NewEntryRow()
	u.gameRow.SetTitle("Game")
	u.gameRow.SetShowApplyButton(false)
	metaGroup.Add(&u.gameRow.Widget)
	u.tagsRow = adw.NewEntryRow()
	u.tagsRow.SetTitle("Tags")
	u.tagsRow.SetShowApplyButton(false)
	metaGroup.Add(&u.tagsRow.Widget)
	detail.Append(&metaGroup.Widget)

	metaActions := gtk.NewBox(gtk.OrientationHorizontalValue, 8)
	u.saveMetaButton = gtk.NewButtonWithLabel("Save details")
	var onSaveMeta func(gtk.Button)
	onSaveMeta = func(gtk.Button) { u.saveMetadata() }
	u.keep = append(u.keep, &onSaveMeta)
	u.saveMetaButton.ConnectClicked(&onSaveMeta)
	metaActions.Append(&u.saveMetaButton.Widget)
	detail.Append(&metaActions.Widget)

	trimGroup := adw.NewPreferencesGroup()
	trimGroup.SetTitle("Trim")
	trimGroup.SetDescription("Drag the two handles or click the bar to preview. Edit timestamps to fine-tune. Creates an exact trimmed version; the original stays in Versions.")
	timelineWrap := gtk.NewBox(gtk.OrientationVerticalValue, 6)
	timelineWrap.SetMarginTop(10)
	timelineWrap.SetMarginBottom(6)
	timelineWrap.SetMarginStart(14)
	timelineWrap.SetMarginEnd(14)
	timelineWrap.Append(u.buildTrimTimeline())
	u.trimSummary = gtk.NewLabel("")
	u.trimSummary.AddCssClass("trim-summary")
	u.trimSummary.SetXalign(0)
	timelineWrap.Append(&u.trimSummary.Widget)
	trimGroup.Add(&timelineWrap.Widget)
	detail.Append(&trimGroup.Widget)

	trimFields := adw.NewPreferencesGroup()
	u.trimStartRow = adw.NewEntryRow()
	u.trimStartRow.SetTitle("Start timestamp (m:ss.s or seconds)")
	u.trimStartRow.SetShowApplyButton(false)
	trimFields.Add(&u.trimStartRow.Widget)
	u.trimEndRow = adw.NewEntryRow()
	u.trimEndRow.SetTitle("End timestamp (m:ss.s or seconds)")
	u.trimEndRow.SetShowApplyButton(false)
	trimFields.Add(&u.trimEndRow.Widget)
	for _, row := range []*adw.EntryRow{u.trimStartRow, u.trimEndRow} {
		var onNotify func(gobject.Object, uintptr)
		onNotify = func(gobject.Object, uintptr) { u.trimFieldsEdited() }
		u.keep = append(u.keep, &onNotify)
		row.ConnectNotify(&onNotify)
		var onActivated func(adw.EntryRow)
		onActivated = func(adw.EntryRow) { u.trimFieldsCommitted() }
		u.keep = append(u.keep, &onActivated)
		row.ConnectEntryActivated(&onActivated)
	}
	detail.Append(&trimFields.Widget)

	trimActions := gtk.NewBox(gtk.OrientationHorizontalValue, 8)
	u.trimButton = gtk.NewButtonWithLabel("Trim clip")
	var onTrim func(gtk.Button)
	onTrim = func(gtk.Button) { u.trimClip() }
	u.keep = append(u.keep, &onTrim)
	u.trimButton.ConnectClicked(&onTrim)
	trimActions.Append(&u.trimButton.Widget)
	u.versionDrop = gtk.NewDropDownFromStrings([]string{"Original"})
	u.versionDrop.SetVisible(false)
	trimActions.Append(&u.versionDrop.Widget)
	u.restoreButton = gtk.NewButtonWithLabel("Restore version")
	u.restoreButton.SetVisible(false)
	var onRestore func(gtk.Button)
	onRestore = func(gtk.Button) { u.restoreVersion() }
	u.keep = append(u.keep, &onRestore)
	u.restoreButton.ConnectClicked(&onRestore)
	trimActions.Append(&u.restoreButton.Widget)
	detail.Append(&trimActions.Widget)

	shareGroup := adw.NewPreferencesGroup()
	shareGroup.SetTitle("Share")
	shareGroup.SetDescription("Re-encode a lower-quality copy and upload it to your S3-compatible server.")
	detail.Append(&shareGroup.Widget)

	shareActions := gtk.NewBox(gtk.OrientationHorizontalValue, 8)
	shareLabel := gtk.NewLabel("Preset")
	shareLabel.AddCssClass("dim-label")
	shareActions.Append(&shareLabel.Widget)
	presetLabels := make([]string, 0, len(clip.SharePresets))
	for _, p := range clip.SharePresets {
		presetLabels = append(presetLabels, p.Label)
	}
	u.shareDrop = gtk.NewDropDownFromStrings(presetLabels)
	var onPreset func(gobject.Object, uintptr)
	onPreset = func(gobject.Object, uintptr) { u.updateShareUI() }
	u.keep = append(u.keep, &onPreset)
	u.shareDrop.ConnectNotify(&onPreset)
	shareActions.Append(&u.shareDrop.Widget)
	u.shareButton = gtk.NewButtonWithLabel("Share")
	u.shareButton.AddCssClass("suggested-action")
	var onShare func(gtk.Button)
	onShare = func(gtk.Button) { u.shareClip() }
	u.keep = append(u.keep, &onShare)
	u.shareButton.ConnectClicked(&onShare)
	shareActions.Append(&u.shareButton.Widget)
	u.copyButton = gtk.NewButtonWithLabel("Copy link")
	var onCopy func(gtk.Button)
	onCopy = func(gtk.Button) { u.copyShareLink() }
	u.keep = append(u.keep, &onCopy)
	u.copyButton.ConnectClicked(&onCopy)
	shareActions.Append(&u.copyButton.Widget)
	detail.Append(&shareActions.Widget)

	u.shareStatus = gtk.NewLabel("Not shared yet")
	u.shareStatus.AddCssClass("caption")
	u.shareStatus.AddCssClass("dim-label")
	u.shareStatus.SetXalign(0)
	u.shareStatus.SetWrap(true)
	detail.Append(&u.shareStatus.Widget)

	u.shareLink = gtk.NewEntry()
	u.shareLink.SetEditable(false)
	u.shareLink.SetPlaceholderText("Share link")
	detail.Append(&u.shareLink.Widget)

	bottomActions := gtk.NewBox(gtk.OrientationHorizontalValue, 8)
	u.revealButton = gtk.NewButtonWithLabel("Open folder")
	var onReveal func(gtk.Button)
	onReveal = func(gtk.Button) { u.revealClip() }
	u.keep = append(u.keep, &onReveal)
	u.revealButton.ConnectClicked(&onReveal)
	bottomActions.Append(&u.revealButton.Widget)
	u.deleteButton = gtk.NewButtonWithLabel("Delete")
	u.deleteButton.AddCssClass("destructive-action")
	var onDelete func(gtk.Button)
	onDelete = func(gtk.Button) { u.confirmDelete() }
	u.keep = append(u.keep, &onDelete)
	u.deleteButton.ConnectClicked(&onDelete)
	bottomActions.Append(&u.deleteButton.Widget)
	detail.Append(&bottomActions.Widget)

	u.messageLabel = gtk.NewLabel("")
	u.messageLabel.SetXalign(0)
	u.messageLabel.SetWrap(true)
	u.messageLabel.AddCssClass("caption")
	detail.Append(&u.messageLabel.Widget)

	box.Append(&rightScroll.Widget)
	u.setDetailEnabled(false)
	return &box.Widget
}

func (u *ui) setDetailEnabled(enabled bool) {
	u.saveMetaButton.SetSensitive(enabled)
	u.trimButton.SetSensitive(enabled)
	u.shareButton.SetSensitive(enabled)
	u.restoreButton.SetSensitive(enabled)
	u.copyButton.SetSensitive(enabled)
	u.deleteButton.SetSensitive(enabled)
	u.revealButton.SetSensitive(enabled)
	u.titleRow.SetSensitive(enabled)
	u.gameRow.SetSensitive(enabled)
	u.tagsRow.SetSensitive(enabled)
	u.trimStartRow.SetSensitive(enabled)
	u.trimEndRow.SetSensitive(enabled)
	u.versionDrop.SetSensitive(enabled)
	u.shareDrop.SetSensitive(enabled)
	u.shareLink.SetSensitive(enabled)
}

func (u *ui) tick() {
	if u.dead.Load() {
		return
	}
	st, err := u.client.Status()
	if err != nil {
		if !u.statusErr {
			u.statusErr = true
			u.setError("Lost connection to the daemon: " + err.Error())
		}
		return
	}
	u.statusErr = false
	u.applyStatus(st)
	views, err := u.client.ListClips()
	if err != nil {
		return
	}
	u.applyClips(views, st)
}

func (u *ui) applyStatus(st clip.Status) {
	u.trayAvailable = st.Tray
	u.trayHint.SetVisible(!st.Tray)
	u.saveClipButton.SetSensitive(!st.Saving && st.Error == "")
	if st.Error != "" {
		u.statusLabel.SetLabel("Recorder error: " + st.Error)
		u.statusLabel.RemoveCssClass("dim-label")
		u.statusLabel.AddCssClass("error")
	} else if st.Saving {
		u.statusLabel.SetLabel("Saving clip...")
		u.statusLabel.RemoveCssClass("error")
		u.statusLabel.AddCssClass("dim-label")
	} else if !st.Healthy {
		u.statusLabel.SetLabel("Starting recorder...")
		u.statusLabel.RemoveCssClass("error")
		u.statusLabel.AddCssClass("dim-label")
	} else {
		u.statusLabel.SetLabel("Recording (buffer ready) · " + st.Hotkey)
		u.statusLabel.RemoveCssClass("error")
		u.statusLabel.RemoveCssClass("dim-label")
	}
	if st.LastClipError != "" && st.LastClipError != u.lastClipError {
		u.setError(st.LastClipError)
	}
	u.lastClipError = st.LastClipError
}

func (u *ui) applyClips(views []clip.ClipView, st clip.Status) {
	data, _ := json.Marshal(views)
	signature := string(data)
	changed := signature != u.clipsSignature
	if !changed {
		return
	}
	u.clipsSignature = signature
	u.clips = views
	if st.LastClipID != "" && st.LastClipID != u.lastClipID {
		u.selectedID = st.LastClipID
	}
	u.lastClipID = st.LastClipID

	found := u.findClip(u.selectedID)
	if found == nil {
		if len(views) > 0 {
			u.selectedID = views[0].ID
			found = &views[0]
		} else {
			u.selectedID = ""
			u.clearDetail()
			u.rebuildList()
			return
		}
	}
	u.rebuildList()
	u.selectVisibleRow()
	key := found.ID + "|" + found.ActiveFile
	if key != u.loadedKey {
		u.loadDetail(*found)
	} else {
		u.updateShareUI()
	}
}

func (u *ui) findClip(id string) *clip.ClipView {
	for i := range u.clips {
		if u.clips[i].ID == id {
			return &u.clips[i]
		}
	}
	return nil
}

func (u *ui) rebuildList() {
	filter := strings.ToLower(strings.TrimSpace(u.filter))
	u.visibleClips = make([]clip.ClipView, 0, len(u.clips))
	for _, view := range u.clips {
		if filter != "" {
			hay := strings.ToLower(view.Title + " " + view.Game + " " + strings.Join(view.Tags, " ") + " " + view.ID)
			if !strings.Contains(hay, filter) {
				continue
			}
		}
		u.visibleClips = append(u.visibleClips, view)
	}
	u.restoring = true
	u.list.RemoveAll()
	for _, view := range u.visibleClips {
		u.list.Append(&u.buildRow(view).Widget)
	}
	u.restoring = false
	u.selectVisibleRow()
}

func (u *ui) selectVisibleRow() {
	u.restoring = true
	defer func() { u.restoring = false }()
	for i, view := range u.visibleClips {
		if view.ID != u.selectedID {
			continue
		}
		row := u.list.GetRowAtIndex(int32(i))
		if row != nil {
			u.list.SelectRow(row)
		}
		return
	}
}

func (u *ui) buildRow(view clip.ClipView) *gtk.ListBoxRow {
	row := gtk.NewListBoxRow()
	box := gtk.NewBox(gtk.OrientationHorizontalValue, 8)
	box.SetMarginTop(6)
	box.SetMarginBottom(6)
	box.SetMarginStart(6)
	box.SetMarginEnd(6)
	if view.ThumbPath != "" {
		img := gtk.NewImageFromFile(view.ThumbPath)
		img.SetPixelSize(64)
		box.Append(&img.Widget)
	} else {
		img := gtk.NewImageFromIconName("video-x-generic-symbolic")
		img.SetPixelSize(32)
		box.Append(&img.Widget)
	}
	text := gtk.NewBox(gtk.OrientationVerticalValue, 2)
	text.SetHexpand(true)
	title := gtk.NewLabel(displayTitle(view.ClipMeta))
	title.SetXalign(0)
	title.AddCssClass("heading")
	title.SetEllipsize(pango.EllipsizeEndValue)
	text.Append(&title.Widget)
	parts := []string{fmt.Sprintf("%.1fs", view.Duration)}
	if view.Game != "" {
		parts = append(parts, view.Game)
	}
	if _, ok := view.ActiveVersion(); ok && len(view.Versions) > 1 && view.ActiveFile != view.Versions[0].File {
		parts = append(parts, "trimmed")
	}
	if len(view.Tags) > 0 {
		parts = append(parts, "#"+strings.Join(view.Tags, " #"))
	}
	subLabel := gtk.NewLabel(strings.Join(parts, " · "))
	subLabel.SetXalign(0)
	subLabel.AddCssClass("caption")
	subLabel.AddCssClass("dim-label")
	subLabel.SetEllipsize(pango.EllipsizeEndValue)
	text.Append(&subLabel.Widget)
	box.Append(&text.Widget)
	row.SetChild(&box.Widget)
	return row
}

func displayTitle(meta clip.ClipMeta) string {
	if strings.TrimSpace(meta.Title) != "" {
		return meta.Title
	}
	if strings.TrimSpace(meta.Game) != "" {
		return meta.Game
	}
	return meta.ID
}

func (u *ui) setupMedia(path string) {
	if u.video == nil {
		u.video = gtk.NewVideo()
		u.video.SetHexpand(true)
		u.video.SetVexpand(true)
		u.video.SetAutoplay(false)
		u.video.SetLoop(false)
		u.mediaSlot.Append(&u.video.Widget)
	}
	if u.mediaKey != path {
		u.video.SetFilename(path)
		u.video.SetLoop(false)
		u.mediaKey = path
	}
	u.video.SetVisible(true)
}

func (u *ui) releaseMedia() {
	if u.video != nil {
		if stream := u.video.GetMediaStream(); stream != nil {
			stream.Pause()
		}
		u.video.SetVisible(false)
	}
	u.mediaKey = ""
}

func (u *ui) loadDetail(view clip.ClipView) {
	u.selectedID = view.ID
	u.loadedKey = view.ID + "|" + view.ActiveFile
	u.setDetailEnabled(true)
	u.titleLabel.SetLabel(displayTitle(view.ClipMeta))
	meta := fmt.Sprintf("%.1fs", view.Duration)
	if view.Width > 0 && view.Height > 0 {
		meta += fmt.Sprintf(" · %dx%d", view.Width, view.Height)
	}
	if view.Game != "" {
		meta += " · " + view.Game
	}
	if len(view.Tracks) > 0 {
		meta += " · tracks: " + strings.Join(view.Tracks, ", ")
	}
	u.metaLabel.SetLabel(meta)
	u.titleRow.SetText(view.Title)
	u.gameRow.SetText(view.Game)
	u.tagsRow.SetText(strings.Join(view.Tags, ", "))
	u.resetTrim(view.Duration)
	u.versionChoices = append([]clip.VersionInfo(nil), view.Versions...)
	labels := make([]string, 0, len(u.versionChoices))
	selectedVersion := uint32(0)
	for i, v := range u.versionChoices {
		label := "Original"
		if i > 0 {
			label = fmt.Sprintf("Trim %d", i)
		}
		if v.Kind != "" && v.Kind != "original" && i == 0 {
			label = v.Kind
		}
		labels = append(labels, label)
		if v.File == view.ActiveFile {
			selectedVersion = uint32(i)
		}
	}
	if len(labels) == 0 {
		labels = []string{"Original"}
	}
	model := gtk.NewStringList(labels)
	u.versionDrop.SetModel(model)
	model.Unref()
	u.versionDrop.SetSelected(selectedVersion)
	showVersions := len(u.versionChoices) > 1
	u.versionDrop.SetVisible(showVersions)
	u.restoreButton.SetVisible(showVersions)
	u.setupMedia(view.ActivePath)
	u.updateShareUI()
}

func (u *ui) clearDetail() {
	u.releaseMedia()
	u.loadedKey = ""
	u.titleLabel.SetLabel("No clips yet")
	u.metaLabel.SetLabel("Press F9 while playing a game to save the last 30 seconds.")
	u.titleRow.SetText("")
	u.gameRow.SetText("")
	u.tagsRow.SetText("")
	u.resetTrim(0)
	u.versionChoices = nil
	u.versionDrop.SetVisible(false)
	u.restoreButton.SetVisible(false)
	u.shareStatus.SetLabel("Not shared yet")
	u.shareLink.SetText("")
	u.setDetailEnabled(false)
}

func (u *ui) selectedClip() *clip.ClipView {
	return u.findClip(u.selectedID)
}

func (u *ui) selectedPreset() string {
	if u.shareDrop == nil {
		return "good"
	}
	idx := int(u.shareDrop.GetSelected())
	if idx < 0 || idx >= len(clip.SharePresets) {
		return "good"
	}
	return clip.SharePresets[idx].ID
}

func (u *ui) updateShareUI() {
	view := u.selectedClip()
	if view == nil {
		return
	}
	preset := u.selectedPreset()
	rec, ok := view.Shares[preset]
	if !ok || rec.Status == "" {
		u.shareStatus.SetLabel("Not shared yet")
		u.shareLink.SetText("")
		u.copyButton.SetSensitive(false)
		return
	}
	switch rec.Status {
	case "encoding":
		u.shareStatus.SetLabel("Encoding share copy...")
	case "uploading":
		u.shareStatus.SetLabel("Uploading...")
	case "error":
		u.shareStatus.SetLabel("Share failed: " + rec.Error)
	case "done":
		u.shareStatus.SetLabel("Shared: " + rec.URL)
	default:
		u.shareStatus.SetLabel(rec.Status)
	}
	u.shareLink.SetText(rec.URL)
	u.copyButton.SetSensitive(rec.URL != "")
}

func (u *ui) saveMetadata() {
	view := u.selectedClip()
	if view == nil {
		return
	}
	id := view.ID
	title := u.titleRow.GetText()
	game := u.gameRow.GetText()
	tags := u.tagsRow.GetText()
	go func() {
		updated, err := u.client.UpdateClip(id, title, game, tags)
		u.idle(func() {
			if err != nil {
				u.setError("Save details: " + err.Error())
				return
			}
			u.setMessage("Details saved")
			u.selectedID = updated.ID
			u.loadDetail(updated)
			u.tick()
		})
	}()
}

func (u *ui) trimClip() {
	view := u.selectedClip()
	if view == nil {
		return
	}
	start, end, err := u.readTrimFields()
	if err != nil {
		u.setError("Trim: " + err.Error())
		return
	}
	id := view.ID
	u.trimButton.SetSensitive(false)
	u.setMessage("Trimming clip...")
	go func() {
		updated, err := u.client.TrimClip(id, start, end)
		u.idle(func() {
			u.trimButton.SetSensitive(true)
			if err != nil {
				u.setError("Trim failed: " + err.Error())
				return
			}
			u.setMessage("Trimmed clip created")
			u.selectedID = updated.ID
			u.loadDetail(updated)
			u.tick()
		})
	}()
}

func (u *ui) restoreVersion() {
	view := u.selectedClip()
	if view == nil || len(u.versionChoices) == 0 {
		return
	}
	idx := int(u.versionDrop.GetSelected())
	if idx < 0 || idx >= len(u.versionChoices) {
		return
	}
	file := u.versionChoices[idx].File
	id := view.ID
	u.restoreButton.SetSensitive(false)
	go func() {
		updated, err := u.client.RestoreClipVersion(id, file)
		u.idle(func() {
			u.restoreButton.SetSensitive(true)
			if err != nil {
				u.setError("Restore version: " + err.Error())
				return
			}
			u.setMessage("Version restored")
			u.selectedID = updated.ID
			u.loadDetail(updated)
			u.tick()
		})
	}()
}

func (u *ui) shareClip() {
	view := u.selectedClip()
	if view == nil {
		return
	}
	preset := u.selectedPreset()
	id := view.ID
	u.setMessage("Preparing share copy...")
	go func() {
		err := u.client.ShareClip(id, preset)
		u.idle(func() {
			if err != nil {
				u.setError("Share: " + err.Error())
				return
			}
			u.setMessage("Sharing clip...")
			u.tick()
		})
	}()
}

func (u *ui) copyShareLink() {
	link := u.shareLink.GetText()
	if link == "" {
		return
	}
	display := gdk.DisplayGetDefault()
	if display != nil {
		display.GetClipboard().SetText(link)
		u.setMessage("Share link copied")
	}
}

func (u *ui) revealClip() {
	if u.selectedID == "" {
		return
	}
	id := u.selectedID
	go func() {
		if err := u.client.RevealClip(id); err != nil {
			u.idle(func() { u.setError("Open folder: " + err.Error()) })
		}
	}()
}

func (u *ui) confirmDelete() {
	view := u.selectedClip()
	if view == nil {
		return
	}
	id := view.ID
	dialog := adw.NewMessageDialog(&u.win.Window,
		"Delete clip?",
		"This removes the clip, all its versions and local share copies. This cannot be undone.")
	dialog.AddResponse("cancel", "Cancel")
	dialog.AddResponse("delete", "Delete")
	dialog.SetResponseAppearance("delete", adw.ResponseDestructiveValue)
	dialog.SetDefaultResponse("cancel")
	dialog.SetCloseResponse("cancel")
	dialog.SetModal(true)
	dialog.SetTransientFor(&u.win.Window)
	var onResponse func(adw.MessageDialog, string)
	onResponse = func(_ adw.MessageDialog, response string) {
		dialog.Close()
		if response != "delete" {
			return
		}
		go func() {
			err := u.client.DeleteClip(id)
			u.idle(func() {
				if err != nil {
					u.setError("Delete: " + err.Error())
					return
				}
				u.selectedID = ""
				u.loadedKey = ""
				u.releaseMedia()
				u.setMessage("Clip deleted")
				u.clipsSignature = ""
				u.tick()
			})
		}()
	}
	dialog.ConnectResponse(&onResponse)
	u.keep = append(u.keep, &onResponse, dialog)
	dialog.Present()
}

func (u *ui) setMessage(msg string) {
	if u.messageLabel == nil {
		return
	}
	u.messageLabel.RemoveCssClass("error")
	u.messageLabel.AddCssClass("dim-label")
	u.messageLabel.SetLabel(msg)
}

func (u *ui) setError(msg string) {
	log.Printf("clip ui: %s", msg)
	if u.messageLabel == nil {
		return
	}
	u.messageLabel.RemoveCssClass("dim-label")
	u.messageLabel.AddCssClass("error")
	u.messageLabel.SetLabel(msg)
}
