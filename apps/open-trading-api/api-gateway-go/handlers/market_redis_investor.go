package handlers

// 시장 단위 실시간 투자자 매매추이 — LS BMT/UBT 프레임을 ls-market-feed가 정규화해
// 올린 md:investor:* 버스를 읽어 스냅샷/시계열(JSON)과 push(SSE)로 서비스한다.
//
// 계약 근거: docs/broker-apis/ls-sec-openapi-structure-and-functional-spec-ko.md §12.3~§12.5.
//
// 조회형 t1602 경로(/api/markets/investor-time-trend, 60s 캐시)는 그대로 남는다 —
// 이 파일은 추가 경로이고, 실시간이 없을 때의 폴백 판단은 프론트가 한다(계약 §6.4).
// 게이트웨이가 서버에서 두 소스를 섞지 않는 이유: LS 호출 예산과 단위 책임이
// 뒤엉키기 때문이다.

import (
	"context"
	"strings"

	"github.com/gofiber/fiber/v2"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

const (
	// series 기본/상한 — 피드 investorKeepPoints(720 = 분당 1건 × 12시간)와 같은 축.
	investorSeriesDefaultLimit = 420
	investorSeriesMaxLimit     = 720
)

// investorRealtimeTargets는 tr_key가 확정된 타깃 — 조건 없이 통과한다.
// 피드 investorCatalog / 프론트 investorRealtimeVenue와 **함께** 갱신해야 하는
// 커플링 지점이다(계약 §1.1 표가 원본, 승격 절차는 §1.3).
//
// 확정 근거는 두 갈래다.
//   - 스펙 문언: BMT 001/301(업종코드 열거), UBT U001(req/res 예시에 문자 그대로).
//   - 장중 프레임 실측(2026-08-03 09:03~09:11 KST, scripts/ls-investor-trkey-verify.py):
//     UBT U301 / NBT N001 / NBT N301 을 8분간 각 16프레임 수신했고, 같은 시각 대조군
//     BMT 001 도 16프레임이라 **대조가 성립한다**. 전 키가 ex_upcode로 등록 키를 그대로
//     에코했고 제로섬 잔차는 0~1(반올림)이었다. 결정적으로 코스닥 3축을 동시 등록해
//     같은 tjjtime 프레임을 대조하면 **12개 주체 전부에서 U301 == BMT 301 + N301** 이
//     일치하고 U301 == N301 은 거짓이다 — 통합 키가 NXT 값만 싣는 가짜 통합이 아니라
//     진짜 합산 스트림이라는 뜻이라, 이 셋을 무조건 통과 목록으로 올려도 다른 세션 값을
//     덮어쓰지 않는다(CLAUDE.md 규칙 12 저촉 없음).
var investorRealtimeTargets = map[string]bool{
	"krx:kospi":      true, // BMT 001
	"krx:kosdaq":     true, // BMT 301
	"unified:kospi":  true, // UBT U001
	"unified:kosdaq": true, // UBT U301 — 2026-08-03 실측 승격
	"nxt:kospi":      true, // NBT N001 — 2026-08-03 실측 승격
	"nxt:kosdaq":     true, // NBT N301 — 2026-08-03 실측 승격
}

// investorCandidateTargets는 피드 카탈로그에 **미검증(Unverified)** 으로 등재된 후보다.
// 값은 그 타깃이 내야 하는 업종코드(프레임 body.upcode) — 아래 upcode 대조에 쓴다.
// 후보의 tr_key는 스펙 열거가 아니라 접두 규약("U/N + 업종코드")과 업종코드 열거를
// 합성한 값이고, 피드에서도 기본 비활성이라 LS_FEED_INVESTOR_TARGETS로 켜지 않는 한
// 그 키는 Redis에 아예 존재하지 않는다.
//
// **현재 후보는 없다** — 마지막 3종(U301/N001/N301)이 2026-08-03 정규장 실측으로 위
// 확정 목록에 올라갔다. 표를 비운 채 남기는 이유는 게이트 메커니즘(아래
// investorCandidateOpen / investorCandidateReady / upcode 대조)이 **다음 후보의 통로**
// 이기 때문이다. 새 후보는 여기에 {타깃: 기대 업종코드} 한 줄만 추가하면 되고, 그
// 순간부터 "오늘 프레임이 실제로 올라왔는가"라는 데이터 판정이 그대로 적용된다.
var investorCandidateTargets = map[string]string{}

// investorCandidateOpen은 후보 타깃을 열어도 되는지 **데이터로** 판정한다.
//
// 왜 정적 차단이 아니라 데이터 판정인가:
//   - LS 등록 ack는 tr_key 유효성을 검증하지 않는다(2026-08-03 실측 — 없는 업종코드,
//     접두 오류, 빈 키까지 전부 rsp_cd=00000). 그래서 "피드가 등록했다"는 사실 자체는
//     근거가 못 되고, 유일한 증거는 **오늘 프레임이 실제로 올라왔는가**다.
//   - 그 증거는 마침 이 게이트웨이가 이미 읽는 값이다. InvestorSnapshot은 HASH의
//     date가 오늘이 아니면 Present=false로 내리므로(거래일 게이트), 조용한 빈 스트림
//     이나 전일 잔류 키는 자동으로 탈락한다.
//   - 실패는 항상 닫히는 쪽이다: 키 없음/Redis 오류/전일 데이터 → 400 → 프론트는
//     지금처럼 조회형 60초 폴링을 유지한다(계약 §6.4, 규칙 11 — KRX 값 대체 금지).
//
// upcode까지 대조하는 이유: ack가 무검증이라 "합성한 키가 **다른 시장** 스트림을
// 물어오는" 경우를 배제할 수 없다. 예컨대 U301이 코스피 프레임을 주면 upcode는 001로
// 오고, 그걸 kosdaq 시계열에 넣는 순간 규칙 12 위반(다른 시장 값 덮어쓰기)이다.
// 피드 프레임에 upcode가 없을 때만 등록 타깃 값으로 합성되므로(normalizeInvestor),
// 이 대조는 "프레임이 스스로 밝힌 시장"을 보는 것에 가깝다.
//
// 비용: 후보 경로에서만 HGETALL 1회가 더 나간다(확정 타깃은 이 함수를 타지 않는다).
// 후보 표가 빈 지금은 아무도 이 경로를 타지 않고, 후보가 생기면 그 조합에 한해서만
// 추가 조회가 붙는다 — 실사용 부하는 운영자의 수동 확인뿐이다.
func investorCandidateOpen(c *fiber.Ctx, d *Deps, target, wantUpcode string) bool {
	if d.MarketData == nil {
		return false
	}
	snap, err := d.MarketData.InvestorSnapshot(c.Context(), target)
	return investorCandidateReady(snap, err, wantUpcode)
}

// investorCandidateReady는 위 판정에서 IO를 뺀 순수 부분이다(표 테스트 대상).
// Redis 오류·프레임 없음·전일 데이터(Present=false)·다른 시장 업종코드는 전부 닫힘.
func investorCandidateReady(snap marketdata.InvestorSnapshot, err error, wantUpcode string) bool {
	if err != nil || !snap.Present {
		return false
	}
	return investorUpcodeMatches(snap.Upcode, wantUpcode)
}

// investorUpcodeMatches는 프레임이 밝힌 업종코드가 기대값과 같은지 본다. 값이 문자
// "001"로도 숫자 1로도 올 수 있어(BMT props는 문자, NBT/UBT props는 숫자 선언) 앞자리
// 0은 흡수한다. **한쪽이라도 비면 무조건 불일치**다 — 빈 값끼리 같다고 판정하면 업종
// 코드가 없는 무의미한 프레임이 후보 타깃을 열어 버린다.
func investorUpcodeMatches(got, want string) bool {
	g, w := investorUpcodeKey(got), investorUpcodeKey(want)
	return g != "" && w != "" && g == w
}

func investorUpcodeKey(v string) string { return strings.TrimLeft(strings.TrimSpace(v), "0") }

// investorTargetFromQuery는 ?market=&venue= 를 target id("{venue}:{market}")로
// 바꾼다. 거절 시 ok=false와 함께 400 응답을 이미 써 둔 상태로 돌아오므로 호출부는
// resp를 그대로 return하면 된다(errJSON은 정상 기록 시 nil을 주기 때문에 error
// 하나만으로는 거절 여부를 구분할 수 없다).
//
// 어휘(krx/nxt/unified × kospi/kosdaq)와 통과 여부는 **별개 축**이다. 어휘는 넓게
// 열어 두고 실제 통과는 아래 허용목록(확정) → 후보 데이터 판정 순으로 정한다. 어휘를
// 좁혀 두면 타깃이 승격돼도 요청 자체가 닿지 못하기 때문이다. 2026-08-03 승격으로
// 어휘 6조합이 전부 확정 목록에 들어와, 지금은 어느 조합도 후보 판정을 타지 않는다.
func investorTargetFromQuery(c *fiber.Ctx, d *Deps) (target string, ok bool, resp error) {
	market := strings.ToLower(strings.TrimSpace(c.Query("market", "kospi")))
	switch market {
	case "kospi", "kosdaq":
	default:
		return "", false, errJSON(c, fiber.StatusBadRequest, "market must be kospi | kosdaq")
	}
	venue := strings.ToLower(strings.TrimSpace(c.Query("venue", "krx")))
	switch venue {
	case "krx", "nxt", "unified":
	default:
		return "", false, errJSON(c, fiber.StatusBadRequest, "venue must be krx | nxt | unified")
	}
	target = venue + ":" + market
	if investorRealtimeTargets[target] {
		return target, true, nil
	}
	wantUpcode, candidate := investorCandidateTargets[target]
	if !candidate {
		return "", false, errJSON(c, fiber.StatusBadRequest,
			"investor realtime target not available: "+target+" (실시간 타깃 미등재 — /api/markets/investor-time-trend 사용)")
	}
	if investorCandidateOpen(c, d, target, wantUpcode) {
		return target, true, nil
	}
	return "", false, errJSON(c, fiber.StatusBadRequest,
		"investor realtime target not available: "+target+
			" (미검증 tr_key — 장중 프레임 확인 후 LS_FEED_INVESTOR_TARGETS 로 활성, 그 전까지 /api/markets/investor-time-trend 사용)")
}

// marketRedisInvestor GET /api/markets/realtime/investor
//
//	?market=kospi(기본)|kosdaq
//	&venue=krx(기본)|nxt|unified   — 6조합 전부 확정(2026-08-03 실측 승격)
//	&series=0(기본)|1   — 1이면 분당 시계열을 함께 준다
//	&limit=1..720       — series=1일 때만, 기본 420
//
// 아직 프레임이 없으면 snapshot.present=false로 200을 준다(에러 아님) — 호출자는
// 조회형 t1602로 폴백한다.
//
// snapshot/series 엔트리는 값과 함께 단위(value_unit/volume_unit)와 피드가 적용한
// 배율(value_scale/volume_scale)을 그대로 싣는다. 금액 원문은 2026-09-02 3-leg
// 실측으로 백만원임을 확정해 기본 scale=1이다. 그래도 배율을 유지하는 이유는 롤링
// 배포 중 legacy scale=100 엔트리를 소비자가 원문(= 값 ÷ scale)으로 복원하고 단위
// 오적용을 즉시 식별할 수 있어야 하기 때문이다(계약 §9.4).
func marketRedisInvestor(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.MarketData == nil {
			return redisUnavailable(c)
		}
		target, ok, resp := investorTargetFromQuery(c, d)
		if !ok {
			return resp
		}
		snapshot, err := d.MarketData.InvestorSnapshot(c.Context(), target)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "redis investor error: "+err.Error())
		}
		out := fiber.Map{"source": "ls-redis", "target": target, "snapshot": snapshot}
		if strings.TrimSpace(c.Query("series")) == "1" {
			limit := clampInt(c.QueryInt("limit", investorSeriesDefaultLimit), 1, investorSeriesMaxLimit)
			series, err := d.MarketData.InvestorSeries(c.Context(), target, limit)
			if err != nil {
				return errJSON(c, fiber.StatusBadGateway, "redis investor series error: "+err.Error())
			}
			out["series"] = series
		}
		return c.JSON(out)
	}
}

