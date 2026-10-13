package handlers

// N15-R3-2: D forming transport through the real registered handler. The
// fake core is a local httptest server; the gateway clock is pinned.
import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func n15FormingBody(t *testing.T, asOf time.Time, contract string, withBlock bool) string {
	t.Helper()
	var body map[string]any
	if err := json.Unmarshal([]byte(overseasChartExchangeResolvedBody), &body); err != nil {
		t.Fatal(err)
	}
	body["symbol"], body["exchange"], body["exchcd"], body["keysymbol"] = "AAPL", "NAS", "82", "82AAPL"
	if withBlock {
		body["session_forming"] = map[string]any{
			"contract":          contract,
			"schema_version":    1,
			"identity":          map[string]any{"schema": 1, "symbol": "AAPL", "period": "D", "trading_date": "2026-08-07", "session_code": "regular", "session_start_ts": asOf.Add(-time.Hour).Unix(), "authority_generation": strings.Repeat("a", 64)},
			"identity_key":      strings.Repeat("b", 64),
			"discard_previous":  true,
			"as_of":             asOf.Unix(),
			"forming_bar":       map[string]any{"time": 1786060800, "open": 311.0, "high": 313.0, "low": 310.0, "close": 312.0, "volume": 1000},
			"state":             "forming",
			"reason":            "provider_unsettled",
			"bar_kind":          "provider_unsettled",
			"price_basis":       "official_regular",
			"data_as_of":        nil,
			"data_as_of_reason": "provider_data_as_of_unreported",
			"valid_until":       asOf.Add(30 * time.Second).Unix(),
			"retry_at":          asOf.Add(30 * time.Second).Unix(),
		}
	}
	b, err := json.Marshal(body)
	if err != nil {
		t.Fatal(err)
	}
	return string(b)
}

func n15FormingTarget(symbol, extra string) string {
	return "/api/markets/overseas/candles/" + symbol + "?period=D&exchange=NAS" + extra
}

func n15Block(t *testing.T, out map[string]any) map[string]any {
	t.Helper()
	block, ok := out["session_forming"].(map[string]any)
	if !ok {
		t.Fatalf("session_forming missing: %#v", out["session_forming"])
	}
	return block
}

func TestN15R32FormingURLCarriesTokenListingAndIncludeToday(t *testing.T) {
	got := buildOverseasChartEngineURL("http://core", "AAPL", "82", "D", "all", 0, 20000, "", overseasChartRequestOptions{
		IncludeToday: "true", Forming: overseasSessionFormingRequestToken, ListingExchange: "NAS",
	})
	for _, want := range []string{"period=D", "exchange=82", "include_today=true", "forming=uc2_v1", "listing_exchange=NAS"} {
		if !strings.Contains(got, want) {
			t.Fatalf("%s missing %s", got, want)
		}
	}
	legacy := buildOverseasChartEngineURL("http://core", "AAPL", "82", "D", "all", 0, 20000, "")
	if strings.Contains(legacy, "forming") || strings.Contains(legacy, "listing_exchange") {
		t.Fatalf("legacy URL changed: %s", legacy)
	}
}

// Legacy callers and W/M/Y never ask for, nor receive, F.
func TestN15R32OnlyOptInDailyCarriesForming(t *testing.T) {
	base := etTime(t, "2026-08-07", 10, 0)
	pinOverseasChartClock(t, base)
	var queries []string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		queries = append(queries, r.URL.RawQuery)
		_, _ = w.Write([]byte(n15FormingBody(t, base, overseasSessionFormingContract, true)))
	}))
	defer server.Close()
	deps := &Deps{RustEngine: server.URL}
	legacy := callOverseasChart(t, deps, n15FormingTarget("N15LEG", ""))
	if _, ok := legacy["session_forming"]; ok {
		t.Fatal("legacy D request received a forming block")
	}
	weekly := callOverseasChart(t, deps, "/api/markets/overseas/candles/N15WK?period=W&exchange=NAS&forming=uc2_v1")
	if _, ok := weekly["session_forming"]; ok {
		t.Fatal("W request carried F")
	}
	for _, q := range queries {
		if strings.Contains(q, "forming=") {
			t.Fatalf("legacy/W core query asked for forming: %s", q)
		}
	}
}

