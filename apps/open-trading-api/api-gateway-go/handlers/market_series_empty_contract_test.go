package handlers

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/gofiber/fiber/v2"
)

// ── `error` / `empty_reason` 계약 ────────────────────────────────────────────
//
// 불변식: **`candles` 가 0행이면 `error` 와 `empty_reason` 중 적어도 하나는 비어
// 있지 않다.** 둘 다 비면 소비자는 "그 축에 봉이 없다"(참말)와 "아무도 안 알려줬다"
// (장애)를 구분할 수 없고, 안전한 쪽(축 폴백)을 택할 수밖에 없다 — 그게 곧
// NXT 탭에 통합/KRX 곡선이 그려지던 경로다(CLAUDE.md 11·12).
//
// 소비자 규칙은 배타가 아니라 **우선순위**다: `error` 가 있으면 폴백,
// 없고 `empty_reason` 만 있으면 폴백을 멈추고 고지. 미장 경로는 홉 실패 시 두
// 필드에 같은 사유를 싣는 계약이 이미 배포돼 있어(market_overseas_chart.go),
// "정확히 하나"로 못박으면 그쪽이 깨진다.

func seriesApp(engine string) *fiber.App {
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), &Deps{RustEngine: engine})
	return app
}

func seriesGet(t *testing.T, app *fiber.App, path string) map[string]any {
	t.Helper()
	resp, err := app.Test(httptest.NewRequest(http.MethodGet, path, nil), -1)
	if err != nil {
		t.Fatalf("request %s failed: %v", path, err)
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	var out map[string]any
	if err := json.Unmarshal(body, &out); err != nil {
		t.Fatalf("%s: bad json %q: %v", path, string(body), err)
	}
	return out
}

func assertEmptyContract(t *testing.T, path string, got map[string]any) {
	t.Helper()
	rows, _ := got["candles"].([]any)
	if len(rows) != 0 {
		return
	}
	errText, _ := got["error"].(string)
	reason, _ := got["empty_reason"].(string)
	if errText == "" && reason == "" {
		t.Fatalf("%s: 0행인데 error 도 empty_reason 도 비었다 — 계약 위반: %+v", path, got)
	}
}

// 코어엔진이 사유를 실어 보내면 게이트웨이는 **통과만** 시킨다. 일봉·분봉 둘 다.
func TestEmptySeriesReasonPassesThroughBothChartPaths(t *testing.T) {
	const engineBody = `{"code":"002990","period":"D","venue":"nxt","count":0,
		"include_today":true,"unsettled_count":0,"unsettled_source":null,
		"minute_live_source":null,"minute_live_bars":0,
		"empty_reason":"NXT 구간에 일봉이 없습니다 — 이 종목의 NXT 체결 기록이 조회되지 않습니다",
		"empty_kind":"axis_empty",
		"latest_bar_date":null,"axis_stale_days":null,"candles":[]}`
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(engineBody))
	}))
	defer server.Close()
	app := seriesApp(server.URL)

	for _, path := range []string{
		"/api/markets/realtime/daily-candles/002990?market=NX&period=D&limit=6000",
		"/api/markets/realtime/minute-candles/002990?market=NX&period=3m&limit=20000",
	} {
		got := seriesGet(t, app, path)
		assertEmptyContract(t, path, got)
		if got["empty_reason"] != "NXT 구간에 일봉이 없습니다 — 이 종목의 NXT 체결 기록이 조회되지 않습니다" {
			t.Fatalf("%s: 엔진 사유가 통과되지 않았다: %+v", path, got["empty_reason"])
		}
		if got["empty_kind"] != "axis_empty" {
			t.Fatalf("%s: 기계 분기 어휘가 통과되지 않았다: %+v", path, got["empty_kind"])
		}
		if errText, _ := got["error"].(string); errText != "" {
			t.Fatalf("%s: 홉은 성공했는데 error 가 채워졌다: %q", path, errText)
		}
	}
}

// **분봉의 진짜 결함**: 코어엔진 장애가 사유 없이 0행으로 접혀, 화면에서 "이 축엔
// 봉이 없다"와 완전히 같아 보였다(응답에 `error` 키 자체가 없었다). 엔진을 죽여 놓고
// 여섯 실패 경로 중 둘(연결 거부·비2xx·파싱 실패)을 실제로 밟는다.
func TestEngineFailureIsNeverReportedAsAnEmptyAxis(t *testing.T) {
	dead := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {}))
	deadURL := dead.URL
	dead.Close() // 연결 거부

	broken := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusBadGateway)
	}))
	defer broken.Close()

	garbage := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`not json at all`))
	}))
	defer garbage.Close()

	for _, engine := range []string{deadURL, broken.URL, garbage.URL, ""} {
		app := seriesApp(engine)
		for _, path := range []string{
			"/api/markets/realtime/daily-candles/002990?market=NX&period=D",
			"/api/markets/realtime/minute-candles/002990?market=NX&period=3m",
		} {
			got := seriesGet(t, app, path)
			assertEmptyContract(t, path, got)
			if errText, _ := got["error"].(string); errText == "" {
				t.Fatalf("engine=%q %s: 홉 실패인데 error 가 비었다: %+v", engine, path, got)
			}
			// 홉 실패는 언제나 `fetch_failed` — 프론트는 이 값에서만 축 폴백을
			// 계속한다(`axis_empty` 였다면 폴백이 멈춰 장애가 고지로 둔갑한다).
			if got["empty_kind"] != "fetch_failed" {
				t.Fatalf("engine=%q %s: 홉 실패의 empty_kind 가 %+v", engine, path, got["empty_kind"])
			}
		}
	}
}

// 축 신선도(`latest_bar_date`/`axis_stale_days`)도 통과시킨다. `count>0` 인데 계열이
// 얼어 있는 경우는 `empty_reason` 이 잡지 못하므로(0행이 아니다) 이 두 필드가
// 유일한 근거다 — 실측 nxt/D 비어있지-않은 1,903개 중 1,295개가 중앙값 45일 지연.
func TestAxisFreshnessPassesThroughEvenWhenRowsExist(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"count":1,"empty_reason":null,
			"latest_bar_date":"20251230","axis_stale_days":230,
			"candles":[{"date":"20251230","ts":1767052800,"open":1,"high":2,"low":1,"close":2,"volume":3,"unsettled":false}]}`))
	}))
	defer server.Close()
	app := seriesApp(server.URL)

	for _, path := range []string{
		"/api/markets/realtime/daily-candles/000050?market=NX&period=D",
		"/api/markets/realtime/minute-candles/000050?market=NX&period=3m",
	} {
		got := seriesGet(t, app, path)
		if got["latest_bar_date"] != "20251230" {
			t.Fatalf("%s: latest_bar_date 가 통과되지 않았다: %+v", path, got["latest_bar_date"])
		}
		stale, ok := got["axis_stale_days"].(float64)
		if !ok || int(stale) != 230 {
			t.Fatalf("%s: axis_stale_days 가 통과되지 않았다: %+v", path, got["axis_stale_days"])
		}
		if reason, _ := got["empty_reason"].(string); reason != "" {
			t.Fatalf("%s: 행이 있는데 사유가 붙었다: %q", path, reason)
		}
	}
}
