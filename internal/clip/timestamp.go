package clip

import (
	"fmt"
	"math"
	"strconv"
	"strings"
)

// MinTrimSeconds is the smallest clip duration the trim UI allows.
const MinTrimSeconds = 0.2

// FormatTimestamp renders seconds as m:ss.s for the trim fields.
func FormatTimestamp(seconds float64) string {
	if seconds < 0 || math.IsNaN(seconds) {
		seconds = 0
	}
	tenths := int(math.Round(seconds * 10))
	if tenths < 0 {
		tenths = 0
	}
	minutes := tenths / 600
	rem := tenths % 600
	return fmt.Sprintf("%d:%02d.%d", minutes, rem/10, rem%10)
}

// ParseTimestamp accepts seconds ("12.5") or clock forms ("m:ss.s",
// "h:mm:ss.s"). It returns an error for empty or malformed input.
func ParseTimestamp(text string) (float64, error) {
	text = strings.TrimSpace(text)
	if text == "" {
		return 0, fmt.Errorf("timestamp is empty")
	}
	parts := strings.Split(text, ":")
	if len(parts) > 3 {
		return 0, fmt.Errorf("invalid timestamp %q", text)
	}
	total := 0.0
	for i, part := range parts {
		part = strings.TrimSpace(part)
		if part == "" {
			return 0, fmt.Errorf("invalid timestamp %q", text)
		}
		if i == len(parts)-1 {
			value, err := strconv.ParseFloat(part, 64)
			if err != nil || math.IsNaN(value) || math.IsInf(value, 0) || value < 0 {
				return 0, fmt.Errorf("invalid timestamp %q", text)
			}
			total += value
			break
		}
		whole, err := strconv.Atoi(part)
		if err != nil || whole < 0 {
			return 0, fmt.Errorf("invalid timestamp %q", text)
		}
		if len(parts) == 3 && i == 0 {
			total += float64(whole) * 3600
		} else {
			total += float64(whole) * 60
		}
	}
	if total < 0 {
		return 0, fmt.Errorf("invalid timestamp %q", text)
	}
	return total, nil
}

// ClampTrimStart clamps a start handle value against the current end and clip
// duration.
func ClampTrimStart(value, end, duration float64) float64 {
	maxValue := end - MinTrimSeconds
	if maxValue > duration {
		maxValue = duration
	}
	if maxValue < 0 {
		maxValue = 0
	}
	if value < 0 || math.IsNaN(value) {
		value = 0
	}
	if value > maxValue {
		value = maxValue
	}
	return value
}

// ClampTrimEnd clamps an end handle value against the current start and clip
// duration.
func ClampTrimEnd(value, start, duration float64) float64 {
	minValue := start + MinTrimSeconds
	if minValue > duration {
		minValue = duration
	}
	if minValue < 0 {
		minValue = 0
	}
	if value > duration || math.IsNaN(value) {
		value = duration
	}
	if value < minValue {
		value = minValue
	}
	return value
}

// TrimRange normalizes an edited start/end pair against the clip duration.
func TrimRange(start, end, duration float64) (float64, float64) {
	if duration < 0 {
		duration = 0
	}
	start = ClampTrimStart(start, duration, duration)
	end = ClampTrimEnd(end, start, duration)
	start = ClampTrimStart(start, end, duration)
	return start, end
}