// Old core -> new gateway/UI: explicit unavailable, never a guessed value.
func TestN15R32OldCoreAndContractMismatchAreUnavailable(t *testing.T) {
	base := etTime(t, "2026-08-07", 10, 0)
	pinOverseasChartClock(t, base)
	for name, body := range map[string]string{
		"core_capability_missing": n15FormingBody(t, base, overseasSessionFormingContract, false),
		"core_contract_mismatch":  n15FormingBody(t, base, "n15_f3_session_forming_v0", true),
	} {
		t.Run(name, func(t *testing.T) {
			var query string
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				query = r.URL.RawQuery
				_, _ = w.Write([]byte(body))
			}))
			defer server.Close()
			out := callOverseasChart(t, &Deps{RustEngine: server.URL}, n15FormingTarget("N15"+strings.ToUpper(name[:8]), "&forming=uc2_v1"))
			if !strings.Contains(query, "forming=uc2_v1") || !strings.Contains(query, "listing_exchange=NAS") {
				t.Fatalf("capable gateway did not ask the core: %s", query)
			}
			block := n15Block(t, out)
			if block["state"] != "unavailable" || block["reason"] != name || block["forming_bar"] != nil || block["identity"] != nil {
				t.Fatalf("unexpected block: %#v", block)
			}
			if block["gateway_contract"] != overseasSessionFormingContract || block["served_at"] != float64(base.Unix()) {
				t.Fatalf("gateway capability stamp missing: %#v", block)
			}
			if len(out["candles"].([]any)) != 1 {
				t.Fatal("base candles lost")
			}
		})
	}
}

// Go fresh and stale caches never reuse F at/after valid_until.
func TestN15R32GatewayCacheNeverServesFormingPastValidUntil(t *testing.T) {
	base := etTime(t, "2026-08-07", 10, 0)
	clock := n17Clock(t, base)
	var calls atomic.Int32
	var fail atomic.Bool
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if fail.Load() {
			w.WriteHeader(http.StatusBadGateway)
			_, _ = w.Write([]byte(`{"error":"core down"}`))
			return
		}
		now := time.Unix(0, clock.Load())
		_, _ = w.Write([]byte(n15FormingBody(t, now, overseasSessionFormingContract, true)))
	}))
	defer server.Close()
	deps := &Deps{RustEngine: server.URL}
	target := n15FormingTarget("N15CACHE", "&forming=uc2_v1")
	first := n15Block(t, callOverseasChart(t, deps, target))
	if first["forming_bar"] == nil || first["state"] != "forming" || first["served_at"] != float64(base.Unix()) {
		t.Fatalf("first F: %#v", first)
	}
	clock.Store(base.Add(29 * time.Second).UnixNano())
	hit := n15Block(t, callOverseasChart(t, deps, target))
	if calls.Load() != 1 || hit["forming_bar"] == nil || hit["served_at"] != float64(base.Add(29*time.Second).Unix()) {
		t.Fatalf("fresh hit inside valid_until: calls=%d %#v", calls.Load(), hit)
	}
	// At valid_until the base tier (120s) would still be fresh, but F is not.
	clock.Store(base.Add(30 * time.Second).UnixNano())
	refetched := n15Block(t, callOverseasChart(t, deps, target))
	if calls.Load() != 2 || refetched["as_of"] != float64(base.Add(30*time.Second).Unix()) {
		t.Fatalf("expired F served from fresh cache: calls=%d %#v", calls.Load(), refetched)
	}
	// Core down after the new F expired: stale base candles, F withdrawn.
	fail.Store(true)
	clock.Store(base.Add(61 * time.Second).UnixNano())
	out := callOverseasChart(t, deps, target)
	stale := n15Block(t, out)
	if out["stale"] != true || stale["forming_bar"] != nil || stale["state"] != "stale" || stale["reason"] != "authority_expired" || stale["data_as_of"] != nil {
		t.Fatalf("stale fallback reused F: %#v", stale)
	}
	if len(out["candles"].([]any)) != 1 {
		t.Fatal("stale base candles lost")
	}
}

