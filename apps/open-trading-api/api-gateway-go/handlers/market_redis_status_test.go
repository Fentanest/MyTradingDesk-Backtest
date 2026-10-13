package handlers

import (
	"testing"
	"time"
)

func TestRealtimeFeedReachableRequiresEveryCoreShard(t *testing.T) {
	cases := []struct {
		name   string
		status map[string]string
		want   bool
	}{
		{"all connected", map[string]string{"shards": "3", "connected_shards": "3"}, true},
		{"partial reconnect", map[string]string{"shards": "3", "connected_shards": "2"}, false},
		{"zero shards", map[string]string{"shards": "0", "connected_shards": "0"}, false},
		{"missing counters", map[string]string{"session": "본장"}, false},
		{"expired hash", map[string]string{}, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := realtimeFeedReachable(tc.status); got != tc.want {
				t.Fatalf("realtimeFeedReachable=%v want %v", got, tc.want)
			}
		})
	}
}

func TestSSEHeartbeatInterval(t *testing.T) {
	if sseHeartbeatInterval != 5*time.Second {
		t.Fatalf("production heartbeat=%v", sseHeartbeatInterval)
	}
}
