package marketdata

// 시장 단위 실시간 투자자 매매추이 — ls-market-feed가 LS BMT/UBT 프레임을 정규화해
// 발행하는 md:investor:* 버스를 읽는다.
//
// 계약 근거: docs/broker-apis/ls-sec-openapi-structure-and-functional-spec-ko.md §12.3~§12.5.
//
//	md:investor:{venue}:{market}                   HASH     최신 스냅샷(당일 누적, 프레임마다 통째 교체)
//	md:investor:{venue}:{market}                   Pub/Sub  프레임마다 같은 모양의 flat JSON
//	md:investor:{venue}:{market}:series:{YYYYMMDD} LIST     거래일별 분당 1건(오래된→최신)
//
// 세 경로 모두 "전 값이 문자열인 flat JSON"이라 파서 하나(ParseInvestorSnapshot)로
// 처리한다. 조회형 t1602(/api/markets/investor-time-trend)는 그대로 남아 있고, 이
// 경로는 추가 push 경로다 — 게이트웨이는 둘을 서버에서 섞지 않는다(계약 §6.4).

import (
	"context"
	"encoding/json"
	"strconv"
	"strings"
	"time"

	"github.com/redis/go-redis/v9"
)

const (
	// investorSeriesDefaultLimit / investorSeriesMaxLimit는 피드의
	// investorKeepPoints(720 = 분당 1건 × 12시간)와 같은 축이다.
	investorSeriesDefaultLimit = 420
	investorSeriesMaxLimit     = 720
)

// kstZone은 거래일 판정 기준이다. 투자자 프레임은 날짜 없는 label("HH:MM")/time
// ("HHMMSS"+2)만 들고 있어서, 거래일 축은 피드가 실어 보내는 date 필드뿐이다.
var kstZone = time.FixedZone("KST", 9*3600)

// tradeDateKST는 KST 달력일("YYYYMMDD") — 피드 investorTradeDate와 같은 규약이다.
// BMT/UBT는 KRX/통합 시장 TR이라 야간 세션이 없어 KST 달력일 = 거래일이다.
func tradeDateKST(t time.Time) string { return t.In(kstZone).Format("20060102") }

// investorKey는 스냅샷 HASH이자 pub/sub 채널명이다(md:market-status 선례 — Redis는
// 키 공간과 채널 공간이 분리돼 있어 같은 문자열을 써도 충돌하지 않는다).
func investorKey(target string) string { return "md:investor:" + target }

// investorSeriesKey는 거래일 스코프다. 날짜가 키에 없으면 LTRIM 720(=12시간분)이
// 하루치 ~460건을 밀어내지 못해 전일 09:00~15:30 엔트리가 오늘 곡선으로 그려진다.
func investorSeriesKey(target, date string) string {
	return "md:investor:" + target + ":series:" + date
}

// InvestorBreakdown은 주체별 값 묶음 — core-engine InvestorBreakdown(ls_rest.rs)과
// JSON 이름이 1:1이라 조회형 t1602 응답(rows[].investors)과 같은 키로 섞어 쓸 수
// 있다. 프레임에 등장하지 않은 주체는 0(등장 여부는 SlotCodes로 구분한다).
type InvestorBreakdown struct {
	PrivateFund         float64 `json:"private_fund"`         // 사모펀드 0000
	Securities          float64 `json:"securities"`           // 증권(금융투자) 0001
	Insurance           float64 `json:"insurance"`            // 보험 0002
	InvestTrust         float64 `json:"invest_trust"`         // 투신 0003
	Bank                float64 `json:"bank"`                 // 은행 0004
	MerchantBank        float64 `json:"merchant_bank"`        // 종금 0005
	PensionFund         float64 `json:"pension_fund"`         // 기금 0006
	OtherCorp           float64 `json:"other_corp"`           // 기타법인 0007
	Individual          float64 `json:"individual"`           // 개인 0008
	ForeignRegistered   float64 `json:"foreign_registered"`   // 등록외국인 0009
	ForeignUnregistered float64 `json:"foreign_unregistered"` // 미등록외국인 0010
	StateOrg            float64 `json:"state_org"`            // 국가/지자체 0011
	ForeignTotal        float64 `json:"foreign_total"`        // 외인계 0017
	InstitutionTotal    float64 `json:"institution_total"`    // 기관계 0018
	OtherTotal          float64 `json:"other_total"`          // 기타계 0099
}

