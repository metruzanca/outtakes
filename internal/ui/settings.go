package ui

import (
	"fmt"
	"strconv"
	"strings"

	"codeberg.org/puregotk/puregotk/v4/adw"
	"codeberg.org/puregotk/puregotk/v4/gtk"

	"github.com/metruzanca/clip/internal/clip"
)

func newEntryRow(title string) *adw.EntryRow {
	row := adw.NewEntryRow()
	row.SetTitle(title)
	row.SetShowApplyButton(false)
	return row
}

func newSwitchRow(title, subtitle string) *adw.SwitchRow {
	row := adw.NewSwitchRow()
	row.SetTitle(title)
	row.SetSubtitle(subtitle)
	return row
}

func (u *ui) buildSettingsPage() *adw.PreferencesPage {
	page := adw.NewPreferencesPage()

	general := adw.NewPreferencesGroup()
	general.SetTitle("General")
	u.autostartRow = newSwitchRow("Start at login", "Launch the tray daemon hidden when you log in.")
	general.Add(&u.autostartRow.Widget)
	u.soundRow = newSwitchRow("Clip saved sound", "Play a short chime when a clip finishes saving.")
	general.Add(&u.soundRow.Widget)
	u.volumeRow = newEntryRow("Chime volume (0 to 1)")
	general.Add(&u.volumeRow.Widget)
	page.Add(general)

	recording := adw.NewPreferencesGroup()
	recording.SetTitle("Recording")
	recording.SetDescription("gpu-screen-recorder records the full display continuously while Clip is running.")
	u.fpsRow = newEntryRow("Frame rate (fps)")
	recording.Add(&u.fpsRow.Widget)
	u.bufferRow = newEntryRow("Replay buffer (seconds)")
	recording.Add(&u.bufferRow.Widget)
	u.clipRow = newEntryRow("Clip length (seconds)")
	recording.Add(&u.clipRow.Widget)
	u.outputRow = newEntryRow("Clips folder")
	recording.Add(&u.outputRow.Widget)
	u.hotkeyRow = newEntryRow("Clip hotkey (F1 to F12, letters, Insert...)")
	recording.Add(&u.hotkeyRow.Widget)
	page.Add(recording)

	audio := adw.NewPreferencesGroup()
	audio.SetTitle("Audio tracks")
	u.audioGroup = audio
	u.micEnabledRow = newSwitchRow("Microphone track", "Capture the default input or a pinned device.")
	audio.Add(&u.micEnabledRow.Widget)
	u.micDeviceRow = adw.NewComboRow()
	u.micDeviceRow.SetTitle("Microphone device")
	audio.Add(&u.micDeviceRow.Widget)
	u.gameEnabledRow = newSwitchRow("Game track", "Capture all app audio except the exclusions below.")
	audio.Add(&u.gameEnabledRow.Widget)
	u.exclusionsRow = newEntryRow("Game track exclusions (comma separated app names)")
	audio.Add(&u.exclusionsRow.Widget)
	u.discordEnabledRow = newSwitchRow("Discord track", "Capture Discord as its own track.")
	audio.Add(&u.discordEnabledRow.Widget)
	u.discordAppRow = newEntryRow("Discord app name")
	audio.Add(&u.discordAppRow.Widget)
	u.extrasRow = newEntryRow("Extra app tracks (Name=app; Name2=app2)")
	audio.Add(&u.extrasRow.Widget)
	page.Add(audio)

	games := adw.NewPreferencesGroup()
	games.SetTitle("Games")
	games.SetDescription("Game list supplies clip tags. Custom format: Name | match1, match2; separate entries with semicolons.")
	u.customGamesRow = newEntryRow("Custom games")
	games.Add(&u.customGamesRow.Widget)
	page.Add(games)

	share := adw.NewPreferencesGroup()
	share.SetTitle("Share (S3-compatible)")
	share.SetDescription("Share copies upload with static credentials. The public base URL serves the bucket path, for example a reverse proxy or tunnel.")
	u.s3EndpointRow = newEntryRow("Endpoint URL")
	share.Add(&u.s3EndpointRow.Widget)
	u.s3RegionRow = newEntryRow("Region")
	share.Add(&u.s3RegionRow.Widget)
	u.s3BucketRow = newEntryRow("Bucket")
	share.Add(&u.s3BucketRow.Widget)
	u.s3PrefixRow = newEntryRow("Path prefix")
	share.Add(&u.s3PrefixRow.Widget)
	u.s3PublicRow = newEntryRow("Public base URL")
	share.Add(&u.s3PublicRow.Widget)
	u.s3AccessRow = newEntryRow("Access key")
	share.Add(&u.s3AccessRow.Widget)
	u.s3SecretRow = adw.NewPasswordEntryRow()
	u.s3SecretRow.SetTitle("Secret key")
	u.s3SecretRow.SetShowApplyButton(false)
	share.Add(&u.s3SecretRow.Widget)
	page.Add(share)

	saveGroup := adw.NewPreferencesGroup()
	saveBox := gtk.NewBox(gtk.OrientationVerticalValue, 8)
	saveBox.SetMarginTop(6)
	saveBox.SetMarginBottom(6)
	u.settingsMessage = gtk.NewLabel("")
	u.settingsMessage.SetXalign(0)
	u.settingsMessage.SetWrap(true)
	u.settingsMessage.AddCssClass("caption")
	u.settingsMessage.AddCssClass("dim-label")
	saveBox.Append(&u.settingsMessage.Widget)
	u.settingsSave = gtk.NewButtonWithLabel("Save settings")
	u.settingsSave.AddCssClass("suggested-action")
	u.settingsSave.SetHalign(gtk.AlignStartValue)
	var onSave func(gtk.Button)
	onSave = func(gtk.Button) { u.saveSettings() }
	u.keep = append(u.keep, &onSave)
	u.settingsSave.ConnectClicked(&onSave)
	saveBox.Append(&u.settingsSave.Widget)
	saveGroup.Add(&saveBox.Widget)
	page.Add(saveGroup)

	return page
}

