package handlers

import (
	"errors"
	"strings"
	"testing"
)

func TestKISErrorMessagesOmitFreeFormMsg1(t *testing.T) {
	raw := []byte(`{"rt_cd":"1","msg_cd":"EGW00201","msg1":"synthetic-private-msg1"}`)
	described := describeKISError(errors.New("kis status 500"), raw)
	ensured := ensureKISResult(map[string]any{"rt_cd": "1", "msg_cd": "EGW00201", "msg1": "synthetic-private-msg1"})
	if ensured == nil {
		t.Fatal("rt_cd=1 must remain an error")
	}
	for _, got := range []string{described, ensured.Error()} {
		if strings.Contains(got, "synthetic-private") || !strings.Contains(got, "msg_cd=EGW00201") || !strings.Contains(got, "rt_cd=1") {
			t.Fatalf("unexpected message %q", got)
		}
	}
}