// InvestorSnapshot은 한 프레임(= 한 분)의 시장 전체 투자자 누적 순매수다.
// Venue는 피드 어휘(md:* 키), Exchange는 조회형 t1602 exchgubun 축이라 소비층이
// 두 소스를 같은 키로 조인할 수 있다.
type InvestorSnapshot struct {
	Target   string `json:"target"`   // "krx:kospi"
	Venue    string `json:"venue"`    // krx | unified
	Exchange string `json:"exchange"` // K | U (t1602 exchgubun 축)
	Market   string `json:"market"`   // kospi | kosdaq
	TrCd     string `json:"tr_cd"`    // BMT | UBT
	Upcode   string `json:"upcode"`   // 001 | 301
	ExUpcode string `json:"ex_upcode"`
	// Date는 거래일(KST YYYYMMDD). 프레임에는 날짜가 없어(Time/Label 둘 다 시각만)
	// 전일 누적과 당일 누적을 구분할 단서가 이 필드뿐이다.
	Date string `json:"date"`
	// Time은 LS 원문 8자리(HHMMSS + 2자리) 그대로 — 정렬/중복제거 키다.
	Time    string `json:"time"`
	Label   string `json:"label"` // HH:MM (t1602 label과 같은 규약)
	Session string `json:"session"`
	RecvTs  int64  `json:"recv_ts"`
	// 단위는 피드가 정규화한 뒤 페이로드에 실어 보낸다(오적용 즉시 식별용).
	ValueUnit  string `json:"value_unit"`  // "백만원"
	VolumeUnit string `json:"volume_unit"` // "천주"
	// ValueScale/VolumeScale은 피드가 적용한 배율이다(정규화 = 원문 × scale — 계약
	// §3.2 표). 금액 원문이 이미 백만원임을 UBT 원문↔Redis↔t1602 및 BMT/NBT
	// 비전파 실측으로 확정해 기본 scale=1로 내렸다. 이 필드는 롤링 배포 중 남은
	// legacy scale=100 엔트리를 소비자가 원문으로 복원하는 호환 계약이다.
	// 이 값이 응답에 실려야 소비자가 원문(= 값 ÷ scale)을 복원해 단위 오적용을 즉시
	// 식별할 수 있다(계약 §9.4의 "단위 오적용 방어"). 게이트웨이는 값을 재환산하지
	// 않고 배율만 그대로 전달한다.
	//
	// 포인터 + omitempty인 이유는 Quote.Strength와 같다: 피드는 항상 1 이상을 싣지만
	// (wsmanager가 <=0을 1로 클램프) 배율 필드가 없는 페이로드에서 0을 내보내면
	// 소비자의 ÷scale이 무한대가 된다. "배율 미상"은 0이 아니라 필드 부재로 알린다.
	ValueScale      *int64            `json:"value_scale,omitempty"`
	VolumeScale     *int64            `json:"volume_scale,omitempty"`
	NetValue        InvestorBreakdown `json:"net_value"`
	NetVolume       InvestorBreakdown `json:"net_volume"`
	TotalBuyValue   float64           `json:"total_buy_value"`
	TotalSellValue  float64           `json:"total_sell_value"`
	TotalBuyVolume  float64           `json:"total_buy_volume"`
	TotalSellVolume float64           `json:"total_sell_volume"`
	// NetCheckValue는 주체 5종 순매수 합(제로섬) — 0 근방을 벗어나면 슬롯 누락 신호.
	NetCheckValue float64 `json:"net_check_value"`
	// SlotCodes는 이 프레임에 실제로 등장한 tjjcodeN 값이다. "정보 없음"과 0을
	// 구분하는 유일한 단서라 그대로 노출한다.
	SlotCodes []string `json:"slot_codes"`
	Present   bool     `json:"present"` // ParseSnapshot 선례: HASH가 비면 false
}

