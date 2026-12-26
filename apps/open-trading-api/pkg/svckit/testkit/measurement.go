package testkit

import (
	"encoding/json"
	"fmt"
	"sort"
	"strings"
	"testing"
)

// N14-B0 measurement fixture constants shared by the restore and persistence
// measurement harnesses.
const (
	MeasurementSeed              = 20260908
	MeasurementKRCount           = 4306
	MeasurementUSCount           = 12228
	MeasurementExpectedTradeKeys = MeasurementKRCount*3 + MeasurementUSCount*4
	MeasurementExpectedBookKeys  = MeasurementExpectedTradeKeys
	MeasurementExpectedTotalKeys = MeasurementExpectedTradeKeys + MeasurementExpectedBookKeys
)

var measurementUSSymbolLengths = []struct {
	width int
	count int
}{
	{width: 1, count: 21},
	{width: 2, count: 278},
	{width: 3, count: 2775},
	{width: 4, count: 8634},
	{width: 5, count: 520},
}

// MeasurementCatalogSymbol is one synthesized instrument in the N14-B0 fixture.
type MeasurementCatalogSymbol struct {
	Market         string
	OriginalMarket string
	Symbol         string
}

// MeasurementRecord is the candidate last-known quote record emitted by the
// N14-B0 fixture.
type MeasurementRecord struct {
	SchemaVersion  string            `json:"schema_version"`
	AssetKind      string            `json:"asset_kind"`
	Market         string            `json:"market"`
	Symbol         string            `json:"symbol"`
	QuoteAxis      string            `json:"quote_axis"`
	RecordKind     string            `json:"record_kind"`
	OriginalMarket string            `json:"original_market"`
	ObservedAt     string            `json:"observed_at"`
	DurableAt      string            `json:"durable_at"`
	Payload        map[string]string `json:"payload"`
}

// MeasurementStats is the percentile summary logged by measurement tests.
type MeasurementStats struct {
	Count int   `json:"count"`
	P50   int64 `json:"p50"`
	P95   int64 `json:"p95"`
	Max   int64 `json:"max"`
}

// MeasurementKey builds the composite fixture key for a record.
func MeasurementKey(r MeasurementRecord) string {
	return strings.Join([]string{r.AssetKind, r.Market, r.Symbol, r.QuoteAxis, r.RecordKind}, "\x00")
}

// MeasurementAlphaSymbol generates a deterministic alphabetic US symbol.
func MeasurementAlphaSymbol(width, ordinal int) string {
	capacity := 1
	for range width {
		capacity *= 26
	}
	n := (MeasurementSeed + ordinal) % capacity
	out := make([]byte, width)
	for i := width - 1; i >= 0; i-- {
		out[i] = byte('A' + n%26)
		n /= 26
	}
	return string(out)
}

// MeasurementCatalog returns the full fixed KR + US symbol catalog.
func MeasurementCatalog() []MeasurementCatalogSymbol {
	out := make([]MeasurementCatalogSymbol, 0, MeasurementKRCount+MeasurementUSCount)
	for i := 1; i <= MeasurementKRCount; i++ {
		originalMarket := "kospi"
		if i > 2483 {
			originalMarket = "kosdaq"
		}
		out = append(out, MeasurementCatalogSymbol{
			Market:         "kr",
			OriginalMarket: originalMarket,
			Symbol:         fmt.Sprintf("%06d", i),
		})
	}

	usOrdinal := 0
	for _, bucket := range measurementUSSymbolLengths {
		for i := 0; i < bucket.count; i++ {
			originalMarket := "us-amex"
			switch {
			case usOrdinal < 4580:
				originalMarket = "us-amex"
			case usOrdinal < 4580+5234:
				originalMarket = "us-nasdaq"
			default:
				originalMarket = "us-nyse"
			}
			out = append(out, MeasurementCatalogSymbol{
				Market:         "us",
				OriginalMarket: originalMarket,
				Symbol:         MeasurementAlphaSymbol(bucket.width, i),
			})
			usOrdinal++
		}
	}
	return out
}

// MeasurementAxes returns the supported quote axes for a market.
func MeasurementAxes(market string) []string {
	if market == "kr" {
		return []string{"krx", "nxt", "unified"}
	}
	return []string{"daytime", "premarket", "regular", "after"}
}

// MeasurementSessionLabel maps an axis to its Korean session label.
func MeasurementSessionLabel(axis string) string {
	switch axis {
	case "krx", "regular":
		return "정규장"
	case "nxt":
		return "NXT"
	case "unified":
		return "통합"
	case "daytime":
		return "주간거래"
	case "premarket":
		return "프리마켓"
	default:
		return "애프터마켓"
	}
}

