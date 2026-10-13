package kis

import (
	"bytes"
	"encoding/json"
	"fmt"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/google/uuid"
)

var requestDurationBuckets = []float64{0.05, 0.1, 0.25, 0.5, 1, 2, 5, 10}

type counterKey struct {
	origin     string
	mode       string
	method     string
	category   string
	trID       string
	statusCode string
	rtCD       string
	failure    string
}

type histogramKey struct {
	origin   string
	mode     string
	method   string
	category string
	trID     string
}

type histogramValue struct {
	buckets []uint64
	sum     float64
	count   uint64
}

type credentialMetricKey struct{ label, operation, result string }

type metricsCollector struct {
	generation        string
	started           time.Time
	sendAttempts      uint64
	sendInflight      uint64
	unboundedAttempts uint64
	sendResults       map[string]uint64
	credentials       map[credentialMetricKey]uint64
	mu                sync.RWMutex
	requests          map[counterKey]uint64
	failures          map[counterKey]uint64
	durations         map[histogramKey]*histogramValue
	lastObserved      time.Time
}

func newMetricsCollector() *metricsCollector {
	return &metricsCollector{
		generation:  uuid.NewString(),
		started:     time.Now(),
		sendResults: make(map[string]uint64),
		requests:    make(map[counterKey]uint64),
		credentials: make(map[credentialMetricKey]uint64),
		failures:    make(map[counterKey]uint64),
		durations:   make(map[histogramKey]*histogramValue),
	}
}

// This is the business HTTP Do boundary, after authentication/admission and
// pacing. Reservation counts and pre-send failures are deliberately excluded.
func (m *metricsCollector) beginSend(singleSend bool) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.sendAttempts++
	m.sendInflight++
	if !singleSend {
		m.unboundedAttempts++
	}
}

func (m *metricsCollector) finishSend(result string) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.sendInflight--
	m.sendResults[result]++
}

// Credential attribution is additive; mode="prod" remains the environment
// label on the existing aggregate metrics and their consumers.
func (m *metricsCollector) observeCredential(label, operation, result string) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.credentials[credentialMetricKey{label, operation, result}]++
}

func (m *metricsCollector) observeCall(
	origin, mode, method, path, trID string,
	statusCode int,
	rtCD string,
	duration time.Duration,
) {
	m.mu.Lock()
	defer m.mu.Unlock()

	requestKey := counterKey{
		origin:     normalizeMetricLabel(origin, "unclassified"),
		mode:       normalizeMetricLabel(mode, "vps"),
		method:     strings.ToUpper(method),
		category:   inferCategory(path),
		trID:       normalizeMetricLabel(trID, "unknown"),
		statusCode: fmt.Sprintf("%d", statusCode),
		rtCD:       normalizeMetricLabel(rtCD, "unknown"),
	}
	m.requests[requestKey]++
	if statusCode < 200 || statusCode >= 300 || (rtCD != "" && rtCD != "0") {
		failureType := "http"
		if statusCode >= 200 && statusCode < 300 && rtCD != "" && rtCD != "0" {
			failureType = "rt_cd"
		}
		m.failures[counterKey{
			origin:     requestKey.origin,
			mode:       requestKey.mode,
			method:     requestKey.method,
			category:   requestKey.category,
			trID:       requestKey.trID,
			statusCode: requestKey.statusCode,
			rtCD:       requestKey.rtCD,
			failure:    failureType,
		}]++
	}
	m.observeDurationLocked(requestKey.origin, requestKey.mode, requestKey.method, requestKey.category, requestKey.trID, duration)
}

func (m *metricsCollector) observeFailure(origin, mode, method, path, trID, failureType string, duration time.Duration) {
	m.mu.Lock()
	defer m.mu.Unlock()

	key := counterKey{
		origin:     normalizeMetricLabel(origin, "unclassified"),
		mode:       normalizeMetricLabel(mode, "vps"),
		method:     strings.ToUpper(method),
		category:   inferCategory(path),
		trID:       normalizeMetricLabel(trID, "unknown"),
		statusCode: failureType,
		rtCD:       "unknown",
		failure:    failureType,
	}
	m.failures[key]++
	m.observeDurationLocked(key.origin, key.mode, key.method, key.category, key.trID, duration)
}