func (u *ui) refreshSettings() {
	if u.settingsPage == nil {
		return
	}
	view, err := u.client.Settings()
	if err != nil {
		u.setSettingsError("Could not read settings: " + err.Error())
		return
	}
	u.applySettings(view)
}

func (u *ui) applySettings(view clip.SettingsView) {
	u.syncingSettings = true
	defer func() { u.syncingSettings = false }()
	u.currentConfig = view.Config
	cfg := view.Config
	u.fpsRow.SetText(strconv.Itoa(cfg.Recording.FPS))
	u.bufferRow.SetText(strconv.Itoa(cfg.Recording.BufferSeconds))
	u.clipRow.SetText(strconv.Itoa(cfg.Recording.ClipSeconds))
	u.outputRow.SetText(cfg.Output.Directory)
	u.hotkeyRow.SetText(cfg.Hotkey.Key)
	u.autostartRow.SetActive(cfg.Autostart)
	u.soundRow.SetActive(cfg.Sound.Enabled)
	u.volumeRow.SetText(strconv.FormatFloat(cfg.Sound.Volume, 'f', 2, 64))
	u.micEnabledRow.SetActive(cfg.Audio.MicEnabled)
	u.gameEnabledRow.SetActive(cfg.Audio.GameEnabled)
	u.exclusionsRow.SetText(strings.Join(cfg.Audio.Exclusions, ", "))
	u.discordEnabledRow.SetActive(cfg.Audio.DiscordEnabled)
	u.discordAppRow.SetText(cfg.Audio.DiscordApp)
	u.extrasRow.SetText(clip.FormatExtraTracksInline(cfg.Audio.ExtraTracks))
	u.customGamesRow.SetText(clip.FormatCustomGamesInline(cfg.Games.Custom))

	u.settingsDevices = append([]clip.AudioDevice(nil), view.AudioDevices...)
	labels := []string{"Default input"}
	for _, d := range u.settingsDevices {
		label := d.Description
		if strings.TrimSpace(label) == "" {
			label = d.Name
		}
		labels = append(labels, label)
	}
	model := gtk.NewStringList(labels)
	u.micDeviceRow.SetModel(model)
	model.Unref()
	selected := uint32(0)
	for i, d := range u.settingsDevices {
		if d.Name == cfg.Audio.MicDevice {
			selected = uint32(i + 1)
			break
		}
	}
	u.micDeviceRow.SetSelected(selected)
	u.micDeviceRow.SetSubtitle("Default follows the system input")

	desc := "App audio tracks come from PipeWire. Active app streams: "
	if len(view.AppStreams) > 0 {
		desc += strings.Join(view.AppStreams, ", ")
	} else {
		desc += "none right now"
	}
	u.audioGroup.SetDescription(desc)

	u.s3EndpointRow.SetText(cfg.Share.S3.Endpoint)
	u.s3RegionRow.SetText(cfg.Share.S3.Region)
	u.s3BucketRow.SetText(cfg.Share.S3.Bucket)
	u.s3PrefixRow.SetText(cfg.Share.S3.Prefix)
	u.s3PublicRow.SetText(cfg.Share.S3.PublicBaseURL)
	u.s3AccessRow.SetText(view.S3AccessKey)
	u.s3SecretRow.SetText(view.S3SecretKey)
	u.setSettingsMessage("")
}