// investorFieldPtr는 정규화 필드명 → 해당 주체 슬롯 포인터. 미상 이름은 nil이라
// 호출부가 조용히 버린다(피드가 필드를 추가해도 게이트웨이는 깨지지 않는다).
func investorFieldPtr(b *InvestorBreakdown, field string) *float64 {
	switch field {
	case "private_fund":
		return &b.PrivateFund
	case "securities":
		return &b.Securities
	case "insurance":
		return &b.Insurance
	case "invest_trust":
		return &b.InvestTrust
	case "bank":
		return &b.Bank
	case "merchant_bank":
		return &b.MerchantBank
	case "pension_fund":
		return &b.PensionFund
	case "other_corp":
		return &b.OtherCorp
	case "individual":
		return &b.Individual
	case "foreign_registered":
		return &b.ForeignRegistered
	case "foreign_unregistered":
		return &b.ForeignUnregistered
	case "state_org":
		return &b.StateOrg
	case "foreign_total":
		return &b.ForeignTotal
	case "institution_total":
		return &b.InstitutionTotal
	case "other_total":
		return &b.OtherTotal
	}
	return nil
}

// investorScale은 배율 문자열("정규화 = 원문 × scale")을 파싱한다. 빈 값/파싱 실패/
// 0 이하는 nil이다 — 배율 미상을 0이나 1로 위장하면 소비자가 원문 복원(÷ scale)을
// 조용히 틀리게 한다. 피드는 항상 1 이상을 싣는다(wsmanager.go의 <=0 클램프).
func investorScale(raw string) *int64 {
	v, err := strconv.ParseInt(strings.TrimSpace(raw), 10, 64)
	if err != nil || v <= 0 {
		return nil
	}
	return &v
}

// ParseInvestorSnapshot은 flat 문자열 맵(HASH / pub-sub 페이로드 / series 엔트리
// — 셋 다 같은 모양)을 InvestorSnapshot으로 바꾼다. 순수 함수라 표 테스트 대상이고,
// 누락 필드에 관대하다.
func ParseInvestorSnapshot(target string, h map[string]string) InvestorSnapshot {
	// SlotCodes는 비어도 null이 아니라 []로 나가야 한다 — 프론트 타입이 string[]이라
	// null이면 매 호출부에 가드가 필요해진다.
	s := InvestorSnapshot{Target: target, SlotCodes: []string{}, Present: len(h) > 0}
	if !s.Present {
		return s
	}
	// 페이로드에 target이 있으면 그 값을 우선한다(채널명 파싱 오차 방지).
	if v := strings.TrimSpace(h["target"]); v != "" {
		s.Target = v
	}
	s.Venue = h["venue"]
	s.Exchange = h["exchange"]
	s.Market = h["market"]
	s.TrCd = h["tr_cd"]
	s.Upcode = h["upcode"]
	s.ExUpcode = h["ex_upcode"]
	s.Date = strings.TrimSpace(h["date"])
	s.Time = h["time"]
	s.Label = h["label"]
	s.Session = h["session"]
	s.RecvTs = atoiSafe(h["recv_ts"])
	s.ValueUnit = h["value_unit"]
	s.VolumeUnit = h["volume_unit"]
	s.ValueScale = investorScale(h["value_scale"])
	s.VolumeScale = investorScale(h["volume_scale"])
	s.TotalBuyValue = atof(h["total_buy_value"])
	s.TotalSellValue = atof(h["total_sell_value"])
	s.TotalBuyVolume = atof(h["total_buy_volume"])
	s.TotalSellVolume = atof(h["total_sell_volume"])
	s.NetCheckValue = atof(h["net_check_value"])
	for _, code := range strings.Split(h["slot_codes"], ",") {
		if code = strings.TrimSpace(code); code != "" {
			s.SlotCodes = append(s.SlotCodes, code)
		}
	}
	// net_value_* / net_volume_* 는 등장한 주체만 존재한다 — 접두로 훑어 채운다.
	for key, raw := range h {
		switch {
		case strings.HasPrefix(key, "net_value_"):
			if p := investorFieldPtr(&s.NetValue, strings.TrimPrefix(key, "net_value_")); p != nil {
				*p = atof(raw)
			}
		case strings.HasPrefix(key, "net_volume_"):
			if p := investorFieldPtr(&s.NetVolume, strings.TrimPrefix(key, "net_volume_")); p != nil {
				*p = atof(raw)
			}
		}
	}
	return s
}

