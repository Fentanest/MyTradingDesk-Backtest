package kis

import (
	"bytes"
	"fmt"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/kismetrics"
	"github.com/google/uuid"
)

var (
	requestDurationBuckets = kismetrics.RequestDurationBuckets
	inferCategory          = kismetrics.InferCategory
	extractRTCD            = kismetrics.ExtractRTCD
	normalizeMetricLabel   = kismetrics.NormalizeMetricLabel
	sortCounterKeys        = kismetrics.SortCounterKeys
	sortHistogramKeys      = kismetrics.SortHistogramKeys
)

type (
	counterKey     = kismetrics.CounterKey
	histogramKey   = kismetrics.HistogramKey
	histogramValue = kismetrics.HistogramValue
)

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
	core              kismetrics.Core
}

func newMetricsCollector() *metricsCollector {
	return &metricsCollector{
		generation:  uuid.NewString(),
		started:     time.Now(),
		sendResults: make(map[string]uint64),
		credentials: make(map[credentialMetricKey]uint64),
		core:        kismetrics.NewCore(),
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

func (m *metricsCollector) observeCall(origin, mode, method, path, trID string, statusCode int, rtCD string, duration time.Duration) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.core.ObserveCallLocked(origin, mode, method, path, trID, statusCode, rtCD, duration)
}

func (m *metricsCollector) observeFailure(origin, mode, method, path, trID, failureType string, duration time.Duration) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.core.ObserveFailureLocked(origin, mode, method, path, trID, failureType, duration)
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
	for _, key := range sortCounterKeys(m.core.Requests) {
		fmt.Fprintf(
			&out,
			"open_trading_api_kis_requests_total{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q,status_code=%q,rt_cd=%q} %d\n",
			key.Origin, key.Mode, key.Method, key.Category, key.TRID, key.StatusCode, key.RTCD, m.core.Requests[key],
		)
	}

	out.WriteString("# HELP open_trading_api_kis_failures_total Total KIS REST failures by category, TR, and failure type.\n")
	out.WriteString("# TYPE open_trading_api_kis_failures_total counter\n")
	for _, key := range sortCounterKeys(m.core.Failures) {
		fmt.Fprintf(
			&out,
			"open_trading_api_kis_failures_total{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q,status_code=%q,rt_cd=%q,failure=%q} %d\n",
			key.Origin, key.Mode, key.Method, key.Category, key.TRID, key.StatusCode, key.RTCD, key.Failure, m.core.Failures[key],
		)
	}

	out.WriteString("# HELP open_trading_api_kis_request_duration_seconds KIS REST call latency by category and TR.\n")
	out.WriteString("# TYPE open_trading_api_kis_request_duration_seconds histogram\n")
	for _, key := range sortHistogramKeys(m.core.Durations) {
		histogram := m.core.Durations[key]
		var cumulative uint64
		for index, bucket := range requestDurationBuckets {
			cumulative += histogram.Buckets[index]
			fmt.Fprintf(
				&out,
				"open_trading_api_kis_request_duration_seconds_bucket{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q,le=%q} %d\n",
				key.Origin, key.Mode, key.Method, key.Category, key.TRID, formatBucket(bucket), cumulative,
			)
		}
		fmt.Fprintf(
			&out,
			"open_trading_api_kis_request_duration_seconds_bucket{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q,le=%q} %d\n",
			key.Origin, key.Mode, key.Method, key.Category, key.TRID, "+Inf", histogram.Count,
		)
		fmt.Fprintf(
			&out,
			"open_trading_api_kis_request_duration_seconds_sum{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q} %.6f\n",
			key.Origin, key.Mode, key.Method, key.Category, key.TRID, histogram.Sum,
		)
		fmt.Fprintf(
			&out,
			"open_trading_api_kis_request_duration_seconds_count{origin=%q,mode=%q,method=%q,category=%q,tr_id=%q} %d\n",
			key.Origin, key.Mode, key.Method, key.Category, key.TRID, histogram.Count,
		)
	}

	if !m.core.LastObserved.IsZero() {
		out.WriteString("# HELP open_trading_api_kis_last_observed_timestamp_seconds Unix timestamp of the last observed KIS REST call.\n")
		out.WriteString("# TYPE open_trading_api_kis_last_observed_timestamp_seconds gauge\n")
		fmt.Fprintf(&out, "open_trading_api_kis_last_observed_timestamp_seconds %.0f\n", float64(m.core.LastObserved.Unix()))
	}

	return out.String()
}

func formatBucket(bucket float64) string {
	return strings.TrimRight(strings.TrimRight(fmt.Sprintf("%.2f", bucket), "0"), ".")
}
