package handlers

import (
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestN14A2MarketCalendarProxyPreservesUnverifiedAndTypedStatus(t *testing.T) {
	var calls atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.Method != http.MethodGet || r.URL.Path != "/api/market-calendar" {
			t.Fatalf("unexpected upstream request %s %s", r.Method, r.URL.Path)
		}
		if r.URL.Query().Get("market") != strings.ToLower(r.URL.Query().Get("market")) || r.URL.Query().Get("venue") != strings.ToLower(r.URL.Query().Get("venue")) {
			t.Fatalf("query was not canonicalized: %s", r.URL.RawQuery)
		}
		if r.URL.Query().Get("date") == "2026-09-20" {
			w.WriteHeader(http.StatusServiceUnavailable)
			_, _ = io.WriteString(w, `{"status":"error","reason":"calendar_reader_unavailable"}`)
			return
		}
		if r.URL.Query().Get("market") == "kr" {
			if r.URL.Query().Get("timeframe") != "W" {
				t.Errorf("period query lost: %s", r.URL.RawQuery)
			}
			_, _ = io.WriteString(w, `{"state":"confirmed_open","target_period_closed":false}`)
			return
		}
		_, _ = io.WriteString(w, `{"schema_version":1,"market":"us","venue":"regular","date":"20260919","state":"unverified"}`)
	}))
	defer upstream.Close()

	app := fiber.New()
	RegisterMarketCalendarQuery(app.Group("/api"), &Deps{RustEngine: upstream.URL})
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/market-calendar?market=us&date=20260919", nil))
	if err != nil {
		t.Fatal(err)
	}
	body, _ := io.ReadAll(response.Body)
	response.Body.Close()
	if response.StatusCode != http.StatusOK || !strings.Contains(string(body), `"state":"unverified"`) {
		t.Fatalf("unverified projection changed: status=%d body=%s", response.StatusCode, body)
	}
	response, _ = app.Test(httptest.NewRequest(http.MethodGet, "/api/market-calendar?market=US&venue=REGULAR&date=2026-09-20", nil))
	response.Body.Close()
	if response.StatusCode != http.StatusServiceUnavailable {
		t.Fatalf("typed upstream status changed: %d", response.StatusCode)
	}
	response, err = app.Test(httptest.NewRequest(http.MethodGet, "/api/market-calendar?market=kr&venue=krx&date=20261012&timeframe=W", nil))
	if err != nil {
		t.Fatal(err)
	}
	body, _ = io.ReadAll(response.Body)
	response.Body.Close()
	if response.StatusCode != http.StatusOK || !strings.Contains(string(body), `"target_period_closed":false`) {
		t.Fatalf("period projection changed: status=%d body=%s", response.StatusCode, body)
	}
	if calls.Load() != 3 {
		t.Fatalf("upstream calls=%d", calls.Load())
	}
}

func TestN14A2MarketCalendarProxyRejectsAnythingOutsideFixedQuery(t *testing.T) {
	var calls atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		_, _ = io.WriteString(w, `{}`)
	}))
	defer upstream.Close()
	app := fiber.New()
	RegisterMarketCalendarQuery(app.Group("/api"), &Deps{RustEngine: upstream.URL})
	for _, query := range []string{
		"market=kr&date=20260919", "market=kr&venue=unified&date=20260919",
		"market=us&venue=nxt&date=20260919", "market=us&date=20260230",
		"market=us&date=20260919&path=/private", "market=us&date=20260919&date=20260920",
		"market=us&date=20260919&timeframe=W", "market=kr&venue=krx&date=20261012&timeframe=D",
	} {
		response, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/market-calendar?"+query, nil))
		if err != nil {
			t.Fatal(err)
		}
		response.Body.Close()
		if response.StatusCode != http.StatusBadRequest {
			t.Fatalf("%q status=%d", query, response.StatusCode)
		}
	}
	if calls.Load() != 0 {
		t.Fatalf("invalid query reached upstream %d times", calls.Load())
	}
}