func (m *metricsCollector) observeDurationLocked(origin, mode, method, category, trID string, duration time.Duration) {
	key := histogramKey{
		origin:   origin,
		mode:     mode,
		method:   method,
		category: category,
		trID:     trID,
	}
	histogram := m.durations[key]
	if histogram == nil {
		histogram = &histogramValue{buckets: make([]uint64, len(requestDurationBuckets))}
		m.durations[key] = histogram
	}
	seconds := duration.Seconds()
	for index, bucket := range requestDurationBuckets {
		if seconds <= bucket {
			histogram.buckets[index]++
		}
	}
	histogram.sum += seconds
	histogram.count++
	m.lastObserved = time.Now()
}

func (m *metricsCollector) render() string {
	m.mu.RLock()
	defer m.mu.RUnlock()

	var out bytes.Buffer
	// One locked snapshot, including zeros, so an idle process is distinguishable
	// from an old gateway without this instrumentation. No credential labels.
	fmt.Fprintf(&out, "open_trading_api_kis_business_send_generation_info{generation=%q} 1\n", m.generation)
	fmt.Fprintf(&out, "open_trading_api_kis_business_send_uptime_seconds %.9f\n", time.Since(m.started).Seconds())
	fmt.Fprintf(&out, "open_trading_api_kis_business_send_attempts_total %d\n", m.sendAttempts)
	fmt.Fprintf(&out, "open_trading_api_kis_business_send_inflight %d\n", m.sendInflight)
	fmt.Fprintf(&out, "open_trading_api_kis_business_send_unbounded_attempts_total %d\n", m.unboundedAttempts)
	for _, result := range []string{"success", "transport_failure", "read_failure", "http_failure", "broker_failure", "schema_failure"} {
		fmt.Fprintf(&out, "open_trading_api_kis_business_send_results_total{result=%q} %d\n", result, m.sendResults[result])
	}
	out.WriteString("# HELP open_trading_api_kis_credential_results_total KIS outcomes by actual credential and operation.\n# TYPE open_trading_api_kis_credential_results_total counter\n")
	rows := make([]string, 0, len(m.credentials))
	for key, count := range m.credentials {
		rows = append(rows, fmt.Sprintf("open_trading_api_kis_credential_results_total{logical_credential=%q,operation_class=%q,result_class=%q} %d\n", key.label, key.operation, key.result, count))
	}
	sort.Strings(rows)
	for _, row := range rows {
		out.WriteString(row)
	}
	out.WriteString("# HELP open_trading_api_kis_requests_total Total KIS REST calls by category, TR, status, and rt_cd.\n")
	out.WriteString("# TYPE open_trading_api_kis_requests_total counter\n")
	for _, key := range sortCounterKeys(m.requests) {
		fmt.Fprintf(
			&out,
			"open_trading_api_kis_requests_total{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q,status_code=%q,rt_cd=%q} %d\n",
			key.origin, key.mode, key.method, key.category, key.trID, key.statusCode, key.rtCD, m.requests[key],
		)
	}

	out.WriteString("# HELP open_trading_api_kis_failures_total Total KIS REST failures by category, TR, and failure type.\n")
	out.WriteString("# TYPE open_trading_api_kis_failures_total counter\n")
	for _, key := range sortCounterKeys(m.failures) {
		fmt.Fprintf(
			&out,
			"open_trading_api_kis_failures_total{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q,status_code=%q,rt_cd=%q,failure=%q} %d\n",
			key.origin, key.mode, key.method, key.category, key.trID, key.statusCode, key.rtCD, key.failure, m.failures[key],
		)
	}

	out.WriteString("# HELP open_trading_api_kis_request_duration_seconds KIS REST call latency by category and TR.\n")
	out.WriteString("# TYPE open_trading_api_kis_request_duration_seconds histogram\n")
	for _, key := range sortHistogramKeys(m.durations) {
		histogram := m.durations[key]
		var cumulative uint64
		for index, bucket := range requestDurationBuckets {
			cumulative += histogram.buckets[index]
			fmt.Fprintf(
				&out,
				"open_trading_api_kis_request_duration_seconds_bucket{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q,le=%q} %d\n",
				key.origin, key.mode, key.method, key.category, key.trID, formatBucket(bucket), cumulative,
			)
		}
		fmt.Fprintf(
			&out,
			"open_trading_api_kis_request_duration_seconds_bucket{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q,le=%q} %d\n",
			key.origin, key.mode, key.method, key.category, key.trID, "+Inf", histogram.count,
		)
		fmt.Fprintf(
			&out,
			"open_trading_api_kis_request_duration_seconds_sum{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q} %.6f\n",
			key.origin, key.mode, key.method, key.category, key.trID, histogram.sum,
		)
		fmt.Fprintf(
			&out,
			"open_trading_api_kis_request_duration_seconds_count{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q} %d\n",
			key.origin, key.mode, key.method, key.category, key.trID, histogram.count,
		)
	}

	if !m.lastObserved.IsZero() {
		out.WriteString("# HELP open_trading_api_kis_last_observed_timestamp_seconds Unix timestamp of the last observed KIS REST call.\n")
		out.WriteString("# TYPE open_trading_api_kis_last_observed_timestamp_seconds gauge\n")
		fmt.Fprintf(&out, "open_trading_api_kis_last_observed_timestamp_seconds %.0f\n", float64(m.lastObserved.Unix()))
	}

	return out.String()
}

