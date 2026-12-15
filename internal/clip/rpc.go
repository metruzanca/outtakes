package clip

import (
	"encoding/json"
	"fmt"

	"github.com/godbus/dbus/v5"
)

type rpcServer struct {
	d    *Daemon
	stop func()
}

func dbusErr(err error) *dbus.Error {
	if err == nil {
		return nil
	}
	return dbus.MakeFailedError(err)
}

func (s *rpcServer) Status() (string, *dbus.Error) {
	data, err := json.Marshal(s.d.Status())
	if err != nil {
		return "", dbusErr(err)
	}
	return string(data), nil
}

func (s *rpcServer) ListClips() (string, *dbus.Error) {
	views, err := s.d.ListClips()
	if err != nil {
		return "", dbusErr(err)
	}
	data, err := json.Marshal(views)
	if err != nil {
		return "", dbusErr(err)
	}
	return string(data), nil
}

func (s *rpcServer) SaveClip() *dbus.Error {
	s.d.TriggerClip()
	return nil
}

func (s *rpcServer) UpdateClip(id, title, game, tagsCSV string) (string, *dbus.Error) {
	view, err := s.d.UpdateClip(id, title, game, tagsCSV)
	if err != nil {
		return "", dbusErr(err)
	}
	data, err := json.Marshal(view)
	if err != nil {
		return "", dbusErr(err)
	}
	return string(data), nil
}

func (s *rpcServer) TrimClip(id string, start, end float64) (string, *dbus.Error) {
	view, err := s.d.TrimClip(id, start, end)
	if err != nil {
		return "", dbusErr(err)
	}
	data, err := json.Marshal(view)
	if err != nil {
		return "", dbusErr(err)
	}
	return string(data), nil
}

func (s *rpcServer) RestoreClipVersion(id, file string) (string, *dbus.Error) {
	view, err := s.d.RestoreClipVersion(id, file)
	if err != nil {
		return "", dbusErr(err)
	}
	data, err := json.Marshal(view)
	if err != nil {
		return "", dbusErr(err)
	}
	return string(data), nil
}

func (s *rpcServer) DeleteClip(id string) *dbus.Error {
	return dbusErr(s.d.DeleteClip(id))
}

func (s *rpcServer) RevealClip(id string) *dbus.Error {
	return dbusErr(s.d.RevealClip(id))
}

func (s *rpcServer) ShareClip(id, preset string) *dbus.Error {
	return dbusErr(s.d.ShareClip(id, preset))
}

func (s *rpcServer) GetSettings() (string, *dbus.Error) {
	view := s.d.Settings()
	data, err := json.Marshal(view)
	if err != nil {
		return "", dbusErr(err)
	}
	return string(data), nil
}

func (s *rpcServer) SetSettings(raw string) *dbus.Error {
	var update SettingsUpdate
	if err := json.Unmarshal([]byte(raw), &update); err != nil {
		return dbusErr(fmt.Errorf("invalid settings JSON: %w", err))
	}
	return dbusErr(s.d.ApplySettings(update))
}

func (s *rpcServer) Quit() *dbus.Error {
	s.stop()
	return nil
}

// rpcClient is the UI side of the daemon API.
type rpcClient struct {
	conn *dbus.Conn
	obj  dbus.BusObject
}

func ConnectRPC() (*rpcClient, error) {
	conn, err := dbus.ConnectSessionBus()
	if err != nil {
		return nil, err
	}
	var has bool
	if err := conn.BusObject().Call("org.freedesktop.DBus.NameHasOwner", 0, DaemonBusName).Store(&has); err != nil {
		conn.Close()
		return nil, err
	}
	if !has {
		conn.Close()
		return nil, fmt.Errorf("Clip daemon is not running")
	}
	return &rpcClient{conn: conn, obj: conn.Object(DaemonBusName, DaemonPath)}, nil
}

func (c *rpcClient) Close() {
	if c.conn != nil {
		c.conn.Close()
	}
}

func (c *rpcClient) Status() (Status, error) {
	var raw string
	if err := c.obj.Call(DaemonIface+".Status", 0).Store(&raw); err != nil {
		return Status{}, err
	}
	var st Status
	if err := json.Unmarshal([]byte(raw), &st); err != nil {
		return Status{}, err
	}
	return st, nil
}

func (c *rpcClient) ListClips() ([]ClipView, error) {
	var raw string
	if err := c.obj.Call(DaemonIface+".ListClips", 0).Store(&raw); err != nil {
		return nil, err
	}
	var views []ClipView
	if err := json.Unmarshal([]byte(raw), &views); err != nil {
		return nil, err
	}
	return views, nil
}

func (c *rpcClient) SaveClip() error {
	return c.obj.Call(DaemonIface+".SaveClip", 0).Err
}

func (c *rpcClient) UpdateClip(id, title, game, tagsCSV string) (ClipView, error) {
	var raw string
	if err := c.obj.Call(DaemonIface+".UpdateClip", 0, id, title, game, tagsCSV).Store(&raw); err != nil {
		return ClipView{}, err
	}
	var view ClipView
	if err := json.Unmarshal([]byte(raw), &view); err != nil {
		return ClipView{}, err
	}
	return view, nil
}

func (c *rpcClient) TrimClip(id string, start, end float64) (ClipView, error) {
	var raw string
	if err := c.obj.Call(DaemonIface+".TrimClip", 0, id, start, end).Store(&raw); err != nil {
		return ClipView{}, err
	}
	var view ClipView
	if err := json.Unmarshal([]byte(raw), &view); err != nil {
		return ClipView{}, err
	}
	return view, nil
}

func (c *rpcClient) RestoreClipVersion(id, file string) (ClipView, error) {
	var raw string
	if err := c.obj.Call(DaemonIface+".RestoreClipVersion", 0, id, file).Store(&raw); err != nil {
		return ClipView{}, err
	}
	var view ClipView
	if err := json.Unmarshal([]byte(raw), &view); err != nil {
		return ClipView{}, err
	}
	return view, nil
}

func (c *rpcClient) DeleteClip(id string) error {
	return c.obj.Call(DaemonIface+".DeleteClip", 0, id).Err
}

func (c *rpcClient) RevealClip(id string) error {
	return c.obj.Call(DaemonIface+".RevealClip", 0, id).Err
}

func (c *rpcClient) ShareClip(id, preset string) error {
	return c.obj.Call(DaemonIface+".ShareClip", 0, id, preset).Err
}

func (c *rpcClient) Settings() (SettingsView, error) {
	var raw string
	if err := c.obj.Call(DaemonIface+".GetSettings", 0).Store(&raw); err != nil {
		return SettingsView{}, err
	}
	var view SettingsView
	if err := json.Unmarshal([]byte(raw), &view); err != nil {
		return SettingsView{}, err
	}
	return view, nil
}

func (c *rpcClient) SetSettings(update SettingsUpdate) error {
	data, err := json.Marshal(update)
	if err != nil {
		return err
	}
	return c.obj.Call(DaemonIface+".SetSettings", 0, string(data)).Err
}

func (c *rpcClient) Quit() error {
	return c.obj.Call(DaemonIface+".Quit", 0).Err
}

// Client is the exported name for the daemon RPC client used by the UI.
type Client = rpcClient