// UC-4 renewals must reach the core's observation-only path every 20 seconds;
// a fresh gateway cache entry still has the old 30-second forming lifetime.
func TestUC4RenewalBypassesGatewayCacheAcrossMultipleLifetimes(t *testing.T) {
	base := etTime(t, "2026-08-07", 10, 0)
	clock := n17Clock(t, base)
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Query().Get("forming") != overseasSessionFormingRenewToken {
			t.Errorf("renewal token did not reach core: %s", r.URL.RawQuery)
		}
		calls.Add(1)
		now := time.Unix(0, clock.Load())
		_, _ = w.Write([]byte(n15FormingBody(t, now, overseasSessionFormingContract, true)))
	}))
	defer server.Close()
	deps := &Deps{RustEngine: server.URL}
	target := n15FormingTarget("UC4RENEW", "&forming="+overseasSessionFormingRenewToken)
	for i, second := range []int{0, 20, 40, 60} {
		now := base.Add(time.Duration(second) * time.Second)
		clock.Store(now.UnixNano())
		block := n15Block(t, callOverseasChart(t, deps, target))
		if calls.Load() != int32(i+1) || block["as_of"] != float64(now.Unix()) ||
			block["valid_until"] != float64(now.Add(30*time.Second).Unix()) || block["forming_bar"] == nil {
			t.Fatalf("renewal %d stopped at cache: calls=%d block=%#v", i, calls.Load(), block)
		}
	}
}

// A delayed core success past valid_until is withdrawn before it is served.
func TestN15R32LateCoreSuccessIsWithdrawn(t *testing.T) {
	base := etTime(t, "2026-08-07", 10, 0)
	clock := n17Clock(t, base)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body := n15FormingBody(t, base, overseasSessionFormingContract, true)
		clock.Store(base.Add(45 * time.Second).UnixNano())
		_, _ = w.Write([]byte(body))
	}))
	defer server.Close()
	block := n15Block(t, callOverseasChart(t, &Deps{RustEngine: server.URL}, n15FormingTarget("N15LATE", "&forming=uc2_v1")))
	if block["forming_bar"] != nil || block["state"] != "stale" || block["served_at"] != float64(base.Add(45*time.Second).Unix()) {
		t.Fatalf("late F survived: %#v", block)
	}
}

// Rollback/roll-forward: an entry of another contract version (or the legacy
// key) is never read for a forming request, so no old identity resurrects.
func TestN15R32ContractVersionedKeyNeverResurrectsOldIdentity(t *testing.T) {
	base := etTime(t, "2026-08-07", 10, 0)
	pinOverseasChartClock(t, base)
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		_, _ = w.Write([]byte(n15FormingBody(t, base, overseasSessionFormingContract, true)))
	}))
	defer server.Close()
	old := fiberMapFromJSON(t, n15FormingBody(t, base.Add(-time.Hour), overseasSessionFormingContract, true))
	old["session_forming"].(map[string]any)["identity_key"] = "old-identity"
	old["session_forming"].(map[string]any)["valid_until"] = float64(base.Add(time.Hour).Unix())
	common := []string{"ls-overseas-chart", overseasChartPayloadVersion, "82", "N15ROLL", "D", "all", "auto", "20000", "", "", "true"}
	for _, key := range []string{
		marketCacheKey(append(append([]string{}, common...), "forming=uc2_v1", "n15_f3_session_forming_v0", "NAS")...),
		marketCacheKey(common...),
	} {
		if !storeOverseasChartCacheUntil(key, "ls-overseas-chart", old, base.Add(time.Hour), base.Add(2*time.Hour)) {
			t.Fatal("seed failed")
		}
	}
	block := n15Block(t, callOverseasChart(t, &Deps{RustEngine: server.URL}, n15FormingTarget("N15ROLL", "&forming=uc2_v1")))
	if calls.Load() != 1 || block["identity_key"] == "old-identity" {
		t.Fatalf("old contract/legacy entry resurrected: calls=%d %#v", calls.Load(), block)
	}
}

