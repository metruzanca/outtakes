package clip

import (
	"context"
	"strings"
	"time"
)

type AudioDevice struct {
	Name        string `json:"name"`
	Description string `json:"description"`
}

// ListAudioDevices asks GSR for the audio devices it can capture.
func ListAudioDevices(ctx context.Context) []AudioDevice {
	cmdCtx, cancel := context.WithTimeout(ctx, 3*time.Second)
	defer cancel()
	cmd := HostCommand(cmdCtx, "gpu-screen-recorder", "--list-audio-devices")
	out, err := cmd.Output()
	if err != nil {
		return []AudioDevice{}
	}
	var devices []AudioDevice
	seen := map[string]bool{}
	for _, line := range strings.Split(string(out), "\n") {
		line = strings.TrimSpace(line)
		if line == "" {
			continue
		}
		name, desc, ok := strings.Cut(line, "|")
		name = strings.TrimSpace(name)
		if !ok || name == "" || seen[name] {
			continue
		}
		seen[name] = true
		devices = append(devices, AudioDevice{Name: name, Description: strings.TrimSpace(desc)})
	}
	return devices
}

// ListAppStreams asks GSR which application audio streams exist right now.
func ListAppStreams(ctx context.Context) []string {
	cmdCtx, cancel := context.WithTimeout(ctx, 3*time.Second)
	defer cancel()
	cmd := HostCommand(cmdCtx, "gpu-screen-recorder", "--list-application-audio")
	out, err := cmd.Output()
	if err != nil {
		return []string{}
	}
	var apps []string
	seen := map[string]bool{}
	for _, line := range strings.Split(string(out), "\n") {
		name := strings.TrimSpace(line)
		if name == "" {
			continue
		}
		key := strings.ToLower(name)
		if seen[key] {
			continue
		}
		seen[key] = true
		apps = append(apps, name)
	}
	return apps
}