// MeasurementTradePayload synthesizes a trade payload for a fixture symbol/axis.
func MeasurementTradePayload(s MeasurementCatalogSymbol, axis string) map[string]string {
	payload := map[string]string{
		"shcode":           s.Symbol,
		"market":           s.OriginalMarket,
		"feed_mode":        axis,
		"kind":             "trade",
		"session":          MeasurementSessionLabel(axis),
		"session_code":     axis,
		"date":             "20260908",
		"recv_ts":          "1788796799999",
		"price":            "99999999.999999",
		"sign":             "5",
		"change":           "-99999999.999999",
		"change_pct":       "-999.99",
		"trade_volume":     "9999999999",
		"acc_volume":       "999999999999999",
		"open":             "99999999.999999",
		"high":             "99999999.999999",
		"low":              "99999999.999999",
		"trade_time":       "235959",
		"last_trade_venue": "NXT",
	}
	if s.Market == "us" {
		payload["tz"] = "America/New_York"
		payload["kor_date"] = "20260909"
		payload["kor_time"] = "125959"
		delete(payload, "last_trade_venue")
	} else {
		payload["tz"] = "Asia/Seoul"
		payload["open_time"] = "080000"
		payload["turnover"] = "999999999999000000"
		payload["strength"] = "999999.99"
	}
	return payload
}

// MeasurementRepeated formats value as a 10-element JSON array.
func MeasurementRepeated(value string) string {
	values := make([]string, 10)
	for i := range values {
		values[i] = value
	}
	return "[" + strings.Join(values, ",") + "]"
}

// MeasurementBookPayload synthesizes an orderbook payload for a fixture symbol/axis.
func MeasurementBookPayload(s MeasurementCatalogSymbol, axis string) map[string]string {
	price := "9999999"
	volume := "999999999"
	total := "999999999"
	if s.Market == "us" {
		price = "99999999.999999"
		volume = "9999999999"
		total = "9999999999"
	}
	askPrices := MeasurementRepeated(price)
	bidPrices := MeasurementRepeated(price)
	askVolumes := MeasurementRepeated(volume)
	bidVolumes := MeasurementRepeated(volume)
	payload := map[string]string{
		"shcode":           s.Symbol,
		"market":           s.OriginalMarket,
		"feed_mode":        axis,
		"kind":             "orderbook",
		"ask_prices":       askPrices,
		"bid_prices":       bidPrices,
		"ask_volumes":      askVolumes,
		"bid_volumes":      bidVolumes,
		"total_ask_volume": total,
		"total_bid_volume": total,
		"hotime":           "235959",
		"date":             "20260908",
		"recv_ts":          "1788796799999",
		"axis":             axis,
		"axes":             axis,
	}
	if s.Market == "us" {
		payload["tz"] = "America/New_York"
		payload["kor_time"] = "125959"
	} else {
		payload["tz"] = "Asia/Seoul"
		payload[axis+"_ask_volumes"] = askVolumes
		payload[axis+"_bid_volumes"] = bidVolumes
		payload[axis+"_total_ask_volume"] = total
		payload[axis+"_total_bid_volume"] = total
		payload[axis+"_donsigubun"] = "1"
	}
	return payload
}

// ForEachMeasurementRecord expands the fixed catalog across every quote axis
// and both record kinds, handing each JSON-encoded record to fn.
func ForEachMeasurementRecord(fn func(MeasurementRecord, []byte) error) error {
	for _, symbol := range MeasurementCatalog() {
		for _, axis := range MeasurementAxes(symbol.Market) {
			for _, kind := range []string{"trade", "orderbook"} {
				payload := MeasurementTradePayload(symbol, axis)
				if kind == "orderbook" {
					payload = MeasurementBookPayload(symbol, axis)
				}
				record := MeasurementRecord{
					SchemaVersion:  "n14-last-known-quote-candidate-v1",
					AssetKind:      "equity",
					Market:         symbol.Market,
					Symbol:         symbol.Symbol,
					QuoteAxis:      axis,
					RecordKind:     kind,
					OriginalMarket: symbol.OriginalMarket,
					ObservedAt:     "2026-09-08T23:59:59.999999999Z",
					DurableAt:      "2026-09-09T00:00:00.999999999Z",
					Payload:        payload,
				}
				raw, err := json.Marshal(record)
				if err != nil {
					return err
				}
				if err := fn(record, raw); err != nil {
					return err
				}
			}
		}
	}
	return nil
}

func measurementStatsOf[T ~int | ~int64](values []T) MeasurementStats {
	sorted := make([]int64, len(values))
	for i, value := range values {
		sorted[i] = int64(value)
	}
	sort.Slice(sorted, func(i, j int) bool { return sorted[i] < sorted[j] })
	percentile := func(p int) int64 {
		index := (len(sorted)*p + 99) / 100
		if index < 1 {
			index = 1
		}
		return sorted[index-1]
	}
	return MeasurementStats{
		Count: len(sorted),
		P50:   percentile(50),
		P95:   percentile(95),
		Max:   sorted[len(sorted)-1],
	}
}

// MeasurementStatsInt computes stats for int samples.
func MeasurementStatsInt(values []int) MeasurementStats { return measurementStatsOf(values) }

// MeasurementStats64 computes stats for int64 samples.
func MeasurementStats64(values []int64) MeasurementStats { return measurementStatsOf(values) }

// LogMetric logs a JSON measurement metric under prefix.
func LogMetric(t testing.TB, prefix string, metric map[string]any) {
	t.Helper()
	t.Logf("%s %s", prefix, MustJSON(t, metric))
}
