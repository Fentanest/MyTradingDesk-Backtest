package handlers

// F1 A1 (LS realtime limits from 2026-10-01: 3 sessions per app key, 200
// subscriptions per session). The feed reports sessions and symbols per LS key
// in md:feed:status "keys"; this surface shows them and records user moves of
// a symbol to another key in shared/market-feed/subscription-assignments.json.
// The feed applies moves at its next full reconnect because LS ACKs carry no
// tr_key and a single unregistration cannot be confirmed; /reconnect applies
// them now.

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
)

var (
	realtimeSymbolIDPattern = regexp.MustCompile(`^(kr:[0-9][0-9A-Z]{5}|us:[A-Z0-9][A-Z0-9.\-]{0,11})$`)
	realtimeKeyIDPattern    = regexp.MustCompile(`^(ls|kis):[0-9]$`)
	realtimeAssignmentsMu   sync.Mutex
)

type realtimeAssignmentFile struct {
	SchemaVersion int               `json:"schema_version"`
	Assignments   map[string]string `json:"assignments"`
}

// realtimeFeedStatus is replaceable in tests; production reads Redis.
var realtimeFeedStatus = func(ctx context.Context, d *Deps) (map[string]string, error) {
	if d.MarketData == nil {
		return nil, errRealtimeFeedUnavailable
	}
	return d.MarketData.FeedStatus(ctx)
}

var errRealtimeFeedUnavailable = &realtimeError{"realtime feed status is unavailable"}

type realtimeError struct{ message string }

func (e *realtimeError) Error() string { return e.message }

func realtimeAssignmentPath(d *Deps) string {
	return filepath.Join(defaultDataRootValue(d.DataRoot), "shared", "market-feed", "subscription-assignments.json")
}

func readRealtimeAssignments(path string) realtimeAssignmentFile {
	file := realtimeAssignmentFile{SchemaVersion: 1, Assignments: map[string]string{}}
	raw, err := os.ReadFile(path)
	if err != nil {
		return file
	}
	var parsed realtimeAssignmentFile
	if json.Unmarshal(raw, &parsed) == nil && parsed.SchemaVersion == 1 && parsed.Assignments != nil {
		return parsed
	}
	return file
}

func realtimeKeyReports(status map[string]string) []map[string]any {
	var keys []map[string]any
	if raw := strings.TrimSpace(status["keys"]); raw != "" {
		_ = json.Unmarshal([]byte(raw), &keys)
	}
	for i, key := range keys {
		clean := realtimeKeyFields(key)
		if rawSessions, ok := key["sessions"].([]any); ok {
			sessions := make([]any, 0, len(rawSessions))
			for _, rawSession := range rawSessions {
				session, ok := rawSession.(map[string]any)
				if !ok {
					continue
				}
				filtered := realtimeKeyFields(session)
				if rawSymbols, ok := session["symbols"].([]any); ok {
					symbols := make([]any, 0, len(rawSymbols))
					for _, rawSymbol := range rawSymbols {
						if symbol, ok := rawSymbol.(map[string]any); ok {
							symbols = append(symbols, realtimeKeyFields(symbol))
						}
					}
					filtered["symbols"] = symbols
				}
				sessions = append(sessions, filtered)
			}
			clean["sessions"] = sessions
		}
		if notice, ok := key["fill_notice"].(map[string]any); ok {
			allowed := realtimeNoticeTRs
			trCds := make([]string, 0, len(allowed))
			if rawTRs, ok := notice["tr_cds"].([]any); ok {
				for _, rawTR := range rawTRs {
					if tr, ok := rawTR.(string); ok && allowed[tr] && len(trCds) < len(allowed) {
						trCds = append(trCds, tr)
					}
				}
			}
			state, _ := notice["session_state"].(string)
			if state != "registered" && state != "registered_partial" && state != "closed" && state != "reconnecting" && state != "unconfirmed" {
				state = "unknown"
			}
			filtered := map[string]any{"tr_cds": trCds, "session_state": state}
			trStates := map[string]any{}
			if rawStates, ok := notice["tr_states"].(map[string]any); ok {
				for tr, rawStatus := range rawStates {
					if !allowed[tr] {
						continue
					}
					status, ok := rawStatus.(map[string]any)
					if !ok {
						continue
					}
					cleanStatus := map[string]any{}
					if value, ok := status["state"].(string); ok && (value == "pending" || value == "registered" || value == "unavailable" || value == "unconfirmed" || value == "closed") {
						cleanStatus["state"] = value
					}
					if value, ok := status["frame_confirmed"].(bool); ok {
						cleanStatus["frame_confirmed"] = value
					}
					if value, ok := status["last_frame_at"].(float64); ok && value >= 0 {
						cleanStatus["last_frame_at"] = value
					}
					if value, ok := status["rsp_cd"].(string); ok {
						cleanStatus["rsp_cd"] = value
					}
					if value, ok := status["rsp_msg"].(string); ok {
						cleanStatus["rsp_msg"] = value
					}
					if value, ok := status["ack_at"].(float64); ok && value >= 0 {
						cleanStatus["ack_at"] = value
					}
					trStates[tr] = cleanStatus
				}
			}
			filtered["tr_states"] = trStates
			for _, field := range []string{"last_rsp_cd", "last_rsp_msg"} {
				if value, ok := notice[field].(string); ok {
					filtered[field] = value
				}
			}
			for _, field := range []string{"registered_at", "last_notice_at", "last_ack_at"} {
				if value, ok := notice[field].(float64); ok && value >= 0 {
					filtered[field] = value
				}
			}
			clean["fill_notice"] = filtered
		}
		keys[i] = clean
	}
	return keys
}

