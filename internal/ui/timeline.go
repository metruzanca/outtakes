package ui

import (
	"fmt"
	"math"

	"codeberg.org/puregotk/puregotk/v4/gdk"
	"codeberg.org/puregotk/puregotk/v4/gtk"

	"github.com/metruzanca/clip/internal/clip"
)

const (
	timelineInset    = 12.0
	timelineHeight   = 56.0
	timelineCenterY  = 27.0
	trimTrackHeight  = 8.0
	trimHandleWidth  = 12.0
	trimHandleHeight = 30.0
)

const appCSS = `
.trim-track {
  background-color: alpha(currentColor, 0.18);
  border-radius: 4px;
}
.trim-region {
  background-color: @accent_bg_color;
  border-radius: 4px;
}
.trim-handle {
  background-color: @accent_bg_color;
  border: 2px solid #ffffff;
  border-radius: 6px;
  box-shadow: 0 1px 4px alpha(black, 0.35);
}
.trim-handle.dragging {
  background-color: shade(@accent_bg_color, 1.25);
}
.trim-playhead {
  background-color: #ffffff;
  border-radius: 1px;
  box-shadow: 0 0 3px alpha(black, 0.65);
}
.trim-summary {
  font-weight: 600;
}
`

func (u *ui) installCSS() {
	provider := gtk.NewCssProvider()
	provider.LoadFromData(appCSS, len(appCSS))
	display := gdk.DisplayGetDefault()
	if display != nil {
		gtk.StyleContextAddProviderForDisplay(display, provider, uint32(gtk.STYLE_PROVIDER_PRIORITY_APPLICATION))
	}
}

func (u *ui) buildTrimTimeline() *gtk.Widget {
	u.trimTimeline = gtk.NewFixed()
	u.trimTimeline.SetHexpand(true)
	u.trimTimeline.SetSizeRequest(-1, int32(timelineHeight))

	u.trimTrack = gtk.NewBox(gtk.OrientationHorizontalValue, 0)
	u.trimTrack.AddCssClass("trim-track")
	u.trimTrack.SetSizeRequest(10, int32(trimTrackHeight))
	u.trimTimeline.Put(&u.trimTrack.Widget, timelineInset, timelineCenterY-trimTrackHeight/2)

	u.trimRegion = gtk.NewBox(gtk.OrientationHorizontalValue, 0)
	u.trimRegion.AddCssClass("trim-region")
	u.trimRegion.SetSizeRequest(10, int32(trimTrackHeight))
	u.trimTimeline.Put(&u.trimRegion.Widget, timelineInset, timelineCenterY-trimTrackHeight/2)

	u.trimPlayhead = gtk.NewBox(gtk.OrientationVerticalValue, 0)
	u.trimPlayhead.AddCssClass("trim-playhead")
	u.trimPlayhead.SetSizeRequest(2, 38)
	u.trimTimeline.Put(&u.trimPlayhead.Widget, timelineInset-1, timelineCenterY-19)

	u.trimStartHandle = gtk.NewBox(gtk.OrientationVerticalValue, 0)
	u.trimStartHandle.AddCssClass("trim-handle")
	u.trimStartHandle.SetSizeRequest(int32(trimHandleWidth), int32(trimHandleHeight))
	u.trimStartHandle.SetCursorFromName("ew-resize")
	u.trimTimeline.Put(&u.trimStartHandle.Widget, timelineInset-trimHandleWidth/2, timelineCenterY-trimHandleHeight/2)

	u.trimEndHandle = gtk.NewBox(gtk.OrientationVerticalValue, 0)
	u.trimEndHandle.AddCssClass("trim-handle")
	u.trimEndHandle.SetSizeRequest(int32(trimHandleWidth), int32(trimHandleHeight))
	u.trimEndHandle.SetCursorFromName("ew-resize")
	u.trimTimeline.Put(&u.trimEndHandle.Widget, timelineInset-trimHandleWidth/2, timelineCenterY-trimHandleHeight/2)

	u.attachHandleDrag(u.trimStartHandle, 1)
	u.attachHandleDrag(u.trimEndHandle, 2)

	click := gtk.NewGestureClick()
	click.SetButton(1)
	var onPressed func(gtk.GestureClick, int32, float64, float64)
	onPressed = func(_ gtk.GestureClick, _ int32, x, _ float64) {
		u.timelineClicked(x)
	}
	u.keep = append(u.keep, &onPressed)
	click.ConnectPressed(&onPressed)
	u.trimTimeline.AddController(&click.EventController)

	u.trimTimeline.SetVisible(false)
	return &u.trimTimeline.Widget
}

