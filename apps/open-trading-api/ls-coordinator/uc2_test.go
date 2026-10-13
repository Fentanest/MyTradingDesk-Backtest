package main

import (
	"context"
	"net/http"
	"sync/atomic"
	"testing"
)

func TestUC2ChartPhysicalSingleAttemptAndOtherConsumersProgress(t *testing.T) {
	for _, tr := range []string{"g3203", "g3204"} {
		t.Run(tr, func(t *testing.T) {
			var calls atomic.Int64
			egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path == "/oauth2/token" {
					_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
					return
				}
				calls.Add(1)
				w.WriteHeader(503)
				_, _ = w.Write([]byte(`{"rsp_cd":"IGW00201"}`))
			})
			req := executeFixture(tr, "interactive-market-data", map[string]any{tr + "InBlock": map[string]any{"symbol": "AAPL", "exchcd": "82"}})
			req.MaxPhysicalAttempts = 1
			result, err := egress.Execute(context.Background(), req)
			if err != nil || result.Attempts != 1 || calls.Load() != 1 {
				t.Fatalf("validation single send: result=%+v err=%v physical=%d", result, err, calls.Load())
			}
			// Ordinary consumers still have their existing retry policy.
			req.RequestID += "-ordinary"
			req.LogicalWorkID += "-ordinary"
			req.MaxPhysicalAttempts = 0
			result, err = egress.Execute(context.Background(), req)
			if err != nil || result.Attempts != 3 || calls.Load() != 4 {
				t.Fatalf("other consumer retries: result=%+v err=%v physical=%d", result, err, calls.Load())
			}
		})
	}
}
