package handlers

// 국내 지수 일/주/월/년봉(FHKUP03500100 inquire-daily-indexchartprice)을
// core-engine canonical candle-store로 대체한다. 응답은 기존
// KIS body shape(output2: stck_bsop_date / bstp_nmix_* / acml_vol / acml_tr_pbmn,
// 최신일 우선)을 그대로 유지해 프론트(IndicesRealtimePage 등) 파싱 무변경.
//
// 매핑 가능한 지수는 core-engine과 동일한 3종(0001→001 코스피, 1001→301 코스닥,
// 2001→101 코스피200)뿐이다. 매핑 밖 코드는 KIS로 폴백하지 않고 unavailable이다.
// store seed는 일/주/월을 보유하므로 년봉(Y)은 월봉을 연 단위로 집계해 만든다.
// P4d 결론: 자동 화면의 broker 동기 프록시는 제거한다. store miss는 E1 durable
// 요청을 남긴 503으로 유지하며 LS/KIS로 되돌아가지 않는다.
// V1b 결론: 화면의 `to`는 표시 상한으로 유지하고, Toss KR 휴장 캘린더가
// 확정한 최근 거래일을 별도 required_end로 전달한다. 캘린더가 없을 때 평일
// 산술로 보충하는 안은 휴장일에 stale을 live로 만들므로 fail-closed한다.
// F-1 결론: 장중 t8429가 만든 당일 D/W/M 행은 날짜만 오늘일 뿐 미확정이다.
// output2는 calendar finality boundary까지만 노출하고, 16:20 승격기가 같은 날
// 완료 요청도 다시 조회해 확정한다. 당일 행을 날짜만 보고 확정하는 안은 9/3
// 13:38 KST의 KOSPI 6667.2를 종가로 고정한 재현 때문에 폐기했다.

import (
	"strings"
)

// lsUpcodeForKISIndexCode: KIS 지수코드 → LS 업종코드 (core-engine
// ls_upcode_for_kis_index_code와 동일 매핑). 매핑 없으면 "" → unavailable.
func lsUpcodeForKISIndexCode(code string) string {
	switch strings.TrimSpace(code) {
	case "0001":
		return "001"
	case "1001":
		return "301"
	case "2001":
		return "101"
	}
	return ""
}