func TestN15R32CoreUnreachableDiscardsPreviousForming(t *testing.T) {
	base := etTime(t, "2026-08-07", 10, 0)
	pinOverseasChartClock(t, base)
	out := callOverseasChart(t, &Deps{RustEngine: ""}, n15FormingTarget("N15DOWN", "&forming=uc2_v1"))
	block := n15Block(t, out)
	if block["reason"] != "core_unreachable" || block["identity"] != nil || block["forming_bar"] != nil || block["discard_previous"] != true {
		t.Fatalf("unreachable core: %#v", block)
	}
}

func fiberMapFromJSON(t *testing.T, raw string) map[string]any {
	t.Helper()
	var m map[string]any
	if err := json.Unmarshal([]byte(raw), &m); err != nil {
		t.Fatal(err)
	}
	return m
}

// R32-03: every gateway-synthesized block carries the full minimal shape.
func n15AssertFullShape(t *testing.T, block map[string]any) {
	t.Helper()
	for _, field := range overseasSessionFormingFields {
		if _, ok := block[field]; !ok {
			t.Errorf("minimal field %q missing: %#v", field, block)
		}
	}
	for _, field := range []string{"identity", "identity_key", "active_session", "trading_date", "next_boundary_ts",
		"forming_bar", "window_start", "window_end", "observed_one_minute_count", "verified_no_trade_count",
		"required_prefix_count", "evidence_generation", "data_as_of", "observed_at", "supply"} {
		if block[field] != nil {
			t.Errorf("%s must be null in an identity-less block: %#v", field, block[field])
		}
	}
	if block["state"] != "unavailable" || block["discard_previous"] != true || block["data_as_of_reason"] != "identity_unavailable" {
		t.Errorf("state/discard/reason contract: %#v", block)
	}
}

func TestN15R32GatewayUnavailableBlocksHaveFullMinimalShape(t *testing.T) {
	if len(overseasSessionFormingFields) != 31 {
		t.Fatalf("shape list drifted: %d", len(overseasSessionFormingFields))
	}
	base := etTime(t, "2026-08-07", 10, 0)
	pinOverseasChartClock(t, base)
	for name, body := range map[string]string{
		"core_capability_missing": n15FormingBody(t, base, overseasSessionFormingContract, false),
		"core_contract_mismatch":  n15FormingBody(t, base, "n15_f3_session_forming_v0", true),
		"core_block_invalid":      strings.Replace(n15FormingBody(t, base, overseasSessionFormingContract, true), `"valid_until"`, `"valid_untilx"`, 1),
	} {
		t.Run(name, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				_, _ = w.Write([]byte(body))
			}))
			defer server.Close()
			block := n15Block(t, callOverseasChart(t, &Deps{RustEngine: server.URL}, n15FormingTarget("N15SH"+strings.ToUpper(name[5:9]), "&forming=uc2_v1")))
			if block["reason"] != name {
				t.Fatalf("reason %v", block["reason"])
			}
			n15AssertFullShape(t, block)
		})
	}
	t.Run("core_unreachable", func(t *testing.T) {
		block := n15Block(t, callOverseasChart(t, &Deps{RustEngine: ""}, n15FormingTarget("N15SHDOWN", "&forming=uc2_v1")))
		n15AssertFullShape(t, block)
	})
}

// R32-01 residual: the serve stamp keeps its sub-second part end to end.
func TestN15R32ServeStampKeepsMilliseconds(t *testing.T) {
	base := etTime(t, "2026-08-07", 10, 0).Add(999 * time.Millisecond)
	pinOverseasChartClock(t, base)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write([]byte(n15FormingBody(t, base.Truncate(time.Second), overseasSessionFormingContract, true)))
	}))
	defer server.Close()
	block := n15Block(t, callOverseasChart(t, &Deps{RustEngine: server.URL}, n15FormingTarget("N15MS", "&forming=uc2_v1")))
	if block["served_at"] != float64(base.Unix()) || block["served_at_ms"] != float64(base.UnixMilli()) {
		t.Fatalf("serve stamp lost precision: %#v %#v", block["served_at"], block["served_at_ms"])
	}
	if int64(block["served_at_ms"].(float64))%1000 != 999 {
		t.Fatalf("sub-second part dropped: %#v", block["served_at_ms"])
	}
}

