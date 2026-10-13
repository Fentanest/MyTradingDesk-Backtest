package handlers

// AX-2 transport regressions use the registered gateway and an offline core.
import (
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"net/url"
	"reflect"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func ax2Body(t *testing.T, now time.Time, period, state, reason string, renewal bool) map[string]any {
	t.Helper()
	body := fiberMapFromJSON(t, n15FormingBody(t, now, overseasSessionFormingContract, false))
	body["period"] = period
	bar := map[string]any{"time": 1786060800, "open": 311.0, "high": 314.0, "low": 310.0, "close": 313.0, "volume": 1000}
	body["session_forming"] = map[string]any{
		"contract": overseasAXContract, "capability": overseasAXContract, "schema_version": 1,
		"identity_key": "ax-identity", "config_hash": "config-1", "discard_previous": true,
		"period": period, "trading_date": "2026-08-07", "period_bucket_start": "2026-08-03",
		"request_generation": 7, "evidence_generation": 5, "regular_revision": "regular-1",
		"state": state, "notice_key": "after_feed_missing_retained", "reason": reason, "query_outcome": reason,
		"forming_bar": bar, "display": map[string]any{"kind": "after_extended_regular", "ohlcv": bar},
		"regular_base": bar, "regular_daily": bar, "volume_policy": "provider_daily_only",
		"after_observation_asof": now.Add(-5 * time.Minute).Unix(), "as_of": now.Unix(), "valid_until": now.Add(30 * time.Second).Unix(),
		"supply_end_boundary": now.Add(time.Minute).Unix(), "effective_supply_end": now.Add(time.Minute).Unix(),
		"supply_ended": state == "after_supply_ended", "session_end": now.Add(time.Hour).Unix(),
		"observation_valid_until": now.Add(time.Minute).Unix(), "last_trade_minute": now.Add(-time.Minute).Unix(),
		"socket_eligible": false, "socket_preserve": true, "socket_absorb_before": now.Add(-time.Minute).Unix(),
		"socket_start_inclusive": now.Unix(), "socket_end_exclusive": now.Add(time.Minute).Unix(),
		"notice_params":     map[string]any{"boundary_new_york": "2026-08-07T18:00:00-04:00", "boundary_seoul": "2026-08-08T07:00:00+09:00"},
		"future_core_field": map[string]any{"preserved": true},
	}
	if renewal {
		body["base_unchanged"] = true
		delete(body, "candles")
	}
	return body
}

func ax2Write(t *testing.T, w http.ResponseWriter, body map[string]any) {
	t.Helper()
	if err := json.NewEncoder(w).Encode(body); err != nil {
		t.Error(err)
	}
}

func ax2Target(symbol, period, token, client string) string {
	return fmt.Sprintf("/api/markets/overseas/candles/%s?period=%s&exchange=NAS&forming=%s&forming_client_id=%s", symbol, period, token, url.QueryEscape(client))
}

func TestAX2PeriodsTokensAndOpenCoreFields(t *testing.T) {
	now := etTime(t, "2026-08-07", 17, 0)
	pinOverseasChartClock(t, now)
	for _, period := range []string{"D", "W", "M", "Y"} {
		for _, token := range []string{overseasAXContract, overseasAXRenewToken} {
			for _, state := range []string{"after_extended", "after_retained", "after_supply_ended", "regular"} {
				t.Run(period+"/"+token+"/"+state, func(t *testing.T) {
					body := ax2Body(t, now, period, state, "after_ext_budget_exhausted", token == overseasAXRenewToken)
					expectedJSON, _ := json.Marshal(body["session_forming"])
					var expected map[string]any
					_ = json.Unmarshal(expectedJSON, &expected)
					server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
						q := r.URL.Query()
						if q.Get("forming") != token || q.Get("period") != period || q.Get("listing_exchange") != "NAS" || q.Get("forming_client_id") != "tab-AX_2" || q.Get("include_today") != "true" {
							t.Errorf("request contract changed: %s", r.URL.RawQuery)
						}
						ax2Write(t, w, body)
					}))
					defer server.Close()
					out := callOverseasChart(t, &Deps{RustEngine: server.URL}, ax2Target("AX2"+period, period, token, "tab-AX_2"))
					block := n15Block(t, out)
					for k, v := range expected {
						if !reflect.DeepEqual(block[k], v) {
							t.Errorf("core field %s changed: got %#v want %#v", k, block[k], v)
						}
					}
					if block["gateway_contract"] != overseasAXContract || block["served_at_ms"] != float64(now.UnixMilli()) {
						t.Fatalf("AX stamp missing: %#v", block)
					}
					if token == overseasAXRenewToken {
						if _, ok := out["candles"]; ok || out["base_unchanged"] != true {
							t.Fatalf("renewal replaced official array: %#v", out)
						}
					} else if len(out["candles"].([]any)) != 1 {
						t.Fatal("official candles changed")
					}
				})
			}
		}
	}
}

