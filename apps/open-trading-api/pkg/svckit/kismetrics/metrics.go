// Package kismetrics provides the shared stdlib-only core for KIS REST request,
// failure, and duration metrics collection and key sorting.
package kismetrics

import (
	"cmp"
	"encoding/json"
	"fmt"
	"slices"
	"strings"
	"time"
)

// RequestDurationBuckets defines the Prometheus histogram upper bounds in seconds.
var RequestDurationBuckets = []float64{0.05, 0.1, 0.25, 0.5, 1, 2, 5, 10}

// CounterKey identifies a KIS request or failure counter series.
type CounterKey struct {
	Origin     string
	Mode       string
	Method     string
	Category   string
	TRID       string
	StatusCode string
	RTCD       string
	Failure    string
}

// HistogramKey identifies a KIS request duration histogram series.
type HistogramKey struct {
	Origin   string
	Mode     string
	Method   string
	Category string
	TRID     string
}

// HistogramValue holds cumulative bucket counts, sum, and total count.
type HistogramValue struct {
	Buckets []uint64
	Sum     float64
	Count   uint64
}

// Core holds the shared KIS request, failure, and duration series.
// Callers own concurrency synchronization around all *Locked methods.
type Core struct {
	Requests     map[CounterKey]uint64
	Failures     map[CounterKey]uint64
	Durations    map[HistogramKey]*HistogramValue
	LastObserved time.Time
}

// NewCore allocates an empty KIS metrics Core.
func NewCore() Core {
	return Core{
		Requests:  make(map[CounterKey]uint64),
		Failures:  make(map[CounterKey]uint64),
		Durations: make(map[HistogramKey]*HistogramValue),
	}
}

// ObserveCallLocked records a completed HTTP call and its latency.
func (c *Core) ObserveCallLocked(
	origin, mode, method, path, trID string,
	statusCode int,
	rtCD string,
	duration time.Duration,
) {
	requestKey := CounterKey{
		Origin:     NormalizeMetricLabel(origin, "unclassified"),
		Mode:       NormalizeMetricLabel(mode, "vps"),
		Method:     strings.ToUpper(method),
		Category:   InferCategory(path),
		TRID:       NormalizeMetricLabel(trID, "unknown"),
		StatusCode: fmt.Sprintf("%d", statusCode),
		RTCD:       NormalizeMetricLabel(rtCD, "unknown"),
	}
	c.Requests[requestKey]++
	if statusCode < 200 || statusCode >= 300 || (rtCD != "" && rtCD != "0") {
		failureType := "http"
		if statusCode >= 200 && statusCode < 300 && rtCD != "" && rtCD != "0" {
			failureType = "rt_cd"
		}
		c.Failures[CounterKey{
			Origin:     requestKey.Origin,
			Mode:       requestKey.Mode,
			Method:     requestKey.Method,
			Category:   requestKey.Category,
			TRID:       requestKey.TRID,
			StatusCode: requestKey.StatusCode,
			RTCD:       requestKey.RTCD,
			Failure:    failureType,
		}]++
	}
	c.ObserveDurationLocked(requestKey.Origin, requestKey.Mode, requestKey.Method, requestKey.Category, requestKey.TRID, duration)
}

// ObserveFailureLocked records a transport/read failure and its latency.
func (c *Core) ObserveFailureLocked(origin, mode, method, path, trID, failureType string, duration time.Duration) {
	key := CounterKey{
		Origin:     NormalizeMetricLabel(origin, "unclassified"),
		Mode:       NormalizeMetricLabel(mode, "vps"),
		Method:     strings.ToUpper(method),
		Category:   InferCategory(path),
		TRID:       NormalizeMetricLabel(trID, "unknown"),
		StatusCode: failureType,
		RTCD:       "unknown",
		Failure:    failureType,
	}
	c.Failures[key]++
	c.ObserveDurationLocked(key.Origin, key.Mode, key.Method, key.Category, key.TRID, duration)
}