// N15-R3-3: a supply-paused block (last verified prefix) is passed through
// unchanged — state, reason, preserved window/data_as_of and the supply
// statement — and, like every F value, is withdrawn at valid_until.
func TestN15R33SupplyPausedBlockPassesThroughAndExpires(t *testing.T) {
	base := etTime(t, "2026-08-07", 3, 30)
	clock := n17Clock(t, base)
	preservedEnd := etTime(t, "2026-08-07", 3, 20).Unix()
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var body map[string]any
		if err := json.Unmarshal([]byte(n15FormingBody(t, base, overseasSessionFormingContract, true)), &body); err != nil {
			t.Fatal(err)
		}
		body["symbol"], body["keysymbol"] = "NFLX", "82NFLX"
		block := body["session_forming"].(map[string]any)
		block["identity"].(map[string]any)["symbol"] = "NFLX"
		block["identity"].(map[string]any)["session_code"] = "daytime"
		block["state"] = "supply_paused"
		block["reason"] = "last_verified_prefix"
		block["bar_kind"] = "own_feed_aggregate"
		block["price_basis"] = "raw"
		block["window_end"] = preservedEnd
		block["data_as_of"] = preservedEnd
		block["data_as_of_reason"] = nil
		block["observed_at"] = base.Unix()
		block["supply"] = map[string]any{"source": "g3203", "state": "supply_unavailable",
			"reason": "g3203_preserved_sample_daytime_supply_gap", "window_id": "nflx-20260807-daytime"}
		b, _ := json.Marshal(body)
		_, _ = w.Write(b)
	}))
	defer server.Close()
	deps := &Deps{RustEngine: server.URL}
	target := n15FormingTarget("NFLX", "&forming=uc2_v1")
	block := n15Block(t, callOverseasChart(t, deps, target))
	supply, _ := block["supply"].(map[string]any)
	if block["state"] != "supply_paused" || block["reason"] != "last_verified_prefix" || block["forming_bar"] == nil ||
		block["data_as_of"] != float64(preservedEnd) || block["window_end"] != float64(preservedEnd) ||
		supply["state"] != "supply_unavailable" || supply["source"] != "g3203" {
		t.Fatalf("paused block altered by the gateway: %#v", block)
	}
	// At the server valid_until the preserved value is withdrawn like any F.
	clock.Store(base.Add(30 * time.Second).UnixNano())
	fresh := n15Block(t, callOverseasChart(t, deps, target))
	if fresh["as_of"] != float64(base.Unix()) {
		t.Fatalf("expected a refetch with the fake core's fixed as_of: %#v", fresh)
	}
	if fresh["forming_bar"] != nil || fresh["state"] != "stale" || fresh["data_as_of"] != nil {
		t.Fatalf("expired paused value survived: %#v", fresh)
	}
}

