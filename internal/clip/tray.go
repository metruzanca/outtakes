package clip

import (
	"fmt"
	"sync"

	"github.com/godbus/dbus/v5"
	"github.com/godbus/dbus/v5/prop"
)

const (
	sniInterface  = "org.kde.StatusNotifierItem"
	sniPath       = dbus.ObjectPath("/StatusNotifierItem")
	menuInterface = "com.canonical.dbusmenu"
	menuPath      = dbus.ObjectPath("/MenuBar")

	watcherBus  = "org.kde.StatusNotifierWatcher"
	watcherPath = dbus.ObjectPath("/StatusNotifierWatcher")
)

const (
	idleIconName         = "io.github.metruzanca.Clip-white"
	idleSymbolicIconName = "io.github.metruzanca.Clip-symbolic"
	recordingIconName    = "io.github.metruzanca.Clip-recording"
)

// tray is a StatusNotifierItem backed by a DBusMenu. GNOME Shell shows it in
// the top bar through the AppIndicator extension.
type tray struct {
	conn    *dbus.Conn
	busName string
	onShow  func()
	onSave  func()
	onQuit  func()

	mu       sync.Mutex
	healthy  bool
	saving   bool
	detail   string
	props    *prop.Properties
	revision uint32
}

type sniItem struct{ tray *tray }
type dbusMenu struct{ tray *tray }

type iconPixmap struct {
	Width  int32
	Height int32
	Data   []byte
}

type toolTip struct {
	IconName   string
	IconPixmap []iconPixmap
	Title      string
	Subtitle   string
}

type menuLayout struct {
	ID         int32
	Properties map[string]dbus.Variant
	Children   []dbus.Variant
}

type groupProperties struct {
	ID         int32
	Properties map[string]dbus.Variant
}

type menuEvent struct {
	ID        int32
	EventID   string
	Data      dbus.Variant
	Timestamp uint32
}

func startTray(onShow, onSave, onQuit func()) (*tray, error) {
	conn, err := dbus.ConnectSessionBus()
	if err != nil {
		return nil, fmt.Errorf("connect to session bus: %w", err)
	}
	names := conn.Names()
	if len(names) == 0 {
		conn.Close()
		return nil, fmt.Errorf("session bus did not report a unique name")
	}
	t := &tray{
		conn:    conn,
		busName: names[0],
		onShow:  onShow,
		onSave:  onSave,
		onQuit:  onQuit,
		healthy: true,
		detail:  "Recording (buffer ready)",
	}
	if err := t.export(); err != nil {
		conn.Close()
		return nil, err
	}
	watcher := conn.Object(watcherBus, watcherPath)
	if err := watcher.Call("org.kde.StatusNotifierWatcher.RegisterStatusNotifierItem", 0, t.busName).Err; err != nil {
		conn.Close()
		return nil, fmt.Errorf("register with StatusNotifierWatcher: %w", err)
	}
	return t, nil
}

func (t *tray) export() error {
	if err := t.conn.Export(&sniItem{tray: t}, sniPath, sniInterface); err != nil {
		return fmt.Errorf("export status notifier item: %w", err)
	}
	if err := t.conn.Export(&dbusMenu{tray: t}, menuPath, menuInterface); err != nil {
		return fmt.Errorf("export menu: %w", err)
	}
	icon := recordingIconName
	itemProps := prop.Map{
		sniInterface: {
			"Category":            {Value: "ApplicationStatus"},
			"Id":                  {Value: "clip"},
			"Title":               {Value: "Clip"},
			"Status":              {Value: "Active"},
			"WindowId":            {Value: int32(0)},
			"IconName":            {Value: icon, Writable: true, Emit: prop.EmitTrue},
			"IconPixmap":          {Value: []iconPixmap{}, Writable: true, Emit: prop.EmitTrue},
			"OverlayIconName":     {Value: ""},
			"OverlayIconPixmap":   {Value: []iconPixmap{}},
			"AttentionIconName":   {Value: ""},
			"AttentionIconPixmap": {Value: []iconPixmap{}},
			"AttentionMovieName":  {Value: ""},
			"ToolTip": {Value: toolTip{
				IconName: icon,
				Title:    "Clip",
				Subtitle: t.detail,
			}, Writable: true, Emit: prop.EmitTrue},
			"ItemIsMenu": {Value: false},
			"Menu":       {Value: menuPath},
		},
	}
	props, err := prop.Export(t.conn, sniPath, itemProps)
	if err != nil {
		return fmt.Errorf("export item properties: %w", err)
	}
	t.props = props
	t.revision = 1

	menuProps := prop.Map{
		menuInterface: {
			"Version":       {Value: uint32(3)},
			"TextDirection": {Value: "ltr"},
			"Status":        {Value: "normal"},
			"IconThemePath": {Value: []string{}},
		},
	}
	if _, err := prop.Export(t.conn, menuPath, menuProps); err != nil {
		return fmt.Errorf("export menu properties: %w", err)
	}
	return nil
}

func (t *tray) Close() {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.conn != nil {
		t.conn.Close()
		t.conn = nil
	}
}

func (x *sniItem) Activate(_ int32, _ int32) *dbus.Error {
	x.tray.onShow()
	return nil
}

