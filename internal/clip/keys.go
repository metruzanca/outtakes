package clip

import "strings"

// Supported evdev key codes, keyed by canonical UI names. Values are from
// linux/input-event-codes.h.
var keyCodes = map[string]uint16{
	"F1": 59, "F2": 60, "F3": 61, "F4": 62, "F5": 63, "F6": 64,
	"F7": 65, "F8": 66, "F9": 67, "F10": 68, "F11": 87, "F12": 88,
	"PRINT": 99, "SCROLLLOCK": 70, "PAUSE": 119,
	"INSERT": 110, "HOME": 102, "END": 107, "PAGEUP": 104, "PAGEDOWN": 109,
	"DELETE": 111,
	"A":      30, "B": 48, "C": 46, "D": 32, "E": 18, "F": 33, "G": 34,
	"H": 35, "I": 23, "J": 36, "K": 37, "L": 38, "M": 50, "N": 49,
	"O": 24, "P": 25, "Q": 16, "R": 19, "S": 31, "T": 20, "U": 22,
	"V": 47, "W": 17, "X": 45, "Y": 21, "Z": 44,
	"1": 2, "2": 3, "3": 4, "4": 5, "5": 6, "6": 7, "7": 8, "8": 9,
	"9": 10, "0": 11,
}

// NormalizeKeyName turns user input into a canonical key name, or "" when the
// key is not supported.
func NormalizeKeyName(name string) string {
	name = strings.TrimSpace(strings.ToUpper(name))
	name = strings.TrimPrefix(name, "KEY_")
	if _, ok := keyCodes[name]; ok {
		return name
	}
	return ""
}

func KeyCode(name string) (uint16, bool) {
	name = NormalizeKeyName(name)
	if name == "" {
		return 0, false
	}
	return keyCodes[name], true
}
