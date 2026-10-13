package marketdata

// N14-E bounded realtime-candle Redis reader. The HTTP layer owns request and
// response byte caps; this layer guarantees each Redis list read is maxBars+1,
// keeps per-code failures typed, and never drops malformed rows silently.

import (
	"context"
	"encoding/json"
	"math"

	"github.com/redis/go-redis/v9"
)

type CandleBatchStatus string

const (
	CandleBatchOK            CandleBatchStatus = "ok"
	CandleBatchEmpty         CandleBatchStatus = "empty"
	CandleBatchInvalidCode   CandleBatchStatus = "invalid_code"
	CandleBatchAxisMismatch  CandleBatchStatus = "axis_mismatch"
	CandleBatchRedisError    CandleBatchStatus = "redis_error"
	CandleBatchDecodeError   CandleBatchStatus = "decode_error"
	CandleBatchLimitExceeded CandleBatchStatus = "limit_exceeded"
)

type CandleBatchReadResult struct {
	Code   string
	Status CandleBatchStatus
	Bars   []MinuteBar
}

// BatchCandlesBounded returns exactly one result for every input code and never
// performs an unbounded LRANGE. `maxBars+1` is deliberate: the extra row proves
// whether returning the list would violate the declared cap.
func (c *Client) BatchCandlesBounded(ctx context.Context, codes []string, maxBars int) []CandleBatchReadResult {
	results := make([]CandleBatchReadResult, len(codes))
	if c == nil || c.rdb == nil || maxBars <= 0 {
		for i, code := range codes {
			results[i] = CandleBatchReadResult{Code: code, Status: CandleBatchRedisError}
		}
		return results
	}
	pipe := c.rdb.Pipeline()
	cmds := make([]*redis.StringSliceCmd, len(codes))
	for i, code := range codes {
		// newest-last list: read only the newest maxBars+1 rows.
		cmds[i] = pipe.LRange(ctx, "md:candle:"+code+":1m", int64(-maxBars-1), -1)
	}
	_, _ = pipe.Exec(ctx) // command errors are classified per code below.
	for i, code := range codes {
		result := CandleBatchReadResult{Code: code}
		rows, err := cmds[i].Result()
		if err != nil && err != redis.Nil {
			result.Status = CandleBatchRedisError
			results[i] = result
			continue
		}
		if len(rows) > maxBars {
			result.Status = CandleBatchLimitExceeded
			results[i] = result
			continue
		}
		if len(rows) == 0 {
			result.Status = CandleBatchEmpty
			result.Bars = []MinuteBar{}
			results[i] = result
			continue
		}
		bars := make([]MinuteBar, 0, len(rows))
		valid := true
		for _, row := range rows {
			var bar MinuteBar
			if err := json.Unmarshal([]byte(row), &bar); err != nil || bar.Ts <= 0 ||
				!finitePositive(bar.Open) || !finitePositive(bar.High) || !finitePositive(bar.Low) ||
				!finitePositive(bar.Cls) || math.IsNaN(bar.Vol) || math.IsInf(bar.Vol, 0) || bar.Vol < 0 {
				valid = false
				break
			}
			bars = append(bars, bar)
		}
		if !valid {
			result.Status = CandleBatchDecodeError
			results[i] = result
			continue
		}
		result.Status = CandleBatchOK
		result.Bars = bars
		results[i] = result
	}
	return results
}

func finitePositive(value float64) bool {
	return value > 0 && !math.IsNaN(value) && !math.IsInf(value, 0)
}