// realtimeNoticeTRs are the account-notice TRs a key report may show: the 16
// LS account TRs the feed registers (F2-18) and the two KIS notices. Only
// SC1/AS1/H0STCNI0/H0GSCNI0 are fills; the rest are shown as status only.
var realtimeNoticeTRs = map[string]bool{
	"SC0": true, "SC1": true, "SC2": true, "SC3": true, "SC4": true,
	"AS0": true, "AS1": true, "AS2": true, "AS3": true, "AS4": true,
	"O01": true, "C01": true, "H01": true, "TC1": true, "TC2": true, "TC3": true,
	"H0STCNI0": true, "H0GSCNI0": true,
}

// Public key reports have an explicit allowlist: broker account fields and
// KIS HTS IDs must never pass through the status endpoint.
func realtimeKeyFields(source map[string]any) map[string]any {
	allowed := []string{"id", "provider", "name", "order", "active", "shared_with_order",
		"session_limit", "session_subscription_budget", "sessions_used", "error",
		"shard_id", "role", "connected", "registrations", "budget", "trade_slots",
		"orderbook_slots", "market_slots", "desk_orderbook", "code", "market",
		"orderbook", "bot", "live", "pinned"}
	filtered := make(map[string]any, len(allowed))
	for _, field := range allowed {
		if value, ok := source[field]; ok {
			filtered[field] = value
		}
	}
	return filtered
}

type realtimeCapacity struct {
	Usable bool
	Free   int // slots left on the key, after pending moves into it
	Cost   int // slots this symbol takes on the key
}

// UC-1: KIS account notices remain active, but its US market-data shards do
// not accept symbols. Keep old pins on disk so users can unpin or move them.
func realtimeUnsupportedAssignment(symbol, key string) bool {
	return strings.HasPrefix(symbol, "us:") && strings.HasPrefix(key, "kis:")
}

