package handlers

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func realtimeKeysApp(t *testing.T, status map[string]string, feedURL string) (*fiber.App, *Deps) {
	t.Helper()
	previous := realtimeFeedStatus
	realtimeFeedStatus = func(context.Context, *Deps) (map[string]string, error) { return status, nil }
	t.Cleanup(func() { realtimeFeedStatus = previous })
	d := &Deps{DataRoot: t.TempDir(), LSMarketFeed: feedURL}
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), d)
	return app, d
}

func realtimeRequest(t *testing.T, app *fiber.App, method, path, body string) (int, map[string]any) {
	t.Helper()
	request := httptest.NewRequest(method, path, strings.NewReader(body))
	request.Header.Set("Content-Type", "application/json")
	response, err := app.Test(request, -1)
	if err != nil {
		t.Fatal(err)
	}
	raw, _ := io.ReadAll(response.Body)
	decoded := map[string]any{}
	_ = json.Unmarshal(raw, &decoded)
	return response.StatusCode, decoded
}

const realtimeKeysFixture = `[{"id":"ls:0","provider":"ls","name":"주문 키","order":true,"active":true,"session_limit":3,"session_subscription_budget":195,"sessions_used":2},
 {"id":"ls:1","provider":"ls","name":"LS#1","active":true,"session_limit":3,"session_subscription_budget":195,"sessions_used":0},
 {"id":"ls:2","provider":"ls","name":"LS#2","active":true,"shared_with_order":true,"session_limit":0},
 {"id":"kis:1","provider":"kis","name":"한투 #1","active":true,"session_limit":1,"session_subscription_budget":40,"sessions_used":0}]`

func TestRealtimeKeysExposeFeedReportAndAssignments(t *testing.T) {
	app, d := realtimeKeysApp(t, map[string]string{"keys": realtimeKeysFixture, "demand_overflow_symbols": "3",
		"demand_overflow_list": `["kr:000660","us:MSFT","kr:035420"]`}, "")
	path := realtimeAssignmentPath(d)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := writeJSONAtomically(path, realtimeAssignmentFile{SchemaVersion: 1, Assignments: map[string]string{"kr:005930": "ls:1"}}); err != nil {
		t.Fatal(err)
	}
	status, body := realtimeRequest(t, app, http.MethodGet, "/api/markets/realtime/keys", "")
	if status != http.StatusOK || len(body["keys"].([]any)) != 4 || body["assignments"].(map[string]any)["kr:005930"] != "ls:1" {
		t.Fatalf("status=%d body=%v", status, body)
	}
	if overflow, _ := body["overflow"].([]any); len(overflow) != 3 || overflow[1] != "us:MSFT" {
		t.Fatalf("overflow list missing: %v", body["overflow"])
	}
	if body["demand"].(map[string]any)["demand_overflow_symbols"] != "3" {
		t.Fatalf("demand fields missing: %v", body["demand"])
	}
}

