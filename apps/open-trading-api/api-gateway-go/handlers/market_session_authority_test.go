package handlers

import (
	"encoding/json"
	"fmt"
	"github.com/gofiber/fiber/v2"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

// B1 tests register the actual route against loopback core responses, never a broker.

func b1Fixtures(t *testing.T) []struct {
	ID       string         `json:"id"`
	Response map[string]any `json:"response"`
} {
	t.Helper()
	raw, err := os.ReadFile("../../contracts/fixtures/session-authority-v1/wire.json")
	if err != nil {
		t.Fatal(err)
	}
	var v struct {
		Cases []struct {
			ID       string         `json:"id"`
			Response map[string]any `json:"response"`
		} `json:"cases"`
	}
	if err = json.Unmarshal(raw, &v); err != nil {
		t.Fatal(err)
	}
	if len(v.Cases) != 5 {
		t.Fatal(len(v.Cases))
	}
	return v.Cases
}
func TestN15SessionAuthorityWireAndNullable(t *testing.T) {
	for _, c := range b1Fixtures(t) {
		t.Run(c.ID, func(t *testing.T) {
			raw, _ := json.Marshal(c.Response)
			if _, _, ok := validSessionAuthority(raw, "NAS"); !ok {
				t.Fatal(string(raw))
			}
		})
	}
	base := b1Fixtures(t)[0].Response
	for key, value := range map[string]any{"schema_version": 2, "market": "kr", "exchange": "NYS", "state": "future", "reason": "", "as_of": nil, "valid_until": base["as_of"], "active_session": nil, "session_start_ts": nil, "trading_date": "2026-02-30", "calendar_state": "confirmed_closed", "basis": "rule_projected", "slot_generation": "", "calendar_generation": nil, "authority_generation": nil} {
		t.Run(key, func(t *testing.T) {
			v := map[string]any{}
			for k, x := range base {
				v[k] = x
			}
			v[key] = value
			raw, _ := json.Marshal(v)
			if _, _, ok := validSessionAuthority(raw, "NAS"); ok {
				t.Fatal("invalid accepted", string(raw))
			}
		})
	}
	for key := range base {
		v := map[string]any{}
		for k, x := range base {
			v[k] = x
		}
		delete(v, key)
		raw, _ := json.Marshal(v)
		if _, _, ok := validSessionAuthority(raw, "NAS"); ok {
			t.Fatal("missing accepted", key)
		}
	}
}
func TestN15SessionAuthorityActualRoutePassFailureAndNoCache(t *testing.T) {
	response := b1Fixtures(t)[0].Response
	raw, _ := json.Marshal(response)
	var calls atomic.Int32
	var mode atomic.Int32
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.URL.Path != "/api/overseas/session-authority" || r.URL.Query().Get("exchange") == "" || r.URL.Query().Has("symbol") {
			t.Error(r.URL)
		}
		switch mode.Load() {
		case 1:
			w.WriteHeader(404)
		case 2:
			_, _ = w.Write([]byte(`{"state":"closed"}`))
		case 3:
			_, _ = w.Write([]byte(strings.Repeat(" ", 65537)))
		default:
			_, _ = w.Write(raw)
		}
	}))
	defer core.Close()
	now := time.Unix(int64(response["as_of"].(float64))+1, 0)
	app := fiber.New()
	registerSessionAuthority(app.Group("/api/markets/overseas"), core.URL, core.Client(), func() time.Time { return now })
	get := func(exchange string, want int) []byte {
		t.Helper()
		r, e := app.Test(httptest.NewRequest("GET", "/api/markets/overseas/session-authority?exchange="+exchange, nil))
		if e != nil {
			t.Fatal(e)
		}
		defer r.Body.Close()
		b, _ := io.ReadAll(r.Body)
		if r.StatusCode != want || r.Header.Get("Cache-Control") != "no-store" {
			t.Fatalf("status=%d body=%s", r.StatusCode, b)
		}
		return b
	}
	for i := 0; i < 2; i++ {
		if string(get("NAS", 200)) != string(raw) {
			t.Fatal("response bytes changed")
		}
	}
	if calls.Load() != 2 {
		t.Fatal("cached authority")
	}
	before := calls.Load()
	get("unknown", 400)
	if calls.Load() != before {
		t.Fatal("invalid exchange forwarded")
	}
	for _, m := range []int32{1, 2, 3} {
		mode.Store(m)
		b := get("NAS", 503)
		if strings.Contains(string(b), "as_of") {
			t.Fatal("fabricated server clock")
		}
	}
	mode.Store(0)
	now = time.Unix(int64(response["valid_until"].(float64)), 0)
	get("NAS", 503)
	now = time.Unix(int64(response["as_of"].(float64))-1, 0)
	get("NAS", 503)
}