// ObserveDurationLocked records one latency sample into cumulative histogram buckets.
func (c *Core) ObserveDurationLocked(origin, mode, method, category, trID string, duration time.Duration) {
	key := HistogramKey{
		Origin:   origin,
		Mode:     mode,
		Method:   method,
		Category: category,
		TRID:     trID,
	}
	histogram := c.Durations[key]
	if histogram == nil {
		histogram = &HistogramValue{Buckets: make([]uint64, len(RequestDurationBuckets))}
		c.Durations[key] = histogram
	}
	seconds := duration.Seconds()
	for index, bucket := range RequestDurationBuckets {
		if seconds <= bucket {
			histogram.Buckets[index]++
		}
	}
	histogram.Sum += seconds
	histogram.Count++
	c.LastObserved = time.Now()
}

// InferCategory classifies a KIS REST path into a stable Prometheus label.
func InferCategory(path string) string {
	path = strings.ToLower(path)
	switch {
	case strings.Contains(path, "/elw/"), strings.Contains(path, "inquire-elw-price"):
		return "elw"
	case strings.Contains(path, "domestic-stock"):
		return "domestic_stock"
	case strings.Contains(path, "overseas-stock"), strings.Contains(path, "overseas-price"):
		return "overseas_stock"
	case strings.Contains(path, "domestic-futureoption"):
		return "domestic_futureoption"
	case strings.Contains(path, "overseas-futureoption"):
		return "overseas_futureoption"
	case strings.Contains(path, "domestic-bond"):
		return "domestic_bond"
	case strings.Contains(path, "/etfetn/"):
		return "etfetn"
	case strings.Contains(path, "/oauth2/"):
		return "auth"
	default:
		return "unknown"
	}
}

// ExtractRTCD parses the top-level rt_cd field from a KIS JSON body.
func ExtractRTCD(body []byte) string {
	var payload struct {
		RTCD string `json:"rt_cd"`
	}
	if err := json.Unmarshal(body, &payload); err != nil {
		return ""
	}
	return strings.TrimSpace(payload.RTCD)
}

// NormalizeMetricLabel trims and clones value, returning fallback if blank.
func NormalizeMetricLabel(value, fallback string) string {
	value = strings.TrimSpace(value)
	if value == "" {
		return fallback
	}
	return strings.Clone(value)
}

func compareSeriesPrefix(aOrigin, bOrigin, aCat, bCat, aTR, bTR, aMethod, bMethod, aMode, bMode string) int {
	return cmp.Or(
		cmp.Compare(aOrigin, bOrigin),
		cmp.Compare(aCat, bCat),
		cmp.Compare(aTR, bTR),
		cmp.Compare(aMethod, bMethod),
		cmp.Compare(aMode, bMode),
	)
}

// SortedMapKeys extracts and sorts keys of values using compare.
func SortedMapKeys[K comparable, V any](values map[K]V, compare func(a, b K) int) []K {
	keys := make([]K, 0, len(values))
	for key := range values {
		keys = append(keys, key)
	}
	slices.SortFunc(keys, compare)
	return keys
}

// SortCounterKeys returns counter keys in deterministic Prometheus render order.
func SortCounterKeys(values map[CounterKey]uint64) []CounterKey {
	return SortedMapKeys(values, func(a, b CounterKey) int {
		return cmp.Or(
			compareSeriesPrefix(a.Origin, b.Origin, a.Category, b.Category, a.TRID, b.TRID, a.Method, b.Method, a.Mode, b.Mode),
			cmp.Compare(a.StatusCode, b.StatusCode),
			cmp.Compare(a.RTCD, b.RTCD),
			cmp.Compare(a.Failure, b.Failure),
		)
	})
}

// SortHistogramKeys returns histogram keys in deterministic Prometheus render order.
func SortHistogramKeys(values map[HistogramKey]*HistogramValue) []HistogramKey {
	return SortedMapKeys(values, func(a, b HistogramKey) int {
		return compareSeriesPrefix(a.Origin, b.Origin, a.Category, b.Category, a.TRID, b.TRID, a.Method, b.Method, a.Mode, b.Mode)
	})
}
