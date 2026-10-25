package handlers

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestBacktestUserMessagesKeepFailureStatus(t *testing.T) {
	app := fiber.New()
	app.Use(StandardizeHTTPErrors)
	deps := &Deps{DataRoot: t.TempDir()}
	RegisterBacktest(app.Group("/api/backtest"), deps)
	app.Get("/api/symbols/overseas/search", lsOverseasSymbolSearchHandler(&lsOverseasSymbolStore{root: t.TempDir()}))
	RegisterSymbols(app.Group("/api/symbols"), deps)
	RegisterFiles(app.Group("/api/files"), deps)
	control, _ := newTestOperatorControl(t)
	ops := app.Group("/api/system/ops", control.RequireOperator)
	ops.Get("/probe", func(c *fiber.Ctx) error { return c.SendStatus(204) })
	for _, tc := range []struct {
		method, path, body string
		status             int
		code, message      string
	}{
		{"GET", "/api/backtest/lean-fixture/factsheet.pdf", "", 400, "invalid_request", "이 실행 결과는 성과 보고서(PDF)를 지원하지 않습니다. 다른 실행 결과를 선택해 주세요."},
		{"GET", "/api/symbols/999999", "", 404, "not_found", "종목을 찾을 수 없습니다. 종목 코드를 확인해 주세요."},
		{"GET", "/api/symbols/overseas/search?q=UNMATCHABLE987", "", 502, "upstream_error", "미국 주식 종목 목록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요."},
		{"GET", "/api/files/templates/missing", "", 404, "not_found", "전략 예시 파일을 찾을 수 없습니다. 목록을 새로고침해 주세요."},
		{"POST", "/api/files/export", `{}`, 400, "invalid_request", "전략 파일 내용이 비어 있습니다. 전략을 선택하거나 파일을 다시 올려 주세요."},
		{"GET", "/api/system/ops/probe", "", 401, "unauthorized", "운영자 인증이 필요합니다. 운영자 토큰을 입력해 주세요."},
	} {
		t.Run(tc.path, func(t *testing.T) {
			req := httptest.NewRequest(tc.method, tc.path, bytes.NewBufferString(tc.body))
			req.Header.Set("Content-Type", "application/json")
			resp, err := app.Test(req)
			if err != nil {
				t.Fatal(err)
			}
			defer resp.Body.Close()
			var got httpErrorEnvelope
			if err := json.NewDecoder(resp.Body).Decode(&got); err != nil {
				t.Fatal(err)
			}
			if resp.StatusCode != tc.status || got.Code != tc.code || got.Message != tc.message {
				t.Fatalf("status=%d body=%+v", resp.StatusCode, got)
			}
		})
	}
	// Wrong credentials still fail; the new text must not change authorization.
	req := httptest.NewRequest(http.MethodGet, "/api/system/ops/probe", nil)
	req.Header.Set("Authorization", "Bearer wrong-fixture")
	resp, err := app.Test(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	var got httpErrorEnvelope
	if err := json.NewDecoder(resp.Body).Decode(&got); err != nil {
		t.Fatal(err)
	}
	if resp.StatusCode != 401 || got.Code != "unauthorized" || got.Message != "운영자 인증에 실패했습니다. 운영자 토큰을 확인해 주세요." {
		t.Fatalf("status=%d body=%+v", resp.StatusCode, got)
	}
}