// N15-R3-5: the after-session quote seed keeps its kind, its real capture
// time and the provider authority facts through the gateway (the display
// session is after, the price basis stays regular), a no-row/error authority
// state passes through as-is, and every F value is withdrawn at valid_until.
func TestN15R35ProviderAuthorityAndQuoteSeedPassThroughAndExpire(t *testing.T) {
	base := etTime(t, "2026-08-07", 17, 0)
	clock := n17Clock(t, base)
	captured := etTime(t, "2026-08-07", 11, 33).Unix()
	reason := "quote_seed_provisional"
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var body map[string]any
		if err := json.Unmarshal([]byte(n15FormingBody(t, base, overseasSessionFormingContract, true)), &body); err != nil {
			t.Fatal(err)
		}
		block := body["session_forming"].(map[string]any)
		block["identity"].(map[string]any)["session_code"] = "after"
		block["active_session"] = "after"
		block["bar_kind"] = "quote_seed"
		block["reason"] = reason
		block["observed_at"] = captured
		block["supply"] = map[string]any{"source": "quote_seed", "state": "unknown"}
		block["provider_authority"] = map[string]any{"display_session": "after", "price_basis_session": "regular",
			"current_bar_state": "seeded", "daily_leg": "no_row", "quote_seed": "applied", "captured_at": captured}
		if reason != "quote_seed_provisional" {
			block["state"], block["forming_bar"], block["bar_kind"] = "unavailable", nil, "provider_unsettled"
			block["provider_authority"].(map[string]any)["quote_seed"] = "error"
		}
		b, _ := json.Marshal(body)
		_, _ = w.Write(b)
	}))
	defer server.Close()
	deps := &Deps{RustEngine: server.URL}
	target := n15FormingTarget("N15R35", "&forming=uc2_v1")
	block := n15Block(t, callOverseasChart(t, deps, target))
	authority, _ := block["provider_authority"].(map[string]any)
	if block["bar_kind"] != "quote_seed" || block["reason"] != "quote_seed_provisional" ||
		block["observed_at"] != float64(captured) || block["price_basis"] != "official_regular" ||
		block["active_session"] != "after" || block["forming_bar"] == nil ||
		authority["price_basis_session"] != "regular" || authority["quote_seed"] != "applied" ||
		authority["captured_at"] != float64(captured) {
		t.Fatalf("provider seed block altered by the gateway: %#v", block)
	}
	// At valid_until the value is withdrawn; the authority facts stay facts.
	clock.Store(base.Add(30 * time.Second).UnixNano())
	expired := n15Block(t, callOverseasChart(t, deps, target))
	if expired["forming_bar"] != nil || expired["state"] != "stale" || expired["data_as_of"] != nil {
		t.Fatalf("expired provider value survived: %#v", expired)
	}
	// A quote-seed error is an authority state, passed through unchanged.
	reason = "quote_seed_error"
	clock.Store(base.Add(5 * time.Second).UnixNano())
	failed := n15Block(t, callOverseasChart(t, deps, n15FormingTarget("N15R35E", "&forming=uc2_v1")))
	failedAuthority, _ := failed["provider_authority"].(map[string]any)
	if failed["state"] != "unavailable" || failed["reason"] != "quote_seed_error" || failed["forming_bar"] != nil ||
		failedAuthority["quote_seed"] != "error" {
		t.Fatalf("seed error state altered by the gateway: %#v", failed)
	}
}

func TestUC2ValidationIntentAndObservationDTO(t *testing.T) {
	for _, intent := range []string{"reconnect", "session_transition", "periodic"} {
		u := buildOverseasChartEngineURL("http://local", "AAPL", "82", "1m", "all", 1, 100, "", overseasChartRequestOptions{Validation: intent})
		if !strings.Contains(u, "validation="+intent) {
			t.Fatalf("intent lost: %s", u)
		}
	}
	var res overseasChartEngineResponse
	raw := []byte(`{"symbol":"AAPL","desk_chart":{"api_observation":{"contract":"uc2_api_observation_v1","request_generation":7,"sessions":[{"session":"daytime"},{"session":"premarket"},{"session":"regular"},{"session":"after"}]}},"chart_observation":{"contract":"uc2_api_observation_v1","request_generation":7}}`)
	if err := json.Unmarshal(raw, &res); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(res.ChartObservation), `"request_generation":7`) {
		t.Fatalf("observation dropped: %s", res.ChartObservation)
	}
	var desk map[string]any
	if err := json.Unmarshal(res.DeskChart, &desk); err != nil {
		t.Fatal(err)
	}
	var expired map[string]any
	if err := json.Unmarshal(overseasDeskChartExpired(desk).(json.RawMessage), &expired); err != nil {
		t.Fatal(err)
	}
	if expired["api_observation"] != nil {
		t.Fatal("expired response retained socket authority")
	}
}
