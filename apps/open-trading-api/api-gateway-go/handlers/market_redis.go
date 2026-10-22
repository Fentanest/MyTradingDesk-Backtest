package handlers

import (
	"strconv"
	"strings"
)

// A status hash can exist while shards are still reconnecting. Entry-safety
// consumers must not treat that as a live feed merely because Redis answered.
func realtimeFeedReachable(status map[string]string) bool {
	shards, shardsErr := strconv.Atoi(strings.TrimSpace(status["shards"]))
	connected, connectedErr := strconv.Atoi(strings.TrimSpace(status["connected_shards"]))
	return len(status) > 0 && shardsErr == nil && connectedErr == nil && shards > 0 && connected == shards
}
