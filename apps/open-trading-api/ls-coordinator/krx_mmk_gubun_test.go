package main

import (
	"context"
	"encoding/json"
	"net/http"
	"strings"
	"sync/atomic"
	"testing"
)

// docs/broker-apis LS t8412/t8452: krx_mmk_gubun 은 2026-10-22 부터 필수 1자리 입력이다
// ('Y' 정규장, 공백 등 그 밖은 전체). 항목이 없거나 자릿수가 틀린 요청은 보내기 전에 거절한다.
func TestMinuteChartRequiresKrxMmkGubunBeforeSend(t *testing.T) {
	for _, tr := range []string{"t8412", "t8452"} {
		for _, bad := range []map[string]any{
			{"shcode": "005930", "ncnt": 1},
			{"shcode": "005930", "ncnt": 1, "krx_mmk_gubun": ""},
			{"shcode": "005930", "ncnt": 1, "krx_mmk_gubun": "YY"},
			{"shcode": "005930", "ncnt": 1, "krx_mmk_gubun": 1},
		} {
			req := executeFixture(tr, "background", map[string]any{tr + "InBlock": bad})
			req.Caller = "repair-w2"
			if err := validateExecuteRequest(req, officialTRContracts()[tr]); err == nil {
				t.Errorf("%s body %v without a valid krx_mmk_gubun was accepted", tr, bad)
			}
		}
		for _, gubun := range []string{"Y", " "} {
			req := executeFixture(tr, "background", map[string]any{
				tr + "InBlock": map[string]any{"shcode": "005930", "ncnt": 1, "krx_mmk_gubun": gubun},
			})
			req.Caller = "repair-w2"
			if err := validateExecuteRequest(req, officialTRContracts()[tr]); err != nil {
				t.Errorf("%s krx_mmk_gubun %q rejected: %v", tr, gubun, err)
			}
		}
	}
}

// This runs the real egress entry point; a malformed body cannot even fetch OAuth.
func TestMinuteChartMissingKrxMmkGubunSendsNothing(t *testing.T) {
	var chartCalls atomic.Int64
	egress, requests := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
			return
		}
		chartCalls.Add(1)
		var body map[string]map[string]any
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
			t.Error(err)
		}
		tr := r.Header.Get("tr_cd")
		if body[tr+"InBlock"]["krx_mmk_gubun"] != "Y" {
			t.Errorf("invalid chart input reached transport: %s %+v", tr, body)
		}
		w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	if err := egress.Ready(); err != nil {
		t.Fatal(err)
	}
	for _, tr := range []string{"t8412", "t8452"} {
		valid := executeFixture(tr, "background", map[string]any{tr + "InBlock": map[string]any{"shcode": "005930", "ncnt": 1, "krx_mmk_gubun": "Y"}})
		valid.Caller = "repair-w2"
		valid.RequestID = "valid-" + tr
		result, err := egress.Execute(context.Background(), valid)
		if err != nil || result.Result != "success" {
			t.Fatalf("positive chart admission failed: %+v %v", result, err)
		}
		before := requests.Load()
		req := executeFixture(tr, "background", map[string]any{tr + "InBlock": map[string]any{"shcode": "005930", "ncnt": 1}})
		req.Caller = "repair-w2"
		req.RequestID = "missing-" + tr
		if _, err := egress.Execute(context.Background(), req); err == nil || !strings.Contains(err.Error(), "krx_mmk_gubun") {
			t.Errorf("%s did not reject the actual missing input: %v", tr, err)
		}
		if requests.Load() != before {
			t.Fatalf("%s missing input sent transport requests", tr)
		}
	}
	if chartCalls.Load() != 2 {
		t.Fatalf("expected two valid positive controls, got %d", chartCalls.Load())
	}
}
