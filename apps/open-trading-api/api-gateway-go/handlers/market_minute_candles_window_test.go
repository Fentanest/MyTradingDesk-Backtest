package handlers

import (
	"sync"
	"testing"
	"time"
)

// bar: KST 벽시계 → 응답 봉(ts 는 **초**).
func bar(y int, m time.Month, d, h, min int) minuteOutCandle {
	kst := time.FixedZone("KST", 9*60*60)
	return minuteOutCandle{Ts: time.Date(y, m, d, h, min, 0, 0, kst).Unix(), C: 100}
}

// 회귀 고정: `?days=N` 이 실제로 조회 창을 좁힌다.
//
// 예전에는 이 파라미터를 읽는 코드가 게이트웨이에도 엔진에도 없어서 days=1 이든
// 20 이든 매번 같은 3,000봉이 나갔다("최근 며칠만 달라"를 표현할 방법이 아예
// 없었다).
func TestMinuteTradingDayTailKeepsLastNTradingDays(t *testing.T) {
	// 8/13(목) 2봉, 8/14(금) 2봉. 그 뒤 8/15(광복절)·8/16(일)·8/17(월 장전) 은
	// 봉이 없다 — 이게 국장의 실제 모습이다.
	bars := []minuteOutCandle{
		bar(2026, 8, 13, 9, 0), bar(2026, 8, 13, 15, 30),
		bar(2026, 8, 14, 9, 0), bar(2026, 8, 14, 15, 30),
	}

	// **핵심 회귀**: days=1 을 "오늘(=휴장일) 00:00 이후"로 번역하면 0봉이 된다.
	// 데이터 자신에게 물으면 마지막으로 봉이 있던 날(8/14)이 남는다.
	got := minuteTradingDayTail(bars, "1")
	if len(got) != 2 || got[0].Ts != bars[2].Ts {
		t.Fatalf("days=1 은 마지막 거래일(8/14) 2봉이어야 한다: %d봉", len(got))
	}
	if got := minuteTradingDayTail(bars, "2"); len(got) != 4 {
		t.Fatalf("days=2 는 8/13+8/14 = 4봉이어야 한다: %d봉", len(got))
	}
	// 있는 것보다 많이 달라고 해도 있는 만큼만 — 지어내지 않는다.
	if got := minuteTradingDayTail(bars, "30"); len(got) != 4 {
		t.Fatalf("days=30 은 가진 4봉 전부여야 한다: %d봉", len(got))
	}
	// 없거나 잘못된 값은 무필터(기존 동작).
	for _, raw := range []string{"", "  ", "0", "-3", "abc"} {
		if got := minuteTradingDayTail(bars, raw); len(got) != 4 {
			t.Fatalf("days=%q 는 자르지 않아야 한다: %d봉", raw, len(got))
		}
	}
	if got := minuteTradingDayTail(nil, "1"); len(got) != 0 {
		t.Fatalf("빈 입력은 빈 출력이어야 한다: %d봉", len(got))
	}
}

// 경계는 **KST 달력일**이다. 봉 ts 를 서버 로컬 타임존으로 읽으면 15:30 KST 와
// 20:00 KST 가 서로 다른 날로 갈려 days=1 이 반나절만 준다.
func TestMinuteTradingDayTailUsesKSTNotServerLocal(t *testing.T) {
	// 같은 KST 하루 안이지만 UTC 로는 8/13 과 8/14 로 갈리는 두 봉.
	bars := []minuteOutCandle{
		bar(2026, 8, 13, 9, 0),  // UTC 8/13 00:00
		bar(2026, 8, 14, 9, 0),  // UTC 8/14 00:00
		bar(2026, 8, 14, 20, 0), // UTC 8/14 11:00 — KST 로는 여전히 8/14
	}
	got := minuteTradingDayTail(bars, "1")
	if len(got) != 2 || got[0].Ts != bars[1].Ts {
		t.Fatalf("8/14 의 두 봉(09:00·20:00 KST)이 한 날로 묶여야 한다: %d봉", len(got))
	}
}

// 회귀 고정: 수급 호출 게이트는 sleep 동안 잠금을 잡지 않는다.
//
// 예전 구현은 `mu.Lock(); defer Unlock()` 안에서 350ms 를 잤다. 그러면 백필
// goroutine 이 종목 루프를 도는 동안 전경 요청이 전부 그 잠금 뒤에 줄섰다.
// 되돌리면 아래 `TryLock` 이 실패한다.
func TestInvestorFlowSlotDoesNotHoldTheLockWhileSleeping(t *testing.T) {
	investorFlowRateLimiter.mu.Lock()
	investorFlowRateLimiter.nextRun = time.Time{}
	investorFlowRateLimiter.mu.Unlock()

	waitInvestorFlowCallSlot() // 첫 콜: 즉시. 다음 슬롯이 pause 만큼 밀린다.

	var wg sync.WaitGroup
	wg.Add(1)
	go func() {
		defer wg.Done()
		waitInvestorFlowCallSlot() // 자기 슬롯까지 잔다
	}()
	// 대기자가 예약을 마치고 sleep 에 들어갈 시간을 준다.
	time.Sleep(investorFlowCallPause / 10)
	if !investorFlowRateLimiter.mu.TryLock() {
		wg.Wait()
		t.Fatal("waitInvestorFlowCallSlot 이 sleep 내내 잠금을 잡고 있다")
	}
	investorFlowRateLimiter.mu.Unlock()
	wg.Wait()
}

// 유량은 그대로 — 예약이 pause 간격으로 체인되므로 3콜에 2×pause 가 걸린다.
func TestInvestorFlowSlotStillPacesCalls(t *testing.T) {
	investorFlowRateLimiter.mu.Lock()
	investorFlowRateLimiter.nextRun = time.Time{}
	investorFlowRateLimiter.mu.Unlock()

	start := time.Now()
	var wg sync.WaitGroup
	for i := 0; i < 3; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			waitInvestorFlowCallSlot()
		}()
	}
	wg.Wait()
	if elapsed := time.Since(start); elapsed < 2*investorFlowCallPause {
		t.Fatalf("3콜은 최소 2×pause(%v) 가 걸려야 한다: %v", 2*investorFlowCallPause, elapsed)
	}
}