func TestRealtimeKeysWhitelistNoticeStatusAndOrderKeyBudget(t *testing.T) {
	keys := `[{"id":"ls:0","provider":"ls","active":true,"session_limit":3,"session_subscription_budget":195,
  "fill_notice":{"tr_cds":["SC1","SECRET"],"registered_at":1700000000000,"last_notice_at":1700000001000,"session_state":"registered_partial","tr_states":{"SC1":{"state":"registered","rsp_cd":"00000","rsp_msg":"domestic registered","ack_at":1700000000000,"account_no":"fixture-private"},"AS1":{"state":"unavailable","rsp_cd":"fixture-denied","rsp_msg":"overseas notice permission denied","ack_at":1700000002000},"SECRET":{"state":"registered","rsp_msg":"must be hidden"}},"last_rsp_cd":"10003","last_rsp_msg":"registration rejected","last_ack_at":1700000002000,"account_no":"fixture-private"},"account_no":"fixture-private"},
 {"id":"kis:0","provider":"kis","active":true,"session_limit":1,"session_subscription_budget":38,"sessions_used":0,
  "fill_notice":{"tr_cds":["H0STCNI0","H0GSCNI0"],"registered_at":0,"last_notice_at":0,"session_state":"reconnecting","hts_id":"fixture-private"}},
 {"id":"kis:1","provider":"kis","active":true,"session_limit":1,"session_subscription_budget":40,"sessions_used":0}]`
	app, _ := realtimeKeysApp(t, map[string]string{"keys": keys}, "")
	status, body := realtimeRequest(t, app, http.MethodGet, "/api/markets/realtime/keys", "")
	if status != http.StatusOK {
		t.Fatalf("status=%d", status)
	}
	raw, _ := json.Marshal(body)
	if strings.Contains(string(raw), "fixture-private") || strings.Contains(string(raw), "SECRET") {
		t.Fatalf("private or unknown fields passed gateway: %s", raw)
	}
	reports := realtimeKeyReports(map[string]string{"keys": keys})
	if notice := reports[0]["fill_notice"].(map[string]any); len(notice["tr_cds"].([]string)) != 1 {
		t.Fatalf("notice whitelist: %v", notice)
	} else if notice["last_rsp_cd"] != "10003" || notice["last_rsp_msg"] != "registration rejected" || notice["last_ack_at"] != float64(1700000002000) {
		t.Fatalf("ACK diagnostics did not pass whitelist: %v", notice)
	} else if states := notice["tr_states"].(map[string]any); len(states) != 2 || states["AS1"].(map[string]any)["rsp_cd"] != "fixture-denied" || states["AS1"].(map[string]any)["rsp_msg"] != "overseas notice permission denied" || states["SC1"].(map[string]any)["rsp_msg"] != "domestic registered" || notice["session_state"] != "registered_partial" {
		t.Fatalf("per-TR state did not pass whitelist: %v", notice)
	}
	if got := realtimeKeyCapacity(reports, nil, "kis:0", "kr:005930").Free; got != 38 {
		t.Fatalf("kis:0 free slots=%d, want 38", got)
	}
	if got := realtimeKeyCapacity(reports, nil, "kis:1", "kr:005930").Free; got != 40 {
		t.Fatalf("kis:1 free slots=%d, want 40", got)
	}
}

// F2-18: LS account TRs beyond SC1/AS1 and the unconfirmed state pass the
// whitelist; last_ack_header and unknown fields do not.
func TestRealtimeKeysPassUnconfirmedAndFrameConfirmedAccountTRs(t *testing.T) {
	keys := `[{"id":"ls:0","provider":"ls","active":true,"session_limit":3,"session_subscription_budget":195,
  "fill_notice":{"tr_cds":["SC0","SC1","AS1","SC2","SC3","SC4","AS0","AS2","AS3","AS4","O01","C01","H01","TC1","TC2","TC3","SECRET"],"session_state":"unconfirmed",
  "tr_states":{"SC1":{"state":"unconfirmed","sent_at":1700000000000,"last_ack_header":{"tr_key":"fixture-private"}},"SC0":{"state":"registered","frame_confirmed":true,"last_frame_at":1700000003000},"TC3":{"state":"unavailable","rsp_cd":"fixture-no-futures"},"SECRET":{"state":"registered"}}}}]`
	reports := realtimeKeyReports(map[string]string{"keys": keys})
	notice := reports[0]["fill_notice"].(map[string]any)
	if notice["session_state"] != "unconfirmed" || len(notice["tr_cds"].([]string)) != 16 {
		t.Fatalf("session state or TR list: %v", notice)
	}
	states := notice["tr_states"].(map[string]any)
	if states["SC1"].(map[string]any)["state"] != "unconfirmed" || states["SC0"].(map[string]any)["frame_confirmed"] != true ||
		states["SC0"].(map[string]any)["last_frame_at"] != float64(1700000003000) || states["TC3"].(map[string]any)["state"] != "unavailable" || states["SECRET"] != nil {
		t.Fatalf("per-TR whitelist: %v", states)
	}
	raw, _ := json.Marshal(reports)
	if strings.Contains(string(raw), "fixture-private") || strings.Contains(string(raw), "last_ack_header") {
		t.Fatalf("header diagnostics passed the public key report: %s", raw)
	}
}