func (u *ui) attachHandleDrag(handle *gtk.Box, which int) {
	drag := gtk.NewGestureDrag()
	drag.SetButton(1)

	var onBegin func(gtk.GestureDrag, float64, float64)
	onBegin = func(_ gtk.GestureDrag, _, _ float64) {
		if u.trimDuration < clip.MinTrimSeconds {
			return
		}
		u.trimDragging = which
		if which == 1 {
			u.trimDragOrigin = u.trimStart
			u.trimStartHandle.AddCssClass("dragging")
		} else {
			u.trimDragOrigin = u.trimEnd
			u.trimEndHandle.AddCssClass("dragging")
		}
		u.trimDragWidth = float64(u.trimTimeline.GetWidth()) - 2*timelineInset
	}
	var onUpdate func(gtk.GestureDrag, float64, float64)
	onUpdate = func(_ gtk.GestureDrag, offsetX, _ float64) {
		if u.trimDragging != which || u.trimDragWidth <= 0 || u.trimDuration < clip.MinTrimSeconds {
			return
		}
		value := u.trimDragOrigin + offsetX/u.trimDragWidth*u.trimDuration
		u.setTrimHandle(which, value)
	}
	var onEnd func(gtk.GestureDrag, float64, float64)
	onEnd = func(_ gtk.GestureDrag, offsetX, _ float64) {
		if u.trimDragging != which {
			return
		}
		if u.trimDragWidth > 0 && u.trimDuration >= clip.MinTrimSeconds {
			value := u.trimDragOrigin + offsetX/u.trimDragWidth*u.trimDuration
			u.setTrimHandle(which, value)
		}
		u.trimDragging = 0
		u.trimStartHandle.RemoveCssClass("dragging")
		u.trimEndHandle.RemoveCssClass("dragging")
		if which == 1 {
			u.seekVideo(u.trimStart)
		} else {
			u.seekVideo(u.trimEnd)
		}
	}
	u.keep = append(u.keep, &onBegin, &onUpdate, &onEnd)
	drag.ConnectDragBegin(&onBegin)
	drag.ConnectDragUpdate(&onUpdate)
	drag.ConnectDragEnd(&onEnd)
	handle.AddController(&drag.EventController)
}

func (u *ui) resetTrim(duration float64) {
	u.trimSyncing = true
	if duration < 0 {
		duration = 0
	}
	u.trimDuration = duration
	u.trimStart = 0
	u.trimEnd = duration
	if duration > 0 {
		u.trimStartRow.SetText(clip.FormatTimestamp(0))
		u.trimEndRow.SetText(clip.FormatTimestamp(duration))
	} else {
		u.trimStartRow.SetText("")
		u.trimEndRow.SetText("")
	}
	u.trimSyncing = false
	u.trimButton.SetSensitive(duration >= clip.MinTrimSeconds)
	u.updateTrimSummary()
	u.syncTimeline()
}

func (u *ui) setTrimFields() {
	u.trimSyncing = true
	u.trimStartRow.SetText(clip.FormatTimestamp(u.trimStart))
	u.trimEndRow.SetText(clip.FormatTimestamp(u.trimEnd))
	u.trimSyncing = false
	u.updateTrimSummary()
}

func (u *ui) updateTrimSummary() {
	if u.trimSummary == nil {
		return
	}
	if u.trimDuration <= 0 {
		u.trimSummary.SetLabel("")
		return
	}
	u.trimSummary.SetLabel(fmt.Sprintf("Selected %s of %s",
		clip.FormatTimestamp(u.trimEnd-u.trimStart),
		clip.FormatTimestamp(u.trimDuration)))
}

func (u *ui) setTrimHandle(which int, value float64) {
	if which == 1 {
		u.trimStart = clip.ClampTrimStart(value, u.trimEnd, u.trimDuration)
	} else {
		u.trimEnd = clip.ClampTrimEnd(value, u.trimStart, u.trimDuration)
	}
	u.setTrimFields()
	u.syncTimeline()
}

func (u *ui) trimFieldsEdited() {
	if u.trimSyncing || u.trimDuration < clip.MinTrimSeconds {
		return
	}
	start, err1 := clip.ParseTimestamp(u.trimStartRow.GetText())
	end, err2 := clip.ParseTimestamp(u.trimEndRow.GetText())
	if err1 != nil || err2 != nil {
		return
	}
	start, end = clip.TrimRange(start, end, u.trimDuration)
	u.trimStart, u.trimEnd = start, end
	u.updateTrimSummary()
	u.syncTimeline()
}

func (u *ui) trimFieldsCommitted() {
	if u.trimDuration < clip.MinTrimSeconds {
		return
	}
	start, err1 := clip.ParseTimestamp(u.trimStartRow.GetText())
	end, err2 := clip.ParseTimestamp(u.trimEndRow.GetText())
	if err1 != nil || err2 != nil {
		u.setError("Timestamps must be seconds (12.5) or m:ss.s (0:12.5)")
		return
	}
	u.trimStart, u.trimEnd = clip.TrimRange(start, end, u.trimDuration)
	u.setTrimFields()
	u.syncTimeline()
	u.seekVideo(u.trimStart)
}