func TestAX2RenewalAlwaysForwardsWithoutFetchOrCacheWrite(t *testing.T) {
	now := etTime(t, "2026-08-07", 17, 0)
	clock := n17Clock(t, now)
	var calls, prefixQueries atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		renew := r.URL.Query().Get("forming") == overseasAXRenewToken
		if !renew {
			prefixQueries.Add(1)
		}
		body := ax2Body(t, time.Unix(0, clock.Load()), "W", "after_retained", "after_ext_fetch_failed", renew)
		body["session_forming"].(map[string]any)["after_observation_asof"] = now.Add(-5 * time.Minute).Unix()
		ax2Write(t, w, body)
	}))
	defer server.Close()
	deps := &Deps{RustEngine: server.URL}
	for i, second := range []int{0, 20, 40, 60} {
		clock.Store(now.Add(time.Duration(second) * time.Second).UnixNano())
		block := n15Block(t, callOverseasChart(t, deps, ax2Target("AX2RENEW", "W", overseasAXRenewToken, "renew-tab")))
		if calls.Load() != int32(i+1) || prefixQueries.Load() != 0 || block["after_observation_asof"] != float64(now.Add(-5*time.Minute).Unix()) || block["reason"] != "after_ext_fetch_failed" {
			t.Fatalf("renewal changed observation or fetched: calls=%d prefix=%d block=%#v", calls.Load(), prefixQueries.Load(), block)
		}
	}
	marketDataCache.mu.RLock()
	defer marketDataCache.mu.RUnlock()
	for key := range marketDataCache.items {
		if strings.Contains(key, "|AX2RENEW|") {
			t.Fatalf("renewal wrote gateway cache: %s", key)
		}
	}
}

func TestAX2AuthorityExpiryWithdrawsDisplayAndSocketOnLateAndFallbackPaths(t *testing.T) {
	for _, late := range []bool{false, true} {
		t.Run(fmt.Sprint(late), func(t *testing.T) {
			now := etTime(t, "2026-08-07", 17, 0)
			clock := n17Clock(t, now)
			var down atomic.Bool
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if down.Load() {
					w.WriteHeader(http.StatusBadGateway)
					return
				}
				if late {
					clock.Store(now.Add(30 * time.Second).UnixNano())
				}
				ax2Write(t, w, ax2Body(t, now, "Y", "after_supply_ended", "after_supply_ended", false))
			}))
			defer server.Close()
			deps := &Deps{RustEngine: server.URL}
			target := ax2Target(fmt.Sprintf("AX2EXP%v", late), "Y", overseasAXContract, "expiry-tab")
			out := callOverseasChart(t, deps, target)
			if !late {
				clock.Store(now.Add(29 * time.Second).UnixNano())
				down.Store(true)
				inside := n15Block(t, callOverseasChart(t, deps, target))
				if inside["forming_bar"] == nil || inside["socket_preserve"] != true {
					t.Fatal("valid retained authority lost")
				}
				clock.Store(now.Add(30 * time.Second).UnixNano())
				out = callOverseasChart(t, deps, target)
			}
			block := n15Block(t, out)
			if block["state"] != "regular" || block["reason"] != "response_expired" || block["forming_bar"] != nil || block["display"] != nil || block["socket_preserve"] != false || block["socket_eligible"] != false || block["discard_previous"] != true || block["valid_until"] != float64(now.Add(30*time.Second).Unix()) {
				t.Fatalf("expired extension survived: %#v", block)
			}
			if len(out["candles"].([]any)) != 1 {
				t.Fatal("expiry changed official candles")
			}
		})
	}
}