func inferCategory(path string) string {
	path = strings.ToLower(path)
	switch {
	case strings.Contains(path, "domestic-stock"):
		return "domestic_stock"
	case strings.Contains(path, "overseas-stock"):
		return "overseas_stock"
	case strings.Contains(path, "domestic-futureoption"):
		return "domestic_futureoption"
	case strings.Contains(path, "overseas-futureoption"):
		return "overseas_futureoption"
	case strings.Contains(path, "domestic-bond"):
		return "domestic_bond"
	case strings.Contains(path, "/elw/"):
		return "elw"
	case strings.Contains(path, "/etfetn/"):
		return "etfetn"
	case strings.Contains(path, "/oauth2/"):
		return "auth"
	default:
		return "unknown"
	}
}

func extractRTCD(body []byte) string {
	var payload struct {
		RTCD string `json:"rt_cd"`
	}
	if err := json.Unmarshal(body, &payload); err != nil {
		return ""
	}
	return strings.TrimSpace(payload.RTCD)
}

func normalizeMetricLabel(value, fallback string) string {
	value = strings.TrimSpace(value)
	if value == "" {
		return fallback
	}
	return value
}

func formatBucket(bucket float64) string {
	return strings.TrimRight(strings.TrimRight(fmt.Sprintf("%.2f", bucket), "0"), ".")
}

func sortCounterKeys(values map[counterKey]uint64) []counterKey {
	keys := make([]counterKey, 0, len(values))
	for key := range values {
		keys = append(keys, key)
	}
	sort.Slice(keys, func(i, j int) bool {
		if keys[i].origin != keys[j].origin {
			return keys[i].origin < keys[j].origin
		}
		if keys[i].category != keys[j].category {
			return keys[i].category < keys[j].category
		}
		if keys[i].trID != keys[j].trID {
			return keys[i].trID < keys[j].trID
		}
		if keys[i].method != keys[j].method {
			return keys[i].method < keys[j].method
		}
		if keys[i].mode != keys[j].mode {
			return keys[i].mode < keys[j].mode
		}
		if keys[i].statusCode != keys[j].statusCode {
			return keys[i].statusCode < keys[j].statusCode
		}
		if keys[i].rtCD != keys[j].rtCD {
			return keys[i].rtCD < keys[j].rtCD
		}
		return keys[i].failure < keys[j].failure
	})
	return keys
}

func sortHistogramKeys(values map[histogramKey]*histogramValue) []histogramKey {
	keys := make([]histogramKey, 0, len(values))
	for key := range values {
		keys = append(keys, key)
	}
	sort.Slice(keys, func(i, j int) bool {
		if keys[i].origin != keys[j].origin {
			return keys[i].origin < keys[j].origin
		}
		if keys[i].category != keys[j].category {
			return keys[i].category < keys[j].category
		}
		if keys[i].trID != keys[j].trID {
			return keys[i].trID < keys[j].trID
		}
		if keys[i].method != keys[j].method {
			return keys[i].method < keys[j].method
		}
		return keys[i].mode < keys[j].mode
	})
	return keys
}