func (x *sniItem) SecondaryActivate(_ int32, _ int32) *dbus.Error { return nil }
func (x *sniItem) ContextMenu(_ int32, _ int32) *dbus.Error       { return nil }
func (x *sniItem) Scroll(_ int32, _ string) *dbus.Error           { return nil }
func (x *sniItem) ProvideXdgActivationToken(_ string) *dbus.Error { return nil }

func (x *dbusMenu) GetLayout(parentID int32, _ int32, _ []string) (uint32, menuLayout, *dbus.Error) {
	x.tray.mu.Lock()
	rev := x.tray.revision
	x.tray.mu.Unlock()
	return rev, x.tray.layout(parentID), nil
}

func (x *dbusMenu) GetGroupProperties(ids []int32, _ []string) ([]groupProperties, *dbus.Error) {
	out := make([]groupProperties, 0, len(ids))
	for _, id := range ids {
		l := x.tray.layout(id)
		out = append(out, groupProperties{ID: l.ID, Properties: l.Properties})
	}
	return out, nil
}

func (x *dbusMenu) Event(id int32, eventID string, _ dbus.Variant, _ uint32) *dbus.Error {
	if eventID == "clicked" {
		x.tray.clicked(id)
	}
	return nil
}

func (x *dbusMenu) EventGroup(events []menuEvent) ([]int32, *dbus.Error) {
	for _, e := range events {
		if e.EventID == "clicked" {
			x.tray.clicked(e.ID)
		}
	}
	return []int32{}, nil
}

func (x *dbusMenu) AboutToShow(_ int32) (bool, *dbus.Error) { return false, nil }
func (x *dbusMenu) AboutToShowGroup(_ []int32) ([]int32, []int32, *dbus.Error) {
	return []int32{}, []int32{}, nil
}

// setState updates the tray icon, tooltip and menu from recorder state.
func (t *tray) setState(healthy, saving bool, detail string) {
	t.mu.Lock()
	if t.healthy == healthy && t.saving == saving && t.detail == detail {
		t.mu.Unlock()
		return
	}
	stateChanged := t.healthy != healthy || t.saving != saving
	t.healthy = healthy
	t.saving = saving
	t.detail = detail
	t.revision++
	rev := t.revision
	props := t.props
	conn := t.conn
	t.mu.Unlock()

	icon := recordingIconName
	if !healthy || saving {
		icon = idleIconName
	}
	if props != nil && stateChanged {
		_ = props.Set(sniInterface, "IconName", dbus.MakeVariant(icon))
		_ = props.Set(sniInterface, "IconPixmap", dbus.MakeVariant([]iconPixmap{}))
	}
	if props != nil {
		_ = props.Set(sniInterface, "ToolTip", dbus.MakeVariant(toolTip{
			IconName:   icon,
			IconPixmap: []iconPixmap{},
			Title:      "Clip",
			Subtitle:   detail,
		}))
	}
	if conn != nil {
		if stateChanged {
			_ = conn.Emit(sniPath, sniInterface+".NewIcon", icon, []iconPixmap{})
		}
		_ = conn.Emit(sniPath, sniInterface+".NewToolTip")
		_ = conn.Emit(menuPath, menuInterface+".LayoutUpdated", rev, int32(0))
	}
}

func (t *tray) clicked(id int32) {
	switch id {
	case 1:
		t.onShow()
	case 4:
		t.onSave()
	case 3:
		t.onQuit()
	}
}

func (t *tray) layout(id int32) menuLayout {
	item := func(id int32, label string, enabled bool) menuLayout {
		return menuLayout{ID: id, Properties: map[string]dbus.Variant{
			"label":   dbus.MakeVariant(label),
			"enabled": dbus.MakeVariant(enabled),
			"visible": dbus.MakeVariant(true),
		}}
	}
	t.mu.Lock()
	healthy := t.healthy
	saving := t.saving
	detail := t.detail
	t.mu.Unlock()

	switch id {
	case 0:
		children := []dbus.Variant{
			dbus.MakeVariant(item(1, "Open Clip", true)),
			dbus.MakeVariant(item(4, "Save clip now", !saving)),
			dbus.MakeVariant(item(5, detail, false)),
			dbus.MakeVariant(menuLayout{ID: 2, Properties: map[string]dbus.Variant{
				"type":    dbus.MakeVariant("separator"),
				"visible": dbus.MakeVariant(true),
			}}),
			dbus.MakeVariant(item(3, "Quit", true)),
		}
		return menuLayout{
			ID:         0,
			Properties: map[string]dbus.Variant{"children-display": dbus.MakeVariant("submenu")},
			Children:   children,
		}
	case 1:
		return item(1, "Open Clip", true)
	case 3:
		return item(3, "Quit", true)
	case 4:
		return item(4, "Save clip now", !saving)
	case 5:
		_ = healthy
		return item(5, detail, false)
	case 2:
		return menuLayout{ID: 2, Properties: map[string]dbus.Variant{
			"type": dbus.MakeVariant("separator"), "visible": dbus.MakeVariant(true),
		}}
	default:
		return menuLayout{ID: id, Properties: map[string]dbus.Variant{}}
	}
}