// marketRedisInvestorStream GET /api/markets/realtime/investor-stream
//
// 수급 곡선의 push 경로: 폴링 대신 SSE로 연결해 두면 피드가 md:investor:{target}에
// 프레임을 올리는 즉시 받는다. 파라미터는 /investor와 같은 market/venue.
//
//	event: investor  data: {InvestorSnapshot JSON — /investor 의 snapshot 과 같은 모양}
//	event: hb         data: {"t":<epoch ms>} — 5초 하트비트. 파이프 생존 신호이며
//	                  데이터 신선도와 별개다(빈 시장에도 계속 온다).
//
// 같은 구조체를 그대로 직렬화하므로 단위/배율(value_unit·volume_unit·value_scale·
// volume_scale)도 스냅샷 경로와 동일하게 실린다.
//
// 프레임이 없는 시간대(주말/장마감)에도 연결은 유지되고 15초 하트비트(`: ping`)만
// 나간다 — 구독은 살아 있으므로 장이 열리면 그대로 프레임이 흐른다.
func marketRedisInvestorStream(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.MarketData == nil {
			return redisUnavailable(c)
		}
		target, ok, resp := investorTargetFromQuery(c, d)
		if !ok {
			return resp
		}
		md := d.MarketData
		return serveSSE(c, func(ctx context.Context, s *sseStream) {
			snaps, cleanup := md.InvestorStream(ctx, target)
			defer cleanup()
			for {
				select {
				case snap, ok := <-snaps:
					if !ok {
						return
					}
					if !s.Emit("investor", snap) {
						return // client disconnected
					}
				case <-s.Heartbeat:
					if !s.Ping() {
						return
					}
				}
			}
		})
	}
}
