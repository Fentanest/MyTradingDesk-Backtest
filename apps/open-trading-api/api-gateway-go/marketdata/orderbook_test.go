package marketdata

import (
	"reflect"
	"testing"
)

func TestParseOrderbook(t *testing.T) {
	// Shape mirrors what ls-market-feed writes to md:orderbook:{code}.
	h := map[string]string{
		"shcode":           "005930",
		"market":           "kospi",
		"kind":             "orderbook",
		"ask_prices":       "[302000,302500,303000,303500,304000,304500,305000,305500,306000,306500]",
		"ask_volumes":      "[5324,26596,24057,14024,26339,23050,68442,64913,81411,70644]",
		"bid_prices":       "[301500,301000,300500,300000,299500,299000,298500,298000,297500,297000]",
		"bid_volumes":      "[20319,39066,36482,86903,37844,39990,32417,35183,27247,47775]",
		"total_ask_volume": "404800",
		"total_bid_volume": "403226",
		"hotime":           "103736",
		"recv_ts":          "1781141856292",
	}
	ob := ParseOrderbook("005930", h)
	if !ob.Present {
		t.Fatal("expected present")
	}
	if ob.Market != "kospi" || ob.Code != "005930" {
		t.Fatalf("meta: %+v", ob)
	}
	if len(ob.AskPrices) != 10 || ob.AskPrices[0] != 302000 || ob.AskPrices[9] != 306500 {
		t.Fatalf("ask_prices: %v", ob.AskPrices)
	}
	if !reflect.DeepEqual(ob.BidVolumes[:2], []int64{20319, 39066}) {
		t.Fatalf("bid_volumes: %v", ob.BidVolumes)
	}
	if ob.TotalAskVolume != 404800 || ob.TotalBidVolume != 403226 {
		t.Fatalf("totals: %d/%d", ob.TotalAskVolume, ob.TotalBidVolume)
	}
	if ob.Hotime != "103736" || ob.RecvTs != 1781141856292 {
		t.Fatalf("hotime/recv: %s %d", ob.Hotime, ob.RecvTs)
	}
}

func TestParseOrderbookDecimalPrices(t *testing.T) {
	h := map[string]string{
		"shcode":           "TSLA",
		"market":           "us-nasdaq",
		"ask_prices":       "[404.15,404.2]",
		"ask_volumes":      "[300,200]",
		"bid_prices":       "[403.9,403.85]",
		"bid_volumes":      "[250,100]",
		"total_ask_volume": "500",
		"total_bid_volume": "350",
	}
	ob := ParseOrderbook("TSLA", h)
	if len(ob.AskPrices) != 2 || ob.AskPrices[0] != 404.15 || ob.BidPrices[0] != 403.9 {
		t.Fatalf("decimal prices: %+v", ob)
	}
	if !reflect.DeepEqual(ob.AskVolumes, []int64{300, 200}) {
		t.Fatalf("volumes: %+v", ob.AskVolumes)
	}
}

func TestParseOrderbookAbsent(t *testing.T) {
	ob := ParseOrderbook("000660", map[string]string{})
	if ob.Present || len(ob.AskPrices) != 0 {
		t.Fatalf("absent should be empty: %+v", ob)
	}
}

// 축별 뷰 — 통합 스냅샷 하나에서 J/NX/UN 탭이 각자 잔량을 꺼낸다(CLAUDE.md 12).
// 실측 형태(000660, KRX 마감 후): krx 0 / nxt 1014 / unified 1014, 가격 사다리는 공용.
func TestOrderbookAxisViewKeepsAxesSeparate(t *testing.T) {
	h := map[string]string{
		"ask_prices": "[1521000,0,0,0,0,0,0,0,0,0]",
		"bid_prices": "[1520000,0,0,0,0,0,0,0,0,0]",
		"axis":       "unified",
		// 레거시 기본 필드 = 통합
		"ask_volumes": "[1014,0,0,0,0,0,0,0,0,0]", "bid_volumes": "[4189,0,0,0,0,0,0,0,0,0]",
		"total_ask_volume": "8326", "total_bid_volume": "22058",
		"krx_ask_volumes": "[0,0,0,0,0,0,0,0,0,0]", "krx_bid_volumes": "[0,0,0,0,0,0,0,0,0,0]",
		"krx_total_ask_volume": "0", "krx_total_bid_volume": "0",
		"nxt_ask_volumes": "[1014,0,0,0,0,0,0,0,0,0]", "nxt_bid_volumes": "[4189,0,0,0,0,0,0,0,0,0]",
		"nxt_total_ask_volume": "8326", "nxt_total_bid_volume": "22058",
		"unified_ask_volumes": "[1014,0,0,0,0,0,0,0,0,0]", "unified_bid_volumes": "[4189,0,0,0,0,0,0,0,0,0]",
		"unified_total_ask_volume": "8326", "unified_total_bid_volume": "22058",
	}
	ob := ParseOrderbook("000660", h)

	krx, ok := ob.AxisView("krx")
	if !ok {
		t.Fatal("krx axis missing")
	}
	if krx.AskVolumes[0] != 0 || krx.TotalAskVolume != 0 {
		t.Fatalf("krx 축에 다른 축 잔량이 샜다: %+v", krx.AskVolumes)
	}
	if krx.AskPrices[0] != 1521000 {
		t.Fatalf("가격 사다리는 축 공용이어야 한다: %+v", krx.AskPrices)
	}
	if krx.Axis != "krx" {
		t.Fatalf("axis 자기서술 누락: %q", krx.Axis)
	}

	nxt, _ := ob.AxisView("nxt")
	if nxt.AskVolumes[0] != 1014 || nxt.TotalBidVolume != 22058 {
		t.Fatalf("nxt view wrong: %+v", nxt)
	}
	// 원본은 변형되지 않는다.
	if ob.AskVolumes[0] != 1014 || ob.Axis != "unified" {
		t.Fatalf("원본 스냅샷이 변형됐다: %+v", ob)
	}
}

// 축이 없으면 없다고 답해야 한다 — 호출자가 KIS 축별 조회로 내려가거나 "이 세션
// 데이터 없음"으로 표시할 수 있도록. 다른 축으로 대신 채우면 안 된다.
func TestOrderbookAxisViewReportsMissingAxis(t *testing.T) {
	ob := ParseOrderbook("000660", map[string]string{
		"ask_prices": "[1568000,0,0,0,0,0,0,0,0,0]",
		"ask_volumes": "[2395,0,0,0,0,0,0,0,0,0]",
		"axis":        "krx",
		"krx_ask_volumes": "[2395,0,0,0,0,0,0,0,0,0]", "krx_bid_volumes": "[6220,0,0,0,0,0,0,0,0,0]",
	})
	if ob.HasAxis("nxt") {
		t.Fatal("없는 NXT 축을 있다고 답했다")
	}
	if _, ok := ob.AxisView("unified"); ok {
		t.Fatal("없는 통합 축 뷰를 내줬다")
	}
	if _, ok := ob.AxisView("krx"); !ok {
		t.Fatal("있는 krx 축을 못 찾았다")
	}
}
