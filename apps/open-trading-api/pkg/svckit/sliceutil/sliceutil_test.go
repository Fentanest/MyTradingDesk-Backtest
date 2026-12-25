package sliceutil

import "testing"

func TestIntersects(t *testing.T) {
	if !Intersects([]string{"a", "b"}, []string{"c", "b"}) {
		t.Fatal("expected intersection")
	}
	if Intersects([]string{"a"}, []string{"b"}) || Intersects(nil, []string{"a"}) || Intersects([]string{"a"}, nil) {
		t.Fatal("unexpected intersection")
	}
	if !Intersects([]int{1, 2}, []int{2}) {
		t.Fatal("int intersection failed")
	}
}

func TestPtrEqual(t *testing.T) {
	i, j, k := 1, 1, 2
	if !PtrEqual[int](nil, nil) || PtrEqual(&i, nil) || PtrEqual(nil, &i) {
		t.Fatal("nil pointer comparison broken")
	}
	if !PtrEqual(&i, &j) || PtrEqual(&i, &k) {
		t.Fatal("value pointer comparison broken")
	}
}