// realtimeKeyCapacity is what moving symbol to target costs and what target has
// left. Free counts unopened sessions at their budget and subtracts symbols
// already pinned to target that still sit elsewhere (they take slots at the
// next reconnect). Cost: trade 1, plus the orderbook for a live-bot symbol (LS
// and KIS alike since LS 호가 방식 B, 9/24). A symbol with no report (over
// capacity) is costed at 2.
func realtimeKeyCapacity(reports []map[string]any, assignments map[string]string, target, symbol string) realtimeCapacity {
	if realtimeUnsupportedAssignment(symbol, target) {
		return realtimeCapacity{}
	}
	type located struct {
		key  string
		cost int
	}
	where := map[string]located{}
	var targetReport map[string]any
	for _, report := range reports {
		id, _ := report["id"].(string)
		if id == target {
			targetReport = report
		}
		sessions, _ := report["sessions"].([]any)
		for _, rawSession := range sessions {
			session, _ := rawSession.(map[string]any)
			symbols, _ := session["symbols"].([]any)
			for _, rawSymbol := range symbols {
				row, _ := rawSymbol.(map[string]any)
				symbolID, _ := row["id"].(string)
				cost := 1
				if orderbook, _ := row["orderbook"].(bool); orderbook {
					cost = 2
				}
				where[symbolID] = located{key: id, cost: cost}
			}
		}
	}
	if targetReport == nil {
		return realtimeCapacity{}
	}
	active, _ := targetReport["active"].(bool)
	limit, _ := targetReport["session_limit"].(float64)
	errText, _ := targetReport["error"].(string)
	if !active || limit <= 0 || errText != "" {
		return realtimeCapacity{}
	}
	perSession, _ := targetReport["session_subscription_budget"].(float64)
	costOn := func(symbolID string) int {
		for _, report := range reports {
			sessions, _ := report["sessions"].([]any)
			for _, rawSession := range sessions {
				session, _ := rawSession.(map[string]any)
				symbols, _ := session["symbols"].([]any)
				for _, rawSymbol := range symbols {
					row, _ := rawSymbol.(map[string]any)
					if row["id"] == symbolID {
						if live, _ := row["live"].(bool); live {
							return 2
						}
						return 1
					}
				}
			}
		}
		return 2
	}
	used, budget := 0, 0
	sessions, _ := targetReport["sessions"].([]any)
	for _, rawSession := range sessions {
		session, _ := rawSession.(map[string]any)
		registrations, _ := session["registrations"].(float64)
		sessionBudget, _ := session["budget"].(float64)
		used += int(registrations)
		budget += int(sessionBudget)
	}
	budget += (int(limit) - len(sessions)) * int(perSession)
	pending := 0
	for pinnedSymbol, pinnedKey := range assignments {
		if pinnedKey != target || pinnedSymbol == symbol {
			continue
		}
		if realtimeUnsupportedAssignment(pinnedSymbol, pinnedKey) {
			continue // the feed ignores this legacy pin, so it reserves no slots
		}
		if at, ok := where[pinnedSymbol]; ok && at.key == target {
			continue
		}
		pending += costOn(pinnedSymbol)
	}
	cost := costOn(symbol)
	if at, ok := where[symbol]; ok && at.key == target {
		cost = 0 // already there: pinning it keeps it
	}
	return realtimeCapacity{Usable: true, Free: budget - used - pending, Cost: cost}
}

func marketRealtimeKeys(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		c.Set("Cache-Control", "no-store")
		status, err := realtimeFeedStatus(c.Context(), d)
		if err != nil {
			return errJSON(c, fiber.StatusServiceUnavailable, "realtime feed status unavailable: "+err.Error())
		}
		demand := fiber.Map{}
		for _, field := range []string{"session_subscription_budget", "demand_symbols", "demand_overflow_symbols",
			"demand_unknown_codes", "demand_pending_removals", "demand_pending_moves"} {
			demand[field] = status[field]
		}
		overflow := []string{}
		if raw := strings.TrimSpace(status["demand_overflow_list"]); raw != "" {
			_ = json.Unmarshal([]byte(raw), &overflow)
		}
		return c.JSON(fiber.Map{
			"keys":        realtimeKeyReports(status),
			"overflow":    overflow,
			"assignments": readRealtimeAssignments(realtimeAssignmentPath(d)).Assignments,
			"demand":      demand,
			"apply":       "종목 이동·해제는 몇 초 안(최대 15초)에 반영됩니다. 옮길 키의 세션이 아직 열려 있지 않으면 다음 재접속(매일 07:55 또는 지금 재접속) 때 반영됩니다.",
		})
	}
}