func (u *ui) readTrimFields() (float64, float64, error) {
	if u.trimDuration < clip.MinTrimSeconds {
		return 0, 0, fmt.Errorf("clip is too short to trim")
	}
	start, err1 := clip.ParseTimestamp(u.trimStartRow.GetText())
	if err1 != nil {
		return 0, 0, fmt.Errorf("start timestamp: %w", err1)
	}
	end, err2 := clip.ParseTimestamp(u.trimEndRow.GetText())
	if err2 != nil {
		return 0, 0, fmt.Errorf("end timestamp: %w", err2)
	}
	start, end = clip.TrimRange(start, end, u.trimDuration)
	if end-start < clip.MinTrimSeconds-1e-6 {
		return 0, 0, fmt.Errorf("trimmed clip must be at least %.1f seconds", clip.MinTrimSeconds)
	}
	u.trimStart, u.trimEnd = start, end
	u.setTrimFields()
	u.syncTimeline()
	return start, end, nil
}

func (u *ui) timelineClicked(x float64) {
	if u.trimDuration < clip.MinTrimSeconds || u.trimTimeline == nil {
		return
	}
	width := float64(u.trimTimeline.GetWidth())
	usable := width - 2*timelineInset
	if usable <= 0 {
		return
	}
	frac := (x - timelineInset) / usable
	if frac < 0 {
		frac = 0
	}
	if frac > 1 {
		frac = 1
	}
	u.seekVideo(frac * u.trimDuration)
}

func (u *ui) seekVideo(seconds float64) {
	if u.video == nil {
		return
	}
	stream := u.video.GetMediaStream()
	if stream == nil {
		return
	}
	if seconds < 0 {
		seconds = 0
	}
	if u.trimDuration > 0 && seconds > u.trimDuration {
		seconds = u.trimDuration
	}
	stream.Seek(int64(seconds * 1e6))
	u.syncTimeline()
}

func (u *ui) syncTimeline() {
	if u.dead.Load() || u.trimTimeline == nil {
		return
	}
	if u.trimDuration < clip.MinTrimSeconds {
		u.trimTimeline.SetVisible(false)
		return
	}
	u.trimTimeline.SetVisible(true)
	width := float64(u.trimTimeline.GetWidth())
	usable := width - 2*timelineInset
	if usable <= 0 {
		return
	}
	start := clip.ClampTrimStart(u.trimStart, u.trimDuration, u.trimDuration)
	end := clip.ClampTrimEnd(u.trimEnd, start, u.trimDuration)
	startX := timelineInset + start/u.trimDuration*usable
	endX := timelineInset + end/u.trimDuration*usable
	trackY := timelineCenterY - trimTrackHeight/2
	trackW := int32(math.Round(usable))
	if u.trimLastTrackW != trackW {
		u.trimLastTrackW = trackW
		u.trimTrack.SetSizeRequest(trackW, int32(trimTrackHeight))
	}
	u.trimTimeline.Move(&u.trimTrack.Widget, timelineInset, trackY)
	regionW := endX - startX
	regionWInt := int32(math.Round(regionW))
	if regionWInt < 0 {
		regionWInt = 0
	}
	if u.trimLastRegionW != regionWInt {
		u.trimLastRegionW = regionWInt
		u.trimRegion.SetSizeRequest(regionWInt, int32(trimTrackHeight))
	}
	u.trimRegion.SetVisible(regionWInt > 0)
	u.trimTimeline.Move(&u.trimRegion.Widget, startX, trackY)
	u.trimTimeline.Move(&u.trimStartHandle.Widget, startX-trimHandleWidth/2, timelineCenterY-trimHandleHeight/2)
	u.trimTimeline.Move(&u.trimEndHandle.Widget, endX-trimHandleWidth/2, timelineCenterY-trimHandleHeight/2)

	pos := 0.0
	if u.video != nil {
		if stream := u.video.GetMediaStream(); stream != nil {
			pos = float64(stream.GetTimestamp()) / 1e6
		}
	}
	if pos < 0 || math.IsNaN(pos) {
		pos = 0
	}
	if pos > u.trimDuration {
		pos = u.trimDuration
	}
	playX := timelineInset + pos/u.trimDuration*usable - 1
	if math.Abs(playX-u.trimLastPlayX) > 0.25 {
		u.trimLastPlayX = playX
		u.trimTimeline.Move(&u.trimPlayhead.Widget, playX, timelineCenterY-19)
	}
	u.trimPlayhead.SetVisible(u.mediaKey != "")
}
