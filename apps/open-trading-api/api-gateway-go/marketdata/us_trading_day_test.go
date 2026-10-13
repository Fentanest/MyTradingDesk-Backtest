package marketdata

import (
	"encoding/json"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"
)

func jsonUnmarshalBar(raw string, bar *MinuteBar) error {
	return json.Unmarshal([]byte(raw), bar)
}

func etAt(y int, m time.Month, d, h, min int) time.Time {
	return time.Date(y, m, d, h, min, 0, 0, ussession.Location())
}

// 미장 스냅샷의 date 는 **ET 달력일**(LS GSC 의 ovsdate)이다. 이걸 KST 달력일과
// 비교하면 하루 대부분 어긋나 미장 시세가 통째로 죽는다.
func TestFromTradingDayUsesETForUSSnapshots(t *testing.T) {
	// ET 금요일 09:31 정규장 체결을, 같은 세션 09:35 에 읽는다.
	q := Quote{
		Present:   true,
		TZ:        ussession.ZoneName,
		Date:      "20260807",
		TradeTime: "093100",
	}
	now := etAt(2026, 8, 7, 9, 35)
	if !q.FromTradingDay(now) {
		t.Fatal("당일 미장 스냅샷이 막혔다")
	}
	// 같은 순간을 KST 달력일로 재면 20260807 != 20260807? — KST 로는 8/7 22:35 라
	// 우연히 같다. 어긋나는 쪽(ET 저녁 = KST 익일)을 따로 본다.
	evening := Quote{
		Present:   true,
		TZ:        ussession.ZoneName,
		Date:      "20260807",
		TradeTime: "155900",
	}
	// ET 8/7 15:59 == KST 8/8 04:59. KST 달력일 비교였다면 20260807 != 20260808 로
	// 막혔을 스냅샷이다.
	if !evening.FromTradingDay(etAt(2026, 8, 7, 16, 5)) {
		t.Fatal("KST 달력일 기준이 남아 있어 미장 오후 스냅샷이 막혔다")
	}
}

// 야간 주간거래는 ET 자정을 넘긴다. 달력일로 비교하면 23:50 체결이 00:10 에
// 조회되는 순간(20초 뒤!) 전일 것으로 버려진다 — 거래일로 비교해야 한다.
func TestFromTradingDayKeepsOvernightDaytimeAcrossMidnight(t *testing.T) {
	q := Quote{
		Present:   true,
		TZ:        ussession.ZoneName,
		Date:      "20260810", // ET 월요일
		TradeTime: "235000",
	}
	if !q.FromTradingDay(etAt(2026, 8, 11, 0, 10)) {
		t.Fatal("자정을 넘긴 주간거래 스냅샷이 버려졌다")
	}
	// 반대로 하루가 진짜 지나면 막혀야 한다(월요일 정규장 종가 → 화요일 정규장).
	stale := Quote{Present: true, TZ: ussession.ZoneName, Date: "20260810", TradeTime: "155900"}
	if stale.FromTradingDay(etAt(2026, 8, 11, 10, 0)) {
		t.Fatal("전 거래일 미장 종가가 통과했다")
	}
}

// 주말: 금요일 마지막 체결은 토요일에 막혀야 한다(국장과 같은 규약).
func TestFromTradingDayRejectsUSSnapshotOnWeekend(t *testing.T) {
	q := Quote{Present: true, TZ: ussession.ZoneName, Date: "20260807", TradeTime: "175800"}
	if q.FromTradingDay(etAt(2026, 8, 8, 12, 0)) {
		t.Fatal("토요일에 금요일 미장 스냅샷이 통과했다")
	}
}

// tz 가 없는 **구버전 피드** 스냅샷은 종전 규약(KST 달력일)을 그대로 탄다.
// 피드가 아직 갱신되지 않았거나 롤백된 상태에서 미장이 통째로 죽으면 안 된다.
func TestFromTradingDayFallsBackToLegacyContractWithoutTZ(t *testing.T) {
	now := kstAt(2026, 8, 8, 6, 0)
	legacy := Quote{Present: true, Date: TodayKST(now), TradeTime: "175952"}
	if !legacy.FromTradingDay(now) {
		t.Fatal("tz 없는 구버전 스냅샷이 막혔다(종전 동작이 깨졌다)")
	}
}

