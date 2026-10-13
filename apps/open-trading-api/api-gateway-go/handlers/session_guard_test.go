package handlers

import "testing"

func TestSessionRoutingFailsClosedWithoutMarketData(t *testing.T) {
	kiwoom := resolveKiwoomRouting(nil, nil, false)
	if !kiwoom.Block || kiwoom.Label != "세션 확인 불가" || kiwoom.DmstStex != "" {
		t.Fatalf("kiwoom missing-session route=%+v; want blocked without guessed venue", kiwoom)
	}
	ls := resolveLsRouting(nil, nil)
	if !ls.Block || ls.Label != "세션 확인 불가" || ls.MbrNo != "" {
		t.Fatalf("LS missing-session route=%+v; want blocked without guessed venue", ls)
	}
}

func TestKiwoomRoutingFor(t *testing.T) {
	cases := []struct {
		name                    string
		krx, nxt, label         string
		isTradingDay, tradeable bool
		wantMarket              bool
		wantBlock               bool
		wantStex, wantTrde      string
		wantZero                bool
	}{
		{"정규 지정가", "regular", "main", "본장", true, true, false, false, "KRX", "0", false},
		{"정규 시장가", "regular", "main", "본장", true, true, true, false, "KRX", "3", false},
		{"시작동시호가", "opening_auction", "closed", "동시호가", true, true, false, false, "KRX", "0", false},
		{"마감동시호가", "closing_auction", "main", "동시호가", true, true, false, false, "KRX", "0", false},
		{"프리장(KRX닫힘,NXT pre)", "closed", "pre", "프리장", true, true, false, false, "NXT", "0", false},
		{"애프터장(KRX닫힘,NXT after)", "closed", "after", "애프터장", true, true, true, false, "NXT", "3", false},
		{"장후시간외종가(NXT닫힘)", "post_offhours_close", "closed", "장후시간외", true, true, false, false, "KRX", "81", true},
		{"폐지 시간외단일가", "post_offhours_single", "closed", "시간외단일가", true, true, false, true, "", "", false},
		{"KRX 애프터 공식 코드 미확인", "krx_aftermarket", "after", "KRX + NXT 애프터마켓", true, true, false, true, "", "", false},
		{"전마감", "closed", "closed", "장마감", true, false, false, true, "", "", false},
		{"휴장일", "closed", "closed", "휴장", false, false, false, true, "", "", false},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			r := kiwoomRoutingFor(c.krx, c.nxt, c.label, c.isTradingDay, c.tradeable, c.wantMarket)
			if r.Block != c.wantBlock {
				t.Fatalf("Block=%v want %v (reason=%q)", r.Block, c.wantBlock, r.Reason)
			}
			if c.wantBlock {
				return
			}
			if r.DmstStex != c.wantStex || r.TrdeTp != c.wantTrde || r.ZeroPrice != c.wantZero {
				t.Fatalf("got stex=%s trde=%s zero=%v; want stex=%s trde=%s zero=%v",
					r.DmstStex, r.TrdeTp, r.ZeroPrice, c.wantStex, c.wantTrde, c.wantZero)
			}
		})
	}
}

func TestLsRoutingFor(t *testing.T) {
	cases := []struct {
		name         string
		krx, nxt     string
		isTradingDay bool
		wantBlock    bool
		wantMbrNo    string
		wantOrdprc   string
		wantZero     bool
	}{
		{"정규 → KRX", "regular", "main", true, false, "KRX", "", false},
		{"동시호가 → KRX", "opening_auction", "closed", true, false, "KRX", "", false},
		{"프리장 → NXT", "closed", "pre", true, false, "NXT", "", false},
		{"애프터장 → NXT", "closed", "after", true, false, "NXT", "", false},
		{"시행 전 시간외단일가 → 82", "post_offhours_single", "closed", true, false, "KRX", "82", false},
		{"KRX 애프터 LS typed 차단", "krx_aftermarket", "after", true, true, "", "", false},
		{"장후시간외(NXT닫힘) → 81 가격0", "post_offhours_close", "closed", true, false, "KRX", "81", true},
		{"전마감 → 차단", "closed", "closed", true, true, "", "", false},
		{"휴장일 → 차단", "closed", "closed", false, true, "", "", false},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			r := lsRoutingFor(c.krx, c.nxt, "라벨", c.isTradingDay)
			if r.Block != c.wantBlock {
				t.Fatalf("Block=%v want %v (reason=%q)", r.Block, c.wantBlock, r.Reason)
			}
			if c.wantBlock {
				return
			}
			if r.MbrNo != c.wantMbrNo || r.OrdprcPtn != c.wantOrdprc || r.ZeroPrice != c.wantZero {
				t.Fatalf("got MbrNo=%q ordprc=%q zero=%v; want %q/%q/%v",
					r.MbrNo, r.OrdprcPtn, r.ZeroPrice, c.wantMbrNo, c.wantOrdprc, c.wantZero)
			}
		})
	}
}

func TestRequestedVenueOverridesContinuousRoutesOnly(t *testing.T) {
	kiwoom := applyKiwoomRequestedVenue(
		kiwoomRouting{DmstStex: "KRX", TrdeTp: "0"},
		"SOR",
	)
	if kiwoom.DmstStex != "SOR" {
		t.Fatalf("kiwoom venue=%q want SOR", kiwoom.DmstStex)
	}
	kiwoomAuction := applyKiwoomRequestedVenue(
		kiwoomRouting{DmstStex: "KRX", TrdeTp: "81"},
		"NXT",
	)
	if kiwoomAuction.DmstStex != "KRX" {
		t.Fatalf("off-hours venue changed to %q", kiwoomAuction.DmstStex)
	}

	ls, err := applyLsRequestedVenue(lsRouting{MbrNo: "KRX"}, "NXT")
	if err != nil || ls.MbrNo != "NXT" {
		t.Fatalf("ls route=%+v err=%v; want NXT", ls, err)
	}
	if _, err := applyLsRequestedVenue(lsRouting{MbrNo: "KRX"}, "SOR"); err == nil {
		t.Fatal("LS SOR must be rejected instead of silently becoming KRX")
	}
}