func TestRealtimeAssignValidatesSymbolAndTargetKey(t *testing.T) {
	app, d := realtimeKeysApp(t, map[string]string{"keys": realtimeKeysFixture}, "")
	cases := []struct {
		body string
		want int
	}{
		{`{"symbol":"@KOSPI","key":"ls:1"}`, http.StatusBadRequest},
		{`{"symbol":"kr:005930","key":"kiwoom:1"}`, http.StatusBadRequest},
		{`{"symbol":"kr:005930","key":"ls:2"}`, http.StatusConflict},  // shared with order key: no budget
		{`{"symbol":"kr:005930","key":"ls:7"}`, http.StatusConflict},  // unknown key
		{`{"symbol":"kr:005930","key":"kis:2"}`, http.StatusConflict}, // unknown KIS key
		{`{"symbol":"us:MSFT","key":"kis:1"}`, http.StatusBadRequest}, // UC-1: 미장 시세는 LS 전용
		{`{"symbol":"kr:000660","key":"kis:1"}`, http.StatusOK},
		{`{"symbol":"kr:005930","key":"ls:1"}`, http.StatusOK},
		{`{"symbol":"US:aapl","key":"ls:1"}`, http.StatusOK},
	}
	for _, tc := range cases {
		if status, body := realtimeRequest(t, app, http.MethodPost, "/api/markets/realtime/assignments", tc.body); status != tc.want {
			t.Fatalf("%s -> %d %v, want %d", tc.body, status, body, tc.want)
		}
	}
	saved := readRealtimeAssignments(realtimeAssignmentPath(d))
	if saved.Assignments["kr:005930"] != "ls:1" || saved.Assignments["us:AAPL"] != "ls:1" || saved.Assignments["kr:000660"] != "kis:1" || len(saved.Assignments) != 3 {
		t.Fatalf("saved=%v", saved.Assignments)
	}
	if status, _ := realtimeRequest(t, app, http.MethodPost, "/api/markets/realtime/assignments", `{"symbol":"kr:005930","key":""}`); status != http.StatusOK {
		t.Fatal("unpin failed")
	}
	if _, pinned := readRealtimeAssignments(realtimeAssignmentPath(d)).Assignments["kr:005930"]; pinned {
		t.Fatal("unpin must remove the assignment")
	}
	raw, _ := os.ReadFile(realtimeAssignmentPath(d))
	if !strings.Contains(string(raw), `"schema_version": 1`) {
		t.Fatalf("file must carry the schema the feed accepts: %s", raw)
	}
}

func TestRealtimeReconnectProxiesToTheFeed(t *testing.T) {
	calls := 0
	feed := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodPost && r.URL.Path == "/reconnect" {
			calls++
			_, _ = w.Write([]byte(`{"status":"ok","shards":3}`))
			return
		}
		w.WriteHeader(http.StatusNotFound)
	}))
	defer feed.Close()
	app, _ := realtimeKeysApp(t, map[string]string{}, feed.URL)
	status, body := realtimeRequest(t, app, http.MethodPost, "/api/markets/realtime/reconnect", "")
	if status != http.StatusOK || body["status"] != "ok" || calls != 1 {
		t.Fatalf("status=%d body=%v calls=%d", status, body, calls)
	}
}

// A key with no room refuses the move instead of saving a pin the feed would
// silently place elsewhere; pins waiting for the next reconnect count too, so
// two tabs cannot both fill the same last slots.
func TestRealtimeAssignChecksRemainingSlotsIncludingPendingMoves(t *testing.T) {
	keys := `[{"id":"ls:0","provider":"ls","active":true,"session_limit":2,"sessions_used":1,
  "sessions":[{"registrations":195,"budget":199,"symbols":[{"id":"kr:005930","orderbook":true},{"id":"kr:000660","orderbook":true}]}]},
 {"id":"kis:1","provider":"kis","active":true,"session_limit":1,"sessions_used":1,
  "sessions":[{"registrations":37,"budget":39,"symbols":[{"id":"kr:035420","orderbook":false},{"id":"kr:051910","orderbook":true,"live":true}]}]}]`
	app, d := realtimeKeysApp(t, map[string]string{"keys": keys}, "")
	post := func(body string) int {
		status, _ := realtimeRequest(t, app, http.MethodPost, "/api/markets/realtime/assignments", body)
		return status
	}
	// kis:1 has 2 free slots. A non-live symbol costs 1 there.
	if got := post(`{"symbol":"kr:005930","key":"kis:1"}`); got != http.StatusOK {
		t.Fatalf("first move -> %d", got)
	}
	// The pending move holds a slot: one more non-live symbol still fits...
	if got := post(`{"symbol":"kr:000660","key":"kis:1"}`); got != http.StatusOK {
		t.Fatalf("second move -> %d", got)
	}
	// ...but a third does not (another tab doing the same thing).
	if got := post(`{"symbol":"kr:068270","key":"kis:1"}`); got != http.StatusConflict {
		t.Fatalf("third move must be refused -> %d", got)
	}
	// Pinning a symbol to the key it already sits on costs nothing.
	if got := post(`{"symbol":"kr:035420","key":"kis:1"}`); got != http.StatusOK {
		t.Fatalf("pin in place -> %d", got)
	}
	// LS: an unopened second session adds 199 slots; a move costs 2 (trade + orderbook).
	if got := post(`{"symbol":"kr:035420","key":"ls:0"}`); got != http.StatusOK {
		t.Fatalf("ls move -> %d", got)
	}
	// Unpin frees the slot again. (Moves out of a key free nothing until the
	// reconnect applies them, and a symbol no session carries is costed at 2.)
	if got := post(`{"symbol":"kr:005930","key":""}`); got != http.StatusOK {
		t.Fatal("unpin")
	}
	if got := post(`{"symbol":"kr:005930","key":"kis:1"}`); got != http.StatusOK {
		t.Fatalf("after unpin -> %d", got)
	}
	saved := readRealtimeAssignments(realtimeAssignmentPath(d))
	if saved.Assignments["kr:005930"] != "kis:1" || saved.Assignments["kr:035420"] != "ls:0" || saved.Assignments["us:AAPL"] != "" {
		t.Fatalf("saved=%v", saved.Assignments)
	}
}