func TestAX2OldCoreAndUnnegotiatedPeriodsKeepUCBehavior(t *testing.T) {
	now := etTime(t, "2026-08-07", 17, 0)
	pinOverseasChartClock(t, now)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body := fiberMapFromJSON(t, n15FormingBody(t, now, overseasSessionFormingContract, true))
		block := body["session_forming"].(map[string]any)
		block["state"], block["reason"], block["forming_bar"] = "unavailable", "unsupported_forming_request", nil
		ax2Write(t, w, body)
	}))
	defer server.Close()
	deps := &Deps{RustEngine: server.URL}
	for _, period := range []string{"D", "W", "M", "Y"} {
		block := n15Block(t, callOverseasChart(t, deps, ax2Target("AX2OLD"+period, period, overseasAXContract, "old-tab")))
		if block["contract"] != overseasSessionFormingContract || block["gateway_contract"] != overseasSessionFormingContract || block["reason"] != "unsupported_forming_request" || block["forming_bar"] != nil || block["capability"] != nil {
			t.Fatalf("old core reinterpreted as AX: %#v", block)
		}
	}
	for _, period := range []string{"W", "M", "Y", "1m"} {
		out := callOverseasChart(t, deps, ax2Target("AX2UC"+period, period, overseasSessionFormingRequestToken, "old-tab"))
		if _, ok := out["session_forming"]; ok {
			t.Fatalf("UC widened to %s", period)
		}
	}
}

func TestAX2ResponseCacheSeparatesTerminationAndRejectsOlderGeneration(t *testing.T) {
	now := etTime(t, "2026-08-07", 17, 0)
	pinOverseasChartClock(t, now)
	key := "ax2-unit-cache"
	first := ax2Body(t, now, "D", "after_extended", "after_complete_rows", false)["session_forming"].(map[string]any)
	first["request_generation"] = float64(20)
	ended := ax2Body(t, now, "D", "after_supply_ended", "after_supply_ended", false)["session_forming"].(map[string]any)
	ended["request_generation"] = float64(21)
	if overseasAXResponseCacheKey(key, first) == overseasAXResponseCacheKey(key, ended) {
		t.Fatal("ended and live cache keys collided")
	}
	for _, block := range []map[string]any{first, ended} {
		if !storeOverseasAXCache(key, fiber.Map{"session_forming": block}, now.Add(time.Minute), now.Add(time.Hour)) {
			t.Fatal("cache store failed")
		}
	}
	if storeOverseasAXCache(key, fiber.Map{"session_forming": first}, now.Add(time.Minute), now.Add(time.Hour)) {
		t.Fatal("late response overwrote newer termination state")
	}
	entry, ok := loadOverseasFormingCache(key, true)
	if !ok || entry.payload["session_forming"].(map[string]any)["state"] != "after_supply_ended" {
		t.Fatal("latest terminated variant lost")
	}
	ended["reason"] = "superseded_response"
	if storeOverseasAXCache(key, fiber.Map{"session_forming": ended}, now.Add(time.Minute), now.Add(time.Hour)) {
		t.Fatal("superseded response was cached")
	}
}

func TestAX2CacheIsolationAcrossClientsTokensListingsAndCoreVersions(t *testing.T) {
	now := etTime(t, "2026-08-07", 17, 0)
	pinOverseasChartClock(t, now)
	var down, oldCore atomic.Bool
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if down.Load() {
			w.WriteHeader(http.StatusBadGateway)
			return
		}
		q := r.URL.Query()
		body := ax2Body(t, now, "D", "after_retained", "after_incomplete", false)
		block := body["session_forming"].(map[string]any)
		if !overseasAXToken(q.Get("forming")) || oldCore.Load() {
			body = fiberMapFromJSON(t, n15FormingBody(t, now, overseasSessionFormingContract, true))
			block = body["session_forming"].(map[string]any)
			block["reason"] = "unsupported_forming_request"
		}
		block["identity_key"] = q.Get("forming_client_id") + "/" + q.Get("listing_exchange") + "/" + q.Get("forming")
		ax2Write(t, w, body)
	}))
	defer server.Close()
	deps := &Deps{RustEngine: server.URL}
	targets := []string{}
	identities := []any{}
	for _, client := range []string{"tab-a", "tab-b", "", "a|client=tab-b"} {
		for _, listing := range []string{"NAS", "NYS", "AMS"} {
			target := strings.Replace(ax2Target("AX2COMBO", "D", overseasAXContract, client), "exchange=NAS", "exchange="+listing, 1)
			targets = append(targets, target)
			identities = append(identities, n15Block(t, callOverseasChart(t, deps, target))["identity_key"])
		}
	}
	legacyTarget := n15FormingTarget("AX2COMBO", "")
	if _, ok := callOverseasChart(t, deps, legacyTarget)["session_forming"]; ok {
		t.Fatal("old UI received AX")
	}
	uc := n15Block(t, callOverseasChart(t, deps, n15FormingTarget("AX2COMBO", "&forming=uc2_v1")))
	if uc["contract"] != overseasSessionFormingContract {
		t.Fatal("UC cache collided with AX")
	}
	down.Store(true)
	for i, target := range targets {
		block := n15Block(t, callOverseasChart(t, deps, target))
		if block["identity_key"] != identities[i] || block["contract"] != overseasAXContract {
			t.Fatalf("cache crossed client/listing: %s %#v", target, block)
		}
	}
	// Roll back the core behind the same gateway/key, then roll it forward.
	down.Store(false)
	oldCore.Store(true)
	before := calls.Load()
	old := n15Block(t, callOverseasChart(t, deps, targets[0]))
	if calls.Load() != before+1 || old["contract"] != overseasSessionFormingContract || old["reason"] != "unsupported_forming_request" {
		t.Fatalf("new-core cache leaked across rollback: %#v", old)
	}
	down.Store(true)
	if fallback := n15Block(t, callOverseasChart(t, deps, targets[0])); fallback["contract"] != overseasSessionFormingContract {
		t.Fatalf("old-core cache retained AX: %#v", fallback)
	}
	down.Store(false)
	oldCore.Store(false)
	if current := n15Block(t, callOverseasChart(t, deps, targets[0])); current["contract"] != overseasAXContract {
		t.Fatalf("old-core cache leaked across roll-forward: %#v", current)
	}
}

