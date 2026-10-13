package marketdata

import (
	"encoding/json"
	"reflect"
	"strings"
	"testing"
	"time"
)

// investorHash는 ls-market-feed가 md:investor:krx:kospi에 쓰는 모양 그대로다
// (계약 §3.2 — 전 값 문자열 flat, 등장한 주체만 필드가 있다).
func investorHash() map[string]string {
	return map[string]string{
		"kind":         "investor",
		"target":       "krx:kospi",
		"venue":        "krx",
		"exchange":     "K",
		"market":       "kospi",
		"tr_cd":        "BMT",
		"upcode":       "001",
		"ex_upcode":    "K001",
		"date":         "20260803",
		"time":         "09510001",
		"label":        "09:51",
		"session":      "정규장",
		"recv_ts":      "1785000000123",
		"value_unit":   "백만원",
		"volume_unit":  "천주",
		"value_scale":  "100",
		"volume_scale": "1",
		"slot_codes":   "0000,0008,0017,0018,0001,0003,0004,0002,0005,0006,0011,0007",

		"net_value_individual":        "-123400",
		"net_value_foreign_total":     "98700",
		"net_value_institution_total": "23400",
		"net_value_other_corp":        "1200",
		"net_value_state_org":         "100",
		"net_value_securities":        "15000",
		"net_value_invest_trust":      "4000",
		"net_value_private_fund":      "2000",
		"net_value_bank":              "800",
		"net_value_insurance":         "600",
		"net_value_merchant_bank":     "0",
		"net_value_pension_fund":      "1000",

		"net_volume_individual":    "-5000",
		"net_volume_foreign_total": "3000",

		"total_buy_value":   "3999300",
		"total_sell_value":  "3999300",
		"total_buy_volume":  "198130",
		"total_sell_volume": "198130",
		"net_check_value":   "0",
	}
}

func TestParseInvestorSnapshot(t *testing.T) {
	s := ParseInvestorSnapshot("krx:kospi", investorHash())
	if !s.Present {
		t.Fatal("expected present")
	}
	if s.Target != "krx:kospi" || s.Venue != "krx" || s.Exchange != "K" || s.Market != "kospi" {
		t.Fatalf("meta: %+v", s)
	}
	if s.TrCd != "BMT" || s.Upcode != "001" || s.ExUpcode != "K001" {
		t.Fatalf("tr meta: %+v", s)
	}
	if s.Time != "09510001" || s.Label != "09:51" || s.Session != "정규장" {
		t.Fatalf("time meta: %+v", s)
	}
	// 거래일은 전일 누적을 오늘 곡선으로 그리지 않기 위한 유일한 축이다.
	if s.Date != "20260803" {
		t.Fatalf("date: %+v", s)
	}
	if s.RecvTs != 1785000000123 {
		t.Fatalf("recv_ts: %d", s.RecvTs)
	}
	if s.ValueUnit != "백만원" || s.VolumeUnit != "천주" {
		t.Fatalf("units: %+v", s)
	}
	// 배율은 소비자가 원문(= 값 ÷ scale)을 복원해 단위 오적용을 식별하는 축이라
	// 게이트웨이가 버리면 안 된다(계약 §9.4).
	if s.ValueScale == nil || *s.ValueScale != 100 || s.VolumeScale == nil || *s.VolumeScale != 1 {
		t.Fatalf("scales: %+v", s)
	}
	if s.NetValue.Individual != -123400 || s.NetValue.ForeignTotal != 98700 || s.NetValue.InstitutionTotal != 23400 {
		t.Fatalf("net_value 주체: %+v", s.NetValue)
	}
	if s.NetValue.Securities != 15000 || s.NetValue.PensionFund != 1000 || s.NetValue.StateOrg != 100 {
		t.Fatalf("net_value 기관세부: %+v", s.NetValue)
	}
	if s.NetVolume.Individual != -5000 || s.NetVolume.ForeignTotal != 3000 {
		t.Fatalf("net_volume: %+v", s.NetVolume)
	}
	// 프레임에 없던 주체(등록/미등록 외국인, 기타계)는 0으로 남는다 — 등장 여부는
	// SlotCodes로 구분한다.
	if s.NetValue.ForeignRegistered != 0 || s.NetValue.OtherTotal != 0 {
		t.Fatalf("미등장 주체는 0이어야 한다: %+v", s.NetValue)
	}
	if s.TotalBuyValue != 3999300 || s.TotalSellVolume != 198130 || s.NetCheckValue != 0 {
		t.Fatalf("집계: %+v", s)
	}
	want := []string{"0000", "0008", "0017", "0018", "0001", "0003", "0004", "0002", "0005", "0006", "0011", "0007"}
	if !reflect.DeepEqual(s.SlotCodes, want) {
		t.Fatalf("slot_codes: %v", s.SlotCodes)
	}
}

