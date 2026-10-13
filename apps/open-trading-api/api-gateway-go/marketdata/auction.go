package marketdata

import (
	"context"
	"encoding/json"
	"github.com/redis/go-redis/v9"
)

// A single Redis read binds values to the current activation. Pubsub is only a
// wakeup: always reread this snapshot, so queued old-generation events stay inert.
var auctionSnapshotScript = redis.NewScript(`
local fields=redis.call('HGETALL',KEYS[2]); local f={}
for i=1,#fields,2 do f[fields[i]]=fields[i+1] end
return cjson.encode({active=redis.call('GET',KEYS[1]) or '',fields=f})
`)

type AuctionSnapshot struct {
	Active string            `json:"active"`
	Fields map[string]string `json:"fields"`
}

func (c *Client) AuctionSnapshot(ctx context.Context, venue, code string) (AuctionSnapshot, error) {
	var out AuctionSnapshot
	raw, err := auctionSnapshotScript.Run(ctx, c.rdb, []string{"md:auction-indication:active:" + venue + ":" + code, "md:auction-indication:" + venue + ":" + code}).Text()
	if err == nil {
		err = json.Unmarshal([]byte(raw), &out)
	}
	return out, err
}
func (c *Client) AuctionChanges(ctx context.Context, venue string, codes []string) (<-chan struct{}, func()) {
	channels := []string{"md:session"}
	for _, code := range codes {
		channels = append(channels, "md:auctiontick:"+venue+":"+code)
	}
	sub := c.rdb.Subscribe(ctx, channels...)
	out := make(chan struct{}, 1)
	go func() {
		defer close(out)
		for {
			select {
			case <-ctx.Done():
				return
			case _, ok := <-sub.Channel():
				if !ok {
					return
				}
				select {
				case out <- struct{}{}:
				default:
				}
			}
		}
	}()
	return out, func() { _ = sub.Close() }
}