func (u *ui) saveSettings() {
	if u.syncingSettings {
		return
	}
	cfg := u.currentConfig
	fps, err := parseFieldInt(u.fpsRow.GetText(), "frame rate")
	if err != nil {
		u.setSettingsError(err.Error())
		return
	}
	buffer, err := parseFieldInt(u.bufferRow.GetText(), "replay buffer")
	if err != nil {
		u.setSettingsError(err.Error())
		return
	}
	clipSeconds, err := parseFieldInt(u.clipRow.GetText(), "clip length")
	if err != nil {
		u.setSettingsError(err.Error())
		return
	}
	volume, err := strconv.ParseFloat(strings.TrimSpace(u.volumeRow.GetText()), 64)
	if err != nil {
		u.setSettingsError("Chime volume must be a number between 0 and 1")
		return
	}
	extras, err := clip.ParseExtraTracksInline(u.extrasRow.GetText())
	if err != nil {
		u.setSettingsError(err.Error())
		return
	}
	customGames, err := clip.ParseCustomGamesInline(u.customGamesRow.GetText())
	if err != nil {
		u.setSettingsError("Custom games: " + err.Error())
		return
	}
	cfg.Recording.FPS = fps
	cfg.Recording.BufferSeconds = buffer
	cfg.Recording.ClipSeconds = clipSeconds
	cfg.Output.Directory = strings.TrimSpace(u.outputRow.GetText())
	cfg.Hotkey.Key = strings.TrimSpace(u.hotkeyRow.GetText())
	cfg.Autostart = u.autostartRow.GetActive()
	cfg.Sound.Enabled = u.soundRow.GetActive()
	cfg.Sound.Volume = volume
	cfg.Audio.MicEnabled = u.micEnabledRow.GetActive()
	if idx := int(u.micDeviceRow.GetSelected()); idx > 0 && idx <= len(u.settingsDevices) {
		cfg.Audio.MicDevice = u.settingsDevices[idx-1].Name
	} else if idx == 0 {
		cfg.Audio.MicDevice = ""
	}
	cfg.Audio.GameEnabled = u.gameEnabledRow.GetActive()
	var exclusions []string
	for _, part := range strings.Split(u.exclusionsRow.GetText(), ",") {
		if part = strings.TrimSpace(part); part != "" {
			exclusions = append(exclusions, part)
		}
	}
	cfg.Audio.Exclusions = exclusions
	cfg.Audio.DiscordEnabled = u.discordEnabledRow.GetActive()
	cfg.Audio.DiscordApp = strings.TrimSpace(u.discordAppRow.GetText())
	cfg.Audio.ExtraTracks = extras
	cfg.Games.Custom = customGames
	cfg.Share.S3.Endpoint = strings.TrimSpace(u.s3EndpointRow.GetText())
	cfg.Share.S3.Region = strings.TrimSpace(u.s3RegionRow.GetText())
	cfg.Share.S3.Bucket = strings.TrimSpace(u.s3BucketRow.GetText())
	cfg.Share.S3.Prefix = strings.TrimSpace(u.s3PrefixRow.GetText())
	cfg.Share.S3.PublicBaseURL = strings.TrimSpace(u.s3PublicRow.GetText())
	access := u.s3AccessRow.GetText()
	secret := u.s3SecretRow.GetText()

	update := clip.SettingsUpdate{
		Config:      cfg,
		S3AccessKey: &access,
		S3SecretKey: &secret,
	}
	u.settingsSave.SetSensitive(false)
	u.setSettingsMessage("Saving settings...")
	go func() {
		err := u.client.SetSettings(update)
		u.idle(func() {
			u.settingsSave.SetSensitive(true)
			if err != nil {
				u.setSettingsError("Save settings: " + err.Error())
				return
			}
			u.setSettingsMessage("Settings saved")
			u.currentConfig = cfg
			u.clipsSignature = ""
			u.refreshSettings()
			u.tick()
		})
	}()
}

func parseFieldInt(text, name string) (int, error) {
	v, err := strconv.Atoi(strings.TrimSpace(text))
	if err != nil {
		return 0, fmt.Errorf("%s must be a whole number", name)
	}
	return v, nil
}

func (u *ui) setSettingsMessage(msg string) {
	if u.settingsMessage == nil {
		return
	}
	u.settingsMessage.RemoveCssClass("error")
	u.settingsMessage.AddCssClass("dim-label")
	u.settingsMessage.SetLabel(msg)
}

func (u *ui) setSettingsError(msg string) {
	if u.settingsMessage == nil {
		return
	}
	u.settingsMessage.RemoveCssClass("dim-label")
	u.settingsMessage.AddCssClass("error")
	u.settingsMessage.SetLabel(msg)
}
