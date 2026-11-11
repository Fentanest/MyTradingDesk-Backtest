package main

import (
	"context"
	"encoding/json"
	"net/http"
	"testing"
	"time"
)

func TestCAL0hDomesticPeriodsSendOnWeekday(t *testing.T) {
	for _, venue := range []string{"K", "N"} {
		for _, period := range []string{"3", "4", "5"} {
			t.Run(venue+period, func(t *testing.T) {
				egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
					if r.URL.Path == "/oauth2/token" {
						_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
						return
					}
					_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
				})
				egress.now = func() time.Time { return time.Date(2026, 9, 30, 12, 0, 0, 0, time.UTC) }
				req := executeFixture("t8451", "background", map[string]any{
					"t8451InBlock": map[string]any{"shcode": "005930", "gubun": period, "exchgubun": venue},
				})
				result, err := egress.Execute(context.Background(), req)
				if err != nil || result.Result != "success" || result.Attempts != 1 {
					t.Fatalf("weekday domestic send: result=%+v error=%v", result, err)
				}
			})
		}
	}
}

func TestPeriodTransportDoesNotRequireWeekendWindow(t *testing.T) {
	for _, venue := range []string{"U"} {
		req := executeFixture("t8451", "background", map[string]any{
			"t8451InBlock": map[string]any{"gubun": "3", "exchgubun": venue},
		})
		if err := validateExecuteRequest(req, officialTRContracts()[req.TR]); err != nil {
			t.Fatalf("valid venue %q refused without window: %v", venue, err)
		}
	}
	for _, period := range []string{"3", "4", "5"} {
		req := n14DRequest(nil)
		req.Body, _ = json.Marshal(map[string]any{"g3204InBlock": map[string]any{"gubun": period}})
		if err := validateExecuteRequest(req, officialTRContracts()[req.TR]); err != nil {
			t.Fatalf("US period %s refused without window: %v", period, err)
		}
	}
}
