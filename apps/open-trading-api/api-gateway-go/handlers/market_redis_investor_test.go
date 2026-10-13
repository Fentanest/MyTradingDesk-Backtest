package handlers

import (
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

// investorTestApp은 실시간 라우트를 실제 등록 경로(RegisterMarketRedis)로 띄운다.
// MarketData는 살아 있는 Redis가 아니어도 된다 — 400/503 판정은 Redis에 닿기 전에
// 끝나기 때문이다(go-redis는 lazy connect).
func investorTestApp(t *testing.T, withBus bool) *fiber.App {
	t.Helper()
	deps := &Deps{}
	if withBus {
		client, err := marketdata.New("redis://127.0.0.1:6399/0")
		if err != nil || client == nil {
			t.Fatalf("marketdata.New: %v", err)
		}
		deps.MarketData = client
	}
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), deps)
	return app
}

func investorGet(t *testing.T, app *fiber.App, path string) (int, string) {
	t.Helper()
	resp, err := app.Test(httptest.NewRequest(http.MethodGet, path, nil), -1)
	if err != nil {
		t.Fatalf("request %s failed: %v", path, err)
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	return resp.StatusCode, string(body)
}

// 2026-08-03 정규장 실측으로 승격된 3종(통합 코스닥 / NXT 계열)은 **더 이상 400이
// 아니다**. 이 테스트의 Redis는 떠 있지 않으므로 프레임은 없지만, 확정 타깃은
// present:false 200(또는 버스 오류 502)이지 "타깃 미등재/미검증" 400이 아니다 —
// 승격이 게이트웨이까지 반영됐는지 보는 회귀 테스트다.
func TestInvestorRealtimePromotedTargetsPassGate(t *testing.T) {
	app := investorTestApp(t, true)
	for target, query := range map[string]string{
		"unified:kosdaq": "market=kosdaq&venue=unified",
		"nxt:kospi":      "market=kospi&venue=nxt",
		"nxt:kosdaq":     "market=kosdaq&venue=nxt",
	} {
		if !investorRealtimeTargets[target] {
			t.Fatalf("%s 가 확정 허용목록에 없다 — 승격 회귀", target)
		}
		path := "/api/markets/realtime/investor?" + query
		status, body := investorGet(t, app, path)
		if status == http.StatusBadRequest {
			t.Fatalf("%s: 승격 타깃이 아직 400으로 막힌다: %s", path, body)
		}
		if strings.Contains(body, "investor realtime target not available") {
			t.Fatalf("%s: 타깃 거절 사유가 남아 있다: %s", path, body)
		}
	}
}

// 후보 게이트 메커니즘은 **삭제하지 않고 남겼다** — 지금은 후보 표가 비어 아무도 이
// 경로를 타지 않지만, 다음 후보를 한 줄 추가하는 순간 (1) 프레임 없으면 fail closed
// 400 (2) "왜 막혔고 어떻게 여는가" 안내가 그대로 살아 있어야 한다(계약 §6.4 —
// 막히면 프론트는 조회형 t1602 폴링 유지). 표를 임시로 채워 그 경로를 실제로 태운다.
//
// **t.Parallel() 금지** — 패키지 전역 표 두 개를 잠시 바꿨다 되돌린다. Go 는 병렬
// 테스트를 순차 테스트가 전부 끝난 뒤에 재개하므로 순차로 두면 겹치지 않는다.
func TestInvestorCandidateGateStillWorks(t *testing.T) {
	// 가상의 다음 후보(krx:kospi200 조합은 market 어휘 밖이라 nxt:kospi 를 잠시 강등한다).
	const target = "nxt:kospi"
	restoreRealtime := investorRealtimeTargets[target]
	investorRealtimeTargets[target] = false
	investorCandidateTargets[target] = "001"
	defer func() {
		investorRealtimeTargets[target] = restoreRealtime
		delete(investorCandidateTargets, target)
	}()

	app := investorTestApp(t, true)
	for _, route := range []string{"investor", "investor-stream"} {
		path := "/api/markets/realtime/" + route + "?market=kospi&venue=nxt"
		status, body := investorGet(t, app, path)
		// Redis 가 떠 있지 않으므로 "프레임 없음 = 닫힘"(fail closed) 경로다.
		if status != http.StatusBadRequest {
			t.Fatalf("%s: expected 400, got %d body=%s", path, status, body)
		}
		if !strings.Contains(body, "investor realtime target not available: "+target) {
			t.Fatalf("%s: 사유가 응답에 없다: %s", path, body)
		}
		for _, want := range []string{"미검증 tr_key", "LS_FEED_INVESTOR_TARGETS", "investor-time-trend"} {
			if !strings.Contains(body, want) {
				t.Fatalf("%s: 안내 %q 가 없다: %s", path, want, body)
			}
		}
	}
}

// venue/market 어휘 자체가 틀린 요청은 400. 어휘는 통과 여부와 별개 축이라 넓게
// 열려 있고(krx/nxt/unified × kospi/kosdaq), 그 밖의 값만 여기서 걸린다.
func TestInvestorRealtimeRejectsUnknownVocabulary(t *testing.T) {
	app := investorTestApp(t, true)
	cases := map[string]string{
		"/api/markets/realtime/investor?market=kospi200": "market must be kospi | kosdaq",
		"/api/markets/realtime/investor?venue=krx2":      "venue must be krx | nxt | unified",
	}
	for path, want := range cases {
		status, body := investorGet(t, app, path)
		if status != http.StatusBadRequest || !strings.Contains(body, want) {
			t.Fatalf("%s: expected 400 %q, got %d body=%s", path, want, status, body)
		}
	}
}

// 업종코드 대조는 "합성한 tr_key가 다른 시장 프레임을 물어오는" 경우를 막는 가드다.
// 앞자리 0 표기 차이는 흡수하고(BMT props는 문자, NBT/UBT props는 숫자 선언),
// 빈 값끼리는 절대 같다고 판정하지 않는다.
// 후보 승격의 유일한 근거는 "오늘 프레임이 실제로 올라왔는가"다(LS 등록 ack는 없는
// tr_key에도 00000을 주므로 근거가 못 된다). 통과 조건은 Present + 업종코드 일치뿐이고
// 나머지는 전부 닫힘이다.
func TestInvestorCandidateReady(t *testing.T) {
	live := marketdata.InvestorSnapshot{Present: true, Upcode: "301", Market: "kosdaq"}
	if !investorCandidateReady(live, nil, "301") {
		t.Fatalf("오늘 프레임이 있는 후보는 열려야 한다: %+v", live)
	}
	cases := []struct {
		name string
		snap marketdata.InvestorSnapshot
		err  error
		want string
	}{
		// 키 자체가 없다 = 피드가 아직 이 tr_key를 등록하지 않았거나 조용한 빈 스트림.
		{"프레임 없음", marketdata.InvestorSnapshot{}, nil, "301"},
		// InvestorSnapshot의 거래일 게이트가 전일 잔류 HASH를 Present=false로 내린다.
		{"전일 데이터", marketdata.InvestorSnapshot{Present: false, Upcode: "301", Date: "20260802"}, nil, "301"},
		{"redis 오류", live, context.DeadlineExceeded, "301"},
		// 합성한 tr_key가 다른 시장 스트림을 물어온 경우(규칙 12 방어선).
		{"다른 시장 업종코드", marketdata.InvestorSnapshot{Present: true, Upcode: "001"}, nil, "301"},
		{"업종코드 없음", marketdata.InvestorSnapshot{Present: true}, nil, "301"},
	}
	for _, c := range cases {
		if investorCandidateReady(c.snap, c.err, c.want) {
			t.Errorf("%s: 후보가 열렸다 — fail closed 여야 한다 (%+v)", c.name, c.snap)
		}
	}
}

func TestInvestorUpcodeMatches(t *testing.T) {
	for _, p := range [][2]string{{"001", "1"}, {" 301 ", "301"}, {"0301", "301"}} {
		if !investorUpcodeMatches(p[0], p[1]) {
			t.Errorf("%q 와 %q 는 같은 업종코드여야 한다(0 표기 차이 흡수)", p[0], p[1])
		}
	}
	for _, p := range [][2]string{{"001", "301"}, {"", "301"}, {"301", ""}, {"", ""}, {"   ", ""}} {
		if investorUpcodeMatches(p[0], p[1]) {
			t.Errorf("%q 와 %q 가 일치로 판정됐다 — 다른 시장 프레임이 후보를 연다", p[0], p[1])
		}
	}
}

// REDIS_URL 미설정(=버스 없음)이면 기존 실시간 라우트와 같은 503을 준다.
func TestInvestorRealtimeUnavailableWithoutBus(t *testing.T) {
	app := investorTestApp(t, false)
	for _, path := range []string{
		"/api/markets/realtime/investor",
		"/api/markets/realtime/investor-stream",
	} {
		status, body := investorGet(t, app, path)
		if status != http.StatusServiceUnavailable {
			t.Fatalf("%s: expected 503, got %d body=%s", path, status, body)
		}
	}
}

// 확정 타깃 6종은 라우트/허용목록에 그대로 있어야 한다 — 피드 investorCatalog와
// 함께 갱신해야 하는 커플링 지점이라 표를 테스트로 고정한다(계약 §1.1/§6.3).
// 2026-08-03 정규장 실측으로 U301/N001/N301 이 승격돼 3종 → 6종이 됐다.
func TestInvestorRealtimeConfirmedTargets(t *testing.T) {
	want := []string{
		"krx:kospi", "krx:kosdaq", "unified:kospi",
		"unified:kosdaq", "nxt:kospi", "nxt:kosdaq",
	}
	if len(investorRealtimeTargets) != len(want) {
		t.Fatalf("허용목록 크기가 계약 §1.1과 다르다: %v", investorRealtimeTargets)
	}
	for _, target := range want {
		if !investorRealtimeTargets[target] {
			t.Fatalf("확정 타깃 누락: %s", target)
		}
	}
}

// 후보 표도 고정한다 — 피드 카탈로그의 Unverified 항목과 1:1이어야 한다. **현재 피드
// 카탈로그에 미검증 항목이 없으므로 이 표는 비어 있는 것이 정답**이다(승격 완료).
// 표만 비우고 메커니즘은 남겼으므로, 다음 후보는 여기에 {타깃: 기대 업종코드} 한 줄을
// 추가하고 확정 목록에서는 빼면 된다 — 양쪽에 동시에 있으면 무조건 통과가 돼 데이터
// 판정이 죽는다.
func TestInvestorRealtimeCandidateTargets(t *testing.T) {
	if len(investorCandidateTargets) != 0 {
		t.Fatalf("현재 미검증 후보는 없다(피드 카탈로그와 1:1) — 표가 비어야 한다: %v", investorCandidateTargets)
	}
	for target := range investorCandidateTargets {
		if investorRealtimeTargets[target] {
			t.Fatalf("%s 가 확정/후보 양쪽에 있다 — 후보 데이터 판정이 무력화된다", target)
		}
	}
	// venue/market 어휘 조합 6종은 확정 아니면 후보로 전부 분류돼야 한다("미등재" 400은
	// 어휘가 늘어났는데 표를 안 고쳤을 때만 나오는 경로다).
	for _, venue := range []string{"krx", "nxt", "unified"} {
		for _, market := range []string{"kospi", "kosdaq"} {
			target := venue + ":" + market
			if _, candidate := investorCandidateTargets[target]; !investorRealtimeTargets[target] && !candidate {
				t.Errorf("%s 가 어느 표에도 없다", target)
			}
		}
	}
}
