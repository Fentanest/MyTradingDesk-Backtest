// Package sliceutil provides small generic slice/pointer comparison helpers
// shared by the Go services.
package sliceutil

// Intersects reports whether a and b share at least one element.
func Intersects[T comparable](a, b []T) bool {
	if len(a) == 0 || len(b) == 0 {
		return false
	}
	set := make(map[T]struct{}, len(a))
	for _, value := range a {
		set[value] = struct{}{}
	}
	for _, value := range b {
		if _, ok := set[value]; ok {
			return true
		}
	}
	return false
}

// PtrEqual reports whether a and b are both nil, or both non-nil and equal.
func PtrEqual[T comparable](a, b *T) bool {
	if a == nil || b == nil {
		return a == nil && b == nil
	}
	return *a == *b
}
