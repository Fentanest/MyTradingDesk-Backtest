// Package marketdata reads the realtime market-data bus that the ls-market-feed
// container publishes to Redis (keys under md:*). It lets api-gateway serve
// quotes / session data sourced from LS instead of polling KIS.
//
// The bus contract is defined in apps/open-trading-api/ls-market-feed/README.md.
package marketdata

import (
	"context"
	"time"

	"github.com/redis/go-redis/v9"
)

// Client wraps a Redis connection to the market-data bus.
type Client struct {
	rdb *redis.Client
}

// FeedStatus returns md:feed:status as a string map (health/observability).
func (c *Client) FeedStatus(ctx context.Context) (map[string]string, error) {
	ctx, cancel := context.WithTimeout(ctx, 2*time.Second)
	defer cancel()
	return c.rdb.HGetAll(ctx, "md:feed:status").Result()
}