func TestN15SessionAuthorityTransitClockAndFailure(t *testing.T) {
	response := b1Fixtures(t)[0].Response
	raw, _ := json.Marshal(response)
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) { _, _ = w.Write(raw) }))
	defer core.Close()
	at := int64(response["as_of"].(float64))
	for _, step := range []time.Duration{31 * time.Second, -time.Second} {
		calls := 0
		app := fiber.New()
		registerSessionAuthority(app.Group("/api/markets/overseas"), core.URL, core.Client(), func() time.Time {
			calls++
			if calls == 1 {
				return time.Unix(at, 0)
			}
			return time.Unix(at, 0).Add(step)
		})
		r, err := app.Test(httptest.NewRequest("GET", "/api/markets/overseas/session-authority?exchange=NAS", nil))
		if err != nil {
			t.Fatal(err)
		}
		r.Body.Close()
		if r.StatusCode != 503 {
			t.Fatal(r.StatusCode)
		}
	}
	closed := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {}))
	closed.Close()
	app := fiber.New()
	registerSessionAuthority(app.Group("/api/markets/overseas"), closed.URL, closed.Client(), time.Now)
	r, err := app.Test(httptest.NewRequest("GET", "/api/markets/overseas/session-authority?exchange=NAS", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer r.Body.Close()
	if r.StatusCode != 503 {
		t.Fatal(r.StatusCode)
	}
}

func (c n6Calendar) MarketLiveEntry(market, venue, date string) (marketCalendarLedgerEntry, error) {
	state := c.state[venue]
	if state == "Unknown" {
		return marketCalendarLedgerEntry{}, fmt.Errorf("calendar_unverified")
	}
	e := marketCalendarLedgerEntry{Market: market, Venue: venue, Date: date, State: calendarRuleOpen, Basis: "rule_projected"}
	if state == "KnownClosed" {
		e.State = calendarRuleClosed
	}
	e.Proof.ProofID = "test-proof"
	return e, nil
}

type n6Calendar struct{ state map[string]string }

func TestN6ConfirmationScopeKRAndUSDST(t *testing.T) {
	authority := &OrderAuthority{Calendar: n6Calendar{}}
	for _, tc := range []struct {
		market, left, right string
		equal               bool
	}{{"kr", "2026-09-04T07:59:59+09:00", "2026-09-04T08:00:00+09:00", false}, {"us", "2026-09-03T19:59:59-04:00", "2026-09-03T20:00:00-04:00", true}, {"us", "2026-09-04T03:59:59-04:00", "2026-09-04T04:00:00-04:00", false}, {"us", "2026-03-08T01:30:00-05:00", "2026-03-08T03:30:00-04:00", true}, {"us", "2026-11-01T01:30:00-04:00", "2026-11-01T01:30:00-05:00", true}} {
		left, _ := time.Parse(time.RFC3339, tc.left)
		right, _ := time.Parse(time.RFC3339, tc.right)
		a, b := authority.Session(tc.market, left), authority.Session(tc.market, right)
		if (a.ConfirmationScopeID == b.ConfirmationScopeID) != tc.equal {
			t.Fatalf("%+v scopes %s/%s", tc, a.ConfirmationScopeID, b.ConfirmationScopeID)
		}
	}
}
