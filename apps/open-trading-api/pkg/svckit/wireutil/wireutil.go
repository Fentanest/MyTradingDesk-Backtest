// Package wireutil provides optional wire-field pointer helpers shared by the
// Go services.
package wireutil

import "time"

// RFC3339NanoPtr returns nil for the zero time, otherwise a pointer to t in UTC
// formatted as RFC3339Nano.
func RFC3339NanoPtr(t time.Time) *string {
	if t.IsZero() {
		return nil
	}
	formatted := t.UTC().Format(time.RFC3339Nano)
	return &formatted
}

// NonEmptyPtr returns nil for an empty string, otherwise a pointer to s.
func NonEmptyPtr(s string) *string {
	if s == "" {
		return nil
	}
	return &s
}

// StringValue dereferences p or returns the empty string when p is nil.
func StringValue(p *string) string {
	if p == nil {
		return ""
	}
	return *p
}