func TestAX2NegotiationFailureAndSupersededResponseNeverActivate(t *testing.T) {
	now := etTime(t, "2026-08-07", 17, 0)
	pinOverseasChartClock(t, now)
	for _, reason := range []string{"superseded_response", "missing_capability", "invalid_deadline"} {
		t.Run(reason, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				body := ax2Body(t, now, "M", "regular", reason, false)
				block := body["session_forming"].(map[string]any)
				block["forming_bar"], block["display"] = nil, nil
				block["socket_preserve"], block["socket_eligible"] = false, false
				if reason == "missing_capability" {
					delete(block, "capability")
				}
				if reason == "invalid_deadline" {
					delete(block, "valid_until")
				}
				ax2Write(t, w, body)
			}))
			defer server.Close()
			block := n15Block(t, callOverseasChart(t, &Deps{RustEngine: server.URL}, ax2Target("AX2NEG", "M", overseasAXContract, reason)))
			if block["forming_bar"] != nil || block["display"] != nil || block["socket_preserve"] != false || block["discard_previous"] != true {
				t.Fatalf("unnegotiated or superseded response activated: %#v", block)
			}
			if reason == "superseded_response" && block["reason"] != reason {
				t.Fatalf("superseded reason reinterpreted: %#v", block)
			}
		})
	}
	failedRenewal := callOverseasChart(t, &Deps{}, ax2Target("AX2DOWN", "Y", overseasAXRenewToken, "tab-down"))
	if _, ok := failedRenewal["candles"]; ok || failedRenewal["base_unchanged"] != true {
		t.Fatalf("failed renewal cleared base: %#v", failedRenewal)
	}
}

func TestAX2MinuteAndDeskRequestsNeverForwardExtension(t *testing.T) {
	now := etTime(t, "2026-08-07", 17, 0)
	pinOverseasChartClock(t, now)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Query().Get("forming") != "" || r.URL.Query().Get("forming_client_id") != "" {
			t.Errorf("minute received AX: %s", r.URL.RawQuery)
		}
		ax2Write(t, w, ax2Body(t, now, "1m", "after_extended", "after_complete_rows", false))
	}))
	defer server.Close()
	for _, extra := range []string{"", "&view=desk_all_sessions_v1&session=all"} {
		out := callOverseasChart(t, &Deps{RustEngine: server.URL}, ax2Target("AX2MIN", "1m", overseasAXContract, "minute-tab")+extra)
		if _, ok := out["session_forming"]; ok {
			t.Fatal("minute response received AX")
		}
	}
}