// InvestorSnapshot은 한 타깃의 최신 스냅샷(md:investor:{target} HASH)을 읽는다.
// 아직 프레임이 없으면 Present=false인 빈 스냅샷을 돌려준다(에러 아님) — 호출자는
// 조회형 t1602로 폴백한다.
//
// **거래일 게이트**: HASH TTL은 26h라 마지막 프레임이 15:40이면 익일 17:40까지 살아
// 있다. 즉 다음 거래일 개장 시점에 전일 누적이 그대로 남아 있으므로, 날짜가 오늘이
// 아니면 Present=false로 내린다(값은 Date와 함께 그대로 실려 진단은 가능하다).
// 카드가 "오늘 시장 전체 당일 누적"이라 전일 값을 present=true로 주면 그대로 오늘
// 값으로 그려진다.
func (c *Client) InvestorSnapshot(ctx context.Context, target string) (InvestorSnapshot, error) {
	h, err := c.rdb.HGetAll(ctx, investorKey(target)).Result()
	if err != nil && err != redis.Nil {
		return InvestorSnapshot{Target: target}, err
	}
	snap := ParseInvestorSnapshot(target, h)
	if snap.Present && snap.Date != "" && snap.Date != tradeDateKST(time.Now()) {
		snap.Present = false
	}
	return snap, nil
}

// InvestorSeries는 분당 1건 시계열(md:investor:{target}:series:{거래일} LIST,
// 오래된→최신)의 최근 limit건을 읽는다. 엔트리 JSON은 pub/sub 페이로드와 완전히 같은
// flat JSON이다.
//
// 읽는 키가 당일 거래일 스코프라 전일 엔트리는 애초에 섞이지 않는다. 엔트리별 Date
// 확인은 2차 방어선이다(피드가 date 없이 쓴 구버전 페이로드 대비).
//
// 피드 재시작 직후에는 같은 label이 2건 들어올 수 있다(직전 label 미상 → RPush).
// 소비자는 Time 기준 last-wins로 처리해야 한다(계약 §3.3).
func (c *Client) InvestorSeries(ctx context.Context, target string, limit int) ([]InvestorSnapshot, error) {
	if limit <= 0 {
		limit = investorSeriesDefaultLimit
	}
	if limit > investorSeriesMaxLimit {
		limit = investorSeriesMaxLimit
	}
	today := tradeDateKST(time.Now())
	rows, err := c.rdb.LRange(ctx, investorSeriesKey(target, today), int64(-limit), -1).Result()
	if err != nil && err != redis.Nil {
		return nil, err
	}
	out := make([]InvestorSnapshot, 0, len(rows))
	for _, row := range rows {
		var fields map[string]string
		if json.Unmarshal([]byte(row), &fields) != nil {
			continue
		}
		snap := ParseInvestorSnapshot(target, fields)
		if snap.Date != "" && snap.Date != today {
			continue
		}
		out = append(out, snap)
	}
	return out, nil
}

// InvestorStream은 한 타깃 채널(md:investor:{target})을 구독해 프레임마다 파싱된
// 스냅샷을 흘린다. TickStream과 동일한 형태(버퍼 채널 + goroutine + cleanup)이고,
// ctx 취소나 cleanup 호출 시 채널이 닫힌다.
//
// 프레임 주기가 분 단위라 버퍼는 작게 잡는다(체결 틱과 달리 폭주하지 않는다).
func (c *Client) InvestorStream(ctx context.Context, target string) (<-chan InvestorSnapshot, func()) {
	channel := investorKey(target)
	sub := c.rdb.Subscribe(ctx, channel)
	out := make(chan InvestorSnapshot, 32)
	go func() {
		defer close(out)
		ch := sub.Channel()
		for {
			select {
			case <-ctx.Done():
				return
			case msg, ok := <-ch:
				if !ok {
					return
				}
				var fields map[string]string
				if err := json.Unmarshal([]byte(msg.Payload), &fields); err != nil {
					continue
				}
				select {
				case out <- ParseInvestorSnapshot(target, fields):
				case <-ctx.Done():
					return
				}
			}
		}
	}()
	return out, func() { _ = sub.Close() }
}
