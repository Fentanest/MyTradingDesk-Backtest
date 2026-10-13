package handlers

import (
	"strings"

	"github.com/gofiber/fiber/v2"
)

// 세션 라우팅 책임: KIS=core-engine(session.rs), 키움=resolveKiwoomRouting,
// LS=resolveLsRouting, 토스=토스 서버가 세션/거래소 자체 처리. 게이트웨이 블랭킷
// 세션 차단은 두지 않는다(서버/어댑터가 각자 라우팅·검증).

// kiwoomRouting is the session-resolved order routing for 키움 — dmst_stex_tp
// (거래소: KRX/NXT/SOR) + trde_tp (매매구분) + 시간외 종가 여부. Codes from the
// official `kiwoom rest api.xlsx` kt10000 sheet (2026-06-30). Mirrors the KIS
// core-engine resolver (session.rs): prefer NXT continuous when KRX is closed but
// NXT open; KRX 시간외 codes (61/81/62) only when NXT is also closed.
type kiwoomRouting struct {
	Block      bool
	Reason     string
	DmstStex   string // KRX | NXT | SOR
	TrdeTp     string // 0 보통 · 3 시장가 · 61 장전시간외 · 81 장후시간외 · GTP 40/46/47
	ZeroPrice  bool   // 시간외 종가(61/81) → ord_uv "0"
	GTPAllowed bool   // NXT 프리마켓에서만 true
	Label      string
}

// resolveKiwoomRouting reads md:session and maps it to 키움 order codes. A missing
// or expired state is fail-closed: silently guessing KRX can route an order to
// the wrong venue after the feed that owns the session clock has died.
func resolveKiwoomRouting(c *fiber.Ctx, d *Deps, wantMarket bool) kiwoomRouting {
	if d == nil || d.MarketData == nil {
		return unavailableKiwoomRouting()
	}
	sess, err := d.MarketData.Session(c.Context())
	if err != nil || len(sess) == 0 {
		return unavailableKiwoomRouting()
	}
	isTradingDay, _ := sess["is_trading_day"].(bool)
	tradeable, _ := sess["tradeable"].(bool)
	krx, _ := sess["krx_phase"].(string)
	nxt, _ := sess["nxt_phase"].(string)
	label, _ := sess["label"].(string)
	return kiwoomRoutingFor(krx, nxt, label, isTradingDay, tradeable, wantMarket)
}

func unavailableKiwoomRouting() kiwoomRouting {
	return kiwoomRouting{
		Block:  true,
		Reason: "실시간 세션 상태를 확인할 수 없어 키움 주문을 차단했습니다",
		Label:  "세션 확인 불가",
	}
}

type domesticRoutingDecision uint8

const (
	domesticRouteHoliday domesticRoutingDecision = iota
	domesticRouteKrxContinuous
	domesticRouteNxtContinuous
	domesticRouteKrxPostClose
	domesticRouteLegacyPostSingle
	domesticRouteKrxAftermarket
	domesticRouteUnavailable
)

// decideDomesticRouting owns the broker-neutral branch order. Broker-specific
// field codes stay in kiwoomRoutingFor/lsRoutingFor. Track 4 invariant: KRX
// regular/auction still wins over NXT, and NXT still wins over KRX off-hours.
func decideDomesticRouting(krx, nxt string, isTradingDay bool) domesticRoutingDecision {
	if !isTradingDay {
		return domesticRouteHoliday
	}
	if krx == "regular" || krx == "opening_auction" || krx == "closing_auction" {
		return domesticRouteKrxContinuous
	}
	if krx == "krx_aftermarket" {
		return domesticRouteKrxAftermarket
	}
	if nxt == "pre" || nxt == "main" || nxt == "after" {
		return domesticRouteNxtContinuous
	}
	if krx == "post_offhours_close" {
		return domesticRouteKrxPostClose
	}
	if krx == "post_offhours_single" {
		return domesticRouteLegacyPostSingle
	}
	return domesticRouteUnavailable
}

// kiwoomRoutingFor maps the shared decision to 키움 dmst_stex_tp/trde_tp.
func kiwoomRoutingFor(krx, nxt, label string, isTradingDay, tradeable, wantMarket bool) kiwoomRouting {
	continuous := func(stex, lbl string) kiwoomRouting {
		tt := "0"
		if wantMarket {
			tt = "3"
		}
		return kiwoomRouting{DmstStex: stex, TrdeTp: tt, Label: lbl}
	}
	switch decideDomesticRouting(krx, nxt, isTradingDay) {
	case domesticRouteHoliday:
		return kiwoomRouting{Block: true, Reason: "휴장일 — 키움 주문 불가", Label: "휴장"}
	case domesticRouteKrxContinuous:
		return continuous("KRX", label)
	case domesticRouteNxtContinuous:
		route := continuous("NXT", label)
		route.GTPAllowed = nxt == "pre"
		return route
	case domesticRouteKrxPostClose:
		return kiwoomRouting{DmstStex: "KRX", TrdeTp: "81", ZeroPrice: true, Label: "장후시간외"}
	case domesticRouteLegacyPostSingle:
		return kiwoomRouting{Block: true, Reason: "abolished_kiwoom_trde_tp_62", Label: "시행 전 시간외단일가"}
	case domesticRouteKrxAftermarket:
		return kiwoomRouting{Block: true, Reason: "kiwoom_aftermarket_order_code_unconfirmed", Label: "KRX 애프터마켓"}
	}
	if !tradeable {
		return kiwoomRouting{Block: true, Reason: "장 마감 — 키움 주문 불가", Label: "장마감"}
	}
	return kiwoomRouting{Block: true, Reason: "현재 비거래 시간대 — 키움 주문 불가", Label: label}
}

