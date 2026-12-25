//! 국장 캔들 소비자와 주문 라우팅이 공유하는 계약 경계.

#[cfg(test)]
pub(crate) use crate::domestic_session_contract::contract_fixture;
pub(crate) use crate::domestic_session_contract::boundary;

/// 그 축(krx|nxt|unified)에서 **하루 첫 체결이 가능한 가장 이른 시각**(자정 기준 분, KST).
///
/// JSON 계약이 국장 세션 시간표의 단일 진실원이므로,
/// 캔들 읽기 경로가 "오늘 봉이 존재할 수 있는 시각인가"를 물을 때도 여기를 본다 —
/// 08:00 같은 숫자를 candle_store 에 다시 적지 않는다.
///
/// - KRX: 장전 시간외 종가 08:30 이 그날 KRX 첫 체결 창이다(session의 krx_phase 참조).
/// - NXT: 프리마켓 08:00.
/// - unified(통합): 두 축 중 이른 쪽 = NXT 프리 08:00. 통합 거래일이 그때 열린다.
pub fn venue_first_trade_minute(venue: &str) -> i32 {
    match venue.trim().to_ascii_lowercase().as_str() {
        "krx" | "j" | "kospi" | "kosdaq" => boundary("krx_opening_auction_open") / 60,
        // nxt / unified / 그 밖(모르면 가장 이른 창으로 — 콜을 건너뛰는 판정이라
        // 보수적인 쪽이 "일단 조회한다"이다).
        _ => boundary("nxt_pre_open") / 60,
    }
}

/// 그 KST 달력일이 **주말**인가. 공휴일은 여기서 판정하지 않는다 —
/// 엔진에 국장 휴장일 집합이 없고, 없는 달력을 지어내면 실제 거래일의 오늘 봉을
/// 통째로 잃는다. 공휴일은 조회 결과(오늘 봉 없음)를 캐시해서 흡수한다.
pub fn is_weekend_kst(date: chrono::NaiveDate) -> bool {
    use chrono::Datelike;
    matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn venue_first_trade_uses_named_contract_boundaries() {
        let contract = contract_fixture::load_domestic_session_contract();
        assert_eq!(contract.timezone, "Asia/Seoul");
        for name in &contract.required_boundary_probes {
            contract_fixture::contract_boundary(&contract, name);
        }
        assert_eq!(
            venue_first_trade_minute("krx"),
            boundary("krx_opening_auction_open") / 60
        );
        assert_eq!(
            venue_first_trade_minute("nxt"),
            boundary("nxt_pre_open") / 60
        );
        assert_eq!(
            venue_first_trade_minute("unified"),
            boundary("nxt_pre_open") / 60
        );
    }
}