// These two references are the pre-Track-4 branch ladders. The exhaustive test
// below is the before/after proof: consolidation may move decisions, never
// change a broker field, reason, label, or fail-closed result.
func expectedKiwoomRoutingFor(krx, nxt, label string, isTradingDay, tradeable, wantMarket bool) kiwoomRouting {
	continuous := func(stex, lbl string) kiwoomRouting {
		trdeTp := "0"
		if wantMarket {
			trdeTp = "3"
		}
		return kiwoomRouting{DmstStex: stex, TrdeTp: trdeTp, Label: lbl}
	}
	if !isTradingDay {
		return kiwoomRouting{Block: true, Reason: "휴장일 — 키움 주문 불가", Label: "휴장"}
	}
	if krx == "regular" || krx == "opening_auction" || krx == "closing_auction" {
		return continuous("KRX", label)
	}
	if krx == "krx_aftermarket" {
		return kiwoomRouting{Block: true, Reason: "kiwoom_aftermarket_order_code_unconfirmed", Label: "KRX 애프터마켓"}
	}
	if nxt == "pre" || nxt == "main" || nxt == "after" {
		route := continuous("NXT", label)
		route.GTPAllowed = nxt == "pre"
		return route
	}
	if krx == "post_offhours_close" {
		return kiwoomRouting{DmstStex: "KRX", TrdeTp: "81", ZeroPrice: true, Label: "장후시간외"}
	}
	if krx == "post_offhours_single" {
		return kiwoomRouting{Block: true, Reason: "abolished_kiwoom_trde_tp_62", Label: "시행 전 시간외단일가"}
	}
	if !tradeable {
		return kiwoomRouting{Block: true, Reason: "장 마감 — 키움 주문 불가", Label: "장마감"}
	}
	return kiwoomRouting{Block: true, Reason: "현재 비거래 시간대 — 키움 주문 불가", Label: label}
}

func expectedLsRoutingFor(krx, nxt, label string, isTradingDay bool) lsRouting {
	if !isTradingDay {
		return lsRouting{Block: true, Reason: "휴장일 — LS 주문 불가", Label: "휴장"}
	}
	if krx == "regular" || krx == "opening_auction" || krx == "closing_auction" {
		return lsRouting{MbrNo: "KRX", Label: label}
	}
	if krx == "krx_aftermarket" {
		return lsRouting{Block: true, Reason: "ls_aftermarket_ordptncode_unconfirmed", Label: "KRX 애프터마켓"}
	}
	if nxt == "pre" || nxt == "main" || nxt == "after" {
		return lsRouting{MbrNo: "NXT", Label: label}
	}
	if krx == "post_offhours_close" {
		return lsRouting{MbrNo: "KRX", OrdprcPtn: "81", ZeroPrice: true, Label: "장후시간외"}
	}
	if krx == "post_offhours_single" {
		return lsRouting{MbrNo: "KRX", OrdprcPtn: "82", Label: "시간외단일가"}
	}
	return lsRouting{Block: true, Reason: "장 마감 — LS 주문 불가", Label: label}
}

func TestDomesticRoutingConsolidationPreservesLegacyAndAppliesN18Exceptions(t *testing.T) {
	krxPhases := []string{
		"closed", "regular", "opening_auction", "closing_auction",
		"post_offhours_close", "post_offhours_single", "krx_aftermarket", "unknown",
	}
	nxtPhases := []string{"closed", "pre", "main", "after", "unknown"}
	labels := []string{"", "원래 라벨"}
	bools := []bool{false, true}

	for _, krx := range krxPhases {
		for _, nxt := range nxtPhases {
			for _, label := range labels {
				for _, tradingDay := range bools {
					for _, tradeable := range bools {
						for _, wantMarket := range bools {
							got := kiwoomRoutingFor(krx, nxt, label, tradingDay, tradeable, wantMarket)
							want := expectedKiwoomRoutingFor(krx, nxt, label, tradingDay, tradeable, wantMarket)
							if got != want {
								t.Fatalf("kiwoom changed krx=%q nxt=%q label=%q day=%v tradeable=%v market=%v\n got=%+v\nwant=%+v",
									krx, nxt, label, tradingDay, tradeable, wantMarket, got, want)
							}
						}
					}

					got := lsRoutingFor(krx, nxt, label, tradingDay)
					want := expectedLsRoutingFor(krx, nxt, label, tradingDay)
					if got != want {
						t.Fatalf("LS changed krx=%q nxt=%q label=%q day=%v\n got=%+v\nwant=%+v",
							krx, nxt, label, tradingDay, got, want)
					}
				}
			}
		}
	}
}

func TestN18KiwoomMarketOperationAftermarketCodes(t *testing.T) {
	for code, want := range map[string]string{"g": "krx_aftermarket_open", "h": "krx_aftermarket_close"} {
		got, ok := kiwoomMarketOperationPhase(code)
		if !ok || got != want {
			t.Fatalf("code=%s got=%s ok=%v", code, got, ok)
		}
	}
	if _, ok := kiwoomMarketOperationPhase("9"); ok {
		t.Fatal("기존 전체장마감 코드를 새 애프터 이벤트로 해석했다")
	}
}