func TestRealtimeAssignRejectsUSKISAndPreservesLegacyPin(t *testing.T) {
	app, d := realtimeKeysApp(t, map[string]string{"keys": realtimeKeysFixture}, "")
	path := realtimeAssignmentPath(d)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	file := realtimeAssignmentFile{SchemaVersion: 1, Assignments: map[string]string{"us:AAPL": "kis:1"}}
	if err := writeJSONAtomically(path, file); err != nil {
		t.Fatal(err)
	}
	before, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	status, body := realtimeRequest(t, app, http.MethodPost, "/api/markets/realtime/assignments", `{"symbol":"us:AAPL","key":"kis:1"}`)
	message, _ := body["message"].(string)
	if status != http.StatusBadRequest || !strings.Contains(message, "미장은 LS 전용") || body["applies"] != nil {
		t.Fatalf("unsupported move: status=%d body=%v", status, body)
	}
	after, err := os.ReadFile(path)
	if err != nil || string(after) != string(before) {
		t.Fatalf("legacy pin changed: err=%v before=%q after=%q", err, before, after)
	}
	status, body = realtimeRequest(t, app, http.MethodGet, "/api/markets/realtime/keys", "")
	if status != http.StatusOK || body["assignments"].(map[string]any)["us:AAPL"] != "kis:1" {
		t.Fatalf("legacy pin must remain visible: status=%d body=%v", status, body)
	}
	status, _ = realtimeRequest(t, app, http.MethodPost, "/api/markets/realtime/assignments", `{"symbol":"us:AAPL","key":"ls:1"}`)
	if status != http.StatusOK || readRealtimeAssignments(path).Assignments["us:AAPL"] != "ls:1" {
		t.Fatalf("move to LS failed: status=%d", status)
	}
}

func TestRealtimeLegacyUSKISPinDoesNotConsumeDomesticCapacity(t *testing.T) {
	app, d := realtimeKeysApp(t, map[string]string{"keys": realtimeKeysFixture}, "")
	path := realtimeAssignmentPath(d)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	assignments := map[string]string{}
	for i := 0; i < 20; i++ {
		assignments[fmt.Sprintf("us:LEGACY%d", i)] = "kis:1"
	}
	if err := writeJSONAtomically(path, realtimeAssignmentFile{SchemaVersion: 1, Assignments: assignments}); err != nil {
		t.Fatal(err)
	}
	reports := realtimeKeyReports(map[string]string{"keys": realtimeKeysFixture})
	if got := realtimeKeyCapacity(reports, assignments, "kis:1", "us:AAPL"); got.Usable {
		t.Fatalf("US KIS capacity must be unusable: %+v", got)
	}
	if got := realtimeKeyCapacity(reports, assignments, "kis:1", "kr:005930"); !got.Usable || got.Free != 40 || got.Cost != 2 {
		t.Fatalf("legacy US pins reserve domestic slots: %+v", got)
	}
	status, body := realtimeRequest(t, app, http.MethodPost, "/api/markets/realtime/assignments", `{"symbol":"kr:005930","key":"kis:1"}`)
	if status != http.StatusOK || body["status"] != "saved" {
		t.Fatalf("domestic move blocked: status=%d body=%v", status, body)
	}
	saved := readRealtimeAssignments(path).Assignments
	if len(saved) != 21 || saved["us:LEGACY0"] != "kis:1" || saved["kr:005930"] != "kis:1" {
		t.Fatalf("unexpected pin mutation: %v", saved)
	}
}