func TestAX2RenewalWithdrawalCannotReviveThroughFallback(t *testing.T) {
	now := etTime(t, "2026-08-07", 18, 0)
	clock := n17Clock(t, now)
	var down atomic.Bool
	var calls, renewals atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if down.Load() {
			w.WriteHeader(http.StatusBadGateway)
			return
		}
		renew := r.URL.Query().Get("forming") == overseasAXRenewToken
		body := ax2Body(t, now, "D", "after_supply_ended", "after_supply_ended", renew)
		if renew {
			renewals.Add(1)
			block := body["session_forming"].(map[string]any)
			block["request_generation"] = 8
			block["state"], block["reason"] = "regular", "calendar_unknown"
			block["display"], block["forming_bar"] = nil, nil
			block["socket_preserve"], block["socket_eligible"] = false, false
			// Core calendar failure has no evidence generation to compare.
			delete(block, "evidence_generation")
		}
		ax2Write(t, w, body)
	}))
	defer server.Close()
	deps := &Deps{RustEngine: server.URL}
	target := ax2Target("AX2WITHDRAW", "D", overseasAXContract, "withdraw-tab")
	initial := callOverseasChart(t, deps, target)
	if block := n15Block(t, initial); block["state"] != "after_supply_ended" || block["display"] == nil || block["socket_preserve"] != true {
		t.Fatalf("initial retained authority missing: %#v", block)
	}
	clock.Store(now.Add(20 * time.Second).UnixNano())
	renewed := callOverseasChart(t, deps, ax2Target("AX2WITHDRAW", "D", overseasAXRenewToken, "withdraw-tab"))
	if _, ok := renewed["candles"]; ok || renewed["base_unchanged"] != true || n15Block(t, renewed)["reason"] != "calendar_unknown" {
		t.Fatalf("renewal changed base or withdrawal: %#v", renewed)
	}
	clock.Store(now.Add(21 * time.Second).UnixNano())
	down.Store(true)
	fallback := callOverseasChart(t, deps, target)
	block := n15Block(t, fallback)
	if fallback["stale"] != true || block["state"] != "regular" || block["reason"] != "authority_revoked" ||
		block["display"] != nil || block["forming_bar"] != nil || block["socket_preserve"] != false ||
		block["socket_eligible"] != false || block["discard_previous"] != true {
		t.Fatalf("renewal withdrawal resurrected through fallback: %#v", fallback)
	}
	if !reflect.DeepEqual(fallback["candles"], initial["candles"]) || block["valid_until"] != n15Block(t, initial)["valid_until"] ||
		block["request_generation"] != float64(7) || calls.Load() != 3 || renewals.Load() != 1 {
		t.Fatalf("withdrawal changed official data, query generation, deadline or calls: %#v", fallback)
	}
}

func TestAX2LateRenewalCannotWithdrawNewerQueryFallback(t *testing.T) {
	now := etTime(t, "2026-08-07", 18, 0)
	clock := n17Clock(t, now)
	started, release := make(chan struct{}), make(chan struct{})
	var down atomic.Bool
	var queries atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if down.Load() {
			w.WriteHeader(http.StatusBadGateway)
			return
		}
		renew := r.URL.Query().Get("forming") == overseasAXRenewToken
		body := ax2Body(t, time.Unix(0, clock.Load()), "D", "after_supply_ended", "after_supply_ended", renew)
		block := body["session_forming"].(map[string]any)
		if renew {
			block["request_generation"] = 8
			block["state"], block["reason"] = "regular", "calendar_unknown"
			block["display"], block["forming_bar"] = nil, nil
			block["socket_preserve"], block["socket_eligible"] = false, false
			delete(block, "evidence_generation")
			close(started)
			<-release
		} else if queries.Add(1) == 2 {
			block["request_generation"], block["evidence_generation"] = 9, 9
			block["regular_revision"] = "regular-2"
		}
		ax2Write(t, w, body)
	}))
	defer server.Close()
	// Release the offline core even if an assertion fails before the late reply.
	defer func() {
		select {
		case <-release:
		default:
			close(release)
		}
	}()
	deps := &Deps{RustEngine: server.URL}
	target := ax2Target("AX2LATEREV", "D", overseasAXContract, "late-withdraw-tab")
	callOverseasChart(t, deps, target)
	clock.Store(now.Add(10 * time.Second).UnixNano())
	done := make(chan struct{})
	var late map[string]any
	go func() {
		defer close(done)
		late = callOverseasChart(t, deps, ax2Target("AX2LATEREV", "D", overseasAXRenewToken, "late-withdraw-tab"))
	}()
	<-started
	clock.Store(now.Add(20 * time.Second).UnixNano())
	newer := callOverseasChart(t, deps, target)
	clock.Store(now.Add(21 * time.Second).UnixNano())
	close(release)
	<-done
	if _, ok := late["candles"]; ok || late["base_unchanged"] != true || n15Block(t, late)["state"] != "regular" {
		t.Fatalf("late renewal changed base or response: %#v", late)
	}
	down.Store(true)
	clock.Store(now.Add(22 * time.Second).UnixNano())
	fallback := callOverseasChart(t, deps, target)
	block := n15Block(t, fallback)
	if fallback["stale"] != true || block["request_generation"] != float64(9) || block["evidence_generation"] != float64(9) ||
		block["regular_revision"] != "regular-2" || block["display"] == nil || block["forming_bar"] == nil || block["socket_preserve"] != true ||
		!reflect.DeepEqual(fallback["candles"], newer["candles"]) || block["valid_until"] != n15Block(t, newer)["valid_until"] {
		t.Fatalf("late renewal withdrew newer query authority: %#v", fallback)
	}
}
