package kis

import (
	"context"
	"errors"
	"io"
	"net/http"
	"strings"
	"testing"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

type healthTransport func(*http.Request) (*http.Response, error)

func (f healthTransport) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

type healthReadFailure struct{}

func (healthReadFailure) Read([]byte) (int, error) { return 0, io.ErrUnexpectedEOF }
func (healthReadFailure) Close() error             { return nil }

func TestOBSPhysicalBoundaryAndOutcomes(t *testing.T) {
	for _, outcome := range []string{"success", "transport_failure", "read_failure", "http_failure", "broker_failure", "schema_failure"} {
		t.Run(outcome, func(t *testing.T) {
			dir := t.TempDir()
			mk4bSeed(t, dir, "fixture")
			c := NewClient(auth.NewManagerWithTokenCache(&config.Config{MyApp: "fixture", MySec: "fixture", ProdUrl: "http://fixture.invalid"}, dir))
			entered, release := make(chan struct{}), make(chan struct{})
			c.http.Transport = healthTransport(func(*http.Request) (*http.Response, error) {
				close(entered)
				<-release
				if outcome == "transport_failure" {
					return nil, errors.New("fixture transport")
				}
				status, body := 200, `{"rt_cd":"0"}`
				if outcome == "http_failure" {
					status = 503
				}
				if outcome == "broker_failure" {
					body = `{"rt_cd":"1"}`
				}
				if outcome == "schema_failure" {
					body = `{}`
				}
				reader := io.NopCloser(strings.NewReader(body))
				if outcome == "read_failure" {
					reader = healthReadFailure{}
				}
				return &http.Response{StatusCode: status, Header: make(http.Header), Body: reader}, nil
			})
			ctx := auth.WithKISOrigin(context.Background(), "ingestion")
			call := func(hook func() error) error {
				_, _, err := c.CallWithHeadersLimitBeforeSend(ctx, "fixture", "prod", "GET", mk4KR,
					"FHKST03010100", map[string]string{"FID_PERIOD_DIV_CODE": "D"}, nil, nil, 1, hook)
				return err
			}
			denied := errors.New("admission denied")
			if err := call(func() error { return denied }); !errors.Is(err, denied) {
				t.Fatal(err)
			}
			if c.metrics.sendAttempts != 0 {
				t.Fatal("pre-send rejection counted")
			}
			done := make(chan error, 1)
			go func() { done <- call(nil) }()
			<-entered
			snapshot := c.Metrics()
			if !strings.Contains(snapshot, "business_send_attempts_total 1\n") || !strings.Contains(snapshot, "business_send_inflight 1\n") {
				t.Fatal("inflight attempt not exposed")
			}
			close(release)
			err := <-done
			if (err == nil) != (outcome == "success") {
				t.Fatalf("outcome=%s err=%v", outcome, err)
			}
			if c.metrics.sendAttempts != 1 || c.metrics.sendInflight != 0 || c.metrics.sendResults[outcome] != 1 || c.metrics.unboundedAttempts != 0 {
				t.Fatal("attempt/completion conservation failed")
			}
			if strings.Contains(c.Metrics(), "fixture") {
				t.Fatal("request or credential leaked")
			}
		})
	}
}

func TestOBSGenerationAndIdleSnapshot(t *testing.T) {
	a, b := newMetricsCollector(), newMetricsCollector()
	if a.generation == b.generation || a.generation == "" {
		t.Fatal("generation reused")
	}
	raw := a.render()
	for _, want := range []string{"business_send_attempts_total 0\n", "business_send_inflight 0\n", `business_send_results_total{result="success"} 0`} {
		if !strings.Contains(raw, want) {
			t.Fatal("missing initial counter", want)
		}
	}
	a.beginSend(false)
	a.finishSend("success")
	if a.unboundedAttempts != 1 {
		t.Fatal("redirect/retry capable transport not marked")
	}
}