func marketRealtimeAssign(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		var request struct {
			Symbol string `json:"symbol"` // kr:005930 | us:AAPL
			Key    string `json:"key"`    // ls:<n> | kis:<n>, empty to unpin
		}
		if err := json.Unmarshal(c.Body(), &request); err != nil {
			return errJSON(c, fiber.StatusBadRequest, "invalid JSON body")
		}
		symbol := strings.ToUpper(strings.TrimSpace(request.Symbol))
		symbol = strings.Replace(symbol, "KR:", "kr:", 1)
		symbol = strings.Replace(symbol, "US:", "us:", 1)
		key := strings.ToLower(strings.TrimSpace(request.Key))
		if !realtimeSymbolIDPattern.MatchString(symbol) {
			return errJSON(c, fiber.StatusBadRequest, "symbol must be kr:<6-char code> or us:<ticker>")
		}
		var reports []map[string]any
		if key != "" {
			if !realtimeKeyIDPattern.MatchString(key) {
				return errJSON(c, fiber.StatusBadRequest, "key must be ls:<n>, kis:<n> or empty")
			}
			if realtimeUnsupportedAssignment(symbol, key) {
				return errJSON(c, fiber.StatusBadRequest, "미장은 LS 전용입니다. 한투 키에 배정할 수 없습니다")
			}
			status, err := realtimeFeedStatus(c.Context(), d)
			if err != nil {
				return errJSON(c, fiber.StatusServiceUnavailable, "cannot verify the target key: "+err.Error())
			}
			reports = realtimeKeyReports(status)
		}
		path := realtimeAssignmentPath(d)
		// The capacity check and the write share one lock, so two tabs moving
		// symbols into the same key cannot both pass on the same free slots.
		realtimeAssignmentsMu.Lock()
		defer realtimeAssignmentsMu.Unlock()
		file := readRealtimeAssignments(path)
		if key == "" {
			delete(file.Assignments, symbol)
		} else {
			capacity := realtimeKeyCapacity(reports, file.Assignments, key, symbol)
			if !capacity.Usable {
				return errJSON(c, fiber.StatusConflict, "target key has no usable session budget")
			}
			if capacity.Free < capacity.Cost {
				return errJSON(c, fiber.StatusConflict, fmt.Sprintf(
					"대상 키에 남은 칸이 부족합니다(남은 %d칸, 이 종목 %d칸 — 이동 대기 중인 종목 포함)", capacity.Free, capacity.Cost))
			}
			file.Assignments[symbol] = key
		}
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "assignment directory: "+err.Error())
		}
		if err := writeJSONAtomically(path, file); err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "assignment write: "+err.Error())
		}
		return c.JSON(fiber.Map{"status": "saved", "symbol": symbol, "key": key, "applies": "within_15s_or_next_reconnect"})
	}
}

func marketRealtimeReconnect(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		base := strings.TrimRight(strings.TrimSpace(d.LSMarketFeed), "/")
		if base == "" {
			return errJSON(c, fiber.StatusServiceUnavailable, "LS market feed URL is not configured")
		}
		ctx, cancel := context.WithTimeout(c.Context(), 90*time.Second)
		defer cancel()
		request, err := http.NewRequestWithContext(ctx, http.MethodPost, base+"/reconnect", nil)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		response, err := http.DefaultClient.Do(request)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "feed reconnect failed: "+err.Error())
		}
		defer response.Body.Close()
		body, _ := io.ReadAll(io.LimitReader(response.Body, 64<<10))
		c.Status(response.StatusCode)
		c.Set("Content-Type", "application/json")
		return c.Send(body)
	}
}