func kiwoomGTPTradeType(intent string) (string, bool) {
	code, ok := map[string]string{
		"limit_gtp": "40", "best_limit_gtp": "46", "priority_limit_gtp": "47",
	}[strings.ToLower(strings.TrimSpace(intent))]
	return code, ok
}

// 0s 장시작시간 장운영구분. 런타임 0s 수신기는 아직 없으므로 이 표는 공식
// 코드를 보존하고, 추후 수신기가 붙을 때 같은 phase 이름으로 투영하는 경계다.
func kiwoomMarketOperationPhase(code string) (string, bool) {
	phase, ok := map[string]string{
		"g": "krx_aftermarket_open",
		"h": "krx_aftermarket_close",
	}[strings.ToLower(strings.TrimSpace(code))]
	return phase, ok
}

// applyKiwoomRequestedVenue applies the desk's explicit KRX/NXT/SOR choice only
// to continuous orders. Session-derived auction/off-hours order types stay on
// their documented venue. Unknown values are ignored rather than guessed.
func applyKiwoomRequestedVenue(route kiwoomRouting, requested string) kiwoomRouting {
	if route.Block || route.TrdeTp != "0" && route.TrdeTp != "3" {
		return route
	}
	normalized := strings.ToUpper(strings.TrimSpace(requested))
	switch normalized {
	case "KRX", "NXT", "SOR":
		route.DmstStex = normalized
	}
	return route
}

// lsRouting is the session-resolved routing for LS 현물주문(CSPAT00601). LS routes
// venue via the `MbrNo` field ("NXT" for 넥스트레이드; KRX = omit, 기존 동작). 호가유형
// `OrdprcPtnCode` 00 지정가·03 시장가는 어댑터가 그대로 고른다. LS 시간외 OrdprcPtnCode
// 전수표는 포털에서 추출되지 않아(LS 내부 swagger) 시간외는 차단한다.
type lsRouting struct {
	Block     bool
	Reason    string
	MbrNo     string // "KRX" · "NXT" (회원사번호 = 거래소 라우팅; 공백/그외 = KRX)
	OrdprcPtn string // "" = 의도(00 지정가/03 시장가) 사용 · 81 시간외종가 · 82 시간외단일가 · 61 장전시간외종가
	ZeroPrice bool   // 시간외 종가(61/81) → OrdPrc 0
	Label     string
}

func resolveLsRouting(c *fiber.Ctx, d *Deps) lsRouting {
	if d == nil || d.MarketData == nil {
		return unavailableLsRouting()
	}
	sess, err := d.MarketData.Session(c.Context())
	if err != nil || len(sess) == 0 {
		return unavailableLsRouting()
	}
	isTradingDay, _ := sess["is_trading_day"].(bool)
	krx, _ := sess["krx_phase"].(string)
	nxt, _ := sess["nxt_phase"].(string)
	label, _ := sess["label"].(string)
	return lsRoutingFor(krx, nxt, label, isTradingDay)
}

func unavailableLsRouting() lsRouting {
	return lsRouting{
		Block:  true,
		Reason: "실시간 세션 상태를 확인할 수 없어 LS 주문을 차단했습니다",
		Label:  "세션 확인 불가",
	}
}

// lsRoutingFor maps the shared decision to LS MbrNo/OrdprcPtnCode. Codes from
// the 2026-06-30 portal extraction: 00 limit, 03 market, 81 off-hours close,
// 82 off-hours single-price, 61 pre-open close.
func lsRoutingFor(krx, nxt, label string, isTradingDay bool) lsRouting {
	switch decideDomesticRouting(krx, nxt, isTradingDay) {
	case domesticRouteHoliday:
		return lsRouting{Block: true, Reason: "휴장일 — LS 주문 불가", Label: "휴장"}
	case domesticRouteKrxContinuous:
		return lsRouting{MbrNo: "KRX", Label: label}
	case domesticRouteNxtContinuous:
		return lsRouting{MbrNo: "NXT", Label: label}
	case domesticRouteKrxPostClose:
		return lsRouting{MbrNo: "KRX", OrdprcPtn: "81", ZeroPrice: true, Label: "장후시간외"}
	case domesticRouteLegacyPostSingle:
		return lsRouting{MbrNo: "KRX", OrdprcPtn: "82", Label: "시간외단일가"}
	case domesticRouteKrxAftermarket:
		return lsRouting{Block: true, Reason: "ls_aftermarket_ordptncode_unconfirmed", Label: "KRX 애프터마켓"}
	default:
		return lsRouting{Block: true, Reason: "장 마감 — LS 주문 불가", Label: label}
	}
}

// applyLsRequestedVenue applies the explicit KRX/NXT desk choice to continuous
// orders. LS CSPAT00601 does not expose SOR; that value is rejected instead of
// silently becoming KRX (the broker treats every other MbrNo as KRX).
func applyLsRequestedVenue(route lsRouting, requested string) (lsRouting, error) {
	if route.Block || route.OrdprcPtn != "" {
		return route, nil
	}
	normalized := strings.ToUpper(strings.TrimSpace(requested))
	switch normalized {
	case "":
		return route, nil
	case "KRX", "NXT":
		route.MbrNo = normalized
		return route, nil
	case "SOR":
		return route, fiber.NewError(fiber.StatusBadRequest, "LS OpenAPI는 SOR 주문을 지원하지 않습니다 — KRX 또는 NXT를 선택해 주세요")
	default:
		return route, fiber.NewError(fiber.StatusBadRequest, "지원하지 않는 LS 주문 거래소입니다")
	}
}