// 프레임이 아직 없는 타깃은 에러가 아니라 present=false다 — 호출자가 조회형
// t1602로 폴백할 수 있어야 한다(계약 §6.2).
func TestParseInvestorSnapshotAbsent(t *testing.T) {
	s := ParseInvestorSnapshot("unified:kospi", map[string]string{})
	if s.Present || s.Target != "unified:kospi" || len(s.SlotCodes) != 0 {
		t.Fatalf("absent should be empty: %+v", s)
	}
}

// 거래일 키는 KST 달력일이다. UTC로 끊으면 09:00 KST 개장 프레임이 전일 키로 가서
// 개장 직후 시계열이 통째로 빈다.
func TestTradeDateKST(t *testing.T) {
	cases := map[string]time.Time{
		// 2026-08-03 09:30 KST
		"20260803": time.Date(2026, 8, 3, 0, 30, 0, 0, time.UTC),
		// 2026-08-04 08:30 KST (UTC로는 아직 8/3)
		"20260804": time.Date(2026, 8, 3, 23, 30, 0, 0, time.UTC),
	}
	for want, at := range cases {
		if got := tradeDateKST(at); got != want {
			t.Errorf("tradeDateKST(%s)=%q want %q", at, got, want)
		}
	}
	if got := investorSeriesKey("krx:kospi", "20260803"); got != "md:investor:krx:kospi:series:20260803" {
		t.Errorf("investorSeriesKey=%q", got)
	}
}

// 단위/배율은 API 응답 JSON에 피드 페이로드와 **같은 이름**으로 나가야 한다.
// 프론트는 이 키로만 100배 오적용을 식별할 수 있다(계약 §9.4).
func TestInvestorSnapshotJSONCarriesScale(t *testing.T) {
	raw, err := json.Marshal(ParseInvestorSnapshot("krx:kospi", investorHash()))
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	var out map[string]any
	if err := json.Unmarshal(raw, &out); err != nil {
		t.Fatalf("unmarshal: %v", err)
	}
	for key, want := range map[string]any{
		"value_unit":   "백만원",
		"volume_unit":  "천주",
		"value_scale":  float64(100),
		"volume_scale": float64(1),
	} {
		if got, ok := out[key]; !ok || got != want {
			t.Fatalf("%s: got %v (present=%v) want %v", key, got, ok, want)
		}
	}
}

// 배율이 없거나 망가진 페이로드는 0/1로 위장하지 않고 필드를 생략한다 — 소비자가
// 값 ÷ scale 로 원문을 복원하므로 0은 무한대, 1은 "원문 그대로"라는 거짓말이 된다.
func TestInvestorSnapshotScaleAbsentIsOmitted(t *testing.T) {
	h := investorHash()
	delete(h, "value_scale")
	h["volume_scale"] = "0"
	s := ParseInvestorSnapshot("krx:kospi", h)
	if s.ValueScale != nil || s.VolumeScale != nil {
		t.Fatalf("배율 미상은 nil이어야 한다: %+v", s)
	}
	raw, err := json.Marshal(s)
	if err != nil {
		t.Fatalf("marshal: %v", err)
	}
	if strings.Contains(string(raw), "value_scale") || strings.Contains(string(raw), "volume_scale") {
		t.Fatalf("배율 미상인데 JSON에 키가 남았다: %s", raw)
	}
}

// 피드가 모르는 주체 필드를 추가해도 게이트웨이는 깨지지 않고 나머지를 채운다.
func TestParseInvestorSnapshotUnknownFieldIgnored(t *testing.T) {
	h := map[string]string{
		"target":                  "krx:kosdaq",
		"net_value_individual":    "10",
		"net_value_martian_fund":  "999",
		"net_volume_martian_fund": "999",
	}
	s := ParseInvestorSnapshot("krx:kosdaq", h)
	if s.NetValue.Individual != 10 {
		t.Fatalf("individual: %+v", s.NetValue)
	}
}