// 미장인데 현지 시각이 없으면(파싱 불가 포함) recv_ts 신선도로 폴백한다 —
// 판정 근거가 모자란다고 통째로 죽여 KIS 폴백 폭주를 만들지 않는다.
func TestFromTradingDayFallsBackToRecvTsWhenUSLocalClockMissing(t *testing.T) {
	now := etAt(2026, 8, 7, 10, 0)
	fresh := Quote{
		Present: true,
		TZ:      ussession.ZoneName,
		Date:    "20260807",
		RecvTs:  now.Add(-2 * time.Minute).UnixMilli(),
	}
	if !fresh.FromTradingDay(now) {
		t.Fatal("현지 시각이 없는 신선한 미장 스냅샷이 막혔다")
	}
	old := Quote{
		Present: true,
		TZ:      ussession.ZoneName,
		Date:    "20260807",
		RecvTs:  now.Add(-20 * time.Hour).UnixMilli(),
	}
	if old.FromTradingDay(now) {
		t.Fatal("20시간 전 미장 스냅샷이 통과했다")
	}
}

// 호가는 GSH 에 날짜가 없어 피드가 수신시각에서 date 를 파생한다. 시각 필드는
// loctime(현지)이 hotime 자리에 온다 — 같은 규약으로 판정돼야 한다.
func TestOrderbookFromTradingDayUsesUSLocalClock(t *testing.T) {
	ob := Orderbook{Present: true, TZ: ussession.ZoneName, Date: "20260810", Hotime: "235500"}
	if !ob.FromTradingDay(etAt(2026, 8, 11, 0, 5)) {
		t.Fatal("자정을 넘긴 미장 호가가 버려졌다")
	}
}

// 파서가 새 필드를 실제로 읽어야 위 판정이 동작한다.
func TestParseSnapshotReadsUSFields(t *testing.T) {
	q := ParseSnapshot("AAPL", map[string]string{
		"tz":           " America/New_York ",
		"date":         " 20260807 ",
		"trade_time":   "175952",
		"kor_date":     "20260808",
		"kor_time":     "065952",
		"session":      "애프터마켓",
		"session_code": " after ",
	})
	if q.TZ != "America/New_York" || q.Date != "20260807" || q.KorDate != "20260808" ||
		q.KorTime != "065952" || q.SessionCode != "after" {
		t.Fatalf("Quote = %+v", q)
	}
	ob := ParseOrderbook("AAPL", map[string]string{
		"tz": "America/New_York", "hotime": "175952", "kor_time": "065952",
	})
	if ob.TZ != "America/New_York" || ob.KorTime != "065952" {
		t.Fatalf("Orderbook = %+v", ob)
	}
}

// 봉의 세션 라벨(`s`)을 읽어야 세션별 분리 표시가 가능하다. 라벨이 없는 옛 봉은
// 빈 문자열로 남아야 한다(임의 세션으로 추측 금지).
func TestMinuteBarSessionRoundTrip(t *testing.T) {
	var bar MinuteBar
	if err := jsonUnmarshalBar(`{"ts":1786000000,"o":1,"h":2,"l":1,"c":2,"v":10,"s":"premarket"}`, &bar); err != nil {
		t.Fatal(err)
	}
	if bar.Session != "premarket" {
		t.Fatalf("Session = %q", bar.Session)
	}
	var legacy MinuteBar
	if err := jsonUnmarshalBar(`{"ts":1786000000,"o":1,"h":2,"l":1,"c":2,"v":10}`, &legacy); err != nil {
		t.Fatal(err)
	}
	if legacy.Session != "" {
		t.Fatalf("세션 없는 옛 봉이 %q 로 채워졌다", legacy.Session)
	}
}
