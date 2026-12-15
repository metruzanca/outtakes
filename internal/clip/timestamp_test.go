package clip

import (
	"math"
	"testing"
)

func TestFormatAndParseTimestamp(t *testing.T) {
	if got := FormatTimestamp(0); got != "0:00.0" {
		t.Fatalf("0 -> %q", got)
	}
	if got := FormatTimestamp(5.24); got != "0:05.2" {
		t.Fatalf("5.24 -> %q", got)
	}
	if got := FormatTimestamp(62.3); got != "1:02.3" {
		t.Fatalf("62.3 -> %q", got)
	}
	cases := map[string]float64{
		"0:05.2":  5.2,
		"1:02.3":  62.3,
		"12.5":    12.5,
		"01:02":   62,
		"1:00:01": 3601,
	}
	for in, want := range cases {
		got, err := ParseTimestamp(in)
		if err != nil {
			t.Errorf("ParseTimestamp(%q): %v", in, err)
			continue
		}
		if math.Abs(got-want) > 0.001 {
			t.Errorf("ParseTimestamp(%q) = %v, want %v", in, got, want)
		}
	}
	for _, in := range []string{"", "abc", "1:xx", "-1", "1:2:3:4"} {
		if _, err := ParseTimestamp(in); err == nil {
			t.Errorf("expected error for %q", in)
		}
	}
}

func TestTrimClamping(t *testing.T) {
	start := ClampTrimStart(12, 5, 10)
	if start > 5-MinTrimSeconds+1e-9 {
		t.Fatalf("start clamp = %v", start)
	}
	end := ClampTrimEnd(1, 5, 10)
	if end < 5+MinTrimSeconds-1e-9 {
		t.Fatalf("end clamp = %v", end)
	}
	s, e := TrimRange(-2, 99, 10)
	if s != 0 || e != 10 {
		t.Fatalf("range = %v..%v", s, e)
	}
	s, e = TrimRange(8, 2, 10)
	if e-s < MinTrimSeconds-1e-9 {
		t.Fatalf("range gap = %v..%v", s, e)
	}
}
