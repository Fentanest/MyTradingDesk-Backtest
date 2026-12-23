//! CAL-0j: a validated frozen daily campaign behind the current settled target
//! is archived as superseded before an atomic replacement checkpoint. Coordinate
//! WAL/proofs, isolation and retry budgets survive; replacing a manifest in place
//! or discarding an interrupted provider intent was rejected.
//! M2: runtime-selected admission covers raw evidence and CSV writes.
//! Completion snapshot migration is a hidden write: acquire the runtime permit
//! before its I/O lock, and retain read-only legacy evidence without migration
//! when admission fails. Gating only the later worker would allow startup writes.
//! C0 target proof reads require current WAL/receipt authority, never APPLIED alone.
//! N7-B advances the execution cursor after durable isolation, independently of
//! coverage. Pinning later successes to a failed prefix was rejected. Cold D
//! rotates by measured call cost and remaining safe-window capacity; all cold
//! W/M/Y members are frozen only at N2 due boundaries. Serial retry/fallback
//! execution lives in us_candle_update, with exact target rows and the same WAL.
//! Explicit manual retry reopens an isolated weekend carry coordinate before
//! the provider attempt; the durable failure history remains attached.
//! C0 admits legacy regular-zero progress against its frozen work before target
//! dedup or evidence clearing. Replaying every successful member was rejected.
//! Admission with no minute rechecks preserves the normal finished-target dedup;
//! a legacy marker alone must not force a new credential-dependent execution.
//! N7-G: N2 expected_periods owns holiday due decisions for us/regular.
//! A closed D must not skip W/M/Y. Frozen task and N1 eligibility snapshots
//! survive restart; weekday guesses and mutable campaign denominators were rejected.
//! N7-D uses the same coordinate WAL and row-proof codec as domestic storage.
//! Capture is scoped per fetch+merge; a global response lookup was rejected
//! because concurrent symbols must never borrow one another's evidence.
//! N7-D: Readers accept legacy six-column and v2 ten-column rows before writer
//! rollout; dropping v2 rows would silently turn valid history into store misses.
//! 미장(미국 주식) 캔들 스토어 + 적재기 — 국장 [`crate::candle_store`] 의 미장 판.
//!
//! # 왜 별도 모듈인가 (국장 모듈에 venue 하나 더 넣지 않는 이유)
//! `candle_store::normalize_venue` 는 **미상 문자열을 전부 `krx` 로 접는다**. 거기에
//! `"us"` 를 추가하는 순간 KST 전제가 줄줄이 샌다:
//!
//! - `market_code_for_venue("us")` → `"J"`, `ls_exchgubun_for_venue("us")` → `"K"`
//!   (국장 TR `t8451`/`t8452` 로 미국 티커를 조회하게 된다)
//! - `venue_settle_hhmm` / `is_unsettled_daily_bar` / `venue_update_time` 이 전부
//!   KST 벽시계 기준이라 ET 거래일 경계(20:00)를 표현할 수 없다
//! - `default_update_venues` 에 실수로 섞이면 국장 업데이터가 미국 티커를 긁는다
//!
//! 그래서 **저장 규약(6/10컬럼 CSV·ts 규약·merge_write 규율)과 공용 인프라
//! ([`crate::backfill_util`] 원자 쓰기·파일락·진행 체크포인트·페치 타임아웃)는 그대로
//! 재사용**하고, KST 전제가 박힌 부분(스케줄·정산 판정·유니버스·TR)만 여기서 새로 쓴다.
//! 진행 상태는 `_us_progress.json`, 큰 완료 근거는
//! `_us_progress-completions.{snapshot.json,journal.jsonl}` 로 분리해 국장
//! `_progress.json` 과 키가 섞이지 않게 한다. 완료 48,912건을 매 상태 변경마다
//! 전량 재작성하지 않고 스냅샷 + append/fsync 저널로 보존한다.
//!
//! 부작용 하나가 이미 우리 편이다: `candle_store::heal_daily_ts_stamps` 는
//! `normalize_venue(name) != name` 인 디렉터리를 건너뛰므로 `us/` 를 자동으로
//! 손대지 않는다(그 함수는 KST-자정 잔재 치유용이고 미장에는 해당이 없다).
//!
//! # 저장 레이아웃 — venue 는 `us` 하나다
//! `candle-store/us/{period}/{SYMBOL}.csv`, 헤더 없는 v2 10컬럼(legacy 6컬럼 읽기 호환)
//! `ts,open,high,low,close,volume,source,price_basis,proof_id,row_hash` (국장과 **바이트 규약까지 동일**).
//!
//! 거래소를 경로에 넣지 않는 이유:
//! 1. 국장의 venue 차원은 "같은 종목이 축마다 다른 종가·거래량을 갖는다"가 전제다
//!    (`candle_store` 모듈 문서). 미장에는 그 상황이 없다 — 한 티커는 한 `exchcd`
//!    에만 있다.
//! 2. `ls_overseas_chart::normalize_exchcd` 가 NYSE·AMEX·ARCA 를 전부 `81` 로 접는다
//!    (DOC:7545-7595 g3101 `81:뉴욕/아멕스, 82:나스닥`). 경로를 3분할하면 실제로는
//!    없는 구분을 파일 시스템에 새기는 것이다.
//! 3. 국장 venue 는 *사용자가 고르는 세션 탭*이라 요청에 실려 오지만, 미장 `exchcd`
//!    는 *심볼의 숨은 속성*이다. 파일명에 넣으면 읽는 쪽이 먼저 매니페스트를 봐야 한다.
//!
//! `{SYMBOL}.csv` 가 유일하다는 전제(미국은 CTA/UTP 가 NYSE·Nasdaq·AMEX 에 하나의
//! 티커 네임스페이스를 배분한다)는 **시장 구조 사실이지 LS 문서가 보증한 것이 아니다.**
//! 그래서 매니페스트에 `exchcd` 를 병기해 나중에 대조 가능하게 남긴다.
//!
//! # 세션은 저장하지 않는다
//! 분봉 세션은 ts 하나로 완전히 결정된다([`crate::us_session::at`] — I/O 0, DST 정확).
//! CSV 에 박으면 (a) 계약본(`contracts/us-session-contract.json`)이 정본인데 정본이
//! 둘이 되고, (b) 세션은 출처와 달리 epoch와 세션 계약에서 그대로 재계산할 수 있다.
//! 대신 `candle-store/us/.bar-labeling` 마커 파일에 **라벨 규약**을 남긴다 — CSV
//! 행 출처 열과 세션 라벨 규약은 서로 다른 계약이고, 그 규약을 추측한 것이 직전 라운드에 정규장
//! 종가 크로스를 애프터로 보낸 원인이었다(기존 `.ts-normalized-utc` 선례와 같은 방식).
//!
//! # 봉 라벨 규약 = `interval_start`
//! 스토어에 들어가는 분봉은 반드시 **구간 시작** 라벨이다. 이 규약은
//! [`crate::ls_rest::LsAuth::fetch_overseas_minute_chart`] 가 **페치 경계에서** 보정해
//! 주므로(그 함수의 `finish_minute` 참조) 스토어 라이터가 원문 끝 라벨을 저장할 수
//! 없다. 이 모듈의 `store_round_trip_preserves_interval_start_labeling` 테스트가
//! "스토어에서 읽은 봉 == LS 에서 갓 받은 봉"을 고정 픽스처로 못박는다.
//!
//! # 거래일 경계는 ET 20:00 이다
//! 거래일 `D` 는 `(D-1) ET 20:00` 에 열려 `D ET 20:00` 에 닫힌다
//! ([`crate::us_session`] `from_parts`, LS 헤더 `s_time="200000"` 이 확인해 준다).
//! 그 시점의 "방금 닫힌 전체 거래일"은 [`full_session_settled_date`] 가 판정한다. KST 고정
//! 시각으로 잡으면 연 2회 한 시간 어긋나고 그 날짜가 미국 규칙 날짜(3월 2째 일 /
//! 11월 1째 일)라 한국 달력으로는 예측할 수 없다 — 그래서 [`next_et_fire_after`]
//! 는 매 회차마다 다음 발화 시각을 ET 로 다시 계산한다(고정 24h sleep 을 쓰면 봄
//! 전환일 23h / 가을 전환일 25h 를 놓친다).
//!
//! # 증분 시각은 ET 16:00 이다 — 창 제한은 없다(PLAN-v0.3 NB1)
//! 종전에는 국장 LS 크롤과 LS 직렬 게이트를 나누느라 미장 자동 수집을 KST 04:00~09:00
//! 유휴창에 묶었다. 국장 캔들 원천이 한투로 바뀌어 그 경합이 없으므로 창 제한을 없앴다 —
//! 일일 갱신은 ET 16:00(KST 05:00 EDT / 06:00 EST)에 시작해 **끝날 때까지** 돈다
//! (「전체」 매일 약 9시간, 사용자 감수). 대상은 [`full_session_settled_date`] 기준
//! 직전 전체 거래일이다.
//!
//! LS 직렬 게이트 안의 우선순위: 대화형 차트(coordinator interactive lane) > 미장 정기
//! 갱신 > 시드·딥닝 백필. 백필·딥닝은 정기 갱신이 돌면 다음 레그 경계에서 양보하고
//! 갱신 뒤 같은 체크포인트로 이어 간다([`yield_to_regular_update`]). 미장 지수(t3518)는
//! 다른 TR 이라 같은 TR 슬롯을 나누지 않는다.
//!
//! # N0 정산 분리 — 정규장 D는 16:00, 전체 거래일은 20:00
//! 공식 정규장 일봉의 기대 날짜는 [`regular_daily_date`]가 ET 16:00에 넘기고,
//! 분봉·스토어 canonical 승격은 [`full_session_settled_date`]가 ET 20:00에 넘긴다.
//! 공용 경계를 16:00으로 당기는 안은 애프터 분봉을 부분 거래일로 확정하므로
//! 기각했다. 16:00~20:00 g3204 D는 읽기 응답에서 provisional로만 제공하고,
//! durable retry가 16:05·16:15·16:30 이후 유계 backoff로 20:00 재조회한 뒤 D만
//! 승격한다. 성공 0행은 완료가 아니라 종목별 retry 원장에 남는다.
//!
//! # N7-B 진행 증명
//! 처리 커서는 실패 격리 영속 후 전진하며 coverage와 별도다. 재시도는 정확한
//! 종목/주기/버킷/대상일을 보존한다. 성공 prefix만 전진시키던 정책은 폐기했다.
//! N1 E 결론: 동일한 확정 거래일의 성공 런은 다시 호출하지 않고, g3203은 넓은
//! `sdate`를 유지하되 정확한 대상 거래일 경계에서 멈춘다. g3204 D의 단일 대상행,
//! 거래량 0, 명시적 종료 증명은 정규장 D에만 적용한다. 이 증거로 전 세션 분봉을
//! 생략하거나 빈 행·미완 walk를 휴장 증거로 간주하는 방식은 결손을 숨기므로 기각했다.
//!
//! # LS 호출 예산 (CLAUDE.md 7) — 국장 백필을 밀지 않는 근거
//! LS REST 는 **계정 전역 1.1초 직렬 게이트**([`crate::ls_rest::LsAuth::pace`])이고
//! 백필·일봉 업데이터·수급·라이브 평가가 같은 예산을 나눠 쓴다. 게이트가 완전
//! 직렬이므로 **국장이 밀리는 시간 = 미장 콜 수 × 1.1초**, 정확히 그만큼이다.
//! 페이지당 500행([`crate::ls_rest`] `OVERSEAS_CHART_PAGE_ROWS`).
//!
//! 실측 근거로 계산한 비용(유니버스 25종):
//!
//! | 작업 | 콜 | 게이트 점유 |
//! |---|---|---|
//! | 일봉 20년 전량 (D 11p + W 3p + M 1p + Y 1p = 16p/종목) | 400 | 7.3분 |
//! | 1m 시드 20 거래일 (3p/거래일 보수 산정) | 1,250 | 22.9분 |
//! | 1m 1년 한 번에 | 15,750 | **4.8시간 — 금지** |
//! | 정상 상태 일일 증분 (D 1p + 1m 6p = 7p/종목) | 175 | 3.2분 |
//!
//! 대조군: 국장 1m 백필 1회(krx+nxt 8,736키)가 실측 4일 14시간 27분, 하루 처리량
//! 약 610키/시(2026-08-08 12:22~08-09 01:35 KST 13.2h 에 8,047 파일 갱신).
//! 정상 상태 증분 3.2분은 그 13.2시간 패스의 **0.4%** 라 무시 가능하다.
//!
//! 그래서 이 모듈의 규율은 셋이다:
//! 1. 일봉 계열은 한 번에 다 받는다(400콜/7분 — 아낄 이유가 없다).
//! 2. 1m 은 **절대 한 번에 1년을 받지 않는다.** 시드 20 거래일 → 야간 점진 딥닝.
//! 3. 기본 런은 호출 수로 자르지 않는다([`NO_CALL_GUARD`]). LS 응답 바닥·cursor 진전과
//!    레그 벽시계 회로가 종료를 맡고 실제 유량·우선순위는 LS coordinator가 관리한다.
//!    operator가 명시한 call guard만 비정상 런 취소용으로 켜며, 걸리면 checkpoint에서
//!    이어받는다.
//!
//! 야간 딥닝은 KST 05:30에 시작하고 정기 갱신에 레그 경계마다 양보한다.

#[path = "session_display_candle.rs"]
pub mod session_display_candle;

use crate::candle_store::collection_gate as shutdown_gate;
#[path = "us_candle_store/collection_gate.rs"]
mod collection_gate;
#[path = "us_candle_update.rs"]
mod incremental;
#[path = "us_candle_store/load_alert.rs"]
mod load_alert;
#[path = "us_candle_store/minute_cohort.rs"]
mod minute_cohort;
#[path = "us_candle_store/parallel_update.rs"]
mod parallel_update;
#[path = "us_candle_store/period_completion.rs"]
mod period_completion;
#[path = "us_candle_store/update_metrics.rs"]
pub(crate) mod update_metrics;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use anyhow::{anyhow, Context, Result};
use chrono::{Datelike, Duration, NaiveDate, TimeZone, Timelike, Utc, Weekday};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::backfill_util::{timed_fetch, FETCH_TIMEOUT_DEEP, FETCH_TIMEOUT_RANGED};
use crate::candle::Candle;
use crate::ls_rest::{
    EndSignal, OverseasCandle, OverseasChartFetch, OverseasThrottleExhausted, OverseasWalkGuard,
};
use crate::state::EngineState;
use crate::us_session;

/// 스토어 디렉터리 이름. **거래소로 쪼개지 않는다**(모듈 문서 참조).
pub const VENUE_DIR: &str = "us";

/// 저장하는 일봉 계열 주기.
pub const DAILY_PERIODS: [&str; 4] = ["D", "W", "M", "Y"];

/// 라벨 규약 자기고지 마커 파일 이름.
const BAR_LABELING_MARKER: &str = ".bar-labeling";

/// **일봉 계열(D/W/M/Y) 요청 하한**(현지 ET 날짜). 사용자가 정한 바닥이고
/// 국장 `candle_store::FLOOR_DATE` 와 같은 값이다.
///
/// # 이것은 종료 조건이 아니라 요청 `sdate` 다
/// 실제 종료는 LS 응답이 결정한다([`crate::ls_rest::continuation_after_page`]).
/// 실측(2026-08-09): LS 해외 일봉 바닥은 AAPL·IBM 모두 **2011-01-03** 이라
/// (IBM 은 1911년 상장인데도 연봉 첫 봉이 `20111230` — 상장일이 아니라 LS 보관
/// 정책이다) 이 하한에는 닿지 않는다. 그래도 2011 을 코드에 박지 않는 이유는,
/// LS 보관이 늘어나면 그날부터 저절로 더 깊이 파야 하기 때문이다 — **우리가 고른
/// 숫자가 깊이를 정해서는 안 된다.**
///
/// 일봉 ts 는 UTC 자정 고정이라 아래 분봉 하한의 DST 제약을 받지 않는다.
const DAILY_FLOOR_DATE: &str = "19850101";

/// **분봉 요청 하한.** 일봉과 다른 값이고, **이유도 다르다.**
///
/// 1985 는 사용자가 정한 바닥이지만 이 2007 은 **환산 정확성의 물리적 한계**다:
/// [`us_session::is_daylight_time`] 이 2007년 이후 DST 규칙(3월 둘째 일요일 ~
/// 11월 첫째 일요일)만 구현한다. 그 이전 규칙은 4월 첫째 일요일 ~ 10월 마지막
/// 일요일이라 ET→epoch 환산이 최대 1시간 어긋나고, 그 구간 분봉을 저장하면
/// **틀린 ts 를 진짜처럼 적재**하게 된다(가짜 데이터 금지).
///
/// # LS 가 실제로 주는 깊이는 이 하한 근처에도 안 온다 (재측정 2026-08-16)
/// 종전 주석은 "3~7개월(2026-05 있음 / 2026-01 없음)"이었는데 그 사이를 좁혔다.
/// `GET /api/ls/overseas/candles/:symbol?period=3m&days=1&to=YYYYMMDD` 로 `to` 를
/// 뒤로 밀며 프로브한 결과(`days=1` 은 스토어 게이트를 우회하므로 순수 LS 관측이다):
///
/// ```text
/// to=20260408  AAPL 3m → 427행      to=20260401  AAPL 3m → 0행
/// to=20260408  MSFT 3m → 427행      to=20260401  MSFT 3m → 0행
/// to=20260408  AAPL 1m → 1268행     to=20260301  AAPL 1m → 0행
/// to=20250815 / 20240815 (1·2년 전) → 전부 0행
/// ```
///
/// 즉 **보관 하한은 2026-04-01 ~ 04-08 사이 ≈ 4.4개월(약 94 거래일)** 이고,
/// 종목이 갈려도(2종) 주기가 갈려도(1m/3m) 같은 경계다 — TR 의 성질이지 종목
/// 특성이 아니다([`DEEPEN_EDATE_IGNORED_MIN_SYMBOLS`] 가 요구하는 "실측"의 최소
/// 요건을 충족한다). 자료 없는 구간의 응답은 **HTTP 500 이 아니라 200 + 0행**이며
/// ([`crate::ls_rest::OverseasThrottleExhausted`] 문서의 규약을 g3203 에서 재확인),
/// 그래서 walk 은 [`crate::ls_rest::EndSignal::NoData`] 로 정상 종료한다 — 없는
/// 과거를 영원히 두드리지 않는다.
///
/// **이 창은 롤링일 가능성이 높다.** 지금 안 받아 두면 4.4개월 이전 미장 분봉은
/// 어디서도 복구할 수 없다. 그것이 1m 시드의 유일한 진짜 논거이고, 그 논거는
/// 차트 속도가 아니라 **백테스트 자산**이다(차트 읽기 창은 어차피
/// `ls_overseas_chart::max_minute_days` 가 5 거래일로 자른다).
///
/// 하한을 그래도 코드에 남겨 두는 이유는 보관이 늘어도 안전하기 위해서다.
/// **이 하한을 없애려면 먼저 `is_daylight_time` 에 2007년 이전 규칙을 구현해야 한다.**
const MINUTE_FLOOR_DATE: &str = "20070101";

/// **폭주 방지 최후 방어선.** 정상 종료는 언제나 LS 응답이 결정한다
/// ([`crate::ls_rest::continuation_after_page`]). 이 값이 걸려서 멈추면 그것은
/// 완료가 아니라 **응답 규약이 또 바뀌었다는 신호**이고, 체크포인트에
/// [`StopKind::RunawayCap`] 으로 남아 `runaway_hits` 에 경보로 뜬다.
///
/// # 왜 5,000 인가
/// 5,000p × 500행 = 250만 행이다. 일봉이면 1만 년, 1분봉이면 약 6.5년치 정규장이라
/// 어떤 정상 히스토리도 여기 닿을 수 없다. 실측 실제 필요량은 해외 일봉 8p
/// (2011-01-03~), 국장 일봉 21p(1985-12-26~) 다.
///
/// # 이 값이 비용 상한 노릇을 하면 안 된다
/// 5,000p = 명목 92분이다. 비용과 사용자 체감은 provider-wide coordinator의 lane과
/// backpressure가 조절한다. `BackfillOptions::max_calls`는 operator가 명시했을 때만
/// 켜지는 취소 가드이며, 가드가 끊은 레그는 완료로 찍지 않고 `resume_edate`를 남긴다.
///
/// # 종전 값(400)이 왜 위험했나
/// 종전 주석은 "40p 상한에 43키가 걸렸으니 국장과 같은 400 으로 올린다"였는데,
/// 그 43키는 깊이 부족이 아니라 **커서 리셋 무한 순환**이었다(AAPL D 는 실제
/// 8페이지에 바닥에 닿는다). 400 으로 올린 채 돌렸다면 키 하나가 400콜(7.3분)씩
/// 태워 기본 예산 1,200콜이 종목 1.5개에 전부 소모됐을 것이다. 순환을 고친 지금은
/// 상한이 실질적으로 도달 불가능해야 맞다.
const CHART_RUNAWAY_PAGE_CAP: u32 = 5_000;

/// 딥닝 킬 스위치를 세우기 전에 필요한 **서로 다른 종목** 수.
///
/// 1이면 종목 하나의 특이 응답이 유니버스 전체 딥닝을 영구히 끈다. TR 의 성질을
/// 주장하려면 최소한 종목이 갈려도 같은 결과여야 한다 — 그게 "실측"이라는 말의
/// 최소 요건이다. 되돌리는 경로도 함께 둔다
/// (`POST /api/us-candles/deepen?reset_probe=1`).
const DEEPEN_EDATE_IGNORED_MIN_SYMBOLS: usize = 2;

/// 백필-대-백필 상호배제. 국장과 같은 이유로 **업데이터는 이 락을 잡지 않는다**
/// (2026-07-10 "백필이 업데이터를 굶겨 스토어가 얼어붙은" 사고). 같은 파일 안전성은
/// `merge_write` 안의 per-file 락이 담당한다.
static RUNNING: AtomicBool = AtomicBool::new(false);
static PROGRESS: Mutex<Option<UsProgress>> = Mutex::new(None);
#[cfg(test)]
static PROGRESS_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[cfg(test)]
pub(crate) fn progress_test_guard() -> std::sync::MutexGuard<'static, ()> {
    PROGRESS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}
#[cfg(test)]
pub(crate) fn reset_progress_cache_for_tests() {
    *PROGRESS.lock().unwrap() = None;
}
static COMPLETION_LEDGER_IO: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

// ---------------------------------------------------------------------------
// 환경변수
// ---------------------------------------------------------------------------

fn env_str(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_string())
}

#[cfg(test)]
mod deepen_progress_reset_tests {
    use super::*;

    #[test]
    fn deepen_run_resets_run_fields_but_preserves_durable_coverage() {
        let mut before = UsProgress {
            total: 48_912,
            done: 7,
            errors: 3,
            current: "stale-current".to_string(),
            periods: vec!["D".to_string()],
            stopped_because: "finished".to_string(),
            budget_left: 0,
            budget_max: 100,
            ..Default::default()
        };
        before
            .source_bottom
            .insert("D".to_string(), "19850101".to_string());
        before
            .minute_oldest
            .insert("AAPL:1m".to_string(), "20260101".to_string());
        before
            .deepen_bottomed
            .insert("MSFT:1m".to_string(), "source bottom".to_string());

        let after = prepare_deepen_progress(before, 25, vec!["1m".to_string()], 10_000);
        assert_eq!(after.total, 25);
        assert_eq!(after.done, 0);
        assert_eq!(after.errors, 0);
        assert_eq!(after.periods, vec!["1m"]);
        assert!(after.source_bottom.is_empty());
        assert!(after.current.is_empty());
        assert!(after.stopped_because.is_empty());
        assert_eq!(after.budget_left, 10_000);
        assert_eq!(after.minute_oldest["AAPL:1m"], "20260101");
        assert_eq!(after.deepen_bottomed["MSFT:1m"], "source bottom");
    }
}

fn env_u32(key: &str, default: u32) -> u32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(default)
}

/// 호출 수를 정상 종료 조건으로 쓰지 않는 기본값. 0은 실제 상한이 아니라
/// `RunBudget.limited=false`를 뜻하며 명시적 operator `max_calls`만 가드를 켠다.
pub const NO_CALL_GUARD: u32 = 0;

fn call_guard_enabled(max_calls: u32) -> bool {
    max_calls != NO_CALL_GUARD
}

fn call_guard_summary(max_calls: u32) -> String {
    if call_guard_enabled(max_calls) {
        format!(
            "{max_calls}콜(명목 직렬 전송 {:.0}초)",
            max_calls as f64 * 1.1
        )
    } else {
        "없음(flow-controlled)".to_string()
    }
}

fn env_bool(key: &str, default: bool) -> bool {
    match std::env::var(key) {
        Ok(v) => match v.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

/// The persisted market policy owns US periods. The old
/// US_CANDLE_MINUTE_PERIODS environment variable has no effect on collection.
fn minute_periods(root: &str) -> Result<Vec<String>> {
    let market = crate::collection_targets::Market::Us;
    Ok(crate::collection_targets::load(root, market)?
        .minute_periods(market).map(str::to_owned).collect())
}

pub(crate) fn minute_leg_admitted(root: &str, code: &str, period: &str) -> bool {
    crate::collection_targets::evaluate_minute_leg(
        root, crate::collection_targets::Market::Us, code, period,
    ) == crate::collection_targets::MinuteLegDecision::Admitted
}

#[derive(Debug, thiserror::Error)]
#[error("minute_collection_not_admitted")]
struct MinuteCollectionUnavailable;

// ---------------------------------------------------------------------------
// 경로 / 심볼 정규화
// ---------------------------------------------------------------------------

fn store_dir(data_root: &str) -> PathBuf {
    Path::new(data_root).join("candle-store")
}

/// `{data_root}/candle-store/us`.
pub fn us_store_dir(data_root: &str) -> PathBuf {
    store_dir(data_root).join(VENUE_DIR)
}

fn csv_path(data_root: &str, period: &str, symbol: &str) -> PathBuf {
    us_store_dir(data_root)
        .join(period)
        .join(format!("{symbol}.csv"))
}

fn progress_path(data_root: &str) -> PathBuf {
    store_dir(data_root).join("_us_progress.json")
}

fn completion_snapshot_path(data_root: &str) -> PathBuf {
    store_dir(data_root).join("_us_progress-completions.snapshot.json")
}

fn completion_snapshot_backup_path(data_root: &str) -> PathBuf {
    store_dir(data_root).join("_us_progress-completions.snapshot.backup.json")
}

fn completion_journal_path(data_root: &str) -> PathBuf {
    store_dir(data_root).join("_us_progress-completions.journal.jsonl")
}

/// 유니버스 매니페스트 경로(`{data_root}/shared/catalog/us/symbols.json`).
/// 미장 대응물이다.
pub fn manifest_path(data_root: &str) -> PathBuf {
    Path::new(data_root).join("shared/catalog/us/symbols.json")
}

/// 티커 정규화 — 대문자 + `A-Z0-9.-` 만 허용, 1~16자.
///
/// 파일명이 되는 값이라 **경로 조작 방어선**이기도 하다(`..`, `/` 가 섞이면 스토어
/// 밖으로 쓸 수 있다). 허용 문자가 아니면 `None` 이고, 호출부는 그것을 "이 종목은
/// 스토어 대상이 아니다"로 다룬다 — 추측해서 고치지 않는다.
pub fn normalize_symbol(raw: &str) -> Option<String> {
    let s = raw.trim().to_ascii_uppercase();
    if s.is_empty() || s.len() > 16 {
        return None;
    }
    if s.bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        && !s.contains("..")
    {
        Some(s)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// 라벨 규약 마커
// ---------------------------------------------------------------------------

/// 이 주기의 봉 `ts` 가 **무엇을 가리키는가.** 마커 파일과 차트 응답
/// (`ls_overseas_chart::render` 의 `bar_labeling`)이 **같은 함수**를 쓴다 — 규약을
/// 두 곳에서 따로 주장하면 그중 하나는 반드시 거짓이 된다.
///
/// # 왜 하나가 아닌가 (종전 고지가 거짓이었던 지점)
/// 종전에는 `us_session::BAR_LABELING`(= `interval_start`) 하나를 스토어 전체와
/// 모든 응답에 붙였다. 그 상수의 정의부는 **분봉 한정**인데(us_session.rs 문서
/// "이 경로가 내보내는 분봉의…") 사용부가 스코프를 벗겨 버린 것이다. 실측은 이렇다:
/// `us/W/AAPL.csv` 첫 ts 1294358400 = 2011-01-07(금, 그 주의 **마지막** 거래일),
/// `us/M/` 1296432000 = 2011-01-31(1월 **말일**), `us/Y/` 1325203200 = 2011-12-30.
/// `interval_start` 라면 각각 2011-01-03 / 01-01 / 01-01 이어야 한다.
///
/// 값 자체를 바꾸는 것(W/M/Y 를 구간 시작으로 재라벨)은 스토어 전량 마이그레이션이라
/// 하지 않는다 — **고지를 사실에 맞춘다.** 마커 파일의 존재 이유가 "다음 사람이
/// 규약을 추측하지 않게"이므로, 거짓 고지는 마커가 없는 것보다 나쁘다.
pub fn bar_labeling_for(period: &str) -> &'static str {
    if crate::candle_store::minute_ncnt(period).is_some() {
        // 분봉만 진짜 `interval_start` 다 — 보정 지점은 `finish_minute` 한 곳이다.
        us_session::BAR_LABELING
    } else if period.trim().eq_ignore_ascii_case("D") {
        // 그 거래일의 UTC 자정. "구간 시작"(직전 ET 20:00)이 아니라 날짜 스탬프다.
        "utc_midnight_of_local_trading_date"
    } else {
        // W/M/Y — LS g3204 가 버킷의 마지막 거래일로 스탬프한다(위 실측).
        "bucket_last_trading_day"
    }
}

/// [`bar_labeling_for`] 를 화면이 그대로 고지할 수 있는 한 문장.
pub fn bar_labeling_note_for(period: &str) -> &'static str {
    if crate::candle_store::minute_ncnt(period).is_some() {
        us_session::BAR_LABELING_NOTE
    } else if period.trim().eq_ignore_ascii_case("D") {
        "일봉 ts 는 그 **거래일(ET)** 의 UTC 자정이다 — 절대 구간 시작이 아니다\
         (거래일은 전날 ET 20:00 에 열린다). 되돌림 보정을 하면 안 된다."
    } else {
        "주/월/년봉 ts 는 그 버킷의 **마지막 거래일**(진행 중이면 그 시점까지의 마지막 \
         거래일)이다. 구간 시작이 아니므로 한 주기 되돌리면 안 된다."
    }
}

/// 스토어가 자기 라벨 규약을 스스로 고지하게 한다. 멱등이며 실패는 무해하다
/// (마커가 없어도 데이터는 정상이고, 다음 사람이 규약을 추측하게 될 뿐이다).
///
/// **주기별로 나눠 적는다** — 이 스토어는 D/W/M/Y/분봉을 한 디렉터리 아래 두는데
/// 라벨 규약이 셋이라, 루트에 한 줄만 적으면 그 줄은 반드시 일부에 대해 거짓이다
/// ([`bar_labeling_for`] 문서의 실측 참조).
///
/// 기존 `candle-store/.ts-normalized-utc` 선례를 그대로 따른다.
pub fn write_bar_labeling_marker(data_root: &str) {
    let path = us_store_dir(data_root).join(BAR_LABELING_MARKER);
    let body = format!(
        "labeling.minute={}\nlabeling.daily={}\nlabeling.weekly={}\nlabeling.monthly={}\n\
         labeling.yearly={}\nzone={}\ndaily_ts=utc_midnight_of_local_date\n\
         minute_ts=absolute_epoch\ncolumns=ts,open,high,low,close,volume\n\
         written_by=us_candle_store.rs\nwritten_at={}\n",
        bar_labeling_for("1m"),
        bar_labeling_for("D"),
        bar_labeling_for("W"),
        bar_labeling_for("M"),
        bar_labeling_for("Y"),
        us_session::ZONE_NAME,
        Utc::now().to_rfc3339()
    );
    if let Err(err) = crate::backfill_util::write_atomic(&path, &body) {
        tracing::debug!("us candle store: .bar-labeling 마커 기록 실패: {err}");
    }
}

// ---------------------------------------------------------------------------
// CSV 읽기 / 쓰기 — 국장과 같은 v2 + legacy 호환 규약
// ---------------------------------------------------------------------------

fn parse_row(line: &str) -> Option<Candle> {
    crate::candle_csv::Row::parse(line)
        .ok()
        .map(|row| row.candle)
}

/// 저장된 봉을 ts 오름차순으로 읽는다. 일봉 계열은 `normalize_daily_ts` 로 스냅해
/// **일자당 1행**을 강제한다(국장 `read_candles` 와 같은 규약 — 어떤 소스가 다른
/// 스탬프를 흘려도 읽기에서 걷힌다).
#[cfg(test)]
pub fn read_candles(data_root: &str, period: &str, symbol: &str) -> Vec<Candle> {
    read_range(data_root, period, symbol, None, None)
}

/// File a reader opens for `(symbol, period)` and the resolved `by-id` life, if
/// any. Read-only: an `Empty` store stays empty here — a paused startup or a
/// chart request must not create the `by-id` marker/map.
fn read_store_target(
    data_root: &str,
    period: &str,
    symbol: &str,
    start: NaiveDate,
    end: NaiveDate,
) -> Option<(
    std::path::PathBuf,
    Option<crate::us_ticker_identity::coords::ResolvedUsCoordinate>,
)> {
    match crate::us_ticker_identity::coords::detect_layout(data_root) {
        Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }) => {
            let resolved = crate::us_ticker_identity::coords::resolve_us_coordinate(
                data_root, symbol, None, start, end,
            )
            .ok()?;
            let path = crate::us_ticker_identity::coords::by_id_csv_path(
                data_root,
                period,
                resolved.security_key(),
            )
            .ok()?;
            Some((path, Some(resolved)))
        }
        Ok(
            crate::us_ticker_identity::coords::UsStoreLayout::LegacyV0
            | crate::us_ticker_identity::coords::UsStoreLayout::Empty,
        ) => Some((csv_path(data_root, period, symbol), None)),
        Err(_) => None,
    }
}

/// Physical CSV a collector reads/commits for a coordinate. `ByIdV1` never
/// falls back to the legacy `{SYMBOL}.csv`: an explicit `security_key` selects
/// its own file, otherwise the life resolved for `start..=end` does, and an
/// unresolved/ambiguous life yields `None`.
pub(crate) fn collection_csv_path(
    root: &str,
    period: &str,
    symbol: &str,
    security_key: Option<&str>,
    start: NaiveDate,
    end: NaiveDate,
) -> Option<PathBuf> {
    use crate::us_ticker_identity::coords;
    match coords::detect_layout(root) {
        Ok(coords::UsStoreLayout::ByIdV1 { .. }) => match security_key {
            Some(raw) => {
                let key = raw.parse::<crate::us_ticker_identity::UsSecurityKey>().ok()?;
                coords::by_id_csv_path(root, period, &key).ok()
            }
            None => read_store_target(root, period, symbol, start, end).map(|(path, _)| path),
        },
        Ok(_) => Some(csv_path(root, period, symbol)),
        Err(_) => None,
    }
}

/// Placeholder lock path for an unresolved `by-id` life: a per-symbol file under
/// `by-id`, so distinct lives never share a lock with a legacy path.
fn unresolved_lock_path(root: &str, period: &str, symbol: &str) -> PathBuf {
    us_store_dir(root)
        .join("by-id")
        .join(period)
        .join(format!("unresolved-{symbol}.csv"))
}

/// Coordinate-lock path: the physical CSV when resolvable, else the placeholder.
pub(crate) fn collection_lock_path(
    root: &str,
    period: &str,
    symbol: &str,
    security_key: Option<&str>,
    start: NaiveDate,
    end: NaiveDate,
) -> PathBuf {
    collection_csv_path(root, period, symbol, security_key, start, end)
        .unwrap_or_else(|| unresolved_lock_path(root, period, symbol))
}

/// Resolved life key and date range of a leg (`completion` range wins).
fn leg_collection_target(leg: &UpdateLeg) -> (Option<&str>, NaiveDate, NaiveDate) {
    let (start, end) = match &leg.completion {
        Some(plan) => (parse_target_date(&plan.start), parse_target_date(&plan.end)),
        None => {
            let date = parse_target_date(&leg.target_date);
            (date, date)
        }
    };
    let today = Utc::now().with_timezone(&chrono_tz::America::New_York).date_naive();
    let start = start.or(end).unwrap_or(today);
    let end = end.unwrap_or(start);
    let key = leg.security_key.as_deref().or(leg.symbol.security_key.as_deref());
    (key, start, end)
}

/// Physical CSV of a collection leg; `None` when its `by-id` life is unresolved.
pub(crate) fn leg_collection_csv_path(root: &str, leg: &UpdateLeg) -> Option<PathBuf> {
    let (key, start, end) = leg_collection_target(leg);
    collection_csv_path(root, &leg.period, &leg.symbol.symbol, key, start, end)
}

fn parse_target_date(target: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(target, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(target, "%Y%m%d"))
        .ok()
}

/// [`read_candles`] 의 구간 한정판. **파일을 통째로 메모리에 올리지 않는다.**
///
/// 1m 1년치는 종목당 약 315,000행 / 14MB 다. 상세차트가 요청하는 구간은 길어야
/// 캘린더 15일이라, 전체를 읽어 파싱하면 요청마다 그 14MB 를 통째로 문다. 그래서
/// - 스트리밍(`BufReader`)으로 한 줄씩 훑고,
/// - **ts 만 먼저** 파싱해 구간 밖이면 나머지 다섯 필드를 파싱하지 않으며,
/// - 파일이 ts 오름차순이므로 상한을 넘는 순간 즉시 멈춘다.
///
/// (오름차순은 `write_candles` 가 `BTreeMap` 순서로 쓰기 때문에 보장된다. 혹시
/// 어긋난 파일이 있어도 아래 정렬이 걷어 주되, 조기 종료 때문에 뒤쪽이 빠질 수
/// 있다 — 그건 이 저장소가 스스로 쓴 파일에서는 발생하지 않는다.)
pub fn read_range(
    data_root: &str,
    period: &str,
    symbol: &str,
    from_ts: Option<i64>,
    to_ts: Option<i64>,
) -> Vec<Candle> {
    use std::io::{BufRead, BufReader};
    let Some(symbol) = normalize_symbol(symbol) else {
        return vec![];
    };
    let today = Utc::now()
        .with_timezone(&chrono_tz::America::New_York)
        .date_naive();
    let start = from_ts
        .and_then(|ts| crate::us_ticker_identity::coords::row_date(period, ts))
        .unwrap_or(NaiveDate::MIN);
    let end = to_ts
        .and_then(|ts| crate::us_ticker_identity::coords::row_date(period, ts))
        .unwrap_or(today);
    let Some((path, by_id_record)) = read_store_target(data_root, period, &symbol, start, end)
    else {
        return vec![];
    };
    if !crate::candle_wal::readable(&path) {
        return vec![];
    }
    let Ok(file) = std::fs::File::open(path) else {
        return vec![];
    };
    let daily = crate::candle_store::minute_ncnt(period).is_none();
    let mut out: Vec<Candle> = Vec::new();
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        let Some(raw_ts) = line.split(',').next().and_then(|t| t.parse::<i64>().ok()) else {
            continue;
        };
        let ts = if daily {
            crate::candle_store::normalize_daily_ts(raw_ts)
        } else {
            raw_ts
        };
        if to_ts.is_some_and(|t| ts > t) {
            break; // 오름차순이므로 여기부터는 전부 구간 밖이다
        }
        if from_ts.is_some_and(|f| ts < f) {
            continue;
        }
        let Some(mut c) = parse_row(&line) else {
            continue;
        };
        c.ts = ts;
        out.push(c);
    }
    out.sort_by_key(|c| c.ts);
    if let Some(resolved) = by_id_record {
        // `from_ts = None` must not clip stored history; only a proven close
        // bounds the read when the caller gave no explicit upper timestamp.
        let lower = resolved.effective_start;
        let upper = if to_ts.is_some() {
            resolved.effective_end
        } else {
            resolved.record.valid_to.unwrap_or(NaiveDate::MAX)
        };
        out.retain(|candle| {
            let Some(date) = crate::us_ticker_identity::coords::row_date(period, candle.ts) else {
                return false;
            };
            if date < lower || date > upper {
                return false;
            }
            matches!(
                crate::us_ticker_identity::coords::classify_row_for_record(
                    data_root,
                    &resolved.record,
                    period,
                    candle,
                ),
                Ok(crate::us_ticker_identity::coords::RowAttribution::Keep)
            )
        });
    }
    if daily {
        return fold_daily_buckets(out, period);
    }
    out.dedup_by_key(|c| c.ts);
    out
}

/// 일봉 계열을 **캘린더 버킷당 1행**으로 접는다(대표 행 = 그 버킷에서 ts 가 가장 큰
/// 행). 국장 `store_routes::dedup_calendar_buckets` 와 같은 규약이다.
///
/// # D 는 사실상 항등, 문제는 W/M/Y 다
/// W/M/Y 의 ts 는 **버킷의 마지막 거래일**이라, 진행 중 버킷을 받아 둔 파일에는
/// 같은 달·주·해가 두 행으로 남을 수 있다(실측: 2026-08-09 백필이 `M/AAPL.csv` 에
/// 진행 중인 8월을 `20260807` 로 넣었고, 8월이 닫히면 확정 라벨 `20260831` 이
/// **추가**된다 — ts upsert 는 옛 라벨을 지우지 않는다).
///
/// 대표 행을 "ts 최대"로 고르는 근거: 부분 버킷의 라벨은 그 버킷의 최종 거래일보다
/// 항상 이르다. 그래서 늦은 라벨이 곧 더 완성된 봉이다.
///
/// **쓰기와 읽기 양쪽에서 접는다.** 쓰기만 접으면 이미 디스크에 있는 중복이 다음
/// 쓰기 전까지 그대로 화면에 나가고, 읽기만 접으면 파일이 계속 불어난다.
fn fold_daily_buckets(candles: Vec<Candle>, period: &str) -> Vec<Candle> {
    let timeframe = crate::series_fetch::normalize_signal_timeframe(period);
    let mut by_bucket: BTreeMap<(i32, u32, u32), Candle> = BTreeMap::new();
    // ts 를 캘린더로 표현할 수 없는 행은 버리지 않는다(정보 유실 금지).
    let mut passthrough: Vec<Candle> = Vec::new();
    for c in candles {
        match crate::series_fetch::calendar_bucket_key(c.ts, &timeframe) {
            Some(bucket) => {
                if by_bucket.get(&bucket).is_none_or(|prev| c.ts >= prev.ts) {
                    by_bucket.insert(bucket, c);
                }
            }
            None => passthrough.push(c),
        }
    }
    let mut out: Vec<Candle> = by_bucket.into_values().collect();
    out.extend(passthrough);
    out.sort_by_key(|c| c.ts);
    out
}

/// `new` 를 기존 스토어에 ts-upsert 병합한다. 국장 `candle_store::merge_write` 와
/// **같은 규율**: per-file 락을 read→merge→write-then-rename 전 구간에 건다
/// (백필과 업데이터가 같은 파일을 동시에 써도 행이 유실되지 않는다).
///
/// 같은 날 두 번 돌려도 결과가 같다(멱등) — 그것이 `merge_write_is_idempotent`
/// 테스트가 못박는 성질이다.
pub async fn merge_write<'a>(
    data_root: &str,
    period: &str,
    symbol: &str,
    new: impl Into<crate::candle_wal::write_admission::WriteInput<'a, Candle>>,
) -> Result<usize> {
    merge_write_source(data_root, period, symbol, new, "ls:g3203,g3204", false).await
}

/// Manifest exchange token (`NAS`/`NYS`/`AMS`) for identity resolution. The
/// US store never guesses an exchange from `exchcd`: `81` folds NYSE and AMEX.
fn exchange_hint(data_root: &str, symbol: &str) -> Option<String> {
    load_universe(data_root)
        .into_iter()
        .find(|entry| entry.symbol == symbol)
        .map(|entry| entry.exchange)
        .filter(|exchange| matches!(exchange.as_str(), "NAS" | "NYS" | "AMS"))
}

#[derive(Debug)]
struct UsWriteCoordinate {
    coordinate: String,
    path: PathBuf,
    security_key: Option<String>,
}

/// Whether the identity map already registers this symbol (primary or alias).
/// A registered symbol without an active life must not be provisionally
/// re-registered: that would write post-delisting gap bars to a fresh key.
fn map_has_symbol(
    map: &crate::us_ticker_identity::identity_map::IdentityMap,
    symbol: &str,
) -> bool {
    map.records().iter().any(|record| {
        record.symbol == symbol
            || record
                .aliases()
                .iter()
                .any(|alias| alias.symbol == symbol)
    })
}

fn us_write_coordinate(
    data_root: &str,
    period: &str,
    record: &crate::us_ticker_identity::identity_map::IdentityRecord,
) -> Result<UsWriteCoordinate> {
    if record.conflict_state != crate::us_ticker_identity::identity_map::ConflictState::None {
        anyhow::bail!(
            "US writer refuses conflicted security key: {:?}",
            record.conflict_state
        );
    }
    let key = record.security_key();
    Ok(UsWriteCoordinate {
        coordinate: crate::us_ticker_identity::coords::by_id_store_ref(period, key)?,
        path: crate::us_ticker_identity::coords::by_id_csv_path(data_root, period, key)?,
        security_key: Some(key.as_str().to_owned()),
    })
}

/// Resolve the write target for `ByIdV1`. An explicit key is validated against
/// the identity map; a symbol-only write resolves the active life for the bar
/// window (or registers a provisional record for a new ticker). A pending
/// conflict refuses the write before any byte is touched.
///
/// §2-4: 생애 해석은 읽기 경로와 같이 거래소 힌트 없이 한다. 거래소는
/// `security_key` 가 담지 않는, 바뀔 수 있는 속성이고 같은 심볼 두 생애가
/// 동시에 유효하면 `resolve_in_map` 이 이미 fail-closed 로 거부한다. 카탈로그
/// 거래소는 map 에 후보가 하나도 없을 때의 새 폴백 등록에만 쓴다.
fn resolve_write_coordinate(
    data_root: &str,
    period: &str,
    symbol: &str,
    security_key: Option<&str>,
    exchange: Option<&str>,
    bars: &[Candle],
) -> Result<UsWriteCoordinate> {
    use crate::us_ticker_identity::coords as identity_coords;
    let store = crate::us_ticker_identity::IdentityMapStore::new(
        &identity_coords::identity_dir(data_root),
    );
    if let Some(raw) = security_key {
        let key = raw
            .parse::<crate::us_ticker_identity::UsSecurityKey>()
            .context("invalid US writer security_key")?;
        let map = store.load()?;
        let record = map
            .record(&key)
            .context("US writer security key is not registered")?;
        return us_write_coordinate(data_root, period, record);
    }
    let mut dates: Vec<NaiveDate> = bars
        .iter()
        .filter_map(|candle| identity_coords::row_date(period, candle.ts))
        .collect();
    dates.sort();
    let today_et = {
        Utc::now()
            .with_timezone(&chrono_tz::America::New_York)
            .date_naive()
    };
    let start = dates.first().copied().unwrap_or(today_et);
    let end = dates.last().copied().unwrap_or(today_et);
    let map = store.load()?;
    match identity_coords::resolve_in_map(&map, symbol, None, start, end) {
        Ok(resolved) => us_write_coordinate(data_root, period, &resolved.record),
        Err(error) if error.code().ends_with("no_active_ticker_lifecycle") => {
            if map_has_symbol(&map, symbol) {
                // The symbol is registered; its life is simply closed at
                // these bar dates. Never turn a delisting gap into a new
                // provisional life.
                return Err(anyhow!("{}", error.code()));
            }
            let exchange = exchange
                .map(str::to_owned)
                .or_else(|| exchange_hint(data_root, symbol))
                .context(
                    "US writer cannot register a new ticker without a manifest exchange",
                )?;
            let record = identity_coords::register_or_observe_symbol(
                data_root,
                symbol,
                &exchange,
                None,
                None,
                None,
                Utc::now(),
            )?;
            us_write_coordinate(data_root, period, &record)
        }
        Err(error) => Err(anyhow!("{}", error.code())),
    }
}

/// Writer target for a US write. An empty store starts the `by-id` layout on
/// the first US write (D509/D511), an unmigrated legacy store stays on the
/// legacy coordinate unchanged, and a `by-id` store resolves one life key.
/// The identity resolver never guesses an exchange; an empty store therefore
/// needs the manifest hint (or an explicit key) exactly as `by-id` did before.
fn writer_coordinate(
    data_root: &str,
    period: &str,
    symbol: &str,
    security_key: Option<&str>,
    exchange: Option<&str>,
    bars: &[Candle],
) -> Result<UsWriteCoordinate> {
    match crate::us_ticker_identity::coords::detect_layout(data_root)? {
        crate::us_ticker_identity::coords::UsStoreLayout::Empty => {
            crate::us_ticker_identity::coords::initialize_by_id_layout(
                data_root,
                "generation-1",
            )?;
        }
        crate::us_ticker_identity::coords::UsStoreLayout::LegacyV0 => {
            return Ok(UsWriteCoordinate {
                coordinate: format!("candle-store/us/{period}/{symbol}.csv"),
                path: csv_path(data_root, period, symbol),
                security_key: None,
            });
        }
        crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. } => {}
    }
    resolve_write_coordinate(data_root, period, symbol, security_key, exchange, bars)
}

/// Ingestion path: the request already carries the resolved physical key and
/// must never re-resolve or write the legacy coordinate.
pub(crate) async fn merge_write_with_physical_id<'a>(
    data_root: &str,
    period: &str,
    symbol: &str,
    physical_id: Option<&str>,
    new: impl Into<crate::candle_wal::write_admission::WriteInput<'a, Candle>>,
) -> Result<usize> {
    merge_write_impl(
        data_root,
        period,
        symbol,
        physical_id,
        None,
        new,
        "ls:g3203,g3204",
        false,
    )
    .await
}

async fn merge_write_for_symbol<'a>(
    data_root: &str,
    period: &str,
    symbol: &UsSymbol,
    new: impl Into<crate::candle_wal::write_admission::WriteInput<'a, Candle>>,
) -> Result<usize> {
    merge_write_impl(
        data_root,
        period,
        &symbol.symbol,
        symbol.security_key.as_deref(),
        Some(symbol.exchange.as_str()),
        new,
        "ls:g3203,g3204",
        false,
    )
    .await
}

async fn merge_write_source<'a>(
    data_root: &str,
    period: &str,
    symbol: &str,
    new: impl Into<crate::candle_wal::write_admission::WriteInput<'a, Candle>>,
    source: &str,
    missing_only: bool,
) -> Result<usize> {
    merge_write_impl(
        data_root,
        period,
        symbol,
        None,
        None,
        new,
        source,
        missing_only,
    )
    .await
}

async fn merge_write_impl<'a>(
    data_root: &str,
    period: &str,
    symbol: &str,
    security_key: Option<&str>,
    exchange: Option<&str>,
    new: impl Into<crate::candle_wal::write_admission::WriteInput<'a, Candle>>,
    source: &str,
    missing_only: bool,
) -> Result<usize> {
    let _merge_timer = update_metrics::timer(update_metrics::Phase::Merge);
    // Reject the typed display before the &[Candle] boundary, ledger admission,
    // quarantine, attribution or any file creation. Source is diagnostic only.
    let input = new.into();
    let new = input.candles()?;
    let permit = crate::series_ledger_store::runtime_write_after_contention(data_root).await?;
    let Some(symbol) = normalize_symbol(symbol) else {
        anyhow::bail!("us candle store: 티커 형식이 아니다: {symbol}");
    };
    let resolved = writer_coordinate(
        data_root,
        period,
        &symbol,
        security_key,
        exchange,
        new,
    )?;
    let (path, coordinate) = (resolved.path, resolved.coordinate);
    let filtered = crate::us_ticker_identity::filter(data_root, &coordinate, new)?;
    let new = filtered.as_slice();
    let badrows=crate::provider_bad_rows::ingestion::captured_ls_with_key(
        data_root,&symbol,period,resolved.security_key.as_deref())?;
    let normal=crate::provider_bad_rows::ingestion::retain_normal(new,&badrows);
    let new=normal.as_slice();
    crate::candle_integrity::validate_or_quarantine(
        data_root,
        &format!("equity/us/{period}/{symbol}"),
        source,
        new,
    )?;
    if new.is_empty() && badrows.labels.iter().any(|l|l.bad_item_id.is_some()) {
        return Ok(crate::candle_csv::read_async(path.clone()).await?.len());
    }
    let mode = if missing_only {
        crate::candle_wal::MergeMode::MissingOnly
    } else {
        crate::candle_wal::MergeMode::Upsert
    };
    let count = crate::candle_store::common_engine::merge_runtime_with_precommit_retry(
        data_root,
        &path,
        permit,
        new,
        period,
        || update_metrics::timer(update_metrics::Phase::StorageLock),
        || {
            let path = path.clone();
            async move {
                if missing_only && matches!(period, "W" | "M" | "Y") {
                    let old: Vec<_> = crate::candle_csv::read_async(path)
                        .await?
                        .iter()
                        .map(|r| r.candle)
                        .collect();
                    let stored = period_completion::membership(&old, period);
                    let incoming = period_completion::membership(new, period);
                    anyhow::ensure!(
                        old.is_empty() || !stored.is_disjoint(&incoming),
                        "recovery_conflict: KIS price basis overlap missing or changed"
                    );
                }
                Ok(())
            }
        },
        |permit, rows| {
            if missing_only && matches!(period, "W" | "M" | "Y") {
                let old = crate::candle_csv::read(&path)?;
                if let Some(detail) = period_completion::mismatch_rows(data_root, &old, &rows, period)? {
                    return Err(period_completion::mismatch_error(detail));
                }
            }
            crate::candle_wal::merge_runtime(
                permit,
                data_root,
                &path,
                input.attributed(rows)?,
                period,
                mode,
            )
        },
    )
    .await?;
    crate::provider_bad_rows::settlement::normal_stored(data_root,&badrows.labels,"ls-writer",period,Utc::now())?;
    Ok(count)
}

async fn write_period(
    root: &str,
    symbol: &str,
    period: &str,
    bars: &[Candle],
    replace: bool,
) -> Result<usize> {
    write_period_keyed(root, symbol, None, None, period, bars, replace)
        .await
        .map(|(rows, _)| rows)
}

async fn write_period_keyed(
    root: &str,
    symbol: &str,
    security_key: Option<&str>,
    exchange: Option<&str>,
    period: &str,
    bars: &[Candle],
    replace: bool,
) -> Result<(usize, String)> {
    let permit = crate::series_ledger_store::runtime_write_after_contention(root).await?;
    let resolved = writer_coordinate(root, period, symbol, security_key, exchange, bars)?;
    let (path, written_coordinate) = (resolved.path, resolved.coordinate);
    let filtered = crate::us_ticker_identity::filter(root, &written_coordinate, bars)?;
    let bars = filtered.as_slice();
    let badrows=crate::provider_bad_rows::ingestion::captured_ls_with_key(
        root,symbol,period,resolved.security_key.as_deref())?;
    let normal=crate::provider_bad_rows::ingestion::retain_normal(bars,&badrows);
    let bars=normal.as_slice();
    let lock = crate::backfill_util::file_lock(&path);
    let _lock = lock.lock().await;
    let old = crate::candle_csv::read_async(path.clone()).await?;
    let existing: Vec<_> = old.iter().map(|r| r.candle).collect();
    let bad_buckets=badrows.labels.iter().filter(|l|l.bad_item_id.is_some())
        .filter_map(|l|crate::provider_bad_rows::bucket(&l.source).transpose()).collect::<Result<std::collections::BTreeSet<_>>>()?;
    let protected=old.iter().filter(|r|crate::candle_store::period_completion::bucket(&r.candle,period).is_some_and(|b|bad_buckets.contains(&b))).cloned().collect::<Vec<_>>();
    let mut membership=bars.to_vec();membership.extend(protected.iter().map(|r|r.candle));
    if replace {
        let replaced = period_completion::membership(&membership, period);
        anyhow::ensure!(
            period_completion::membership(&existing, period).is_subset(&replaced),
            "recovery_conflict: rebase would drop stored buckets"
        );
    }
    crate::candle_integrity::validate_or_quarantine(
        root,
        &format!("equity/us/{period}/{symbol}"),
        "ls:g3204",
        bars,
    )?;
    let coordinate = crate::candle_wal::coordinate(root, &path)?;
    let mut attributed = crate::candle_provenance::attribute(root, &coordinate, bars, period)?;
    if !replace {
        if let Some(detail) = period_completion::mismatch_rows(root, &old, &attributed, period)? {
            return Err(period_completion::mismatch_error(detail));
        }
    }
    if replace { attributed.extend(protected);attributed.sort_by_key(|r|r.candle.ts);attributed.dedup_by_key(|r|r.candle.ts); }
    if attributed.is_empty() && !bad_buckets.is_empty() {return Ok((old.len(), written_coordinate));}
    let count=crate::candle_wal::merge_runtime(
        &permit,
        root,
        &path,
        attributed,
        period,
        if replace {
            crate::candle_wal::MergeMode::Replace
        } else {
            crate::candle_wal::MergeMode::Upsert
        },
    )?;
    crate::provider_bad_rows::settlement::normal_stored(root,&badrows.labels,"ls-writer",period,Utc::now())?;
    Ok((count, written_coordinate))
}

#[cfg(test)]
mod tr1_tests;

#[cfg(test)]
#[path = "us_candle_store/tests/b33b_s2c.rs"]
mod b33b_s2c_tests;

#[cfg(test)]
#[path = "us_candle_store/tests/collect_perf.rs"]
mod collect_perf_tests;

#[cfg(test)]
#[path = "us_candle_store/tests/campaign_identity.rs"]
mod campaign_identity_tests;

#[cfg(test)]
#[path = "us_candle_store/tests/bt71_124.rs"]
mod bt71_124_tests;

/// `1m` base 를 UTC-epoch 격자로 집계했을 때 **LS 네이티브 봉과 같은 격자**가
/// 되는 주기인가.
///
/// # 왜 이 가드가 필요한가 (실측 산술)
/// [`crate::candle_store::aggregate_minute_bars`] 의 버킷은 `ts.div_euclid(width)`
/// 라 **UTC epoch 자정 앵커**다. 반면 LS 네이티브 N분 봉은 ET 자정 앵커를 전제로
/// 한다([`us_session::session_grid_exact`] 의 "전제(미확정)" 항목). ET 오프셋은
/// EDT −4h(240분) / EST −5h(300분)이고 두 값의 최대공약수가 60 이므로, 두 격자는
/// **`60 % ncnt == 0` 일 때만** 겹친다.
///
/// - `ncnt=120`: 240%120=0(EDT 일치) / 300%120=**60**(EST 60분 어긋남)
/// - `ncnt=240`: 240%240=0(EDT 일치) / 300%240=**60**(EST 60분 어긋남)
///
/// 어긋나면 스토어 집계 봉과 LS 네이티브 봉의 `ts` 가 하나도 겹치지 않아
/// `ls_overseas_chart::merge_minute_by_ts` 의 ts 키 병합을 **양쪽 다 통과**한다 —
/// 같은 구간이 두 봉으로 그려지고 거래량·`session_counts` 가 두 배가 된다.
/// 그래서 겹치지 않는 주기는 스토어 레그를 아예 쓰지 않고 종전 LS 전 구간
/// 경로로 떨어뜨린다(화면이 짧아지지 않고, 중복도 생기지 않는다).
///
/// 세션 경계 정합([`us_session::session_grid_exact`])과는 **다른 축**이다:
/// 60분봉은 격자 정합은 참(300%60=0)이지만 세션 경계 정합은 거짓(570%60=30)이다.
/// 여기서 막아야 하는 것은 격자 정합 하나뿐이다.
pub fn minute_aggregation_grid_exact(ncnt: u32) -> bool {
    ncnt > 0 && 60 % ncnt == 0
}

/// 요청 타임프레임으로 읽는다. 분봉은 저장된 주기가 없으면 `1m` base 에서 집계한다
/// (국장 `read_for_timeframe` 과 같은 규칙 — `aggregate_minute_bars` 그대로 재사용).
///
/// 집계는 [`minute_aggregation_grid_exact`] 가 참인 주기에서만 한다.
pub fn read_for_timeframe(
    data_root: &str,
    symbol: &str,
    timeframe: &str,
    from_ts: Option<i64>,
    to_ts: Option<i64>,
) -> Vec<Candle> {
    crate::store_timeframe::read_for_timeframe(
        timeframe, minute_aggregation_grid_exact, crate::minute_backing::MinuteLabel::Start,
        |period| read_range(data_root, period, symbol, from_ts, to_ts),
    )
}

/// 스토어가 요청 하한(`sdate`, 현지 ET 날짜 YYYYMMDD)까지 **실제로 덮는가**.
///
/// # 이 판정이 없으면 화면이 조용히 짧아진다
/// "스토어에 봉이 하나라도 있으면 스토어를 쓴다"로 하면, 딥닝이 20 거래일까지만
/// 판 상태에서 5 거래일치를 요청해도 맞지만 **아직 2 거래일만 시드된 종목**은
/// 2일치만 그려진다. 종전(전 구간 LS)에는 5일이 나왔으므로 그건 회귀다
/// (요구: 중간에 화면이 깨지면 안 된다).
///
/// 참이 되는 근거는 둘이고, **둘 다 실측 근거다**(추측 없음):
/// 1. 저장된 가장 오래된 봉이 하한보다 이르거나 같다 — 파일이 직접 증명한다.
/// 2. 백필 체크포인트가 그 `(심볼, 주기)` 를 완료로 기록했다 — 백필은 LS 히스토리
///    끝(일봉은 [`DAILY_FLOOR_DATE`])까지 걸으므로, 상장이 늦어 하한보다 짧은 것은
///    결측이 아니라 "LS 에도 그게 전부"다. 이 근거가 없으면 신규 상장주는 영원히
///    스토어를 못 쓰고 매번 LS 를 탄다.
///
/// 둘 다 아니면 스토어는 요청 구간을 **부분만** 갖고 있다 — 호출부는 종전 LS
/// 경로로 떨어져야 한다.
pub fn covers_since(data_root: &str, period: &str, symbol: &str, sdate: &str) -> bool {
    let Some(symbol) = normalize_symbol(symbol) else {
        return false;
    };
    if let Some((from, _to)) = coverage(data_root, period, &symbol) {
        if from.as_str() <= sdate {
            return true;
        }
    } else {
        return false; // 파일 자체가 없다
    }
    current_progress(data_root)
        .completed
        .contains(&format!("us:{symbol}:{period}"))
}

/// [`covers_since`] 의 타임프레임 판(집계 경로 포함) — [`read_for_timeframe`] 과
/// **같은 라우팅**을 따라야 "읽은 파일"과 "커버리지를 확인한 파일"이 갈리지 않는다.
pub fn timeframe_covers_since(data_root: &str, symbol: &str, timeframe: &str, sdate: &str) -> bool {
    let Some(period) = backing_period(data_root, symbol, timeframe) else {
        return false;
    };
    covers_since(data_root, &period, symbol, sdate)
}

/// 이 타임프레임을 **실제로 읽어 낼 파일의 주기**. [`read_for_timeframe`] 과 같은
/// 라우팅이라 "읽은 파일"과 "커버리지를 확인한 파일"이 갈리지 않는다.
///
/// 종전에는 호출부가 `coverage(data_root, "3m", …)` 처럼 **요청 주기 이름**으로
/// 커버리지를 물었는데, 3m 은 저장되지 않고 1m 에서 집계되므로 항상 `None` 이었다
/// — 스토어를 실제로 썼는데도 응답의 `store_coverage` 가 null 로 나갔다.
pub fn backing_period(data_root: &str, symbol: &str, timeframe: &str) -> Option<String> {
    crate::store_timeframe::backing_period(
        timeframe, minute_aggregation_grid_exact,
        |period| coverage(data_root, period, symbol).is_some(),
    )
}

/// [`coverage`] 의 타임프레임 판 — [`backing_period`] 가 정한 실제 파일을 본다.
#[cfg(test)]
pub fn timeframe_coverage(
    data_root: &str,
    symbol: &str,
    timeframe: &str,
) -> Option<(String, String)> {
    let period = backing_period(data_root, symbol, timeframe)?;
    coverage(data_root, &period, symbol)
}

/// 파일의 가장 오래된/가장 최근 봉의 **현지(ET) 날짜** `(from, to)` — 커버리지 고지용.
///
/// **파일을 전부 읽지 않는다** — 행이 ts 오름차순이라 첫 줄이 최솟값, 마지막 줄이
/// 최댓값이다. 앞은 한 줄만, 뒤는 4KB 꼬리만 읽는다(국장
/// `candle_store::newest_stored_bar_date` 와 같은 수법). 이 함수는 차트 요청마다
/// 불리므로 1m 14MB 파일을 매번 훑으면 안 된다.
pub fn coverage(data_root: &str, period: &str, symbol: &str) -> Option<(String, String)> {
    use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
    let symbol = normalize_symbol(symbol)?;
    let today = Utc::now()
        .with_timezone(&chrono_tz::America::New_York)
        .date_naive();
    let (path, _) = read_store_target(data_root, period, &symbol, NaiveDate::MIN, today)?;
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len == 0 {
        return None;
    }
    let minute = crate::candle_store::minute_ncnt(period).is_some();
    // 첫 줄 = 가장 오래된 봉.
    let mut head = String::new();
    BufReader::new(&file).read_line(&mut head).ok()?;
    let lo = head.split(',').next().and_then(|t| t.parse::<i64>().ok());
    // 꼬리 4KB 안의 마지막 완전한 줄 = 가장 최근 봉.
    let take = len.min(4096);
    file.seek(SeekFrom::End(-(take as i64))).ok()?;
    let mut buf = Vec::with_capacity(take as usize);
    file.read_to_end(&mut buf).ok()?;
    let tail = String::from_utf8_lossy(&buf);
    let hi = tail
        .lines()
        .rev()
        .find_map(|l| l.split(',').next().and_then(|t| t.parse::<i64>().ok()));
    let fmt = |ts: i64| -> String {
        if minute {
            us_session::local_yyyymmdd_hhmmss_from_epoch(ts).0
        } else {
            // 일봉 ts 는 그 ET 날짜의 UTC 자정이라 UTC 포맷이 곧 현지 날짜다.
            chrono::DateTime::from_timestamp(ts, 0)
                .map(|dt| dt.format("%Y%m%d").to_string())
                .unwrap_or_default()
        }
    };
    Some((fmt(lo?), fmt(hi?)))
}

// ---------------------------------------------------------------------------
// OverseasCandle <-> Candle
// ---------------------------------------------------------------------------

/// LS 봉 → 스토어 봉. `amount`(거래대금)와 세션 라벨은 **저장하지 않는다** —
/// OHLCV·행 출처 규약을 지키기 위해서다(세션은 읽을 때 ts 로 다시 판정한다).
pub fn to_store_candles(bars: &[OverseasCandle]) -> Vec<Candle> {
    bars.iter()
        .filter(|c| c.ts > 0)
        .map(|c| Candle::new(c.ts, c.open, c.high, c.low, c.close, c.volume))
        .collect()
}

/// Retained internal name: received provider rows are stored independently of
/// settlement diagnostics. Their timestamps, OHLCV and volume are unchanged.
pub(crate) fn settled_store_bars(
    bars: &[OverseasCandle],
    period: &str,
    now_ts: i64,
) -> Vec<Candle> {
    if period != "D" {
        return to_store_candles(bars);
    }
    let kept: Vec<OverseasCandle> = bars
        .iter()
        .filter(|candle| !is_unsettled_daily_bar(candle.ts, "D", now_ts))
        .cloned()
        .collect();
    to_store_candles(&kept)
}

/// Incremental D 레그의 canonical 출력 필터.
///
/// `target_trading_date` 이후 행(관측용으로만 받은 당일 행)과 아직 저장 확정
/// 전인 D 행을 제외한다. W/M/Y·분봉은 기존 [`to_store_candles`] 그대로다.
fn filter_update_store_bars(
    candles: &[OverseasCandle],
    period: &str,
    target_trading_date: &str,
    now_ts: i64,
) -> Vec<Candle> {
    if period != "D" {
        return to_store_candles(candles);
    }
    let kept: Vec<OverseasCandle> = candles
        .iter()
        .filter(|candle| {
            candle.trading_date.as_str() <= target_trading_date
                && !is_unsettled_daily_bar(candle.ts, "D", now_ts)
        })
        .cloned()
        .collect();
    to_store_candles(&kept)
}

/// 저장된 D 행 중 **정산 경계 이전 응답**(`proof.response_at <
/// next_weekday(bucket_end) 09:30 ET`)으로 기록된 날짜.
///
/// 새 저장 경계를 적용하기 전에 이미 스토어에 남은 부분 거래량 행을 찾는다.
/// `proof_id` 없는 레거시·비-`ls` 행은 오탐하지 않는다.
async fn premature_daily_bar_dates_async(root: &str, sym: &UsSymbol) -> Result<Vec<NaiveDate>> {
    let (root, sym) = (root.to_owned(), sym.clone());
    crate::candle_csv::blocking(move || Ok(premature_daily_bar_dates(&root, &sym))).await
}

fn premature_daily_bar_dates(root: &str, sym: &UsSymbol) -> Vec<NaiveDate> {
    let today = Utc::now()
        .with_timezone(&chrono_tz::America::New_York)
        .date_naive();
    let path = match crate::us_ticker_identity::coords::detect_layout(root) {
        Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }) => {
            if let Some(key) = sym.security_key.as_deref() {
                // 이미 해석된 생애 키가 있으면 심볼 역해석을 다시 타지 않는다.
                let Ok(key) = key.parse::<crate::us_ticker_identity::UsSecurityKey>()
                else {
                    return Vec::new();
                };
                let Ok(path) =
                    crate::us_ticker_identity::coords::by_id_csv_path(root, "D", &key)
                else {
                    return Vec::new();
                };
                path
            } else {
                // 키가 없는 호출은 **현재 활성 생애의 오늘 하루**로 해석한다.
                // `NaiveDate::MIN` 전 기간 조회는 과거 재사용 생애와 겹쳐
                // `same_symbol_exchange_ambiguous` 로 조용히 0건이 될 수 있다.
                let Some((path, _)) =
                    read_store_target(root, "D", &sym.symbol, today, today)
                else {
                    return Vec::new();
                };
                path
            }
        }
        Ok(
            crate::us_ticker_identity::coords::UsStoreLayout::LegacyV0
            | crate::us_ticker_identity::coords::UsStoreLayout::Empty,
        ) => csv_path(root, "D", &sym.symbol),
        Err(_) => return Vec::new(),
    };
    if !crate::candle_wal::readable(&path) {
        return Vec::new();
    }
    let Ok(rows) = crate::candle_csv::read(&path) else {
        return Vec::new();
    };
    let mut proofs: BTreeMap<String, Option<i64>> = BTreeMap::new();
    let mut dates = Vec::new();
    for row in rows {
        if row.source != "ls" || row.proof_id.is_empty() {
            continue;
        }
        let Some(bar_date) = chrono::DateTime::from_timestamp(
            crate::candle_store::normalize_daily_ts(row.candle.ts),
            0,
        )
        .map(|dt| dt.date_naive())
        else {
            continue;
        };
        let response_at = *proofs.entry(row.proof_id.clone()).or_insert_with(|| {
            std::fs::read(crate::candle_provenance::path(root, &row.proof_id))
                .ok()
                .and_then(|bytes| {
                    serde_json::from_slice::<crate::candle_provenance::Proof>(&bytes).ok()
                })
                .and_then(|proof| {
                    proof
                        .provider_proofs
                        .iter()
                        .filter_map(|p| {
                            chrono::DateTime::parse_from_rfc3339(&p.response_at)
                                .ok()
                                .map(|at| at.timestamp())
                        })
                        .min()
                })
        });
        if response_at.is_some_and(|at| at < daily_storage_settled_at(bar_date, "D")) {
            dates.push(bar_date);
        }
    }
    dates.sort_unstable();
    dates.dedup();
    dates
}

/// `target_already_complete` 로 스킵되는 기존 사용자 스토어의 미정산 D 행을
/// durable retry 원장에 올린다. 각 종목의 최신 미정산 날짜 하나만 적재하고,
/// 이미 활성 `retry_at` 이 있는 종목은 건드리지 않는다.
#[cfg(test)]
fn enqueue_premature_daily_repairs(
    root: &str,
    st: &mut UsUpdateState,
    universe: &[UsSymbol],
    now_ts: i64,
) -> usize {
    let latest: Vec<_> = universe
        .iter()
        .map(|sym| premature_daily_bar_dates(root, sym).last().copied())
        .collect();
    apply_premature_daily_repairs(root, st, universe, &latest, now_ts)
}

/// BT #126: the per-symbol CSV scan runs on the blocking pool; `st` is updated here.
async fn enqueue_premature_daily_repairs_async(
    root: &str,
    st: &mut UsUpdateState,
    universe: &[UsSymbol],
    now_ts: i64,
) -> Result<usize> {
    let (scan_root, scan_universe) = (root.to_owned(), universe.to_vec());
    let latest = crate::candle_csv::blocking(move || {
        Ok(scan_universe
            .iter()
            .map(|sym| premature_daily_bar_dates(&scan_root, sym).last().copied())
            .collect::<Vec<_>>())
    })
    .await?;
    Ok(apply_premature_daily_repairs(root, st, universe, &latest, now_ts))
}

fn apply_premature_daily_repairs(
    root: &str,
    st: &mut UsUpdateState,
    universe: &[UsSymbol],
    latest: &[Option<NaiveDate>],
    now_ts: i64,
) -> usize {
    let mut queued = 0;
    for (sym, date) in universe.iter().zip(latest) {
        let Some(date) = *date else {
            continue;
        };
        if st
            .daily_retries
            .iter()
            .any(|entry| entry.symbol == sym.symbol && !entry.retry_at.is_empty())
        {
            continue;
        }
        let trading_date = date.format("%Y-%m-%d").to_string();
        let settle_at = daily_storage_settled_at(date, "D");
        let retry_at = if now_ts >= settle_at {
            now_ts
        } else {
            settle_at
        };
        st.daily_retries
            .retain(|entry| entry.symbol != sym.symbol || entry.trading_date == trading_date);
        st.daily_retries.push(UsDailyRetry {
            symbol: sym.symbol.clone(),
            exchcd: sym.exchcd.clone(),
            exchange: sym.exchange.clone(),
            security_key: sym.security_key.clone(),
            trading_date,
            first_seen_at: retry_rfc3339(now_ts),
            retry_at: retry_rfc3339(retry_at),
            outcome: "premature_daily_repair".into(),
            ..Default::default()
        });
        queued += 1;
    }
    if queued > 0 {
        save_update_state(root, st);
    }
    queued
}

/// 스토어 봉 → 응답용 LS 봉 모양. 세션·거래일·현지 벽시계를 **ts 에서 다시 판정**한다
/// (저장하지 않았으므로 여기가 유일한 복원 지점이고, 판정기는 계약본에 묶인
/// [`us_session`] 하나다).
///
/// `amount` 는 0 이다 — 스토어 OHLCV/출처 열에는 거래대금이 없다. 없는 값을
/// 지어내지 않기 위해 0 으로 두고, 응답이 `store_note` 로 그 사실을 고지한다.
pub fn from_store_candle(c: &Candle, minute: bool) -> OverseasCandle {
    if minute {
        let (local_date, local_time) = us_session::local_yyyymmdd_hhmmss_from_epoch(c.ts);
        let state = us_session::at(c.ts);
        OverseasCandle {
            ts: c.ts,
            local_date,
            local_time,
            trading_date: state.trading_date,
            session: Some(state.code),
            open: c.open,
            high: c.high,
            low: c.low,
            close: c.close,
            volume: c.volume,
            amount: 0.0,
        }
    } else {
        // 일봉 계열 ts = 그 ET 날짜의 UTC 자정이므로 UTC 포맷이 곧 현지 날짜다.
        let local_date = chrono::DateTime::from_timestamp(c.ts, 0)
            .map(|dt| dt.format("%Y%m%d").to_string())
            .unwrap_or_default();
        let trading_date = us_session::hyphenate_yyyymmdd(&local_date);
        OverseasCandle {
            ts: c.ts,
            local_date,
            local_time: String::new(),
            trading_date,
            session: None,
            open: c.open,
            high: c.high,
            low: c.low,
            close: c.close,
            volume: c.volume,
            amount: 0.0,
        }
    }
}

// ---------------------------------------------------------------------------
// 거래일 / 스케줄 (ET 기준 — KST 헬퍼를 절대 쓰지 않는다)
// ---------------------------------------------------------------------------

/// 이 순간 기준으로 **방금 닫힌(= 확정된) 거래일**(YYYY-MM-DD).
///
/// 거래일 `D` 는 `(D-1) ET 20:00` ~ `D ET 20:00` 이다. 그러므로
/// - ET 20:00 이후 → 오늘 ET 달력 날짜가 방금 닫힌 거래일
/// - ET 20:00 이전 → 전날
/// - 그 결과가 **토/일이면 마지막 평일(금)로 소급한다** — "마지막으로 닫힌
///   거래일"에 주말은 존재하지 않으므로 이 소급이 곧 함수 이름의 참뜻이다.
///
/// 소급 전에는 월요일 ET 16:00 정기 런의 대상이 일요일이라 통째로 스킵됐고
/// (실측 2026-08-17 05:00 KST 런: 대상 08-16(일) → 0콜 종료), 화요일에야 첫
/// 실행 = 주말+월요일 내내 스토어가 낡았다. 소급 자체는 항상 안전하다 — 실제로
/// 받을 게 있는지는 심볼별 `store_to` 기반 [`catch_up_back_days`] 창이 판정한다.
///
/// [`us_session::at`] 의 `trading_date` 는 **진행 중** 거래일이라 20:05 배치가 그걸
/// 쓰면 아직 5분밖에 안 지난 다음 거래일을 적재 대상으로 삼는다. 두 값은 다르고,
/// 적재기가 원하는 것은 이쪽이다.
fn last_weekday_on_or_before(mut date: NaiveDate) -> NaiveDate {
    while matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
        date -= Duration::days(1);
    }
    date
}

/// 공식 정규장 D가 닫힌 최신 거래일. ET 16:00부터 당일이며 주말은 금요일로 소급한다.
pub fn regular_daily_date(now_ts: i64) -> String {
    let local = us_session::local_naive_from_epoch(now_ts);
    let minute_of_day = local.time().hour() as i32 * 60 + local.time().minute() as i32;
    let date = if minute_of_day >= 16 * 60 {
        local.date()
    } else {
        local.date() - Duration::days(1)
    };
    last_weekday_on_or_before(date)
        .format("%Y-%m-%d")
        .to_string()
}

pub fn full_session_settled_date(now_ts: i64) -> String {
    let local = us_session::local_naive_from_epoch(now_ts);
    let minute_of_day = local.time().hour() as i32 * 60 + local.time().minute() as i32;
    let date = if minute_of_day >= 20 * 60 {
        local.date()
    } else {
        local.date() - Duration::days(1)
    };
    // Sat→Fri, Sun→Fri. 둘째 소비자 [`is_unsettled_daily_bar`] 의 판정은 이 소급으로
    // 변하지 않는다: 비교 상대인 `bucket_final_trading_day` 가 주말을 반환하지 않아
    // "버킷 마지막 거래일 > 오늘" 의 참/거짓이 전 케이스 동일하다(회귀 테스트
    // `weekend_observation_keeps_settlement_judgements` 가 고정).
    last_weekday_on_or_before(date)
        .format("%Y-%m-%d")
        .to_string()
}

/// LS g3204 미국 주식 기간봉(D/W/M/Y) 저장 확정 경계의 ET 시각.
///
/// `contracts/us-daily-settlement-contract.json` 의 `next_weekday(bucket_end)
/// 09:30:00 ET` 와 같은 값이다. 2026-12-07 ET AAPL·NVDA 실측에서 ET 20:06 에도
/// 거래량이 전체의 ~12~13% 부분치였고 익일 08:46:25 ET 조회에서 7.5~7.8배 야간
/// 정산이 완료됐다. 09:30 ET 는 그 실측보다 43분 35초 늦은 단일 확정 경계다.
pub const DAILY_STORAGE_SETTLEMENT_ET_HOUR: u32 = 9;
pub const DAILY_STORAGE_SETTLEMENT_ET_MINUTE: u32 = 30;

fn next_weekday_after(mut date: NaiveDate) -> NaiveDate {
    date += Duration::days(1);
    while matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
        date += Duration::days(1);
    }
    date
}

fn prev_weekday_before(mut date: NaiveDate) -> NaiveDate {
    date -= Duration::days(1);
    while matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
        date -= Duration::days(1);
    }
    date
}

/// `bar_date`(ET 달력일)의 기간봉 버킷이 저장 확정되는 절대 시각.
///
/// 버킷 마지막 거래일의 **다음 평일** 09:30 ET 다. 달력(휴장)은 보지 않는다 —
/// `bucket_final_trading_day` 와 같이 주말만 건너뛰는 순수 규칙이다.
pub fn daily_storage_settled_at(bar_date: NaiveDate, period: &str) -> i64 {
    let bucket_end = crate::candle_store::bucket_final_trading_day(bar_date, period);
    let settle_day = next_weekday_after(bucket_end);
    chrono_tz::America::New_York
        .from_local_datetime(
            &settle_day
                .and_hms_opt(
                    DAILY_STORAGE_SETTLEMENT_ET_HOUR,
                    DAILY_STORAGE_SETTLEMENT_ET_MINUTE,
                    0,
                )
                .expect("valid ET 09:30:00"),
        )
        .single()
        .expect("ET 09:30 is unambiguous")
        .timestamp()
}

fn daily_storage_settled_date_naive(now_ts: i64) -> NaiveDate {
    let local = chrono::DateTime::from_timestamp(now_ts, 0)
        .unwrap_or_else(Utc::now)
        .with_timezone(&chrono_tz::America::New_York);
    let is_weekend = matches!(local.weekday(), Weekday::Sat | Weekday::Sun);
    let minute_of_day = local.hour() * 60 + local.minute();
    let cutoff_min =
        DAILY_STORAGE_SETTLEMENT_ET_HOUR * 60 + DAILY_STORAGE_SETTLEMENT_ET_MINUTE;
    let latest_settle_weekday = if is_weekend {
        last_weekday_on_or_before(local.date_naive())
    } else if minute_of_day >= cutoff_min {
        local.date_naive()
    } else {
        prev_weekday_before(local.date_naive())
    };
    prev_weekday_before(latest_settle_weekday)
}

/// 마지막으로 **저장 확정된** 기간봉(D/W/M/Y)의 bar_date(YYYY-MM-DD).
///
/// `daily_storage_settled_at` 의 역함수다. ET 09:30 경계를 지나야 그 전 평일 봉이
/// 확정되므로, `full_session_settled_date`(ET 20:00)보다 항상 하루 이르다.
pub fn daily_storage_settled_date(now_ts: i64) -> String {
    daily_storage_settled_date_naive(now_ts)
        .format("%Y-%m-%d")
        .to_string()
}

/// `now_ts` 이후 처음 오는 **ET 벽시계 `hh:mm`** 의 절대 시각.
///
/// KST 고정 스케줄러([`crate::util::wait_until_next_kst_hhmm`])를 쓸 수 없는 이유는
/// 모듈 문서 참조. 재료는 이미 다 있다 — [`us_session::local_naive_from_epoch`] /
/// [`us_session::local_naive_to_epoch`] 가 2007년 이후 DST 규칙을 구현한다
/// (tzdata 크레이트 불필요, 오프라인 빌드 유지).
///
/// ET 20:05 는 봄 갭(02:00~02:59 부재)과 가을 중복(01:00~01:59 두 번) 어디에도
/// 걸리지 않는다. 그래도 갭 시각이 들어오면 `local_naive_to_epoch` 가 EDT 로
/// 정규화하므로 0 을 뱉거나 무한 루프에 빠지지 않는다.
pub fn next_et_fire_after(now_ts: i64, hh: u32, mm: u32) -> i64 {
    let today = us_session::local_naive_from_epoch(now_ts).date();
    for shift in 0..3i64 {
        let Some(naive) = (today + Duration::days(shift)).and_hms_opt(hh, mm, 0) else {
            continue;
        };
        let ts = us_session::local_naive_to_epoch(naive);
        if ts > now_ts {
            return ts;
        }
    }
    now_ts + 3600
}

/// 다음 ET `hh:mm` 까지의 대기 시간. **루프는 매 회차마다 이 함수를 다시 부른다** —
/// 고정 24h sleep 은 전환일(봄 23h / 가을 25h)에 어긋난다.
pub fn wait_until_next_et_hhmm(hh: u32, mm: u32) -> std::time::Duration {
    let now = Utc::now().timestamp();
    let next = next_et_fire_after(now, hh, mm);
    std::time::Duration::from_secs((next - now).max(1) as u64)
}

/// 증분 갱신기 기본 발화 시각(ET) — 모듈 문서 "증분 시각은 ET 16:00 이다" 절.
pub const US_UPDATE_AT_ET_DEFAULT: &str = "16:00";
/// 위 문자열의 파싱 실패 시 폴백. 두 값이 어긋나면
/// `update_default_fire_time_parses_to_the_same_pair` 테스트가 잡는다.
const US_UPDATE_AT_ET_DEFAULT_HM: (u32, u32) = (16, 0);

/// KST 는 DST 가 없다 — 이 오프셋은 "고정 오프셋 하드코딩"(CLAUDE.md 12)이 아니라
/// 한국 표준시의 정의다. 금지된 것은 **ET↔KST 차이**(+13/+14)를 상수로 박는 것이고,
/// 그 차이는 아래에서 [`us_session::local_naive_to_epoch`] 의 DST 구현으로 계산한다.
const KST_OFFSET_SECONDS: i64 = crate::util::KST_OFFSET_SECS;

/// `date`(ET 달력일)의 ET `hh:mm` 이 **KST 로 몇 분**인가(0..1440).
///
/// ET→KST 차이를 상수로 쓰지 않는 것이 핵심이다: ET 벽시계를 epoch 으로 바꾸는
/// 일은 [`us_session`] 의 DST 규칙(2007년 이후 3월 2째 일 / 11월 1째 일)이 하고,
/// 여기서는 그 결과를 UTC+9 로 되돌려 읽기만 한다. 그래서 전환일에도 저절로 맞는다.
pub fn kst_minute_of_day_for_et(date: NaiveDate, hh: u32, mm: u32) -> i32 {
    let Some(naive) = date.and_hms_opt(hh, mm, 0) else {
        return -1;
    };
    let ts = us_session::local_naive_to_epoch(naive);
    (((ts + KST_OFFSET_SECONDS).rem_euclid(86_400)) / 60) as i32
}

/// ET `hh:mm` 의 KST 투영 `(EDT 체제, EST 체제)`(분). DST 전환은 이 **두 값 사이를
/// 오갈 뿐**이다(부팅 로그용).
///
/// 표본 날짜(7월 1일 / 1월 15일)는 **체제 표본**일 뿐 연도에 의존하지 않는다.
/// DST 규칙 자체가 연도 무관이기 때문이다(`us_session::is_daylight_time`).
pub fn et_fire_kst_projection(hh: u32, mm: u32) -> (i32, i32) {
    let edt = NaiveDate::from_ymd_opt(2026, 7, 1).expect("고정 표본일");
    let est = NaiveDate::from_ymd_opt(2026, 1, 15).expect("고정 표본일");
    (
        kst_minute_of_day_for_et(edt, hh, mm),
        kst_minute_of_day_for_et(est, hh, mm),
    )
}

/// 분(minute-of-day) → `HH:MM` 표기(로그용).
fn fmt_minute_of_day(m: i32) -> String {
    if !(0..1440).contains(&m) {
        return "??:??".to_string();
    }
    format!("{:02}:{:02}", m / 60, m % 60)
}

// ---------------------------------------------------------------------------
// 유니버스 매니페스트
// ---------------------------------------------------------------------------

/// 적재 대상 한 종목. `exchcd` 는 LS 조회 축이고 `exchange` 는 접히기 전 원본
/// 토큰이라 나중에 대조할 수 있다(모듈 문서의 "티커 유일성은 추측" 항목).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UsSymbol {
    pub symbol: String,
    /// LS `exchcd` — `81`(뉴욕/아멕스) | `82`(나스닥).
    pub exchcd: String,
    /// 원본 거래소 토큰(NAS/NYS/AMS). `normalize_exchcd` 로 81/82 에 접히기 전 값.
    pub exchange: String,
    /// 종전 WTS 관심종목·피드 발견 표시. 발견 코드는 제거됐고(PLAN-v0.3 §3.1)
    /// 값은 **동결**이다 — 아무 코드도 쓰지 않는다. 수집 대상은
    /// [`crate::collection_targets`] 가 정한다.
    pub active: bool,
    /// 어디서 발견됐는가(`watchlist` / `feed` / `master`).
    pub source: Vec<String>,
    /// `us_by_id_v1` 생애 좌표. 있으면 캠페인·증분 키가 티커 문자열 대신 이
    /// 값을 쓴다. `None` 이면 종전 `{symbol}` 키 계약을 그대로 보존한다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_key: Option<String>,
    /// 이 구조체가 이름을 알지 못하는 매니페스트 필드 전부.
    ///
    /// # 왜 필요한가 — 5필드 왕복이 마스터 판정을 매 런 지웠다
    /// [`crate::us_master::promote_to_universe`] 는 KIS 마스터로 `exchcd` 를 고치면서
    /// `exchcd_source="master"` 와 `exchcd_conflict`(무엇에서 무엇으로 바뀌었나)를
    /// 함께 적는다. 그런데 종전 발견 병합(`merge_universe`, 제거됨)이 같은 파일을 `Vec<UsSymbol>` 로
    /// 역/직렬화하면서 그 두 필드를 **왕복에서 통째로 날려 버렸고**, 이어서
    /// `entry.exchcd` 를 발견 토큰으로 무조건 덮어써 판정 자체도 되돌렸다.
    /// 실측 사례가 `WMT` 다: `.env` 의 `NYS:WMT` 때문에 81 로 조회돼 25종 중 유일하게
    /// 0봉인데(2024-12-09 NYSE→Nasdaq 이전), 마스터가 82 로 고쳐도 다음 백필/증분/
    /// 딥닝 런이 다시 81 로 되돌리고 다음 수집이 같은 충돌을 처음처럼 보고한다 —
    /// 무한 왕복이다.
    ///
    /// `flatten` 으로 받으면 `name_en`/`security_type` 같은 마스터 확장 필드도 함께
    /// 보존된다(us_master 모듈 문서가 후속 과제로 남겨 둔 바로 그 근본 해결이다).
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// 매니페스트를 읽는다(없으면 빈 목록).
pub fn load_universe(data_root: &str) -> Vec<UsSymbol> {
    std::fs::read_to_string(manifest_path(data_root))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<UsSymbol>>(&t).ok())
        .unwrap_or_default()
}

/// 매니페스트 심볼→`exchcd` 색인의 메모. 차트 요청마다 디스크를 다시 파싱하지
/// 않으려는 것뿐이라 TTL 이 짧다 — 유니버스는 적재기가 하루 단위로 갱신하고,
/// 새 종목이 늦게 보이면 그동안은 종전 기본값(나스닥)으로 떨어질 뿐이다.
/// 심볼 → `exchcd` 색인 한 벌 + 그것이 만들어진 시각과 출처 `data_root`.
/// `data_root` 도 키에 넣는 이유는, 테스트가 임시 디렉터리마다 다른 유니버스를
/// 쓰는데 시간만 보고 재사용하면 남의 매니페스트를 답하게 되기 때문이다.
///
/// 색인을 `Arc` 로 들어 **잠금은 스냅샷 복제 시간만** 잡는다 — 6.2MB
/// (`us-symbols.json`, 실측 12,228종) 파일 읽기와 파싱이 잠금 안에서 일어나면
/// 그동안 모든 미장 차트 요청이 같은 `std::sync::Mutex` 에서 tokio 워커째로 막힌다.
/// 이 함수는 차트 캐시 조회(`CHART_CACHE`)와 단일 비행보다 **앞**이라 캐시 히트
/// 요청까지 반드시 지나는 자리다.
type UniverseExchcdMemo = (
    std::time::Instant,
    String,
    std::sync::Arc<BTreeMap<String, String>>,
);

static UNIVERSE_EXCHCD_MEMO: LazyLock<Mutex<Option<UniverseExchcdMemo>>> =
    LazyLock::new(|| Mutex::new(None));

const UNIVERSE_EXCHCD_MEMO_TTL: std::time::Duration = std::time::Duration::from_secs(60);

/// 심볼 → LS `exchcd`(`81`/`82`)를 **유니버스 매니페스트에서** 해석한다.
///
/// # 왜 필요한가
/// `ls_overseas_chart::normalize_exchcd` 의 기본값은 `82`(나스닥)다. 그래서
/// `exchange` 파라미터 없이 부르면 NYSE 종목(실측: GE·IBM·KO)이 나스닥 축으로
/// 조회돼 **사유 없는 0봉**이 된다(실측: `IBM?period=1d` 0봉 / `&exchange=NYS` 200봉).
///
/// 매니페스트는 KIS 마스터 승격(`us_master`)이 이미 종목별 거래소를 접어 두고
/// 있으므로, **LS 콜 0 으로**
/// 그 구멍을 메울 수 있다. 매니페스트에 없는 종목은 `None` 이고, 호출부가 종전
/// 기본값으로 떨어지되 그 사실을 응답에 남긴다(조용한 폴백 금지).
///
/// `active=false` 종목도 답한다 — 거래소는 종목의 고정 속성이라
/// 구독 여부와 무관하고, 히스토리 조회에서 오히려 필요하다.
pub fn exchcd_for_symbol(data_root: &str, symbol: &str) -> Option<String> {
    let key = normalize_symbol(symbol)?;
    // 1) 잠금은 **스냅샷 참조 복제만** 하고 즉시 놓는다.
    let fresh = {
        let memo = UNIVERSE_EXCHCD_MEMO.lock().ok()?;
        memo.as_ref()
            .filter(|(at, root, _)| root == data_root && at.elapsed() < UNIVERSE_EXCHCD_MEMO_TTL)
            .map(|(_, _, index)| index.clone())
    };
    if let Some(index) = fresh {
        return index.get(&key).cloned();
    }
    // 2) 만료/미구축이면 **잠금 밖에서** 매니페스트를 읽고 색인을 만든다.
    let index: std::sync::Arc<BTreeMap<String, String>> = std::sync::Arc::new(
        load_universe(data_root)
            .into_iter()
            .filter(|s| !s.exchcd.trim().is_empty())
            .map(|s| (s.symbol, s.exchcd))
            .collect(),
    );
    // 3) 짧게 잠가 교체한다. 만료 순간 동시 요청이 여러 벌 만들 수는 있지만
    //    (각자 잠금 없이) 마지막 것이 이기고 값은 같다 — 종전처럼 그 시간을
    //    **잠금 뒤에서 줄서서** 기다리는 일만 없어진다.
    if let Ok(mut memo) = UNIVERSE_EXCHCD_MEMO.lock() {
        *memo = Some((
            std::time::Instant::now(),
            data_root.to_string(),
            index.clone(),
        ));
    }
    index.get(&key).cloned()
}

/// 매니페스트를 **엄격하게** 읽는다 — 부재는 빈 목록(첫 생성 전), 읽기·형식 오류는
/// 오류다(관대한 [`load_universe`] 와 달리 손상을 빈 집합으로 바꾸지 않는다).
///
/// 이 함수는 매니페스트를 **쓰지 않는다**. 종전 `merge_universe` 는 WTS 관심종목
/// 파일·`LS_FEED_OVERSEAS_SYMBOLS` 발견분으로 매 런 `active` 를 다시 썼다. 수집 대상은
/// 이제 [`crate::collection_targets`] 가 정하고, `active` 는 읽기 전용 동결값이다
/// (PLAN-v0.3 §3.1 — 주말 입장 식별자에 쓰이는 값이 바뀌지 않는다).
pub fn read_universe_manifest(data_root: &str) -> Result<Vec<UsSymbol>> {
    let path = manifest_path(data_root);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).context("us universe catalog parse failed"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error).context("us universe catalog read failed"),
    }
}

/// 캠페인 레그 묶음 순서 — SEC 확정(`cik-*`) → 폴백(`fb__*`) → 미해석(티커).
/// ASCII 문자열 정렬 우연(대문자 < 소문자)에 기대지 않고 순서를 명시한다.
fn scope_group(scope: &str) -> u8 {
    if scope.starts_with("cik-") {
        0
    } else if scope.starts_with("fb__") {
        1
    } else {
        2
    }
}

fn scope_key_of(symbol: &UsSymbol, by_id: bool) -> String {
    if by_id {
        symbol
            .security_key
            .clone()
            .unwrap_or_else(|| symbol.symbol.clone())
    } else {
        symbol.symbol.clone()
    }
}

/// 분봉 레그의 정렬/재개 커서 키. 묶음 등급을 앞에 붙여 D/W/M/Y 와 같은 순서를
/// 문자열 비교로도 보존한다.
fn minute_leg_order_key(scope: &str, period: &str) -> String {
    format!("{}{scope}:{period}", scope_group(scope))
}

fn campaign_symbol_order(daily: Vec<UsSymbol>, minute: Vec<UsSymbol>, by_id: bool) -> Vec<UsSymbol> {
    let mut by_symbol: BTreeMap<String, UsSymbol> = daily
        .into_iter()
        .map(|symbol| (scope_key_of(&symbol, by_id), symbol))
        .collect();
    for symbol in minute {
        by_symbol
            .entry(scope_key_of(&symbol, by_id))
            .or_insert(symbol);
    }
    let mut symbols: Vec<UsSymbol> = by_symbol.into_values().collect();
    symbols.sort_by_cached_key(|symbol| {
        let key = scope_key_of(symbol, by_id);
        (scope_group(&key), key)
    });
    symbols
}

#[derive(Debug, Serialize)]
struct ExchangeMismatch {
    symbol: String,
    catalog_exchange: String,
    identity_exchange: String,
    security_key: String,
}

#[derive(Debug, Serialize)]
struct UnresolvedIdentity {
    symbol: String,
    reason: String,
}

#[derive(Debug, Serialize)]
struct IdentityDiagnostics {
    schema_version: u32,
    recorded_at_utc: String,
    total: usize,
    items: Vec<ExchangeMismatch>,
    unresolved: Vec<UnresolvedIdentity>,
}

/// 캠페인 계획에서 대상 전원을 읽기와 같은 규칙(거래소 힌트 없음)으로 해석하고,
/// 키 없는 종목은 잠금·load·publish 1회로 일괄 잠정 등록한다. 거래소 불일치와
/// 미해석 종목은 진단으로 돌려준다(조용히 버리지 않는다).
fn plan_campaign_identities(
    data_root: &str,
    symbols: &mut [UsSymbol],
) -> Result<(Vec<ExchangeMismatch>, Vec<UnresolvedIdentity>)> {
    let store = crate::us_ticker_identity::IdentityMapStore::new(
        &crate::us_ticker_identity::coords::identity_dir(data_root),
    );
    let map = store.load()?;
    let today = Utc::now()
        .with_timezone(&chrono_tz::America::New_York)
        .date_naive();
    let mut mismatches = Vec::new();
    let mut unresolved = Vec::new();
    let mut pending: Vec<(usize, String, String)> = Vec::new();
    let index = crate::us_ticker_identity::coords::SymbolIndex::new(&map);
    for (position, symbol) in symbols.iter_mut().enumerate() {
        if !matches!(symbol.exchange.as_str(), "NAS" | "NYS" | "AMS") {
            unresolved.push(UnresolvedIdentity {
                symbol: symbol.symbol.clone(),
                reason: "invalid_catalog_exchange".into(),
            });
            continue;
        }
        match crate::us_ticker_identity::coords::resolve_in_index(
            &index,
            &symbol.symbol,
            None,
            today,
            today,
        ) {
            Ok(resolved) => {
                let record = resolved.record;
                if record.exchange != symbol.exchange {
                    mismatches.push(ExchangeMismatch {
                        symbol: symbol.symbol.clone(),
                        catalog_exchange: symbol.exchange.clone(),
                        identity_exchange: record.exchange.clone(),
                        security_key: record.security_key().as_str().to_owned(),
                    });
                }
                symbol.security_key = Some(record.security_key().as_str().to_owned());
            }
            Err(error) if error.code().ends_with("no_active_ticker_lifecycle") => {
                if index.has_symbol(&symbol.symbol) {
                    // 등록된 생애가 이 날짜에 닫혀 있을 뿐이다 — 새 생애를 만들지 않는다.
                    unresolved.push(UnresolvedIdentity {
                        symbol: symbol.symbol.clone(),
                        reason: error.code().to_owned(),
                    });
                } else {
                    pending.push((position, symbol.symbol.clone(), symbol.exchange.clone()));
                }
            }
            Err(error) => unresolved.push(UnresolvedIdentity {
                symbol: symbol.symbol.clone(),
                reason: error.code().to_owned(),
            }),
        }
    }
    if !pending.is_empty() {
        let outcomes = {
            let registrations: Vec<
                crate::us_ticker_identity::coords::PendingSymbolRegistration<'_>,
            > = pending
                .iter()
                .map(
                    |(_, symbol, exchange)| crate::us_ticker_identity::coords::PendingSymbolRegistration {
                        symbol,
                        exchange,
                    },
                )
                .collect();
            crate::us_ticker_identity::coords::register_or_observe_symbols(
                data_root,
                &registrations,
                Utc::now(),
            )?
        };
        for ((index, symbol, _), outcome) in pending.into_iter().zip(outcomes) {
            match outcome {
                Ok(key) => symbols[index].security_key = Some(key.as_str().to_owned()),
                Err(reason) => unresolved.push(UnresolvedIdentity { symbol, reason }),
            }
        }
    }
    Ok((mismatches, unresolved))
}

fn record_identity_diagnostics(
    data_root: &str,
    mismatches: Vec<ExchangeMismatch>,
    unresolved: Vec<UnresolvedIdentity>,
) -> Result<()> {
    let total = mismatches.len();
    let unresolved_count = unresolved.len();
    let diagnostics = IdentityDiagnostics {
        schema_version: 1,
        recorded_at_utc: Utc::now().to_rfc3339(),
        total,
        items: mismatches,
        unresolved,
    };
    crate::us_ticker_identity::publish_identity_diagnostics(
        data_root,
        &serde_json::to_vec(&diagnostics)?,
    )?;
    if total > 0 || unresolved_count > 0 {
        tracing::warn!(
            exchange_mismatch = total,
            unresolved = unresolved_count,
            "us identity diagnostics recorded"
        );
    }
    Ok(())
}

/// Attach the active `by-id` security key to each symbol. A symbol with an
/// ambiguous/closed/unresolvable identity keeps `security_key = None` and falls
/// back to the legacy symbol scope; it is never attached to a wrong life.
fn attach_active_security_keys(data_root: &str, symbols: &mut [UsSymbol]) -> Result<()> {
    let map = crate::us_ticker_identity::IdentityMapStore::new(
        &crate::us_ticker_identity::coords::identity_dir(data_root),
    )
    .load()?;
    let today = Utc::now()
        .with_timezone(&chrono_tz::America::New_York)
        .date_naive();
    let index = crate::us_ticker_identity::coords::SymbolIndex::new(&map);
    for symbol in symbols {
        if !matches!(symbol.exchange.as_str(), "NAS" | "NYS" | "AMS") {
            continue;
        }
        if let Ok(resolved) = crate::us_ticker_identity::coords::resolve_in_index(
            &index,
            &symbol.symbol,
            None,
            today,
            today,
        ) {
            symbol.security_key = Some(resolved.security_key().as_str().to_owned());
        }
    }
    Ok(())
}

/// 이번 캠페인이 돌 종목(C3, PLAN-v0.3 §3.3) — **수집 대상 실효 집합**의 매니페스트 행,
/// 종목순. 전체 = 매니페스트 전 종목, 목록 = 목록 ∩ 매니페스트(휴지통 제외).
/// D/W/M/Y·분봉 구성원의 유일한 입력이다 — 종전 `active`·`US_CANDLE_MAX_SYMBOLS`(64)·
/// `US_CANDLE_BACKFILL_ALL`·냉각 회전·분봉 코호트 단계는 대상 결정에 쓰지 않는다.
/// 대상 파일·매니페스트를 못 읽으면 오류(모름 — 빈 집합이 아니다).
fn target_universe(data_root: &str) -> Result<Vec<UsSymbol>> {
    let effective = crate::collection_targets::effective_set(
        data_root,
        crate::collection_targets::Market::Us,
    )?;
    let mut out: Vec<UsSymbol> = read_universe_manifest(data_root)?
        .into_iter()
        .filter(|symbol| effective.contains(&symbol.symbol))
        .collect();
    out.sort_by(|a, b| a.symbol.cmp(&b.symbol));
    out.dedup_by(|a, b| a.symbol == b.symbol);
    let layout = crate::us_ticker_identity::coords::detect_layout(data_root)?;
    if matches!(
        layout,
        crate::us_ticker_identity::coords::UsStoreLayout::Empty
    ) {
        // The first campaign over an empty store starts `by-id`, so every
        // symbol of its very first leg carries the security key. Read-only
        // callers (paused startup) never reach `target_universe`.
        crate::us_ticker_identity::coords::initialize_by_id_layout(
            data_root,
            "generation-1",
        )?;
    }
    if matches!(
        layout,
        crate::us_ticker_identity::coords::UsStoreLayout::Empty
            | crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }
    ) {
        let (mismatches, unresolved) = plan_campaign_identities(data_root, &mut out)?;
        record_identity_diagnostics(data_root, mismatches, unresolved)?;
    }
    Ok(out)
}

/// 레그 실행 직전 판정의 미장 판(빠졌거나 휴지통이면 근거 해시).
pub(crate) fn us_leg_removed(data_root: &str, symbol: &str) -> Option<String> {
    crate::collection_targets::leg_removed(
        data_root,
        crate::collection_targets::Market::Us,
        symbol,
    )
}

/// NB1(PLAN-v0.3 §3.3): LS 직렬 게이트 안의 우선순위 — 대화형 차트는 coordinator 의
/// interactive lane 이 이미 앞선다. 같은 background lane·같은 TR(g3204·g3203)을 나누는
/// 미장 정기 갱신(일일·재시도·기간 완성·수동 재시도)이 돌면 시드·딥닝 백필은 **다음 레그
/// 경계에서 양보**하고 갱신이 끝나면 같은 체크포인트로 이어 간다.
async fn yield_to_regular_update(root: &str, what: &str) {
    tokio::select! {
        _ = shutdown_gate::wait_for_shutdown(root) => {},
        _ = crate::backfill_util::yield_to_regular_update("us", root, what) => {}
    }
}

fn regular_update_mark(root: &str) -> crate::backfill_util::RegularUpdateMark {
    crate::backfill_util::RegularUpdateMark::new("us", root)
}

/// 수집 대상 전체 캠페인 계획 — 모든 대상 종목이 매일 D(와 기간 완성의 W/M/Y)를 돈다.
/// 냉각 회전은 없다(`cold`·`retry` 비움, `rotation_days = 0`). 동결 계획의 형식은
/// 진행 중이던 옛 캠페인 재개와 같아야 하므로 구조체는 그대로 둔다.
fn target_plan(symbols: Vec<UsSymbol>) -> UpdatePlan {
    UpdatePlan {
        hot: symbols,
        retry: Vec::new(),
        cold: Vec::new(),
        boundary_cold: Vec::new(),
        cold_total: 0,
        rotation_days: 0,
    }
}

/// 이번 런이 실제로 돌 레그 수 — 분봉은 분봉 구성원(수집 대상, 또는 진행 중이던 옛
/// 캠페인의 동결 코호트)에서만 돈다. 두 구성원이 다를 수 있어 `symbols.len() *
/// periods.len()` 로 세지 않는다.
#[cfg(test)]
pub(crate) fn planned_leg_total(
    symbols: usize,
    minute_symbols: usize,
    periods: &[String],
) -> usize {
    periods
        .iter()
        .map(|p| {
            if crate::candle_store::minute_ncnt(p).is_some() {
                minute_symbols
            } else {
                symbols
            }
        })
        .sum()
}

// ---------------------------------------------------------------------------
// 런 폭주 가드
// ---------------------------------------------------------------------------

/// 한 런이 같은 checkpoint를 비정상 반복할 때 끊는 **페이지(=콜) 폭주 상한**.
///
/// 일 quota가 아니며 상한 미도달을 정상 완료 조건으로 쓰지 않는다. 실제 전송 간격과
/// 우선순위는 provider-wide coordinator가 정한다. 이 값은 runaway 최후 방어선이고,
/// 걸리면 진행 상황을 남겨 다음 런이 checkpoint에서 이어받는다.
pub(crate) async fn minute_health(state: &EngineState) -> usize {
    match state.ls_auth.as_ref() {
        Some(ls) => ls.healthy_collection_keys(collection_tr("1m")).await,
        None => 0,
    }
}

fn collection_tr(period: &str) -> &'static str {
    if crate::candle_store::minute_ncnt(period).is_some() {
        "g3203"
    } else {
        "g3204"
    }
}

#[derive(Debug)]
struct RunBudget {
    remaining: i64,
    used: i64,
    limited: bool,
}

impl RunBudget {
    fn new(max_calls: u32) -> Self {
        Self {
            remaining: max_calls as i64,
            used: 0,
            limited: call_guard_enabled(max_calls),
        }
    }
    fn exhausted(&self) -> bool {
        self.limited && self.remaining <= 0
    }
    /// **게이트를 실제로 지난 호출 수**를 차감한다(레그 계량기
    /// [`OverseasWalkGuard::calls`] 값). 성공/실패와 무관하게 반드시 불려야 한다 —
    /// 종전에는 `fetch_*` 가 Err 를 내면 `?` 가 먼저 반환해 차감이 통째로 생략됐고,
    /// 레그 페이지 상한이 상수(400/800)에서 `min(5000, 남은 예산)` 으로 열린 뒤로는
    /// 한 레그가 런 예산 전액을 태워도 `remaining` 이 그대로 남아 `max_calls` 가
    /// 런의 상한 노릇을 못 했다.
    ///
    /// 차감 단위가 `OverseasChartFetch::pages` 가 아니라 계량기인 이유: throttle
    /// 재시도와 0행 페이지도 중앙 발신 경계를 지나지만 `pages` 에는 안 잡힌다.
    fn spend_calls(&mut self, calls: u32) {
        self.used += calls as i64;
        if self.limited {
            self.remaining -= calls as i64;
        }
    }
    /// 기존 1.1초 TR 간격으로 환산한 명목 직렬 전송시간. 중앙 lane이 상위 요청에
    /// 양보하므로 사용자 지연이나 국장 지연으로 해석하면 안 된다.
    fn nominal_send_seconds(&self) -> f64 {
        self.used.max(0) as f64 * 1.1
    }

    fn page_limit(&self, hard_cap: u32) -> u32 {
        if self.limited {
            hard_cap.min(self.remaining.max(1) as u32)
        } else {
            hard_cap
        }
    }

    fn walk_call_limit(&self) -> Option<u32> {
        self.limited.then_some(self.remaining.max(0) as u32)
    }
}

// ---------------------------------------------------------------------------
// LS 페치
// ---------------------------------------------------------------------------

/// walk 이 벽시계 상한 **직전에** 시작해 버린 마지막 페이지 하나가 최악의 경우
/// 얼마나 걸리는가 — 안쪽 상한과 바깥 타임아웃 사이에 반드시 남겨 둬야 할 여유다.
///
/// 산술(전부 코드에 있는 값이다):
/// - HTTP 자체 상한 15초(`state.rs` reqwest `.timeout(15s)`)
/// - 게이트 대기 `LS_PACE_INTERVAL` 1.1초 × 동시 크롤 수
/// - throttle 재시도 최대 8회(`ls_rest::OVERSEAS_CHART_MAX_THROTTLE_RETRIES`)와
///   그 사이 백오프 sleep 0.5·1.0·…·3.5초 = 14초
///
/// → 8 × (15 + 1.1) + 14 ≈ 143초. 넉넉히 180초로 잡는다.
pub(crate) const LEG_LAST_PAGE_WORST_CASE: std::time::Duration =
    std::time::Duration::from_secs(180);

/// 한 레그의 **벽시계 예산 두 개** — `(walk 이 스스로 멈출 시각, 바깥 타임아웃)`.
///
/// # 왜 두 개인가 (이번 라운드의 blocker)
/// 종전에는 바깥 타임아웃([`FETCH_TIMEOUT_RANGED`] 300초) 하나뿐이었고 그것이
/// **walk 전체**를 감쌌다. 게이트가 계정 전역 1.1초 직렬(`LS_PACE_INTERVAL`)이라
/// 300초 = 약 272페이지가 물리적 천장인데, 이번 라운드가 레그 페이지 상한을
/// `min(5000, 남은 예산)` 으로 열어 그 천장을 넘길 수 있게 됐다. 넘기는 순간
/// `timed_fetch` 가 future 를 **취소**하므로
///   (a) 받은 봉이 통째로 버려지고(merge_write 미실행 → 스토어 0행),
///   (b) `budget.spend` 를 건너뛰어 예산이 안 줄고,
///   (c) 재개 커서도 안 움직여
/// 다음 런이 같은 300초를 다시 태운다 — 국장 크롤이 그만큼 굶는데 진전은 영원히 0.
///
/// 그래서 **walk 안쪽**에 먼저 걸리는 상한([`OverseasWalkGuard::deadline`])을 두고,
/// 바깥 타임아웃은 "한 페이지가 통째로 먹통"일 때만 걸리는 최후 방어선으로 남긴다.
/// 안쪽이 걸리면 받은 봉을 그대로 반환하므로 스토어가 채워지고 커서가 전진한다.
///
/// # 값의 근거 (우리가 고른 깊이가 아니라, 코드 자신의 실측 비용에서 나온 값)
/// - 분봉: [`expected_pages`] 시드 250p, LS 보관 상한 7개월이면 약 368p.
///   368p × 1.1초 = 405초라 300초로는 **정상 성공 경로가 이미 타임아웃**이었다.
///   국장 일봉 업데이터와 게이트를 나눠 쓰면 페이지당 실효 2.2초까지 가므로,
///   walk 상한 1,500초(≒ 경합 없을 때 1,363p / 2배 경합에서 681p)에 바깥은
///   [`FETCH_TIMEOUT_DEEP`] 1,800초를 쓴다. `backfill_util` 상수 주석이 DEEP 을
///   "백필의 full walk 용"이라고 이미 규정해 두었다 — 분봉 레그가 정확히 그것이다.
/// - 일봉 계열: 실측 필요량이 D 8p / W 2p / M·Y 1p 라 바깥은 종전대로 300초면
///   충분하다(안쪽은 120초 ≒ 109p 로 다섯 배 이상 여유).
///
/// # 안쪽 상한은 **바깥에서 빼서** 만든다 — 관계를 구조로 못박기 위해서다
/// 안쪽 상한은 **페이지 사이**에서만 검사되므로, 상한 직전에 시작한 마지막 페이지
/// 하나가 끝날 시간이 바깥 타임아웃 안에 남아 있어야 한다. 그렇지 않으면 결국
/// future 가 취소돼 부분 결과가 또 날아간다 — 고치려던 바로 그 사고다. 두 값을
/// 따로 적으면 한쪽만 바뀌는 순간 그 조합이 되살아나므로,
/// `안쪽 = 바깥 − `[`LEG_LAST_PAGE_WORST_CASE`] 로 **파생**시킨다.
///
/// 어느 쪽이든 상한에 걸리면 그것은 **완료가 아니라 미완**이고, `resume_edate` 로
/// 다음 런이 이어받는다.
pub(crate) fn backfill_leg_budget(period: &str) -> (std::time::Duration, std::time::Duration) {
    let hard = if crate::candle_store::minute_ncnt(period).is_some() {
        FETCH_TIMEOUT_DEEP
    } else {
        FETCH_TIMEOUT_RANGED
    };
    (hard.saturating_sub(LEG_LAST_PAGE_WORST_CASE), hard)
}

/// 레그 하나가 실제로 게이트를 몇 번 지났는지 세는 계량기 + 벽시계 상한.
/// **future 가 취소되거나 Err 로 끝나도 값이 남는다** — 그래야 호출부가 예산을
/// 반드시 차감할 수 있다.
fn leg_guard(
    period: &str,
    max_calls: Option<u32>,
) -> (OverseasWalkGuard, Arc<std::sync::atomic::AtomicU32>) {
    let (walk, _) = backfill_leg_budget(period);
    let meter = Arc::new(std::sync::atomic::AtomicU32::new(0));
    (
        OverseasWalkGuard {
            deadline: Some(std::time::Instant::now() + walk),
            calls: Some(meter.clone()),
            max_calls,
        },
        meter,
    )
}

/// 예산/벽시계 guard가 첫 정상 페이지 전에 walk를 자른 빈 결과는 자료 없음이 아니다.
/// 이를 그대로 넘기면 딥닝은 `Bottomed`로 영구 잠그고, 증분은 성공 0행으로 커서를
/// 전진시킨다. 공식 `NoData`는 `end_signal`이 있어 `truncated=false`이므로 보존된다.
fn require_walk_progress(fetch: OverseasChartFetch, what: &str) -> Result<OverseasChartFetch> {
    anyhow::ensure!(
        !(fetch.truncated && fetch.candles.is_empty()),
        "{what}: 실제 호출 상한/벽시계가 첫 정상 페이지 전에 끝남 — 다음 런 재시도"
    );
    Ok(fetch)
}

struct DailyFetchRequest<'a> {
    sym: &'a UsSymbol,
    period: &'a str,
    sdate: &'a str,
    edate: &'a str,
    bucket_id: &'a str,
    exact_target: &'a str,
    max_pages: u32,
    guard: Option<&'a OverseasWalkGuard>,
    max_physical_attempts: Option<u8>,
    weekend_now: Option<i64>,
}

async fn fetch_daily(
    state: &EngineState,
    request: DailyFetchRequest<'_>,
) -> Result<(
    OverseasChartFetch,
    Option<crate::weekend_period_queue::PeriodAdmission>,
)> {
    crate::ls_coordinator::us_equity_period_scope(async {
        let DailyFetchRequest {
            sym,
            period,
            sdate,
            edate,
            bucket_id,
            exact_target,
            max_pages,
            guard,
            max_physical_attempts,
            weekend_now,
        } = request;
        let Some(ls) = state.ls_auth.as_ref() else {
            anyhow::bail!("LS 자격증명 없음 — 미장 일봉 적재 불가");
        };
        let capability = ls.weekend_transport_capability().await;
        let physical_ts = NaiveDate::parse_from_str(exact_target, "%Y%m%d")
            .or_else(|_| NaiveDate::parse_from_str(exact_target, "%Y-%m-%d"))
            .ok()
            .and_then(|date| date.and_hms_opt(0, 0, 0))
            .map(|instant| instant.and_utc().timestamp());
        let admission = crate::weekend_period_queue::admit_confirmed_period_at(
            &state.data_root,
            "us",
            &sym.exchange,
            &sym.symbol,
            period,
            bucket_id,
            exact_target,
            physical_ts,
            &format!("America/New_York:{sdate}:{edate}"),
            &format!("{}:{}:{}", sym.exchange, sym.exchcd, sym.active),
            sdate,
            edate,
            capability,
            weekend_now.unwrap_or_else(|| Utc::now().timestamp()),
        )?;
        let (_, limit) = backfill_leg_budget(period);
        let label = format!("ls g3204 {}{}/{period}", sym.exchcd, sym.symbol);
        let fetched = match admission.as_ref() {
            Some(admission) if max_physical_attempts.is_some() => {
                timed_fetch(
                    limit,
                    &label,
                    ls.fetch_overseas_daily_chart_windowed_capped(
                        &sym.exchcd,
                        &sym.symbol,
                        period,
                        sdate,
                        edate,
                        max_pages,
                        guard,
                        admission.transport_window(),
                        max_physical_attempts.unwrap(),
                    ),
                )
                .await
            }
            Some(admission) => {
                timed_fetch(
                    limit,
                    &label,
                    ls.fetch_overseas_daily_chart_windowed(
                        &sym.exchcd,
                        &sym.symbol,
                        period,
                        sdate,
                        edate,
                        max_pages,
                        guard,
                        admission.transport_window(),
                    ),
                )
                .await
            }
            None if max_physical_attempts.is_some() => {
                timed_fetch(
                    limit,
                    &label,
                    ls.fetch_overseas_daily_chart_capped(
                        &sym.exchcd,
                        &sym.symbol,
                        period,
                        sdate,
                        edate,
                        max_pages,
                        guard,
                        max_physical_attempts.unwrap(),
                    ),
                )
                .await
            }
            None => {
                timed_fetch(
                    limit,
                    &label,
                    ls.fetch_overseas_daily_chart(
                        &sym.exchcd,
                        &sym.symbol,
                        period,
                        sdate,
                        edate,
                        max_pages,
                        guard,
                    ),
                )
                .await
            }
        };
        let fetched = match fetched {
            Ok(value) => value,
            Err(error) => {
                if let Some(admission) = &admission {
                    let _ = admission.retry(Utc::now().timestamp(), "provider_fetch_failed");
                }
                return Err(error).with_context(|| format!("ls g3204 {}/{period}", sym.symbol));
            }
        };
        update_metrics::pages(fetched.pages);
        let fetched = require_walk_progress(fetched, &format!("ls g3204 {}/{period}", sym.symbol))?;
        Ok((fetched, admission))
    })
    .await
}

async fn fetch_minute(
    state: &EngineState,
    sym: &UsSymbol,
    ncnt: u32,
    sdate: &str,
    edate: &str,
    stop_before_local_date: Option<&str>,
    stop_before_start_ts: Option<i64>,
    resume: Option<&(String, String)>,
    max_pages: u32,
    guard: &OverseasWalkGuard,
) -> Result<OverseasChartFetch> {
    if shutdown_gate::paused(&state.data_root) {
        return Err(collection_gate::CollectorsPaused.into());
    }
    if !minute_leg_admitted(&state.data_root, &sym.symbol, &format!("{ncnt}m")) {
        return Err(MinuteCollectionUnavailable.into());
    }
    let Some(ls) = state.ls_auth.as_ref() else {
        anyhow::bail!("LS 자격증명 없음 — 미장 분봉 적재 불가");
    };
    // `sdate == edate` 는 절대 만들지 않는다: LS 는 그 축약형을 "하한 없음"으로 읽고
    // 최신부터 통째로 준다(국장 실측 근거 series_fetch::bucket_start_yyyymmdd 주석).
    anyhow::ensure!(sdate != edate, "sdate == edate 는 LS 에서 '하한 없음'이다");
    let (_, limit) = backfill_leg_budget(&format!("{ncnt}m"));
    let fetched = timed_fetch(
        limit,
        &format!("ls g3203 {}{}/{ncnt}m", sym.exchcd, sym.symbol),
        ls.walk_overseas_minute(
            &sym.exchcd,
            &sym.symbol,
            ncnt,
            sdate,
            edate,
            max_pages,
            stop_before_local_date,
            stop_before_start_ts,
            Some(guard),
            Some(&state.data_root),
            resume,
        ),
    )
    .await
    .with_context(|| format!("ls g3203 {}/{ncnt}m", sym.symbol))?;
    update_metrics::pages(fetched.pages);
    if fetched.collection_interrupted && fetched.pages == 0 {
        return Err(MinuteCollectionUnavailable.into());
    }
    require_walk_progress(fetched, &format!("ls g3203 {}/{ncnt}m", sym.symbol))
}

// ---------------------------------------------------------------------------
// 종료 사유 — "왜 멈췄나"를 자동 판정 가능한 형태로
// ---------------------------------------------------------------------------

/// 백필 한 레그가 멈춘 **이유의 종류**. 완료(`complete()`)를 결정하는 유일한 근거다.
///
/// 종전에는 `truncated: BTreeMap<String, String>` 의 값이 사람이 읽는 문장 하나뿐이라
/// 자동 판정이 불가능했다 — "예산이 끊었다"와 "규약이 바뀌었다"와 "브로커가 잠시
/// 죽었다"가 전부 같은 모양이었다.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StopKind {
    /// LS 가 명세 필드/커서로 "더 없다"고 답했다 — **완료**.
    /// 미장에서는 이것이 정상적인 완료 형태다(LS 보관 바닥 2011-01-03).
    SourceExhausted,
    /// 요청 하한(일봉 1985-01-01 / 분봉 2007-01-01)까지 받았다 — **완료**.
    FloorReached,
    /// 이번 런 예산이 끊었다 — 미완. `resume_edate` 부터 다음 런이 이어받는다.
    BudgetClamped,
    /// 폭주 방지 상한([`CHART_RUNAWAY_PAGE_CAP`])에 걸렸다 — 미완이자
    /// **응답 규약이 또 바뀌었다는 경보**. 정상 운영에서는 0건이어야 한다.
    RunawayCap,
    /// throttle 재시도 소진(HTTP 500/네트워크). 미완, **끝이 아니다**
    /// ([`crate::ls_rest::OverseasThrottleExhausted`] 문서의 실측 근거 참조).
    TransientExhausted,
    /// 구 체크포인트(문장 하나)에서 마이그레이션한 값. 완료가 아니므로 다시 받는다.
    Legacy,
}

/// 백필 한 레그가 멈춘 이유 + 그 근거. 체크포인트와 status 응답에 그대로 실린다.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StopReason {
    pub kind: StopKind,
    /// 이 레그가 실제로 받은 데이터 페이지 수(= LS 콜 수).
    pub pages: u32,
    /// LS 가 끝을 알린 방식. `SourceExhausted` 에서만 채워진다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<EndSignal>,
    /// 이 키가 닿은 가장 오래된 현지 날짜 — **"얼마나 깊은가"의 답**이다.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub oldest: String,
    /// `FloorReached` 에서 어느 하한이었나(일봉 1985 / 분봉 2007 을 섞지 않기 위해).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub floor: String,
    /// 다음 런이 이어받을 `edate`. 미완 사유에서만 채워진다.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub resume_edate: String,
    /// `TransientExhausted` 의 재시도 횟수.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub retries: u32,
    /// 사람이 읽는 한 줄(로그/화면). **판정은 이 문장이 아니라 `kind` 로 한다.**
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

impl StopReason {
    /// 이 사유로 멈춘 레그를 **완료로 기록해도 되는가.**
    ///
    /// `covers_since` 의 두 번째 근거가 완료 키이므로, 여기서 참을 잘못 돌려주면
    /// 그 함수가 **없는 커버리지를 참으로 보증**한다. 참이 되는 경우는 둘뿐이다:
    /// LS 가 끝났다고 답했거나(`SourceExhausted`), 우리가 정한 바닥에 닿았거나
    /// (`FloorReached`). 예산·상한·일시 장애는 전부 미완이다.
    pub fn complete(&self) -> bool {
        matches!(
            self.kind,
            StopKind::SourceExhausted | StopKind::FloorReached
        )
    }

    fn short(&self) -> String {
        if self.note.is_empty() {
            format!("{:?}({}p)", self.kind, self.pages)
        } else {
            self.note.clone()
        }
    }
}

/// 완료 기록. **집합이 아니라 근거다.**
///
/// [`covers_since`] 는 "백필 체크포인트가 이 키를 완료로 기록했다"를 커버리지의
/// 근거로 쓴다. 근거를 검증할 수 없으면 그 보증은 근거 없는 주장이다 — 그래서
/// 어떤 신호로 끝났고 어디까지 팠는지를 함께 남긴다. 판정 인덱스는 여전히
/// `UsProgress::completed`(집합)이고 이 맵은 그 이유를 설명한다.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CompletionRecord {
    pub at: String,
    pub stop: StopReason,
    /// 완료 시점 스토어의 가장 오래된 현지 날짜.
    pub oldest: String,
    pub rows: usize,
}

/// 구 체크포인트 호환 — `truncated` 의 값이 문장(String)이던 시절 파일을 읽는다.
///
/// 이 어댑터가 없으면 타입이 바뀐 순간 `serde_json::from_str` 이 통째로 실패하고
/// [`crate::backfill_util::load_progress_json`] 이 `Default` 를 돌려준다 —
/// **`completed` 집합까지 조용히 날아간다.** 실제 파일에 43건이 그 모양으로 있다.
#[derive(Deserialize)]
#[serde(untagged)]
enum StopReasonWire {
    Structured(StopReason),
    Legacy(String),
}

fn de_stop_reasons<'de, D>(d: D) -> Result<BTreeMap<String, StopReason>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw: BTreeMap<String, StopReasonWire> = BTreeMap::deserialize(d)?;
    Ok(raw
        .into_iter()
        .map(|(k, v)| {
            let sr = match v {
                StopReasonWire::Structured(s) => s,
                StopReasonWire::Legacy(note) => StopReason {
                    kind: StopKind::Legacy,
                    pages: 0,
                    signal: None,
                    oldest: String::new(),
                    floor: String::new(),
                    resume_edate: String::new(),
                    retries: 0,
                    note,
                },
            };
            (k, sr)
        })
        .collect())
}

// ---------------------------------------------------------------------------
// 진행 체크포인트
// ---------------------------------------------------------------------------

/// 미장 전용 체크포인트. 국장 `_progress.json` 과 **파일을 분리**해 키가 섞이지
/// 않게 한다(국장 키는 `venue:code:period`, 여기는 `us:SYMBOL:period` 로 모양은
/// 같지만 total/done 카운트의 의미가 다르다).
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct UsProgress {
    pub running: bool,
    pub mode: String,
    pub total: usize,
    pub done: usize,
    pub errors: usize,
    pub current: String,
    pub periods: Vec<String>,
    pub symbols: usize,
    /// N14-C immutable membership for every 1m entrypoint. `None` alone means
    /// a legacy active-only campaign; an explicit missing/mismatched ref blocks.
    #[serde(default)]
    pub minute_cohort_manifest_ref: Option<String>,
    /// 하위 호환 상태 필드. 현재 의미는 이 런의 runaway 호출 가드 잔여량이다.
    pub budget_left: i64,
    pub budget_max: u32,
    pub started_at: String,
    pub updated_at: String,
    pub finished_at: Option<String>,
    /// `us:SYMBOL:period` — 백필 재개용 **완료 인덱스**. [`covers_since`] 가 이
    /// 집합을 커버리지 근거로 쓴다. 근거 자체는 아래 `completions` 에 있다.
    // 큰 완료 원장은 별도 snapshot+journal에 저장한다. 역직렬화는 구 단일 파일
    // 마이그레이션을 위해 계속 허용하되 compact 상태 파일에는 다시 싣지 않는다.
    #[serde(default, skip_serializing)]
    pub completed: HashSet<String>,
    /// 완료 키 → **왜 완료인지**([`CompletionRecord`]). `completed` 와 짝이다.
    #[serde(default, skip_serializing)]
    pub completions: BTreeMap<String, CompletionRecord>,
    /// **미완인 채로 끝난** 백필 키(`us:SYMBOL:period`) → 구조화된 사유. 완료로
    /// 찍지 않았으므로 다음 런이 자동으로 다시 받는다. 상태 API 가 이 목록을
    /// 그대로 노출한다 — "errors=0 인데 얕다"가 조용히 성립하지 않게 하는 것이
    /// 이 필드의 존재 이유다.
    #[serde(default, deserialize_with = "de_stop_reasons")]
    pub truncated: BTreeMap<String, StopReason>,
    /// 미완 키 → 다음 런이 이어받을 `edate`(YYYYMMDD). **"예산 소진 = 재개"의 실체다.**
    ///
    /// 이 필드가 없으면 매 런이 `sdate=1985 / edate=today` 로 처음부터 다시 긁어
    /// 예산이 끊길 때마다 같은 앞부분을 재구매한다 — 규약의 절반만 지킨 상태다.
    #[serde(default)]
    pub resume_edate: BTreeMap<String, String>,
    /// Last attempted minute leg, persisted independently of completion.
    #[serde(default)]
    minute_cursor: String,
    /// 주기별 실제 페이지 비용 p90 — [`expected_pages`] 가 쓰는 **실측 표본**.
    /// 상수로 박은 "자연 상한" 대신 이 값이 예산 계획을 세운다.
    #[serde(default)]
    pub page_cost_p90: BTreeMap<String, u32>,
    /// p90 계산용 원표본(주기별, 최근 [`PAGE_COST_SAMPLES`]개). 완료된 레그만 센다.
    #[serde(default)]
    pub page_cost_samples: BTreeMap<String, Vec<u32>>,
    /// 관측된 **소스 바닥**(`period -> 가장 오래된 날짜`). LS 보관이 늘면 여기가
    /// 먼저 움직인다 — 우리 하한이 아니라 브로커가 실제로 준 깊이다.
    #[serde(default)]
    pub source_bottom: BTreeMap<String, String>,
    /// 이번 런이 왜 끝났나: `finished` / `runaway_guard` / `deferred_key:{key}`.
    #[serde(default)]
    pub stopped_because: String,
    /// BT #161: newest startup failure reason visible through the status API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// 폭주 방어선에 걸린 키 — **비어 있어야 정상**이다. 하나라도 있으면
    /// 응답 규약이 바뀌었다는 경보다.
    #[serde(default)]
    pub runaway_hits: BTreeMap<String, StopReason>,
    /// 키별 연속 `TransientExhausted` 런 수. [`TRANSIENT_STREAK_ALARM`] 이상이면
    /// status 가 경보를 올린다 — **끝으로 승격시키지는 않는다**(자료 없음은
    /// 200+0행으로 오므로 "N회 연속이면 끝"이라는 규칙은 존재하지 않는 케이스를
    /// 위해 진짜 장애를 완료로 바꿔 놓는 위험만 남는다).
    #[serde(default)]
    pub transient_streak: BTreeMap<String, u32>,
    /// 종목별 1m 스토어의 가장 오래된 현지 날짜(YYYYMMDD) — 딥닝 커서.
    #[serde(default)]
    pub minute_oldest: BTreeMap<String, String>,
    /// **딥닝이 히스토리 바닥에 닿은** `SYMBOL:period`. LS 가 그 구간에 자료 없음
    /// (IGW40011 또는 0행)으로 답한 것이므로 그 종목만 대상에서 뺀다 —
    /// 유니버스 전체를 멈추지 않는다.
    #[serde(default)]
    pub deepen_bottomed: BTreeMap<String, String>,
    /// **직전 딥닝 페치가 페이지 상한에 잘린** `SYMBOL:period`. 잘리면 가장 오래된
    /// 수신 봉이 하루 중간에 떨어지므로, 다음 런은 커서를 하루 물리지 않고 **같은
    /// 날짜를 다시** 요청해 그 날 앞부분을 메운다(그러지 않으면 그 구간이 영구히
    /// 빠진 채 앞뒤가 이어 붙는다).
    #[serde(default)]
    pub deepen_partial_day: HashSet<String>,
    #[serde(default)]
    pub deepen_cursor: String,
    /// g3203 이 과거 edate 를 무시한 것으로 **관측된** `SYMBOL:period` 와 그 근거.
    /// 킬 스위치는 서로 다른 종목 2개 이상에서 재현됐을 때만 선다.
    #[serde(default)]
    pub deepen_edate_ignored: BTreeMap<String, String>,
    /// **미검증 항목의 실측 결과**: g3203 이 과거 `edate` 를 존중하는가.
    ///
    /// 국장 `t8452` 는 구체적 edate 를 주면 에러라 `edate="99999999"` 고정이다
    /// (candle_store.rs 주석). 미장 g3203 은 확인된 바 없어서, 딥닝이 처음 과거
    /// edate 를 보낼 때 **응답으로 판정**해 여기에 기록한다. `Some(false)` 면
    /// 딥닝을 더 돌리지 않는다 — 같은 최신 구간을 무한 재페치해 국장 예산만
    /// 먹는 형태가 되기 때문이다.
    #[serde(default)]
    pub deepen_past_edate_supported: Option<bool>,
    /// 위 판정의 근거 문장(응답/로그에 그대로 노출).
    #[serde(default)]
    pub deepen_note: String,
}

/// 주기별로 보관하는 페이지 비용 표본 수. p90 이 최근 관측을 따라가되 한 번의
/// 이상치가 예산 계획을 영구히 왜곡하지 않을 만큼만 짧게 잡는다.
const PAGE_COST_SAMPLES: usize = 64;

/// 같은 키가 몇 런 연속 `TransientExhausted` 면 경보인가.
const TRANSIENT_STREAK_ALARM: u32 = 5;

/// 완료 근거 저널이 이 크기를 넘으면 현행 원장으로 snapshot을 다시 만들고 저널을
/// 비운다. 4MiB면 CompletionRecord 약 1만 건이라, 정상 25종 분봉 딥닝에서는 매우
/// 드물게만 큰 파일을 쓴다.
const COMPLETION_JOURNAL_COMPACT_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Default, Serialize, Deserialize)]
struct CompletionSnapshot {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    completed: HashSet<String>,
    #[serde(default)]
    completions: BTreeMap<String, CompletionRecord>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum CompletionJournalEvent {
    Upsert {
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        record: Option<CompletionRecord>,
    },
    RemovePeriods {
        periods: Vec<String>,
    },
    /// BT-C3-F1: 목록→전체 전환으로 다시 받을 종목의 완료 키.
    RemoveKeys {
        keys: Vec<String>,
    },
}

impl UsProgress {
    /// 완료된 레그의 실제 페이지 비용을 표본에 넣고 p90 을 갱신한다.
    ///
    /// **완료된 레그만 센다** — 예산에 잘린 레그의 페이지 수는 그 키의 비용이
    /// 아니라 남은 예산일 뿐이라, 섞으면 p90 이 예산을 따라 요동친다.
    pub(crate) fn observe_page_cost(&mut self, period: &str, pages: u32) {
        let s = self
            .page_cost_samples
            .entry(period.to_string())
            .or_default();
        s.push(pages.max(1));
        if s.len() > PAGE_COST_SAMPLES {
            let drop = s.len() - PAGE_COST_SAMPLES;
            s.drain(0..drop);
        }
        let mut sorted = s.clone();
        sorted.sort_unstable();
        // p90: 정렬 표본의 90퍼센타일(올림 인덱스). 표본 1개면 그 값 그대로다.
        let idx = ((sorted.len() as f64 * 0.9).ceil() as usize).saturating_sub(1);
        let p90 = sorted.get(idx).copied().unwrap_or(1).max(1);
        self.page_cost_p90.insert(period.to_string(), p90);
    }

    /// 관측된 소스 바닥을 더 깊은 쪽으로만 민다.
    pub(crate) fn observe_source_bottom(&mut self, period: &str, oldest: &str) {
        if oldest.is_empty() {
            return;
        }
        let e = self
            .source_bottom
            .entry(period.to_string())
            .or_insert_with(|| oldest.to_string());
        if oldest < e.as_str() {
            *e = oldest.to_string();
        }
    }
}

/// 이 (심볼, 주기) 가 **대체로 몇 페이지면 끝나는가** — 종료 조건이 아니라
/// [`should_defer_backfill_key`] 가 쓰는 **예산 계획용 추정치**다.
///
/// 상수로 박지 않는다. 완료된 키가 실제로 쓴 페이지 수를 체크포인트에 누적해
/// (`UsProgress::page_cost_p90`) 그 값을 쓰고, 표본이 없을 때만 아래 시드값을
/// 쓴다 — 그래야 "우리가 고른 숫자"가 아니라 실측이 예산을 계획한다.
///
/// 추정이 틀려서 시작해 버려도 손해가 없다: 예산에 끊긴 레그는
/// [`StopKind::BudgetClamped`] 로 남고 `resume_edate` 부터 다음 런이 이어받는다.
pub(crate) fn expected_pages(progress: &UsProgress, period: &str) -> u32 {
    if let Some(p90) = progress.page_cost_p90.get(period) {
        return (*p90).max(1);
    }
    // 시드값 근거(2026-08-09 실측): LS 해외 일봉 바닥 2011-01-03, 페이지당 500행.
    // D 15.6년 = 3,922행 = 8p, W 821행 = 2p, M 188행 = 1p, Y 16행 = 1p.
    match period {
        "D" => 10,
        "W" => 3,
        "M" | "Y" => 1,
        // 분봉: LS 해외 보관 3~7개월(실측 2026-05 있음 / 2026-01 없음) ≈ 100 거래일,
        // 유동성 상위 종목 1분봉 약 1,250봉/거래일 = 2.5p/거래일 → 250p.
        _ => 250,
    }
}

fn apply_completion_event(snapshot: &mut CompletionSnapshot, event: CompletionJournalEvent) {
    match event {
        CompletionJournalEvent::Upsert { key, record } => {
            snapshot.completed.insert(key.clone());
            if let Some(record) = record {
                snapshot.completions.insert(key, record);
            }
        }
        CompletionJournalEvent::RemovePeriods { periods } => {
            let touched = |key: &String| {
                periods
                    .iter()
                    .any(|period| key.ends_with(&format!(":{period}")))
            };
            snapshot.completed.retain(|key| !touched(key));
            snapshot.completions.retain(|key, _| !touched(key));
        }
        CompletionJournalEvent::RemoveKeys { keys } => {
            for key in keys {
                snapshot.completed.remove(&key);
                snapshot.completions.remove(&key);
            }
        }
    }
}

fn read_completion_snapshot(path: &Path) -> Result<CompletionSnapshot> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("read completion snapshot {}", path.display()))?;
    let snapshot: CompletionSnapshot = serde_json::from_str(&text)
        .with_context(|| format!("parse completion snapshot {}", path.display()))?;
    if snapshot.schema_version != 1 {
        anyhow::bail!(
            "unsupported completion snapshot schema {} in {}",
            snapshot.schema_version,
            path.display()
        );
    }
    Ok(snapshot)
}

fn replay_completion_journal(path: &Path, snapshot: &mut CompletionSnapshot) -> Result<()> {
    let Ok(bytes) = std::fs::read(path) else {
        return Ok(());
    };
    let mut offset = 0usize;
    for raw in bytes.split_inclusive(|byte| *byte == b'\n') {
        // append 도중 프로세스가 죽은 마지막 조각은 적용하지 않는다. 다음 append가
        // 시작되기 전에 `repair_completion_journal_tail`이 이 조각을 자른다.
        if !raw.ends_with(b"\n") {
            tracing::warn!(
                "us completion journal: 불완전한 마지막 {}바이트를 무시한다 ({})",
                raw.len(),
                path.display()
            );
            break;
        }
        let line = std::str::from_utf8(&raw[..raw.len() - 1])
            .with_context(|| format!("journal utf8 at byte {offset}"))?;
        if !line.trim().is_empty() {
            let event: CompletionJournalEvent = serde_json::from_str(line)
                .with_context(|| format!("journal parse at byte {offset}"))?;
            apply_completion_event(snapshot, event);
        }
        offset += raw.len();
    }
    Ok(())
}

fn repair_completion_journal_tail(path: &Path) -> Result<()> {
    let Ok(bytes) = std::fs::read(path) else {
        return Ok(());
    };
    if bytes.is_empty() || bytes.ends_with(b"\n") {
        return Ok(());
    }
    let keep = bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |index| index + 1);
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .with_context(|| format!("open journal tail repair {}", path.display()))?;
    file.set_len(keep as u64)
        .with_context(|| format!("truncate journal tail {}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("sync journal tail {}", path.display()))?;
    tracing::warn!(
        "us completion journal: 중단된 마지막 {}바이트를 잘랐다 ({})",
        bytes.len() - keep,
        path.display()
    );
    Ok(())
}

fn write_completion_snapshot_unlocked(data_root: &str, progress: &UsProgress) -> Result<()> {
    let mut progress = progress.clone();
    scrub_retired_progress(data_root, &mut progress)?;
    let snapshot = CompletionSnapshot {
        schema_version: 1,
        completed: progress.completed.clone(),
        completions: progress.completions.clone(),
    };
    let text = serde_json::to_string(&snapshot).context("serialize completion snapshot")?;
    let primary = completion_snapshot_path(data_root);
    let backup = completion_snapshot_backup_path(data_root);
    // 새 snapshot을 쓰기 전에 직전 정상본을 백업한다. 최초 마이그레이션이면 같은
    // 내용을 두 곳에 써 구 15MB 파일을 compact한 뒤에도 복구 근거가 남는다.
    let backup_text = std::fs::read_to_string(&primary).unwrap_or_else(|_| text.clone());
    crate::backfill_util::write_atomic(&backup, &backup_text)?;
    crate::backfill_util::write_atomic(&primary, &text)?;
    // snapshot 교체가 성공한 뒤에만 저널을 비운다. 그 사이 죽으면 옛 이벤트가
    // 한 번 더 replay될 뿐이고 upsert/remove는 멱등이라 데이터가 사라지지 않는다.
    crate::backfill_util::write_atomic(&completion_journal_path(data_root), "")?;
    Ok(())
}

fn append_completion_event(data_root: &str, event: &CompletionJournalEvent) -> Result<()> {
    crate::candle_trash::checkpoint_scope(|| {
    use std::io::Write;
    let _guard = COMPLETION_LEDGER_IO.lock().unwrap();
    let path = completion_journal_path(data_root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create completion journal dir {}", parent.display()))?;
    }
    repair_completion_journal_tail(&path)?;
    let mut line = serde_json::to_vec(event).context("serialize completion journal event")?;
    line.push(b'\n');
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("append completion journal {}", path.display()))?;
    file.write_all(&line)
        .with_context(|| format!("write completion journal {}", path.display()))?;
    file.sync_data()
        .with_context(|| format!("sync completion journal {}", path.display()))?;
    Ok(())
    })
}

fn maybe_compact_completion_ledger(data_root: &str, progress: &UsProgress) {
    crate::candle_trash::checkpoint_scope(|| {
    let path = completion_journal_path(data_root);
    if std::fs::metadata(&path)
        .map(|meta| meta.len() < COMPLETION_JOURNAL_COMPACT_BYTES)
        .unwrap_or(true)
    {
        return;
    }
    let _guard = COMPLETION_LEDGER_IO.lock().unwrap();
    if let Err(err) = write_completion_snapshot_unlocked(data_root, progress) {
        // 저널은 그대로 남아 있으므로 다음 로드에서도 완료 근거는 보존된다.
        tracing::error!("us completion journal compaction failed: {err}");
    }
    })
}

fn load_progress(data_root: &str) -> UsProgress {
    load_progress_checked(data_root).0
}

/// The flag is true when the split migration was skipped only because admission
/// was transiently busy (parser contention); such a result must not be cached.
fn load_progress_checked(data_root: &str) -> (UsProgress, bool) {
    crate::candle_trash::checkpoint_scope(|| {
    // Admission precedes the completion mutex and stays alive through migration.
    // A status read still returns legacy facts when the store is read-only.
    let admission = crate::series_ledger_store::runtime_write(data_root);
    let admission_busy = matches!(&admission, Err(error)
        if error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy);
    let migration_permit = admission.ok();
    let mut progress: UsProgress =
        crate::backfill_util::load_progress_json(&progress_path(data_root));
    let legacy_completed = std::mem::take(&mut progress.completed);
    let legacy_completions = std::mem::take(&mut progress.completions);
    let _guard = COMPLETION_LEDGER_IO.lock().unwrap();
    let primary = completion_snapshot_path(data_root);
    let backup = completion_snapshot_backup_path(data_root);
    let mut migrated = false;
    let mut snapshot = if primary.exists() {
        match read_completion_snapshot(&primary).or_else(|primary_error| {
            tracing::error!(
                "us completion snapshot primary invalid: {primary_error}; backup을 시도한다"
            );
            read_completion_snapshot(&backup)
        }) {
            Ok(snapshot) => snapshot,
            Err(error) if !legacy_completed.is_empty() || !legacy_completions.is_empty() => {
                tracing::error!(
                    "us completion snapshot/backup invalid: {error}; 구 단일 체크포인트로 복구한다"
                );
                CompletionSnapshot {
                    schema_version: 1,
                    completed: legacy_completed,
                    completions: legacy_completions,
                }
            }
            Err(error) => {
                tracing::error!(
                    "us completion snapshot/backup invalid and no legacy ledger: {error}"
                );
                CompletionSnapshot {
                    schema_version: 1,
                    ..Default::default()
                }
            }
        }
    } else {
        migrated = true;
        CompletionSnapshot {
            schema_version: 1,
            completed: legacy_completed,
            completions: legacy_completions,
        }
    };
    if let Err(error) =
        replay_completion_journal(&completion_journal_path(data_root), &mut snapshot)
    {
        tracing::error!("us completion journal replay failed: {error}");
    }
    progress.completed = snapshot.completed;
    progress.completions = snapshot.completions;
    if migrated && migration_permit.is_some() {
        if let Err(error) = write_completion_snapshot_unlocked(data_root, &progress) {
            // 원본 `_us_progress.json`은 아직 전량 원장이므로 덮지 않는다.
            tracing::error!("us completion ledger migration failed: {error}");
        } else {
            // completed/completions는 `skip_serializing`이라 이 쓰기부터 compact다.
            crate::backfill_util::save_progress_json(&progress_path(data_root), &progress);
            tracing::info!(
                "us completion ledger migrated: completed={} evidence={} → snapshot+journal",
                progress.completed.len(),
                progress.completions.len()
            );
        }
    }
    let deferred = migrated && admission_busy;
    (progress, deferred)
    })
}

fn save_progress(data_root: &str, p: &UsProgress) {
    crate::candle_trash::checkpoint_scope(|| {
    let mut clean = p.clone();
    if let Err(e) = scrub_retired_progress(data_root, &mut clean) { tracing::warn!("US checkpoint unavailable: {e}"); return; }
    let p = &clean;
    // `completed`/`completions`는 serde skip으로 별도 원장에만 있고, 여기에는 수 KB
    // 실행 상태만 원자 교체된다.
    crate::backfill_util::save_progress_json(&progress_path(data_root), p);
    *PROGRESS.lock().unwrap() = Some(p.clone());
    })
}

/// 현재 진행 상황(메모리 우선, 없으면 디스크 체크포인트).
pub fn current_progress(data_root: &str) -> UsProgress {
    if let Some(p) = PROGRESS.lock().unwrap().clone() {
        return p;
    }
    let (progress, migration_deferred) = load_progress_checked(data_root);
    if !migration_deferred {
        *PROGRESS.lock().unwrap() = Some(progress.clone());
    }
    progress
}

/// 백필 또는 점진 딥닝이 도는 중인가(증분 업데이터는 이 락을 잡지 않는다).
///
/// 두 경로는 같은 `_us_progress.json`과 분봉 파일을 갱신하므로 반드시 같은 락을
/// 쓴다. 딥닝을 별도 task로 그냥 spawn하면 수동 백필·중복 딥닝이 같은 progress를
/// 서로 덮고 같은 checkpoint를 중복 전진시킬 수 있다.
pub fn is_running() -> bool {
    RUNNING.load(Ordering::SeqCst)
}

// ---------------------------------------------------------------------------
// 적재 — 백필 / 증분 / 딥닝
// ---------------------------------------------------------------------------

/// 백필 요청 옵션.
#[derive(Clone, Debug)]
pub struct BackfillOptions {
    /// Empty selects D/W/M/Y plus all configured US minute periods.
    /// An explicit list only narrows that selection.
    pub periods: Vec<String>,
    /// Legacy API echo. Collection scope and history depth are independent of it.
    pub minute_days: u32,
    /// 이 런의 runaway 호출 가드(페이지 수). 이름은 API 호환 때문에 유지한다.
    pub max_calls: u32,
    /// 완료 체크포인트를 무시하고 다시 받는다.
    pub force: bool,
}

impl Default for BackfillOptions {
    fn default() -> Self {
        Self {
            periods: Vec::new(),
            minute_days: 0,
            // 기본 실행은 유한 work queue/source bottom이 끝낸다. 호출 수 가드는
            // operator가 요청에 명시했을 때만 활성화한다.
            max_calls: NO_CALL_GUARD,
            force: false,
        }
    }
}

/// 분봉 시드의 페이지 상한. 유동성 상위 종목 1분봉은 실측 유도로 약 1,250봉/거래일
/// (AAPL 3분봉 421봉 = 주간 141 + 프리 109 + 정규 130 + 애프터 41, ×3분)이고
/// 페이지당 500행이라 2.5페이지/거래일 — 보수적으로 3으로 잡는다.
fn minute_seed_pages(days: u32) -> u32 {
    (days * 3 + 2).clamp(3, 800)
}

fn rotate_after<T>(legs: &mut [T], key: impl Fn(&T) -> String, cursor: &str) {
    let next = legs.partition_point(|leg| key(leg).as_str() <= cursor);
    legs.rotate_left(next);
}

pub(crate) fn backfill_periods(root: &str, requested: &[String]) -> Result<Vec<String>> {
    Ok(plan_backfill_periods(requested, &minute_periods(root)?))
}

fn plan_backfill_periods(requested: &[String], configured: &[String]) -> Vec<String> {
    DAILY_PERIODS.iter().copied().chain(configured.iter().map(String::as_str))
        .filter(|period| requested.is_empty() || requested.iter().any(|p| p == period))
        .map(str::to_owned)
        .collect()
}

/// 주봉·월봉 요청 하한.
///
/// **이 값이 2000 인 이유는 "LS 가 1985 를 거부해서" 가 아니다** — 처음엔 그렇게
/// 진단했지만 틀렸다. 2026-08-12 재측정에서 원인이 드러났다: 같은 얕은 구간
/// (`sdate=20200101`, 같은 토큰·같은 종목·연속 4회)에서 주기별로 이렇게 갈렸다.
///
/// ```text
/// gubun=1(일) → 4/4 성공
/// gubun=2(주) → 2/4 성공
/// gubun=3(월) → 0/4
/// gubun=5(년) → 0/4
/// ```
///
/// 즉 **날짜 폭이 아니라 `gubun` 자체**가 갈림선이고, 일봉이 100% 도는 이상
/// 우리 요청 형식·토큰 문제도 아니다. LS 쪽 g3204 의 주·월·년봉이 간헐 장애
/// 상태다(`IGW50008` GW 라우팅 오류). 첫 진단이 "W/M 은 1985 를 못 받는다"였던 건
/// 그 회차에 W 가 2020 에서 **우연히** 성공했기 때문이다.
///
/// 그래서 이 값은 **결함의 해결책이 아니라 무해한 보수값**이다. LS 해외 보관이
/// 실측 2011년부터라 2000 이면 어차피 바닥보다 아래고, 깊이 손실이 없다.
/// 장애가 걷히면 1985 로 되돌려도 되지만 되돌릴 실익도 없다.
///
/// 간헐 실패 자체는 `StopKind::TransientExhausted`("끝이 아니다")로 분류돼
/// 완료로 찍히지 않고 다음 런이 다시 받는다 — 데이터가 얕게 굳지 않는다.
const WEEKLY_MONTHLY_FLOOR_DATE: &str = "20000101";

/// 이 주기의 **요청 하한**. 셋 다 값도 근거도 다르다 — 섞으면 안 된다.
///
/// - 일봉·년봉 → [`DAILY_FLOOR_DATE`] (1985, **사용자가 정한 바닥**)
/// - 주봉·월봉 → [`WEEKLY_MONTHLY_FLOOR_DATE`] (2000, **보수값 — 상수 문서 참조**)
/// - 분봉     → [`MINUTE_FLOOR_DATE`] (2007, **DST 환산 정확성의 물리적 한계**)
pub(crate) fn backfill_floor(period: &str) -> &'static str {
    if crate::candle_store::minute_ncnt(period).is_some() {
        return MINUTE_FLOOR_DATE;
    }
    match period {
        "W" | "M" => WEEKLY_MONTHLY_FLOOR_DATE,
        _ => DAILY_FLOOR_DATE,
    }
}

/// 이 (심볼, 주기) 를 **이번 런에서 시작하지 말고 다음 런으로 미룰 것인가**.
///
/// `expected` 는 이제 상수가 아니라 실측 p90([`expected_pages`])이다. 추정이 틀려서
/// 시작해 버려도 손해가 없도록 아래 두 규약을 함께 지킨다:
///  1. 예산에 끊긴 레그는 절대 완료로 찍지 않는다([`StopKind::BudgetClamped`]).
///  2. 끊긴 지점을 `resume_edate` 에 남겨 다음 런이 **그 앞부터** 판다.
///
/// 명시적 operator call guard는 깊이 제한이 아니라 취소 조건이다. 다만 **가드 자체가
/// 한 키보다 작은 구성**(`max_calls=1` 같은 수동 호출)
/// 에서는 미루면 영원히 아무것도 안 돌므로, 그때는 시작하되 미완으로 재큐한다.
pub(crate) fn should_defer_backfill_key(remaining: i64, max_calls: u32, expected: u32) -> bool {
    call_guard_enabled(max_calls) && remaining < expected as i64 && remaining < max_calls as i64
}

/// 백필 한 레그의 결과. 완료 여부는 [`StopReason::complete`] **하나에서 파생한다** —
/// 별도의 `complete: bool` 을 두면 사유와 판정이 갈릴 수 있다.
///
/// # 왜 미완을 완료로 찍으면 안 되는가 (국장에서 실제로 난 사고의 미장 판)
/// [`covers_since`] 의 두 번째 근거가 바로 완료 키다("백필은 LS 히스토리 끝까지
/// 걸으므로"). 예산 클램프나 상한에 잘린 런이 그 키를 찍으면 (a) 이후 어떤 예산을
/// 줘도 그 키는 영구 스킵되고, (b) `covers_since` 가 **없는 커버리지를 참으로
/// 보증**한다. `ls_rest.rs` 주석이 국장에서 같은 사고("절단 종목을 완료로 찍어
/// 수천 종목이 errors=0 인 채 얕게 남음")를 이미 기록해 두었다.
struct BackfillLeg {
    rows: usize,
    /// 이 레그 뒤 스토어의 가장 오래된 현지 날짜(파일 실측).
    oldest: String,
    stop: StopReason,
}

/// Result of one E-CTL per-series ranged leg. `complete` means the provider walk
/// reached its requested floor/end; the queue still has to re-read the canonical
/// CSV before it may mark the demand complete.
impl BackfillLeg {
    fn complete(&self) -> bool {
        self.stop.complete()
    }
}

/// 미완 레그가 다음 런에 넘길 **재개 `edate`**. 주기마다 규칙이 다르고, 섞으면
/// 데이터가 영구히 빠지거나 유령 봉이 생긴다 — **I/O 없는 순수 함수**다.
///
/// # 분봉 = `oldest`(같은 날 다시 요청). 하루를 물리면 그 날 앞부분이 영구 결측이다
/// `oldest` 는 [`coverage`] 가 주는 **날짜**뿐이라 "그 날 몇 시부터 갖고 있는지"를
/// 모른다. 1분봉은 페이지 500행 / 거래일 약 1,250~1,320봉이라 페이지 경계는 거의
/// 언제나 **하루 중간**에 떨어진다(예: 마지막 페이지가 13:47 에서 끝난다).
/// 그때 `oldest-1` 을 edate 로 주면 09:30~13:46 을 **어떤 런도 다시 요청하지 않고**,
/// 나중에 walk 이 LS 보관 바닥에 닿아 `SourceExhausted` 로 완료 처리되면
/// [`covers_since`] 가 구멍 위에 커버리지를 보증한다.
///
/// g3203 의 `edate` 는 날짜 단위라 "그 날 13:47 이전"을 표현할 방법이 없고, `cts_*`
/// 시작 커서는 문서에 없는 사용법이라 추측 금지 대상이다(CLAUDE.md 19). 그래서
/// **같은 날짜를 다시 요청한다** — [`merge_write`] 가 ts upsert 라 멱등이고 낭비는
/// 그 하루치(약 2.6페이지)뿐이다. 딥닝 경로([`deepen_symbol`] 문서와
/// `deepen_partial_day`)가 같은 함정을 이미 이 결론으로 막고 있고, 백필 재개도
/// 그 규약을 공유해야 한다.
///
/// 같은 날을 다시 요청해도 **커서가 제자리에 갇히지 않는다**: 레그가 최소 하루치
/// 페이지를 받도록 [`minute_leg_pages_too_small`] 가 앞에서 막는다.
///
/// # 일봉(D) = `oldest - 1`. 버킷이 하루라 경계가 정확하다
///
/// # W/M/Y = **버킷 시작 하루 전**(= 직전 버킷의 마지막 날). `oldest - 1` 이 아니다
/// 이 계열의 `oldest` 는 **버킷의 마지막 거래일** 라벨이다(실측: `W/AAPL.csv` 첫 봉
/// 2011-01-07 금 / `M` 2011-01-31 / `Y` 2011-12-30). `oldest-1` 을 edate 로 주면 그
/// 날짜가 **같은 버킷 안**에 떨어져, LS 가 그 버킷을 구간 안 마지막 거래일(예
/// 2011-01-06 목)로 다시 라벨해 돌려준다 — 진짜 봉(01-07) 옆에 유령 봉이 하나 더
/// 남는다. 버킷 시작(월요일 / 1일 / 1월 1일) 하루 전으로 물리면 edate 가 **직전
/// 버킷의 마지막 날**이라, 그 버킷은 자기 진짜 라벨로 온다.
///
/// (`oldest` is the actual first stored provider label —
/// 진행 중 버킷은 애초에 스토어에 들어가지 않는다.)
pub(crate) fn backfill_resume_edate(period: &str, oldest: &str) -> String {
    if oldest.is_empty() {
        return String::new();
    }
    if crate::candle_store::minute_ncnt(period).is_some() {
        return oldest.to_string();
    }
    if period.trim().eq_ignore_ascii_case("D") {
        return us_session::shift_yyyymmdd(oldest, -1);
    }
    let Ok(date) = NaiveDate::parse_from_str(oldest, "%Y%m%d") else {
        return String::new(); // 날짜가 아니면 커서를 지어내지 않는다
    };
    let bucket_start = match period.trim().to_ascii_uppercase().as_str() {
        "W" => date - Duration::days(date.weekday().num_days_from_monday() as i64),
        "M" => date.with_day(1).unwrap_or(date),
        "Y" => NaiveDate::from_ymd_opt(date.year(), 1, 1).unwrap_or(date),
        _ => return String::new(),
    };
    (bucket_start - Duration::days(1))
        .format("%Y%m%d")
        .to_string()
}

/// 분봉 레그 한 번이 **하루치도 못 받을 만큼** 예산이 작은가.
///
/// [`backfill_resume_edate`] 가 분봉에서 `oldest`(같은 날 재요청)를 쓰므로, 한 레그가
/// 그 하루를 넘기지 못하면 스토어의 가장 오래된 날짜가 안 바뀌고 → 다음 런의 커서도
/// 같고 → **영원히 진전이 없다**(런마다 게이트만 태운다). 그런 예산은 시작하지 않고
/// 미룬다.
///
/// 하한 6p 의 근거: 실측 1분봉 약 1,250~1,320봉/거래일 ÷ 500행 = 2.5~2.64p/거래일.
/// 하루를 확실히 넘기려면 3p 면 되고, 페이지 경계가 어디 떨어지든 이틀치를 덮도록
/// 그 두 배를 둔다.
pub(crate) const MINUTE_MIN_LEG_PAGES: u32 = 6;

pub(crate) fn minute_leg_pages_too_small(period: &str, allowed: u32) -> bool {
    crate::candle_store::minute_ncnt(period).is_some() && allowed < MINUTE_MIN_LEG_PAGES
}

/// 한 레그가 왜 멈췄는지 판정한다 — **I/O 없는 순수 함수**라 고정 픽스처로 테스트한다.
///
/// 판정 순서가 곧 의미다:
///  1. **하한이 구속했나** — `reached_floor`(하한보다 이른 봉이 실제로 왔다) 또는
///     `oldest <= floor`(하한에 봉이 걸쳐 있다) → `FloorReached`. **완료**.
///  2. LS 가 끝을 알렸다(`end_signal`) → `SourceExhausted`. **완료**.
///  3. 폭주 방어선 → `RunawayCap`(경보, 미완).
///  4. 그 밖에 멈춘 것은 예산이 끊은 것 → `BudgetClamped`(미완).
///
/// 3·4 는 `resume_edate` 를 채운다. **어디까지 팠는지를 남겨야 다음 런이 처음부터가
/// 아니라 그 지점부터 이어받는다.**
///
/// # 왜 하한 판정이 신호보다 먼저인가
/// 하한과 소스 고갈이 동시에 참일 수 있다(`sdate=floor` 로 요청하니 LS 는 하한
/// 이후를 다 주고 끝난다). 그때 어느 쪽이 진짜 종료 조건이었는지는 **더 깊이 팔
/// 여지가 남아 있는가**로 갈린다 — 하한에 봉이 걸쳐 있으면 하한을 내리면 더 나올
/// 수 있으므로 `FloorReached` 가 정확한 서술이고, 하한보다 한참 늦은 데서 끝났으면
/// (실측 미장 D 는 2011-01-03, 하한은 1985-01-01) 우리 하한은 구속하지 않았고
/// LS 가 끝난 것이다.
///
/// **요청 하한은 두 경우 모두 기록한다** — "1985부터 달라고 했는데 LS 의 바닥이
/// 2011-01-03 이었다"가 완료의 근거이기 때문이다.
pub(crate) fn classify_backfill_stop(
    period: &str,
    end_signal: Option<EndSignal>,
    reached_floor: bool,
    pages: u32,
    page_cap: u32,
    floor: &str,
    oldest: &str,
) -> StopReason {
    let resume = backfill_resume_edate(period, oldest);
    let base = StopReason {
        kind: StopKind::BudgetClamped,
        pages,
        signal: end_signal,
        oldest: oldest.to_string(),
        floor: floor.to_string(),
        resume_edate: String::new(),
        retries: 0,
        note: String::new(),
    };
    // 하한이 구속했다 — 하한을 내리면 더 팔 수 있다는 뜻이므로 소스 고갈과 구분한다.
    if reached_floor || (!oldest.is_empty() && oldest <= floor) {
        return StopReason {
            kind: StopKind::FloorReached,
            note: format!("요청 하한 {floor} 까지 받았다 (바닥 {oldest})"),
            ..base
        };
    }
    if let Some(signal) = end_signal {
        return StopReason {
            kind: StopKind::SourceExhausted,
            note: format!(
                "하한 {floor} 로 요청했는데 LS 가 {signal:?} 로 더 없다고 답했다 (바닥 {oldest})"
            ),
            ..base
        };
    }
    if pages >= page_cap {
        return StopReason {
            kind: StopKind::RunawayCap,
            resume_edate: resume,
            note: format!(
                "폭주 방어선 {page_cap}p 에 걸렸다 — 완료가 아니라 응답 규약 변경 경보다"
            ),
            ..base
        };
    }
    StopReason {
        kind: StopKind::BudgetClamped,
        resume_edate: resume,
        note: format!("런 예산이 {pages}p 에서 끊었다 — 다음 런이 이어받는다"),
        ..base
    }
}

async fn backfill_symbol_period(
    state: &EngineState,
    sym: &UsSymbol,
    period: &str,
    progress: &UsProgress,
    budget: &mut RunBudget,
) -> Result<BackfillLeg> {
    crate::candle_provenance::scope(async {
        let key = format!("us:{}:{}", sym.symbol, period);
        let started = Utc::now();
        let today = if crate::candle_store::minute_ncnt(period).is_some() {
            full_session_settled_date(started.timestamp()).replace('-', "")
        } else if period == "D" {
            daily_storage_settled_date(started.timestamp()).replace('-', "")
        } else {
            us_session::today_local_yyyymmdd()
        };
        // **이어받기.** 직전 런이 예산에 끊겼으면 그 지점부터 판다. 종전 구현은 매 런
        // `sdate=하한 / edate=오늘` 로 처음부터 다시 긁어, 예산이 끊길 때마다 같은
        // 앞부분을 재구매했다 — "예산 소진 = 재개" 규약의 절반만 지킨 상태였다.
        let edate = progress
            .resume_edate
            .get(&key)
            .filter(|d| !d.is_empty())
            .map(|d| d.min(&today))
            .cloned()
            .unwrap_or_else(|| today.clone());
        let floor = backfill_floor(period);

        // 페이지 허용치 = min(폭주 방어선, 남은 예산). **예상 페이지 수가 아니다** —
        // 예상치로 자르면 예상이 틀리는 순간 조용히 얕아진다(40p 사건이 정확히 그것이다).
        // 벽시계는 여기서 자르지 않는다 — walk 안쪽 `deadline`([`leg_guard`])이 부분
        // 결과를 살린 채 멈춰 주므로, 페이지 수로 시간을 흉내 낼 필요가 없다.
        let allowed = budget.page_limit(CHART_RUNAWAY_PAGE_CAP);
        let (guard, meter) = leg_guard(period, budget.walk_call_limit());

        let fetched = if let Some(ncnt) = crate::candle_store::minute_ncnt(period) {
            // sdate 는 하한(2007) 고정이고
            // 깊이는 LS 응답이 정한다 — `stop_before_local_date` 는 그 하한에 실제로
            // 닿았을 때만 걸리는 안전장치다(실측상 보관이 3~7개월이라 닿지 않는다).
            //
            // 19년 범위를 g3203 이 받아들이는지 직접 쟀다(2026-08-09, 82AAPL 1m 2콜):
            // `sdate=20070101` → HTTP 200, rsp_cd=00000, 500행, 헤더 `tr_cont='Y'`,
            // `cts=(20260807, 092900)` 로 **좁은 창(`sdate=20260801`) 대조군과 완전히
            // 동일**했다. 즉 넓은 sdate 는 거부되지 않고 그냥 하한 노릇만 한다 —
            // 추측이 아니라 실측이라 여기 남긴다.
            fetch_minute(
                state,
                sym,
                ncnt,
                floor,
                &edate,
                Some(floor),
                None,
                None,
                allowed,
                &guard,
            )
            .await
            .map(|fetched| (fetched, None))
        } else {
            let bucket_id = crate::weekend_period_queue::logical_bucket_id(period, &edate);
            fetch_daily(
                state,
                DailyFetchRequest {
                    sym,
                    period,
                    sdate: floor,
                    edate: &edate,
                    bucket_id: &bucket_id,
                    exact_target: &edate,
                    max_pages: allowed,
                    guard: Some(&guard),
                    max_physical_attempts: None,
                    weekend_now: None,
                },
            )
            .await
        };
        // **성공/실패보다 먼저 차감한다.** 계량기는 future 가 Err 로 끝나도(그리고
        // 바깥 타임아웃이 취소해도) 남으므로, 여기가 "이 런이 게이트를 몇 초 잡았나"의
        // 유일한 진실이다. 종전에는 `?` 가 먼저 반환해 Err 레그의 콜이 통째로 예산 밖에
        // 있었고, 그래서 `max_calls` 가 런의 상한 노릇을 못 했다.
        budget.spend_calls(meter.load(std::sync::atomic::Ordering::Relaxed));
        let (fetched, weekend_admission) = fetched?;

        // Preserve all received rows, including pre-settlement D/minute rows.
        let bars = settled_store_bars(&fetched.candles, period, started.timestamp());
        let rows = if bars.is_empty() {
            0
        } else {
            merge_write_for_symbol(&state.data_root, period, sym, &bars).await?
        };
        if let Some(admission) = &weekend_admission {
            if fetched.truncated || fetched.end_signal.is_none() {
                admission.retry(Utc::now().timestamp(), "source_cursor_pending")?;
            } else {
                admission.complete(Utc::now().timestamp())?;
            }
        }
        // 깊이는 **파일**에 물어본다 — 이번 레그가 받은 봉이 아니라 누적 결과가
        // "얼마나 깊은가"의 답이고, 재개 런에서는 둘이 다르다.
        let oldest = coverage(&state.data_root, period, &sym.symbol)
            .map(|(from, _to)| from)
            .unwrap_or_default();
        // 상한 인자는 **폭주 방어선**이지 `allowed` 가 아니다. `allowed` 를 넘기면
        // 예산이 끊은 레그가 `RunawayCap`(규약 변경 경보)으로 오분류돼 경보가 상시
        // 울린다 — 두 사유는 대응이 다르다(하나는 다음 런, 하나는 사람이 봐야 한다).
        let stop = classify_backfill_stop(
            period,
            fetched.end_signal,
            fetched.reached_floor,
            fetched.pages,
            CHART_RUNAWAY_PAGE_CAP,
            floor,
            &oldest,
        );
        Ok(BackfillLeg { rows, oldest, stop })
    })
    .await
}

#[cfg(test)]
async fn run_backfill(state: Arc<EngineState>, opts: BackfillOptions) {
    let Ok(campaign) = crate::candle_store::collection_gate::us_campaign(&state.data_root, None) else { return; };
    run_backfill_admitted(state, opts, campaign).await;
}

static MISSING_LS_CREDENTIALS: LazyLock<Mutex<BTreeMap<(String, &'static str), u64>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

fn observe_ls_credentials(root: &str, path: &'static str, available: bool) -> bool {
    use std::collections::btree_map::Entry;

    let key = (root.to_owned(), path);
    let mut missing = MISSING_LS_CREDENTIALS.lock().unwrap();
    if available {
        if let Some(suppressed) = missing.remove(&key) {
            tracing::info!(event = "ls_credentials_recovered", path, suppressed,
                "us candle collection: LS credentials recovered");
        }
    } else {
        match missing.entry(key) {
            Entry::Vacant(entry) => {
                entry.insert(0);
                tracing::warn!(event = "no_ls_credentials", path,
                    "us candle collection: no_ls_credentials");
            }
            Entry::Occupied(mut entry) => {
                *entry.get_mut() = entry.get().saturating_add(1);
            }
        }
    }
    available
}

fn stop_on_ls_collection_error(path: &'static str, error: anyhow::Error) -> bool {
    // The coordinator's HTTP response is separate from the broker response
    // inside its envelope. A broker symbol rejection must stay local.
    let coordinator_failure = error.chain().any(|cause| {
        cause.downcast_ref::<reqwest::Error>().is_some_and(|err| {
            err.is_connect() || err.is_timeout() || err.is_request() || err.is_body()
        }) || cause
            .to_string()
            .strip_prefix("LS coordinator v2 rejected ")
            .and_then(|message| message.split_once(": status="))
            .and_then(|(_, status)| status.split_whitespace().next())
            .and_then(|code| code.parse::<u16>().ok())
            .is_some_and(|code| (500..600).contains(&code))
    });
    let classified = crate::candle_store::classify_attempt_error(
        crate::candle_store::UpdateProvider::Ls,
        error,
    );
    let class = if classified.kind == crate::candle_store::UpdateErrorKind::Global {
        classified.error_class.as_str()
    } else if coordinator_failure {
        "coordinator_transport"
    } else {
        return false;
    };
    tracing::warn!(path, error_class = class, "us candle collection: provider_breaker");
    true
}

impl crate::backfill_util::StartupFailureProgress for UsProgress {
    fn apply_startup_failure(&mut self, reason: &str, _transient: bool, _auto_retry: bool) -> bool {
        if self.last_error.as_deref() == Some(reason) {
            return false;
        }
        self.last_error = Some(reason.to_string());
        true
    }

    fn stamp_updated_at(&mut self) {
        self.updated_at = Utc::now().to_rfc3339();
    }
}

impl crate::backfill_util::StartupFailureProgress for UsUpdateState {
    fn apply_startup_failure(&mut self, reason: &str, _transient: bool, _auto_retry: bool) -> bool {
        if self.last_error.as_deref() == Some(reason) {
            return false;
        }
        self.last_error = Some(reason.to_string());
        true
    }

    fn stamp_updated_at(&mut self) {
        self.updated_at = Utc::now().to_rfc3339();
    }
}

fn record_backfill_startup_error(data_root: &str, reason: &str) {
    crate::backfill_util::record_startup_failure(
        data_root,
        reason,
        false,
        false,
        |root| Some(load_progress(root)),
        save_progress,
    );
}

fn record_backfill_startup_error_on(data_root: &str, progress: &mut UsProgress, reason: &str) {
    if crate::backfill_util::apply_startup_failure(progress, reason, false, false) {
        save_progress(data_root, progress);
    }
}

fn record_update_startup_error(data_root: &str, reason: &str) -> bool {
    crate::backfill_util::record_startup_failure(
        data_root,
        reason,
        false,
        false,
        |root| parallel_update::load(root, false).ok(),
        save_update_state,
    )
}

fn apply_update_startup_error(st: &mut UsUpdateState, reason: &str) -> bool {
    crate::backfill_util::apply_startup_failure(st, reason, false, false)
}

async fn run_backfill_admitted(state: Arc<EngineState>, opts: BackfillOptions, campaign: crate::candle_store::collection_gate::UsCampaign) {
    crate::backfill_util::clear_memory_startup_error(
        &state.data_root,
        crate::backfill_util::StartupTask::UsBackfill,
    );
    if !observe_ls_credentials(&state.data_root, "backfill", state.ls_auth.is_some()) {
        record_backfill_startup_error(
            &state.data_root,
            "credential_unavailable: no_ls_credentials",
        );
        return;
    }
    let _ledger_permit =
        match crate::series_ledger_store::runtime_write_after_contention(&state.data_root).await {
            Ok(permit) => permit,
            Err(error) => {
                if error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy && TARGET_CAMPAIGN_ACTIVE.load(Ordering::SeqCst) {
                    TARGET_CAMPAIGN_PENDING.store(true, Ordering::SeqCst);
                }
                tracing::warn!("candle writer admission pending: {error}");
                record_backfill_startup_error(
                    &state.data_root,
                    &format!("runtime_write: {error:#}"),
                );
                return;
            }
        };
    drop(_ledger_permit);
    write_bar_labeling_marker(&state.data_root);
    let periods = match backfill_periods(&state.data_root, &opts.periods) {
        Ok(periods) => periods,
        Err(error) => {
            tracing::warn!("us candle backfill: minute policy unavailable: {error:#}");
            record_backfill_startup_error(
                &state.data_root,
                &format!("backfill_policy: {error:#}"),
            );
            return;
        }
    };
    if periods.is_empty() {
        tracing::warn!("us candle backfill: 실행할 주기가 없다 — 아무것도 하지 않는다");
        record_backfill_startup_error(
            &state.data_root,
            "no_periods: no backfill periods selected",
        );
        return;
    }
    let mut budget = RunBudget::new(opts.max_calls);
    let mut progress = load_progress(&state.data_root);
    let daily_symbols = match target_universe(&state.data_root) {
        Ok(symbols) => symbols,
        Err(error) => {
            // Keep the durable checkpoint eligible for startup resume.
            tracing::warn!("us candle backfill: collection targets unavailable; skipping this run: {error:#}");
            record_backfill_startup_error_on(
                &state.data_root,
                &mut progress,
                &format!("collection_targets: {error:#}"),
            );
            return;
        }
    };
    let by_id = match crate::us_ticker_identity::coords::detect_layout(&state.data_root) {
        Ok(layout) => matches!(
            layout,
            crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }
        ),
        Err(error) => {
            tracing::warn!("us candle backfill: identity layout unavailable: {error:#}");
            record_backfill_startup_error_on(
                &state.data_root,
                &mut progress,
                &format!("identity_layout: {error:#}"),
            );
            return;
        }
    };
    let scope_key = |symbol: &UsSymbol| scope_key_of(symbol, by_id);
    let daily_scope: HashSet<String> = daily_symbols.iter().map(scope_key).collect();
    let has_minute = periods
        .iter()
        .any(|period| crate::candle_store::minute_ncnt(period).is_some());
    // 분봉 구성원 = 수집 대상. 진행 중이던 옛 캠페인이 동결 코호트 참조를 쥐고 있으면
    // 그 캠페인은 동결 참조로 끝까지 가고(아래 종료 처리에서 참조를 놓는다), 다음
    // 캠페인부터 수집 대상이다(PLAN-v0.3 §3.3).
    let minute_symbols = if has_minute {
        match progress.minute_cohort_manifest_ref.as_deref() {
            None => daily_symbols.clone(),
            Some(reference) => {
                let catalog = load_universe(&state.data_root);
                match minute_cohort::resolve(&state.data_root, reference, &catalog) {
                    Ok(symbols) => symbols,
                    Err(error) => {
                        progress.running = false;
                        progress.stopped_because = format!("campaign_manifest_unavailable:{error}");
                        progress.last_error = Some(progress.stopped_because.clone());
                        progress.updated_at = Utc::now().to_rfc3339();
                        progress.finished_at = Some(Utc::now().to_rfc3339());
                        save_progress(&state.data_root, &progress);
                        return;
                    }
                }
            }
        }
    } else {
        Vec::new()
    };
    let minute_symbols = if by_id && !minute_symbols.is_empty() {
        // A frozen cohort resolved from the catalog carries no security key;
        // attach the same active life so it cannot duplicate a daily symbol
        // under a second scope.
        let mut symbols = minute_symbols;
        if let Err(error) = attach_active_security_keys(&state.data_root, &mut symbols) {
            tracing::warn!("us candle backfill: minute cohort identity unavailable: {error:#}");
            record_backfill_startup_error_on(
                &state.data_root,
                &mut progress,
                &format!("minute_cohort_identity: {error:#}"),
            );
            return;
        }
        symbols
    } else {
        minute_symbols
    };
    let minute_scope: HashSet<String> = minute_symbols
        .iter()
        .map(scope_key)
        .collect();
    // The outer loop is the union, while the two scopes below keep minute
    // expansion from changing the D/W/M/Y denominator. Order is explicit:
    // SEC-confirmed keys first, fallback next, unresolved tickers last.
    let symbols = campaign_symbol_order(daily_symbols, minute_symbols, by_id);
    campaign.freeze(symbols.iter().map(scope_key));
    let mut legs = Vec::new();
    let mut minute_legs = Vec::new();
    for period in &periods {
        for symbol in &symbols {
            let key = scope_key(symbol);
            if crate::candle_store::minute_ncnt(period).is_some() {
                if minute_scope.contains(&key)
                    && minute_leg_admitted(&state.data_root, &symbol.symbol, period)
                {
                    minute_legs.push((symbol, period));
                }
            } else if daily_scope.contains(&key) {
                legs.push((symbol, period));
            }
        }
    }
    minute_legs.sort_by_cached_key(|(symbol, period)| {
        minute_leg_order_key(&scope_key(symbol), period)
    });
    rotate_after(&mut minute_legs, |(symbol, period)| {
        minute_leg_order_key(&scope_key(symbol), period)
    }, &progress.minute_cursor);
    legs.extend(minute_legs);
    // BT-C3-F1: 목록→전체 전환으로 새로 든 종목은 완료 키·재개 커서를 지워 처음부터 다시
    // 받는다(전환 직전 대상이던 종목의 키는 건드리지 않는다). 완료 원장에 영속한 뒤에만
    // 대기를 비운다 — 실패하면 다음 런이 다시 지운다.
    match crate::collection_targets::reseed_pending(&state.data_root, crate::collection_targets::Market::Us) {
        Ok(reseed) if !reseed.is_empty() => {
            let touched = |key: &String| {
                key.split(':').nth(1).is_some_and(|symbol| reseed.contains(symbol))
            };
            let keys: Vec<String> = progress.completed.iter().filter(|key| touched(key)).cloned().collect();
            let event = CompletionJournalEvent::RemoveKeys { keys };
            match append_completion_event(&state.data_root, &event) {
                Ok(()) => {
                    progress.completed.retain(|key| !touched(key));
                    progress.completions.retain(|key, _| !touched(key));
                    progress.truncated.retain(|key, _| !touched(key));
                    progress.runaway_hits.retain(|key, _| !touched(key));
                    progress.resume_edate.retain(|key, _| !touched(key));
                    progress.transient_streak.retain(|key, _| !touched(key));
                    save_progress(&state.data_root, &progress);
                    if let Err(error) = crate::collection_targets::finish_reseed(
                        &state.data_root,
                        crate::collection_targets::Market::Us,
                        &reseed,
                    ) {
                        tracing::warn!("us candle backfill: reseed finish pending: {error:#}");
                    }
                    tracing::info!("us candle backfill: reseeding {} newly targeted symbols", reseed.len());
                }
                Err(error) => {
                    tracing::warn!("us candle backfill: reseed journal failed (next run retries): {error:#}");
                }
            }
        }
        Ok(_) => {}
        Err(error) => tracing::warn!("us candle backfill: reseed pending unreadable: {error:#}"),
    }
    progress.running = true;
    progress.mode = "backfill".to_string();
    progress.errors = 0;
    progress.periods = periods.clone();
    progress.symbols = daily_scope.len();
    progress.total = legs.len();
    progress.budget_max = opts.max_calls;
    progress.budget_left = budget.remaining;
    progress.started_at = Utc::now().to_rfc3339();
    progress.finished_at = None;
    progress.stopped_because = String::new();
    progress.last_error = None;
    crate::backfill_util::clear_memory_startup_error(
        &state.data_root,
        crate::backfill_util::StartupTask::UsBackfill,
    );
    if opts.force {
        let before = progress.completed.len();
        let scope: HashSet<_> = legs.iter().map(|(sym, period)| {
            format!("us:{}:{period}", sym.symbol)
        }).collect();
        let touched = |key: &String| scope.contains(key);
        let keys: Vec<_> = progress.completed.iter().filter(|key| touched(key)).cloned().collect();
        if !keys.is_empty() {
            let event = CompletionJournalEvent::RemoveKeys { keys };
            if let Err(error) = append_completion_event(&state.data_root, &event) {
                // 완료 원장을 지우지 못했는데 메모리만 재큐하면 재기동 때 다시 완료로
                // 살아난다. 데이터 호출 전에 런을 중단해 force의 의미를 보존한다.
                progress.running = false;
                progress.errors += 1;
                progress.stopped_because = format!("completion_journal_failed:{error}");
                progress.finished_at = Some(Utc::now().to_rfc3339());
                save_progress(&state.data_root, &progress);
                tracing::error!(
                    "us candle backfill: force 완료 원장 기록 실패 — 호출 없이 중단: {error}"
                );
                return;
            }
        }
        progress.completed.retain(|k| !touched(k));
        progress.completions.retain(|k, _| !touched(k));
        progress.truncated.retain(|k, _| !touched(k));
        progress.runaway_hits.retain(|k, _| !touched(k));
        // **재개 커서도 지운다.** force 는 "처음부터 다시"라는 뜻인데 커서가 남으면
        // 지난 런이 멈춘 지점부터 긁어 force 가 아무것도 되돌리지 못한다.
        progress.resume_edate.retain(|k, _| !touched(k));
        progress.transient_streak.retain(|k, _| !touched(k));
        tracing::info!(
            "us candle backfill: force 로 완료 키 {}개 재큐",
            before - progress.completed.len()
        );
        maybe_compact_completion_ledger(&state.data_root, &progress);
    }
    // 결함6: `done` 은 이번 런의 분모(`total`)와 같은 범위의 완료 키만 센다 — 완료 원장은
    // 수집 대상이 바뀌어도 누적이라 `completed.len()` 은 `total` 을 넘을 수 있다.
    progress.done = legs.iter().filter(|(sym, period)| {
        progress.completed.contains(&format!("us:{}:{period}", sym.symbol))
    }).count();
    save_progress(&state.data_root, &progress);

    let mut last_checkpoint = tokio::time::Instant::now() - std::time::Duration::from_secs(5);
    let mut removed_legs = 0usize;
    'outer: for (sym, period) in legs {
        if shutdown_gate::is_shutting_down(&state.data_root) { break 'outer; }
        let minute = crate::candle_store::minute_ncnt(period).is_some();
        if budget.exhausted() {
            tracing::warn!(
                "us candle backfill: operator call guard {}개 소진(명목 LS 전송 {:.0}초) — 여기서 멈추고 다음 런이 이어받는다",
                opts.max_calls,
                budget.nominal_send_seconds()
            );
            progress.stopped_because = "runaway_guard".to_string();
            break 'outer;
        }
        let key = format!("us:{}:{}", sym.symbol, period);
        if progress.completed.contains(&key) {
            continue;
        }
        yield_to_regular_update(&state.data_root, "backfill").await;
        if shutdown_gate::is_shutting_down(&state.data_root) { break 'outer; }
        if crate::candle_store::collection_gate::automatic_collection_paused(&state.data_root) { progress.stopped_because="collectors_paused".into(); break 'outer; }
        // 레그 직전 판정(§3.3): 런 도중 빠진 종목은 부르지 않는다. 완료로 찍지 않는다 —
        // 다시 추가하면 같은 키·재개 커서로 이어 받는다.
        if if minute {
            !minute_leg_admitted(&state.data_root, &sym.symbol, period)
        } else {
            us_leg_removed(&state.data_root, &sym.symbol).is_some()
        } {
            removed_legs += 1;
            continue;
        }
        // 남은 예산이 이 키의 **실측 기대치**보다 적으면 시작하지 않는다. 시작해도
        // 데이터가 유실되지는 않지만(BudgetClamped + resume_edate), 온전한 예산으로
        // 이어서 파는 편이 페이지 겹침이 적다. 예산 자체가 기대치보다 작은 수동
        // 구성에서는 미루면 영원히 안 도니 그때는 시작한다.
        let expected = expected_pages(&progress, period);
        if should_defer_backfill_key(budget.remaining, opts.max_calls, expected) {
            tracing::info!(
                "us candle backfill: 남은 예산 {}콜 < {key} 기대 {expected}p — \
                 여기서 멈춘다(다음 런이 온전한 예산으로 이어받는다)",
                budget.remaining
            );
            progress.stopped_because = format!("deferred_key:{key}");
            break 'outer;
        }
        // **분봉만의 추가 하한.** 재개 커서가 `oldest`(같은 날 재요청)라, 한 레그가
        // 하루치도 못 받으면 커서가 제자리라 다음 런도 같은 결과다 — 런마다
        // 게이트만 태우는 비진전 루프가 된다. `should_defer_backfill_key` 는
        // `remaining == max_calls` 인 첫 키를 일부러 통과시키므로
        // (`max_calls=2` 같은 수동 구성) 그 구멍을 여기서 막는다.
        let allowed_now = budget.page_limit(CHART_RUNAWAY_PAGE_CAP);
        if budget.limited && minute_leg_pages_too_small(period, allowed_now) {
            tracing::warn!(
                "us candle backfill: 남은 예산 {}콜로는 {key} 가 하루치({MINUTE_MIN_LEG_PAGES}p)도 \
                 못 받는다 — 시작하면 재개 커서가 제자리라 진전이 없다. 예산을 키워 다시 부를 것.",
                budget.remaining
            );
            progress.stopped_because = format!("minute_budget_too_small:{key}");
            break 'outer;
        }
        progress.current = key.clone();
        progress.updated_at = Utc::now().to_rfc3339();
        progress.budget_left = budget.remaining;
        if last_checkpoint.elapsed() >= std::time::Duration::from_secs(5) {
            save_progress(&state.data_root, &progress);
            last_checkpoint = tokio::time::Instant::now();
        }
        if minute {
            progress.minute_cursor = minute_leg_order_key(&scope_key(sym), period);
        }
        match backfill_symbol_period(&state, sym, period, &progress, &mut budget).await {
            Ok(leg) => {
                tracing::debug!(
                    "us candle backfill {key}: 스토어 {}행, 바닥 {}, {:?}",
                    leg.rows,
                    leg.oldest,
                    leg.stop.kind
                );
                progress.observe_source_bottom(period, &leg.oldest);
                if leg.complete() {
                    let record = CompletionRecord {
                        at: Utc::now().to_rfc3339(),
                        stop: leg.stop.clone(),
                        oldest: leg.oldest.clone(),
                        rows: leg.rows,
                    };
                    progress.completed.insert(key.clone());
                    progress.completions.insert(key.clone(), record.clone());
                    let event = CompletionJournalEvent::Upsert {
                        key: key.clone(),
                        record: Some(record),
                    };
                    if let Err(error) = append_completion_event(&state.data_root, &event) {
                        // 스토어 행은 이미 안전하게 병합됐다. 완료 표식만 되돌리면
                        // 다음 런이 멱등 재조회하므로 근거 없는 완료보다 안전하다.
                        progress.completed.remove(&key);
                        progress.completions.remove(&key);
                        progress.errors += 1;
                        tracing::error!(
                            "us candle backfill {key}: 완료 저널 기록 실패 — 완료로 찍지 않는다: {error}"
                        );
                    } else {
                        progress.truncated.remove(&key);
                        progress.runaway_hits.remove(&key);
                        progress.resume_edate.remove(&key);
                        progress.transient_streak.remove(&key);
                        // 실측 페이지 비용은 **완료된 레그에서만** 표본으로 삼는다.
                        progress.observe_page_cost(period, leg.stop.pages);
                        maybe_compact_completion_ledger(&state.data_root, &progress);
                    }
                } else {
                    // **완료로 찍지 않는다.** 어디까지 팠는지와 왜 멈췄는지를
                    // 남겨야 다음 런이 처음부터가 아니라 그 지점부터 이어받는다.
                    tracing::warn!(
                        "us candle backfill {key}: 완료 보류 — {}",
                        leg.stop.short()
                    );
                    if leg.stop.resume_edate.is_empty() {
                        progress.resume_edate.remove(&key);
                    } else {
                        progress
                            .resume_edate
                            .insert(key.clone(), leg.stop.resume_edate.clone());
                    }
                    if leg.stop.kind == StopKind::RunawayCap {
                        progress.runaway_hits.insert(key.clone(), leg.stop.clone());
                        tracing::error!(
                            "us candle backfill {key}: 폭주 방어선에 걸렸다 — \
                             LS 응답 종료 규약이 바뀌었을 수 있다. {}",
                            leg.stop.short()
                        );
                    }
                    progress.transient_streak.remove(&key);
                    progress.truncated.insert(key.clone(), leg.stop.clone());
                }
            }
            Err(err) if err.is::<MinuteCollectionUnavailable>() || err.is::<collection_gate::CollectorsPaused>() => {
                removed_legs += 1;
            }
            Err(err) => {
                progress.errors += 1;
                // **일시 장애를 끝으로 승격시키지 않는다.** 재시도 소진은 타입으로
                // 구분되므로(`OverseasThrottleExhausted`) 사유를 그대로 남기고
                // 다음 런이 같은 `resume_edate` 로 이어받는다.
                //
                // 예산은 이미 차감됐다(`backfill_symbol_period` 의
                // `budget.spend_calls`) — 레그 계량기가 성공/실패와 무관하게 게이트
                // 통과 횟수를 세므로 Err 레그의 콜도 `max_calls` 안에 들어온다.
                // 종전에는 `?` 가 먼저 반환해 그 콜이 통째로 예산 밖이었다.
                //
                // 벽시계 절단은 이제 Err 가 아니라 정상 반환이다
                // ([`OverseasWalkGuard`]) — 받은 봉이 스토어에 들어가고 커서가
                // 전진한다. 여기 남는 Err 는 자격증명/토큰/지속 throttle 뿐이다.
                let stop = match err.downcast_ref::<OverseasThrottleExhausted>() {
                    Some(t) => {
                        let streak = progress.transient_streak.entry(key.clone()).or_insert(0);
                        *streak += 1;
                        let n = *streak;
                        if n >= TRANSIENT_STREAK_ALARM {
                            tracing::error!(
                                "us candle backfill {key}: throttle 재시도 소진이 {n}런 연속이다 — \
                                 끝으로 확정하지 않는다(자료 없음은 200+0행으로 온다). 브로커/게이트를 봐야 한다."
                            );
                        }
                        StopReason {
                            kind: StopKind::TransientExhausted,
                            pages: t.pages,
                            signal: None,
                            oldest: String::new(),
                            floor: String::new(),
                            // 커서를 되돌리지 않는다 — 같은 지점을 다시 시도한다.
                            resume_edate: progress
                                .resume_edate
                                .get(&key)
                                .cloned()
                                .unwrap_or_default(),
                            retries: t.retries,
                            note: format!(
                                "{n}런 연속 throttle/HTTP 오류 — 끝이 아니다: {}",
                                t.last_body
                            ),
                        }
                    }
                    None => {
                        progress.transient_streak.remove(&key);
                        StopReason {
                            kind: StopKind::BudgetClamped,
                            pages: 0,
                            signal: None,
                            oldest: String::new(),
                            floor: String::new(),
                            resume_edate: progress
                                .resume_edate
                                .get(&key)
                                .cloned()
                                .unwrap_or_default(),
                            retries: 0,
                            note: format!("페치 실패 — {err}"),
                        }
                    }
                };
                tracing::debug!("us candle backfill {key} 실패: {err}");
                progress.truncated.insert(key.clone(), stop);
                if stop_on_ls_collection_error("backfill", err) {
                    progress.stopped_because = "provider_breaker".into();
                    break 'outer;
                }
                // Credential/token/local errors may return before any awaited I/O.
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
        // 이 레그는 시작 때 미완이었다 — 이번에 완료됐으면 범위 안 완료가 하나 는다.
        if progress.completed.contains(&key) {
            progress.done += 1;
        }
        progress.budget_left = budget.remaining;
        if last_checkpoint.elapsed() >= std::time::Duration::from_secs(5) {
            save_progress(&state.data_root, &progress);
            last_checkpoint = tokio::time::Instant::now();
        }
    }
    if shutdown_gate::is_shutting_down(&state.data_root) {
        progress.budget_left = budget.remaining;
        save_progress(&state.data_root, &progress);
        return;
    }
    progress.running = false;
    progress.current = String::new();
    progress.budget_left = budget.remaining;
    if progress.stopped_because.is_empty() {
        progress.stopped_because = "finished".to_string();
    }
    // 동결 코호트로 진행하던 옛 캠페인은 분봉을 포함한 한 바퀴를 끝까지 돌면(`finished`)
    // 끝난다 — 영구 실패·보류 레그 하나 때문에 참조가 영영 남지 않게(결함3) 완료 여부는
    // 보지 않는다. 남은 레그는 다음 캠페인(수집 대상 구성원)이 같은 완료 원장으로 이어 받는다.
    if progress.minute_cohort_manifest_ref.is_some()
        && has_minute
        && progress.stopped_because == "finished"
    {
        tracing::info!("us candle backfill: 동결 분봉 코호트 캠페인 종료 — 다음 캠페인부터 수집 대상");
        progress.minute_cohort_manifest_ref = None;
    }
    progress.finished_at = Some(Utc::now().to_rfc3339());
    save_progress(&state.data_root, &progress);
    tracing::info!(
        "us candle backfill 종료: {}레그(일봉 계열 {}종 / 분봉 {}종 × {}주기), \
         콜 {}개 사용(명목 LS 전송 {:.0}초; 사용자 지연 아님), 오류 {}, 수집 대상에서 빠져 건너뜀 {}",
        progress.total,
        symbols.len(),
        minute_scope.len(),
        periods.len(),
        budget.used,
        budget.nominal_send_seconds(),
        progress.errors,
        removed_legs
    );
    if progress.stopped_because == "collectors_paused"
        && TARGET_CAMPAIGN_ACTIVE.load(Ordering::SeqCst)
    {
        TARGET_CAMPAIGN_PENDING.store(true, Ordering::SeqCst);
    }
}

/// 백필 시작(백그라운드). 이미 도는 중이면 false.
pub fn spawn_backfill(state: Arc<EngineState>, opts: BackfillOptions) -> bool {
    matches!(spawn_backfill_outcome(state, opts), crate::backfill_util::StartOutcome::Started)
}

/// BT #161: HTTP start outcome that separates the running lock from a
/// paused/maintenance/shutdown gate refusal.
pub(crate) fn spawn_backfill_outcome(
    state: Arc<EngineState>,
    opts: BackfillOptions,
) -> crate::backfill_util::StartOutcome {
    let campaign = match crate::candle_store::collection_gate::us_campaign(&state.data_root, None) {
        Ok(campaign) => {
            crate::backfill_util::clear_memory_startup_error(
                &state.data_root,
                crate::backfill_util::StartupTask::UsBackfill,
            );
            campaign
        }
        Err(error) => {
            let status = crate::candle_store::collection_gate::gate_refusal(&state.data_root)
                .unwrap_or("collectors_paused");
            crate::backfill_util::record_memory_startup_error(
                &state.data_root,
                crate::backfill_util::StartupTask::UsBackfill,
                &format!("collector: {error:#}"),
            );
            return crate::backfill_util::StartOutcome::GateRefused(status);
        }
    };
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "us_backfill");
    if crate::backfill_util::spawn_exclusive(&RUNNING, run_backfill_admitted(state, opts, campaign)) {
        crate::backfill_util::StartOutcome::Started
    } else {
        crate::backfill_util::StartOutcome::AlreadyRunning
    }
}

/// NB2(PLAN-v0.3 §3.3): 미장 수집 대상이 「전체」면 코어가 D/W/M/Y·분봉 백필 캠페인을
/// 스스로 시작·재개한다(수동 POST·`minute_days` 불요). 완료 키는 건너뛰고 미완 키는
/// 재개 커서로 이어 받으므로 같은 캠페인을 몇 번 불러도 멱등이다. 기동(이행 포함)·
/// 모드 전환·매일 정기 갱신 발화에서 부른다. 이미 도는 중이거나 전체가 아니면 false.
pub fn start_target_campaign(state: Arc<EngineState>, trigger: &str) -> bool {
    match crate::collection_targets::load(&state.data_root, crate::collection_targets::Market::Us) {
        Ok(doc) if doc.mode == crate::collection_targets::Mode::All => {}
        Ok(_) => {
            TARGET_CAMPAIGN_PENDING.store(false, Ordering::SeqCst);
            return false;
        }
        Err(error) => {
            tracing::warn!("us candle target campaign ({trigger}): collection targets unknown: {error:#}");
            return false;
        }
    }
    let campaign = match crate::candle_store::collection_gate::us_campaign(&state.data_root, None) {
        Ok(campaign) => {
            crate::backfill_util::clear_memory_startup_error(
                &state.data_root,
                crate::backfill_util::StartupTask::UsBackfill,
            );
            campaign
        }
        Err(_) => {
            if !TARGET_CAMPAIGN_ACTIVE.load(Ordering::SeqCst) { TARGET_CAMPAIGN_PENDING.store(true, Ordering::SeqCst); }
            return false;
        }
    };
    let opts = BackfillOptions::default();
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "us_backfill");
    let was_pending = TARGET_CAMPAIGN_PENDING.swap(false, Ordering::SeqCst);
    let started = crate::backfill_util::spawn_exclusive(&RUNNING, async move {
        TARGET_CAMPAIGN_ACTIVE.store(true, Ordering::SeqCst);
        let _active = ManualUpdateGuard(&TARGET_CAMPAIGN_ACTIVE);
        run_backfill_admitted(state, opts, campaign).await;
    });
    // 결함1: 딥닝·수동 백필이 RUNNING 을 쥐고 있어 막혔으면 잃지 않고 대기로 남긴다
    // (같은 캠페인이 이미 돌고 있으면 기다릴 것이 없다).
    if !started && !TARGET_CAMPAIGN_ACTIVE.load(Ordering::SeqCst) {
        TARGET_CAMPAIGN_PENDING.store(true, Ordering::SeqCst);
    }
    if started {
        tracing::info!("us candle target campaign started ({trigger}): D/W/M/Y + minute, all targets");
    } else if !was_pending && TARGET_CAMPAIGN_PENDING.load(Ordering::SeqCst) {
        tracing::info!("us candle target campaign ({trigger}): 백필 잠금이 차 있어 대기 — 비면 30초 틱이 시작한다");
    }
    started
}

/// 결함1(BT-C3 검수): 「전체」 백필 캠페인과 딥닝은 같은 [`RUNNING`] 을 나눈다. 한쪽 발화가
/// 다른 쪽 때문에 막히면 잃지 않고 대기로 남겨, 30초 틱이 잠금이 빌 때 다시 시작한다
/// (캠페인이 딥닝보다 먼저). keepalive cron 이 하던 이어 달리기를 코어가 맡는다.
static TARGET_CAMPAIGN_ACTIVE: AtomicBool = AtomicBool::new(false);
static TARGET_CAMPAIGN_PENDING: AtomicBool = AtomicBool::new(false);
static DEEPEN_ACTIVE: AtomicBool = AtomicBool::new(false);
static DEEPEN_PENDING: AtomicBool = AtomicBool::new(false);
static DEEPEN_PENDING_CALLS: AtomicU32 = AtomicU32::new(NO_CALL_GUARD);

fn pending_collection_tick(state: &Arc<EngineState>) {
    if TARGET_CAMPAIGN_PENDING.load(Ordering::SeqCst) {
        start_target_campaign(state.clone(), "pending");
    }
    if DEEPEN_PENDING.load(Ordering::SeqCst) {
        spawn_deepen(
            state.clone(),
            DEEPEN_PENDING_CALLS.load(Ordering::SeqCst),
            false,
            None,
        );
    }
}

/// 증분 적재 한 종목·한 주기. **`target_trading_date` 보다 뒤(= 아직 진행 중)인 봉은
/// 저장하지 않는다** — 발화 시각(ET 16:00)엔 이미 다음 거래일 주간거래·프리마켓이
/// 진행 중이라 그대로 담으면 스토어에 미확정 봉이 섞인다. 그 판정은 봉마다 실려 있는
/// `trading_date`(라벨 보정 뒤 **시작 순간** 기준)로 한다.
///
/// `daily_back_days` 는 D 레그의 조회 창이다. 티어마다 다르다 — 핫은 매일 도니
/// [`UPDATE_HOT_DAILY_BACK_DAYS`], 콜드는 회전 간격을 덮어야 하므로
/// [`cold_daily_back_days`]. **이 값이 회전 간격보다 좁으면 스토어에 구멍이 남는다.**
#[derive(Debug, Default)]
struct UpdatePeriodOutcome {
    provider_gaps:crate::provider_bad_rows::ingestion::Gaps,
    stored_rows: usize,
    proof_ids: Vec<String>,
    observed_target_row: bool,
    /// The observed regular trading date was already storage-settled and was
    /// committed in this same outcome, so no duplicate daily retry is needed.
    pub observed_target_stored: bool,
    /// Exact target D row has volume=0 and the g3204 walk supplied a valid
    /// terminal proof. This is regular D evidence, never a g3203 exemption.
    verified_target_zero_volume: bool,
}

struct UpdatePeriodRequest<'a> {
    sym: &'a UsSymbol,
    period: &'a str,
    target_trading_date: &'a str,
    bucket_id: &'a str,
    observe_trading_date: Option<&'a str>,
    daily_back_days: i64,
    budget: &'a mut RunBudget,
    max_physical_attempts: Option<u8>,
    weekend_now: Option<i64>,
    completion: Option<&'a crate::candle_store::period_completion::PeriodCompletion>,
}

/// A zero-volume D row is a no-trade proof only when the provider walk itself
/// ended cleanly and returned exactly one row for the requested trading date.
/// A truncated walk, an empty response, or duplicate target rows cannot
/// establish even that regular D result. Minute coverage is evaluated separately.
fn verified_daily_zero(fetch: &OverseasChartFetch, target_trading_date: &str) -> bool {
    let mut target_rows = fetch
        .candles
        .iter()
        .filter(|candle| candle.trading_date == target_trading_date);
    let Some(target) = target_rows.next() else {
        return false;
    };
    !fetch.truncated
        && fetch.end_signal.is_some()
        && target_rows.next().is_none()
        && target.volume == 0.0
}

fn incremental_minute_bounds(target: &str) -> Result<(String, String, i64)> {
    let target = NaiveDate::parse_from_str(target, "%Y-%m-%d")?;
    let previous = target - Duration::days(1);
    Ok((
        previous.format("%Y%m%d").to_string(),
        target.format("%Y%m%d").to_string(),
        us_session::local_naive_to_epoch(previous.and_hms_opt(20, 0, 0).unwrap()),
    ))
}

/// Canonical daily requests end at their frozen target. The existing optional
/// regular-day observation may widen it; every received normal row is stored.
fn incremental_daily_end(target: &str, observation: Option<&str>) -> String {
    observation.unwrap_or(target).replace('-', "")
}

/// Restrict evidence to the frozen leg, never the symbol's lifetime history.
/// Daily lookback is the leg's planned span; a wider transport catch-up or
/// observation window does not expand the due coordinate. Period plans carry
/// their complete bucket span, and minutes use the existing ET trading date.
fn update_provider_gaps(
    root: &str,
    symbol: &str,
    period: &str,
    target: &str,
    daily_back_days: i64,
    completion: Option<&crate::candle_store::period_completion::PeriodCompletion>,
) -> Result<crate::provider_bad_rows::ingestion::Gaps> {
    let target_date = NaiveDate::parse_from_str(target, "%Y-%m-%d")?;
    let (start, end) = if let Some(plan) = completion {
        (plan.start.clone(), plan.end.clone())
    } else if period == "D" {
        ((target_date - Duration::days(daily_back_days)).to_string(), target.into())
    } else if crate::candle_store::minute_ncnt(period).is_some() {
        (target.into(), target.into())
    } else {
        let (start, end) = crate::candle_expectations::Timeframe::parse(period)?.bounds(target_date)?;
        (start.to_string(), end.to_string())
    };
    provider_gaps_in_range(root, symbol, period, &start, &end)
}

pub(crate) fn provider_gaps_in_range(
    root: &str, symbol: &str, period: &str, start: &str, end: &str,
) -> Result<crate::provider_bad_rows::ingestion::Gaps> {
    if !crate::provider_bad_rows::path(root).try_exists()? {
        return Ok(Default::default());
    }
    let parse = |raw: &str| NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(raw, "%Y%m%d"));
    let start = parse(start)?;
    let end = parse(end)?;
    let bounds = if crate::candle_store::minute_ncnt(period).is_some() {
        (
            us_session::local_naive_to_epoch((start - Duration::days(1)).and_hms_opt(20, 0, 0).unwrap()),
            us_session::local_naive_to_epoch(end.and_hms_opt(20, 0, 0).unwrap()) - 1,
        )
    } else {
        (start.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
         end.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp())
    };
    crate::provider_bad_rows::ingestion::gaps(root, "us", "us", symbol, period, Some(bounds))
}

async fn update_symbol_period(
    state: &EngineState,
    request: UpdatePeriodRequest<'_>,
) -> Result<UpdatePeriodOutcome> {
    let UpdatePeriodRequest {
        sym,
        period,
        target_trading_date,
        bucket_id,
        observe_trading_date,
        daily_back_days,
        budget,
        max_physical_attempts,
        weekend_now,
        completion,
    } = request;
    let _slot = tokio::select! {
        biased;
        _ = shutdown_gate::wait_for_shutdown(&state.data_root) => return Err(shutdown_gate::ShuttingDown.into()),
        slot = collection_gate::enter(state, period) => slot?,
    };
    crate::candle_provenance::scope(async {
        if let Some(ncnt) = crate::candle_store::minute_ncnt(period) {
            let (sdate, minute_edate, floor) = incremental_minute_bounds(target_trading_date)?;
            let pages = budget.page_limit(minute_seed_pages(2));
            let (mut guard, meter) = leg_guard(period, budget.walk_call_limit());
            let (resume, deadline) = incremental::MINUTE_WALK.try_with(Clone::clone).unwrap_or_default();
            if let Some(deadline) = deadline {
                guard.deadline = Some(guard.deadline.map_or(deadline, |walk| walk.min(deadline)));
            }
            let fetched = fetch_minute(
                state,
                sym,
                ncnt,
                &sdate,
                &minute_edate,
                None,
                Some(floor),
                resume.as_ref().map(|resume| &resume.cursor),
                pages,
                &guard,
            )
            .await;
            // 백필과 같은 규율 — 실패해도 게이트를 쓴 만큼은 예산에서 뺀다.
            budget.spend_calls(meter.load(std::sync::atomic::Ordering::Relaxed));
            let fetched = fetched?;
            let bars = to_store_candles(&fetched.candles);
            let observed_target = resume.is_some_and(|resume| resume.observed_target)
                || fetched.candles.iter().any(|c| c.trading_date == target_trading_date);
            let complete = observed_target && !fetched.truncated
                && (fetched.end_signal.is_some() || fetched.reached_floor);
            let write = merge_write_for_symbol(&state.data_root, period, sym, &bars);
            let stored_rows = if complete { write.await? } else {
                crate::candle_wal::collection_scope(String::new(), write).await?
            };
            if let Some(cursor) = fetched.minute_continuation {
                return Err(incremental::MinuteWalkDeferred {
                    resume: incremental::MinuteResume { cursor, observed_target },
                    policy_retired: fetched.collection_interrupted,
                }.into());
            }
            if fetched.collection_interrupted {
                return Err(MinuteCollectionUnavailable.into());
            }
            anyhow::ensure!(complete,
                "ls_no_data_without_proof: target minute walk missing or incomplete");
            return Ok(UpdatePeriodOutcome {
                provider_gaps: update_provider_gaps(&state.data_root, &sym.symbol, period, target_trading_date, daily_back_days, completion)?,
                stored_rows,
                proof_ids: committed_target_proofs_keyed_async(
                    &state.data_root,
                    period,
                    &sym.symbol,
                    sym.security_key.as_deref(),
                    target_trading_date,
                )
                .await?,
                observed_target_row: false,
                observed_target_stored: false,
                verified_target_zero_volume: false,
            });
        }
        if let Some(plan) = completion {
            return period_completion::collect(
                state,
                sym,
                period,
                bucket_id,
                target_trading_date,
                plan,
                budget,
                max_physical_attempts,
                weekend_now,
            )
            .await;
        }
        let fetched = fetch_daily_period_stage(
            state,
            DailyStageRequest {
                sym,
                period,
                target_trading_date,
                bucket_id,
                observe_trading_date,
                daily_back_days,
                max_physical_attempts,
                weekend_now,
            },
            budget,
        )
        .await?;
        commit_daily_period_stage(state, fetched).await
    })
    .await
}

/// Everything the LS-facing half of a non-minute, non-completion update leg
/// produced. It owns its data so the storage half can run after the TR slot is
/// returned (BT #67 R2).
struct FetchedDailyStage {
    sym: UsSymbol,
    period: String,
    target_trading_date: String,
    daily_back_days: i64,
    fetched: OverseasChartFetch,
    weekend_admission: Option<crate::weekend_period_queue::PeriodAdmission>,
    observed_target_row: bool,
    observed_target_stored: bool,
    verified_target_zero_volume: bool,
    bars: Vec<Candle>,
    proofs: Vec<crate::candle_ingestion::ProviderProof>,
}

struct DailyStageRequest<'a> {
    sym: &'a UsSymbol,
    period: &'a str,
    target_trading_date: &'a str,
    bucket_id: &'a str,
    observe_trading_date: Option<&'a str>,
    daily_back_days: i64,
    max_physical_attempts: Option<u8>,
    weekend_now: Option<i64>,
}

/// BT #159: the received LS response is preserved inside the existing daily
/// retry record when only the storage stage is blocked by GenerationBusy. A
/// later retry replays this snapshot without another provider request.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PendingDailyStorage {
    pub sym: UsSymbol,
    pub period: String,
    pub target_trading_date: String,
    pub daily_back_days: i64,
    pub observed_target_row: bool,
    #[serde(default)]
    pub observed_target_stored: bool,
    pub verified_target_zero_volume: bool,
    pub bars: Vec<Candle>,
    pub proofs: Vec<crate::candle_ingestion::ProviderProof>,
    /// `ProviderProof.raw_response` is skipped by its own serde contract;
    /// keep the received bytes alongside so the replay can re-seal the proof.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raw_responses: Vec<String>,
    pub target_row_count: usize,
    pub truncated: bool,
    pub end_signal_present: bool,
    pub reached_floor: bool,
    #[serde(default)]
    pub storage_busy_retries: u32,
    /// Promotion decision at capture time. Replay must not promote a snapshot
    /// fetched before the settlement boundary.
    #[serde(default)]
    pub promote: bool,
    /// Capture time; stale snapshots are re-fetched instead of overwriting.
    #[serde(default)]
    pub received_at: i64,
}

const DAILY_STORAGE_PENDING_MAX_AGE_SECS: i64 = 6 * 60 * 60;

impl PendingDailyStorage {
    fn from_stage(
        stage: &FetchedDailyStage,
        storage_busy_retries: u32,
        promote: bool,
        received_at: i64,
    ) -> Self {
        Self {
            sym: stage.sym.clone(),
            period: stage.period.clone(),
            target_trading_date: stage.target_trading_date.clone(),
            daily_back_days: stage.daily_back_days,
            observed_target_row: stage.observed_target_row,
            observed_target_stored: stage.observed_target_stored,
            verified_target_zero_volume: stage.verified_target_zero_volume,
            bars: stage.bars.clone(),
            raw_responses: stage
                .proofs
                .iter()
                .map(|proof| proof.raw_response.clone())
                .collect(),
            proofs: stage.proofs.clone(),
            target_row_count: stage
                .fetched
                .candles
                .iter()
                .filter(|candle| candle.trading_date == stage.target_trading_date)
                .count(),
            truncated: stage.fetched.truncated,
            end_signal_present: stage.fetched.end_signal.is_some(),
            reached_floor: stage.fetched.reached_floor,
            storage_busy_retries,
            promote,
            received_at,
        }
    }
    fn usable_for_replay(&self, promote_now: bool, storage_target: &str, now: i64) -> bool {
        self.promote == promote_now
            && self.target_trading_date == storage_target
            && (self.received_at <= 0
                || now.saturating_sub(self.received_at) <= DAILY_STORAGE_PENDING_MAX_AGE_SECS)
    }
    fn persisted_promotion(&self, retry_trading_date: &str) -> bool {
        self.promote && self.target_trading_date == retry_trading_date
    }
    /// Raw provider bytes belong in content-addressed provider-raw storage;
    /// only proof metadata/references remain in the checkpoint.
    fn persist_provider_raws(&mut self, root: &str) -> Result<()> {
        for proof in &mut self.proofs {
            if !proof.raw_response.is_empty() {
                let relative = crate::candle_ingestion::persist_provider_raw(root, proof, false)?;
                proof.raw_response_ref = relative;
            }
        }
        if self.proofs.iter().all(|proof| !proof.raw_response.is_empty()) {
            self.raw_responses.clear();
        }
        Ok(())
    }
}

/// Stage 1: LS reads and response shaping. Touches no canonical store.
async fn fetch_daily_period_stage(
    state: &EngineState,
    request: DailyStageRequest<'_>,
    budget: &mut RunBudget,
) -> Result<FetchedDailyStage> {
    let DailyStageRequest {
        sym,
        period,
        target_trading_date,
        bucket_id,
        observe_trading_date,
        daily_back_days,
        max_physical_attempts,
        weekend_now,
    } = request;
    crate::candle_provenance::scope(async {
        let edate = incremental_daily_end(target_trading_date, observe_trading_date);
        let now_ts = weekend_now.unwrap_or_else(|| Utc::now().timestamp());
        // 이미 저장된 미정산 D 행이 있으면 그 가장 이른 날짜까지 창을 넓혀
        // 정산된 거래량 + 새 proof 로 한 번 덮어쓴다. 정상 스토어에서는 0건이다.
        let premature_earliest = if period == "D" {
            premature_daily_bar_dates_async(&state.data_root, sym)
                .await?
                .into_iter()
                .filter(|date| date.format("%Y-%m-%d").to_string().as_str() <= target_trading_date)
                .min()
        } else {
            None
        };
        // 일봉 계열은 진행 중 버킷을 덮도록 창을 넓게 잡는다(W 400 / M 1200 / Y 4000일).
        let back_days: i64 = match period {
            "W" => 400,
            "M" => 1200,
            "Y" => 4000,
            // D — 티어 창(`daily_back_days`)을 **하한**으로 두고 스토어 실측으로 넓힌다.
            // 근거와 세 가지 실패 모드는 [`catch_up_back_days`] 문서에 있다.
            _ => {
                let store_to = coverage(&state.data_root, period, &sym.symbol).map(|(_, to)| to);
                let (mut back, over_cap) =
                    catch_up_back_days(daily_back_days, store_to.as_deref(), &edate);
                if let Some(earliest) = premature_earliest {
                    if let Ok(end) = NaiveDate::parse_from_str(&edate, "%Y%m%d") {
                        let needed = (end - earliest).num_days() + 1;
                        back = back.max(needed).min(CATCH_UP_MAX_BACK_DAYS);
                    }
                }
                if over_cap {
                    tracing::warn!(
                        "us candle update {} {period}: 스토어 최신 {} 이후 결손이 한 레그 상한\
                     ({CATCH_UP_MAX_BACK_DAYS} 캘린더일 = {UPDATE_DAILY_MAX_PAGES}페이지)을 \
                     넘는다 — 이번 창은 상한까지만 덮고 그 이전 구간은 백필/딥닝 대상으로 남는다",
                        sym.symbol,
                        store_to.as_deref().unwrap_or("-"),
                    );
                }
                back
            }
        };
        let sdate = us_session::shift_yyyymmdd(&edate, -back_days);
        let pages = budget.page_limit(UPDATE_DAILY_MAX_PAGES);
        let (guard, meter) = leg_guard(period, budget.walk_call_limit());
        let fetched = fetch_daily(
            state,
            DailyFetchRequest {
                sym,
                period,
                sdate: &sdate,
                edate: &edate,
                bucket_id,
                exact_target: target_trading_date,
                max_pages: pages,
                guard: Some(&guard),
                max_physical_attempts,
                weekend_now,
            },
        )
        .await;
        budget.spend_calls(meter.load(std::sync::atomic::Ordering::Relaxed));
        let (fetched, weekend_admission) = fetched?;
        let observed_target_row = observe_trading_date.is_some_and(|target| {
            fetched
                .candles
                .iter()
                .any(|candle| candle.trading_date == target)
        });
        let verified_target_zero_volume =
            period == "D" && verified_daily_zero(&fetched, target_trading_date);
        let settled_date = daily_storage_settled_date(now_ts);
        let store_target = if period == "D" {
            observe_trading_date
                .filter(|obs| *obs > target_trading_date && *obs <= settled_date.as_str())
                .unwrap_or(target_trading_date)
        } else {
            target_trading_date
        };
        let observed_target_stored = period == "D"
            && observed_target_row
            && observe_trading_date == Some(store_target);
        let bars = filter_update_store_bars(
            &fetched.candles,
            period,
            store_target,
            now_ts,
        );
        Ok(FetchedDailyStage {
            sym: sym.clone(),
            period: period.to_owned(),
            target_trading_date: target_trading_date.to_owned(),
            daily_back_days,
            fetched,
            weekend_admission,
            observed_target_row,
            observed_target_stored,
            verified_target_zero_volume,
            bars,
            proofs: crate::candle_provenance::captured(),
        })
    })
    .await
}

#[cfg(test)]
type DailyCommitHook = Arc<dyn Fn(&str) -> futures::future::BoxFuture<'static, Result<()>> + Send + Sync>;
#[cfg(test)]
static DAILY_COMMIT_HOOKS: std::sync::LazyLock<Mutex<HashMap<std::path::PathBuf, DailyCommitHook>>> =
    std::sync::LazyLock::new(Default::default);

const DAILY_STORAGE_BUSY_RETRY_DELAYS_MS: [u64; 2] = [50, 150];
const DAILY_STORAGE_PENDING_BACKOFF_SECS: [u64; 4] = [60, 120, 180, 300];

/// Stage 2: storage admission, canonical write and proof read-back. Replays the
/// proofs stage 1 captured so attribution is identical to the one-piece leg.
async fn commit_daily_period_stage(
    state: &EngineState,
    stage: FetchedDailyStage,
) -> Result<UpdatePeriodOutcome> {
    let pending = PendingDailyStorage::from_stage(
        &stage,
        0,
        false,
        Utc::now().timestamp(),
    );
    let weekend_admission = stage.weekend_admission;
    commit_daily_storage(state, pending, weekend_admission).await
}

/// BT #159: Busy during storage is deferral. Replay only the already received
/// snapshot a bounded number of times (no LS call); a lasting Busy is handed
/// back with the snapshot so the retry record can preserve it for the next run.
async fn commit_daily_storage_with_busy_retry(
    state: &EngineState,
    mut pending: PendingDailyStorage,
    weekend_admission: Option<crate::weekend_period_queue::PeriodAdmission>,
) -> (Result<UpdatePeriodOutcome>, PendingDailyStorage) {
    let mut attempt = 0usize;
    loop {
        match commit_daily_storage(state, pending.clone(), weekend_admission.clone()).await {
            Ok(outcome) => return (Ok(outcome), pending),
            Err(error)
                if crate::candle_store::common_engine::is_generation_busy_error(&error) =>
            {
                pending.storage_busy_retries = pending.storage_busy_retries.saturating_add(1);
                if attempt < DAILY_STORAGE_BUSY_RETRY_DELAYS_MS.len() {
                    let delay = DAILY_STORAGE_BUSY_RETRY_DELAYS_MS[attempt];
                    attempt += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                    continue;
                }
                return (Err(error), pending);
            }
            Err(error) => return (Err(error), pending),
        }
    }
}

async fn commit_daily_storage(
    state: &EngineState,
    pending: PendingDailyStorage,
    weekend_admission: Option<crate::weekend_period_queue::PeriodAdmission>,
) -> Result<UpdatePeriodOutcome> {
    #[cfg(test)]
    {
        let hook = DAILY_COMMIT_HOOKS
            .lock()
            .unwrap()
            .get(&crate::candle_store::collection_gate::canonical_root_path(&state.data_root))
            .cloned();
        if let Some(hook) = hook {
            hook(&pending.sym.symbol).await?;
        }
    }
    let PendingDailyStorage {
        sym,
        period,
        target_trading_date,
        daily_back_days,
        observed_target_row,
        observed_target_stored,
        verified_target_zero_volume,
        bars,
        proofs,
        raw_responses,
        target_row_count,
        truncated,
        end_signal_present,
        reached_floor,
        storage_busy_retries: _,
        promote: _,
        received_at: _,
    } = pending;
    let (sym, period, target_trading_date) = (&sym, period.as_str(), target_trading_date.as_str());
    crate::candle_provenance::scope(async {
        for (index, mut proof) in proofs.into_iter().enumerate() {
            if proof.raw_response.is_empty() {
                if let Some(raw) = raw_responses.get(index) {
                    proof.raw_response = raw.clone();
                } else {
                    let relative = if proof.raw_response_ref.is_empty() {
                        format!("candle-ingestion/provider-raw/{}.json", proof.response_hash)
                    } else {
                        proof.raw_response_ref.clone()
                    };
                    let raw = std::fs::read_to_string(
                        Path::new(&state.data_root).join(&relative),
                    )
                    .with_context(|| format!("read preserved provider raw {relative}"))?;
                    anyhow::ensure!(
                        crate::candle_csv::sha(raw.as_bytes()) == proof.response_hash,
                        "preserved provider raw hash mismatch for {relative}"
                    );
                    proof.raw_response = raw;
                    proof.raw_response_ref = relative;
                }
            }
            crate::candle_provenance::capture(proof);
        }
        // `target_universe` attaches keys only for lives already in the map, so
        // an unregistered ticker's first leg still arrives with `None`. Resolve
        // its provisional/pre-existing `by-id` life before classification (a
        // bad-row observation under `ByIdV1` refuses a missing key). Storage
        // admission is taken first: this resolution can register the life and
        // must not mutate before the writer gate. `LegacyV0` keeps `None`.
        let security_key = match sym.security_key.as_deref() {
            Some(key) => Some(key.to_owned()),
            None => match crate::us_ticker_identity::coords::detect_layout(&state.data_root)? {
                crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. } => {
                    let permit = crate::series_ledger_store::runtime_write_after_contention(
                        &state.data_root,
                    )
                    .await?;
                    let key = writer_coordinate(
                        &state.data_root,
                        period,
                        &sym.symbol,
                        None,
                        Some(sym.exchange.as_str()),
                        &bars,
                    )?
                    .security_key;
                    drop(permit);
                    key
                }
                crate::us_ticker_identity::coords::UsStoreLayout::LegacyV0
                | crate::us_ticker_identity::coords::UsStoreLayout::Empty => None,
            },
        };
        let badrows=crate::provider_bad_rows::ingestion::captured_ls_with_key(
            &state.data_root,&sym.symbol,period,security_key.as_deref())?;
        let target_bad=badrows.labels.iter().any(|l|l.bad_item_id.is_some() && l.source.date.as_deref()==Some(target_trading_date));
        let complete = (target_row_count == 1 || target_bad)
            && !truncated && (end_signal_present || reached_floor);
        let mut write_symbol = sym.clone();
        if write_symbol.security_key.is_none() {
            write_symbol.security_key = security_key;
        }
        let stored_rows = if bars.is_empty() {
            0
        } else {
            let write = merge_write_for_symbol(&state.data_root, period, &write_symbol, &bars);
            if complete { write.await? } else {
                crate::candle_wal::collection_scope(String::new(), write).await?
            }
        };
        anyhow::ensure!(complete, "ls_no_data_without_proof: exact due target row missing or duplicated");
        if let Some(admission) = &weekend_admission {
            admission.complete(Utc::now().timestamp())?;
        }
        Ok(UpdatePeriodOutcome {
            provider_gaps: update_provider_gaps(&state.data_root, &sym.symbol, period, target_trading_date, daily_back_days, None)?,
            stored_rows,
            proof_ids: committed_target_proofs_keyed_async(
                &state.data_root,
                period,
                &sym.symbol,
                sym.security_key.as_deref(),
                target_trading_date,
            )
            .await?,
            observed_target_row,
            observed_target_stored: complete && observed_target_stored,
            verified_target_zero_volume,
        })
    })
    .await
}

/// Completion is the target's attributed direct row plus applied WAL, never an
/// old store row count. Read-only consumers keep their existing legacy support.
pub(crate) fn committed_target_proofs(
    root: &str,
    period: &str,
    symbol: &str,
    target: &str,
) -> Result<Vec<String>> {
    committed_target_proofs_keyed(root, period, symbol, None, target)
}

/// Same as [`committed_target_proofs`] but an explicit `security_key` selects the
/// `by-id` file directly, so a reused ticker's other life is never read.
/// Async callers: the committed-proof read does candle_wal/CSV I/O.
pub(crate) async fn committed_target_proofs_keyed_async(
    root: &str,
    period: &str,
    symbol: &str,
    security_key: Option<&str>,
    target: &str,
) -> Result<Vec<String>> {
    let (root, period, symbol, target) =
        (root.to_owned(), period.to_owned(), symbol.to_owned(), target.to_owned());
    let security_key = security_key.map(str::to_owned);
    crate::candle_csv::blocking(move || {
        committed_target_proofs_keyed(&root, &period, &symbol, security_key.as_deref(), &target)
    })
    .await
}

pub(crate) fn committed_target_proofs_keyed(
    root: &str,
    period: &str,
    symbol: &str,
    security_key: Option<&str>,
    target: &str,
) -> Result<Vec<String>> {
    let target_date = NaiveDate::parse_from_str(target, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(target, "%Y%m%d"))?;
    // `LegacyV0`/`Empty` already return `Some(legacy path)`. `None` means the
    // `by-id` life is unresolved (or the layout is corrupt): never fall back
    // to a legacy `{symbol}.csv` for a `ByIdV1` store.
    let Some(path) =
        collection_csv_path(root, period, symbol, security_key, target_date, target_date)
    else {
        return Ok(Vec::new());
    };
    let rows = crate::candle_csv::read(&path)?;
    let minute = crate::candle_store::minute_ncnt(period).is_some();
    let belongs_to_target = |ts| {
        if minute {
            us_session::at(ts).trading_date == target
        } else {
            chrono::DateTime::from_timestamp(ts, 0)
                .is_some_and(|date| date.date_naive().to_string() == target)
        }
    };
    if crate::provider_bad_rows::path(root).try_exists()?
        && !rows.iter().any(|row| belongs_to_target(row.candle.ts))
        && !provider_gaps_in_range(root, symbol, period, target, target)?.item_ids.is_empty()
    {
        return Ok(vec![]);
    }
    let coordinate = crate::candle_wal::coordinate(root, &path)?;
    anyhow::ensure!(
        crate::candle_wal::is_committed(root, &coordinate)?,
        "target WAL not committed/applied"
    );
    crate::candle_provenance::verify(root, &coordinate, &rows)?;
    let ids: std::collections::BTreeSet<_> = rows
        .iter()
        .filter(|r| belongs_to_target(r.candle.ts) && r.source != "legacy_unattributed" && !r.proof_id.is_empty())
        .map(|r| r.proof_id.clone())
        .collect();
    anyhow::ensure!(!ids.is_empty(), "target row provenance missing");
    Ok(ids.into_iter().collect())
}

// ---------------------------------------------------------------------------
// 증분 갱신 — 티어(핫/콜드)와 회전 커서
// ---------------------------------------------------------------------------

// C3(PLAN-v0.3 §3.3): 냉각 회전·KST 유휴창 용량 모델(N7-B)은 폐기했다 — 수집 대상
// 전 종목이 매일 돌고(사용자 감수: 「전체」 매일 약 9시간), 창 제한 없이 끝날 때까지 돈다.

/// 핫 티어 D 레그의 조회 창(캘린더일). 매일 도니 30일이면 연휴·주말 스킵을 다 덮는다.
const UPDATE_HOT_DAILY_BACK_DAYS: i64 = 30;

/// 일봉 계열 레그의 페이지 상한. 페이지당 500행이므로 3페이지 = 1,500 거래일이
/// **한 레그가 한 번에 실어 나를 수 있는 최대 폭**이다.
const UPDATE_DAILY_MAX_PAGES: u32 = 3;

/// 페이지당 행 수(LS g3204 실측 상한). [`CATCH_UP_MAX_BACK_DAYS`] 산정의 분모다.
const STORE_ROWS_PER_PAGE: i64 = 500;

/// 회전 창 환산의 **보수적 하한 분모**(주당 커서 전진 런 수).
///
/// (A3, 2026-08-18) 주말 소급 이후 실제로는 **주 7런 전부** 커서를 전진시킨다 —
/// [`full_session_settled_date`] 가 토/일 대상을 금요일로 소급해 주말 스킵이 사라졌다.
/// 그래도 이 값은 5 를 **유지한다**: [`cold_rotation_calendar_days`] 의 분모라 5 가
/// 7 보다 회전 한 바퀴의 캘린더 길이를 **과대평가**하고(90런 → 126일 vs 실제 ~90일),
/// 그 과대평가는 조회 창 하한을 넓히는 안전 방향이다. 7 로 "정확히" 맞추면 런
/// 실패·재시작으로 실효 전진이 줄었을 때 창이 모자라는 위험 방향이 된다.
const UPDATE_RUNS_PER_WEEK: usize = 5;

/// 회전 주기(**런 수**)를 **캘린더일**로 환산한다.
///
/// C3 뒤로 새 캠페인은 회전하지 않는다(`rotation_days = 0`). 진행 중이던 옛 동결
/// 계획의 콜드 레그 재개와 상태 표시에만 남는다.
///
/// # 이 함수가 존재하는 이유 — 두 값의 단위가 다르다
/// 회전 주기는 캘린더일이 아니라 **런 수**의 분모였다
/// (`per_run = cold_total.div_ceil(rotation_days)`).
/// 그런데 조회 창([`cold_daily_back_days`])은 캘린더일이다. 두 값을 같은 단위로 보고
/// `창 = 회전 + 여유` 를 적으면 [`UPDATE_RUNS_PER_WEEK`] 만큼의 스킵이 통째로
/// 누락된다 — 90런은 18주 = **126 캘린더일**인데 창은 120일이었고, 그 6일 차이가
/// 콜드 12,203종 **전부**에 한 바퀴마다 구멍을 남겼다(위상에 따라 3~6 캘린더일 =
/// 거래일 2~4개). 화면은 D 라이브 오버레이(724일)가 덮어 조용하고, 구멍을 보는 것은
/// 스토어를 직독하는 전략·백테스트다 — 갱신기가 존재하는 이유가 정확히 그쪽이다.
fn cold_rotation_calendar_days(rotation_runs: usize) -> i64 {
    (rotation_runs * 7).div_ceil(UPDATE_RUNS_PER_WEEK) as i64
}

/// 회전 한 바퀴 위에 얹는 여유(캘린더일). 미국 공휴일로 대상 거래일이 비는 런과
/// 컨테이너 재시작으로 통째로 건너뛴 런을 흡수한다. (A3 주말 소급 이후 주말 스킵
/// 자체가 없어졌고, [`cold_rotation_calendar_days`] 의 5-분모 환산이 회전 길이를
/// 이미 보수적으로 과대평가하므로 이 여유는 온전히 공휴일·재시작 몫이다.)
const COLD_DAILY_BACK_MARGIN_DAYS: i64 = 30;

/// 콜드 티어 D 레그 조회 창의 **하한** — 회전 한 바퀴의 캘린더 길이보다 반드시 넓어야 한다.
///
/// 90런 회전이면 126 + 30 = **156 캘린더일**이다. 비용은 그래도 1페이지 그대로다
/// (156일 ≈ 112 거래일 행 ≪ 500행/페이지). 2페이지로 넘어가는 지점은 약 630런
/// (882 캘린더일 ≈ 630행)이고, 일봉 레그 페이지 상한이
/// [`UPDATE_DAILY_MAX_PAGES`] = 3 이라 그때도 잘리지 않는다.
///
/// **이 값은 하한일 뿐이다.** 실제 창은 [`catch_up_back_days`] 가 스토어 실측
/// (`store_to`)으로 넓힌다 — 회전 산술이 어긋나거나(예산 절단·재시작) 직전 방문이
/// 실패했을 때 구멍이 남지 않는 보증은 그쪽에만 있다.
fn cold_daily_back_days(rotation_runs: usize) -> i64 {
    if rotation_runs == 0 {
        return UPDATE_HOT_DAILY_BACK_DAYS;
    }
    (cold_rotation_calendar_days(rotation_runs) + COLD_DAILY_BACK_MARGIN_DAYS)
        .max(UPDATE_HOT_DAILY_BACK_DAYS)
}

/// 스토어 실측 창의 상한(캘린더일) = 페이지 상한이 실제로 실어 나를 수 있는 폭.
/// `3페이지 × 500행 = 1,500 거래일 ≈ 2,100 캘린더일`. 이보다 넓은 결손은 한 레그로
/// 못 메우므로 창을 더 늘리는 대신 warn 을 남긴다 — 조용히 앞부분을 버리면
/// "`store_to` 는 오늘인데 가운데가 비었다"가 영구화되고 다음 방문이 그걸 못 본다.
const CATCH_UP_MAX_BACK_DAYS: i64 =
    UPDATE_DAILY_MAX_PAGES as i64 * STORE_ROWS_PER_PAGE * 7 / UPDATE_RUNS_PER_WEEK as i64;

/// 스토어 실측 창에 얹는 여유(캘린더일). `store_to` 는 마지막으로 **저장된** 봉이고
/// 그 다음 거래일부터가 결손이라, 연휴 한 번 정도는 덮고 시작한다.
const CATCH_UP_MARGIN_DAYS: i64 = 10;

/// D 레그 조회 창을 **스토어 실측으로** 정한다. 반환값은 `(창, 상한에 걸렸는가)`.
///
/// # 왜 회전 산술만으로는 부족한가
/// 회전 창([`cold_daily_back_days`])은 "설정대로 한 바퀴 돌았을 때"만 맞는다. 실제로는
/// 세 가지가 그 전제를 깬다:
///
/// 1. **레그 실패.** [`run_update`] 는 실패해도 `attempted` 를 되돌리지 않아 커서가
///    그 심볼을 지나간다. 되돌리면 영구 실패 심볼 하나가 12,203종 회전을 통째로
///    얼리므로 그쪽이 더 위험하다. 그래서 다음 방문이 한 바퀴 뒤인데 창이 딱 한 바퀴
///    폭이면, 실패한 방문이 덮었어야 할 구간에 다음 창이 **닿지 못한다.**
/// 2. **예산 절단.** 콜드가 잘리면 실효 회전이 설정값보다 길어진다(핫이 상한 64종까지
///    커지면 실효 508런 = 711 캘린더일까지 간다). 회전 창은 설정값 기준이라 고정이다.
/// 3. **컨테이너 정지.** 며칠 꺼져 있었으면 그만큼 통째로 밀린다.
///
/// 셋 다 "이 심볼에 마지막으로 저장한 봉이 언제인가"라는 **한 가지 관측 가능한 사실**로
/// 드러난다. 그래서 창을 `edate - store_to + 여유` 로 잡고 회전 창은 **하한**으로만
/// 쓴다. 스토어가 없으면(백필 시드 전) 하한 그대로다.
///
/// # 비용이 늘지 않는 이유
/// 창을 넓혀도 LS 는 **있는 행만** 주고 페이지 수는 행 수를 따른다. 정상 상태
/// (`store_to` = 어제)에서는 언제나 하한이 이겨 종전과 **완전히 같은 창**이다.
fn catch_up_back_days(floor_back_days: i64, store_to: Option<&str>, edate: &str) -> (i64, bool) {
    let Some((to, end)) = store_to
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y%m%d").ok())
        .zip(NaiveDate::parse_from_str(edate, "%Y%m%d").ok())
    else {
        return (floor_back_days, false);
    };
    let gap = (end - to).num_days();
    if gap <= 0 {
        return (floor_back_days, false);
    }
    let want = gap + CATCH_UP_MARGIN_DAYS;
    if want <= floor_back_days {
        return (floor_back_days, false);
    }
    (
        want.min(CATCH_UP_MAX_BACK_DAYS),
        want > CATCH_UP_MAX_BACK_DAYS,
    )
}

/// Bound historical isolation retries per run. Failed/unattempted entries
/// remain in the coordinate map; exceeding this work set never drops evidence.
const UPDATE_COLD_RETRY_MAX: usize = 64;

/// Daily families supported by cold ingestion.
fn cold_tier_periods() -> Vec<String> {
    ["D", "W", "M", "Y"].into_iter().map(String::from).collect()
}

/// 레그가 속한 티어. 예산이 모자랄 때 **핫이 먼저 끝나 있어야** 분봉 5일 신선도가
/// 지켜지므로, 실행 순서(핫 → 재시도 → 콜드)는 이 타입이 아니라
/// [`build_requested_update_legs`] 가 정한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum UpdateTier {
    Hot,
    /// 회전 순번으로 온 콜드 레그. **이 티어만 회전 커서를 전진시킨다.**
    Cold,
    /// 직전 런에서 실패해 **회전 순번과 무관하게** 한 번 더 도는 콜드 레그.
    /// 커서를 전진시키면 회전이 알파벳 앞쪽으로 되감기므로
    /// [`next_update_cursor`] 는 이 티어를 세지 않는다.
    ColdRetry,
    BoundaryCold,
}

impl UpdateTier {
    /// 콜드 스토어(회전 대상)를 건드리는 티어인가 — 실패 로그 등급과 재시도 큐
    /// 편입 여부가 이 술어를 따른다.
    fn is_cold(self) -> bool {
        matches!(self, Self::Cold | Self::ColdRetry | Self::BoundaryCold)
    }
}

/// 실행 단위 하나(종목 × 주기).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct UpdateLeg {
    symbol: UsSymbol,
    period: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    security_key: Option<String>,
    tier: UpdateTier,
    /// D 레그 조회 창(캘린더일). 티어마다 다르다.
    daily_back_days: i64,
    #[serde(default)]
    target_date: String,
    #[serde(default)]
    bucket_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    completion: Option<crate::candle_store::period_completion::PeriodCompletion>,
}

/// 이번 런의 범위. `cold_total` 은 회전 전체 크기(분모)이고 `cold` 는 이번 몫이다.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct UpdatePlan {
    hot: Vec<UsSymbol>,
    /// 직전 런에서 콜드 레그가 실패한 심볼(회전 순번 밖 1회 재시도).
    retry: Vec<UsSymbol>,
    cold: Vec<UsSymbol>,
    #[serde(default)]
    boundary_cold: Vec<UsSymbol>,
    cold_total: usize,
    rotation_days: usize,
}

#[cfg(test)]
pub(crate) fn test_update_manifest(
    plan: serde_json::Value,
    legs: serde_json::Value,
) -> (String, String) {
    let plan: UpdatePlan = serde_json::from_value(plan).unwrap();
    let legs: Vec<UpdateLeg> = serde_json::from_value(legs).unwrap();
    let coordinates = serde_json::to_vec(&legs).unwrap();
    (
        serde_json::to_string(&(plan, legs)).unwrap(),
        crate::calendar_contract::hash(&coordinates),
    )
}

/// Builds daily-family work before minutes. A frozen manifest is resumed as written.
#[cfg(test)]
fn update_periods() -> Vec<String> {
    // Default fixture expectation used by the legacy startup-admission test.
    ["D", "W", "M", "Y", "1m", "3m", "5m", "10m", "15m", "30m", "60m"]
        .into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
fn build_requested_update_legs(plan: &UpdatePlan, date: NaiveDate, minute_members: &[UsSymbol]) -> Vec<UpdateLeg> {
    // 그 날짜 봉이 저장 확정되는 순간을 관측 시각으로 고정하면 D 목표일 == date 다.
    let now = daily_storage_settled_at(date, "D");
    build_update_legs_for_periods(plan, date, minute_members, &["1m".into()], now)
}

fn build_update_legs_for_periods(
    plan: &UpdatePlan,
    target_date: NaiveDate,
    minute_members: &[UsSymbol],
    minutes: &[String],
    now_ts: i64,
) -> Vec<UpdateLeg> {
    // 분봉 캠페인 기준일은 ET 20:00(`full_session_settled_date`) 그대로 두고,
    // D 레그만 저장 확정된 마지막 평일로 분리한다. 정규 16:00 런에서는 둘이 같고,
    // 20:05~익일 09:29 ET 런에서는 D 가 하루 이르다.
    let daily_target = target_date.min(daily_storage_settled_date_naive(now_ts));
    let mut legs = vec![];
    let mut add = |symbol: &UsSymbol, period: &str, tier, daily_back_days| {
        let tf = if crate::candle_store::minute_ncnt(period).is_some() {
            "D"
        } else {
            period
        };
        let timeframe = crate::candle_expectations::Timeframe::parse(tf).expect("collection timeframe");
        let leg_target = if period == "D" { daily_target } else { target_date };
        // Catalog display metadata is never read by execution or observation.
        let mut slim = symbol.clone();
        slim.extra.clear();
        slim.source.clear();
        legs.push(UpdateLeg {
            completion: None,
            symbol: slim,
            period: period.into(),
            security_key: symbol.security_key.clone(),
            tier,
            daily_back_days,
            target_date: leg_target.to_string(),
            bucket_id: timeframe.label(leg_target),
        });
    };
    for sym in &plan.hot {
        for period in DAILY_PERIODS {
            add(sym, period, UpdateTier::Hot, UPDATE_HOT_DAILY_BACK_DAYS);
        }
    }
    let back = cold_daily_back_days(plan.rotation_days);
    for sym in &plan.retry {
        add(sym, "D", UpdateTier::ColdRetry, back);
    }
    for sym in &plan.cold {
        add(sym, "D", UpdateTier::Cold, back);
    }
    // Every cold member belongs to a due W/M/Y bucket, not only today's D slice.
    // These legs never move the D rotation cursor and resume from the manifest.
    for period in cold_tier_periods().into_iter().filter(|p| p != "D") {
        for sym in &plan.boundary_cold {
            add(sym, &period, UpdateTier::BoundaryCold, back);
        }
    }
    for sym in minute_members {
        for period in minutes {
            add(sym, period, UpdateTier::Hot, UPDATE_HOT_DAILY_BACK_DAYS);
        }
    }
    legs
}

/// Last fully execution-settled D rotation member. Isolated failures count only
/// after their retry state is durable; unattempted legs and retry/boundary tiers
/// never advance this cursor. Coverage is computed independently.
fn next_update_cursor(legs: &[UpdateLeg], attempted: usize, prev: &str) -> String {
    let mut cursor = prev.to_string();
    let mut idx = 0usize;
    while idx < legs.len() {
        let head = &legs[idx];
        let mut end = idx;
        while end < legs.len()
            && legs[end].tier == head.tier
            && legs[end].symbol.symbol == head.symbol.symbol
        {
            end += 1;
        }
        if head.tier == UpdateTier::Cold {
            if end <= attempted {
                cursor = head.symbol.symbol.clone();
            } else {
                break;
            }
        }
        idx = end;
    }
    cursor
}

/// 갱신기 전용 상태 파일 경로(`{data_root}/candle-store/_us_update.json`).
///
/// # 왜 `_us_progress.json` 과 나누는가
/// 그 파일은 백필의 **재개 체크포인트**다(`completed`/`resume_edate`/`budget_max`,
/// `main.rs` 부팅 재개가 읽는다). 갱신기가 같은 파일에 `total`/`done`/`periods` 를
/// 덮어쓰면 두 가지가 실제로 깨졌다:
/// 1. 백필 진행률(`done`/`total`)을 읽는 쪽(당시 keepalive cron — C3 에서 폐기, 지금은
///    상태 API)이 갱신 런이 갈아 끼운 분모를 백필의 것으로 오독한다.
/// 2. 컨테이너가 백필 도중 죽고 그 사이 갱신이 돌면, 부팅 재개가 복원하는
///    `periods`/`budget_max` 가 갱신 런의 값이 된다.
///
/// 그래서 갱신기는 자기 파일만 쓴다. 관측은 이 파일 + 시작/종료 로그다.
fn update_state_path(data_root: &str) -> PathBuf {
    store_dir(data_root).join("_us_update.json")
}

/// g3204 당일 D 레그의 종목별 durable retry. `retry_at`이 비면 20:00까지의
/// 유계 슬롯을 모두 쓴 terminal 관측이며, 다음 정규 런이 새 거래일 항목으로 교체한다.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UsDailyRetry {
    pub symbol: String,
    pub exchcd: String,
    pub exchange: String,
    pub trading_date: String,
    pub attempts: u32,
    pub first_seen_at: String,
    pub last_attempt_at: String,
    pub retry_at: String,
    /// bars | no_row | error | exhausted_no_row | exhausted_error
    pub outcome: String,
    pub provider_error_class: String,
    pub provider_error_message: String,
    /// `us_by_id_v1` life of the retried symbol; keeps a reused ticker's retry on
    /// its own coordinate across restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_key: Option<String>,
    /// BT #159: received LS response kept when only storage admission is Busy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_storage: Option<PendingDailyStorage>,
}

/// Bounded status summary; the immutable archive retains the previous summary
/// and full checkpoint, including its frozen denominator and outstanding intents.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CampaignSupersession {
    pub campaign_id: String,
    pub target_date: String,
    pub replacement_campaign_id: String,
    pub replacement_target_date: String,
    pub reason: String,
    pub settled_at: String,
    pub next_leg: usize,
    pub done: usize,
    pub errors: usize,
    pub legs_total: usize,
    pub archive_ref: String,
}

#[derive(Serialize, Deserialize)]
struct SupersededDailyCampaign {
    state: UsUpdateState,
    replacement_campaign_id: String,
    replacement_target_date: String,
    reason: String,
    settled_at: String,
}

/// 갱신기 상태 — 회전 커서(다음 런이 이어받는 유일한 값)와 **직전 런의 관측치**.
///
/// 관측치를 파일에 남기는 이유는 요구 4 다: "국장 배치와 겹쳤는가"를 로그 없이도
/// 10초 간격 폴링으로 답할 수 있어야 한다. `calls_used × 1.1초 = 이 런이 국장을
/// 밀어낸 시간`이고 그 값이 `domestic_delay_seconds` 다.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UsUpdateState {
    /// Last visited minute coordinate's symbol and period, independent of its bucket.
    #[serde(skip_serializing_if = "String::is_empty")]
    minute_cursor: String,
    /// Last minute coordinate dispatched by the shared current/carry rotation.
    /// Persisted so a restart continues the fair backlog sweep instead of
    /// restarting at the first symbol.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    minute_rotation_cursor: String,
    // Alternate the single minute slot when both current and carry work are due.
    carry_minute_first: bool,
    journal: parallel_update::Journal,
    /// Observation-only error. Never deserialize an error into writable state.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub load_error: Option<String>,
    pub campaign_id: String,
    pub superseded_count: u64,
    pub last_superseded: Option<CampaignSupersession>,
    /// First symbol still owed a visit after the previous campaign expired.
    #[serde(skip_serializing_if = "Option::is_none")]
    replacement_start_symbol: Option<String>,
    pub period_only: bool,
    pub period_exhausted:
        BTreeMap<String, crate::candle_store::period_completion::PeriodExhaustion>,
    pub boundary_plan: crate::candle_due::BoundaryPlan,
    pub denominator: Option<crate::candle_due::Denominator>,
    pub frozen_work_ref: String,
    /// N14-C immutable minute membership; it never changes D/W/M/Y scope.
    #[serde(default)]
    pub minute_cohort_manifest_ref: Option<String>,
    #[serde(skip)]
    frozen_plan: Option<UpdatePlan>,
    #[serde(skip)]
    frozen_legs: Vec<UpdateLeg>,
    pub next_leg: usize,
    pub resume_pending: bool,
    pub execution_settled: bool,
    pub coverage_complete: bool,
    pub unresolved_count: usize,
    pub rotation_window_seconds: u64,
    isolated: BTreeMap<String, incremental::Isolation>,
    inflight: Option<incremental::Isolation>,
    /// Execution-settled cold D cursor; failed coordinates remain in isolated.
    pub cursor: String,
    pub running: bool,
    /// 이번(또는 직전) 런의 대상 거래일.
    pub target_date: String,
    pub started_at: String,
    /// 발화 순간의 ET 벽시계 — 국장 배치 시각과 대조하는 값이다.
    pub started_at_et: String,
    pub updated_at: String,
    pub finished_at: Option<String>,
    pub elapsed_seconds: i64,
    /// 지금 도는 레그(`us:SYMBOL:period(tier)`).
    pub current: String,
    pub hot_symbols: usize,
    /// N14-C 1m membership count. It is separate from the daily hot tier.
    #[serde(default)]
    pub minute_symbols: usize,
    pub hot_periods: Vec<String>,
    pub cold_symbols: usize,
    /// 이번 런이 회전 밖에서 재시도한 실패 심볼 수.
    pub cold_retry_symbols: usize,
    pub cold_total: usize,
    pub cold_rotation_days: usize,
    /// 회전 한 바퀴의 **캘린더 길이**(= `cold_rotation_days` 런 × 주 5회 실동).
    /// 설정값(런 수)과 콜드 D 조회 창(캘린더일)의 단위가 다르다는 사실을 상태
    /// 파일에서도 보이게 한다.
    pub cold_rotation_calendar_days: i64,
    /// 콜드 D 레그 조회 창의 하한(캘린더일). 실제 창은 심볼별 `store_to` 로 넓어진다.
    pub cold_daily_back_days: i64,
    pub legs_total: usize,
    pub legs_attempted: usize,
    pub done: usize,
    pub errors: usize,
    /// 콜드 레그가 실패한 심볼 — **다음 런이 회전 밖에서 한 번 더 돈다.**
    /// 종전에는 `errors` 카운트만 남아 어느 심볼이었는지 사후 복구 대상조차
    /// 특정할 수 없었다.
    pub failed_cold: Vec<String>,
    /// Failed-leg diagnostics; durable retry authority is `isolated`.
    pub failed_legs: Vec<String>,
    /// 16:00 g3204 결과를 20:00 D-only 승격까지 추적하는 종목별 durable 원장.
    pub daily_retries: Vec<UsDailyRetry>,
    /// Parallel worker local: (symbol, trading_date) D retries already committed
    /// to canonical storage and therefore removed from the shared ledger.
    #[serde(skip)]
    pub(super) resolved_daily_retries: Vec<(String, String)>,
    /// Legacy wire name: actual `SYMBOL:trading_date` regular g3204 D evidence.
    /// It never proves all-session minute completeness.
    pub daily_no_trade_skips: Vec<String>,
    /// Absent means the old minute shortcut may have contributed to done.
    /// Additive progress compatibility, not a market/session storage schema.
    pub regular_zero_scope_checked: bool,
    /// Exact old frozen minute keys awaiting bounded reevaluation.
    pub regular_zero_rechecks: Vec<String>,
    pub daily_retry_running: bool,
    pub budget_max: u32,
    pub budget_left: i64,
    pub calls_used: i64,
    /// `calls_used × 1.1초` — LS 전역 직렬 게이트에서 국장을 밀어낸 시간.
    pub domestic_delay_seconds: f64,
    /// `finished` / `runaway_guard` / `consecutive_errors` / `no_ls_credentials` /
    /// `bad_target_date`. (`weekend_skip` 은 A3 주말 소급으로 삭제 — 대상이
    /// 주말일 수 없다.)
    pub stopped_because: String,
    /// BT #159: bounded auto-resume state after a daily-family Busy stop.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub daily_family_busy_retry_count: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub daily_family_busy_since: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_family_busy_next_retry_at: Option<String>,
    /// BT #159: one-time startup revival of Busy/WAL-exhausted daily retries.
    #[serde(default, skip_serializing_if = "is_false")]
    pub daily_busy_revival_done: bool,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub daily_busy_revived_count: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub daily_busy_revived_at: String,
    /// BT #164: start-stage failure reason visible through the update status API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// 갱신기 상태(디스크). 회전 커서의 정본이다.
pub fn current_update_state(data_root: &str) -> UsUpdateState {
    load_update_state(data_root, false)
}

pub(crate) fn period_update_state(root: &str) -> UsUpdateState {
    load_update_state(root, true)
}
fn load_update_state(root: &str, periods: bool) -> UsUpdateState {
    checked_update_state(root, periods).unwrap_or_else(|error| {
        // Observation only: retain snapshot diagnostics while explicitly marking
        // the view unavailable/incomplete. This view can never be saved.
        let mut st = std::fs::read(native_update_path(root, periods))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<UsUpdateState>(&bytes).ok())
            .unwrap_or_default();
        let manifest_error = error
            .chain()
            .any(|cause| cause.to_string() == "campaign_manifest_unavailable");
        st.running = true;
        st.resume_pending = true;
        st.execution_settled = false;
        st.coverage_complete = false;
        st.period_only = periods;
        st.load_error = Some(format!("{error:#}"));
        st.stopped_because = if manifest_error {
            format!("campaign_manifest_unavailable:{error:#}")
        } else {
            "journal_unavailable".into()
        };
        st
    })
}
/// All mutating entry points must propagate this error before any checkpoint,
/// campaign replacement or provider admission. Status has a separate error view.
fn checked_update_state(root: &str, periods: bool) -> Result<UsUpdateState> {
    let result = parallel_update::load(root, periods);
    load_alert::observe(root, periods, result.as_ref().err());
    if result.is_err() {
        update_metrics::early_exit("journal_unavailable");
    }
    result
}
fn native_update_path(root: &str, periods: bool) -> PathBuf {
    if periods {
        store_dir(root).join("_us_period_update.json")
    } else {
        update_state_path(root)
    }
}

pub(crate) fn recover_manual_retry(
    data_root: &str,
    native_key: &str,
    retry_id: &str,
    periods: bool,
) -> crate::coordinate_retry::NativeRetryRecovery {
    let Ok(state) = parallel_update::load(data_root, periods) else {
        return crate::coordinate_retry::NativeRetryRecovery::Unknown;
    };
    let item = state
        .inflight
        .as_ref()
        .filter(|item| incremental::key(&item.leg) == native_key)
        .or_else(|| state.isolated.get(native_key));
    let Some(item) = item else {
        return crate::coordinate_retry::NativeRetryRecovery::BeforeIntent;
    };
    let attempts_ls = u64::from(item.state.ls_attempts);
    let attempts_kis = u64::from(item.state.kis_attempts);
    if item.state.manual_retry_id.as_deref() == Some(retry_id) {
        return crate::coordinate_retry::NativeRetryRecovery::Active {
            attempts_ls,
            attempts_kis,
            not_before: item.state.next_retry_at.clone(),
        };
    }
    if item.state.last_manual_retry_id.as_deref() == Some(retry_id) {
        return crate::coordinate_retry::NativeRetryRecovery::Terminal {
            complete: item.state.coverage_state.is_complete()
                && item.state.coverage_state
                    != crate::candle_store::UpdateCoverageState::TargetRemoved,
            attempts_ls,
            attempts_kis,
            not_before: item.state.next_retry_at.clone(),
        };
    }
    crate::coordinate_retry::NativeRetryRecovery::BeforeIntent
}

fn save_update_state(data_root: &str, st: &UsUpdateState) {
    #[cfg(test)]
    DAILY_RETRY_SAVE_THREADS.lock().unwrap().entry(data_root.to_string()).or_default().push(std::thread::current().id());
    crate::candle_trash::checkpoint_scope(|| {
    let mut clean = st.clone();
    if let Err(e) = scrub_retired_update(data_root, &mut clean) { tracing::warn!("US checkpoint unavailable: {e}"); return; }
    let st = &clean;
    if st.load_error.is_some() {
        return;
    }
    crate::backfill_util::save_progress_json(&native_update_path(data_root, st.period_only), st);
    })
}

/// BT-UI-12: a resumed slice keeps the campaign's original `started_at` so
/// cumulative throughput stays honest. Checkpoints a previous resume
/// overwrote recover the earlier frozen denominator instant.
pub(crate) fn preserve_campaign_started_at(
    st: &mut UsUpdateState,
    resuming: bool,
    now: chrono::DateTime<Utc>,
) {
    if !resuming || st.started_at.is_empty() {
        st.started_at = now.to_rfc3339();
        st.started_at_et = et_wall_clock(now.timestamp());
        return;
    }
    let Some(frozen_at) = st
        .denominator
        .as_ref()
        .and_then(|d| chrono::DateTime::parse_from_rfc3339(&d.frozen_at).ok())
        .map(|at| at.with_timezone(&Utc))
    else {
        return;
    };
    let started = chrono::DateTime::parse_from_rfc3339(&st.started_at)
        .ok()
        .map(|at| at.with_timezone(&Utc));
    if started.is_none_or(|started| frozen_at < started) {
        st.started_at = frozen_at.to_rfc3339();
        st.started_at_et = et_wall_clock(frozen_at.timestamp());
    }
}

const DAILY_RETRY_ET_SLOTS: [(u32, u32); 7] = [
    (16, 5),
    (16, 15),
    (16, 30),
    (17, 0),
    (18, 0),
    (19, 0),
    (20, 0),
];

fn retry_slot_epoch(trading_date: &str, hh: u32, mm: u32) -> Option<i64> {
    NaiveDate::parse_from_str(trading_date, "%Y-%m-%d")
        .ok()?
        .and_hms_opt(hh, mm, 0)
        .map(us_session::local_naive_to_epoch)
}

fn next_daily_retry_at(trading_date: &str, now: i64, row_seen: bool) -> Option<i64> {
    let settle_at = NaiveDate::parse_from_str(trading_date, "%Y-%m-%d")
        .ok()
        .map(|date| daily_storage_settled_at(date, "D"));
    if row_seen {
        return settle_at.map(|settle_at| {
            if now < settle_at {
                // 중간 폴링 없이 익일 평일 09:30 ET 1회 승격만 대기한다.
                settle_at
            } else {
                // 장기 런이 정산 경계를 넘겼다면 즉시 승격한다.
                now + 1
            }
        });
    }
    let settle_at = settle_at?;
    DAILY_RETRY_ET_SLOTS
        .iter()
        .filter_map(|(hh, mm)| retry_slot_epoch(trading_date, *hh, *mm))
        .chain(std::iter::once(settle_at))
        .find(|candidate| *candidate > now)
}

fn retry_error_message(raw: &str) -> String {
    let compact = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = compact.to_ascii_lowercase();
    let cut = [
        "authorization",
        "access_token",
        "appsecret",
        "app_secret",
        "bearer ",
        "client_secret",
    ]
    .iter()
    .filter_map(|needle| lower.find(needle))
    .min()
    .unwrap_or(compact.len());
    let mut safe: String = compact[..cut].chars().take(240).collect();
    if cut < compact.len() {
        safe.push_str("[REDACTED]");
    }
    safe
}

fn retry_rfc3339(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|value| value.to_rfc3339())
        .unwrap_or_default()
}

fn upsert_daily_retry(
    st: &mut UsUpdateState,
    sym: &UsSymbol,
    trading_date: &str,
    row_seen: bool,
    error: Option<&str>,
    now: i64,
) {
    // 심볼당 열린 거래일 하나. 전일 terminal 관측은 새 거래일이 오면 교체된다.
    st.daily_retries
        .retain(|entry| entry.symbol != sym.symbol || entry.trading_date == trading_date);
    let entry = if let Some(existing) = st
        .daily_retries
        .iter_mut()
        .find(|entry| entry.symbol == sym.symbol && entry.trading_date == trading_date)
    {
        existing
    } else {
        st.daily_retries.push(UsDailyRetry {
            symbol: sym.symbol.clone(),
            exchcd: sym.exchcd.clone(),
            exchange: sym.exchange.clone(),
            security_key: sym.security_key.clone(),
            trading_date: trading_date.to_string(),
            first_seen_at: retry_rfc3339(now),
            ..Default::default()
        });
        st.daily_retries.last_mut().expect("just pushed")
    };
    if entry.security_key.is_none() {
        entry.security_key = sym.security_key.clone();
    }
    apply_daily_retry_outcome(entry, trading_date, row_seen, error, now);
}

fn apply_daily_retry_outcome(
    entry: &mut UsDailyRetry,
    trading_date: &str,
    row_seen: bool,
    error: Option<&str>,
    now: i64,
) {
    entry.attempts = entry.attempts.saturating_add(1);
    entry.last_attempt_at = retry_rfc3339(now);
    entry.outcome = if error.is_some() {
        "error"
    } else if row_seen {
        "bars"
    } else {
        "no_row"
    }
    .to_string();
    entry.provider_error_class = error.map(|_| "ls_g3204").unwrap_or("").to_string();
    entry.provider_error_message = error.map(retry_error_message).unwrap_or_default();
    entry.pending_storage = None;
    entry.retry_at = next_daily_retry_at(trading_date, now, row_seen)
        .map(retry_rfc3339)
        .unwrap_or_default();
    if entry.retry_at.is_empty() && !row_seen {
        entry.outcome = if error.is_some() {
            "exhausted_error"
        } else {
            "exhausted_no_row"
        }
        .to_string();
    }
}

fn update_target_already_complete(
    previous_target: &str,
    previous_stop: &str,
    previous_errors: usize,
    target: &str,
) -> bool {
    previous_target == target
        && matches!(previous_stop, "finished" | "target_already_complete")
        && previous_errors == 0
}

async fn run_update_with_trigger(state: Arc<EngineState>, max_calls: u32, trigger: &str) {
    if trigger == "period_resume_after_daily" {
        // A settled D may contain isolated gaps. Period slices must never reopen
        // that frozen campaign or overwrite its results through a daily early exit.
        run_period_after_daily(&state, max_calls).await;
    } else {
        run_update(state, max_calls).await;
    }
}

async fn run_update(state: Arc<EngineState>, max_calls: u32) {
    run_update_at(state, max_calls, Utc::now()).await;
}

async fn run_update_at(state: Arc<EngineState>, max_calls: u32, now: chrono::DateTime<Utc>) {
    // Admission failures must not consume a scheduled/startup request or rewrite
    // its frozen checkpoint. Keep the existing 30s loop responsible for retry.
    let admission_started = tokio::time::Instant::now();
    let permit =
        match crate::series_ledger_store::runtime_write_after_contention(&state.data_root).await {
            Ok(permit) => permit,
            Err(error) => {
                if error.kind != crate::series_ledger_store::ErrorKind::GenerationBusy {
                    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
                }
                crate::backfill_util::record_memory_startup_error(
                    &state.data_root,
                    crate::backfill_util::StartupTask::UsUpdate,
                    &format!("runtime_write: {error:#}"),
                );
                tracing::warn!("candle writer admission pending: {error}");
                update_metrics::early_exit("ledger_admission_pending");
                return;
            }
        };
    let started = now + chrono::Duration::from_std(admission_started.elapsed()).unwrap_or_default();
    drop(permit);
    crate::backfill_util::clear_memory_startup_error(
        &state.data_root,
        crate::backfill_util::StartupTask::UsUpdate,
    );
    run_daily_update(state.clone(), max_calls, started).await;
    if matches!(current_update_state(&state.data_root).stopped_because.as_str(),
        "boundary_not_due" | "target_already_complete")
    {
        run_period_after_daily(&state, max_calls).await;
    }
}

async fn run_period_after_daily(state: &Arc<EngineState>, max_calls: u32) {
    let Ok(daily) = checked_update_state(&state.data_root, false) else {
        return;
    };
    let eligible = daily.execution_settled
        || matches!(
            daily.stopped_because.as_str(),
            "boundary_not_due" | "target_already_complete" | "period_lane_pending"
        )
        || (daily.stopped_because == "window_exceeded"
            && daily_d_lane_complete(&state.data_root, &daily));
    if eligible {
        if let Err(error) = period_campaign_future(state, max_calls).await {
            tracing::warn!("us period campaign pending: {error:#}");
        }
    }
}

fn daily_d_lane_complete(root: &str, daily: &UsUpdateState) -> bool {
    if daily.frozen_work_ref.is_empty() {
        return daily.legs_total > 0 && daily.next_leg >= daily.legs_total;
    }
    match crate::candle_due::thaw_work::<(UpdatePlan, Vec<UpdateLeg>)>(
        root,
        &daily.frozen_work_ref,
    ) {
        Ok((_, legs)) => {
            let minute_start = legs
                .iter()
                .position(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some())
                .unwrap_or(legs.len());
            daily.next_leg >= minute_start
        }
        Err(_) => false,
    }
}

const D_LANE_PERIOD_SLICE_SECONDS: u64 = 300;

#[cfg(test)]
static D_LANE_SLICE_OVERRIDES: LazyLock<Mutex<HashMap<PathBuf, u64>>> =
    LazyLock::new(Default::default);

fn d_lane_slice_seconds(root: &str) -> Option<u64> {
    #[cfg(test)]
    if let Some(seconds) = D_LANE_SLICE_OVERRIDES
        .lock()
        .unwrap()
        .get(&crate::candle_store::collection_gate::canonical_root_path(root))
    {
        return Some(*seconds);
    }
    #[cfg(not(test))]
    let _ = root;
    env_bool("US_CANDLE_UPDATE_ENABLED", false).then_some(D_LANE_PERIOD_SLICE_SECONDS)
}

fn daily_pool_open(state: &EngineState) -> bool {
    state
        .ls_auth
        .as_ref()
        .and_then(|ls| ls.cached_collection_key_health(collection_tr("D")))
        .is_none_or(|keys| keys > 0)
}

fn has_due_daily_retry(st: &UsUpdateState, now: i64) -> bool {
    st.daily_retries
        .iter()
        .any(|retry| retry_due_at(&retry.retry_at, now))
}

fn record_period_campaign_error(root: &str, message: &str) -> Result<()> {
    let mut st = checked_update_state(root, true)?;
    st.period_only = true;
    st.running = false;
    st.resume_pending = true;
    st.stopped_because = format!("update_failed:{message}");
    st.finished_at = Some(Utc::now().to_rfc3339());
    save_update_state(root, &st);
    Ok(())
}

fn period_campaign_future<'a>(
    state: &'a Arc<EngineState>,
    max_calls: u32,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>> {
    Box::pin(period_completion::run_campaign(state, max_calls))
}

fn period_campaign_yield_future<'a>(
    state: &'a Arc<EngineState>,
    max_calls: u32,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>> {
    Box::pin(period_completion::run_campaign_yield(state, max_calls))
}

async fn run_period_slice_best_effort(state: &Arc<EngineState>, max_calls: u32) {
    match period_campaign_yield_future(state, max_calls).await {
        Ok(()) => {}
        Err(error) => {
            let message = format!("{error:#}");
            if !crate::candle_store::common_engine::is_generation_busy_error(&error)
                && !shutdown_gate::is_shutting_down(&state.data_root)
                && !shutdown_gate::automatic_collection_paused(&state.data_root)
            {
                if let Err(record_error) =
                    record_period_campaign_error(&state.data_root, &message)
                {
                    tracing::warn!(
                        "us period campaign failure checkpoint unavailable: {record_error:#}"
                    );
                }
            }
            tracing::warn!("us period campaign slice pending: {message}");
        }
    }
}

/// Called under the updater's exclusive task gate, after validating the old
/// frozen work. No provider execution is active here. CSV/WAL recovery remains
/// coordinate-owned: moving its checkpoint must never delete or rewrite a WAL.
fn prepare_daily_target(
    root: &str,
    st: &mut UsUpdateState,
    resuming: bool,
    started: chrono::DateTime<Utc>,
) -> Result<bool> {
    if st.period_only {
        return Ok(resuming);
    }
    let latest = full_session_settled_date(started.timestamp());
    if !resuming {
        st.target_date = latest;
        return Ok(false);
    }
    let old_date = NaiveDate::parse_from_str(&st.target_date, "%Y-%m-%d")?;
    let latest_date = NaiveDate::parse_from_str(&latest, "%Y-%m-%d")?;
    if old_date >= latest_date {
        return Ok(true);
    }
    // The caller owns the runtime permit for the entire daily update.
    let replacement_id = format!("us-equity-{latest}-{}", started.timestamp_millis());
    let settled_at = started.to_rfc3339();
    let reason = "target_behind_latest_settled";
    let mut archived = st.clone();
    archived.running = false;
    archived.resume_pending = false;
    archived.execution_settled = true;
    archived.coverage_complete = false;
    archived.stopped_because = "superseded".into();
    archived.finished_at = Some(settled_at.clone());
    archived.updated_at = settled_at.clone();
    // Archive first, then publish both the new campaign and its link in one
    // checkpoint. A crash before publication leaves the old checkpoint resumable;
    // after publication the new target prevents a second supersession.
    let archive_ref = crate::candle_due::freeze_work(
        root,
        &SupersededDailyCampaign {
            state: archived,
            replacement_campaign_id: replacement_id.clone(),
            replacement_target_date: latest.clone(),
            reason: reason.into(),
            settled_at: settled_at.clone(),
        },
    )?;
    let summary = CampaignSupersession {
        campaign_id: st.campaign_id.clone(),
        target_date: st.target_date.clone(),
        replacement_campaign_id: replacement_id.clone(),
        replacement_target_date: latest.clone(),
        reason: reason.into(),
        settled_at: settled_at.clone(),
        next_leg: st.next_leg,
        done: st.done,
        errors: st.errors,
        legs_total: st.legs_total,
        archive_ref,
    };
    let mut next = st.clone();
    // Preserve the exact old coordinate and its reserved attempt budgets. The
    // ordinary fair retry selector can recover it; never let one(new_leg) take
    // and discard a different old inflight coordinate. Existing Busy timers stay.
    if let Some(mut item) = next.inflight.take() {
        item.state
            .next_retry_at
            .get_or_insert_with(|| settled_at.clone());
        next.isolated.insert(incremental::key(&item.leg), item);
    }
    for item in next.isolated.values_mut() {
        if item.state.execution_state != crate::candle_store::UpdateExecutionState::Settled
            && !item.state.coverage_state.is_complete()
        {
            item.state
                .next_retry_at
                .get_or_insert_with(|| settled_at.clone());
        }
    }
    if let Some(leg) = st.frozen_legs.iter().take(st.next_leg).rev()
        .find(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some())
    {
        next.minute_cursor = minute_order_key(leg);
    }
    // Unvisited minute legs are not carried over: the replacement plan
    // re-freezes them from the minute cursor.
    next.campaign_id = replacement_id;
    next.target_date = latest;
    next.denominator = None;
    next.frozen_work_ref.clear();
    next.frozen_plan = None;
    next.replacement_start_symbol = st.frozen_legs.get(st.next_leg)
        .map(|leg| leg.symbol.symbol.clone());
    next.frozen_legs.clear();
    next.boundary_plan = Default::default();
    next.next_leg = 0;
    next.done = 0;
    next.errors = 0;
    next.legs_total = 0;
    next.legs_attempted = 0;
    next.current.clear();
    next.daily_no_trade_skips.clear();
    next.regular_zero_rechecks.clear();
    next.regular_zero_scope_checked = true;
    next.execution_settled = false;
    next.coverage_complete = false;
    // Also covers a crash before the replacement manifest is frozen: boot uses
    // running to resume daily planning, while the period stage stays gated.
    next.running = true;
    next.resume_pending = true;
    next.started_at = settled_at.clone();
    next.updated_at = settled_at;
    next.finished_at = None;
    next.stopped_because = "replacement_pending".into();
    next.superseded_count = next.superseded_count.saturating_add(1);
    next.last_superseded = Some(summary.clone());
    parallel_update::prune_unvisited_superseded_minute_carry(&mut next);
    parallel_update::sync_isolated_summary(&mut next);
    crate::backfill_util::write_atomic(&update_state_path(root), &serde_json::to_string(&next)?)?;
    *st = next;
    tracing::info!(event = "us_update_campaign_superseded", schema = 1,
        superseded_count = st.superseded_count,
        summary = %serde_json::to_string(&summary)?, "us daily campaign superseded");
    Ok(false)
}

fn replacement_is_pending(st: &UsUpdateState) -> bool {
    st.frozen_work_ref.is_empty()
        && st.last_superseded.as_ref().is_some_and(|previous| {
            previous.replacement_campaign_id == st.campaign_id
                && previous.replacement_target_date == st.target_date
        })
}

fn minute_order_key(leg: &UpdateLeg) -> String {
    format!("{}:{}", leg.symbol.symbol, leg.period)
}

fn plan_daily_update_work(
    root: &str,
    mut universe: Vec<UsSymbol>,
    target: NaiveDate,
    start_symbol: Option<&str>,
    minute_cursor: &str,
    now_ts: i64,
) -> Result<(UpdatePlan, Vec<UpdateLeg>)> {
    if let Some(symbol) = start_symbol {
        // The catalog is sorted; if the symbol was removed, start at its
        // successor. With no successor, the sorted order already wraps.
        let start = universe.partition_point(|member| member.symbol.as_str() < symbol);
        universe.rotate_left(start);
    }
    let plan = target_plan(universe);
    let minutes = minute_periods(root)?;
    let mut legs = build_update_legs_for_periods(&plan, target, &plan.hot, &minutes, now_ts);
    legs.retain(|leg| {
        leg.period == "D" || (crate::candle_store::minute_ncnt(&leg.period).is_some()
            && minute_leg_admitted(root, &leg.symbol.symbol, &leg.period))
    });
    let minute_start = legs.partition_point(|leg| leg.period == "D");
    let minute_legs = &mut legs[minute_start..];
    minute_legs.sort_by_key(minute_order_key);
    rotate_after(minute_legs, minute_order_key, minute_cursor);
    Ok((plan, legs))
}

async fn run_daily_update(state: Arc<EngineState>, max_calls: u32, started: chrono::DateTime<Utc>) {
    let campaign = match crate::candle_store::collection_gate::us_campaign(&state.data_root, None) {
        Ok(campaign) => campaign,
        Err(error) => {
            crate::backfill_util::record_memory_startup_error(
                &state.data_root,
                crate::backfill_util::StartupTask::UsUpdate,
                &format!("collector: {error:#}"),
            );
            return; // Scheduled request remains pending until campaign admission.
        }
    };
    crate::backfill_util::clear_memory_startup_error(
        &state.data_root,
        crate::backfill_util::StartupTask::UsUpdate,
    );
    DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
    let now = started.timestamp();
    let Ok(mut st) = checked_update_state(&state.data_root, false) else {
        return;
    };
    // 진행 중이던 옛 캠페인의 동결 분봉 코호트 참조(이 갱신기 자신의 것만). 재개는 그
    // 참조로 끝까지 가고, 새 캠페인은 참조 없이 수집 대상을 구성원으로 쓴다(C3).
    let minute_reference = st.minute_cohort_manifest_ref.clone();
    let legacy_regular_zero = !st.regular_zero_scope_checked && !st.daily_no_trade_skips.is_empty();
    let policy_resumed = st.isolated.values().any(|item| item.policy_retired_execution.is_some()
        && minute_leg_admitted(&state.data_root, &item.leg.symbol.symbol, &item.leg.period));
    let resume_requested = st.running || st.resume_pending || !st.regular_zero_rechecks.is_empty()
        || policy_resumed;
    if (legacy_regular_zero || !st.regular_zero_rechecks.is_empty())
        && (st.denominator.is_none() || st.frozen_work_ref.is_empty())
    {
        st.running = false;
        st.coverage_complete = false;
        st.execution_settled = false;
        st.stopped_because = "campaign_manifest_unavailable:legacy_regular_zero".into();
        let reason = st.stopped_because.clone();
        apply_update_startup_error(&mut st, &reason);
        save_update_state(&state.data_root, &st);
        update_metrics::early_exit("legacy_regular_zero_manifest_unavailable");
        return;
    }
    let resuming = (resume_requested || legacy_regular_zero)
        && st.denominator.is_some()
        && !st.frozen_work_ref.is_empty();
    if resuming {
        match crate::candle_due::thaw_work::<(UpdatePlan, Vec<UpdateLeg>)>(
            &state.data_root,
            &st.frozen_work_ref,
        ) {
            Ok((plan, legs)) => {
                if let Some(reference) = minute_reference.as_deref() {
                    let expected = match minute_cohort::load(&state.data_root, reference) {
                        Ok(manifest) => manifest.symbols.into_iter().collect::<HashSet<_>>(),
                        Err(error) => {
                            st.running = false;
                            st.coverage_complete = false;
                            st.execution_settled = false;
                            st.stopped_because = format!("campaign_manifest_unavailable:{error}");
                            let reason = st.stopped_because.clone();
                            apply_update_startup_error(&mut st, &reason);
                            save_update_state(&state.data_root, &st);
                            update_metrics::early_exit("minute_manifest_unavailable");
                            return;
                        }
                    };
                    let actual: HashSet<String> = legs
                        .iter()
                        .filter(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some())
                        .map(|leg| leg.symbol.symbol.clone())
                        .collect();
                    if actual != expected {
                        st.running = false;
                        st.coverage_complete = false;
                        st.execution_settled = false;
                        st.stopped_because =
                            "campaign_manifest_unavailable:frozen minute membership mismatch"
                                .into();
                        let reason = st.stopped_because.clone();
                        apply_update_startup_error(&mut st, &reason);
                        save_update_state(&state.data_root, &st);
                        update_metrics::early_exit("frozen_minute_membership_mismatch");
                        return;
                    }
                }
                if let Err(error) = incremental::admit_regular_zero_scope(&mut st, &legs) {
                    st.running = false;
                    st.coverage_complete = false;
                    st.execution_settled = false;
                    st.stopped_because = format!("campaign_manifest_unavailable:{error}");
                    let reason = st.stopped_because.clone();
                    apply_update_startup_error(&mut st, &reason);
                    save_update_state(&state.data_root, &st);
                    update_metrics::early_exit("regular_zero_scope_unavailable");
                    return;
                }
                st.frozen_plan = Some(plan);
                st.frozen_legs = legs;
            }
            Err(error) => {
                st.running = false;
                st.coverage_complete = false;
                st.execution_settled = false;
                st.stopped_because = format!("campaign_manifest_unavailable:{error}");
                let reason = st.stopped_because.clone();
                apply_update_startup_error(&mut st, &reason);
                save_update_state(&state.data_root, &st);
                update_metrics::early_exit("frozen_work_unavailable");
                return;
            }
        }
    }
    // Legacy inspection is required before clearing markers, but it is not a
    // resume request when every affected minute already has independent proof.
    // Keep real pending/running work and any newly admitted rechecks unchanged.
    let resuming = resuming && (resume_requested || !st.regular_zero_rechecks.is_empty());
    let previous_target = st.target_date.clone();
    let resuming = match prepare_daily_target(&state.data_root, &mut st, resuming, started) {
        Ok(resuming) => resuming,
        Err(error) => {
            record_update_startup_error(
                &state.data_root,
                &format!("campaign_replacement: {error:#}"),
            );
            tracing::warn!("us campaign replacement pending: {error:#}");
            update_metrics::early_exit("campaign_replacement_pending");
            return;
        }
    };
    let previous_stop = st.stopped_because.clone();
    let previous_errors = st.errors;
    st.running = false;
    preserve_campaign_started_at(&mut st, resuming, started);
    st.updated_at = started.to_rfc3339();
    st.finished_at = None;
    st.budget_max = max_calls;
    st.budget_left = max_calls as i64;
    st.calls_used = 0;
    st.domestic_delay_seconds = 0.0;
    if !resuming {
        st.done = 0;
        st.next_leg = 0;
        st.errors = 0;
    }
    st.coverage_complete = false;
    st.execution_settled = false;
    st.failed_legs.clear();
    if !resuming {
        st.daily_no_trade_skips.clear();
    }
    st.legs_attempted = 0;
    st.current = String::new();
    st.daily_retry_running = false;

    let target = st.target_date.clone();
    let regular_target = regular_daily_date(now);
    st.target_date = target.clone();
    let Ok(target_date) = NaiveDate::parse_from_str(&target, "%Y-%m-%d") else {
        tracing::warn!("us candle update: 거래일 파싱 실패({target}) — 이번 런 건너뜀");
        st.stopped_because = "bad_target_date".to_string();
        apply_update_startup_error(&mut st, "bad_target_date");
        st.finished_at = Some(Utc::now().to_rfc3339());
        save_update_state(&state.data_root, &st);
        update_metrics::early_exit("bad_target_date");
        return;
    };
    if !resuming {
        if st.isolated.values().all(|item| item.state.coverage_state.is_complete())
            && update_target_already_complete(&previous_target, &previous_stop, previous_errors, &target)
        {
            let Ok(mut previous) = checked_update_state(&state.data_root, false) else {
                return;
            };
            let scope_widened = || -> Result<bool> {
                let universe = target_universe(&state.data_root)?;
                let (_, legs) = plan_daily_update_work(&state.data_root, universe, target_date, None, "", now)?;
                let (_, frozen): (UpdatePlan, Vec<UpdateLeg>) =
                    crate::candle_due::thaw_work(&state.data_root, &previous.frozen_work_ref)?;
                let visited: HashSet<_> = frozen.iter().map(|leg| {
                    incremental::key(&incremental::normalized_legacy_leg(&previous, leg))
                }).collect();
                Ok(legs.iter().any(|leg| !visited.contains(&incremental::key(leg))))
            };
            let widened = state.ls_auth.is_some() && match scope_widened() {
                Ok(widened) => widened,
                Err(error) => {
                    tracing::warn!("US completed campaign preserved while current scope is unavailable: {error:#}");
                    false
                }
            };
            if !widened {
                // 기존 사용자 스토어에 남은 미정산 D 행은 이 캠페인이 이미
                // "완료"로 끝났더라도 정산 경계 뒤에서 한 번 덮어써야 한다.
                match target_universe(&state.data_root) {
                    Ok(universe) => {
                        if let Err(error) = enqueue_premature_daily_repairs_async(
                            &state.data_root,
                            &mut previous,
                            &universe,
                            now,
                        )
                        .await
                        {
                            tracing::warn!(
                                "US completed campaign: premature daily rescan failed: {error:#}"
                            );
                        }
                    }
                    Err(error) => tracing::warn!(
                        "US completed campaign: premature daily rescan unavailable: {error:#}"
                    ),
                }
                previous.running = false;
                previous.execution_settled = true;
                previous.stopped_because = "target_already_complete".into();
                parallel_update::sync_isolated_summary(&mut previous);
                save_update_state(&state.data_root, &previous);
                return;
            }
        }
        if !replacement_is_pending(&st) {
            st.campaign_id = format!("us-equity-{target}-{}", started.timestamp_millis());
        }
        st.boundary_plan = crate::candle_due::BoundaryPlan::load(
            &state.data_root,
            "regular",
            "regular",
            target_date,
            started,
        );
        st.boundary_plan.decisions.retain(|tf, _| tf == "D");
    }
    // `full_session_settled_date`가 같은 금요일을 가리키는 주말·연휴 재실행은 위의
    // durable 성공 상태로 차단한다. 첫 시도가 실패했거나 calendar가 unknown이면
    // 이 지점까지 와서 같은 target을 재시도하므로 catch-up 기회를 잃지 않는다.
    // NB1: 국장 캔들은 한투라 LS 를 쓰지 않으므로 KST 유휴창 제한은 없다 — 끝날 때까지 돈다.
    // LS 자격증명 **선점검**. 없으면 모든 레그가 `fetch_*` 안에서 bail! 하는데,
    // 그때는 이미 `attempted` 가 올라가 있어 커서가 콜드 한 바퀴 몫을 통째로
    // "방문했다"로 찍고 지나간다 — 한 번도 받지 못한 채로. 계획을 세우기 전에 끊는다.
    if !observe_ls_credentials(&state.data_root, "daily_update", state.ls_auth.is_some()) {
        st.stopped_because = "no_ls_credentials".to_string();
        apply_update_startup_error(&mut st, "credential_unavailable: no_ls_credentials");
        st.legs_total = 0;
        st.finished_at = Some(Utc::now().to_rfc3339());
        save_update_state(&state.data_root, &st);
        update_metrics::early_exit("no_ls_credentials");
        return;
    }
    write_bar_labeling_marker(&state.data_root);

    st.rotation_window_seconds = 0;
    let plan = if resuming {
        st.frozen_plan.clone().expect("resuming snapshot")
    } else {
        // 새 캠페인: 구성원 = 수집 대상 실효 집합, D·분봉 매일 전 종목(C3). 옛 동결
        // 코호트 참조는 여기서 놓는다(그 캠페인은 끝났다).
        st.minute_cohort_manifest_ref = None;
        let universe = match target_universe(&state.data_root) {
            Ok(symbols) => symbols,
            Err(error) => {
                tracing::warn!(
                    "us candle update: collection targets unavailable; skipping this run: {error:#}"
                );
                st.stopped_because = "collection_targets_unavailable".into();
                apply_update_startup_error(&mut st, &format!("collection_targets: {error:#}"));
                st.finished_at = Some(started.to_rfc3339());
                save_update_state(&state.data_root, &st);
                update_metrics::early_exit("collection_targets_unavailable");
                return;
            }
        };
        let (plan, legs) = match plan_daily_update_work(
            &state.data_root, universe.clone(), target_date,
            st.replacement_start_symbol.as_deref(), &st.minute_cursor, now,
        ) {
            Ok(work) => work,
            Err(error) => {
                record_update_startup_error(
                    &state.data_root,
                    &format!("minute_policy: {error:#}"),
                );
                tracing::warn!("US minute collection policy unavailable: {error:#}");
                return;
            }
        };
        let Ok(previous) = checked_update_state(&state.data_root, false) else {
            return;
        };
        if previous.target_date == target && !previous.journal.settled.is_empty() {
            st.journal = previous.journal;
            st.journal.campaign = st.campaign_id.clone();
            let overlap: HashSet<_> = legs.iter().map(incremental::key).collect();
            st.journal.settled.retain(|id, _| overlap.contains(id));
            st.journal.revision = 0;
            st.done = st.journal.settled.values().filter(|complete| **complete).count();
            parallel_update::project(&mut st, &legs);
        }
        st.frozen_legs = legs;
        st.minute_symbols = universe.len();
        if st.frozen_legs.is_empty() {
            st.stopped_because = if universe.is_empty() {
                "no_collection_targets"
            } else {
                "boundary_not_due"
            }
            .into();
            st.legs_total = 0;
            st.denominator = None;
            st.finished_at = Some(started.to_rfc3339());
            save_update_state(&state.data_root, &st);
            update_metrics::early_exit("no_collection_tasks");
            return;
        }
        let listing_validity_hash =
            match crate::candle_due::listing_validity_hash(&state.data_root, "us") {
                Ok(hash) => hash,
                Err(error) => {
                    if crate::candle_store::common_engine::is_generation_busy_error(&error) {
                        let legs = st.frozen_legs.clone();
                        if record_daily_family_busy(
                            &mut st,
                            &error.to_string(),
                            Utc::now().timestamp(),
                            &legs,
                        ) {
                            st.finished_at = None;
                            st.last_error = None;
                            save_update_state(&state.data_root, &st);
                            DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
                            update_metrics::early_exit("daily_family_busy_deferred");
                            return;
                        }
                        let reason = st.stopped_because.clone();
                        apply_update_startup_error(&mut st, &reason);
                        st.finished_at = Some(started.to_rfc3339());
                        save_update_state(&state.data_root, &st);
                        update_metrics::early_exit("daily_family_busy_exhausted");
                        return;
                    }
                    st.stopped_because = format!("listing_validity_unavailable:{error}");
                    let reason = st.stopped_because.clone();
                    apply_update_startup_error(&mut st, &reason);
                    st.finished_at = Some(started.to_rfc3339());
                    save_update_state(&state.data_root, &st);
                    update_metrics::early_exit("listing_validity_unavailable");
                    return;
                }
            };
        st.denominator = Some(crate::candle_due::Denominator {
            frozen_at: started.to_rfc3339(),
            universe_hash: crate::calendar_contract::hash(
                &serde_json::to_vec(&universe).expect("universe encoding"),
            ),
            // US has no separate NXT roster; an explicit empty map is the axis contract.
            roster_hashes: BTreeMap::new(),
            listing_validity_hash,
            coordinates_hash: crate::calendar_contract::hash(
                &serde_json::to_vec(&st.frozen_legs).expect("legs encoding"),
            ),
            coordinates_count: st.frozen_legs.len(),
        });
        st.frozen_plan = Some(plan.clone());
        match crate::candle_due::freeze_work(&state.data_root, &(&plan, &st.frozen_legs)) {
            Ok(hash) => {
                st.frozen_work_ref = hash;
                st.replacement_start_symbol = None;
            }
            Err(error) => {
                st.stopped_because = format!("campaign_manifest_unavailable:{error}");
                let reason = st.stopped_because.clone();
                apply_update_startup_error(&mut st, &reason);
                save_update_state(&state.data_root, &st);
                update_metrics::early_exit("freeze_work_failed");
                return;
            }
        }
        plan
    };
    let legs = st.frozen_legs.clone();
    campaign.freeze(legs.iter().map(|leg| leg.symbol.symbol.clone()));
    st.minute_symbols = legs
        .iter()
        .filter(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some())
        .map(|leg| leg.symbol.symbol.as_str())
        .collect::<HashSet<_>>()
        .len();
    let rotation_days = plan.rotation_days;
    let hot_periods: Vec<String> = legs.iter().map(|leg| leg.period.clone())
        .collect::<std::collections::BTreeSet<_>>().into_iter().collect();

    st.running = true;
    st.hot_symbols = plan.hot.len();
    st.hot_periods = hot_periods.clone();
    st.cold_symbols = plan.cold.len();
    st.cold_retry_symbols = plan.retry.len();
    st.cold_total = plan.cold_total;
    st.cold_rotation_days = rotation_days;
    st.cold_rotation_calendar_days = cold_rotation_calendar_days(rotation_days);
    st.cold_daily_back_days = cold_daily_back_days(rotation_days);
    st.legs_total = legs.len();
    st.stopped_because = String::new();
    st.last_error = None;
    crate::backfill_util::clear_memory_startup_error(
        &state.data_root,
        crate::backfill_util::StartupTask::UsUpdate,
    );
    parallel_update::sync_isolated_summary(&mut st);
    save_update_state(&state.data_root, &st);

    // 요구 4 — **시작 로그**. 종전에는 완료 로그만 있어서 "언제 시작했나 / 시작은
    // 했나"를 알 수 없었고, 국장 배치와 겹쳤는지도 사후에 재구성할 수 없었다.
    tracing::info!(
        "us candle update 시작(거래일 {target}, ET {}): 수집 대상 {}종 × {:?}(분봉 {}종) = {}레그, \
         operator call guard {}",
        st.started_at_et,
        plan.hot.len(),
        hot_periods,
        st.minute_symbols,
        legs.len(),
        call_guard_summary(max_calls),
    );

    let mut budget = RunBudget::new(max_calls);
    let mut executor = incremental::Production {
        state: &state,
        regular_target,
        weekend_now: None,
    };
    // Daily-family work retains its unbounded daily admission.
    let mut policy = incremental::Policy::unbounded();
    let minute_start = legs.iter().position(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some())
        .unwrap_or(legs.len());
    let has_minute_work = legs[minute_start..].iter()
        .chain(st.isolated.values()
            .filter(|item| !item.state.coverage_state.is_complete()).map(|item| &item.leg))
        .any(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some()
            && minute_leg_admitted(&state.data_root, &leg.symbol.symbol, &leg.period));
    if has_minute_work {
        let priority_result = async {
            let mut period_ran_for_due = false;
            if st.next_leg < minute_start {
                let paused_or_stopping = || {
                    shutdown_gate::automatic_collection_paused(&state.data_root)
                        || shutdown_gate::is_shutting_down(&state.data_root)
                };
                let slice_seconds = d_lane_slice_seconds(&state.data_root);
                let mut due = period_resume_due(&state.data_root, Utc::now().timestamp());
                if due && !paused_or_stopping() {
                    period_ran_for_due = true;
                    run_period_slice_best_effort(&state, max_calls).await;
                    due = period_resume_due(&state.data_root, Utc::now().timestamp());
                }
                if let Some(slice_seconds) = slice_seconds {
                    // Production schedule mode: never hold the shared updater gate
                    // for an unbounded D sweep. Yield to due daily retries or a new
                    // settlement day at the slice boundary.
                    loop {
                        if st.next_leg >= minute_start
                            || (!st.stopped_because.is_empty()
                                && st.stopped_because != "window_exceeded")
                            || paused_or_stopping()
                        {
                            break;
                        }
                        let slice_policy = incremental::Policy {
                            deadline: Some(
                                std::time::Instant::now()
                                    + std::time::Duration::from_secs(slice_seconds),
                            ),
                            delays: [
                                std::time::Duration::from_secs(60),
                                std::time::Duration::from_secs(300),
                            ],
                        };
                        parallel_update::run(&state.data_root, &mut st, &legs[..minute_start], &[],
                            &executor, &mut budget, &slice_policy).await?;
                        if st.next_leg >= minute_start {
                            break;
                        }
                        if st.stopped_because == "window_exceeded" {
                            let now_ts = Utc::now().timestamp();
                            if full_session_settled_date(now_ts).as_str()
                                > st.target_date.as_str()
                            {
                                break;
                            }
                            if daily_pool_open(&state) && has_due_daily_retry(&st, now_ts) {
                                break;
                            }
                            if period_resume_due(&state.data_root, now_ts) {
                                st.stopped_because.clear();
                                period_ran_for_due = true;
                                run_period_slice_best_effort(&state, max_calls).await;
                                continue;
                            }
                            st.stopped_because.clear();
                            continue;
                        }
                        if !st.stopped_because.is_empty() {
                            break;
                        }
                        if paused_or_stopping() {
                            break;
                        }
                        due = period_resume_due(&state.data_root, Utc::now().timestamp());
                        if due {
                            period_ran_for_due = true;
                            run_period_slice_best_effort(&state, max_calls).await;
                        }
                    }
                } else if !due {
                    parallel_update::run(&state.data_root, &mut st, &legs[..minute_start], &[],
                        &executor, &mut budget, &policy).await?;
                } else {
                    loop {
                        if st.next_leg >= minute_start
                            || !st.stopped_because.is_empty()
                            || paused_or_stopping()
                        {
                            break;
                        }
                        let slice_policy = incremental::Policy {
                            deadline: Some(
                                std::time::Instant::now()
                                    + std::time::Duration::from_secs(
                                        D_LANE_PERIOD_SLICE_SECONDS,
                                    ),
                            ),
                            delays: [
                                std::time::Duration::from_secs(60),
                                std::time::Duration::from_secs(300),
                            ],
                        };
                        parallel_update::run(&state.data_root, &mut st, &legs[..minute_start], &[],
                            &executor, &mut budget, &slice_policy).await?;
                        if st.next_leg >= minute_start {
                            break;
                        }
                        if st.stopped_because == "window_exceeded" {
                            st.stopped_because.clear();
                        } else if !st.stopped_because.is_empty() {
                            break;
                        }
                        if paused_or_stopping() {
                            break;
                        }
                        due = period_resume_due(&state.data_root, Utc::now().timestamp());
                        if !due {
                            parallel_update::run(&state.data_root, &mut st, &legs[..minute_start], &[],
                                &executor, &mut budget, &policy).await?;
                            break;
                        }
                        period_ran_for_due = true;
                        run_period_slice_best_effort(&state, max_calls).await;
                    }
                }
            }
            if st.stopped_because.is_empty()
                && !shutdown_gate::automatic_collection_paused(&state.data_root)
                && !shutdown_gate::is_shutting_down(&state.data_root)
            {
                retry_due_generation_busy_daily_legs(
                    &state.data_root,
                    &mut st,
                    &legs[..minute_start],
                    &mut executor,
                    &mut budget,
                    &policy,
                )
                .await?;
            }
            if st.next_leg >= minute_start && st.stopped_because.is_empty()
                && !shutdown_gate::automatic_collection_paused(&state.data_root) && !shutdown_gate::is_shutting_down(&state.data_root)
            {
                if period_ran_for_due {
                    if checked_update_state(&state.data_root, true)?.resume_pending {
                        run_period_slice_best_effort(&state, max_calls).await;
                    }
                    if checked_update_state(&state.data_root, true)?.resume_pending
                        && period_resume_due(&state.data_root, Utc::now().timestamp())
                    {
                        st.stopped_because = "period_lane_pending".into();
                    }
                } else {
                    period_campaign_future(&state, max_calls).await?;
                    if checked_update_state(&state.data_root, true)?.resume_pending {
                        st.stopped_because = "period_lane_pending".into();
                    }
                }
            }
            Ok::<(), anyhow::Error>(())
        }.await;
        let mut busy_auto_resume = false;
        if let Err(error) = priority_result {
            tracing::warn!("us daily-family collection pending: {error:#}");
            if crate::candle_store::common_engine::is_generation_busy_error(&error) {
                busy_auto_resume = record_daily_family_busy(
                    &mut st,
                    &format!("{error:#}"),
                    Utc::now().timestamp(),
                    &legs,
                );
            } else {
                st.stopped_because = format!("daily_family_pending:{error}");
            }
        }
        if !st.stopped_because.is_empty() || shutdown_gate::is_shutting_down(&state.data_root) {
            st.running = false;
            st.execution_settled = false;
            st.resume_pending = true;
            save_update_state(&state.data_root, &st);
            if matches!(st.stopped_because.as_str(), "period_lane_pending" | "window_exceeded" | "collectors_paused")
                || (busy_auto_resume && !shutdown_gate::is_shutting_down(&state.data_root))
            {
                DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
            } else if st.stopped_because.starts_with("daily_family_busy_exhausted") {
                DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
            }
            return;
        }
        if !current_generation_busy_leg(&st, &legs) && clear_daily_family_busy(&mut st) {
            save_update_state(&state.data_root, &st);
        }
    }
    if has_minute_work && env_bool("US_CANDLE_UPDATE_ENABLED", false) {
        // Yield the minute lane at the next existing D trigger. A high-volume
        // frozen minute manifest must not hold the updater lock into that run.
        let (hour, minute) = crate::backfill_util::parse_hhmm_or(
            &env_str("US_CANDLE_UPDATE_AT_ET", US_UPDATE_AT_ET_DEFAULT), US_UPDATE_AT_ET_DEFAULT_HM,
        );
        let next_daily = next_et_fire_after(started.timestamp(), hour, minute);
        let seconds = minute_lane_seconds(
            &state, next_daily, &st.daily_retries, Utc::now().timestamp(),
        ).await;
        policy.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(seconds));
    }
    let run_ok = match incremental::run(
        &state.data_root,
        &mut st,
        &legs,
        &mut executor,
        &mut budget,
        &policy,
    )
    .await
    {
        Ok(()) => true,
        Err(error) => {
            tracing::error!("us candle update stopped before losing durable progress: {error:#}");
            false
        }
    };
    if run_ok {
        if !has_minute_work && !shutdown_gate::automatic_collection_paused(&state.data_root) {
            run_period_after_daily(&state, max_calls).await;
        } else if st.resume_pending && st.stopped_because == "window_exceeded"
            && st.daily_retries.iter().any(|retry| retry_due_at(&retry.retry_at, Utc::now().timestamp()))
        {
            DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
        }
    }
    if current_generation_busy_leg(&st, &legs) {
        let shutdown = shutdown_gate::is_shutting_down(&state.data_root);
        if let Some(resumed) = rearm_daily_family_busy_after_run(
            &mut st,
            &legs,
            run_ok,
            shutdown,
            Utc::now().timestamp(),
        ) {
            save_update_state(&state.data_root, &st);
            if resumed {
                DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
            } else {
                DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
            }
        }
    } else {
        let normal_end = st.stopped_because.is_empty()
            || matches!(
                st.stopped_because.as_str(),
                "finished" | "partial_failures" | "target_already_complete"
            );
        if normal_end && clear_daily_family_busy(&mut st) {
            save_update_state(&state.data_root, &st);
        }
    }
    if st.stopped_because == "collectors_paused" {
        DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
    }
}

/// BT #159 r3: retry a due GenerationBusy D leg of the current campaign before
/// the remaining minute lane resumes, so a long minute backlog cannot starve it.
async fn retry_due_generation_busy_daily_legs<E: incremental::Executor>(
    root: &str,
    st: &mut UsUpdateState,
    daily_legs: &[UpdateLeg],
    executor: &mut E,
    budget: &mut RunBudget,
    policy: &incremental::Policy,
) -> Result<()> {
    let now = Utc::now().timestamp();
    let due: Vec<UpdateLeg> = daily_legs
        .iter()
        .filter_map(|leg| {
            let leg = incremental::normalized_legacy_leg(st, leg);
            let id = incremental::key(&leg);
            if st.journal.settled.get(&id).copied().unwrap_or(false) {
                return None;
            }
            let item = st.isolated.get(&id)?;
            if item.state.last_error_class != "generation_busy"
                || item.state.coverage_state.is_complete()
            {
                return None;
            }
            let timer_due = item
                .state
                .next_retry_at
                .as_deref()
                .is_some_and(|at| retry_due_at(at, now));
            let provider_due = item
                .busy_provider_retry_at
                .as_deref()
                .is_none_or(|at| retry_due_at(at, now));
            (timer_due && provider_due).then_some(leg)
        })
        .collect();
    for leg in due {
        if shutdown_gate::is_shutting_down(root)
            || shutdown_gate::automatic_collection_paused(root)
            || !st.stopped_because.is_empty()
            || budget.exhausted()
            || !policy.permits(std::time::Duration::ZERO)
        {
            break;
        }
        let coordinate = collection_gate::coordinate(root, &leg);
        let _coordinate = coordinate.lock_owned().await;
        let complete = incremental::one(root, st, &leg, executor, budget, policy).await?
            == incremental::Disposition::Settled(true);
        if complete {
            let id = incremental::key(&leg);
            if st.journal.campaign == st.campaign_id
                && !st.journal.settled.get(&id).copied().unwrap_or(false)
            {
                st.journal.settled.insert(id.clone(), true);
                st.done += 1;
            }
            st.failed_legs.retain(|failed| failed != &id);
            incremental::persist(root, st, budget)?;
        }
    }
    Ok(())
}

/// BT #159 r3: only a normally settled run may turn a Busy leg into the bounded
/// daily-family auto-resume. Pause, shutdown, breaker, budget stop and failed
/// runs keep their own stop reason and retry accounting.
fn rearm_daily_family_busy_after_run(
    st: &mut UsUpdateState,
    legs: &[UpdateLeg],
    run_ok: bool,
    shutting_down: bool,
    now: i64,
) -> Option<bool> {
    if !current_generation_busy_leg(st, legs)
        || !run_ok
        || shutting_down
        || !st.execution_settled
        || !matches!(
            st.stopped_because.as_str(),
            "" | "finished" | "partial_failures"
        )
    {
        return None;
    }
    Some(record_daily_family_busy(st, "GenerationBusy", now, legs))
}

/// A blocked D pool is re-observed at this cadence instead of holding the
/// update lock until the next regular D fire (up to a day).
pub(crate) const MINUTE_HEALTH_RECHECK_SECONDS: u64 = 30;

async fn minute_lane_seconds(
    state: &EngineState,
    next_daily: i64,
    retries: &[UsDailyRetry],
    now: i64,
) -> u64 {
    // A retry the shared D pool cannot admit (for example g3204 has zero healthy
    // keys) keeps its entry but never runs. It must not clamp the minute window
    // to zero and freeze the minute lane for as long as that outage lasts.
    let has_daily_retry = !retries.is_empty();
    let daily_retry_executable = match state.ls_auth.as_ref() {
        Some(ls) if has_daily_retry => ls.healthy_collection_keys(collection_tr("D")).await > 0,
        _ => false,
    };
    if has_daily_retry && !daily_retry_executable {
        return ((next_daily - now).max(0) as u64).min(MINUTE_HEALTH_RECHECK_SECONDS);
    }
    let next_priority = retries.iter()
        .filter_map(|retry| chrono::DateTime::parse_from_rfc3339(&retry.retry_at).ok())
        .map(|retry| retry.timestamp())
        .fold(next_daily, i64::min);
    (next_priority - now).max(0) as u64
}

fn retry_due_at(raw: &str, now: i64) -> bool {
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|value| value.timestamp() <= now)
        .unwrap_or(false)
}

/// BT #159: Busy stop auto-resume uses only these fixed constants (no config).
/// The 30s loop acts as the first interval; continued Busy backs off finitely
/// and becomes a visible failure after 24 consecutive hours.
const DAILY_FAMILY_BUSY_BACKOFF_SECS: [u64; 6] = [30, 60, 120, 300, 600, 1800];
const DAILY_FAMILY_BUSY_MAX_CONSECUTIVE_SECS: i64 = 24 * 60 * 60;

fn daily_family_busy_backoff(attempt: u32) -> u64 {
    let index = attempt.saturating_sub(1) as usize;
    DAILY_FAMILY_BUSY_BACKOFF_SECS[index.min(DAILY_FAMILY_BUSY_BACKOFF_SECS.len() - 1)]
}

fn earliest_generation_busy_retry_at(st: &UsUpdateState, legs: &[UpdateLeg]) -> Option<i64> {
    legs.iter()
        .filter_map(|leg| {
            let leg = incremental::normalized_legacy_leg(st, leg);
            let item = st.isolated.get(&incremental::key(&leg))?;
            if item.state.last_error_class != "generation_busy"
                || item.state.coverage_state.is_complete()
            {
                return None;
            }
            item.state
                .next_retry_at
                .as_deref()
                .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                .map(|at| at.timestamp())
        })
        .min()
}

/// Returns true when a retry is scheduled; false means the 24h visible failure.
fn record_daily_family_busy(
    st: &mut UsUpdateState,
    error: &str,
    now: i64,
    legs: &[UpdateLeg],
) -> bool {
    let since = if st.daily_family_busy_since.is_empty() {
        st.daily_family_busy_since = retry_rfc3339(now);
        now
    } else {
        chrono::DateTime::parse_from_rfc3339(&st.daily_family_busy_since)
            .map(|value| value.timestamp())
            .unwrap_or(now)
    };
    st.daily_family_busy_retry_count = st.daily_family_busy_retry_count.saturating_add(1);
    if now.saturating_sub(since) >= DAILY_FAMILY_BUSY_MAX_CONSECUTIVE_SECS {
        st.stopped_because = format!("daily_family_busy_exhausted:{error}");
        st.daily_family_busy_next_retry_at = None;
        return false;
    }
    let delay = daily_family_busy_backoff(st.daily_family_busy_retry_count);
    let mut retry_at = now + delay as i64;
    if let Some(leg_retry_at) = earliest_generation_busy_retry_at(st, legs) {
        retry_at = retry_at.max(leg_retry_at);
    }
    st.daily_family_busy_next_retry_at = Some(retry_rfc3339(retry_at));
    st.stopped_because = format!("daily_family_pending:{error}");
    true
}

fn current_generation_busy_leg(st: &UsUpdateState, legs: &[UpdateLeg]) -> bool {
    legs.iter().any(|leg| {
        let leg = incremental::normalized_legacy_leg(st, leg);
        st.isolated.get(&incremental::key(&leg)).is_some_and(|item| {
            item.state.last_error_class == "generation_busy"
                && !item.state.coverage_state.is_complete()
        })
    })
}

fn clear_daily_family_busy(st: &mut UsUpdateState) -> bool {
    let had_state = st.daily_family_busy_retry_count != 0
        || !st.daily_family_busy_since.is_empty()
        || st.daily_family_busy_next_retry_at.is_some();
    st.daily_family_busy_retry_count = 0;
    st.daily_family_busy_since.clear();
    st.daily_family_busy_next_retry_at = None;
    had_state
}

const DAILY_RETRY_FLUSH_BATCH: usize = 64;
const DAILY_RETRY_FLUSH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(test)]
pub(crate) static DAILY_RETRY_FLUSHES: LazyLock<std::sync::Mutex<HashMap<String, usize>>> =
    LazyLock::new(Default::default);

#[cfg(test)]
pub(crate) static DAILY_RETRY_SAVE_THREADS: LazyLock<std::sync::Mutex<HashMap<String, Vec<std::thread::ThreadId>>>> =
    LazyLock::new(Default::default);

#[cfg(test)]
pub(crate) static DAILY_RETRY_SHUTDOWN_SELECT_EXITS: LazyLock<std::sync::Mutex<HashMap<String, usize>>> =
    LazyLock::new(Default::default);

#[cfg(test)]
pub(crate) static DAILY_RETRY_CAPABILITIES_RESULT_EXITS: LazyLock<std::sync::Mutex<HashMap<String, usize>>> =
    LazyLock::new(Default::default);

/// `daily_retries` positions keyed by (symbol, trading_date) so promotion and
/// upsert are O(1). Removed entries are tombstoned and compacted at flush time;
/// the stored `Vec<UsDailyRetry>` order and schema are unchanged.
struct DailyRetryLedger {
    index: HashMap<(String, String), usize>,
    by_symbol: HashMap<String, Vec<usize>>,
    dead: HashSet<usize>,
}

impl DailyRetryLedger {
    fn new(entries: &[UsDailyRetry]) -> Self {
        let mut ledger = Self {
            index: HashMap::with_capacity(entries.len()),
            by_symbol: HashMap::new(),
            dead: HashSet::new(),
        };
        for (position, entry) in entries.iter().enumerate() {
            ledger.track(entry, position);
        }
        ledger
    }
    fn track(&mut self, entry: &UsDailyRetry, position: usize) {
        self.index
            .insert((entry.symbol.clone(), entry.trading_date.clone()), position);
        self.by_symbol.entry(entry.symbol.clone()).or_default().push(position);
    }
    fn remove(&mut self, symbol: &str, trading_date: &str) {
        if let Some(position) = self.index.remove(&(symbol.to_string(), trading_date.to_string())) {
            self.dead.insert(position);
        }
    }
    fn entry_mut<'a>(
        &mut self,
        st: &'a mut UsUpdateState,
        sym: &UsSymbol,
        trading_date: &str,
        now: i64,
    ) -> &'a mut UsDailyRetry {
        // 심볼당 열린 거래일 하나: 다른 거래일 항목은 교체된다.
        let others: Vec<String> = self
            .by_symbol
            .get(&sym.symbol)
            .into_iter()
            .flatten()
            .filter(|position| !self.dead.contains(position))
            .map(|position| st.daily_retries[*position].trading_date.clone())
            .filter(|date| date != trading_date)
            .collect();
        for date in others {
            self.remove(&sym.symbol, &date);
        }
        let key = (sym.symbol.clone(), trading_date.to_string());
        let position = match self.index.get(&key) {
            Some(position) => *position,
            None => {
                st.daily_retries.push(UsDailyRetry {
                    symbol: sym.symbol.clone(),
                    exchcd: sym.exchcd.clone(),
                    exchange: sym.exchange.clone(),
                    security_key: sym.security_key.clone(),
                    trading_date: trading_date.to_string(),
                    first_seen_at: retry_rfc3339(now),
                    ..Default::default()
                });
                let position = st.daily_retries.len() - 1;
                self.track(&st.daily_retries[position].clone(), position);
                position
            }
        };
        if st.daily_retries[position].security_key.is_none() {
            st.daily_retries[position].security_key = sym.security_key.clone();
        }
        &mut st.daily_retries[position]
    }
    fn upsert(
        &mut self,
        st: &mut UsUpdateState,
        sym: &UsSymbol,
        trading_date: &str,
        row_seen: bool,
        error: Option<&str>,
        now: i64,
    ) {
        let entry = self.entry_mut(st, sym, trading_date, now);
        apply_daily_retry_outcome(entry, trading_date, row_seen, error, now);
    }
    /// BT #159: Busy during storage is a deferral, not an attempt. Keep the
    /// fetched response in the existing retry record and schedule a bounded wait.
    fn storage_pending(
        &mut self,
        st: &mut UsUpdateState,
        sym: &UsSymbol,
        trading_date: &str,
        pending: PendingDailyStorage,
        error: &anyhow::Error,
        now: i64,
    ) {
        let entry = self.entry_mut(st, sym, trading_date, now);
        let index = pending.storage_busy_retries.saturating_sub(1) as usize;
        let delay = DAILY_STORAGE_PENDING_BACKOFF_SECS
            [index.min(DAILY_STORAGE_PENDING_BACKOFF_SECS.len() - 1)];
        entry.outcome = "storage_pending".into();
        entry.provider_error_class = "generation_busy".into();
        entry.provider_error_message = retry_error_message(&format!("{error:#}"));
        entry.retry_at = retry_rfc3339(now + delay as i64);
        entry.pending_storage = Some(pending);
    }
    /// Drops tombstones, preserving order, and rebuilds the index.
    fn compact(&mut self, st: &mut UsUpdateState) {
        if self.dead.is_empty() {
            return;
        }
        let dead = std::mem::take(&mut self.dead);
        let mut position = 0usize;
        st.daily_retries.retain(|_| {
            let keep = !dead.contains(&position);
            position += 1;
            keep
        });
        *self = Self::new(&st.daily_retries);
    }
}

/// Batched, non-blocking checkpoint writer for the daily retry loop. The 5MB
/// serialisation and atomic write run on the blocking pool; one write is in
/// flight at a time so checkpoints land in order.
struct DailyRetryFlusher {
    root: String,
    dirty: usize,
    last: std::time::Instant,
    pending: Option<tokio::task::JoinHandle<()>>,
}

impl DailyRetryFlusher {
    fn new(root: &str) -> Self {
        Self { root: root.to_string(), dirty: 0, last: std::time::Instant::now(), pending: None }
    }
    async fn changed(&mut self, ledger: &mut DailyRetryLedger, st: &mut UsUpdateState) {
        self.dirty += 1;
        let due = self.dirty >= DAILY_RETRY_FLUSH_BATCH || self.last.elapsed() >= DAILY_RETRY_FLUSH_INTERVAL;
        // A write still in flight absorbs further changes; they ride the next flush
        // instead of stalling dispatch behind the disk.
        if due && self.pending.as_ref().is_none_or(|handle| handle.is_finished()) {
            self.flush(ledger, st).await;
        }
    }
    async fn flush(&mut self, ledger: &mut DailyRetryLedger, st: &mut UsUpdateState) {
        if let Some(handle) = self.pending.take() {
            let _ = handle.await;
        }
        ledger.compact(st);
        let snapshot = st.clone();
        let root = self.root.clone();
        self.pending = Some(tokio::task::spawn_blocking(move || {
            save_update_state(&root, &snapshot);
            #[cfg(test)]
            {
                *DAILY_RETRY_FLUSHES.lock().unwrap().entry(root).or_default() += 1;
            }
        }));
        self.dirty = 0;
        self.last = std::time::Instant::now();
    }
    async fn finish(mut self, ledger: &mut DailyRetryLedger, st: &mut UsUpdateState) {
        self.flush(ledger, st).await;
        if let Some(handle) = self.pending.take() {
            let _ = handle.await;
        }
    }
}

enum DailyRetryFetchedResult {
    Stage(FetchedDailyStage),
    Pending(PendingDailyStorage),
}

/// One due retry after its LS stage: the coordinate lock stays with it until the
/// storage stage has finished, the TR slot does not (BT #67 R2).
struct DailyRetryFetched {
    retry: UsDailyRetry,
    sym: UsSymbol,
    attempt_now: i64,
    promote: bool,
    coordinate: tokio::sync::OwnedMutexGuard<()>,
    result: Result<DailyRetryFetchedResult>,
    unused: i64,
}

struct DailyRetryDone {
    retry: UsDailyRetry,
    sym: UsSymbol,
    attempt_now: i64,
    promoted: bool,
    result: Result<UpdatePeriodOutcome>,
    pending_storage: Option<PendingDailyStorage>,
}

enum DailyRetryEvent {
    Fetched(Box<DailyRetryFetched>),
    Committed(Box<DailyRetryDone>),
}

const DAILY_RETRY_SLICE_ITEMS: usize = 64;
const DAILY_RETRY_SLICE_SECS: u64 = 60;

#[cfg(test)]
static DAILY_RETRY_SLICE_OVERRIDES: std::sync::LazyLock<
    Mutex<HashMap<std::path::PathBuf, crate::backfill_util::UpdateSliceBudget>>,
> = std::sync::LazyLock::new(Default::default);

fn daily_retry_slice_budget(root: &str) -> crate::backfill_util::UpdateSliceBudget {
    #[cfg(test)]
    if let Some(budget) = DAILY_RETRY_SLICE_OVERRIDES
        .lock()
        .unwrap()
        .get(&crate::candle_store::collection_gate::canonical_root_path(root))
    {
        return *budget;
    }
    #[cfg(not(test))]
    let _ = root;
    crate::backfill_util::UpdateSliceBudget {
        max_items: Some(DAILY_RETRY_SLICE_ITEMS),
        max_duration: Some(std::time::Duration::from_secs(DAILY_RETRY_SLICE_SECS)),
    }
}

async fn run_due_daily_retries(state: Arc<EngineState>, max_calls: u32) {
    if !observe_ls_credentials(&state.data_root, "daily_retry", state.ls_auth.is_some()) {
        return;
    }
    let ls = state.ls_auth.as_ref().expect("credentials checked");
    let _regular = regular_update_mark(&state.data_root);
    let _observation = update_metrics::DailyRetryObservation::start();
    let Ok(campaign) = crate::candle_store::collection_gate::us_campaign(&state.data_root, None) else { return; };
    let _ledger_permit =
        match crate::series_ledger_store::runtime_write_after_contention(&state.data_root).await {
            Ok(permit) => permit,
            Err(error) => {
                tracing::warn!("candle writer admission pending: {error}");
                return;
            }
        };
    drop(_ledger_permit);
    let Ok(mut st) = checked_update_state(&state.data_root, false) else {
        return;
    };
    let now = Utc::now().timestamp();
    let due: Vec<UsDailyRetry> = st
        .daily_retries
        .iter()
        .filter(|entry| retry_due_at(&entry.retry_at, now))
        .cloned()
        .collect();
    campaign.freeze(due.iter().map(|s| s.symbol.clone()));
    if due.is_empty() {
        return;
    }
    st.daily_retry_running = true;
    parallel_update::sync_isolated_summary(&mut st);
    save_update_state(&state.data_root, &st);
    let budget = RunBudget::new(max_calls);
    let limited = budget.limited;
    let mut available = budget.remaining.max(0);
    let mut ledger = DailyRetryLedger::new(&st.daily_retries);
    let mut flusher = DailyRetryFlusher::new(&state.data_root);
    let lease = crate::backfill_util::UpdateRunLease::acquire(
        "us",
        &state.data_root,
        "us-daily-retry",
        None,
        &[],
        Some(daily_retry_slice_budget(&state.data_root)),
    );
    // A request already pending at entry (the tick starts this run deliberately
    // ahead of it) is not a reason to yield; one that arrives mid-run is.
    let pending_at_entry = DAILY_UPDATE_PENDING.load(Ordering::SeqCst);
    let mut pending: std::collections::VecDeque<UsDailyRetry> = due.into();
    // A symbol with a date in the pipeline (LS stage or storage stage) holds
    // back its other dates, so one symbol's dates never overlap.
    let mut inflight_symbols: HashSet<String> = HashSet::new();
    let mut fetch_workers = futures::stream::FuturesUnordered::new();
    let mut commit_workers = futures::stream::FuturesUnordered::new();
    let mut stop = false;
    let mut yielded_for_turn = false;
    let mut dispatched = 0usize;
    // Slots are taken here, before the worker is built, and the worker runs
    // inside `collection_gate::scope`: the worker never re-enters admission, so
    // the shared capabilities cache is only touched by this loop (BT #137).
    let changed = collection_gate::changed(&state.data_root);
    let mut ticket: Option<collection_gate::Ticket> = None;
    let mut blocked_since: Option<std::time::Instant> = None;
    loop {
        let notified = changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let mut slot_blocked = false;
        // Dispatch up to min(healthy keys, shared cap) concurrent LS stages; the
        // storage stage of a finished one runs behind them without a slot.
        while !stop && !pending.is_empty() {
            // 레그 직전 판정(§3.3): 수집 대상에서 빠진 종목의 D 재시도는 부르지 않고 지운다.
            let mut next = None;
            let mut removed = false;
            let mut i = 0;
            while i < pending.len() {
                if inflight_symbols.contains(&pending[i].symbol) {
                    i += 1;
                } else if us_leg_removed(&state.data_root, &pending[i].symbol).is_some() {
                    let gone = pending.remove(i).expect("indexed");
                    ledger.remove(&gone.symbol, &gone.trading_date);
                    removed = true;
                } else {
                    next = Some(i);
                    break;
                }
            }
            if removed {
                flusher.changed(&mut ledger, &mut st).await;
            }
            // Every remaining date belongs to a symbol still in the pipeline.
            let Some(idx) = next else { break };
            if (!pending_at_entry && DAILY_UPDATE_PENDING.load(Ordering::SeqCst))
                || lease.should_yield(dispatched).is_some()
            {
                yielded_for_turn = true;
                stop = true;
                break;
            }
            if limited && available <= 0 {
                break;
            }
            if shutdown_gate::is_shutting_down(&state.data_root) || shutdown_gate::automatic_collection_paused(&state.data_root) {
                stop = true;
                break;
            }
            // Admission maps an unavailable capabilities response to zero keys and
            // otherwise waits for the full leg window. Leave due entries untouched
            // when the shared g3204 pool cannot admit a retry.
            let healthy = tokio::select! {
                _ = shutdown_gate::wait_for_shutdown(&state.data_root) => {
                    #[cfg(test)]
                    {
                        *DAILY_RETRY_SHUTDOWN_SELECT_EXITS
                            .lock()
                            .unwrap()
                            .entry(state.data_root.clone())
                            .or_default() += 1;
                    }
                    stop = true;
                    break;
                }
                healthy = ls.healthy_collection_keys(collection_tr("D")) => healthy,
            };
            #[cfg(test)]
            {
                *DAILY_RETRY_CAPABILITIES_RESULT_EXITS
                    .lock()
                    .unwrap()
                    .entry(state.data_root.clone())
                    .or_default() += 1;
            }
            if healthy == 0 {
                tracing::warn!(path = "daily_retry", error_class = "coordinator_capacity_unavailable",
                    "us candle collection: provider_breaker");
                stop = true;
                break;
            }
            let concurrency = healthy.min(collection_gate::cap());
            let commit_cap = (concurrency * 2).max(2);
            if fetch_workers.len() >= concurrency || commit_workers.len() >= commit_cap {
                break;
            }
            let waiter = ticket.get_or_insert_with(|| collection_gate::Ticket::new(&state.data_root, "D"));
            let Some(slot) = waiter.enter(healthy) else {
                slot_blocked = true;
                break;
            };
            ticket = None;
            blocked_since = None;
            let retry = pending.remove(idx).expect("indexed");
            inflight_symbols.insert(retry.symbol.clone());
            dispatched += 1;
            let allowance = if limited {
                let free = concurrency.saturating_sub(fetch_workers.len()).max(1);
                (available / free as i64).max(1) as u32
            } else {
                0
            };
            available -= i64::from(allowance);
            let state = &state;
            fetch_workers.push(async move {
                let slot = slot;
                // Same coordinate lock as the sibling collectors: two trading dates of
                // one symbol may both be due, and must not run `D` concurrently.
                let retry_date = parse_target_date(&retry.trading_date)
                    .unwrap_or_else(|| Utc::now().with_timezone(&chrono_tz::America::New_York).date_naive());
                // Pre-key disk entries: adopt the life only when it is unambiguous.
                let security_key = retry.security_key.clone().or_else(|| {
                    match crate::us_ticker_identity::coords::detect_layout(&state.data_root) {
                        Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }) => {
                            crate::us_ticker_identity::coords::resolve_us_coordinate(
                                &state.data_root, &retry.symbol, None, retry_date, retry_date,
                            )
                            .ok()
                            .map(|resolved| resolved.security_key().as_str().to_owned())
                        }
                        _ => None,
                    }
                });
                let coordinate = crate::backfill_util::file_lock(
                    &collection_lock_path(&state.data_root, "D", &retry.symbol, security_key.as_deref(), retry_date, retry_date)
                        .with_extension("collection-lock"),
                )
                .lock_owned()
                .await;
                let sym = UsSymbol {
                    security_key,
                    symbol: retry.symbol.clone(),
                    exchcd: retry.exchcd.clone(),
                    exchange: retry.exchange.clone(),
                    active: true,
                    source: vec!["daily_retry".to_string()],
                    extra: BTreeMap::new(),
                };
                let attempt_now = Utc::now().timestamp();
                let settled_target = daily_storage_settled_date(attempt_now);
                let promote = settled_target.as_str() >= retry.trading_date.as_str();
                let storage_target = if promote {
                    retry.trading_date.clone()
                } else {
                    // 20:00 전에는 당일 D를 canonical store에 쓰지 않는다.
                    settled_target
                };
                let mut local_budget = RunBudget::new(allowance);
                let replay_pending = retry
                    .pending_storage
                    .clone()
                    .filter(|pending| pending.usable_for_replay(promote, &storage_target, attempt_now));
                let result = if let Some(pending) = replay_pending {
                    // BT #159: the response already arrived. Replay only its
                    // storage stage; the provider is not called again.
                    Ok(DailyRetryFetchedResult::Pending(pending))
                } else if shutdown_gate::is_shutting_down(&state.data_root) {
                    Err(shutdown_gate::ShuttingDown.into())
                } else {
                    collection_gate::scope(fetch_daily_period_stage(
                        state,
                        DailyStageRequest {
                            sym: &sym,
                            period: "D",
                            target_trading_date: &storage_target,
                            bucket_id: &storage_target,
                            observe_trading_date: Some(&retry.trading_date),
                            daily_back_days: UPDATE_HOT_DAILY_BACK_DAYS,
                            max_physical_attempts: None,
                            weekend_now: None,
                        },
                        &mut local_budget,
                    ))
                    .await
                    .map(DailyRetryFetchedResult::Stage)
                };
                // The LS stage is over: hand the TR slot back before storage work.
                drop(slot);
                let unused = if limited { local_budget.remaining.max(0) } else { 0 };
                DailyRetryFetched { retry, sym, attempt_now, promote, coordinate, result, unused }
            });
        }
        if stop {
            ticket = None;
        }
        let event = if slot_blocked && !stop {
            if fetch_workers.is_empty() && commit_workers.is_empty() {
                // Another US campaign holds the slots: wait within one leg budget.
                let started = *blocked_since.get_or_insert_with(std::time::Instant::now);
                if started.elapsed() >= backfill_leg_budget("D").0 {
                    tracing::warn!(path = "daily_retry", error_class = "coordinator_admission_wait",
                        "us candle collection: provider_breaker");
                    stop = true;
                    continue;
                }
                tokio::select! {
                    _ = &mut notified => {}
                    _ = shutdown_gate::wait_for_shutdown(&state.data_root) => stop = true,
                    _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => {}
                }
                continue;
            }
            tokio::select! {
                Some(fetched) = futures::StreamExt::next(&mut fetch_workers), if !fetch_workers.is_empty() =>
                    DailyRetryEvent::Fetched(Box::new(fetched)),
                Some(done) = futures::StreamExt::next(&mut commit_workers), if !commit_workers.is_empty() =>
                    DailyRetryEvent::Committed(Box::new(done)),
                _ = &mut notified => continue,
                _ = shutdown_gate::wait_for_shutdown(&state.data_root) => { stop = true; continue }
                _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => continue,
            }
        } else {
            tokio::select! {
                Some(fetched) = futures::StreamExt::next(&mut fetch_workers), if !fetch_workers.is_empty() =>
                    DailyRetryEvent::Fetched(Box::new(fetched)),
                Some(done) = futures::StreamExt::next(&mut commit_workers), if !commit_workers.is_empty() =>
                    DailyRetryEvent::Committed(Box::new(done)),
                else => break,
            }
        };
        let DailyRetryDone { retry, sym, attempt_now, promoted, result, pending_storage } = match event {
            DailyRetryEvent::Fetched(fetched) => {
                available += fetched.unused;
                let DailyRetryFetched { retry, sym, attempt_now, promote, coordinate, result, .. } = *fetched;
                match result {
                    Ok(input) => {
                        let state = &state;
                        commit_workers.push(async move {
                            let _coordinate = coordinate;
                            let (pending, weekend_admission) = match input {
                                DailyRetryFetchedResult::Stage(stage) => {
                                    let pending = PendingDailyStorage::from_stage(
                                        &stage,
                                        0,
                                        promote,
                                        attempt_now,
                                    );
                                    (pending, stage.weekend_admission)
                                }
                                DailyRetryFetchedResult::Pending(pending) => (pending, None),
                            };
                            let (result, pending) = commit_daily_storage_with_busy_retry(
                                state,
                                pending,
                                weekend_admission,
                            )
                            .await;
                            let promoted = pending.persisted_promotion(&retry.trading_date);
                            let pending_storage = result
                                .as_ref()
                                .err()
                                .filter(|error| crate::candle_store::common_engine::is_generation_busy_error(error))
                                .map(|_| pending);
                            DailyRetryDone {
                                retry,
                                sym,
                                attempt_now,
                                promoted,
                                result,
                                pending_storage,
                            }
                        });
                        continue;
                    }
                    Err(error) => {
                        drop(coordinate);
                        DailyRetryDone {
                            retry,
                            sym,
                            attempt_now,
                            promoted: false,
                            result: Err(error),
                            pending_storage: None,
                        }
                    }
                }
            }
            DailyRetryEvent::Committed(done) => *done,
        };
        inflight_symbols.remove(&retry.symbol);
        match result {
            Ok(outcome) if promoted && outcome.observed_target_row => {
                ledger.remove(&retry.symbol, &retry.trading_date);
                tracing::info!(
                    "us candle D retry 승격: {}/{} 익일 ET 09:30 정산 경계 이후 canonical 저장",
                    retry.symbol,
                    retry.trading_date
                );
            }
            Ok(outcome) => ledger.upsert(
                &mut st,
                &sym,
                &retry.trading_date,
                outcome.observed_target_row,
                None,
                attempt_now,
            ),
            Err(error)
                if error.is::<collection_gate::CollectorsPaused>()
                    || error.is::<shutdown_gate::ShuttingDown>() =>
            {
                stop = true;
                continue;
            }
            Err(error) if error.to_string() == "collection_window_exceeded" => {
                tracing::warn!(path = "daily_retry", error_class = "coordinator_admission_wait",
                    "us candle collection: provider_breaker");
                stop = true;
                continue;
            }
            Err(error)
                if crate::candle_store::common_engine::is_generation_busy_error(&error)
                    && pending_storage.is_some() =>
            {
                let mut pending = pending_storage.expect("checked pending storage");
                if let Err(raw_error) = pending.persist_provider_raws(&state.data_root) {
                    tracing::warn!(
                        "US daily retry preserved raw response inline: {raw_error:#}"
                    );
                }
                ledger.storage_pending(
                    &mut st,
                    &sym,
                    &retry.trading_date,
                    pending,
                    &error,
                    attempt_now,
                );
            }
            Err(error) => {
                let retry_error = error.to_string();
                ledger.upsert(
                    &mut st,
                    &sym,
                    &retry.trading_date,
                    false,
                    Some(&retry_error),
                    attempt_now,
                );
                if stop_on_ls_collection_error("daily_retry", error) {
                    stop = true;
                }
            }
        }
        flusher.changed(&mut ledger, &mut st).await;
    }
    st.daily_retry_running = false;
    flusher.finish(&mut ledger, &mut st).await;
    if yielded_for_turn && !pending.is_empty() {
        crate::backfill_util::mark_yielded_turn("us", &state.data_root);
    }
    drop(lease);
}

fn spawn_due_daily_retries(state: Arc<EngineState>, max_calls: u32) -> bool {
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "us_daily_retry");
    crate::backfill_util::spawn_exclusive(&UPDATE_RUNNING, run_due_daily_retries(state, max_calls))
}

/// 갱신 런 상호배제. **백필 락([`RUNNING`])과는 별개**다 — 락을 공유하면 백필이
/// 업데이터를 굶긴다(국장 2026-07-10 사고). 여기서 막는 것은 "갱신 대 갱신"뿐이다:
/// 예산을 키우면 한 런이 길어져 스케줄 발화와 수동 트리거가 겹칠 수 있고, 겹치면
/// 같은 레그를 두 번 사서 국장을 두 배로 민다.
static UPDATE_RUNNING: AtomicBool = AtomicBool::new(false);
// A missed trigger may precede any checkpoint. It is not a second execution
// lock; UPDATE_RUNNING still serializes daily, D retry and period work.
static DAILY_UPDATE_PENDING: AtomicBool = AtomicBool::new(false);

struct ManualUpdateGuard(&'static AtomicBool);
impl Drop for ManualUpdateGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub(crate) async fn manual_retry_preflight_at(
    state: &EngineState,
    descriptor: &crate::ingestion_coordinates::RetryDescriptor,
    _at: chrono::DateTime<Utc>,
) -> Result<crate::coordinate_retry::RetryPreflight> {
    anyhow::ensure!(!UPDATE_RUNNING.load(Ordering::SeqCst), "already_running");
    anyhow::ensure!(state.ls_auth.is_some(), "provider_unavailable");
    let _storage = crate::series_ledger_store::runtime_write_after_contention(&state.data_root)
        .await
        .map_err(|_| anyhow!("storage_unavailable"))?;
    anyhow::ensure!(
        descriptor.is_us_terminal() || descriptor.attempts_ls < 3,
        "attempts_exhausted"
    );
    Ok(crate::coordinate_retry::RetryPreflight::immediate(None))
}

pub(crate) async fn manual_retry_one_at(
    state: Arc<EngineState>,
    descriptor: &crate::ingestion_coordinates::RetryDescriptor,
    retry_id: &str,
    dispatch_now: chrono::DateTime<Utc>,
) -> Result<crate::coordinate_retry::NativeRetryOutcome> {
    UPDATE_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| anyhow!("already_running"))?;
    let _guard = ManualUpdateGuard(&UPDATE_RUNNING);
    // Manual retry reserves a durable LS-only call budget. Keep its initial and
    // final native checkpoint writes inside physical admission as well.
    let _retirement_guard = crate::series_ledger_store::runtime_write_after_contention(&state.data_root).await?;
    let _regular = regular_update_mark(&state.data_root);
    let fresh = crate::ingestion_coordinates::resolve_current_retry(
        &state.data_root,
        &descriptor.owner,
        &descriptor.campaign,
        &descriptor.coordinate_id,
        &descriptor.revision,
    )
    .map_err(|failure| anyhow!(failure.1))?;
    let mut st = checked_update_state(&state.data_root, fresh.owner == "us_period_incremental")?;
    anyhow::ensure!(
        st.campaign_id == fresh.campaign && st.frozen_work_ref.len() == 64,
        "coordinate_changed"
    );
    let (plan, legs): (UpdatePlan, Vec<UpdateLeg>) =
        crate::candle_due::thaw_work(&state.data_root, &st.frozen_work_ref)?;
    let _ = plan;
    let denominator = st
        .denominator
        .as_ref()
        .ok_or_else(|| anyhow!("coordinate_changed"))?;
    anyhow::ensure!(
        denominator.coordinates_count == legs.len()
            && denominator.coordinates_hash
                == crate::calendar_contract::hash(&serde_json::to_vec(&legs)?),
        "coordinate_changed"
    );
    let leg = legs
        .into_iter()
        .find(|leg| {
            incremental::key(leg) == fresh.native_key
                && leg.bucket_id == fresh.bucket_id
                && leg.target_date == fresh.target_date
                && leg.period == fresh.timeframe
                && leg.symbol.symbol == fresh.symbol
                && Some(leg.symbol.exchange.as_str()) == fresh.listing_exchange.as_deref()
        })
        .ok_or_else(|| anyhow!("coordinate_changed"))?;
    if crate::candle_store::minute_ncnt(&leg.period).is_some() {
        anyhow::ensure!(!shutdown_gate::paused(&state.data_root)
            && minute_leg_admitted(&state.data_root, &leg.symbol.symbol, &leg.period),
            MinuteCollectionUnavailable);
    }
    let native = incremental::key(&leg);
    let item = if st
        .inflight
        .as_ref()
        .is_some_and(|item| incremental::key(&item.leg) == native)
    {
        st.inflight.as_mut().unwrap()
    } else {
        st.isolated
            .get_mut(&native)
            .ok_or_else(|| anyhow!("coordinate_changed"))?
    };
    anyhow::ensure!(
        item.state
            .manual_retry_id
            .as_deref()
            .is_none_or(|value| value == retry_id),
        "already_running"
    );
    if item.state.manual_retry_id.is_none() {
        item.state.manual_retry_id = Some(retry_id.to_string());
        let ls_budget = if fresh.timeframe == "Y" { 1 } else { 24 };
        item.state.manual_retry_ls_remaining = Some(ls_budget);
        item.state.manual_retry_total_remaining = Some(ls_budget);
        item.state.manual_retry_ls_budget = u8::from(fresh.timeframe == "Y");
        if fresh.is_us_terminal() || matches!(fresh.timeframe.as_str(), "W" | "M" | "Y") {
            item.state.next_retry_at = None;
        }
    }
    crate::backfill_util::write_atomic(
        &native_update_path(&state.data_root, st.period_only),
        &serde_json::to_string(&st)?,
    )?;
    let regular_target = regular_daily_date(Utc::now().timestamp());
    let mut executor = incremental::Production {
        state: &state,
        regular_target,
        weekend_now: Some(dispatch_now.timestamp()),
    };
    let mut budget = RunBudget::new(24);
    let policy = incremental::Policy::unbounded();
    // N7S9 manual commands are admitted by UPDATE_RUNNING and their durable
    // per-command attempt budget, not the background collection capacity pool.
    // In particular, unavailable health telemetry must not hold the dispatcher
    // until the leg deadline. The coordinator still owns physical key/TR pacing
    // with intent reservation and outcome recording in one durable command.
    let disposition = collection_gate::scope(incremental::one_with_cycle_reset(
        &state.data_root,
        &mut st,
        &leg,
        &mut executor,
        &mut budget,
        &policy,
        true,
    ))
    .await;
    if matches!(disposition, Ok(incremental::Disposition::Deferred))
        && shutdown_gate::is_shutting_down(&state.data_root)
    {
        return Err(shutdown_gate::ShuttingDown.into());
    }
    // Manual repair never advances next_leg/done/rotation cursor.
    let terminal_item = if st
        .inflight
        .as_ref()
        .is_some_and(|item| incremental::key(&item.leg) == native)
    {
        st.inflight.as_mut().unwrap()
    } else {
        st.isolated
            .get_mut(&native)
            .ok_or_else(|| anyhow!("coordinate_changed"))?
    };
    let disposition = disposition?;
    let terminal = terminal_item.state.coverage_state.is_complete()
        || !matches!(disposition, incremental::Disposition::Deferred);
    if terminal {
        terminal_item.state.last_manual_retry_id = terminal_item.state.manual_retry_id.take();
    }
    crate::backfill_util::write_atomic(
        &native_update_path(&state.data_root, st.period_only),
        &serde_json::to_string(&st)?,
    )?;
    let item = st
        .isolated
        .get(&native)
        .or_else(|| {
            st.inflight
                .as_ref()
                .filter(|item| incremental::key(&item.leg) == native)
        })
        .ok_or_else(|| anyhow!("coordinate_changed"))?;
    // 레그 직전 판정으로 빠진 좌표는 받은 것이 아니다 — 정산으로 보고하지 않는다.
    let removed =
        item.state.coverage_state == crate::candle_store::UpdateCoverageState::TargetRemoved;
    let complete = item.state.coverage_state.is_complete() && !removed;
    let reason = if complete {
        None
    } else if removed {
        Some("not_collection_target".into())
    } else if item.policy_retired_execution.is_some() {
        Some("minute_collection_not_admitted".into())
    } else if matches!(disposition, incremental::Disposition::Deferred) {
        Some("budget_exhausted".into())
    } else if matches!(disposition, incremental::Disposition::Breaker) {
        Some("provider_unavailable".into())
    } else {
        Some("attempts_exhausted".into())
    };
    let state_name = if complete {
        "settled"
    } else if matches!(disposition, incremental::Disposition::Deferred) {
        "waiting"
    } else {
        "rejected"
    };
    let native_ref = format!(
        "native1:{}",
        hex::encode(Sha256::digest(serde_json::to_vec(&item.state)?))
    );
    Ok(crate::coordinate_retry::NativeRetryOutcome {
        state: state_name.into(),
        reason,
        not_before: item.state.next_retry_at.clone(),
        attempts_ls: u64::from(item.state.ls_attempts),
        attempts_kis: u64::from(item.state.kis_attempts),
        native_outcome_ref: Some(native_ref),
    })
}

/// 현재 프로세스의 미장 증분 실행 여부. 디스크 `UsUpdateState.running`은 재기동
/// 복구용 체크포인트이고, 이 값은 status가 실제 task 생존 여부를 구분하는 축이다.
pub fn update_is_running() -> bool {
    UPDATE_RUNNING.load(Ordering::SeqCst)
}

/// 증분 적재 시작(백그라운드). 백필 락과 무관하게 시작하고, **직전 갱신 런이 아직
/// 도는 중이면 건너뛴다**(false).
pub fn spawn_update(state: Arc<EngineState>, max_calls: u32) -> bool {
    spawn_update_with_trigger(state, max_calls, "external")
}

pub(crate) fn spawn_update_with_trigger(
    state: Arc<EngineState>,
    max_calls: u32,
    trigger: &'static str,
) -> bool {
    spawn_update_with_trigger_at(state, max_calls, trigger, Utc::now())
}

fn spawn_update_with_trigger_at(
    state: Arc<EngineState>,
    max_calls: u32,
    trigger: &'static str,
    now: chrono::DateTime<Utc>,
) -> bool {
    if matches!(trigger, "restart_daily" | "scheduled_et") {
        DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
    }
    let automatic = matches!(
        trigger,
        "restart_daily" | "scheduled_et" | "daily_resume_pending"
    );
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "us_update");
    let queued = tokio::time::Instant::now();
    let started = crate::backfill_util::spawn_exclusive(&UPDATE_RUNNING, async move {
        let _regular = regular_update_mark(&state.data_root);
        if automatic {
            let now = now + chrono::Duration::from_std(queued.elapsed()).unwrap_or_default();
            run_update_at(state, max_calls, now).await;
        } else {
            run_update_with_trigger(state, max_calls, trigger).await;
        }
    });
    if !started {
        update_metrics::trigger_skipped(
            trigger,
            update_metrics::DAILY_RETRY_ACTIVE.load(Ordering::SeqCst),
        );
        tracing::warn!("us candle update: 직전 갱신 런이 아직 도는 중 — 이번 트리거는 건너뛴다");
    }
    started
}

#[cfg(test)]
fn spawn_pending_daily_update(
    state: Arc<EngineState>,
    max_calls: u32,
    now: chrono::DateTime<Utc>,
) -> bool {
    let summary = daily_tick_summary(&state.data_root, false);
    spawn_pending_daily_update_with(state, max_calls, now, &summary)
}

fn spawn_pending_daily_update_with(
    state: Arc<EngineState>,
    max_calls: u32,
    now: chrono::DateTime<Utc>,
    summary: &DailyTickSummary,
) -> bool {
    if !DAILY_UPDATE_PENDING.load(Ordering::SeqCst) {
        return false;
    }
    if summary
        .daily_family_busy_next_retry_at
        .as_deref()
        .is_some_and(|next| !retry_due_at(next, now.timestamp()))
    {
        return false;
    }
    let max_calls = if summary.running || summary.resume_pending {
        summary.budget_max
    } else {
        max_calls
    };
    spawn_update_with_trigger_at(state, max_calls, "daily_resume_pending", now)
}

/// 딥닝 한 레그의 결과. **"자료 없음"과 "LS 가 edate 를 무시함"을 절대 같은 값으로
/// 접지 않는다** — 종전 구현이 둘을 `Ok((0,false))` 하나로 접어, 상장이 짧은 종목
/// 하나 때문에 유니버스 전체 딥닝이 영구 정지하고 관측되지 않은 브로커 동작이
/// "실측"으로 상태 API 에 나갔다.
enum DeepenOutcome {
    /// 봉을 받아 저장했다. 요청 상한보다 이른 봉이 실제로 왔으므로 이것 자체가
    /// "g3203 이 과거 edate 를 존중한다"의 실측 근거다.
    Advanced {
        /// 페이지 상한에 잘렸는가. 잘리면 가장 오래된 수신 봉이 **하루 중간**에
        /// 떨어지므로 다음 런이 커서를 하루 물리면 그 날 앞부분이 영구히 빠진다.
        truncated: bool,
    },
    /// LS 가 그 구간에 **자료 없음**(IGW40011 또는 0행)으로 답했다 = 그 종목의
    /// 히스토리 바닥. 이 종목·주기만 대상에서 빼고 다른 종목은 계속 판다.
    Bottomed { note: String },
    /// 봉은 왔는데 **전부 요청 상한보다 늦다** = LS 가 edate 를 무시했다.
    /// 이때만 P5 판정 후보다.
    EdateIgnored { note: String },
    /// 시드가 없어 팔 대상이 아니다.
    Skipped,
}

/// 야간 점진 딥닝 한 종목. "이미 받은 가장 오래된 날짜"부터 **뒤로** 판다 —
/// 매 밤 오늘부터 다시 페이징하면 20→30일 확장에 30일치 페이지가 든다.
///
/// **P5(미검증)**: g3203 이 과거 `edate` 를 존중하는지는 확인된 바 없다(국장 t8452 는
/// 구체 edate 가 에러다). 추측으로 진행하지 않고 **응답으로 판정**하되, 판정의 전제는
/// "봉이 왔다"이다 — 빈 응답은 상한 무시의 근거가 될 수 없다(빈 이터레이터에서
/// `any()` 는 언제나 거짓이다).
///
/// # 커서는 왜 날짜인가 (ts 커서를 쓰지 않는 이유)
/// g3203 의 `edate` 는 **날짜 단위**라 "이 날 13:47 이전"을 표현할 방법이 없다.
/// `cts_date`/`cts_time` 시작 커서를 추가하는 것은 문서에 없는 사용법이라
/// 추측 금지(CLAUDE.md 19) 대상이다. 그래서 절단이 났으면 커서를 물리지 않고
/// **같은 날짜를 다시** 요청한다 — 그 날 뒷부분은 upsert 로 멱등이고, 앞부분이
/// 채워진다. 낭비는 그 하루치(약 2.5페이지)로 한정된다.
async fn deepen_symbol(
    state: &EngineState,
    sym: &UsSymbol,
    ncnt: u32,
    period: &str,
    step_days: i64,
    resume_partial_day: bool,
    budget: &mut RunBudget,
) -> Result<DeepenOutcome> {
    crate::candle_provenance::scope(async {
        let Some((oldest, _newest)) = coverage(&state.data_root, period, &sym.symbol) else {
            // 시드가 없으면 딥닝 대상이 아니다(먼저 백필로 시드한다).
            return Ok(DeepenOutcome::Skipped);
        };
        let edate = if resume_partial_day {
            oldest.clone()
        } else {
            us_session::shift_yyyymmdd(&oldest, -1)
        };
        let sdate = us_session::shift_yyyymmdd(&edate, -step_days);
        let pages = budget.page_limit(minute_seed_pages(step_days as u32 / 2 + 1));
        let (guard, meter) = leg_guard(period, budget.walk_call_limit());
        let fetched = fetch_minute(
            state,
            sym,
            ncnt,
            &sdate,
            &edate,
            Some(&sdate),
            None,
            None,
            pages,
            &guard,
        )
        .await;
        budget.spend_calls(meter.load(std::sync::atomic::Ordering::Relaxed));
        let fetched = fetched?;
        match classify_deepen_response(&fetched, &edate) {
            DeepenVerdict::Empty { genuine } => {
                // **여기가 종전 구현이 접어 버린 갈림길이다.** 빈 응답은 실패가 아니라
                // 정상 종료 경로다(`ls_rest::OverseasPageOutcome::NoData` → `genuine_empty`).
                // 그 사실을 그대로 기록하고 이 종목만 뺀다.
                let why = if genuine {
                    "LS 가 자료 없음(IGW40011 또는 0행)으로 응답"
                } else {
                    "응답에 봉이 0개(페이지 소진 전 종료)"
                };
                Ok(DeepenOutcome::Bottomed {
                    note: format!(
                        "{} {period}: 요청 [{sdate}, {edate}] 에 {why} — 히스토리 바닥으로 보고 \
                     이 종목·주기만 딥닝에서 뺀다.",
                        sym.symbol
                    ),
                })
            }
            DeepenVerdict::EdateIgnored { rows, min_local } => Ok(DeepenOutcome::EdateIgnored {
                note: format!(
                    "{} {period}: 요청 edate={edate} 인데 응답 {rows}봉의 최소 local_date 가 \
                 {min_local} (요청 상한보다 이른 봉 0개)",
                    sym.symbol
                ),
            }),
            DeepenVerdict::Honored => {
                let bars = settled_store_bars(&fetched.candles, period, Utc::now().timestamp());
                if !bars.is_empty() {
                    merge_write_for_symbol(&state.data_root, period, sym, &bars).await?;
                }
                Ok(DeepenOutcome::Advanced {
                    truncated: fetched.truncated,
                })
            }
        }
    })
    .await
}

/// [`classify_deepen_response`] 의 결과 — I/O 없는 순수 판정이라 테스트가 고정한다.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DeepenVerdict {
    /// 응답에 봉이 0개. `genuine` 이면 LS 가 "자료 없음"이라고 말한 것이다.
    Empty { genuine: bool },
    /// 봉은 왔는데 전부 요청 상한보다 늦다.
    EdateIgnored { rows: usize, min_local: String },
    /// 요청 상한보다 이른 봉이 실제로 왔다.
    Honored,
}

/// 딥닝 응답 판정. **빈 응답과 "상한 무시"를 절대 같은 값으로 접지 않는다** —
/// 빈 이터레이터에서 `any()` 는 언제나 거짓이므로, 종전 구현은 상장 이력이 짧은
/// 종목 하나의 정상 응답을 "LS 가 과거 edate 를 무시했다"는 브로커 동작 주장으로
/// 바꿔 유니버스 전체 딥닝을 영구히 껐다.
pub(crate) fn classify_deepen_response(fetched: &OverseasChartFetch, edate: &str) -> DeepenVerdict {
    if fetched.candles.is_empty() {
        return DeepenVerdict::Empty {
            genuine: fetched.genuine_empty,
        };
    }
    if fetched
        .candles
        .iter()
        .any(|c| c.local_date.as_str() <= edate)
    {
        return DeepenVerdict::Honored;
    }
    DeepenVerdict::EdateIgnored {
        rows: fetched.candles.len(),
        min_local: fetched
            .candles
            .iter()
            .map(|c| c.local_date.as_str())
            .min()
            .unwrap_or("-")
            .to_string(),
    }
}

/// P5 킬 스위치를 세워도 되는가 — **서로 다른 종목** 개수로 판정한다.
/// 키는 `SYMBOL:period` 이므로 같은 종목의 여러 주기는 1로 센다.
pub(crate) fn should_latch_edate_ignored(observed: &BTreeMap<String, String>) -> bool {
    let symbols: std::collections::BTreeSet<&str> = observed
        .keys()
        .filter_map(|k| k.split(':').next())
        .collect();
    symbols.len() >= DEEPEN_EDATE_IGNORED_MIN_SYMBOLS
}

/// 수동 P5 판별 런에서만 유니버스를 결정적으로 줄인다. 상시 스케줄러는 `None`을
/// 넘기므로 활성 종목 전체를 계속 돌고, probe는 알파벳순 앞 N종만 건드린다.
/// `max_calls`만 줄이면 첫 종목이 여러 페이지를 소비해 **서로 다른 2종목** 판정에
/// 닿지 못할 수 있으므로 호출 수 상한과 종목 수 상한은 별개 계약이다.
fn limit_deepen_probe_symbols(
    mut symbols: Vec<UsSymbol>,
    probe_symbols: Option<usize>,
) -> Vec<UsSymbol> {
    if let Some(limit) = probe_symbols {
        symbols.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        symbols.truncate(limit.max(1));
    }
    symbols
}

fn prepare_deepen_progress(
    mut progress: UsProgress,
    symbol_count: usize,
    periods: Vec<String>,
    max_calls: u32,
) -> UsProgress {
    progress.running = true;
    progress.mode = "deepen".to_string();
    progress.errors = 0;
    progress.symbols = symbol_count;
    progress.total = symbol_count.saturating_mul(periods.len());
    progress.done = 0;
    progress.periods = periods;
    progress.source_bottom.clear();
    progress.current.clear();
    progress.stopped_because.clear();
    progress.budget_max = max_calls;
    progress.budget_left = max_calls as i64;
    progress.started_at = Utc::now().to_rfc3339();
    progress.finished_at = None;
    progress
}

async fn run_deepen(
    state: Arc<EngineState>,
    max_calls: u32,
    reset_probe: bool,
    probe_symbols: Option<usize>,
    campaign: crate::candle_store::collection_gate::UsCampaign,
    automatic: bool,
) {
    if !observe_ls_credentials(&state.data_root, "deepen", state.ls_auth.is_some()) {
        return;
    }
    DEEPEN_ACTIVE.store(true, Ordering::SeqCst);
    let _active = ManualUpdateGuard(&DEEPEN_ACTIVE);
    let _ledger_permit =
        match crate::series_ledger_store::runtime_write_after_contention(&state.data_root).await {
            Ok(permit) => permit,
            Err(error) => {
                if automatic && error.kind == crate::series_ledger_store::ErrorKind::GenerationBusy {
                    DEEPEN_PENDING.store(true, Ordering::SeqCst);
                }
                tracing::warn!("candle writer admission pending: {error}");
                return;
            }
        };
    drop(_ledger_permit);
    let mut progress_before = load_progress(&state.data_root);
    if reset_probe {
        // **되돌릴 수 있는 판정.** 한 번의 오판이 손으로 JSON 을 고쳐야만 풀리는
        // 상태가 되면 안 된다(그 상태가 실제로 유니버스 전체를 멈췄다).
        tracing::warn!(
            "us candle deepen: reset_probe — P5 판정({:?})과 바닥/절단 표식을 지우고 다시 잰다. 종전 근거: {}",
            progress_before.deepen_past_edate_supported,
            progress_before.deepen_note
        );
        progress_before.deepen_past_edate_supported = None;
        progress_before.deepen_note = String::new();
        progress_before.deepen_edate_ignored.clear();
        progress_before.deepen_bottomed.clear();
        progress_before.deepen_partial_day.clear();
        progress_before.deepen_cursor.clear();
        save_progress(&state.data_root, &progress_before);
    }
    if progress_before.deepen_past_edate_supported == Some(false) {
        tracing::info!(
            "us candle deepen: g3203 이 과거 edate 를 무시한다고 기록돼 있어 건너뜀 — {}",
            progress_before.deepen_note
        );
        return;
    }
    // 목표 깊이. **LS 가 실제로 주는 것은 약 94 거래일뿐이다**([`MINUTE_FLOOR_DATE`]
    // 문서의 2026-08-16 프로브). 그래서 252 를 넣어도 각 종목은 보관 하한에서
    // `DeepenOutcome::Bottomed`(200 + 0행)로 스스로 멈추고 다시 시도하지 않는다 —
    // 목표를 못 채우는 것이 결함이 아니라, 그 지점부터 스토어 깊이가 LS 보관을
    // 넘어서기 시작한다는 뜻이다(그것이 딥닝의 목적이다).
    let target_days = env_u32("US_CANDLE_DEEPEN_TARGET_DAYS", 252) as i64;
    let step_days = env_u32("US_CANDLE_DEEPEN_STEP_DAYS", 10) as i64;
    // 딥닝 구성원 = 수집 대상(C3). 진행 중이던 옛 백필 캠페인이 동결 코호트 참조를
    // 쥐고 있으면 그 참조가 끝날 때까지 같은 구성원을 쓴다. 참조를 잃었으면 다른
    // 집합으로 대체하지 않고 호출 전에 멈춘다.
    let cohort = match progress_before.minute_cohort_manifest_ref.clone() {
        None => match target_universe(&state.data_root) {
            Ok(symbols) => symbols,
            Err(error) => {
                tracing::warn!("us candle deepen: collection targets unavailable; skipping this run: {error:#}");
                return;
            }
        },
        Some(reference) => {
            let catalog = match read_universe_manifest(&state.data_root) {
                Ok(symbols) => symbols,
                Err(error) => {
                    tracing::warn!("us candle deepen: catalog unavailable; skipping this run: {error:#}");
                    return;
                }
            };
            match minute_cohort::resolve(&state.data_root, &reference, &catalog) {
                Ok(symbols) => symbols,
                Err(error) => {
                    progress_before.running = false;
                    progress_before.stopped_because = format!("campaign_manifest_unavailable:{error}");
                    progress_before.finished_at = Some(Utc::now().to_rfc3339());
                    save_progress(&state.data_root, &progress_before);
                    return;
                }
            }
        }
    };
    let symbols = limit_deepen_probe_symbols(cohort, probe_symbols);
    campaign.freeze(symbols.iter().map(|s| s.symbol.clone()));
    if let Some(limit) = probe_symbols {
        tracing::warn!(
            "us candle deepen: 수동 P5 probe 범위 {}종(요청 상한 {limit}) — 상시 스케줄러 범위에는 영향 없음",
            symbols.len()
        );
    }
    let periods = match minute_periods(&state.data_root) {
        Ok(periods) => periods,
        Err(error) => {
            tracing::warn!("us candle deepen: minute policy unavailable: {error:#}");
            return;
        }
    };
    let mut budget = RunBudget::new(max_calls);
    let mut progress =
        prepare_deepen_progress(progress_before, symbols.len(), periods.clone(), max_calls);
    save_progress(&state.data_root, &progress);

    let today = us_session::today_local_yyyymmdd();
    let floor = us_session::shift_yyyymmdd(&today, -(target_days * 7 / 5 + 30));
    let mut last_checkpoint = tokio::time::Instant::now() - std::time::Duration::from_secs(5);
    let mut deepened = 0usize;
    let mut seeds: Vec<_> = periods.iter()
        .filter_map(|period| crate::candle_store::minute_ncnt(period).map(|ncnt| (period, ncnt)))
        .flat_map(|(period, ncnt)| symbols.iter().map(move |sym| (sym, period, ncnt)))
        .collect();
    let seed_key = |(sym, _, ncnt): &(&UsSymbol, &String, u32)| format!("{ncnt:04}:{}", sym.symbol);
    seeds.sort_by_key(seed_key);
    rotate_after(&mut seeds, seed_key, &progress.deepen_cursor);
    'outer: for (sym, period, ncnt) in seeds {
        if shutdown_gate::is_shutting_down(&state.data_root) { break 'outer; }
        if budget.exhausted() {
            tracing::info!(
                "us candle deepen: runaway guard {max_calls}콜 도달(추정 전송 시간 {:.0}초) — checkpoint에서 이어받는다",
                budget.nominal_send_seconds()
            );
            progress.stopped_because = "runaway_guard".to_string();
            break 'outer;
        }
        let sym_key = format!("{}:{}", sym.symbol, period);
        if progress.deepen_bottomed.contains_key(&sym_key) {
            continue; // 히스토리 바닥에 닿은 종목 — 매 밤 같은 빈 창을 다시 치지 않는다
        }
        if let Some((oldest, _)) = coverage(&state.data_root, period, &sym.symbol) {
            if oldest.as_str() <= floor.as_str() {
                continue; // 목표 깊이 도달
            }
        } else {
            continue; // 시드 없음
        }
        yield_to_regular_update(&state.data_root, "deepen").await;
        if shutdown_gate::is_shutting_down(&state.data_root) { break 'outer; }
        if crate::candle_store::collection_gate::automatic_collection_paused(&state.data_root) {
            progress.stopped_because = "collectors_paused".into();
            break 'outer;
        }
        if !minute_leg_admitted(&state.data_root, &sym.symbol, period) {
            continue;
        }
        let resume_partial_day = progress.deepen_partial_day.contains(&sym_key);
        progress.current = format!("us:{sym_key}");
        progress.updated_at = Utc::now().to_rfc3339();
        progress.budget_left = budget.remaining;
        progress.deepen_cursor = seed_key(&(sym, period, ncnt));
        if last_checkpoint.elapsed() >= std::time::Duration::from_secs(5) {
            save_progress(&state.data_root, &progress);
            last_checkpoint = tokio::time::Instant::now();
        }
        match deepen_symbol(
            &state,
            sym,
            ncnt,
            period,
            step_days,
            resume_partial_day,
            &mut budget,
        )
        .await
        {
            Ok(DeepenOutcome::Advanced { truncated, .. }) => {
                deepened += 1;
                if let Some((oldest, _)) = coverage(&state.data_root, period, &sym.symbol) {
                    progress.minute_oldest.insert(sym_key.clone(), oldest);
                }
                // 절단됐으면 가장 오래된 수신 봉이 하루 중간이다 — 다음 런은
                // 커서를 물리지 않고 같은 날짜를 다시 요청해 그 날 앞부분을 메운다.
                if truncated {
                    progress.deepen_partial_day.insert(sym_key.clone());
                } else {
                    progress.deepen_partial_day.remove(&sym_key);
                }
                if progress.deepen_past_edate_supported.is_none() {
                    progress.deepen_past_edate_supported = Some(true);
                    progress.deepen_note = format!(
                        "g3203 이 과거 edate 를 존중한다(실측 {} {} — 요청 상한보다 이른 봉이 왔다).",
                        sym.symbol, period
                    );
                }
            }
            Ok(DeepenOutcome::Bottomed { note }) => {
                // **유니버스를 멈추지 않는다.** 자료 없음은 이 종목의 사실이지
                // TR 의 성질이 아니다.
                tracing::info!("us candle deepen: {note}");
                progress.deepen_bottomed.insert(sym_key.clone(), note);
                progress.deepen_partial_day.remove(&sym_key);
            }
            Ok(DeepenOutcome::EdateIgnored { note }) => {
                // P5 후보. **한 종목만으로 킬 스위치를 세우지 않는다** — 종목
                // 하나의 특이 응답과 TR 전체의 성질을 구분할 수 없기 때문이다.
                tracing::warn!("us candle deepen: edate 미존중 관측 — {note}");
                progress.deepen_edate_ignored.insert(sym_key.clone(), note);
                if should_latch_edate_ignored(&progress.deepen_edate_ignored) {
                    progress.deepen_past_edate_supported = Some(false);
                    progress.deepen_note = format!(
                        "g3203 이 과거 edate 를 무시한다(서로 다른 종목 {}개에서 재현). 근거: {}. \
                         점진 딥닝을 끈다 — 되돌리려면 POST /api/us-candles/deepen?reset_probe=1.",
                        progress.deepen_edate_ignored.len(),
                        progress
                            .deepen_edate_ignored
                            .values()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(" / ")
                    );
                    tracing::warn!("us candle deepen: {}", progress.deepen_note);
                    save_progress(&state.data_root, &progress);
                    // 다른 주기도 같은 TR(g3203)이라 결과가 같다 — 런 전체를 끝낸다.
                    break 'outer;
                }
            }
            Ok(DeepenOutcome::Skipped) => {}
            Err(err) if err.is::<MinuteCollectionUnavailable>() || err.is::<collection_gate::CollectorsPaused>() => {}
            Err(err) => {
                tracing::debug!("us candle deepen {}/{period} 실패: {err}", sym.symbol);
                progress.errors += 1;
                if stop_on_ls_collection_error("deepen", err) {
                    progress.stopped_because = "provider_breaker".into();
                    break 'outer;
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
        if last_checkpoint.elapsed() >= std::time::Duration::from_secs(5) {
            save_progress(&state.data_root, &progress);
            last_checkpoint = tokio::time::Instant::now();
        }
    }
    progress.done = deepened;
    if shutdown_gate::is_shutting_down(&state.data_root) {
        progress.budget_left = budget.remaining;
        save_progress(&state.data_root, &progress);
        return;
    }
    progress.running = false;
    progress.current = String::new();
    progress.budget_left = budget.remaining;
    progress.finished_at = Some(Utc::now().to_rfc3339());
    if progress.stopped_because.is_empty() {
        progress.stopped_because = "finished".to_string();
    }
    save_progress(&state.data_root, &progress);
    tracing::info!(
        "us candle deepen 완료: {deepened}종목-주기, 콜 {}개(추정 전송 시간 {:.0}초), stopped_because={}",
        budget.used,
        budget.nominal_send_seconds(),
        progress.stopped_because,
    );
    if automatic && progress.stopped_because == "collectors_paused" {
        DEEPEN_PENDING.store(true, Ordering::SeqCst);
    }
}

/// 딥닝 시작(백그라운드). `reset_probe` 면 P5 판정 래치와 바닥/절단 표식을 지우고
/// 처음부터 다시 잰다(`POST /api/us-candles/deepen?reset_probe=1`).
/// `probe_symbols`는 수동 진단의 활성 종목 상한이고 스케줄러는 항상 `None`이다.
pub fn spawn_deepen(
    state: Arc<EngineState>,
    max_calls: u32,
    reset_probe: bool,
    probe_symbols: Option<usize>,
) -> bool {
    matches!(
        spawn_deepen_outcome(state, max_calls, reset_probe, probe_symbols),
        crate::backfill_util::StartOutcome::Started
    )
}

/// BT #161 r3: deepen uses the same gate-refusal outcome as backfill so the
/// manual panel does not misreport a paused/maintenance/shutdown gate as "already running".
pub(crate) fn spawn_deepen_outcome(
    state: Arc<EngineState>,
    max_calls: u32,
    reset_probe: bool,
    probe_symbols: Option<usize>,
) -> crate::backfill_util::StartOutcome {
    let campaign = match crate::candle_store::collection_gate::us_campaign(&state.data_root, None) {
        Ok(campaign) => campaign,
        Err(_) => {
            let status = crate::candle_store::collection_gate::gate_refusal(&state.data_root)
                .unwrap_or("collectors_paused");
            return crate::backfill_util::StartOutcome::GateRefused(status);
        }
    };
    let automatic = DEEPEN_PENDING.swap(false, Ordering::SeqCst);
    #[cfg(test)]
    crate::backfill_util::test_record_worker_start(&state.data_root, "us_deepen");
    let started = crate::backfill_util::spawn_exclusive(
        &RUNNING,
        run_deepen(state, max_calls, reset_probe, probe_symbols, campaign, automatic),
    );
    if !started && automatic { DEEPEN_PENDING.store(true, Ordering::SeqCst); }
    static DEEPEN_WAITING: AtomicBool = AtomicBool::new(false);
    let was_waiting = DEEPEN_WAITING.swap(!started, Ordering::SeqCst);
    if !started && !was_waiting {
        tracing::warn!(
            "us candle deepen: 백필 또는 직전 딥닝이 아직 도는 중 — 이번 트리거는 건너뛴다"
        );
    }
    if started {
        crate::backfill_util::StartOutcome::Started
    } else {
        crate::backfill_util::StartOutcome::AlreadyRunning
    }
}

/// BT #159: revive only exhausted daily retries whose recorded cause was
/// GenerationBusy or an uncommitted/applied target WAL (the #135/#140 deferral
/// class). Provider errors stay exhausted. Runs once; the marker lives in the
/// existing `_us_update.json` retry state.
fn revive_exhausted_busy_daily_retries(data_root: &str, now: i64) -> Result<u32> {
    if !native_update_path(data_root, false).try_exists()? {
        return Ok(0);
    }
    let mut st = checked_update_state(data_root, false)?;
    if st.daily_busy_revival_done {
        return Ok(0);
    }
    const REVIVED_DAILY_RETRY_SPACING_SECS: i64 = 1;
    let mut revived = 0u32;
    for entry in &mut st.daily_retries {
        if entry.outcome != "exhausted_error" {
            continue;
        }
        let reason = entry.provider_error_message.as_str();
        if !(reason.contains("GenerationBusy") || reason.contains("target WAL not committed")) {
            continue;
        }
        entry.outcome = "error".into();
        entry.retry_at =
            retry_rfc3339(now + i64::from(revived) * REVIVED_DAILY_RETRY_SPACING_SECS);
        revived = revived.saturating_add(1);
    }
    st.daily_busy_revival_done = true;
    st.daily_busy_revived_count = revived;
    st.daily_busy_revived_at = retry_rfc3339(now);
    parallel_update::sync_isolated_summary(&mut st);
    save_update_state(data_root, &st);
    tracing::info!(
        event = "us_daily_busy_revival",
        revived,
        total = st.daily_retries.len(),
        "US daily retries revived from GenerationBusy/WAL exhaustion"
    );
    Ok(revived)
}

// The first scheduled trigger owns pending state before spawning, just like
// the retry tick. A concurrent maintenance rejection cannot consume its event.
fn schedule_deepen(state: Arc<EngineState>, max_calls: u32) -> bool {
    if DEEPEN_ACTIVE.load(Ordering::SeqCst) { return false; }
    DEEPEN_PENDING_CALLS.store(max_calls, Ordering::SeqCst);
    DEEPEN_PENDING.store(true, Ordering::SeqCst);
    spawn_deepen(state, max_calls, false, None)
}

// ---------------------------------------------------------------------------
// 스케줄러
// ---------------------------------------------------------------------------

/// 미장 적재 스케줄러 두 벌.
///
/// 1. **증분** — ET `US_CANDLE_UPDATE_AT_ET`(기본 [`US_UPDATE_AT_ET_DEFAULT`] = 16:00
///    = KST 05:00(EDT) / 06:00(EST)), 일봉 계열부터 돈다. 분봉 레인은 다음 발화에서 양보한다. 「전체」면
///    같은 발화에서 백필 캠페인도 이어 간다([`start_target_campaign`]).
/// 2. **야간 딥닝** — KST `US_CANDLE_DEEPEN_AT_KST`(기본 05:30). 정기 갱신에 레그
///    경계마다 양보하며 call-count 기본 종료조건은 없다.
///
/// 코드 기본값은 OFF(`US_CANDLE_UPDATE_ENABLED`, `US_CANDLE_DEEPEN_ENABLED`)이고 compose
/// 기본값이 켠다(PLAN-v0.3 NB2 — 미장 수집 대상 기본이 「전체」).
/// 두 스위치는 독립이다. 하나를 끈다고 다른 스케줄러까지 사라지면 운영 설정의 의미가
/// 달라지므로 각각 자기 task만 만든다. 값은 프로세스 시작 시 1회만 읽는다.
pub fn spawn_daily_updater(state: Arc<EngineState>) {
    if let Err(error) = revive_exhausted_busy_daily_retries(
        &state.data_root,
        Utc::now().timestamp(),
    ) {
        tracing::warn!("US daily retry Busy revival failed: {error:#}");
    }
    let pending_state = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            pending_collection_tick(&pending_state);
        }
    });
    let update_enabled = env_bool("US_CANDLE_UPDATE_ENABLED", false);
    let checkpoint = current_update_state(&state.data_root);
    let resume_daily = checkpoint.running || checkpoint.resume_pending;
    // Publish startup recovery before the immediate D retry can acquire the gate.
    // Startup recovery remains enabled independently of the daily schedule switch.
    if resume_daily {
        DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
    }
    let update_calls = env_u32("US_CANDLE_UPDATE_RUNAWAY_MAX_CALLS", NO_CALL_GUARD);
    if update_enabled {
        let (uh, um) = crate::backfill_util::parse_hhmm_or(
            &env_str("US_CANDLE_UPDATE_AT_ET", US_UPDATE_AT_ET_DEFAULT),
            US_UPDATE_AT_ET_DEFAULT_HM,
        );
        let update_state = state.clone();
        tokio::spawn(async move {
            loop {
                // 매 회차 다시 계산한다 — DST 전환일 간격은 23h/25h 다.
                tokio::time::sleep(wait_until_next_et_hhmm(uh, um)).await;
                spawn_update_with_trigger(update_state.clone(), update_calls, "scheduled_et");
                // NB2: 「전체」면 백필 캠페인도 매일 이어 간다(완료 키는 건너뛴다 — 멱등).
                start_target_campaign(update_state.clone(), "scheduled_et");
            }
        });
        // 부팅 시 일봉 계열 발화 시각과 분봉 레인의 양보 시점을 기록한다.
        let (kst_edt, kst_est) = et_fire_kst_projection(uh, um);
        tracing::info!(
            "us candle updater: 매일 ET {uh:02}:{um:02} 증분 = KST {}(EDT) / {}(EST), \
             일봉 계열 우선, 분봉 레인은 다음 발화에서 양보, operator call guard {}",
            fmt_minute_of_day(kst_edt),
            fmt_minute_of_day(kst_est),
            call_guard_summary(update_calls),
        );
    }
    if update_enabled || resume_daily {
        let retry_state = state.clone();
        tokio::spawn(async move {
            loop {
                if shutdown_gate::is_shutting_down(&retry_state.data_root) {
                    break;
                }
                let state = retry_state.clone();
                let keep = tokio::task::spawn_blocking(move || {
                    daily_retry_tick(state, update_calls, update_enabled, Utc::now())
                })
                .await
                .unwrap_or(false);
                if !keep {
                    break;
                }
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
                    _ = shutdown_gate::wait_for_shutdown(&retry_state.data_root) => break,
                }
            }
        });
    }
    if env_bool("US_CANDLE_DEEPEN_ENABLED", false) {
        let (dh, dm) = crate::backfill_util::parse_hhmm_or(
            &env_str("US_CANDLE_DEEPEN_AT_KST", "05:30"),
            (5, 30),
        );
        let deepen_calls = env_u32("US_CANDLE_DEEPEN_RUNAWAY_MAX_CALLS", NO_CALL_GUARD);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(crate::util::wait_until_next_kst_hhmm(dh, dm)).await;
                // 정기 갱신이 돌고 있어도 시작한다 — 딥닝은 레그 경계마다 갱신에 양보한다
                // (NB1, [`yield_to_regular_update`]). 백필 잠금에 막히면 대기로 남긴다(결함1).
                schedule_deepen(state.clone(), deepen_calls);
            }
        });
        tracing::info!(
            "us candle deepen: 매일 KST {dh:02}:{dm:02}(operator call guard {})",
            call_guard_summary(deepen_calls)
        );
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TickFileSig {
    dev: u64,
    ino: u64,
    len: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
    mode: u32,
}

fn tick_file_sig(path: &Path) -> Option<TickFileSig> {
    let m = std::fs::metadata(path).ok()?;
    Some(TickFileSig {
        dev: m.dev(),
        ino: m.ino(),
        len: m.len(),
        mtime: (m.mtime(), m.mtime_nsec()),
        ctime: (m.ctime(), m.ctime_nsec()),
        mode: m.mode(),
    })
}

/// Signature of every input `daily_retry_tick` needs from a state generation:
/// the (large) state file, the journal directory entries and the frozen work
/// manifest. Missing paths are represented as `None` so creation/removal is a
/// miss, not a silent hit.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TickSignature {
    state: Option<TickFileSig>,
    journal: Option<Vec<(String, Option<TickFileSig>)>>,
    frozen: Option<TickFileSig>,
}

#[derive(Clone)]
struct DailyTickSummary {
    root: String,
    signature: TickSignature,
    journal_dir: PathBuf,
    period_only: bool,
    stopped_because: String,
    target_date: String,
    retry_at: Vec<String>,
    running: bool,
    resume_pending: bool,
    budget_max: u32,
    load_error: bool,
    frozen_work_ref: String,
    daily_family_busy_next_retry_at: Option<String>,
}

static DAILY_TICK_SUMMARIES: LazyLock<Mutex<HashMap<(String, bool), DailyTickSummary>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
static DAILY_TICK_PARSES: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
pub(crate) fn daily_tick_parse_count(root: &str) -> usize {
    DAILY_TICK_PARSES
        .lock()
        .ok()
        .and_then(|counts| counts.get(root).copied())
        .unwrap_or(0)
}

fn tick_signature(root: &str, periods: bool, summary: &DailyTickSummary) -> TickSignature {
    let journal = std::fs::read_dir(&summary.journal_dir).ok().map(|entries| {
        let mut out: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                (name, tick_file_sig(&entry.path()))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    });
    let frozen = if summary.frozen_work_ref_is_valid() {
        tick_file_sig(
            &Path::new(root)
                .join("candle-store/update-campaigns")
                .join(format!("{}.json", summary.frozen_work_ref)),
        )
    } else {
        None
    };
    TickSignature {
        state: tick_file_sig(&native_update_path(root, periods)),
        journal,
        frozen,
    }
}

impl DailyTickSummary {
    fn frozen_work_ref_is_valid(&self) -> bool {
        self.frozen_work_ref.len() == 64
            && self
                .frozen_work_ref
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
}

fn daily_tick_summary(root: &str, periods: bool) -> DailyTickSummary {
    let key = (root.to_owned(), periods);
    if let Some(cached) = DAILY_TICK_SUMMARIES
        .lock()
        .ok()
        .and_then(|summaries| summaries.get(&key).cloned())
    {
        if !cached.load_error && tick_signature(root, periods, &cached) == cached.signature {
            return cached;
        }
    }
    #[cfg(test)]
    if let Ok(mut counts) = DAILY_TICK_PARSES.lock() {
        *counts.entry(root.to_owned()).or_insert(0) += 1;
    }
    match checked_update_state(root, periods) {
        Ok(state) => {
            let journal_dir = parallel_update::dir(root, &state.campaign_id, periods);
            let mut summary = DailyTickSummary {
                root: root.to_owned(),
                signature: TickSignature {
                    state: None,
                    journal: None,
                    frozen: None,
                },
                journal_dir,
                period_only: state.period_only,
                stopped_because: state.stopped_because.clone(),
                target_date: state.target_date.clone(),
                retry_at: state.daily_retries.iter().map(|retry| retry.retry_at.clone()).collect(),
                running: state.running,
                resume_pending: state.resume_pending,
                budget_max: state.budget_max,
                load_error: false,
                frozen_work_ref: state.frozen_work_ref.clone(),
                daily_family_busy_next_retry_at: state.daily_family_busy_next_retry_at.clone(),
            };
            summary.signature = tick_signature(root, periods, &summary);
            if let Ok(mut summaries) = DAILY_TICK_SUMMARIES.lock() {
                summaries.insert(key, summary.clone());
            }
            summary
        }
        Err(error) => DailyTickSummary {
            root: root.to_owned(),
            signature: TickSignature {
                state: None,
                journal: None,
                frozen: None,
            },
            journal_dir: PathBuf::new(),
            period_only: periods,
            stopped_because: format!("journal_unavailable:{error:#}"),
            target_date: String::new(),
            retry_at: Vec::new(),
            running: true,
            resume_pending: true,
            budget_max: 0,
            load_error: true,
            frozen_work_ref: String::new(),
            daily_family_busy_next_retry_at: None,
        },
    }
}

/// Whether a persisted `us_period` continuation should receive another slice.
/// Backoff waits, exhausted stops, pause and shutdown are admission gates here,
/// not only caller-side hints, so the 30s tick cannot spin on the same state.
fn period_resume_due_from_summary(summary: &DailyTickSummary, now_ts: i64) -> bool {
    if summary.load_error
        || !summary.resume_pending
        || !summary.period_only
        || summary
            .stopped_because
            .starts_with("daily_family_busy_exhausted")
    {
        return false;
    }
    if summary
        .daily_family_busy_next_retry_at
        .as_deref()
        .is_some_and(|at| !retry_due_at(at, now_ts))
    {
        return false;
    }
    if shutdown_gate::automatic_collection_paused(&summary.root)
        || shutdown_gate::is_shutting_down(&summary.root)
    {
        return false;
    }
    true
}

fn period_resume_due(root: &str, now_ts: i64) -> bool {
    let summary = daily_tick_summary(root, true);
    !summary.frozen_work_ref.is_empty()
        && period_resume_due_from_summary(&summary, now_ts)
}

// Return whether the existing 30-second loop should keep waiting.
fn daily_retry_tick(
    state: Arc<EngineState>,
    max_calls: u32,
    update_enabled: bool,
    now: chrono::DateTime<Utc>,
) -> bool {
    if shutdown_gate::is_shutting_down(&state.data_root) {
        return false;
    }
    // Paused is a durable admission latch. Do not read the large state files,
    // do not consume the pending request and do not start any worker. Unlike
    // maintenance, a paused collector must not be treated as a transient lock.
    if shutdown_gate::automatic_collection_paused(&state.data_root) {
        return !shutdown_gate::is_shutting_down(&state.data_root)
            && (update_enabled || DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    }
    // A running update or daily-retry slice already owns the shared US gate.
    // Returning before reading the large state or calling spawn avoids a
    // skipped-trigger spawn attempt and warning every tick.
    if update_is_running() {
        return !shutdown_gate::is_shutting_down(&state.data_root)
            && (update_enabled || DAILY_UPDATE_PENDING.load(Ordering::SeqCst));
    }
    let current = daily_tick_summary(&state.data_root, false);
    let retry_due = || {
        current
            .retry_at
            .iter()
            .any(|retry_at| retry_due_at(retry_at, now.timestamp()))
    };
    let latest_settled = full_session_settled_date(now.timestamp());
    let target_behind_latest = !current.target_date.is_empty()
        && current.target_date.as_str() < latest_settled.as_str();
    // An unobserved pool keeps the legacy retry-first order; a confirmed closed
    // D pool must not starve the pending minute resume behind a send that cannot
    // be admitted.
    let pool_open = daily_pool_open(&state);
    let yielded_turn = update_enabled
        && crate::backfill_util::take_yielded_turn("us", &state.data_root);
    if update_enabled
        && DAILY_UPDATE_PENDING.load(Ordering::SeqCst)
        && pool_open
        && matches!(
            current.stopped_because.as_str(),
            "period_lane_pending" | "window_exceeded"
        )
        && retry_due()
        && !target_behind_latest
        && !yielded_turn
        && spawn_due_daily_retries(state.clone(), max_calls)
    {
        return true;
    }
    if spawn_pending_daily_update_with(state.clone(), max_calls, now, &current) {
        return true;
    }
    if update_enabled {
        if target_behind_latest
            && current.resume_pending
            && current
                .daily_family_busy_next_retry_at
                .as_deref()
                .is_none_or(|next| retry_due_at(next, now.timestamp()))
            && spawn_update_with_trigger_at(
                state.clone(),
                max_calls,
                "daily_resume_pending",
                now,
            )
        {
            return true;
        }
        let period_summary = daily_tick_summary(&state.data_root, true);
        let period_pending =
            period_resume_due_from_summary(&period_summary, now.timestamp());
        if yielded_turn && period_pending {
            spawn_update_with_trigger(state, max_calls, "period_resume_after_daily");
            return true;
        }
        if pool_open
            && !yielded_turn
            && retry_due()
            && spawn_due_daily_retries(state.clone(), max_calls)
        {
            return true;
        }
        if period_pending {
            spawn_update_with_trigger(state, max_calls, "period_resume_after_daily");
        }
        return true;
    }
    // Schedule OFF still permits boot recovery: wait for its window/admission,
    // then stop after the pending request has been consumed.
    DAILY_UPDATE_PENDING.load(Ordering::SeqCst)
}

/// 미장 일봉 계열 봉이 **미확정(진행 중)** 인가 — ET 기준.
///
/// 국장 `candle_store::is_unsettled_daily_bar` 는 KST 벽시계 + venue 정산 시각이라
/// 그대로 쓸 수 없다. 미장 g3204 기간봉의 저장 확정 시각은
/// [`daily_storage_settled_at`] 의 **`next_weekday(bucket_end) 09:30:00 ET`** 하나다.
/// 2026-12-07 ET 실측에서 ET 20:06 에도 거래량이 부분치였으므로 ET 20:00 을
/// 확정 경계로 쓰지 않는다.
///
/// - D 08-07 봉을 08-10(월) 09:29:59 ET 에 보면 → 미확정.
/// - 같은 봉을 08-10 09:30:00 ET 에 보면 → 확정.
/// - 수요일에 보는 그 주의 W 봉 → 버킷 마지막 거래일(금)의 다음 평일(월) 09:30 전 = 미확정.
/// - 지난 주/달/해 봉 → 항상 확정.
///
/// 버킷 마지막 거래일 계산은 국장 [`crate::candle_store::bucket_final_trading_day`]
/// 를 그대로 쓴다(휴장 무관 월~금 기준이고 미국도 월~금 거래다).
pub fn is_unsettled_daily_bar(ts: i64, period: &str, now_ts: i64) -> bool {
    let Some(bar_date) = chrono::DateTime::from_timestamp(ts, 0).map(|dt| dt.date_naive()) else {
        return false;
    };
    now_ts < daily_storage_settled_at(bar_date, period)
}

/// ET 벽시계 문자열(`YYYY-MM-DD HH:MM:SS`) — 로그/응답용.
pub fn et_wall_clock(now_ts: i64) -> String {
    us_session::local_naive_from_epoch(now_ts)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ls_rest::parse_g3203_candles;
    use chrono::NaiveDateTime;

    /// 2026-08-07 AAPL 1분봉(**실측**) — 경계 구간만 잘라 온 고정 픽스처다.
    /// `ls_overseas_chart::label_boundary_tests` 와 같은 원본이며, LS 원문 라벨은
    /// **구간 끝**이다(정규장 개장 물량 56,235주가 `093100` 봉에 있다).
    const G3203_AAPL_20260807_1M: &str = r#"{"g3203OutBlock1": [
  {"date": "20260806", "loctime": "195900", "open": 312.9, "high": 312.9, "low": 312.8, "close": 312.85, "exevol": 40, "amount": 0},
  {"date": "20260806", "loctime": "200100", "open": 312.69, "high": 312.73, "low": 312.48, "close": 312.73, "exevol": 114, "amount": 0},
  {"date": "20260806", "loctime": "200300", "open": 312.65, "high": 312.68, "low": 312.61, "close": 312.66, "exevol": 71, "amount": 0},
  {"date": "20260807", "loctime": "000000", "open": 312.17, "high": 312.24, "low": 312.17, "close": 312.24, "exevol": 12, "amount": 0},
  {"date": "20260807", "loctime": "040100", "open": 312.59, "high": 312.65, "low": 311.9, "close": 311.9, "exevol": 1014, "amount": 0},
  {"date": "20260807", "loctime": "093000", "open": 311.65, "high": 311.72, "low": 311.49, "close": 311.55, "exevol": 944, "amount": 0},
  {"date": "20260807", "loctime": "093100", "open": 311.37, "high": 313.42, "low": 311.135, "close": 312.7, "exevol": 56235, "amount": 0},
  {"date": "20260807", "loctime": "160000", "open": 313.67, "high": 313.76, "low": 313.33, "close": 313.37, "exevol": 74588, "amount": 0},
  {"date": "20260807", "loctime": "160100", "open": 313.37, "high": 313.58, "low": 313.22, "close": 313.44, "exevol": 35699, "amount": 0}
]}"#;

    /// LS 페치 경계를 통과한 뒤의 봉(= 스토어 라이터가 실제로 보는 값).
    /// `finish_minute` 이 페치 경계에서 라벨을 되돌리는 그 함수다.
    fn ls_fresh_bars(ncnt: u32) -> Vec<OverseasCandle> {
        let payload: serde_json::Value =
            serde_json::from_str(G3203_AAPL_20260807_1M).expect("픽스처 JSON");
        let mut fetch = OverseasChartFetch {
            tr: "g3203".to_string(),
            candles: parse_g3203_candles(&payload),
            ..Default::default()
        };
        assert!(!fetch.candles.is_empty(), "픽스처가 비었다");
        fetch.finish_minute(ncnt);
        fetch.candles
    }

    /// ET 벽시계 → 절대 epoch(테스트 전용 헬퍼).
    fn et_epoch(naive: NaiveDateTime) -> i64 {
        us_session::local_naive_to_epoch(naive)
    }

    /// 일봉 계열 ts — 그 ET 날짜의 UTC 자정(저장 규약).
    fn bar_ts(y: i32, m: u32, d: u32) -> i64 {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
    }

    #[test]
    fn restart_backfill_minutes_keep_rows_before_full_close() {
        let at = |day, hour| et_epoch(NaiveDate::from_ymd_opt(2026, 10, day).unwrap()
            .and_hms_opt(hour, 0, 0).unwrap());
        let closed = Candle::new(at(23, 19), 100.0, 101.0, 99.0, 100.0, 1.0);
        let forming = Candle::new(at(26, 8), 100.0, 101.0, 99.0, 100.0, 1.0);
        let rows = [from_store_candle(&closed, true), from_store_candle(&forming, true)];
        let kept = settled_store_bars(&rows, "1m", at(26, 9));
        assert_eq!(kept, vec![closed, forming]);
        assert_eq!(settled_store_bars(&rows, "1m", at(26, 20)), vec![closed, forming]);
        assert_eq!(backfill_resume_edate("1m", "20261023"), "20261023");
    }

    /// C2(PLAN-v0.3 §3.2): 수집 대상 추가가 즉시 등록하는 미장 W/M/Y 적재는 페치 결과를
    /// 이 필터로 거른 뒤 저장한다(`candle_ingestion_fetch::fetch_overseas_equity`) —
    /// Received rows include the forming week/month/year; settlement is diagnostic.
    #[test]
    fn target_period_registration_preserves_forming_provider_rows() {
        // 2026-10-21(수) ET 21:00 — 그날은 정산됐지만 주·월·해는 진행 중.
        let now = et_epoch(NaiveDate::from_ymd_opt(2026, 10, 21).unwrap().and_hms_opt(21, 0, 0).unwrap());
        let bar = |ts: i64| OverseasCandle {
            ts,
            local_date: String::new(),
            local_time: String::new(),
            trading_date: String::new(),
            session: None,
            open: 1.0,
            high: 1.0,
            low: 1.0,
            close: 1.0,
            volume: 1.0,
            amount: 0.0,
        };
        let forming = bar_ts(2026, 10, 21);
        for (period, closed) in [
            ("W", bar_ts(2026, 10, 16)),
            ("M", bar_ts(2026, 9, 30)),
            ("Y", bar_ts(2025, 12, 31)),
        ] {
            let kept: Vec<i64> = settled_store_bars(&[bar(closed), bar(forming)], period, now)
                .iter()
                .map(|candle| candle.ts)
                .collect();
            assert_eq!(kept, vec![closed, forming], "{period}: received rows are preserved");
        }
    }

    /// 일봉 계열 LS 봉 한 개(테스트 픽스처). 값은 필터 판정과 무관하다.
    fn daily_overseas_bar(ts: i64, local_date: &str) -> OverseasCandle {
        OverseasCandle {
            ts,
            local_date: local_date.to_string(),
            local_time: String::new(),
            trading_date: us_session::hyphenate_yyyymmdd(local_date),
            session: None,
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 10.0,
            amount: 0.0,
        }
    }

    /// Restores a process-wide flag to its pre-test value even when the test
    /// panics, so a parallel sibling never inherits this test's state.
    struct FlagRestore(&'static AtomicBool, bool);
    impl Drop for FlagRestore {
        fn drop(&mut self) {
            self.0.store(self.1, Ordering::SeqCst);
        }
    }
    fn flag_restore(flag: &'static AtomicBool) -> FlagRestore {
        FlagRestore(flag, flag.load(Ordering::SeqCst))
    }

    fn tmp_root(tag: &str) -> crate::test_temp::TestTempDir {
        crate::test_temp::TestTempDir::new(&format!("us-candle-{tag}"))
    }

    /// `shared/catalog/us/symbols.json` fixture. An empty store starts `by-id`
    /// on its first write, and the writer takes the manifest exchange for a
    /// ticker outside the SEC registry seed (it never guesses one).
    fn write_us_manifest(root: &str, entries: &[(&str, &str)]) {
        let rows: Vec<serde_json::Value> = entries
            .iter()
            .map(|(symbol, exchange)| {
                serde_json::json!({
                    "symbol": symbol,
                    "exchcd": if *exchange == "NYS" { "81" } else { "82" },
                    "exchange": exchange,
                    "active": true,
                    "source": ["test"],
                })
            })
            .collect();
        let path = manifest_path(root);
        crate::backfill_util::create_parent(&path).unwrap();
        std::fs::write(path, serde_json::to_vec(&rows).unwrap()).unwrap();
    }

    /// Physical file a writer/reader uses for a symbol under either layout.
    fn store_file_path(root: &str, period: &str, symbol: &str) -> PathBuf {
        match crate::us_ticker_identity::coords::detect_layout(root) {
            Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }) => {
                let map = crate::us_ticker_identity::IdentityMapStore::new(
                    &crate::us_ticker_identity::coords::identity_dir(root),
                )
                .load()
                .unwrap();
                let key = map
                    .records()
                    .iter()
                    .find(|record| record.symbol == symbol)
                    .unwrap_or_else(|| panic!("no identity record for {symbol}"))
                    .security_key()
                    .clone();
                crate::us_ticker_identity::coords::by_id_csv_path(root, period, &key).unwrap()
            }
            _ => csv_path(root, period, symbol),
        }
    }

    // ---- 요구 3: 규약 일관성 ------------------------------------------------

    /// **스토어에서 읽은 봉과 LS 에서 갓 받은 봉이 같은 규약이어야 한다.**
    ///
    /// 라벨 보정이 페치 경계가 아니라 라우트에 남아 있으면(직전 구조) 스토어에는
    /// LS 원문 **끝 라벨**이 들어가고, 화면과 한 주기 어긋난 채 아무 경고 없이
    /// 쌓인다. 봉 개수는 같아서 카운트로는 드러나지 않는다 — 그래서 값으로 못박는다.
    #[tokio::test]
    async fn store_round_trip_preserves_interval_start_labeling() {
        let root_dir = tmp_root("labeling");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let fresh = ls_fresh_bars(1);
        // 정규장 개장 물량(56,235주)은 **09:30** 봉이어야 한다(구간 [09:30,09:31)).
        let open_bar = fresh
            .iter()
            .find(|c| c.volume == 56235.0)
            .expect("개장 물량 봉");
        assert_eq!(
            open_bar.local_time, "093000",
            "LS 페치 출력은 구간 시작 라벨"
        );
        assert_eq!(open_bar.session, Some(us_session::REGULAR));
        // 종가 크로스(74,588주)는 **15:59** 봉 = 정규장 마지막 봉이어야 한다.
        let close_bar = fresh
            .iter()
            .find(|c| c.volume == 74588.0)
            .expect("종가 크로스 봉");
        assert_eq!(close_bar.local_time, "155900");
        assert_eq!(close_bar.session, Some(us_session::REGULAR));

        merge_write(&root, "1m", "AAPL", &to_store_candles(&fresh))
            .await
            .expect("merge_write");
        let stored = read_candles(&root, "1m", "AAPL");
        assert_eq!(stored.len(), fresh.len(), "행 수가 보존돼야 한다");
        // ts 열이 바이트 단위로 같아야 한다 — 규약이 갈리면 여기서 갈린다.
        let fresh_ts: Vec<i64> = fresh.iter().map(|c| c.ts).collect();
        let stored_ts: Vec<i64> = stored.iter().map(|c| c.ts).collect();
        assert_eq!(stored_ts, fresh_ts);
        // 스토어에서 복원한 봉의 세션/현지 시각도 갓 받은 봉과 같아야 한다.
        for (s, f) in stored.iter().zip(fresh.iter()) {
            let restored = from_store_candle(s, true);
            assert_eq!(restored.local_date, f.local_date);
            assert_eq!(restored.local_time, f.local_time);
            assert_eq!(restored.session, f.session, "세션 라벨");
            assert_eq!(restored.trading_date, f.trading_date, "거래일");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **스토어에서 읽은 분봉이 네 세션으로 정확히 갈린다**(CLAUDE.md 12).
    ///
    /// 세션은 CSV 에 없고 ts 하나에서 [`us_session::at`] 이 다시 판정한다(모듈 문서
    /// "세션은 저장하지 않는다"). 그래서 저장 왕복이 라벨을 한 봉이라도 밀면 그
    /// 즉시 세션이 갈아탄다 — 개장 물량 56,235주가 `092900`(프리마켓 마지막 봉)로
    /// 밀리거나 종가 크로스 74,588주가 `160000`(애프터 첫 봉)로 넘어가는 식이다.
    /// 그것이 직전 라운드에 실제로 났던 결함이라 **값으로** 못박는다.
    ///
    /// 픽스처 9봉의 기대 배치(LS 원문 끝 라벨 → 구간 시작 라벨):
    /// `195900→195800 애프터` / `200100·200300·(0807)000000→200000·200200·235900 주간거래`
    /// / `040100·093000→040000·092900 프리마켓` / `093100·160000→093000·155900 정규장`
    /// / `160100→160000 애프터`.
    #[tokio::test]
    async fn store_minute_bars_split_into_all_four_us_sessions() {
        let root_dir = tmp_root("sessions");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let fresh = ls_fresh_bars(1);
        merge_write(&root, "1m", "AAPL", &to_store_candles(&fresh))
            .await
            .expect("merge_write");
        // 화면이 실제로 쓰는 경로로 읽는다(3m 이 아니라 1m 이므로 집계 없이 직독).
        let stored = read_for_timeframe(&root, "AAPL", "1m", None, None);
        assert_eq!(stored.len(), fresh.len());
        let restored: Vec<OverseasCandle> =
            stored.iter().map(|c| from_store_candle(c, true)).collect();
        let of = |code: &'static str| -> Vec<(String, String)> {
            restored
                .iter()
                .filter(|c| c.session == Some(code))
                .map(|c| (c.local_date.clone(), c.local_time.clone()))
                .collect()
        };
        assert_eq!(
            of(us_session::DAYTIME),
            vec![
                ("20260806".into(), "200000".into()),
                ("20260806".into(), "200200".into()),
                ("20260806".into(), "235900".into()),
            ],
            "주간거래는 ET 20:00 에 열려 자정을 넘어 이어진다"
        );
        assert_eq!(
            of(us_session::PREMARKET),
            vec![
                ("20260807".into(), "040000".into()),
                ("20260807".into(), "092900".into()),
            ],
            "프리마켓 마지막 봉은 09:29 다 — 09:30 이 여기 오면 개장 물량이 샌 것이다"
        );
        assert_eq!(
            of(us_session::REGULAR),
            vec![
                ("20260807".into(), "093000".into()),
                ("20260807".into(), "155900".into()),
            ],
            "정규장은 09:30 에 시작해 15:59 봉으로 끝난다"
        );
        assert_eq!(
            of(us_session::AFTER),
            vec![
                ("20260806".into(), "195800".into()),
                ("20260807".into(), "160000".into()),
            ],
        );
        // 세션 라벨만이 아니라 **거래량이 어느 세션에 들어갔는지**를 못박는다.
        let open_bar = restored
            .iter()
            .find(|c| c.volume == 56235.0)
            .expect("개장 물량 봉");
        assert_eq!(
            (open_bar.local_time.as_str(), open_bar.session),
            ("093000", Some(us_session::REGULAR)),
            "개장 단일가 물량은 정규장 첫 봉에 들어가야 한다"
        );
        let close_bar = restored
            .iter()
            .find(|c| c.volume == 74588.0)
            .expect("종가 크로스 봉");
        assert_eq!(
            (close_bar.local_time.as_str(), close_bar.session),
            ("155900", Some(us_session::REGULAR)),
            "종가 크로스는 정규장 마지막 봉이지 애프터 첫 봉이 아니다"
        );
        // 야간 주간거래는 **익일 거래일**이다 — 자정에서 시계열이 두 조각 나면 안 된다.
        for (date, time) in [("20260806", "200000"), ("20260806", "235900")] {
            let bar = restored
                .iter()
                .find(|c| c.local_date == date && c.local_time == time)
                .expect("주간거래 봉");
            assert_eq!(bar.trading_date, "2026-08-07", "{date} {time}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 스토어에 세션을 저장하지 않는 대신, 라벨 규약 마커가 남는다.
    ///
    /// **주기별로** 남아야 한다 — 종전에는 `labeling=interval_start` 한 줄을 루트에
    /// 적어 W/M/Y 에 대해 거짓을 고지했다(실측 W 첫 봉 2011-01-07 = 그 주의
    /// 마지막 거래일). 마커의 존재 이유가 "다음 사람이 추측하지 않게"이므로
    /// 거짓 고지는 마커가 없는 것보다 나쁘다.
    #[test]
    fn bar_labeling_marker_declares_the_convention() {
        let root_dir = tmp_root("marker");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_bar_labeling_marker(&root);
        let text = std::fs::read_to_string(us_store_dir(&root).join(BAR_LABELING_MARKER))
            .expect("마커 파일");
        assert!(text.contains("labeling.minute=interval_start"), "{text}");
        assert!(
            text.contains("labeling.weekly=bucket_last_trading_day"),
            "{text}"
        );
        assert!(
            text.contains("labeling.monthly=bucket_last_trading_day"),
            "{text}"
        );
        assert!(
            text.contains("labeling.yearly=bucket_last_trading_day"),
            "{text}"
        );
        assert!(
            text.contains("labeling.daily=utc_midnight_of_local_trading_date"),
            "{text}"
        );
        // 스토어 전체를 `interval_start` 로 뭉뚱그리는 줄은 다시 생기면 안 된다.
        assert!(
            !text.contains("\nlabeling=") && !text.starts_with("labeling="),
            "주기 구분 없는 고지가 되살아났다: {text}"
        );
        assert!(text.contains("zone=America/New_York"), "{text}");
        assert!(
            text.contains("columns=ts,open,high,low,close,volume"),
            "{text}"
        );
        // 멱등 — 두 번 써도 파일이 하나다.
        write_bar_labeling_marker(&root);
        let _ = std::fs::remove_dir_all(&root);
    }

    // ---- 요구 5: 멱등성 -----------------------------------------------------

    /// **같은 날 두 번 돌려도 중복이 없다.** ts-upsert 라 두 번째 병합이 행 수를
    /// 늘리지 않고, 값은 나중 것이 이긴다.
    #[tokio::test]
    async fn merge_write_is_idempotent() {
        let root_dir = tmp_root("idem");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let bars = to_store_candles(&ls_fresh_bars(1));
        let n1 = merge_write(&root, "1m", "AAPL", &bars).await.unwrap();
        let n2 = merge_write(&root, "1m", "AAPL", &bars).await.unwrap();
        assert_eq!(n1, n2, "같은 입력을 다시 병합해도 행 수가 같아야 한다");
        assert_eq!(read_candles(&root, "1m", "AAPL").len(), n1);
        // 겹치는 구간 + 새 봉 → 새 봉만 늘어난다.
        let mut extra = bars.clone();
        extra.push(Candle::new(
            bars[bars.len() - 1].ts + 60,
            1.0,
            1.0,
            1.0,
            1.0,
            1.0,
        ));
        let n3 = merge_write(&root, "1m", "AAPL", &extra).await.unwrap();
        assert_eq!(n3, n1 + 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 일봉 계열은 **일자당 1행**이다 — 같은 날짜가 다른 ts 로 두 번 들어와도
    /// `normalize_daily_ts` 로 접힌다(국장 스토어와 같은 규약).
    #[tokio::test]
    async fn daily_series_collapses_to_one_row_per_date() {
        let root_dir = tmp_root("daily-dedup");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let day = NaiveDate::from_ymd_opt(2026, 8, 7)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let bars = vec![
            Candle::new(day, 1.0, 2.0, 0.5, 1.5, 10.0),
            // 같은 날짜인데 정오 스탬프로 흘러 들어온 행.
            Candle::new(day + 43_200, 1.1, 2.1, 0.6, 1.6, 11.0),
        ];
        let n = merge_write(&root, "D", "AAPL", &bars).await.unwrap();
        assert_eq!(n, 1, "같은 날짜는 한 행이어야 한다");
        let stored = read_candles(&root, "D", "AAPL");
        assert_eq!(stored[0].ts, day);
        assert_eq!(stored[0].close, 1.6, "나중 값이 이긴다");
        let _ = std::fs::remove_dir_all(&root);
    }

    // ---- 요구 5: 거래일 경계 ------------------------------------------------

    /// 거래일 `D` 는 `(D-1) ET 20:00` ~ `D ET 20:00` 이다. 픽스처의 ET 19:59 봉과
    /// 20:00 봉이 **다른 거래일**로 갈려야 한다.
    #[test]
    fn trading_day_boundary_is_et_2000() {
        let fresh = ls_fresh_bars(1);
        let find = |t: &str| {
            fresh
                .iter()
                .find(|c| c.local_time == t)
                .unwrap_or_else(|| panic!("{t} 봉이 없다"))
                .clone()
        };
        // LS 원문 `195900` 봉 → 시작 라벨 `195800`(08-06 거래일, 애프터).
        let before = find("195800");
        assert_eq!(before.trading_date, "2026-08-06");
        assert_eq!(before.session, Some(us_session::AFTER));
        // LS 원문 `200100` 봉 → 시작 라벨 `200000` = 다음 거래일 주간거래 첫 봉.
        let boundary = find("200000");
        assert_eq!(boundary.local_date, "20260806", "현지 달력은 아직 08-06");
        assert_eq!(boundary.trading_date, "2026-08-07", "거래일은 08-07");
        assert_eq!(boundary.session, Some(us_session::DAYTIME));
        // 자정을 넘어도 같은 거래일이다(오버나이트가 두 조각 나면 안 된다).
        let past_midnight = find("235900");
        assert_eq!(past_midnight.local_date, "20260806");
        assert_eq!(past_midnight.trading_date, "2026-08-07");
    }

    /// ET 20:05 배치가 고르는 "방금 닫힌 거래일". 20:00 이전이면 전날이다.
    #[test]
    fn full_session_settled_date_follows_the_et_2000_close() {
        let et = |y, m, d, hh, mi| {
            et_epoch(
                NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(hh, mi, 0)
                    .unwrap(),
            )
        };
        // 마감 5분 뒤 → 오늘이 방금 닫힌 거래일.
        assert_eq!(
            full_session_settled_date(et(2026, 8, 7, 20, 5)),
            "2026-08-07"
        );
        // 마감 1분 전 → 아직 진행 중이라 전날이 마지막 확정 거래일.
        assert_eq!(
            full_session_settled_date(et(2026, 8, 7, 19, 59)),
            "2026-08-06"
        );
        // 자정 직후(주간거래 진행 중) → 어제 20:00 에 닫힌 08-07 이 마지막 확정.
        assert_eq!(
            full_session_settled_date(et(2026, 8, 8, 0, 30)),
            "2026-08-07"
        );
        // 진행 중 거래일(us_session::at)과 다른 값이라는 것을 못박는다.
        assert_eq!(
            us_session::at(et(2026, 8, 7, 20, 5)).trading_date,
            "2026-08-08"
        );
        // **(A3) 주말 소급** — "마지막으로 닫힌 거래일"에 토/일은 존재하지 않는다.
        // 토 20:05(달력상 오늘=토) → 금.
        assert_eq!(
            full_session_settled_date(et(2026, 8, 8, 20, 5)),
            "2026-08-07"
        );
        // 일 16:00(직전 달력일=토) → 금.
        assert_eq!(
            full_session_settled_date(et(2026, 8, 16, 16, 0)),
            "2026-08-14"
        );
        // 월 16:00(직전 달력일=일) → 금. 이게 실측 2026-08-17 05:00 KST 런이
        // "대상 08-16(일) → 0콜 종료"로 죽었던 케이스다.
        assert_eq!(
            full_session_settled_date(et(2026, 8, 17, 16, 0)),
            "2026-08-14"
        );
    }

    #[test]
    fn regular_daily_and_full_session_dates_split_at_1600_and_2000_et() {
        let et = |y, m, d, hh, mi| {
            et_epoch(
                NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(hh, mi, 0)
                    .unwrap(),
            )
        };
        let before = et(2026, 8, 7, 15, 59);
        let regular_close = et(2026, 8, 7, 16, 0);
        let before_full_close = et(2026, 8, 7, 19, 59);
        let full_close = et(2026, 8, 7, 20, 0);
        assert_eq!(regular_daily_date(before), "2026-08-06");
        assert_eq!(regular_daily_date(regular_close), "2026-08-07");
        assert_eq!(regular_daily_date(before_full_close), "2026-08-07");
        assert_eq!(full_session_settled_date(before_full_close), "2026-08-06");
        assert_eq!(full_session_settled_date(full_close), "2026-08-07");
        // 월요일 개장 전에는 양쪽 모두 마지막 평일(금요일)이다.
        assert_eq!(regular_daily_date(et(2026, 8, 17, 9, 0)), "2026-08-14");
    }

    #[test]
    fn daily_no_row_retry_is_bounded_through_next_weekday_0930_and_durable_state_is_redacted() {
        let et = |hh, mi| {
            et_epoch(
                NaiveDate::from_ymd_opt(2026, 8, 7)
                    .unwrap()
                    .and_hms_opt(hh, mi, 0)
                    .unwrap(),
            )
        };
        let monday = |hh, mi| {
            et_epoch(
                NaiveDate::from_ymd_opt(2026, 8, 10)
                    .unwrap()
                    .and_hms_opt(hh, mi, 0)
                    .unwrap(),
            )
        };
        assert_eq!(
            next_daily_retry_at("2026-08-07", et(16, 0), false),
            Some(et(16, 5))
        );
        assert_eq!(
            next_daily_retry_at("2026-08-07", et(16, 5), false),
            Some(et(16, 15))
        );
        assert_eq!(
            next_daily_retry_at("2026-08-07", et(16, 31), false),
            Some(et(17, 0))
        );
        assert_eq!(
            next_daily_retry_at("2026-08-07", et(19, 1), false),
            Some(et(20, 0))
        );
        assert_eq!(
            next_daily_retry_at("2026-08-07", et(20, 1), false),
            Some(monday(9, 30)),
            "금요일 행이 없으면 다음 평일 09:30 ET 정산 슬롯까지 유한하다"
        );
        assert_eq!(
            next_daily_retry_at("2026-08-07", monday(9, 31), false),
            None,
            "정산 슬롯도 지나면 공휴일 등에서 무한 루프를 만들지 않는다"
        );
        assert_eq!(
            next_daily_retry_at("2026-08-07", et(16, 10), true),
            Some(monday(9, 30)),
            "provisional 행을 봤으면 중간 조회 없이 익일 평일 09:30 ET 승격만 기다린다"
        );
        assert_eq!(
            next_daily_retry_at("2026-08-07", monday(9, 31), true),
            Some(monday(9, 31) + 1),
            "정산 경계를 넘긴 장기 런은 즉시 승격한다"
        );

        let redacted = retry_error_message(
            "upstream 401 Authorization: Bearer super-secret access_token=also-secret",
        );
        assert!(!redacted.contains("super-secret"));
        assert!(!redacted.contains("also-secret"));
        assert!(redacted.ends_with("[REDACTED]"));
    }

    // ---- 요구 5: DST 전환일 -------------------------------------------------

    /// ET 20:05 스케줄러가 DST 전환일에도 정확히 ET 20:05 에 발화한다.
    ///
    /// KST 고정 시각으로 잡으면 연 2회 한 시간 어긋나고, 어긋나는 날짜가 미국 규칙
    /// 날짜(3월 2째 일 / 11월 1째 일)라 한국 달력으로는 예측할 수 없다. 고정 24h
    /// sleep 도 안 된다 — 봄 전환일 간격은 23h, 가을은 25h 다.
    ///
    /// **20:05 는 더 이상 기본값이 아니다**(국장 개장 직후라 ET 16:00 으로 옮겼다 —
    /// 모듈 문서 "증분 시각은 ET 16:00 이다"). 임의 시각에 대한 발화 계산 자체의
    /// 회귀 울타리로 이 케이스를 남긴다.
    #[test]
    fn et_scheduler_holds_2005_across_dst_transitions() {
        let et = |y, m, d, hh, mi| {
            et_epoch(
                NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(hh, mi, 0)
                    .unwrap(),
            )
        };
        let cases = [
            // 평시(EDT)
            (et(2026, 8, 7, 21, 0), "2026-08-08 20:05:00"),
            (et(2026, 8, 7, 10, 0), "2026-08-07 20:05:00"),
            // 봄 전환(2026-03-08 02:00 EST → 03:00 EDT)
            (et(2026, 3, 7, 21, 0), "2026-03-08 20:05:00"),
            (et(2026, 3, 8, 10, 0), "2026-03-08 20:05:00"),
            // 가을 전환(2026-11-01 02:00 EDT → 01:00 EST)
            (et(2026, 10, 31, 21, 0), "2026-11-01 20:05:00"),
            (et(2026, 11, 1, 10, 0), "2026-11-01 20:05:00"),
            // 평시(EST)
            (et(2026, 1, 15, 21, 0), "2026-01-16 20:05:00"),
        ];
        for (now, want_et) in cases {
            let next = next_et_fire_after(now, 20, 5);
            assert!(next > now, "발화 시각은 항상 미래여야 한다");
            assert_eq!(et_wall_clock(next), want_et, "now={}", et_wall_clock(now));
            let gap_h = (next - now) as f64 / 3600.0;
            assert!(gap_h <= 25.0, "간격 {gap_h}h — 하루를 넘길 수 없다");
        }
        // 전환일 간격이 실제로 23h/25h 로 나온다(고정 24h sleep 이면 어긋난다).
        let spring_now = et(2026, 3, 7, 20, 5);
        assert_eq!(
            next_et_fire_after(spring_now, 20, 5) - spring_now,
            23 * 3600
        );
        let fall_now = et(2026, 10, 31, 20, 5);
        assert_eq!(next_et_fire_after(fall_now, 20, 5) - fall_now, 25 * 3600);
    }

    // ---- 요구 1/5: 기본 발화 시각(ET 16:00) ------------------------------------

    /// 기본 문자열과 파싱 폴백이 같은 값을 가리킨다(둘이 어긋나면 파싱 실패 시
    /// 조용히 다른 시각에 돈다).
    #[test]
    fn update_default_fire_time_parses_to_the_same_pair() {
        assert_eq!(US_UPDATE_AT_ET_DEFAULT_HM, (16, 0));
        assert_eq!(
            crate::backfill_util::parse_hhmm_or(US_UPDATE_AT_ET_DEFAULT, (0, 0)),
            US_UPDATE_AT_ET_DEFAULT_HM,
        );
    }

    /// 기본 발화 ET 16:00 의 KST 투영은 EDT 05:00 / EST 06:00 이다(부팅 로그 값).
    /// NB1 뒤로 창 판정은 없다 — 투영은 표시용이다.
    #[test]
    fn default_update_fire_kst_projection() {
        let (uh, um) = US_UPDATE_AT_ET_DEFAULT_HM;
        assert_eq!(et_fire_kst_projection(uh, um), (5 * 60, 6 * 60));
        assert_eq!(fmt_minute_of_day(5 * 60), "05:00");
    }

    /// **1년 어느 날에 발화해도** ET 벽시계는 정확히 16:00 이고 KST 투영은 05:00/06:00
    /// 둘 중 하나다. 루프가 DST 전환일 두 날(2026-03-08 봄 / 2026-11-01 가을)을 포함하며,
    /// 현재 시각을 전혀 읽지 않는다(고정 날짜 주입만 쓴다 — 요구 5).
    #[test]
    fn update_fire_time_is_et_1600_every_day() {
        let (uh, um) = US_UPDATE_AT_ET_DEFAULT_HM;
        let mut day = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let (mut edt_days, mut est_days) = (0usize, 0usize);
        while day < end {
            // 그날 ET 정오에서 다음 발화를 잡는다 → 같은 날 16:00 이어야 한다.
            let now = et_epoch(day.and_hms_opt(12, 0, 0).unwrap());
            let fire = next_et_fire_after(now, uh, um);
            let local = us_session::local_naive_from_epoch(fire);
            assert_eq!(
                (local.date(), local.hour(), local.minute()),
                (day, uh, um),
                "{day} 발화 ET 벽시계"
            );
            let kst = (((fire + KST_OFFSET_SECONDS).rem_euclid(86_400)) / 60) as i32;
            match kst {
                300 => edt_days += 1,
                360 => est_days += 1,
                other => panic!("{day}: KST 투영이 05:00/06:00 이 아니다 ({other}분)"),
            }
            day = day.succ_opt().unwrap();
        }
        // 두 체제가 실제로 다 등장했다(= 전환일을 지나쳤다는 증거).
        assert!(
            edt_days > 200 && est_days > 100,
            "EDT {edt_days}일 / EST {est_days}일"
        );
        assert_eq!(edt_days + est_days, 365);
    }

    /// (A3) ET 16:00 발화가 고르는 대상 거래일은 **직전 달력일의 마지막 평일**이다
    /// (ET 20:00 이후만 "오늘"이 되는데, 그 구간은 KST 09~14시 = 국장 장중이라
    /// 유휴창과 교집합이 없다). 주말 대상은 금요일로 소급되므로 **일곱 런 전부
    /// 실행**되고 — 종전에는 월요일 런(대상 일)이 스킵돼 화요일에야 첫 실행이었다 —
    /// 월~금 5거래일은 전부 덮인다. 금요일은 토/일/월 런이 3중 커버하지만 merge 가
    /// 멱등이라 무해하다.
    #[test]
    fn update_target_at_et_1600_is_the_last_settled_weekday() {
        let fire = |y, m, d| {
            et_epoch(
                NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(16, 0, 0)
                    .unwrap(),
            )
        };
        // 2026-08-10(월) ~ 08-16(일) 일곱 런 — 전부 실행, 대상은 항상 평일.
        let cases = [
            ((2026, 8, 10), "2026-08-07"), // 월 런 → 일 → **금 소급** (종전 스킵)
            ((2026, 8, 11), "2026-08-10"), // 화 런 → 월
            ((2026, 8, 12), "2026-08-11"),
            ((2026, 8, 13), "2026-08-12"),
            ((2026, 8, 14), "2026-08-13"),
            ((2026, 8, 15), "2026-08-14"), // 토 런 → 금
            ((2026, 8, 16), "2026-08-14"), // 일 런 → 토 → **금 소급** (종전 스킵)
        ];
        let mut covered: HashSet<Weekday> = HashSet::new();
        for ((y, m, d), want) in cases {
            let ts = fire(y, m, d);
            let target = full_session_settled_date(ts);
            assert_eq!(target, want, "{y}-{m}-{d} ET 16:00 의 확정 거래일");
            let date = NaiveDate::parse_from_str(&target, "%Y-%m-%d").unwrap();
            assert!(
                !matches!(date.weekday(), Weekday::Sat | Weekday::Sun),
                "{target} — 대상 거래일이 주말이면 안 된다"
            );
            covered.insert(date.weekday());
        }
        assert_eq!(
            covered.len(),
            5,
            "월~금 5거래일이 전부 덮여야 한다: {covered:?}"
        );
        // 유휴창 시각에는 "오늘"이 대상이 될 수 없다 — 하루 지연은 산술의 결론이다.
        assert_ne!(full_session_settled_date(fire(2026, 8, 11)), "2026-08-11");
    }

    /// (A3) 주말 소급과 새 저장 확정 경계(`next_weekday(bucket_end) 09:30 ET`)가
    /// [`is_unsettled_daily_bar`] 판정을 흔들지 않는다. 금요일 봉은 금 20:05·토
    /// 09:30·일 16:00·월 09:29:59 ET 모두 미확정이고 월 09:30:00 ET 부터 확정이다.
    /// include_today=0 필터가 그 전에 확정 금요봉을 버리거나 미확정 봉을 확정으로
    /// 내보내면 이 테스트가 깨진다.
    #[test]
    fn weekend_observation_keeps_settlement_judgements() {
        let at = |y, m, d, hh, mi| {
            et_epoch(
                NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(hh, mi, 0)
                    .unwrap(),
            )
        };
        // 금요일(08-14) D 봉은 월요일(08-17) 09:30 ET 에 확정된다.
        for now in [
            at(2026, 8, 14, 20, 5),
            at(2026, 8, 15, 9, 30),
            at(2026, 8, 16, 16, 0),
            at(2026, 8, 17, 9, 29),
        ] {
            assert!(is_unsettled_daily_bar(bar_ts(2026, 8, 14), "D", now));
        }
        assert!(!is_unsettled_daily_bar(
            bar_ts(2026, 8, 14),
            "D",
            at(2026, 8, 17, 9, 30)
        ));
        // 방금 끝난 주(08-10~14)의 W 봉(수요일 스탬프)도 같은 경계를 쓴다.
        assert!(is_unsettled_daily_bar(
            bar_ts(2026, 8, 12),
            "W",
            at(2026, 8, 15, 21, 0)
        ));
        // 같은 봉을 그 주 수요일 장중에 보면 미확정(버킷 마지막 거래일 금 > 화).
        assert!(is_unsettled_daily_bar(
            bar_ts(2026, 8, 12),
            "W",
            at(2026, 8, 12, 12, 0)
        ));
        // 다음 주(08-17~) D 봉이 미리 있으면 일요일 관찰에서도 미확정이다.
        assert!(is_unsettled_daily_bar(
            bar_ts(2026, 8, 17),
            "D",
            at(2026, 8, 16, 16, 0)
        ));
    }

    // ---- 요구 2/5: 티어 범위 · 회전 · 예산 -----------------------------------

    fn usym(symbol: &str, active: bool) -> UsSymbol {
        UsSymbol {
            security_key: None,
            symbol: symbol.to_string(),
            exchcd: "82".to_string(),
            exchange: "NAS".to_string(),
            active,
            source: vec!["test".to_string()],
            extra: BTreeMap::new(),
        }
    }

    /// 목요일 = D + 1m 만 (W/M/Y 경계가 아니다).
    fn thursday() -> NaiveDate {
        let d = NaiveDate::from_ymd_opt(2026, 8, 13).unwrap();
        assert_eq!(d.weekday(), Weekday::Thu);
        d
    }

    /// Await loopback HTTP on a paused clock without letting it move: a running
    /// `spawn_blocking` task inhibits Tokio's auto-advance (documented
    /// test-util behavior; same helper as mk2 fix1).
    async fn frozen_io<F: std::future::Future>(io: F) -> F::Output {
        let (release, held) = std::sync::mpsc::channel::<()>();
        let hold = tokio::task::spawn_blocking(move || {
            let _ = held.recv();
        });
        let out = io.await;
        drop(release);
        hold.await.unwrap();
        out
    }

    #[test]
    fn w1_missing_ls_credentials_warn_on_transitions() {
        #[derive(Clone, Default)]
        struct Capture(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Capture {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let capture = Capture::default();
        let writer = capture.clone();
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            let root = "w1-credentials";
            for _ in 0..3 {
                assert!(!observe_ls_credentials(root, "backfill", false));
            }
            assert!(!observe_ls_credentials(root, "deepen", false));
            assert!(!observe_ls_credentials("w1-other-root", "backfill", false));
            assert!(observe_ls_credentials(root, "backfill", true));
            assert!(observe_ls_credentials(root, "backfill", true));
            assert!(!observe_ls_credentials(root, "backfill", false));
            let mut missing = MISSING_LS_CREDENTIALS.lock().unwrap();
            missing.remove(&(root.into(), "backfill"));
            missing.remove(&(root.into(), "deepen"));
            missing.remove(&("w1-other-root".into(), "backfill"));
        });
        let lines = capture.0.lock().unwrap();
        let logs = std::str::from_utf8(&lines).unwrap();
        assert_eq!(logs.matches("WARN").count(), 4, "{logs}");
        assert_eq!(logs.matches("INFO").count(), 1, "{logs}");
        assert!(logs.contains("suppressed=2"), "{logs}");
    }

    #[tokio::test]
    async fn w1_provider_breaker_keeps_unvisited_collection_checkpoints() {
        let _progress_serial = progress_test_guard();
        for coordinator_5xx in [false, true] {
            let root_dir = tmp_root("w1-provider-breaker");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let symbols = ["AAPL", "MSFT", "NVDA"];
            crate::collection_targets::test_admit(&root, &[], &symbols);
            let seen = Arc::new(Mutex::new(Vec::new()));
            let requests = seen.clone();
            let app = axum::Router::new().route("/v2/capabilities", axum::routing::get(move || async move {
                if coordinator_5xx {
                    (axum::http::StatusCode::SERVICE_UNAVAILABLE, axum::Json(serde_json::json!({})))
                } else {
                    (axum::http::StatusCode::OK, axum::Json(serde_json::json!({
                        "key_pool": "v1", "trs": {"g3204": {"healthy_keys": 1, "unique_keys": 1}}
                    })))
                }
            })).route("/v2/execute", axum::routing::post(
                move |axum::Json(request): axum::Json<serde_json::Value>| {
                    let requests = requests.clone();
                    async move {
                        let tr = request["tr"].as_str().unwrap();
                        let symbol = request["body"][format!("{tr}InBlock")]["symbol"]
                            .as_str().unwrap().to_owned();
                        requests.lock().unwrap().push(symbol);
                        if coordinator_5xx {
                            (axum::http::StatusCode::SERVICE_UNAVAILABLE, axum::Json(serde_json::json!({})))
                        } else {
                            (axum::http::StatusCode::OK, axum::Json(serde_json::json!({
                                "status": 401, "headers": {}, "payload": {},
                                "attempts": 1, "result": "credential_unavailable",
                                "all_eligible_unavailable": true, "outcome_unknown": false,
                            })))
                        }
                    }
                },
            ));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let state = Arc::new(EngineState {
                candles: crate::candle::CandleStore::new(),
                historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
                http: reqwest::Client::new(),
                ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&base)),
                candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
                data_root: root.clone(),
                gateway_internal_url: base,
                backtest_jobs: crate::backtester::JobStore::new(),
            });
            let resume_edate = symbols.iter().map(|s| (format!("us:{s}:D"), "20260901".into())).collect();
            let deepen_partial_day = symbols.iter().map(|s| format!("{s}:1m")).collect();
            let before = UsProgress { resume_edate, deepen_partial_day, ..Default::default() };
            save_progress(&root, &before);
            run_backfill(state.clone(), BackfillOptions { periods: vec!["D".into()], ..Default::default() }).await;
            let checkpoint = load_progress(&root);
            let sent = std::mem::take(&mut *seen.lock().unwrap());
            assert_eq!(sent, vec!["AAPL"; if coordinator_5xx { 3 } else { 1 }]);
            assert_eq!(checkpoint.stopped_because, "provider_breaker");
            assert_eq!(checkpoint.errors, 1);
            assert!(checkpoint.completed.is_empty());
            assert_eq!(checkpoint.truncated.keys().collect::<Vec<_>>(), [&"us:AAPL:D".to_string()]);
            assert_eq!(checkpoint.resume_edate, before.resume_edate);

            let retry_state = UsUpdateState {
                daily_retries: symbols.iter().map(|symbol| UsDailyRetry {
                    symbol: (*symbol).into(), exchcd: "82".into(), exchange: "NAS".into(),
                    trading_date: full_session_settled_date(Utc::now().timestamp()),
                    retry_at: "2000-01-01T00:00:00Z".into(),
                    ..Default::default()
                }).collect(),
                ..Default::default()
            };
            save_update_state(&root, &retry_state);
            if coordinator_5xx {
                tokio::time::timeout(std::time::Duration::from_secs(5), run_due_daily_retries(state.clone(), 0))
                    .await.expect("coordinator outage must stop before waiting for a collection slot");
            } else {
                run_due_daily_retries(state.clone(), 0).await;
            }
            let after = checked_update_state(&root, false).unwrap();
            let sent = std::mem::take(&mut *seen.lock().unwrap());
            assert!(!after.daily_retry_running);
            if coordinator_5xx {
                assert!(sent.is_empty());
                assert_eq!(after.daily_retries, retry_state.daily_retries);
            } else {
                assert_eq!(sent, ["AAPL"]);
                assert_eq!(after.daily_retries[0].attempts, 1);
                assert_eq!(after.daily_retries[1..], retry_state.daily_retries[1..]);

                for symbol in symbols {
                    // The store is already `by-id`; deepen only takes a symbol
                    // whose minute coverage is visible on its physical file.
                    merge_write(
                        &root,
                        "1m",
                        symbol,
                        &[Candle::new(
                            Utc::now().timestamp() / 60 * 60,
                            10.,
                            12.,
                            9.,
                            11.,
                            100.,
                        )],
                    )
                    .await
                    .unwrap();
                }
                let campaign = crate::candle_store::collection_gate::us_campaign(&root, None).unwrap();
                run_deepen(state, 0, false, None, campaign, false).await;
                let after = load_progress(&root);
                assert_eq!(*seen.lock().unwrap(), ["AAPL"]);
                assert_eq!(after.stopped_because, "provider_breaker");
                assert_eq!(after.errors, 1);
                assert_eq!(after.deepen_partial_day, before.deepen_partial_day);
            }
            server.abort();
            let _ = server.await;
        }
    }

    #[test]
    fn w1_replacement_freezes_unvisited_symbols_first_after_reload() {
        let root_dir = tmp_root("w1-superseded-order");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["A", "B", "C", "D"]);
        let universe = target_universe(&root).unwrap();
        let old_target = NaiveDate::from_ymd_opt(2026, 9, 3).unwrap();
        let (plan, legs) = plan_daily_update_work(
            &root,
            universe.clone(),
            old_target,
            None,
            "",
            daily_storage_settled_at(old_target, "D"),
        )
        .unwrap();
        let reference = crate::candle_due::freeze_work(&root, &(&plan, &legs)).unwrap();
        let mut st = UsUpdateState {
            campaign_id: "us-equity-old".into(),
            target_date: old_target.to_string(),
            frozen_work_ref: reference.clone(),
            legs_total: legs.len(),
            frozen_legs: legs.clone(),
            next_leg: 2,
            done: 2,
            ..Default::default()
        };
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-05T01:00:00Z").unwrap().to_utc();
        assert!(!prepare_daily_target(&root, &mut st, true, now).unwrap());
        let replacement = checked_update_state(&root, false).unwrap();
        assert!(replacement_is_pending(&replacement));
        assert_eq!(replacement.superseded_count, 1);
        let summary = replacement.last_superseded.as_ref().unwrap();
        assert_eq!(summary.replacement_campaign_id, replacement.campaign_id);
        assert_eq!((summary.next_leg, summary.done, summary.legs_total), (2, 2, legs.len()));
        let archive: SupersededDailyCampaign = crate::candle_due::thaw_work(&root, &summary.archive_ref).unwrap();
        assert_eq!(archive.state.frozen_work_ref, reference);
        let target = NaiveDate::parse_from_str(&replacement.target_date, "%Y-%m-%d").unwrap();
        let (_, new_legs) = plan_daily_update_work(
            &root,
            universe,
            target,
            replacement.replacement_start_symbol.as_deref(),
            "",
            now.timestamp(),
        )
        .unwrap();
        let order: Vec<_> = new_legs.iter().take_while(|leg| leg.period == "D")
            .map(|leg| leg.symbol.symbol.as_str()).collect();
        assert_eq!(order, ["C", "D", "A", "B"]);
        assert!(new_legs[order.len()..].iter().all(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some()));
        let (_, rotated) = plan_daily_update_work(
            &root, target_universe(&root).unwrap(), target, None, "B:1m", now.timestamp(),
        ).unwrap();
        let minutes: Vec<_> = rotated.iter().skip(order.len()).map(minute_order_key).collect();
        assert_eq!(minutes[0], "B:30m");
        assert_eq!(minutes.last().unwrap(), "B:1m");
        let members = |legs: &[UpdateLeg]| -> HashSet<_> {
            legs.iter().map(|leg| (leg.symbol.symbol.clone(), leg.period.clone())).collect()
        };
        assert_eq!(members(&new_legs), members(&legs));
        assert_eq!(new_legs.len(), legs.len());
    }

    #[test]
    fn bt28_replacement_does_not_carry_unvisited_minute_legs() {
        let root_dir = tmp_root("bt28-no-unvisited-carry");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["A", "B", "C", "D"]);
        let old_target = NaiveDate::from_ymd_opt(2026, 9, 3).unwrap();
        let (plan, legs) = plan_daily_update_work(
            &root, target_universe(&root).unwrap(), old_target, None, "",
            daily_storage_settled_at(old_target, "D"),
        ).unwrap();
        let mut st = UsUpdateState {
            campaign_id: "us-equity-old".into(),
            target_date: old_target.to_string(),
            frozen_work_ref: crate::candle_due::freeze_work(&root, &(&plan, &legs)).unwrap(),
            legs_total: legs.len(),
            frozen_legs: legs.clone(),
            next_leg: 2,
            done: 2,
            ..Default::default()
        };
        let minute: Vec<_> = legs.iter()
            .filter(|l| crate::candle_store::minute_ncnt(&l.period).is_some()).cloned().collect();
        assert!(minute.len() > 10);
        let mut kept = Vec::new();
        for (i, leg) in minute.iter().enumerate() {
            let mut item = incremental::fresh(&st, leg);
            match i {
                0 => item.state.was_isolated = true,
                1 => item.state.ls_attempts = 1,
                2 => item.policy_retired_execution = Some(crate::candle_store::UpdateExecutionState::Queued),
                3 => item.minute_resume = Some(incremental::MinuteResume {
                    cursor: ("A".into(), "1m".into()), observed_target: false }),
                4 => item.state.commit_intent = Some("intent".into()),
                _ => {}
            }
            if i < 5 { kept.push(incremental::key(leg)); }
            st.isolated.insert(incremental::key(leg), item);
        }
        let now = chrono::DateTime::parse_from_rfc3339("2026-09-05T01:00:00Z").unwrap().to_utc();
        assert!(!prepare_daily_target(&root, &mut st, true, now).unwrap());
        let replacement = checked_update_state(&root, false).unwrap();
        let mut got: Vec<_> = replacement.isolated.keys().cloned().collect();
        let mut want = kept.clone();
        got.sort();
        want.sort();
        assert_eq!(got, want);
        assert_eq!(replacement.unresolved_count, kept.len());
    }

    #[tokio::test]
    async fn bt164_us_update_start_failure_status_and_actual_start_clear() {
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("bt164-us-update-start");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        *PROGRESS.lock().unwrap() = None;
        let mut state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
            data_root: root.clone(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        save_update_state(&root, &UsUpdateState {
            last_error: Some("file-old-error".into()),
            ..UsUpdateState::default()
        });
        let state_path = update_state_path(&root);
        let before = std::fs::read(&state_path).unwrap();
        let mtime = std::fs::metadata(&state_path).unwrap().modified().unwrap();
        let maintenance = crate::candle_store::collection_gate::maintenance(&root).unwrap();
        run_daily_update(state.clone(), 0, Utc::now()).await;
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(std::fs::read(&state_path).unwrap(), before, "gate refusal must not write US update state");
        assert_eq!(std::fs::metadata(&state_path).unwrap().modified().unwrap(), mtime);
        let axum::Json(status) =
            crate::store_routes::us_candle_update_status(axum::extract::State(state.clone())).await;
        assert!(
            status["last_error"].as_str().is_some_and(|reason| reason.contains("collector:")
                && reason.contains("collectors_paused_or_maintenance")),
            "{status}"
        );
        drop(maintenance);

        let plan = UpdatePlan {
            hot: Vec::new(),
            retry: Vec::new(),
            cold: Vec::new(),
            boundary_cold: Vec::new(),
            cold_total: 0,
            rotation_days: 0,
        };
        let frozen_ref = crate::candle_due::freeze_work(&root, &(plan, Vec::<UpdateLeg>::new())).unwrap();
        let mut st = checked_update_state(&root, false).unwrap();
        assert_eq!(st.last_error.as_deref(), Some("file-old-error"));
        st.running = true;
        st.resume_pending = false;
        st.target_date = "2099-01-01".into();
        st.denominator = Some(crate::candle_due::Denominator {
            frozen_at: "fixture".into(),
            universe_hash: "fixture".into(),
            roster_hashes: BTreeMap::new(),
            listing_validity_hash: "fixture".into(),
            coordinates_hash: "fixture".into(),
            coordinates_count: 0,
        });
        st.frozen_work_ref = frozen_ref;
        save_update_state(&root, &st);
        Arc::get_mut(&mut state).unwrap().ls_auth =
            Some(crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
        run_daily_update(state.clone(), 0, Utc::now()).await;
        let axum::Json(status) =
            crate::store_routes::us_candle_update_status(axum::extract::State(state)).await;
        assert!(status["last_error"].is_null(), "actual start must clear last_error: {status}");
        *PROGRESS.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn bt164_us_update_repeated_start_error_skips_rewrite_and_changed_or_clear_writes() {
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("bt164-us-update-no-rewrite");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        *PROGRESS.lock().unwrap() = None;
        let mut state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
            data_root: root.clone(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let empty_plan = UpdatePlan {
            hot: Vec::new(), retry: Vec::new(), cold: Vec::new(),
            boundary_cold: Vec::new(), cold_total: 0, rotation_days: 0,
        };
        let frozen_ref = crate::candle_due::freeze_work(&root, &(empty_plan, Vec::<UpdateLeg>::new())).unwrap();
        let denominator = Some(crate::candle_due::Denominator {
            frozen_at: "fixture".into(), universe_hash: "fixture".into(), roster_hashes: BTreeMap::new(),
            listing_validity_hash: "fixture".into(), coordinates_hash: "fixture".into(), coordinates_count: 0,
        });
        save_update_state(&root, &UsUpdateState {
            running: true, resume_pending: false, target_date: "bad-date".into(),
            denominator: denominator.clone(), frozen_work_ref: frozen_ref.clone(),
            ..UsUpdateState::default()
        });
        let path = update_state_path(&root);
        run_daily_update(state.clone(), 0, Utc::now()).await;
        let first = std::fs::read(&path).unwrap();
        let first_value: UsUpdateState = serde_json::from_slice(&first).unwrap();
        assert!(first_value.last_error.as_deref().is_some_and(|e| e.contains("campaign_replacement:")), "{first_value:?}");
        let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        run_daily_update(state.clone(), 0, Utc::now()).await;
        assert_eq!(std::fs::read(&path).unwrap(), first, "same start error must not rewrite US update state");
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), mtime);

        // Different error through a production start-failure branch.
        save_update_state(&root, &UsUpdateState {
            running: false, resume_pending: false, target_date: String::new(),
            last_error: first_value.last_error.clone(),
            ..UsUpdateState::default()
        });
        run_daily_update(state.clone(), 0, Utc::now()).await;
        let second = std::fs::read(&path).unwrap();
        assert_ne!(second, first);
        let second_value: UsUpdateState = serde_json::from_slice(&second).unwrap();
        assert_eq!(second_value.last_error.as_deref(), Some("credential_unavailable: no_ls_credentials"));

        // Resolution on actual start is persisted.
        save_update_state(&root, &UsUpdateState {
            running: true, resume_pending: false, target_date: "2099-01-01".into(),
            last_error: second_value.last_error.clone(),
            denominator, frozen_work_ref: frozen_ref,
            ..UsUpdateState::default()
        });
        Arc::get_mut(&mut state).unwrap().ls_auth =
            Some(crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
        run_daily_update(state.clone(), 0, Utc::now()).await;
        let cleared = std::fs::read(&path).unwrap();
        assert_ne!(cleared, second);
        assert!(serde_json::from_slice::<UsUpdateState>(&cleared).unwrap().last_error.is_none());
        *PROGRESS.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn bt164_us_update_admission_success_clears_memory_without_work() {
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("bt164-us-update-no-work-clear");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        *PROGRESS.lock().unwrap() = None;
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
            data_root: root.clone(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let maintenance = crate::candle_store::collection_gate::maintenance(&root).unwrap();
        run_daily_update(state.clone(), 0, Utc::now()).await;
        assert!(crate::backfill_util::memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::UsUpdate,
        ).is_some());
        drop(maintenance);
        let now = Utc::now();
        let latest = full_session_settled_date(now.timestamp());
        save_update_state(&root, &UsUpdateState {
            target_date: latest,
            stopped_because: "finished".into(),
            errors: 0,
            ..UsUpdateState::default()
        });
        run_daily_update(state.clone(), 0, now).await;
        assert_eq!(crate::backfill_util::memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::UsUpdate,
        ), None, "admission success clears own lane even when there is no work");
        let axum::Json(status) =
            crate::store_routes::us_candle_update_status(axum::extract::State(state)).await;
        assert!(status["last_error"].is_null(), "{status}");
        *PROGRESS.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn bt164_us_backfill_auto_admission_clears_only_own_lane() {
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("bt164-us-backfill-auto-clear");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        *PROGRESS.lock().unwrap() = None;
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let mut state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
            data_root: root.clone(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let maintenance = crate::candle_store::collection_gate::maintenance(&root).unwrap();
        let outcome = spawn_backfill_outcome(
            state.clone(),
            BackfillOptions { periods: vec!["D".into()], ..Default::default() },
        );
        assert!(matches!(
            outcome,
            crate::backfill_util::StartOutcome::GateRefused("collectors_paused")
        ));
        assert!(crate::backfill_util::memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::UsBackfill,
        ).is_some());
        crate::backfill_util::record_memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::UsUpdate,
            "collector: other-lane",
        );
        drop(maintenance);

        // Hold RUNNING so start_target_campaign's admission clear is observable
        // before run_backfill_admitted itself can run.
        let (release, held) = tokio::sync::oneshot::channel::<()>();
        assert!(crate::backfill_util::spawn_exclusive(&RUNNING, async move {
            let _ = held.await;
        }));
        assert!(!start_target_campaign(state.clone(), "bt164_auto"));
        assert_eq!(
            crate::backfill_util::memory_startup_error(
                &root,
                crate::backfill_util::StartupTask::UsBackfill,
            ),
            None,
            "start_target_campaign admission clears UsBackfill lane"
        );
        assert_eq!(
            crate::backfill_util::memory_startup_error(
                &root,
                crate::backfill_util::StartupTask::UsUpdate,
            )
            .as_deref(),
            Some("collector: other-lane"),
            "other lane must be preserved"
        );
        release.send(()).unwrap();
        while RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        TARGET_CAMPAIGN_PENDING.store(false, Ordering::SeqCst);

        // run_backfill_admitted actual start also clears its own lane.
        crate::backfill_util::record_memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::UsBackfill,
            "collector: manual-denied",
        );
        Arc::get_mut(&mut state).unwrap().ls_auth =
            Some(crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
        run_backfill(
            state.clone(),
            BackfillOptions { periods: vec!["D".into()], ..Default::default() },
        ).await;
        assert_eq!(
            crate::backfill_util::memory_startup_error(
                &root,
                crate::backfill_util::StartupTask::UsBackfill,
            ),
            None,
            "run_backfill_admitted start clears UsBackfill lane"
        );
        assert_eq!(
            crate::backfill_util::memory_startup_error(
                &root,
                crate::backfill_util::StartupTask::UsUpdate,
            )
            .as_deref(),
            Some("collector: other-lane"),
            "other lane must still be preserved"
        );
        crate::backfill_util::clear_memory_startup_error(
            &root,
            crate::backfill_util::StartupTask::UsUpdate,
        );
        *PROGRESS.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn bt161_us_backfill_start_failure_is_visible_and_cleared_on_start() {
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("bt161-us-start-failure");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        *PROGRESS.lock().unwrap() = None;
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let mut state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
            data_root: root.clone(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        assert!(spawn_backfill(state.clone(), BackfillOptions::default()));
        while RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        let axum::Json(status) =
            crate::store_routes::us_candle_backfill_status(axum::extract::State(state.clone())).await;
        assert_eq!(status["last_error"], serde_json::json!("credential_unavailable: no_ls_credentials"), "{status}");

        Arc::get_mut(&mut state).unwrap().ls_auth =
            Some(crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
        let opts = BackfillOptions { periods: vec!["D".into()], ..Default::default() };
        assert!(spawn_backfill(state.clone(), opts));
        while RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        let axum::Json(status) =
            crate::store_routes::us_candle_backfill_status(axum::extract::State(state.clone())).await;
        assert!(status["last_error"].is_null(), "actual start must clear last_error: {status}");
        *PROGRESS.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&root);
    }

    /// One worker thread: immediate local failures must yield to /health/live,
    /// preserve unfinished cursors and avoid per-leg checkpoint rewrites.
    #[tokio::test]
    async fn c4_f2_collection_failures_yield_and_preserve_checkpoint() {
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("c4-f2-liveness");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["AAPL", "MSFT", "NVDA"]);
        let mut state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
            data_root: root.clone(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let mut progress = UsProgress::default();
        for symbol in ["AAPL", "MSFT", "NVDA"] {
            // sdate == edate fails locally before transport; no broker call.
            progress.resume_edate.insert(format!("us:{symbol}:1m"), MINUTE_FLOOR_DATE.into());
        }
        save_progress(&root, &progress);
        let before = std::fs::read(progress_path(&root)).unwrap();
        let opts = BackfillOptions { periods: vec!["1m".into()], minute_days: 1, ..Default::default() };
        run_backfill(state.clone(), opts.clone()).await;
        let campaign = crate::candle_store::collection_gate::us_campaign(&root, None).unwrap();
        run_deepen(state.clone(), 0, true, None, campaign, false).await;
        assert!(start_target_campaign(state.clone(), "c4_f2_fixture"));
        while RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        let after = load_progress(&root);
        assert_eq!(after.last_error.as_deref(), Some("credential_unavailable: no_ls_credentials"));
        let mut before_json: serde_json::Value = serde_json::from_slice(&before).unwrap();
        let mut after_json = serde_json::to_value(&after).unwrap();
        for value in [&mut before_json, &mut after_json] {
            if let Some(map) = value.as_object_mut() {
                map.remove("last_error");
                map.remove("updated_at");
            }
        }
        assert_eq!(after_json, before_json, "no credentials: only last_error/updated_at recorded, even reset_probe");
        let daily = UsUpdateState {
            daily_retries: vec![UsDailyRetry {
                symbol: "AAPL".into(), exchcd: "82".into(), exchange: "NAS".into(),
                trading_date: "2026-10-16".into(), retry_at: "2000-01-01T00:00:00Z".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        save_update_state(&root, &daily);
        let daily_before = std::fs::read(update_state_path(&root)).unwrap();
        run_due_daily_retries(state.clone(), 0).await;
        assert_eq!(std::fs::read(update_state_path(&root)).unwrap(), daily_before);

        Arc::get_mut(&mut state).unwrap().ls_auth = Some(crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1"));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, axum::Router::new().route("/health/live", axum::routing::get(crate::health_live))).await.unwrap();
        });
        // The leg backoff and checkpoint interval run on Tokio's clock. Pause it
        // so 50 ms / 1200 ms are positions on that clock, not wall-clock races.
        tokio::time::pause();
        let worker = tokio::spawn(run_backfill(state, opts));
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!worker.is_finished(), "instant errors must back off between legs");
        let checkpoint = std::fs::read(progress_path(&root)).unwrap();
        // The worker sits in its 1 s backoff, which cannot elapse during this
        // request, so the answer arrives while the failing legs still run.
        let response = frozen_io(
            reqwest::Client::new()
                .get(format!("http://{address}/health/live"))
                .send(),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);
        assert!(
            !worker.is_finished(),
            "/health/live answered while the failing legs still run"
        );
        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
        assert_eq!(std::fs::read(progress_path(&root)).unwrap(), checkpoint, "multiple failed legs share one checkpoint interval");
        tokio::time::resume();
        tokio::time::timeout(std::time::Duration::from_secs(5), worker).await.unwrap().unwrap();
        let after = load_progress(&root);
        assert_eq!(after.errors, 3);
        assert_eq!(after.budget_left, RunBudget::new(BackfillOptions::default().max_calls).remaining);
        assert_eq!(after.resume_edate, progress.resume_edate);
        assert!(after.completed.is_empty());
        assert!(!after.running);
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(root).unwrap();
    }

    /// 결함1: 「전체」 캠페인 발화가 백필 잠금(딥닝 등)에 막히면 잃지 않고 대기로 남고,
    /// 잠금이 비면 30초 틱이 시작한다.
    #[tokio::test]
    async fn blocked_target_campaign_is_pending_then_started_by_tick() {
        // This test takes the process-wide RUNNING lock via start_target_campaign,
        // so it shares the progress guard with the other RUNNING-lock writers.
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("c3f1-pending");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(&root).unwrap(),
            ),
            data_root: root.clone(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let starts = crate::backfill_util::test_watch_worker_starts(&root);
        let (release, held) = tokio::sync::oneshot::channel::<()>();
        assert!(crate::backfill_util::spawn_exclusive(&RUNNING, async move {
            let _ = held.await;
        }));
        assert!(!start_target_campaign(state.clone(), "scheduled_et"));
        assert!(TARGET_CAMPAIGN_PENDING.load(Ordering::SeqCst), "막힌 발화는 대기로 남는다");
        release.send(()).unwrap();
        while RUNNING.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
        pending_collection_tick(&state);
        assert!(!TARGET_CAMPAIGN_PENDING.load(Ordering::SeqCst), "잠금이 비면 틱이 시작한다");
        assert_eq!(starts.snapshot().get("us_backfill"), Some(&2));
        while RUNNING.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
        // C4 maintenance admission must fail before a successful spawn can
        // consume the trigger; the existing pending tick retries after release.
        let maintenance=crate::candle_store::collection_gate::maintenance(&root).unwrap();
        assert!(!start_target_campaign(state.clone(), "maintenance_busy"));
        assert!(TARGET_CAMPAIGN_PENDING.load(Ordering::SeqCst));
        assert!(!spawn_deepen(state.clone(), 1, false, None));
        drop(maintenance);
        pending_collection_tick(&state);
        assert!(!TARGET_CAMPAIGN_PENDING.load(Ordering::SeqCst));
        while RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        let maintenance=crate::candle_store::collection_gate::maintenance(&root).unwrap();
        DEEPEN_PENDING.store(false, Ordering::SeqCst);
        assert!(!schedule_deepen(state.clone(), 1)); // first scheduled trigger
        assert!(DEEPEN_PENDING.load(Ordering::SeqCst));
        drop(maintenance);
        pending_collection_tick(&state);
        while RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        assert!(!DEEPEN_PENDING.load(Ordering::SeqCst));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// BT #165 B2: a readable listing snapshot so daily admission reaches the
    /// collector instead of stopping at `listing_validity_unavailable`.
    fn bt165_seed_us_listing(root: &str, symbols: &[&str]) {
        let path = Path::new(root).join("candle-ingestion/series-date-ledger.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let series: Vec<_> = symbols
            .iter()
            .map(|symbol| {
                serde_json::json!({
                    "asset": "equity", "market": "us", "venue": "regular",
                    "symbol": symbol, "timeframe": "D",
                    "eligibility": {
                        "listing_start_date": "20260101", "listing_start_proof": "fixture",
                        "eligibility_start_date": "20260101", "eligibility_start_proof": "fixture",
                        "listing_end_date": null, "listing_end_proof": "",
                        "eligibility_end_date": null, "eligibility_end_proof": ""
                    }
                })
            })
            .collect();
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"series": series})).unwrap(),
        )
        .unwrap();
    }

    #[tokio::test]
    async fn bt165_us_daily_auto_maintenance_stop_rearms_pending_and_resumes() {
        use serde_json::{json, Value};
        let _serial = progress_test_guard();
        let _update_gate = crate::test_update_gate::us().await;
        let _pending = flag_restore(&DAILY_UPDATE_PENDING);
        let root_dir = tmp_root("bt165-us-daily-pause");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["AAPL", "MSFT"]);
        crate::collection_targets::test_set_minute_default(
            &root,
            crate::collection_targets::Market::Us,
            false,
        );
        bt165_seed_us_listing(&root, &["AAPL", "MSFT"]);
        let held: Arc<std::sync::Mutex<Option<crate::candle_store::collection_gate::MaintenanceRequest>>> =
            Arc::new(std::sync::Mutex::new(None));
        let held_handler = held.clone();
        let root_handler = root.clone();
        let triggered = Arc::new(AtomicBool::new(false));
        let triggered_handler = triggered.clone();
        let app = axum::Router::new()
            .route("/v2/capabilities", axum::routing::get(|| async {
                axum::Json(json!({"key_pool":"v1","trs":{
                    "g3204":{"healthy_keys":1,"unique_keys":1},
                    "g3203":{"healthy_keys":1,"unique_keys":1}}}))
            }))
            .route("/v2/execute", axum::routing::post(
                move |axum::Json(_request): axum::Json<Value>| {
                    let held = held_handler.clone();
                    let root = root_handler.clone();
                    let triggered = triggered_handler.clone();
                    async move {
                        if !triggered.swap(true, Ordering::SeqCst) {
                            *held.lock().unwrap() = Some(
                                crate::candle_store::collection_gate::request_auto_maintenance(
                                    &root,
                                    "2026-12-16T03:00:00Z".into(),
                                    "auto_basis_reimport",
                                    1,
                                )
                                .unwrap(),
                            );
                        }
                        let rows = [
                            json!({"date":"20260904","open":100,"high":110,"low":90,"close":105,"volume":1}),
                            json!({"date":"20260903","open":100,"high":110,"low":90,"close":105,"volume":1}),
                        ];
                        axum::Json(json!({
                            "status":200,
                            "headers":{"tr_cont":"N"},
                            "payload":{"rsp_cd":"00000","g3204OutBlock":{},"g3204OutBlock1":rows},
                            "attempts":1,"result":"success","outcome_unknown":false,
                        }))
                    }
                },
            ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(&root).unwrap(),
            ),
            data_root: root.clone(),
            gateway_internal_url: url,
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let now: chrono::DateTime<Utc> = "2026-09-05T00:05:00Z".parse().unwrap();
        DAILY_UPDATE_PENDING.store(false, Ordering::SeqCst);
        run_daily_update(state.clone(), 20, now).await;
        let saved = current_update_state(&root);
        assert_eq!(saved.stopped_because, "collectors_paused", "{saved:?}");
        assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst), "paused stop rearms pending");
        assert!(held.lock().unwrap().is_some(), "auto maintenance request held");
        let spy = crate::backfill_util::test_watch_worker_starts(&root);
        assert!(daily_retry_tick(state.clone(), 20, true, now));
        assert_eq!(spy.snapshot().get("us_update"), None, "pending window blocks resume");
        let request = held.lock().unwrap().take().unwrap();
        drop(request);
        assert!(daily_retry_tick(state.clone(), 20, true, now));
        assert_eq!(spy.snapshot().get("us_update"), Some(&1), "released window resumes update");
        // The resumed occurrence may run long; shutting down after observing its
        // start keeps the assertion focused on the rearm/resume contract.
        shutdown_gate::begin_shutdown(&root);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while UPDATE_RUNNING.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await;
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt165_us_backfill_auto_maintenance_stop_rearms_pending_and_resumes() {
        use serde_json::{json, Value};
        let _serial = progress_test_guard();
        let _update_gate = crate::test_update_gate::us().await;
        let _active = flag_restore(&TARGET_CAMPAIGN_ACTIVE);
        let _pending = flag_restore(&TARGET_CAMPAIGN_PENDING);
        let root_dir = tmp_root("bt165-us-backfill-pause");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        crate::collection_targets::test_set_minute_default(
            &root,
            crate::collection_targets::Market::Us,
            false,
        );
        let held: Arc<std::sync::Mutex<Option<crate::candle_store::collection_gate::MaintenanceRequest>>> =
            Arc::new(std::sync::Mutex::new(None));
        let held_handler = held.clone();
        let root_handler = root.clone();
        let triggered = Arc::new(AtomicBool::new(false));
        let triggered_handler = triggered.clone();
        let app = axum::Router::new()
            .route("/v2/capabilities", axum::routing::get(|| async {
                axum::Json(json!({"key_pool":"v1","trs":{
                    "g3204":{"healthy_keys":1,"unique_keys":1},
                    "g3203":{"healthy_keys":1,"unique_keys":1}}}))
            }))
            .route("/v2/execute", axum::routing::post(
                move |axum::Json(_request): axum::Json<Value>| {
                    let held = held_handler.clone();
                    let root = root_handler.clone();
                    let triggered = triggered_handler.clone();
                    async move {
                        if !triggered.swap(true, Ordering::SeqCst) {
                            *held.lock().unwrap() = Some(
                                crate::candle_store::collection_gate::request_auto_maintenance(
                                    &root,
                                    "2026-12-16T03:00:00Z".into(),
                                    "auto_basis_reimport",
                                    1,
                                )
                                .unwrap(),
                            );
                        }
                        let rows = [
                            json!({"date":"20260904","open":100,"high":110,"low":90,"close":105,"volume":1}),
                        ];
                        axum::Json(json!({
                            "status":200,
                            "headers":{"tr_cont":"N"},
                            "payload":{"rsp_cd":"00000","g3204OutBlock":{},"g3204OutBlock1":rows},
                            "attempts":1,"result":"success","outcome_unknown":false,
                        }))
                    }
                },
            ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(&root).unwrap(),
            ),
            data_root: root.clone(),
            gateway_internal_url: url,
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let campaign = crate::candle_store::collection_gate::us_campaign(&root, None).unwrap();
        TARGET_CAMPAIGN_ACTIVE.store(true, Ordering::SeqCst);
        TARGET_CAMPAIGN_PENDING.store(false, Ordering::SeqCst);
        run_backfill_admitted(state.clone(), BackfillOptions::default(), campaign).await;
        assert_eq!(load_progress(&root).stopped_because, "collectors_paused");
        assert!(
            TARGET_CAMPAIGN_PENDING.load(Ordering::SeqCst),
            "paused backfill rearms pending"
        );
        assert!(held.lock().unwrap().is_some(), "auto maintenance request held");
        TARGET_CAMPAIGN_ACTIVE.store(false, Ordering::SeqCst);
        let spy = crate::backfill_util::test_watch_worker_starts(&root);
        let request = held.lock().unwrap().take().unwrap();
        drop(request);
        pending_collection_tick(&state);
        assert_eq!(spy.snapshot().get("us_backfill"), Some(&1), "released window starts backfill");
        assert!(!TARGET_CAMPAIGN_PENDING.load(Ordering::SeqCst));
        shutdown_gate::begin_shutdown(&root);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while RUNNING.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await;
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn bt165_us_deepen_auto_maintenance_stop_rearms_pending_and_resumes() {
        use serde_json::{json, Value};
        let _serial = progress_test_guard();
        let _update_gate = crate::test_update_gate::us().await;
        let _pending = flag_restore(&DEEPEN_PENDING);
        let prior_calls = DEEPEN_PENDING_CALLS.load(Ordering::SeqCst);
        let root_dir = tmp_root("bt165-us-deepen-pause");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["AAPL", "MSFT"]);
        let ts = Utc::now().timestamp().div_euclid(60) * 60 - 86_400;
        for symbol in ["AAPL", "MSFT"] {
            merge_write(&root, "1m", symbol, &[Candle::new(ts, 100., 110., 90., 105., 1.)])
                .await
                .unwrap();
        }
        let held: Arc<std::sync::Mutex<Option<crate::candle_store::collection_gate::MaintenanceRequest>>> =
            Arc::new(std::sync::Mutex::new(None));
        let held_handler = held.clone();
        let root_handler = root.clone();
        let triggered = Arc::new(AtomicBool::new(false));
        let triggered_handler = triggered.clone();
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(
            move |axum::Json(_request): axum::Json<Value>| {
                let held = held_handler.clone();
                let root = root_handler.clone();
                let triggered = triggered_handler.clone();
                async move {
                    if !triggered.swap(true, Ordering::SeqCst) {
                        *held.lock().unwrap() = Some(
                            crate::candle_store::collection_gate::request_auto_maintenance(
                                &root,
                                "2026-12-16T03:00:00Z".into(),
                                "auto_basis_reimport",
                                1,
                            )
                            .unwrap(),
                        );
                    }
                    axum::Json(json!({
                        "status":200,"headers":{},
                        "payload":{"rsp_cd":"12345","rsp_msg":"fixture failure"},
                        "attempts":1,"result":"success","outcome_unknown":false,
                    }))
                }
            },
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(&root).unwrap(),
            ),
            data_root: root.clone(),
            gateway_internal_url: url,
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let campaign = crate::candle_store::collection_gate::us_campaign(&root, None).unwrap();
        DEEPEN_PENDING.store(false, Ordering::SeqCst);
        run_deepen(state.clone(), 2, false, None, campaign, true).await;
        assert_eq!(load_progress(&root).stopped_because, "collectors_paused");
        assert!(DEEPEN_PENDING.load(Ordering::SeqCst), "paused deepen rearms pending");
        assert!(held.lock().unwrap().is_some(), "auto maintenance request held");
        let spy = crate::backfill_util::test_watch_worker_starts(&root);
        let request = held.lock().unwrap().take().unwrap();
        drop(request);
        pending_collection_tick(&state);
        assert_eq!(spy.snapshot().get("us_deepen"), Some(&1), "released window starts deepen");
        assert!(!DEEPEN_PENDING.load(Ordering::SeqCst));
        shutdown_gate::begin_shutdown(&root);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while RUNNING.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await;
        DEEPEN_PENDING_CALLS.store(prior_calls, Ordering::SeqCst);
        server.abort();
        let _ = server.await;
    }

    /// NB1: 시드·딥닝 백필은 같은 루트의 미장 정기 갱신이 끝날 때까지 레그 경계에서
    /// 양보하고, 다른 루트의 갱신에는 양보하지 않는다.
    #[tokio::test(start_paused = true)]
    async fn nb1_backfill_yields_to_regular_update_on_the_same_root() {
        let mark = regular_update_mark("/nb1-root");
        yield_to_regular_update("/nb1-other-root", "backfill").await;
        let waiting = tokio::spawn(async { yield_to_regular_update("/nb1-root", "backfill").await });
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        assert!(!waiting.is_finished(), "정기 갱신 중에는 기다린다");
        drop(mark);
        tokio::time::timeout(std::time::Duration::from_secs(10), waiting)
            .await
            .expect("갱신이 끝나면 이어 간다")
            .unwrap();
    }

    /// C3(PLAN-v0.3 §3.3): 수집 대상 계획은 `active`·상한·회전을 보지 않는다 — 대상
    /// 전 종목이 매일 D·분봉을 받고, 경계일엔 W/M/Y 도 받는다. 콜드 회전 레그는 없다.
    #[test]
    fn target_plan_runs_every_target_daily_without_rotation() {
        let targets: Vec<UsSymbol> = (1..=70).map(|i| usym(&format!("T{i:03}"), false)).collect();
        let plan = target_plan(targets.clone());
        let legs = build_update_legs(&plan, thursday());
        assert!(legs.iter().all(|l| l.tier == UpdateTier::Hot), "회전 콜드 레그 없음");
        for period in ["D", "1m"] {
            assert_eq!(
                legs.iter().filter(|l| l.period == period).count(),
                70,
                "{period}: active=false·상한(종전 64) 무관하게 대상 전 종목"
            );
        }
        let friday = NaiveDate::from_ymd_opt(2026, 8, 14).unwrap();
        let legs = build_update_legs(&plan, friday);
        assert_eq!(legs.iter().filter(|l| l.period == "W").count(), 70);
        assert_eq!(next_update_cursor(&legs, legs.len(), ""), "", "회전 커서는 움직이지 않는다");
    }

    /// **회전은 '런 수', 창은 '캘린더일'이다.** 두 단위를 직접 비교하면(종전 테스트가
    /// `back >= rotation + 14` 로 그랬다) 주 2회 스킵만큼의 부족분을 그대로 통과시킨다.
    /// 여기서는 회전 런 수를 실제 캘린더 길이로 환산한 뒤 창과 견준다.
    #[test]
    fn cold_daily_window_covers_the_real_rotation_calendar_length() {
        for rotation in [1usize, 7, 30, 90, 365] {
            let back = cold_daily_back_days(rotation);
            let calendar = cold_rotation_calendar_days(rotation);
            assert!(
                back >= calendar + 14,
                "회전 {rotation}런 = {calendar} 캘린더일인데 창 {back}일 — 구멍이 남는다"
            );
            // 미국 주식은 캘린더 7일당 약 5 거래일.
            let rows = (back as f64 * 5.0 / 7.0).ceil();
            assert!(
                rows <= 500.0,
                "회전 {rotation}런 창 {back}일 ≈ {rows}행 > 1페이지"
            );
        }
        // 주 5회만 커서가 전진한다: 90런 = 18주 = 126 캘린더일.
        assert_eq!(cold_rotation_calendar_days(90), 126);
        assert_eq!(cold_daily_back_days(90), 156);
        assert_eq!(
            cold_daily_back_days(0),
            UPDATE_HOT_DAILY_BACK_DAYS,
            "회전을 껐으면 핫과 같은 창"
        );
        // 창이 2페이지로 넘어가는 지점도 일봉 레그 페이지 상한(3) 안이다.
        let big = cold_daily_back_days(1_000);
        let rows = (big as f64 * 5.0 / 7.0).ceil() as u32;
        assert!(
            rows.div_ceil(STORE_ROWS_PER_PAGE as u32) <= UPDATE_DAILY_MAX_PAGES,
            "회전 1,000런 창 {big}일 ≈ {rows}행 — 페이지 상한 {UPDATE_DAILY_MAX_PAGES}장을 넘는다"
        );
    }

    /// 종전 구현이 남긴 **정확한 구멍**을 산술로 못박는다: 90런 회전에 120 캘린더일
    /// 창이면 한 바퀴(126일)에 6일이 비고, 새 창(156일)은 그것을 덮는다.
    #[test]
    fn old_calendar_day_window_left_a_gap_every_rotation() {
        let rotation_runs = 90usize;
        let calendar = cold_rotation_calendar_days(rotation_runs); // 126
        let legacy_window = rotation_runs as i64 + COLD_DAILY_BACK_MARGIN_DAYS; // 120
        assert_eq!(
            calendar - legacy_window,
            6,
            "종전 창이 매 바퀴 6일 모자랐다"
        );
        assert!(
            cold_daily_back_days(rotation_runs) - calendar >= COLD_DAILY_BACK_MARGIN_DAYS,
            "새 창은 한 바퀴를 덮고 여유까지 남긴다"
        );
    }

    /// 스토어 실측 창: 정상 상태는 하한 그대로(비용 불변), 결손이 있으면 그만큼
    /// 넓히고, 페이지 상한을 넘으면 상한에서 자르되 **그 사실을 반환한다.**
    #[test]
    fn catch_up_window_follows_the_store_and_never_shrinks_below_the_floor() {
        let floor = cold_daily_back_days(90); // 156
                                              // 스토어가 없다(백필 시드 전) → 하한 그대로.
        assert_eq!(catch_up_back_days(floor, None, "20260816"), (floor, false));
        // 정상 상태(어제까지 저장) → 하한이 이긴다 = 종전과 완전히 같은 창.
        assert_eq!(
            catch_up_back_days(floor, Some("20260815"), "20260816"),
            (floor, false)
        );
        // 회전 한 바퀴만큼 밀렸다 → 여전히 하한 안이다.
        assert_eq!(
            catch_up_back_days(floor, Some("20260412"), "20260816"),
            (floor, false)
        );
        // 직전 방문이 실패해 두 바퀴(252일)가 밀렸다 → 창이 결손 전체를 덮는다.
        let (back, capped) = catch_up_back_days(floor, Some("20251207"), "20260816");
        assert_eq!(back, 252 + CATCH_UP_MARGIN_DAYS);
        assert!(!capped);
        assert!(
            back > floor,
            "회전 창만 썼으면 {}일 구간이 영원히 안 들어간다",
            252 - floor
        );
        // 상한을 넘는 결손은 상한까지만 덮고 **capped=true** 로 알린다.
        let (back, capped) = catch_up_back_days(floor, Some("20100101"), "20260816");
        assert_eq!(back, CATCH_UP_MAX_BACK_DAYS);
        assert!(capped, "한 레그로 못 메우는 결손은 조용히 넘어가지 않는다");
        // 미래 날짜/깨진 문자열은 하한으로 떨어진다(창이 음수가 되지 않는다).
        assert_eq!(
            catch_up_back_days(floor, Some("20270101"), "20260816"),
            (floor, false)
        );
        assert_eq!(
            catch_up_back_days(floor, Some("nope"), "20260816"),
            (floor, false)
        );
        assert_eq!(
            catch_up_back_days(floor, Some("20260815"), "nope"),
            (floor, false)
        );
    }

    /// 옛 동결 계획(회전 콜드 레그)의 재개: 한 콜드 심볼의 레그를 **부분 완주하면
    /// 커서를 전진시키지 않는다.**
    #[test]
    fn legacy_cold_cursor_never_advances_on_partial_symbol() {
        let leg = |period: &str| UpdateLeg {
            security_key: None,
            completion: None,
            symbol: usym("C01", false),
            period: period.to_string(),
            tier: UpdateTier::Cold,
            daily_back_days: 120,
            target_date: "2026-08-13".into(),
            bucket_id: "2026-08-13".into(),
        };
        let multi = vec![leg("D"), leg("W")];
        assert_eq!(next_update_cursor(&multi, 1, "C00"), "C00", "부분 완주는 전진 금지");
        assert_eq!(next_update_cursor(&multi, 2, "C00"), "C01");
    }

    /// DST 전환 구간의 분봉 ts 가 왕복 무손실이다 — 스토어는 절대 epoch 만 담으므로
    /// 여기가 어긋나면 전환일 봉이 스토어에서 한 시간 밀린다.
    #[test]
    fn dst_edge_bars_round_trip_through_the_store_convention() {
        // **합성 픽스처**(실측 아님) — 검증 대상은 순전히 시계 산술이다.
        let payload: serde_json::Value = serde_json::from_str(
            r#"{"g3203OutBlock1": [
  {"date": "20260306", "loctime": "093100", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0},
  {"date": "20260308", "loctime": "030000", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0},
  {"date": "20260309", "loctime": "093100", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0},
  {"date": "20261101", "loctime": "020000", "open": 1, "high": 1, "low": 1, "close": 1, "exevol": 1, "amount": 0}
]}"#,
        )
        .unwrap();
        let mut fetch = OverseasChartFetch {
            tr: "g3203".to_string(),
            candles: parse_g3203_candles(&payload),
            ..Default::default()
        };
        fetch.finish_minute(1);
        for bar in &fetch.candles {
            let store = Candle::new(bar.ts, bar.open, bar.high, bar.low, bar.close, bar.volume);
            let back = from_store_candle(&store, true);
            assert_eq!(back.local_date, bar.local_date, "ts={}", bar.ts);
            assert_eq!(back.local_time, bar.local_time, "ts={}", bar.ts);
        }
        // 봄 갭 직후 03:00 EDT 봉의 시작 라벨은 02:59 가 아니라 01:59 EST 다.
        assert!(
            fetch
                .candles
                .iter()
                .any(|c| c.local_date == "20260308" && c.local_time == "015900"),
            "봄 갭을 문자열 뺄셈으로 넘으면 없는 시각(02:59)이 나온다"
        );
        // EST(3/6)와 EDT(3/9)의 같은 벽시계가 다른 epoch 로 간다.
        let est = fetch
            .candles
            .iter()
            .find(|c| c.local_date == "20260306")
            .unwrap();
        let edt = fetch
            .candles
            .iter()
            .find(|c| c.local_date == "20260309")
            .unwrap();
        assert_eq!(est.local_time, edt.local_time, "같은 벽시계");
        assert_ne!(
            (edt.ts - est.ts) % 86400,
            0,
            "DST 때문에 정확히 정수일 차이가 아니어야 한다"
        );
    }

    // ---- 유니버스 / 경로 ----------------------------------------------------

    #[test]
    fn symbol_normalization_blocks_path_escapes() {
        assert_eq!(normalize_symbol(" aapl "), Some("AAPL".into()));
        assert_eq!(normalize_symbol("BRK.B"), Some("BRK.B".into()));
        assert_eq!(normalize_symbol("RDS-A"), Some("RDS-A".into()));
        for bad in ["", "../../etc/passwd", "AA/PL", "AA PL", "..", "삼성전자"] {
            assert_eq!(normalize_symbol(bad), None, "{bad}");
        }
        assert_eq!(normalize_symbol(&"A".repeat(17)), None);
    }

    #[test]
    fn live2_period_aliases_read_the_same_native_files() {
        let root_dir = tmp_root("live2-period-aliases");
        let root = root_dir.as_str().to_owned();
        for (alias, period) in [("1d", "D"), ("1w", "W"), ("1mo", "M"), ("1y", "Y")] {
            let path = csv_path(&root, period, "AAPL");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "1792713600,10,12,9,11,100\n").unwrap();
            assert_eq!(backing_period(&root, "AAPL", alias).as_deref(), Some(period));
            let native = read_for_timeframe(&root, "AAPL", period, None, None);
            let aliased = read_for_timeframe(&root, "AAPL", alias, None, None);
            assert_eq!(native.len(), 1);
            assert_eq!(aliased.len(), native.len());
            assert_eq!(aliased[0].ts, native[0].ts);
            assert_eq!(aliased[0].close, native[0].close);
        }
        assert!(backing_period(&root, "AAPL", "2d").is_none());
        assert!(read_for_timeframe(&root, "AAPL", "2d", None, None).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn universe_manifest_parse_failure_preserves_file() {
        let root_dir = tmp_root("universe-corrupt");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let path = manifest_path(&root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = b"[{\"symbol\":\"AAPL\"";
        std::fs::write(&path, original).unwrap();
        // A corrupt catalog is an error, never an empty universe, and is not rewritten.
        let error = read_universe_manifest(&root).unwrap_err();
        assert!(error.to_string().contains("catalog parse failed"));
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn universe_manifest_backfill_read_failure_preserves_resume() {
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("universe-backfill-resume");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let path = manifest_path(&root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = br#"[{"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":true,"source":["feed"]}]"#.to_vec();
        std::fs::write(&path, &original).unwrap();
        crate::collection_targets::ensure_migrated(&root).unwrap();
        let mut progress = UsProgress {
            running: true,
            periods: vec!["D".into()],
            ..Default::default()
        };
        progress
            .resume_edate
            .insert("us:AAPL:D".into(), "20260901".into());
        save_progress(&root, &progress);

        // An offline endpoint pauses at the fetch boundary, so dropping the run
        // models interruption after refresh without sending a provider request.
        let (reached_tx, mut reached_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        let app = axum::Router::new().fallback(move || {
            let signal = reached_tx.clone();
            async move {
                let _ = signal.send(());
                std::future::pending::<axum::http::StatusCode>().await
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{address}"
            ))),
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(&root).unwrap(),
            ),
            data_root: root.clone(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let opts = BackfillOptions {
            periods: vec!["D".into()],
            ..Default::default()
        };
        let checkpoint = serde_json::to_value(load_progress(&root)).unwrap();
        std::fs::write(&path, b"[broken").unwrap();
        run_backfill(state.clone(), opts.clone()).await;
        let after = load_progress(&root);
        assert!(
            after.last_error.as_deref().is_some_and(|reason| reason.starts_with("collection_targets:")),
            "manifest read failure must be recorded: {:?}",
            after.last_error
        );
        let mut before_json = checkpoint;
        let mut after_json = serde_json::to_value(&after).unwrap();
        for value in [&mut before_json, &mut after_json] {
            if let Some(map) = value.as_object_mut() {
                map.remove("last_error");
                map.remove("updated_at");
            }
        }
        assert_eq!(after_json, before_json, "resume eligibility must be preserved");
        assert_eq!(std::fs::read(&path).unwrap(), b"[broken");
        std::fs::write(&path, &original).unwrap();

        tokio::select! {
            hit = reached_rx.recv() => {
                assert!(hit.is_some(), "mock fetch server exited before request");
            },
            _ = run_backfill(state.clone(), opts.clone()) => panic!("catalog read stopped backfill"),
        }
        assert!(
            reached_rx.try_recv().is_err(),
            "first invocation reached fetch exactly once"
        );
        assert_eq!(std::fs::read(&path).unwrap(), original, "backfill never rewrites the catalog");
        let interrupted = load_progress(&root);
        assert!(interrupted.running, "startup resume remains eligible");
        assert_eq!(interrupted.current, "us:AAPL:D");
        assert_eq!(interrupted.resume_edate["us:AAPL:D"], "20260901");
        assert!(interrupted.finished_at.is_none());
        assert!(interrupted.stopped_because.is_empty());

        // The next invocation reaches the same unfinished leg after writes recover.
        tokio::select! {
            hit = reached_rx.recv() => {
                assert!(hit.is_some(), "mock fetch server exited before request");
            },
            _ = run_backfill(state, opts) => panic!("next backfill did not resume"),
        }
        assert!(
            reached_rx.try_recv().is_err(),
            "second invocation reached fetch exactly once"
        );
        assert!(load_progress(&root).running);
        assert_eq!(load_progress(&root).current, "us:AAPL:D");
        server.abort();
        let _ = server.await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn universe_manifest_read_keeps_active_frozen() {
        let root_dir = tmp_root("universe-frozen");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let path = manifest_path(&root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = serde_json::json!([{
            "symbol": "AAPL", "exchcd": "82", "exchange": "NAS",
            "active": true, "source": ["master"], "exchcd_source": "master"
        }]);
        std::fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
        let out = read_universe_manifest(&root).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].symbol, "AAPL");
        assert!(out[0].active, "발견 코드가 없으니 active 는 동결값 그대로다");
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved, original, "읽기는 매니페스트를 쓰지 않는다");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 매니페스트가 심볼 → `exchcd` 를 **LS 콜 0 으로** 답한다.
    ///
    /// 차트 경로가 `exchange` 없이 불렸을 때 NYSE 종목(GE·IBM·KO)이 나스닥 축으로
    /// 조회돼 사유 없는 0봉이 되던 것을 막는 색인이다. `active=false` 여도 답해야
    /// 한다 — 거래소는 종목의 고정 속성이라 구독 여부와 무관하고, 워치리스트에서
    /// 뺀 종목의 히스토리 조회에서 오히려 필요하다.
    #[test]
    fn manifest_answers_symbol_to_exchcd_without_ls_calls() {
        let root_dir = tmp_root("exchcd-index");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let path = manifest_path(&root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"[{"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":false,"source":["master"]},
                {"symbol":"KO","exchcd":"81","exchange":"NYS","active":false,"source":["master"]}]"#,
        )
        .unwrap();
        assert_eq!(exchcd_for_symbol(&root, "KO").as_deref(), Some("81"));
        assert_eq!(exchcd_for_symbol(&root, "AAPL").as_deref(), Some("82"));
        assert_eq!(
            exchcd_for_symbol(&root, "ko").as_deref(),
            Some("81"),
            "심볼은 정규화(대문자)해서 찾는다"
        );
        assert_eq!(
            exchcd_for_symbol(&root, "NOPE"),
            None,
            "모르는 종목은 지어내지 않는다 — 호출부가 기본값으로 떨어지고 그 사실을 고지한다"
        );
        assert_eq!(
            exchcd_for_symbol(&root, "../etc/passwd"),
            None,
            "티커 형식이 아니면 색인을 타지 않는다"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn build_update_legs(plan: &UpdatePlan, date: NaiveDate) -> Vec<UpdateLeg> {
        build_requested_update_legs(plan, date, &plan.hot)
    }

    #[test]
    fn backfill_periods_come_from_policy_and_explicit_requests_can_only_narrow() {
        let root_dir = tmp_root("b26-policy-periods");
        let root = root_dir.as_str().to_owned();
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        let configured = minute_periods(&root).unwrap();
        assert_eq!(configured, ["1m", "3m", "5m", "10m", "15m", "30m", "60m"]);
        let opts = BackfillOptions::default();
        assert_eq!(opts.minute_days, 0);
        assert_eq!(plan_backfill_periods(&opts.periods, &configured),
            ["D", "W", "M", "Y", "1m", "3m", "5m", "10m", "15m", "30m", "60m"]);
        assert_eq!(plan_backfill_periods(&["5m".into(), "D".into(), "240m".into()], &configured),
            ["D", "5m"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn b26_manual_and_automatic_backfill_respect_minute_policy_and_pause() {
        let _serial = progress_test_guard();
        let root_dir = tmp_root("b26-us-minute-loopback");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        use crate::collection_targets::{self as targets, Market};
        targets::test_admit(&root, &[], &["AAPL"]);
        let policy = targets::path(&root, Market::Us);
        let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&policy).unwrap()).unwrap();
        doc["minute_periods"] = serde_json::json!(["1m", "5m"]);
        std::fs::write(&policy, serde_json::to_vec(&doc).unwrap()).unwrap();
        let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = requests.clone();
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(
            move |axum::Json(request): axum::Json<serde_json::Value>| {
                let seen = seen.clone();
                async move {
                    let tr = request["tr"].as_str().unwrap().to_owned();
                    seen.lock().unwrap().push((tr.clone(), request["body"][format!("{tr}InBlock")]["ncnt"].clone()));
                    axum::Json(serde_json::json!({
                        "status":200,"headers":{"tr_cont":"N"},"payload":{"rsp_cd":"00000",
                        "g3203OutBlock1":[],"g3204OutBlock1":[]},
                        "attempts":1,"result":"success","outcome_unknown":false,
                    }))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
            data_root: root.clone(),
            gateway_internal_url: url,
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let request = || async {
            crate::store_routes::us_candle_backfill_start(
                axum::extract::State(state.clone()),
                axum::extract::Query(serde_json::from_value(serde_json::json!({
                    "periods":"1m", "minute_days":0, "force":true,
                })).unwrap()),
            ).await.0
        };
        shutdown_gate::control(&root, "drain").unwrap();
        assert!(!start_target_campaign(state.clone(), "b26_paused_test"));
        assert_ne!(request().await["status"], "started");
        assert!(requests.lock().unwrap().is_empty());
        shutdown_gate::control(&root, "resume").unwrap();
        doc["minute_collection_default"] = serde_json::json!(false);
        std::fs::write(&policy, serde_json::to_vec(&doc).unwrap()).unwrap();
        assert_eq!(request().await["status"], "started");
        while RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        assert!(requests.lock().unwrap().is_empty());
        assert!(load_progress(&root).completed.is_empty());

        doc["minute_collection_default"] = serde_json::json!(true);
        std::fs::write(&policy, serde_json::to_vec(&doc).unwrap()).unwrap();
        assert!(start_target_campaign(state.clone(), "b26_default_on_test"));
        while RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        let seen = requests.lock().unwrap();
        let first_minute = seen.iter().position(|(tr, _)| tr == collection_tr("1m")).unwrap();
        assert_eq!(first_minute, 4);
        assert_eq!(seen.len(), 6);
        assert_eq!(seen[4].1, 1);
        assert_eq!(seen[5].1, 5);
        drop(seen);
        assert_eq!(request().await["status"], "started");
        while RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        assert_eq!(requests.lock().unwrap().last().unwrap().1, 1);
        assert_eq!(requests.lock().unwrap().len(), 7);
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn b26_due_daily_retry_takes_the_minute_update_lock_before_pending_resume() {
        use serde_json::{json, Value};
        let _serial = progress_test_guard();
        // These flags are process-wide: serialize with every US update test.
        let _update_gate = crate::test_update_gate::us().await;
        let root_dir = tmp_root("b26-d-retry-yield");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = sent.clone();
        let app = axum::Router::new()
            .route("/v2/capabilities", axum::routing::get(|| async {
                axum::Json(json!({"key_pool":"v1","trs":{"g3204":{"healthy_keys":1,"unique_keys":1}}}))
            }))
            .route("/v2/execute", axum::routing::post(move |axum::Json(request): axum::Json<Value>| {
                seen.lock().unwrap().push(request["tr"].clone());
                async {
                    axum::Json(json!({"status":200,"headers":{"tr_cont":"N"},
                        "payload":{"rsp_cd":"00000","g3204OutBlock":{},"g3204OutBlock1":[
                            {"date":"20260904","open":100,"high":110,"low":90,"close":105,"volume":1}
                        ]},"attempts":1,"result":"success","outcome_unknown":false}))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
            data_root: root.clone(), gateway_internal_url: url,
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let now: chrono::DateTime<Utc> = "2026-09-05T00:05:00Z".parse().unwrap();
        let retry_at = (now + Duration::seconds(5)).to_rfc3339();
        let retries = vec![UsDailyRetry { symbol: "AAPL".into(), exchcd: "82".into(),
            exchange: "NAS".into(), trading_date: "2026-09-04".into(), retry_at, ..Default::default() }];
        let next_daily = (now + Duration::hours(23)).timestamp();
        let minute_deadline = minute_lane_seconds(&state, next_daily, &retries, now.timestamp()).await;
        assert_eq!(minute_deadline, 5);
        let due = now + Duration::seconds(5);
        assert_eq!(minute_lane_seconds(&state, next_daily, &retries, due.timestamp()).await, 0);
        assert!(!incremental::Policy::production(0).permits(std::time::Duration::ZERO));
        save_update_state(&root, &UsUpdateState { resume_pending: true, stopped_because: "window_exceeded".into(),
            daily_retries: retries, ..Default::default() });
        let _running = flag_restore(&UPDATE_RUNNING);
        let _pending = flag_restore(&DAILY_UPDATE_PENDING);
        DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
        assert!(daily_retry_tick(state, 20, true, due));
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while UPDATE_RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        }).await.unwrap();
        assert_eq!(*sent.lock().unwrap(), [json!("g3204")]);
        assert!(current_update_state(&root).daily_retries.is_empty());
        assert!(DAILY_UPDATE_PENDING.load(Ordering::SeqCst), "minute continuation remains pending");
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(root).unwrap();
    }

    async fn daily_health_state(
        root: &str,
        daily_healthy: Arc<std::sync::atomic::AtomicU64>,
    ) -> (Arc<EngineState>, tokio::task::JoinHandle<()>) {
        let app = axum::Router::new().route("/v2/capabilities", axum::routing::get(
            move || {
                let healthy = daily_healthy.load(Ordering::SeqCst);
                async move {
                    axum::Json(serde_json::json!({"key_pool":"v1","trs":{
                        "g3204":{"healthy_keys":healthy,"unique_keys":1},
                        "g3203":{"healthy_keys":1,"unique_keys":1}}}))
                }
            },
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
            ),
            data_root: root.into(),
            gateway_internal_url: url,
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        (state, server)
    }

    fn blocked_minute_retries(
        now: chrono::DateTime<Utc>,
    ) -> (Vec<UsDailyRetry>, i64) {
        let retries = vec![UsDailyRetry {
            symbol: "AAPL".into(), exchcd: "82".into(), exchange: "NAS".into(),
            trading_date: "2026-09-04".into(),
            retry_at: (now - Duration::minutes(5)).to_rfc3339(),
            ..Default::default()
        }];
        (retries, (now + Duration::hours(23)).timestamp())
    }

    #[tokio::test]
    async fn b26_minute_window_ignores_a_daily_retry_that_cannot_be_admitted() {
        let _serial = progress_test_guard();
        let _update_gate = crate::test_update_gate::us().await;
        let _pending = flag_restore(&DAILY_UPDATE_PENDING);
        let root_dir = tmp_root("b26-d-retry-min-window");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let (state, server) = daily_health_state(&root, Arc::new(std::sync::atomic::AtomicU64::new(0))).await;
        let now: chrono::DateTime<Utc> = "2026-09-05T00:05:00Z".parse().unwrap();
        let (retries, next_daily) = blocked_minute_retries(now);
        let seconds = minute_lane_seconds(&state, next_daily, &retries, now.timestamp()).await;
        assert_eq!(seconds, MINUTE_HEALTH_RECHECK_SECONDS,
            "a blocked D retry must not close the minute window to the next fire");
        // The 30-second window must also lead back to the minute resume, not to
        // another unadmittable retry tick.
        let starts = crate::backfill_util::test_watch_worker_starts(&root);
        save_update_state(&root, &UsUpdateState {
            resume_pending: true,
            stopped_because: "window_exceeded".into(),
            daily_retries: retries,
            budget_max: 20,
            ..Default::default()
        });
        DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
        assert!(daily_retry_tick(state.clone(), 20, true, now));
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while UPDATE_RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        }).await.unwrap();
        let snapshot = starts.snapshot();
        assert_eq!(snapshot.get("us_update"), Some(&1));
        assert_eq!(snapshot.get("us_daily_retry"), None);
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn b26_closed_daily_pool_does_not_block_pending_minute_resume() {
        use std::sync::atomic::AtomicU64;
        let _serial = progress_test_guard();
        let _update_gate = crate::test_update_gate::us().await;
        let _pending = flag_restore(&DAILY_UPDATE_PENDING);
        let root_dir = tmp_root("b26-closed-d-pool-resume");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let health = Arc::new(AtomicU64::new(0));
        let (state, server) = daily_health_state(&root, health.clone()).await;
        let now: chrono::DateTime<Utc> = "2026-09-05T00:05:00Z".parse().unwrap();
        let (retries, _) = blocked_minute_retries(now);
        let starts = crate::backfill_util::test_watch_worker_starts(&root);
        state.ls_auth.as_ref().unwrap().healthy_collection_keys("g3204").await;
        let pending = || {
            save_update_state(&root, &UsUpdateState {
                resume_pending: true,
                stopped_because: "window_exceeded".into(),
                daily_retries: retries.clone(),
                budget_max: 20,
                ..Default::default()
            });
            DAILY_UPDATE_PENDING.store(true, Ordering::SeqCst);
        };
        for _ in 0..3 {
            pending();
            assert!(daily_retry_tick(state.clone(), 20, true, now));
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                while UPDATE_RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
            }).await.unwrap();
        }
        let snapshot = starts.snapshot();
        assert_eq!(snapshot.get("us_update"), Some(&3), "closed D pool must let the minute resume start every tick");
        assert_eq!(snapshot.get("us_daily_retry"), None, "a retry that cannot be admitted must not run first");

        health.store(1, Ordering::SeqCst);
        // No health refresh: age the cached zero past the tick period. A stale
        // observation must become "unknown" so the retry re-observes the pool.
        state.ls_auth.as_ref().unwrap().test_age_collection_health(
            std::time::Duration::from_secs(MINUTE_HEALTH_RECHECK_SECONDS + 1),
        ).await;
        pending();
        assert!(daily_retry_tick(state.clone(), 20, true, now));
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while UPDATE_RUNNING.load(Ordering::SeqCst) { tokio::task::yield_now().await; }
        }).await.unwrap();
        let recovered = starts.snapshot();
        assert_eq!(recovered.get("us_daily_retry"), Some(&1), "recovered D pool leads the next tick");
        assert_eq!(recovered.get("us_update"), Some(&3), "recovered retry must not defer to the minute resume");
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn b26_blocked_daily_retry_window_rechecks_shortly_and_recovers() {
        let root_dir = tmp_root("b26-d-retry-recheck");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let now: chrono::DateTime<Utc> = "2026-09-05T00:05:00Z".parse().unwrap();
        let (retries, next_daily) = blocked_minute_retries(now);
        let (blocked, server) = daily_health_state(&root, Arc::new(std::sync::atomic::AtomicU64::new(0))).await;
        assert_eq!(
            minute_lane_seconds(&blocked, next_daily, &retries, now.timestamp()).await,
            MINUTE_HEALTH_RECHECK_SECONDS,
            "a closed D pool yields only until the short health recheck"
        );
        server.abort();
        let _ = server.await;
        drop(blocked);
        // Once the pool recovers the due retry may take the priority slot again,
        // so the minute window closes immediately as before.
        let (healthy, server) = daily_health_state(&root, Arc::new(std::sync::atomic::AtomicU64::new(1))).await;
        assert_eq!(
            minute_lane_seconds(&healthy, next_daily, &retries, now.timestamp()).await,
            0
        );
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn b26_deepen_restarts_at_the_next_seed_after_first_seed_spends_the_budget() {
        use serde_json::{json, Value};
        let _serial = progress_test_guard();
        let root_dir = tmp_root("b26-deepen-rotation");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["AAPL", "MSFT"]);
        let ts = Utc::now().timestamp().div_euclid(60) * 60 - 86_400;
        for symbol in ["AAPL", "MSFT"] {
            merge_write(&root, "1m", symbol, &[Candle::new(ts, 100., 110., 90., 105., 1.)]).await.unwrap();
        }
        let sent = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let seen = sent.clone();
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(
            move |axum::Json(request): axum::Json<Value>| {
                seen.lock().unwrap().push(request["body"]["g3203InBlock"]["symbol"].clone());
                async { axum::Json(json!({"status":200,"headers":{},"payload":{"rsp_cd":"12345","rsp_msg":"fixture failure"},
                    "attempts":1,"result":"success","outcome_unknown":false})) }
            },
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
            data_root: root.clone(), gateway_internal_url: url,
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        for symbol in ["AAPL", "MSFT"] {
            let campaign = crate::candle_store::collection_gate::us_campaign(&root, None).unwrap();
            run_deepen(state.clone(), 1, false, None, campaign, false).await;
            let saved = load_progress(&root);
            assert_eq!(saved.deepen_cursor, format!("0001:{symbol}"));
            assert_eq!(saved.budget_left, 0);
        }
        assert_eq!(*sent.lock().unwrap(), [json!("AAPL"), json!("MSFT")]);
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn b26_incremental_minute_walk_preserves_off_cursor_and_entire_et_day() {
        use serde_json::{json, Value};
        use crate::collection_targets::{self as targets, Market};

        let root_dir = tmp_root("b26-et-minute-walk");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::provider_bad_rows::tests::initialize(&root);
        targets::test_admit(&root, &[], &["AAPL"]);
        let policy = targets::path(&root, Market::Us);
        let policy_doc: Value = serde_json::from_slice(&std::fs::read(&policy).unwrap()).unwrap();
        let (sdate, edate, floor) = incremental_minute_bounds("2026-11-23").unwrap();
        let minute_row = |start, span| {
            let (date, time) = us_session::local_yyyymmdd_hhmmss_from_epoch(start + span);
            json!({"date":date,"loctime":time,"open":100,"high":110,"low":90,"close":105,"exevol":1})
        };
        let mut rows: Vec<_> = (0..955).rev().map(|i| minute_row(floor + (485 + i) * 60, 60)).collect();
        rows.extend((0..240).rev().map(|i| minute_row(floor + i * 60, 60)));
        let five_date = "2026-12-02";
        let (_, _, five_floor) = incremental_minute_bounds(five_date).unwrap();
        let five_start = five_floor + (23 * 60 + 15) * 60;
        let mut bad = minute_row(five_start - 300, 300);
        bad["close"] = json!("malformed");
        let five_minute = vec![minute_row(five_start, 300), bad];
        let seen = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let app_seen = seen.clone();
        let app_policy = policy.clone();
        let mut off_doc = policy_doc.clone();
        off_doc["minute_collection_default"] = json!(false);
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(
            move |axum::Json(request): axum::Json<Value>| {
                assert_eq!(request["max_physical_attempts"], 1);
                let body = request["body"]["g3203InBlock"].clone();
                let (page, next) = if body["ncnt"] == 5 {
                    (five_minute.clone(), None)
                } else {
                    match body["cts_time"].as_str().unwrap() {
                        "" => {
                            crate::backfill_util::write_atomic(&app_policy, &off_doc.to_string()).unwrap();
                            (rows[..500].to_vec(), Some("111100"))
                        }
                        "111100" => (rows[500..1000].to_vec(), Some("111000")),
                        "111000" => (rows[1000..].to_vec(), None),
                        cursor => panic!("unexpected cursor {cursor}"),
                    }
                };
                app_seen.lock().unwrap().push(body);
                let header = next.map_or_else(|| json!({}), |time| json!({"cts_date":"20261123","cts_time":time}));
                async move {
                    axum::Json(json!({"status":200,"headers":{"tr_cont":if next.is_some() {"Y"} else {"N"}},
                        "payload":{"rsp_cd":"00000","g3203OutBlock":header,"g3203OutBlock1":page},
                        "sent_at":"2026-12-03T00:20:00Z","attempts":1,"result":"success","outcome_unknown":false}))
                }
            },
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let state = EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
            data_root: root.clone(),
            gateway_internal_url: url,
            backtest_jobs: crate::backtester::JobStore::new(),
        };
        let mut leg = UpdateLeg {
            security_key: None,
            symbol: usym("AAPL", true), period: "1m".into(), tier: UpdateTier::Hot,
            daily_back_days: 2, target_date: "2026-11-23".into(), bucket_id: "2026-11-23".into(),
            completion: None,
        };
        let mut progress = UsUpdateState {
            campaign_id: "b26-et-minute".into(), target_date: leg.target_date.clone(),
            ..Default::default()
        };
        let mut executor = incremental::Production { state: &state, regular_target: String::new(), weekend_now: None };
        let mut budget = RunBudget::new(20);
        let timing = incremental::Policy::unbounded();
        let id = incremental::key(&leg);
        assert!(matches!(collection_gate::scope(incremental::one(
            &root, &mut progress, &leg, &mut executor, &mut budget, &timing,
        )).await.unwrap(), incremental::Disposition::Settled(false)));
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(read_candles(&root, "1m", "AAPL").len(), 500);
        let saved = checked_update_state(&root, false).unwrap();
        assert!(saved.isolated[&id].policy_retired_execution.is_some());
        assert_eq!(saved.isolated[&id].minute_resume.as_ref().unwrap().cursor.1, "111100");

        crate::backfill_util::write_atomic(&policy, &policy_doc.to_string()).unwrap();
        progress = saved;
        assert!(matches!(collection_gate::scope(incremental::one(
            &root, &mut progress, &leg, &mut executor, &mut budget, &timing,
        )).await.unwrap(), incremental::Disposition::Settled(true)));
        let stored = read_candles(&root, "1m", "AAPL");
        assert_eq!(stored.len(), 1195);
        assert_eq!(stored.iter().filter(|row| (floor..floor + 4 * 3600).contains(&row.ts)).count(), 240);
        {
            let seen = seen.lock().unwrap();
            assert_eq!(seen.iter().map(|body| body["cts_time"].as_str().unwrap()).collect::<Vec<_>>(),
                ["", "111100", "111000"]);
            assert!(seen.iter().all(|body|
                (body["sdate"].as_str(), body["edate"].as_str(), body["ncnt"].as_u64())
                    == (Some(sdate.as_str()), Some(edate.as_str()), Some(1))
            ));
        }

        leg.period = "5m".into();
        leg.target_date = five_date.into();
        leg.bucket_id = five_date.into();
        assert!(matches!(collection_gate::scope(incremental::one(
            &root, &mut progress, &leg, &mut executor, &mut budget, &timing,
        )).await.unwrap(), incremental::Disposition::Settled(false)));
        let received = seen.lock().unwrap().last().unwrap().clone();
        assert_eq!((received["sdate"].as_str(), received["edate"].as_str(), received["ncnt"].as_u64()),
            (Some("20261201"), Some("20261202"), Some(5)));
        let csv = crate::candle_csv::read(&store_file_path(&root, "5m", "AAPL")).unwrap();
        assert_eq!(csv.len(), 1);
        assert_eq!(csv[0].candle.ts, five_start);
        assert_eq!(chrono::DateTime::from_timestamp(five_start, 0).unwrap().to_rfc3339(),
            "2026-12-03T00:15:00+00:00");
        assert!(!csv[0].proof_id.is_empty());
        assert_eq!(provider_gaps_in_range(&root, "AAPL", "5m", &leg.target_date, &leg.target_date)
            .unwrap().unhandled, 1);
        assert_eq!(committed_target_proofs(&root, "5m", "AAPL", &leg.target_date).unwrap(), [csv[0].proof_id.clone()]);
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hot_update_orders_daily_before_minute_and_stops_at_the_target_date() {
        let plan = UpdatePlan {
            hot: vec![usym("AAPL", true)],
            retry: Vec::new(),
            cold: Vec::new(),
            boundary_cold: Vec::new(),
            cold_total: 0,
            rotation_days: 90,
        };
        let legs = build_update_legs(&plan, NaiveDate::from_ymd_opt(2026, 9, 3).unwrap());
        assert_eq!(legs[0].period, "D");
        assert_eq!(legs.iter().map(|leg| leg.period.as_str()).collect::<Vec<_>>(), ["D", "W", "M", "Y", "1m"]);
        assert!(legs.iter().all(|leg| leg.target_date == "2026-09-03"));

        let (sdate, edate, floor) = incremental_minute_bounds("2026-11-23").unwrap();
        assert_eq!((sdate.as_str(), edate.as_str()), ("20261122", "20261123"));
        assert_eq!(us_session::local_yyyymmdd_hhmmss_from_epoch(floor),
            ("20261122".into(), "200000".into()));
    }

    #[test]
    fn minute_skip_requires_one_zero_daily_row_and_terminal_proof() {
        let mut zero = daily_overseas_bar(bar_ts(2026, 9, 3), "20260903");
        zero.volume = 0.0;
        let complete = OverseasChartFetch {
            candles: vec![zero.clone()],
            end_signal: Some(EndSignal::TrContN),
            ..Default::default()
        };
        assert!(verified_daily_zero(&complete, "2026-09-03"));

        let mut truncated = complete.clone();
        truncated.truncated = true;
        truncated.end_signal = None;
        assert!(!verified_daily_zero(&truncated, "2026-09-03"));

        let mut duplicate = complete.clone();
        duplicate.candles.push(zero);
        assert!(!verified_daily_zero(&duplicate, "2026-09-03"));

        let mut positive = complete;
        positive.candles[0].volume = 1.0;
        assert!(!verified_daily_zero(&positive, "2026-09-03"));
    }

    #[test]
    fn duplicate_target_skip_requires_a_clean_completed_run() {
        assert!(update_target_already_complete(
            "2026-09-04",
            "finished",
            0,
            "2026-09-04"
        ));
        assert!(update_target_already_complete(
            "2026-09-04",
            "target_already_complete",
            0,
            "2026-09-04"
        ));
        assert!(!update_target_already_complete(
            "2026-09-04",
            "partial_failures",
            0,
            "2026-09-04"
        ));
        assert!(!update_target_already_complete(
            "2026-09-04",
            "finished",
            1,
            "2026-09-04"
        ));
        assert!(!update_target_already_complete(
            "2026-09-03",
            "finished",
            0,
            "2026-09-04"
        ));
    }

    /// 일봉 계열 확정 판정은 `next_weekday(bucket_end) 09:30 ET` 다. 방금 닫힌
    /// 거래일(ET 20:00) 봉도 익일 평일 09:30 ET 전에는 미확정이다(2026-12-07 실측:
    /// ET 20:06 거래량이 부분치).
    #[test]
    fn daily_bar_is_settled_only_after_next_weekday_0930_et() {
        let et = |y, m, d, hh, mi| {
            et_epoch(
                NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(hh, mi, 0)
                    .unwrap(),
            )
        };
        let bar_ts = |y, m, d| {
            NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        };
        let now = et(2026, 8, 7, 20, 5); // 08-07(금) 거래일이 닫혔지만 정산 전
        assert!(is_unsettled_daily_bar(bar_ts(2026, 8, 7), "D", now));
        // 08-06(목) 봉은 08-07(금) 09:30 ET 에 이미 확정됐다.
        assert!(!is_unsettled_daily_bar(bar_ts(2026, 8, 6), "D", now));
        // 아직 오지 않은 거래일 봉은 미확정.
        assert!(is_unsettled_daily_bar(bar_ts(2026, 8, 10), "D", now));
        // 마감 전이면 그날 봉은 아직 미확정이다.
        let intraday = et(2026, 8, 7, 11, 0);
        assert!(is_unsettled_daily_bar(bar_ts(2026, 8, 7), "D", intraday));
        // **진행 중 W/M/Y 버킷**: 수요일에 보는 그 주 주봉은 아직 안 끝났다.
        let wed = et(2026, 8, 5, 21, 0);
        assert!(
            is_unsettled_daily_bar(bar_ts(2026, 8, 3), "W", wed),
            "진행 중 주봉"
        );
        // 그 주 금요일 봉도 다음 평일 09:30 ET 전에는 미확정이다.
        assert!(is_unsettled_daily_bar(bar_ts(2026, 8, 3), "W", now));
        assert!(!is_unsettled_daily_bar(
            bar_ts(2026, 8, 3),
            "W",
            et(2026, 8, 10, 9, 30)
        ));
        // 지난 주/달/해 봉은 언제 봐도 확정이다.
        assert!(!is_unsettled_daily_bar(bar_ts(2026, 7, 27), "W", now));
        assert!(!is_unsettled_daily_bar(bar_ts(2025, 6, 15), "Y", now));
        // 올해 연봉은 12월 마지막 평일의 다음 평일 09:30 ET 전까지 진행 중이다.
        assert!(is_unsettled_daily_bar(bar_ts(2026, 3, 2), "Y", now));
    }

    /// 계약 정본(`us-daily-settlement-contract.json`)의 16개 case 전수를 실제
    /// 경계 함수와 대조한다. 파일이 없거나 case 가 줄면 skip 없이 실패한다.
    #[test]
    fn us_daily_settlement_contract_matches_storage_boundary() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../contracts/us-daily-settlement-contract.json"
        );
        let raw = std::fs::read_to_string(path).expect("us daily settlement contract");
        let doc: serde_json::Value = serde_json::from_str(&raw).expect("contract json");
        assert_eq!(doc["version"], 1);
        assert_eq!(doc["timezone"], "America/New_York");
        assert_eq!(doc["extends"], "us-session-contract.json");
        assert_eq!(doc["provider"], "LS");
        assert_eq!(doc["tr"], "g3204");
        assert_eq!(doc["market"], "us");
        assert_eq!(doc["asset_class"], "equity");
        assert_eq!(doc["periods"], serde_json::json!(["D", "W", "M", "Y"]));
        let storage = &doc["us_equity_daily_storage_settlement"];
        assert_eq!(storage["mode"], "next_weekday_et_hhmm");
        assert_eq!(storage["hour"], 9);
        assert_eq!(storage["minute"], 30);
        assert_eq!(storage["et_minute_of_day"], 570);
        assert_eq!(storage["et_wall_clock"], "09:30:00");
        assert_eq!(storage["calendar_independent"], true);
        assert!(storage["holiday_unsettled_recovery"]["bt"].is_string());
        assert!(storage["holiday_unsettled_recovery"]["wts"].is_string());
        let cases = doc["cases"].as_array().expect("cases array");
        assert_eq!(cases.len(), 16);
        for case in cases {
            let id = case["id"].as_str().expect("case id");
            let bar_date = NaiveDate::parse_from_str(
                case["bar_date"].as_str().expect("bar_date"),
                "%Y-%m-%d",
            )
            .expect("bar_date format");
            let period = case["period"].as_str().expect("period");
            let bucket_end = NaiveDate::parse_from_str(
                case["bucket_end"].as_str().expect("bucket_end"),
                "%Y-%m-%d",
            )
            .expect("bucket_end format");
            let settled_at_ts = case["settled_at_ts"].as_i64().expect("settled_at_ts");
            let received_at_ts = case["received_at_ts"].as_i64().expect("received_at_ts");
            let settled = case["settled"].as_bool().expect("settled");
            assert_eq!(
                crate::candle_store::bucket_final_trading_day(bar_date, period),
                bucket_end,
                "{id}: bucket_end"
            );
            assert_eq!(
                daily_storage_settled_at(bar_date, period),
                settled_at_ts,
                "{id}: settled_at_ts"
            );
            let ts = bar_date.and_hms_opt(0, 0, 0).expect("midnight").and_utc().timestamp();
            assert_eq!(
                is_unsettled_daily_bar(ts, period, received_at_ts),
                !settled,
                "{id}: settlement verdict"
            );
            if period == "D" {
                assert_eq!(
                    (bar_date.format("%Y-%m-%d").to_string()
                        <= daily_storage_settled_date(received_at_ts)),
                    settled,
                    "{id}: settled date"
                );
            }
        }
    }

    /// 저장 전 필터는 미정산 D 행만 제외한다. 16:05·20:05·익일 09:29:59 ET 의
    /// 당일 D 는 빠지고 09:30:00 ET 부터 들어간다(분봉·W/M/Y 는 불변).
    #[test]
    fn daily_storage_filters_exclude_only_unsettled_d_rows() {
        let at = |y, m, d, hh, mi| {
            et_epoch(
                NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(hh, mi, 0)
                    .unwrap(),
            )
        };
        let today = daily_overseas_bar(bar_ts(2026, 12, 7), "20261207");
        let prior = daily_overseas_bar(bar_ts(2026, 12, 4), "20261204");
        let rows = [today.clone(), prior.clone()];
        for now in [
            at(2026, 12, 7, 16, 5),
            at(2026, 12, 7, 20, 5),
            at(2026, 12, 8, 9, 29),
        ] {
            let kept: Vec<i64> = settled_store_bars(&rows, "D", now)
                .iter()
                .map(|candle| candle.ts)
                .collect();
            assert_eq!(kept, vec![bar_ts(2026, 12, 4)]);
            let filtered: Vec<i64> =
                filter_update_store_bars(&rows, "D", "2026-12-07", now)
                    .iter()
                    .map(|candle| candle.ts)
                    .collect();
            assert_eq!(filtered, vec![bar_ts(2026, 12, 4)]);
        }
        let settled_at = at(2026, 12, 8, 9, 30);
        let kept: Vec<i64> = settled_store_bars(&rows, "D", settled_at)
            .iter()
            .map(|candle| candle.ts)
            .collect();
        assert_eq!(kept, vec![bar_ts(2026, 12, 7), bar_ts(2026, 12, 4)]);
        assert_eq!(
            filter_update_store_bars(&rows, "D", "2026-12-07", settled_at).len(),
            2
        );
        // W/M/Y 는 저장 전 필터를 적용하지 않는다.
        for period in ["W", "M", "Y"] {
            assert_eq!(settled_store_bars(&rows, period, at(2026, 12, 7, 16, 5)).len(), 2);
        }
        // 분봉도 그대로다.
        let minute = from_store_candle(
            &Candle::new(at(2026, 12, 7, 15, 59), 1.0, 1.0, 1.0, 1.0, 1.0),
            true,
        );
        assert_eq!(
            settled_store_bars(std::slice::from_ref(&minute), "1m", at(2026, 12, 7, 16, 5)).len(),
            1
        );
        // 추수감사절(2026-11-26) 09:30 ET 에 11-25 봉이 부분 거래량으로 1회 저장돼도,
        // 다음 영업일(11-27) 30일 재조회 창은 정산된 11-25 행을 포함해 Upsert 로 덮는다.
        assert!(
            us_session::shift_yyyymmdd("20261127", -UPDATE_HOT_DAILY_BACK_DAYS).as_str()
                <= "20261125"
        );
        let holiday = daily_overseas_bar(bar_ts(2026, 11, 25), "20261125");
        let kept = filter_update_store_bars(
            std::slice::from_ref(&holiday),
            "D",
            "2026-11-27",
            at(2026, 11, 27, 16, 0),
        );
        assert_eq!(kept.len(), 1);
    }

    /// 20:05·주말 런은 분봉 레그 목표일(방금 닫힌 날)과 D 레그 목표일(정산 완료된
    /// 이전 평일)을 분리한다. 16:00 정기 런에서는 둘이 같다.
    #[test]
    fn daily_plan_separates_minute_and_daily_targets_after_full_session_close() {
        let root_dir = tmp_root("daily-plan-split");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::collection_targets::test_admit(&root, &[], &["AAPL"]);
        let universe = target_universe(&root).unwrap();
        let target = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let (_, legs) = plan_daily_update_work(
            &root,
            universe.clone(),
            target,
            None,
            "",
            et_epoch(
                NaiveDate::from_ymd_opt(2026, 12, 7)
                    .unwrap()
                    .and_hms_opt(20, 5, 0)
                    .unwrap(),
            ),
        )
        .unwrap();
        assert!(legs.iter().any(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some()));
        for leg in legs.iter().filter(|leg| leg.period == "D") {
            assert_eq!(leg.target_date, "2026-12-04", "{}", leg.symbol.symbol);
            assert_eq!(leg.bucket_id, "2026-12-04");
        }
        for leg in legs.iter().filter(|leg| crate::candle_store::minute_ncnt(&leg.period).is_some()) {
            assert_eq!(leg.target_date, "2026-12-07", "{} {}", leg.symbol.symbol, leg.period);
        }
        // 평일 ET 16:00 정기 런의 캠페인 목표일은 직전 평일이고 D 도 같다.
        let regular_target = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let (_, regular) = plan_daily_update_work(
            &root,
            universe,
            regular_target,
            None,
            "",
            et_epoch(
                NaiveDate::from_ymd_opt(2026, 12, 7)
                    .unwrap()
                    .and_hms_opt(16, 0, 0)
                    .unwrap(),
            ),
        )
        .unwrap();
        for leg in regular.iter().filter(|leg| leg.period == "D") {
            assert_eq!(leg.target_date, "2026-12-04");
            assert_eq!(leg.bucket_id, "2026-12-04");
        }
    }

    /// LS g3204 응답 proof(테스트). `merge_write_for_symbol` 의 provenance 캡처가
    /// 실제 WAL/proof 를 만들도록 response_at 만 바꿔 재사용한다.
    fn g3204_test_proof(response_at: &str) -> crate::candle_ingestion::ProviderProof {
        let raw = r#"{"rsp_cd":"00000","g3204OutBlock1":[]}"#.to_string();
        crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "g3204".into(),
            request_date_start: "20260101".into(),
            request_date_end: "20261231".into(),
            raw_response: raw.clone(),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            response_at: response_at.into(),
            http_status: 200,
            provider_code: "00000".into(),
            ..Default::default()
        }
    }

    /// 실제 BT 저장 경로(`merge_write_for_symbol` → WAL `MergeMode::Upsert`)로
    /// LS proof 를 붙여 D 봉을 쓴다.
    async fn merge_daily_with_proof(
        root: &str,
        sym: &UsSymbol,
        candle: Candle,
        response_at: &str,
    ) {
        crate::candle_provenance::scope(async {
            crate::candle_provenance::capture(g3204_test_proof(response_at));
            merge_write_for_symbol(root, "D", sym, &[candle]).await
        })
        .await
        .expect("merge_write_for_symbol");
    }

    fn write_attributed_daily_row(
        root: &str,
        path: &Path,
        coordinate: &str,
        candle: Candle,
        proof_id: &str,
        response_at: &str,
    ) {
        let proof = crate::candle_provenance::Proof {
            schema_version: 1,
            coordinate: coordinate.into(),
            source: "ls".into(),
            price_basis: "adjusted".into(),
            provider_proofs: vec![g3204_test_proof(response_at)],
            row_content_hashes: Vec::new(),
            krx_finality: None,
            migrated_from_proof_id: None,
            migration_plan_sha256: None,
        };
        let proof_path = crate::candle_provenance::path(root, proof_id);
        std::fs::create_dir_all(proof_path.parent().unwrap()).unwrap();
        std::fs::write(&proof_path, serde_json::to_vec(&proof).unwrap()).unwrap();
        let mut row = crate::candle_csv::Row {
            candle,
            source: "ls".into(),
            price_basis: "adjusted".into(),
            proof_id: proof_id.into(),
            row_hash: String::new(),
        };
        row.seal();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, row.encode()).unwrap();
    }

    /// 기존 스토어의 미정산 D 행은 실제 WAL Upsert 로 검출·적재·정산 덮어쓰기
    /// 뒤 재스캔 0건이 된다(100% 멱등). 저장은 `std::fs::write` 가 아니라
    /// `merge_write_for_symbol`(MergeMode::Upsert) 경로를 쓴다.
    #[tokio::test]
    async fn premature_daily_repair_enqueue_and_rescan_are_idempotent() {
        let root_dir = tmp_root("premature-daily-merge");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let sym = usym("AAPL", true);
        let date = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        let candle = |volume| Candle::new(bar_ts(2026, 12, 7), 348.84, 352.16, 345.33, 349.46, volume);
        merge_daily_with_proof(
            &root,
            &sym,
            candle(3_827_528.0),
            "2026-12-07T20:05:00-05:00",
        )
        .await;
        assert!(
            matches!(
                crate::us_ticker_identity::coords::detect_layout(&root),
                Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. })
            ),
            "첫 실제 쓰기는 by-id 저장소를 만든다"
        );
        assert_eq!(premature_daily_bar_dates(&root, &sym), vec![date]);
        // 은퇴 생애가 섞이지 않도록, 해석된 키가 있는 경로도 같은 날짜를 검출한다.
        let key = {
            let map = crate::us_ticker_identity::IdentityMapStore::new(
                &crate::us_ticker_identity::coords::identity_dir(&root),
            )
            .load()
            .unwrap();
            map.records()
                .iter()
                .find(|record| record.symbol == "AAPL")
                .expect("AAPL identity")
                .security_key()
                .as_str()
                .to_string()
        };
        let mut keyed = sym.clone();
        keyed.security_key = Some(key.clone());
        assert_eq!(premature_daily_bar_dates(&root, &keyed), vec![date]);

        let mut st = UsUpdateState::default();
        let now = et_epoch(
            NaiveDate::from_ymd_opt(2026, 12, 7)
                .unwrap()
                .and_hms_opt(20, 5, 0)
                .unwrap(),
        );
        assert_eq!(enqueue_premature_daily_repairs(&root, &mut st, std::slice::from_ref(&sym), now), 1);
        assert_eq!(st.daily_retries.len(), 1);
        assert_eq!(st.daily_retries[0].trading_date, "2026-12-07");
        assert_eq!(
            st.daily_retries[0].retry_at,
            retry_rfc3339(daily_storage_settled_at(date, "D"))
        );
        // 이미 활성 retry 가 있으면 중복 적재하지 않는다.
        assert_eq!(enqueue_premature_daily_repairs(&root, &mut st, std::slice::from_ref(&sym), now), 0);

        // 정산 시각(09:31 ET) 응답으로 실제 Upsert 덮어쓰기.
        merge_daily_with_proof(
            &root,
            &sym,
            candle(30_017_582.0),
            "2026-12-08T09:31:00-05:00",
        )
        .await;
        assert!(premature_daily_bar_dates(&root, &sym).is_empty());
        assert!(premature_daily_bar_dates(&root, &keyed).is_empty());
        let keyed_key = key.parse::<crate::us_ticker_identity::UsSecurityKey>().unwrap();
        let path = crate::us_ticker_identity::coords::by_id_csv_path(&root, "D", &keyed_key)
            .unwrap();
        let rows = crate::candle_csv::read(&path).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].candle.volume, 30_017_582.0);
        let proof: crate::candle_provenance::Proof = serde_json::from_slice(
            &std::fs::read(crate::candle_provenance::path(&root, &rows[0].proof_id)).unwrap(),
        )
        .unwrap();
        assert_eq!(proof.provider_proofs[0].response_at, "2026-12-08T09:31:00-05:00");
        let stored = read_candles(&root, "D", "AAPL");
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].volume, 30_017_582.0);
    }

    /// `ByIdV1` 에서 같은 티커의 은퇴 생애와 활성 생애가 함께 있어도, 미정산 검출은
    /// 은퇴 생애 행을 읽지 않고 활성 생애(오늘 범위로 해석한 키)의 날짜만 돌려준다.
    #[test]
    fn premature_daily_detection_reads_the_active_life() {
        use crate::us_ticker_identity::coords;
        use crate::us_ticker_identity::identity_map::{
            AttributionGrade, IdentityMap, IdentityRecord, ValidityBasis,
        };
        let root_dir = tmp_root("premature-by-id-lives");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        coords::initialize_by_id_layout(&root, "generation-1").unwrap();
        let mut old = IdentityRecord::new("AAPL", "NAS", None, None, None, 1).unwrap();
        old.valid_to = Some(NaiveDate::from_ymd_opt(2024, 12, 31).unwrap());
        old.validity_basis = ValidityBasis::RegistryOverride;
        old.grade = AttributionGrade::FinalProven;
        old.evidence_urls = vec!["https://example.test/old".into()];
        let mut active = IdentityRecord::new("AAPL", "NAS", None, None, None, 2).unwrap();
        active.valid_from = Some(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
        active.validity_basis = ValidityBasis::RegistryOverride;
        active.grade = AttributionGrade::FinalProven;
        active.evidence_urls = vec!["https://example.test/new".into()];
        let old_key = old.security_key().clone();
        let active_key = active.security_key().clone();
        let dir = coords::identity_dir(&root);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("identity-map.json"),
            serde_json::to_vec(&IdentityMap::test_map(vec![old, active])).unwrap(),
        )
        .unwrap();
        let old_path = coords::by_id_csv_path(&root, "D", &old_key).unwrap();
        let active_path = coords::by_id_csv_path(&root, "D", &active_key).unwrap();
        // 키 없는 호출은 오늘 하루 범위로 활성 생애를 고른다.
        let today = Utc::now()
            .with_timezone(&chrono_tz::America::New_York)
            .date_naive();
        let resolved = coords::resolve_us_coordinate(&root, "AAPL", None, today, today).unwrap();
        assert_eq!(resolved.security_key().as_str(), active_key.as_str());
        write_attributed_daily_row(
            &root,
            &old_path,
            &format!("candle-store/us/by-id/D/{}.csv", old_key.as_str()),
            Candle::new(bar_ts(2024, 6, 3), 10.0, 11.0, 9.0, 10.5, 100.0),
            &"c".repeat(64),
            "2024-06-03T20:05:00-04:00",
        );
        write_attributed_daily_row(
            &root,
            &active_path,
            &format!("candle-store/us/by-id/D/{}.csv", active_key.as_str()),
            Candle::new(bar_ts(2026, 12, 7), 348.84, 352.16, 345.33, 349.46, 3_827_528.0),
            &"d".repeat(64),
            "2026-12-07T20:05:00-05:00",
        );
        let sym = usym("AAPL", true);
        assert_eq!(
            premature_daily_bar_dates(&root, &sym),
            vec![NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()]
        );
        let mut keyed = sym.clone();
        keyed.security_key = Some(active_key.as_str().to_string());
        assert_eq!(
            premature_daily_bar_dates(&root, &keyed),
            vec![NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()]
        );
    }

    /// 총괄 결정(`82b672dc`): 추수감사절 09:30 ET 에 부분 거래량이 1회 저장돼도,
    /// 다음 영업일 정기 수집의 30일 재조회 Upsert 가 실제 CSV 를 정산값으로 덮는다.
    #[tokio::test]
    async fn holiday_unsettled_daily_bar_is_healed_by_30_day_upsert_on_next_trading_day() {
        let root_dir = tmp_root("holiday-daily-heal");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let sym = usym("AAPL", true);
        merge_daily_with_proof(
            &root,
            &sym,
            Candle::new(bar_ts(2026, 11, 25), 348.84, 352.16, 345.33, 349.46, 3_827_528.0),
            "2026-11-26T09:30:00-05:00",
        )
        .await;
        assert_eq!(read_candles(&root, "D", "AAPL")[0].volume, 3_827_528.0);

        // 2026-11-27(금) 16:00 ET 정기 수집: 30일 재조회 창이 11-25 를 덮는다.
        let (back, _) = catch_up_back_days(
            UPDATE_HOT_DAILY_BACK_DAYS,
            Some("20261125"),
            "20261127",
        );
        assert!(
            us_session::shift_yyyymmdd("20261127", -back).as_str() <= "20261125",
            "30일 재조회 창이 11-25 를 포함해야 한다: back={back}"
        );
        let now = et_epoch(
            NaiveDate::from_ymd_opt(2026, 11, 27)
                .unwrap()
                .and_hms_opt(16, 0, 0)
                .unwrap(),
        );
        let settled = daily_overseas_bar(bar_ts(2026, 11, 25), "20261125");
        let mut settled = settled;
        settled.volume = 30_017_582.0;
        let forming = daily_overseas_bar(bar_ts(2026, 11, 27), "20261127");
        let fetched = [settled, forming];
        let filtered = filter_update_store_bars(&fetched, "D", "2026-11-25", now);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].volume, 30_017_582.0);
        merge_daily_with_proof(
            &root,
            &sym,
            filtered[0],
            "2026-11-27T16:00:00-05:00",
        )
        .await;
        let stored = read_candles(&root, "D", "AAPL");
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].volume, 30_017_582.0);
        assert_eq!(stored[0].ts, bar_ts(2026, 11, 25));
        assert!(premature_daily_bar_dates(&root, &sym).is_empty());
    }

    /// 구간 한정 읽기는 파일 전체를 담지 않는다(경계 포함/제외 규약 확인).
    #[tokio::test]
    async fn range_read_is_inclusive_on_both_bounds() {
        let root_dir = tmp_root("range");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let base = 1_786_000_000i64;
        let bars: Vec<Candle> = (0..10)
            .map(|i| Candle::new(base + i * 60, 1.0, 1.0, 1.0, 1.0, 1.0))
            .collect();
        merge_write(&root, "1m", "AAPL", &bars).await.unwrap();
        let got = read_range(&root, "1m", "AAPL", Some(base + 120), Some(base + 300));
        assert_eq!(got.len(), 4);
        assert_eq!(got[0].ts, base + 120);
        assert_eq!(got[3].ts, base + 300);
        assert!(read_range(&root, "1m", "MISSING", None, None).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 커버리지는 **현지(ET) 날짜**로 고지한다.
    #[tokio::test]
    async fn coverage_reports_local_dates() {
        let root_dir = tmp_root("coverage");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let fresh = ls_fresh_bars(1);
        merge_write(&root, "1m", "AAPL", &to_store_candles(&fresh))
            .await
            .unwrap();
        let (from, to) = coverage(&root, "1m", "AAPL").expect("커버리지");
        assert_eq!(from, "20260806");
        assert_eq!(to, "20260807");
        assert!(coverage(&root, "1m", "NOPE").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 커버리지는 파일 앞 한 줄 + 꼬리 4KB 만 읽는다 — 꼬리 창보다 훨씬 큰 파일에서도
    /// 전수 읽기와 **같은 답**이 나와야 한다(1m 1년치는 14MB 라 전수 읽기는 금지다).
    #[tokio::test]
    async fn coverage_matches_a_full_scan_on_a_file_larger_than_the_tail_window() {
        let root_dir = tmp_root("coverage-big");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        // 09:30 ET 부터 1분씩 400봉 — 파일이 4KB 를 훌쩍 넘는다.
        let base = et_epoch(
            NaiveDate::from_ymd_opt(2026, 8, 7)
                .unwrap()
                .and_hms_opt(9, 30, 0)
                .unwrap(),
        );
        let bars: Vec<Candle> = (0..400)
            .map(|i| Candle::new(base + i * 60, 100.0, 101.0, 99.0, 100.5, 1234.0))
            .collect();
        merge_write(&root, "1m", "AAPL", &bars).await.unwrap();
        let path = store_file_path(&root, "1m", "AAPL");
        assert!(
            std::fs::metadata(&path).unwrap().len() > 4096,
            "꼬리 창보다 큰 파일이어야 이 테스트가 의미가 있다"
        );
        let all = read_candles(&root, "1m", "AAPL");
        let (from, to) = coverage(&root, "1m", "AAPL").expect("커버리지");
        assert_eq!(
            from,
            us_session::local_yyyymmdd_hhmmss_from_epoch(all[0].ts).0
        );
        assert_eq!(
            to,
            us_session::local_yyyymmdd_hhmmss_from_epoch(all[all.len() - 1].ts).0
        );
        // 구간 읽기는 상한을 넘는 순간 멈춘다 — 결과는 전수 필터와 같아야 한다.
        let mid_from = base + 100 * 60;
        let mid_to = base + 150 * 60;
        let ranged = read_range(&root, "1m", "AAPL", Some(mid_from), Some(mid_to));
        let expected: Vec<i64> = all
            .iter()
            .map(|c| c.ts)
            .filter(|t| *t >= mid_from && *t <= mid_to)
            .collect();
        assert_eq!(ranged.iter().map(|c| c.ts).collect::<Vec<_>>(), expected);
        assert_eq!(ranged.len(), 51);
        let _ = std::fs::remove_dir_all(&root);
    }

    // ---- 요구 4: 스토어 빈 상태 폴백 ---------------------------------------

    /// **스토어가 비면 읽기 경로가 0행을 받고 종전 LS 경로로 떨어진다.**
    ///
    /// 단계적 배포의 핵심이라 여기가 어긋나면(예: 빈 파일에서 쓰레기 행이 나오거나
    /// 패닉이 나면) 적재기를 켜기 전에 화면이 깨진다. 없는 디렉터리·빈 파일·구간
    /// 밖 요청 세 경우를 모두 0행으로 못박는다.
    #[tokio::test]
    async fn empty_store_yields_zero_rows_so_the_reader_falls_back_to_ls() {
        let root_dir = tmp_root("empty");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        // (1) `us/` 디렉터리 자체가 없다 — 배포 직후 상태.
        for tf in ["1m", "3m", "D", "W", "M", "Y"] {
            assert!(
                read_for_timeframe(&root, "AAPL", tf, None, None).is_empty(),
                "{tf}"
            );
        }
        assert!(coverage(&root, "1m", "AAPL").is_none());
        // (2) 파일은 있는데 0바이트다(중단된 쓰기의 흔적).
        let path = us_store_dir(&root).join("1m").join("AAPL.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        assert!(read_for_timeframe(&root, "AAPL", "1m", None, None).is_empty());
        // (3) 행은 있는데 요청 구간 밖이다 — 커버리지보다 이른 구간을 물으면
        //     0행이라 그 요청도 LS 로 떨어진다.
        let bars = to_store_candles(&ls_fresh_bars(1));
        merge_write(&root, "1m", "AAPL", &bars).await.unwrap();
        let oldest = bars[0].ts;
        assert!(
            read_for_timeframe(&root, "AAPL", "1m", None, Some(oldest - 1)).is_empty(),
            "커버리지 이전 구간은 0행"
        );
        assert!(!read_for_timeframe(&root, "AAPL", "1m", Some(oldest), None).is_empty());
        // (4) 깨진 행(6컬럼 아님)은 조용히 버려지고 남은 행만 나온다.
        std::fs::write(&path, "not,a,row\n1,2,3,4,5\n").unwrap();
        assert!(read_for_timeframe(&root, "AAPL", "1m", None, None).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **부분만 채워진 스토어는 스토어 레그로 쓰지 않는다.**
    ///
    /// 딥닝이 2일치만 시드한 종목에 5일치를 물으면, 스토어만 내줄 경우 화면이
    /// 5일 → 2일로 조용히 짧아진다. 그건 종전 대비 회귀다. 반대로 신규 상장주가
    /// 영원히 LS 만 타지 않도록, 백필 체크포인트가 완료로 찍힌 키는 "그게 LS 에도
    /// 있는 전부"로 인정한다.
    #[tokio::test]
    async fn partial_store_is_not_used_as_the_history_leg() {
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("coverage-gate");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let bars = to_store_candles(&ls_fresh_bars(1)); // 20260806~20260807
        merge_write(&root, "1m", "AAPL", &bars).await.unwrap();
        // 하한이 커버리지 안이면 스토어를 쓴다.
        assert!(covers_since(&root, "1m", "AAPL", "20260807"));
        assert!(covers_since(&root, "1m", "AAPL", "20260806"));
        // 하한이 커버리지보다 이르면 **부분**이라 쓰지 않는다.
        assert!(!covers_since(&root, "1m", "AAPL", "20260801"));
        // 백필이 그 키를 완료로 찍었으면 "LS 에도 그게 전부"라 인정한다.
        let mut p = load_progress(&root);
        let key = "us:AAPL:1m".to_string();
        p.completed.insert(key.clone());
        append_completion_event(&root, &CompletionJournalEvent::Upsert { key, record: None })
            .unwrap();
        save_progress(&root, &p);
        assert!(covers_since(&root, "1m", "AAPL", "20200101"));
        // 파일이 없는 종목/주기는 언제나 거짓(→ 종전 LS 경로).
        assert!(!covers_since(&root, "1m", "NOPE", "20260807"));
        assert!(!covers_since(&root, "D", "AAPL", "20260807"));
        // 타임프레임 판은 read_for_timeframe 과 같은 라우팅을 탄다 — 3m 이 따로
        // 저장돼 있지 않으면 1m base 의 커버리지를 본다.
        assert!(timeframe_covers_since(&root, "AAPL", "3m", "20260807"));
        assert!(!timeframe_covers_since(&root, "AAPL", "D", "20260807"));
        // 진행 파일은 이 테스트 안에서만 쓰이므로 프로세스 캐시를 비워 둔다.
        *PROGRESS.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 증분 적재는 **진행 중 거래일 봉을 저장하지 않는다.** ET 20:05 시점엔 이미
    /// 다음 거래일 주간거래가 5분 진행 중이라, 그대로 담으면 스토어에 미확정 봉이
    /// 섞인다. 판정 기준은 봉마다 실려 있는 `trading_date`(시작 순간 기준)다.
    // ---- 집계 격자 (UTC-epoch 앵커 vs ET 자정 앵커) ------------------------

    /// **120·240분봉은 1m 집계로 만들면 안 된다.**
    ///
    /// `aggregate_minute_bars` 는 UTC epoch 자정 앵커인데 LS 네이티브 봉은 ET 자정
    /// 앵커를 전제한다. ET 오프셋 EDT −240분 / EST −300분의 최대공약수가 60 이라
    /// `60 % ncnt != 0` 이면 EST 구간에서 두 격자가 60분 어긋나고, ts 키 병합
    /// (`merge_minute_by_ts`)을 양쪽이 다 통과해 같은 구간이 두 봉으로 남는다.
    #[test]
    fn minute_aggregation_grid_guard_blocks_120m_and_240m() {
        for ok in [1u32, 2, 3, 4, 5, 6, 10, 12, 15, 20, 30, 60] {
            assert!(minute_aggregation_grid_exact(ok), "{ok}m 은 격자가 맞는다");
            assert_eq!(240 % ok, 0, "EDT(-240분) 정합");
            assert_eq!(300 % ok, 0, "EST(-300분) 정합");
        }
        for bad in [7u32, 45, 90, 120, 240] {
            assert!(!minute_aggregation_grid_exact(bad), "{bad}m 은 어긋난다");
            assert!(
                240 % bad != 0 || 300 % bad != 0,
                "{bad}m 실제로 어긋나야 한다"
            );
        }
        assert!(!minute_aggregation_grid_exact(0));
    }

    /// 격자가 어긋나는 주기는 **스토어를 아예 쓰지 않는다** — 읽기도, 커버리지
    /// 판정도 같은 결론이어야 `covered` 가 참이 되는 경로가 열리지 않는다.
    #[tokio::test]
    async fn misaligned_timeframes_never_take_the_store_leg() {
        let root_dir = tmp_root("grid");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        // 1m 을 하루치 채운다(라벨은 무관 — 라우팅만 본다).
        let base: Vec<Candle> = (0..60)
            .map(|i| {
                let ts = us_session::local_yyyymmdd_hhmmss_to_epoch("20260807", "093000") + i * 60;
                Candle::new(ts, 100.0, 101.0, 99.0, 100.5, 10.0)
            })
            .collect();
        merge_write(&root, "1m", "AAPL", &base).await.unwrap();
        // 격자가 맞는 주기는 집계로 나온다.
        assert!(!read_for_timeframe(&root, "AAPL", "15m", None, None).is_empty());
        assert_eq!(backing_period(&root, "AAPL", "15m").as_deref(), Some("1m"));
        assert!(timeframe_covers_since(&root, "AAPL", "15m", "20260807"));
        // 어긋나는 주기는 빈 벡터 + 커버리지 거짓 + 백킹 파일 없음.
        for bad in ["120m", "240m"] {
            assert!(
                read_for_timeframe(&root, "AAPL", bad, None, None).is_empty(),
                "{bad} 이 1m 집계로 나왔다"
            );
            assert!(backing_period(&root, "AAPL", bad).is_none(), "{bad}");
            assert!(
                !timeframe_covers_since(&root, "AAPL", bad, "20260807"),
                "{bad}"
            );
            assert!(timeframe_coverage(&root, "AAPL", bad).is_none(), "{bad}");
        }
        // 집계 경로의 커버리지는 **실제로 읽는 파일**(1m)을 봐야 한다 — 종전에는
        // `coverage(.., "15m", ..)` 을 물어 항상 None 이었고, 스토어를 쓰고도
        // 응답의 store_coverage 가 null 로 나갔다.
        assert!(timeframe_coverage(&root, "AAPL", "15m").is_some());
        let _ = std::fs::remove_dir_all(&root);
    }

    // ---- 딥닝 판정 (P5) ----------------------------------------------------

    fn deepen_fetch(dates: &[&str], genuine_empty: bool, truncated: bool) -> OverseasChartFetch {
        OverseasChartFetch {
            tr: "g3203".to_string(),
            gubun: String::new(),
            candles: dates
                .iter()
                .map(|d| OverseasCandle {
                    ts: 1,
                    local_date: (*d).to_string(),
                    local_time: "093000".to_string(),
                    trading_date: String::new(),
                    session: None,
                    open: 1.0,
                    high: 1.0,
                    low: 1.0,
                    close: 1.0,
                    volume: 1.0,
                    amount: 0.0,
                })
                .collect(),
            pages: 1,
            truncated,
            genuine_empty,
            ..Default::default()
        }
    }

    /// **빈 응답은 "LS 가 edate 를 무시했다"가 아니다.**
    ///
    /// 종전 구현은 `candles.iter().any(...)` 하나로 판정했고 빈 이터레이터의
    /// `any()` 는 언제나 거짓이라, 상장 이력이 짧은 종목(예: 워치리스트의 SPCX)이
    /// 히스토리 끝에 닿는 밤에 **유니버스 전체 1m 딥닝이 영구 정지**했다.
    #[test]
    fn empty_deepen_response_is_history_bottom_not_broker_misbehaviour() {
        // LS 가 자료 없음(IGW40011)으로 답한 정상 종료.
        assert_eq!(
            classify_deepen_response(&deepen_fetch(&[], true, false), "20260720"),
            DeepenVerdict::Empty { genuine: true }
        );
        // 0행(자료 없음 코드 없이)도 바닥이다.
        assert_eq!(
            classify_deepen_response(&deepen_fetch(&[], false, false), "20260720"),
            DeepenVerdict::Empty { genuine: false }
        );
        // 호출 hard cap/벽시계가 첫 정상 페이지 전에 끊은 공백은 바닥이 아니다.
        assert!(
            require_walk_progress(deepen_fetch(&[], false, true), "ls g3203 AAPL/1m").is_err(),
            "truncated+0봉을 통과시키면 딥닝이 영구 Bottomed로 오인한다"
        );
        // 정상 NoData와 일부라도 받은 truncated 결과는 각각 바닥/부분 진전으로 유효하다.
        assert!(require_walk_progress(deepen_fetch(&[], true, false), "no-data").is_ok());
        assert!(require_walk_progress(deepen_fetch(&["20260718"], false, true), "partial").is_ok());
        // 상한보다 이른 봉이 오면 존중된 것이다.
        assert_eq!(
            classify_deepen_response(
                &deepen_fetch(&["20260715", "20260718"], false, false),
                "20260720"
            ),
            DeepenVerdict::Honored
        );
        // 봉은 왔는데 전부 상한보다 늦다 — 이때만 상한 무시 후보다.
        assert_eq!(
            classify_deepen_response(
                &deepen_fetch(&["20260805", "20260807"], false, false),
                "20260720"
            ),
            DeepenVerdict::EdateIgnored {
                rows: 2,
                min_local: "20260805".to_string(),
            }
        );
    }

    /// 킬 스위치는 **서로 다른 종목 2개 이상**에서 재현됐을 때만 선다.
    /// 한 종목의 특이 응답과 TR 의 성질을 구분할 수 없기 때문이다.
    #[test]
    fn edate_probe_latches_only_after_two_distinct_symbols() {
        let mut observed: BTreeMap<String, String> = BTreeMap::new();
        observed.insert("SPCX:1m".into(), "근거".into());
        assert!(
            !should_latch_edate_ignored(&observed),
            "한 종목으로는 안 선다"
        );
        // 같은 종목의 다른 주기는 여전히 1종목이다.
        observed.insert("SPCX:3m".into(), "근거".into());
        assert!(!should_latch_edate_ignored(&observed));
        observed.insert("AAPL:1m".into(), "근거".into());
        assert!(should_latch_edate_ignored(&observed), "두 종목이면 선다");
    }

    // ---- 백필 절단 회계 ----------------------------------------------------

    /// 남은 예산이 이 키의 **실측 기대치**보다 적으면 시작하지 않는다.
    #[test]
    fn backfill_defers_a_key_when_the_budget_cannot_cover_its_expected_pages() {
        // 남은 10 = 기대 10 → 시작한다.
        assert!(!should_defer_backfill_key(10, 1200, 10));
        // 남은 4 < 기대 10, 이번 런에서 이미 콜을 썼다 → 미룬다.
        assert!(should_defer_backfill_key(4, 1200, 10));
        // 예산 자체가 기대치보다 작다(수동 max_calls=4) → 미루면 영원히 안 도니
        // 시작하되, 아래 규약대로 완료로 찍지 않는다.
        assert!(!should_defer_backfill_key(4, 4, 10));
    }

    // ---- 응답이 결정하는 종료 (2026-08-09 실측 고정) -------------------------

    /// **LS 가 끝을 알리면 그것이 완료다** — 페이지 수도, 우리가 고른 숫자도 아니다.
    ///
    /// 다섯 신호 전부가 `SourceExhausted`(= 완료)로 접힌다. 미장에서는 이것이
    /// 정상적인 완료 형태다: LS 해외 보관 바닥이 2011-01-03 이라 1985 하한에는
    /// 구조적으로 닿지 않는다(IBM 은 1911년 상장인데도 연봉 첫 봉이 20111230).
    ///
    /// 되돌리기 검증: `classify_backfill_stop` 에서 `end_signal` 분기를 지우면 전부
    /// `BudgetClamped`(미완)로 떨어져 실패한다.
    #[test]
    fn a_response_end_signal_completes_the_key_regardless_of_page_count() {
        for signal in [
            EndSignal::TrContN,
            EndSignal::CursorSentinel,
            EndSignal::CursorEmpty,
            EndSignal::CursorStalled,
            EndSignal::NoData,
        ] {
            let stop = classify_backfill_stop(
                "D",
                Some(signal),
                false,
                8, // 실측 AAPL D 페이지 수
                CHART_RUNAWAY_PAGE_CAP,
                DAILY_FLOOR_DATE,
                "20110103", // LS 해외 일봉 바닥
            );
            assert_eq!(stop.kind, StopKind::SourceExhausted, "{signal:?}");
            assert!(stop.complete(), "{signal:?} 는 완료여야 한다");
            assert_eq!(stop.signal, Some(signal), "근거를 남겨야 한다");
            assert_eq!(stop.oldest, "20110103", "얼마나 깊은지를 남겨야 한다");
            assert_eq!(
                stop.floor, DAILY_FLOOR_DATE,
                "무엇을 요청했는지도 근거다 — 1985 로 물었는데 2011 이 바닥이었다"
            );
            assert!(
                stop.resume_edate.is_empty(),
                "완료 키에 재개 커서를 남기면 다음 런이 다시 판다"
            );
        }
    }

    /// **하한 도달과 소스 고갈은 다른 사건이다.** 갈림길은 "하한을 내리면 더 팔
    /// 여지가 있는가" — 하한에 봉이 걸쳐 있으면 우리 하한이 구속한 것이고,
    /// 하한보다 한참 늦은 데서 끝났으면 LS 가 끝난 것이다.
    ///
    /// 되돌리기 검증: 하한 분기를 지우면 두 `FloorReached` 단언이 `SourceExhausted`
    /// 로 떨어져 실패한다.
    #[test]
    fn floor_reached_is_recorded_apart_from_source_exhausted() {
        // 하한에 봉이 걸쳐 있다 → 하한이 구속했다.
        let bound = classify_backfill_stop(
            "D",
            Some(EndSignal::CursorEmpty),
            false,
            21,
            CHART_RUNAWAY_PAGE_CAP,
            DAILY_FLOOR_DATE,
            "19850101",
        );
        assert_eq!(bound.kind, StopKind::FloorReached);
        assert_eq!(bound.floor, DAILY_FLOOR_DATE, "어느 하한이었는지 남긴다");
        assert!(bound.complete());

        // 국장 005930 첫 연봉은 19851226 — 1985-01-01 하한보다 **늦다**. 우리 하한은
        // 구속하지 않았고 LS 가 끝난 것이므로 이것은 소스 고갈이다. 그 구분이 곧
        // "우리가 하한을 내리면 더 나오는가"의 답이다.
        let exhausted = classify_backfill_stop(
            "D",
            Some(EndSignal::CursorEmpty),
            false,
            21,
            CHART_RUNAWAY_PAGE_CAP,
            DAILY_FLOOR_DATE,
            "19851226",
        );
        assert_eq!(exhausted.kind, StopKind::SourceExhausted);
        assert!(exhausted.complete());

        // LS 응답이 없어도 하한 이전 봉이 실제로 오면 하한 도달이다(분봉 유계 모드).
        let by_rows = classify_backfill_stop(
            "1m",
            None,
            true,
            120,
            CHART_RUNAWAY_PAGE_CAP,
            MINUTE_FLOOR_DATE,
            "20061229",
        );
        assert_eq!(by_rows.kind, StopKind::FloorReached);
        assert_eq!(by_rows.floor, MINUTE_FLOOR_DATE);
        assert!(by_rows.complete());
    }

    /// **예산 소진 = 재개.** 절대 완료로 찍지 않고, 다음 런이 이어받을 지점을 남긴다.
    ///
    /// 되돌리기 검증: `resume_edate` 를 비우면 `resume` 단언이 실패하고,
    /// `BudgetClamped` 를 `complete()` 에 넣으면 `!complete` 단언이 실패한다.
    #[test]
    fn budget_clamp_never_completes_and_hands_a_resume_cursor_to_the_next_run() {
        let stop = classify_backfill_stop(
            "D",
            None,
            false,
            396, // 예산이 396p 에서 끊었다
            CHART_RUNAWAY_PAGE_CAP,
            DAILY_FLOOR_DATE,
            "20180412",
        );
        assert_eq!(stop.kind, StopKind::BudgetClamped);
        assert!(!stop.complete(), "예산이 끊은 레그는 완료가 아니다");
        assert_eq!(
            stop.resume_edate, "20180411",
            "가장 오래된 봉 하루 앞부터 이어받는다(겹침 없이 연속)"
        );
        assert_eq!(stop.pages, 396);
    }

    /// 폭주 방어선은 **완료가 아니라 경보**다 — 걸렸다는 것은 응답 규약이 또
    /// 바뀌었다는 뜻이고, 그래도 재개 커서는 남긴다.
    ///
    /// 되돌리기 검증: `pages >= page_cap` 분기를 지우면 `BudgetClamped` 로 떨어져
    /// 실패한다(경보가 조용히 사라진다).
    #[test]
    fn runaway_cap_is_an_alarm_not_a_completion() {
        let stop = classify_backfill_stop(
            "D",
            None,
            false,
            CHART_RUNAWAY_PAGE_CAP,
            CHART_RUNAWAY_PAGE_CAP,
            DAILY_FLOOR_DATE,
            "19900102",
        );
        assert_eq!(stop.kind, StopKind::RunawayCap);
        assert!(!stop.complete());
        assert_eq!(stop.resume_edate, "19900101");
    }

    /// **HTTP 500 재시도 소진은 끝이 아니다.**
    ///
    /// 실측(2026-08-09): 사용자 보고의 t8452 `[20250106,20250110]` HTTP 500 을 부하
    /// 없는 시각에 2회 재요청하면 둘 다 HTTP 200 + rsp_cd=00000 + 0행이다. 그 500 은
    /// 구간의 성질이 아니라 계정 전역 게이트의 동시 경합이었다. 그리고 자료가 없는
    /// 구간은 500 이 아니라 **200 + 0행**으로 오므로(1930~1940 g3204 등), "과거이고
    /// N회 연속이면 끝"이라는 규칙은 존재하지 않는 케이스를 위해 진짜 장애를 완료로
    /// 바꿔 놓는 위험만 남는다 — 그래서 채택하지 않는다.
    ///
    /// 되돌리기 검증: `TransientExhausted` 를 `StopReason::complete()` 의
    /// `matches!` 에 추가하면 이 테스트가 실패한다.
    #[test]
    fn transient_http_failure_is_never_promoted_to_an_end() {
        let stop = StopReason {
            kind: StopKind::TransientExhausted,
            pages: 3,
            signal: None,
            oldest: String::new(),
            floor: String::new(),
            resume_edate: "20180411".into(),
            retries: 8,
            note: "8회 재시도 소진".into(),
        };
        assert!(
            !stop.complete(),
            "일시 장애를 완료로 찍으면 스토어가 얕게 굳는다"
        );
        // 완료로 인정되는 것은 두 가지뿐이다.
        for kind in [
            StopKind::BudgetClamped,
            StopKind::RunawayCap,
            StopKind::TransientExhausted,
            StopKind::Legacy,
        ] {
            let s = StopReason {
                kind,
                ..stop.clone()
            };
            assert!(!s.complete(), "{kind:?} 는 완료가 아니다");
        }
        for kind in [StopKind::SourceExhausted, StopKind::FloorReached] {
            let s = StopReason {
                kind,
                ..stop.clone()
            };
            assert!(s.complete(), "{kind:?} 는 완료다");
        }
    }

    /// **두 하한은 값도 근거도 다르다. 섞으면 안 된다.**
    ///
    /// - 일봉 1985-01-01: 사용자가 정한 바닥(국장 `candle_store::FLOOR_DATE` 와 동일).
    /// - 분봉 2007-01-01: `us_session::is_daylight_time` 이 2007년 이후 DST 규칙만
    ///   구현하는 **환산 정확성의 물리적 한계**. 그 이전 구간 분봉을 저장하면 최대
    ///   1시간 어긋난 ts 를 진짜처럼 적재하게 된다.
    ///
    /// 되돌리기 검증: `backfill_floor` 가 분봉에도 `DAILY_FLOOR_DATE` 를 돌려주게
    /// 하면 분봉 단언이 실패한다.
    #[test]
    fn minute_floor_is_2007_and_daily_floor_is_1985_for_different_reasons() {
        // 일·년봉만 1985 다. 주·월봉은 LS 가 그 조합을 HTTP 500 으로 거부해
        // 별도 하한(2000)을 쓴다 — 근거는 `backfill_floor` 문서의 실측 대조표.
        for p in ["D", "Y"] {
            assert_eq!(backfill_floor(p), "19850101", "{p} 는 사용자가 정한 바닥");
        }
        for p in ["W", "M"] {
            assert_eq!(
                backfill_floor(p),
                "20000101",
                "{p} 는 보수 하한(상수 문서 참조)"
            );
        }
        for p in ["1m", "3m", "15m", "60m"] {
            assert_eq!(backfill_floor(p), "20070101", "{p} 는 DST 환산 한계");
        }
        // 국장 하한과 같은 값이어야 한다(사용자 지시). `candle_store::FLOOR_DATE`
        // 는 비공개 상수라 값으로 못 박는다 — 그쪽을 바꾸면 이 단언이 먼저 깨진다.
        assert_eq!(DAILY_FLOOR_DATE, "19850101");
        // 분봉 하한은 DST 규칙이 유효해지는 첫 해다 — 그 전날은 구현되지 않은 규칙
        // 구간이라, 하한을 내리려면 `is_daylight_time` 부터 고쳐야 한다.
        assert!(MINUTE_FLOOR_DATE > DAILY_FLOOR_DATE);
    }

    #[test]
    fn minute_depth_is_bounded_by_the_floor_not_by_a_day_count() {
        assert_eq!(backfill_floor("1m"), MINUTE_FLOOR_DATE);
        assert_eq!(backfill_floor("5m"), MINUTE_FLOOR_DATE);
    }

    /// 예산 계획은 **상수가 아니라 실측 p90** 이 세운다. 표본이 없을 때만 시드값이다.
    ///
    /// 되돌리기 검증: `expected_pages` 가 `page_cost_p90` 을 무시하고 시드값만
    /// 돌려주면 p90 단언이 실패한다.
    #[test]
    fn expected_pages_comes_from_measured_samples_before_seeds() {
        let mut p = UsProgress::default();
        // 표본이 없으면 실측 유도 시드값(D 8p, W 2p, M/Y 1p 에서 여유를 둔 값).
        assert_eq!(expected_pages(&p, "D"), 10);
        assert_eq!(expected_pages(&p, "W"), 3);
        assert_eq!(expected_pages(&p, "M"), 1);
        assert_eq!(expected_pages(&p, "Y"), 1);
        assert_eq!(expected_pages(&p, "1m"), 250);
        // 실측이 쌓이면 그 값이 이긴다.
        for pages in [8, 8, 9, 8, 8, 8, 8, 8, 8, 12] {
            p.observe_page_cost("D", pages);
        }
        assert_eq!(
            expected_pages(&p, "D"),
            9,
            "표본 10개의 p90 = 9번째 = 9. 이상치 12(p100)는 예산 계획을 지배하지 않는다 \
             — 시작을 미루는 판정이라 과대추정하면 아무것도 안 돈다"
        );
        assert_eq!(p.page_cost_samples["D"].len(), 10);
        // 표본은 유계다 — 한 번의 이상치가 영구히 예산을 왜곡하지 않는다.
        for _ in 0..PAGE_COST_SAMPLES {
            p.observe_page_cost("D", 8);
        }
        assert_eq!(p.page_cost_samples["D"].len(), PAGE_COST_SAMPLES);
        assert_eq!(expected_pages(&p, "D"), 8, "이상치가 표본에서 밀려났다");
    }

    /// 관측된 **소스 바닥**은 더 깊은 쪽으로만 움직인다 — LS 보관이 늘면 여기가
    /// 먼저 바뀌고, 그때부터 저절로 더 판다.
    #[test]
    fn source_bottom_only_deepens() {
        let mut p = UsProgress::default();
        p.observe_source_bottom("D", "20110103");
        p.observe_source_bottom("D", "20200101"); // 더 얕은 관측은 무시
        assert_eq!(p.source_bottom["D"], "20110103");
        p.observe_source_bottom("D", "19980102"); // 보관이 늘었다
        assert_eq!(p.source_bottom["D"], "19980102");
        p.observe_source_bottom("D", ""); // 빈 값은 무시
        assert_eq!(p.source_bottom["D"], "19980102");
    }

    /// **구 체크포인트를 읽어도 `completed` 가 날아가지 않는다.**
    ///
    /// `truncated` 의 값이 문장(String)이던 파일이 실제로 디스크에 있다(43건).
    /// 어댑터가 없으면 `serde_json::from_str` 이 통째로 실패하고
    /// `load_progress_json` 이 `Default` 를 돌려줘 완료 키까지 조용히 사라진다.
    ///
    /// 되돌리기 검증: `#[serde(deserialize_with = "de_stop_reasons")]` 를 떼면
    /// 이 역직렬화가 Err 가 되어 실패한다.
    #[test]
    fn legacy_string_truncated_entries_migrate_without_wiping_completed() {
        // 실제 `data/candle-store/equity/_us_progress.json` 의 필드 구성
        // 그대로다(2026-08-09 런의 결과물). 기본 스칼라 필드는 `#[serde(default)]`
        // 가 없으므로 하나라도 빠지면 파일 전체가 Default 로 떨어진다 —
        // 픽스처를 실제 파일에 맞춰 두어야 이 테스트가 진짜 회귀를 잡는다.
        let legacy = r#"{
            "running": false, "mode": "backfill", "total": 100, "done": 57,
            "errors": 0, "current": "", "periods": ["D","W","M","Y"], "symbols": 25,
            "budget_left": 18194, "budget_max": 20000,
            "started_at": "2026-08-09T13:39:32Z", "updated_at": "2026-08-09T14:12:54Z",
            "finished_at": "2026-08-09T14:12:56Z",
            "completed": ["us:AAPL:M", "us:AAPL:Y"],
            "truncated": {
                "us:AAPL:D": "페이지 상한 40p 에 걸려 20070101 하한에 못 닿았다",
                "us:AAPL:W": "페이지 상한 40p 에 걸려 20070101 하한에 못 닿았다"
            },
            "minute_oldest": {}, "deepen_bottomed": {}, "deepen_partial_day": [],
            "deepen_edate_ignored": {}, "deepen_past_edate_supported": null,
            "deepen_note": ""
        }"#;
        let p: UsProgress = serde_json::from_str(legacy).expect("구 파일을 읽어야 한다");
        assert_eq!(p.completed.len(), 2, "완료 키가 살아남아야 한다");
        assert_eq!(p.truncated.len(), 2);
        let d = &p.truncated["us:AAPL:D"];
        assert_eq!(d.kind, StopKind::Legacy);
        assert!(!d.complete(), "구 절단 키는 다시 받는다");
        assert!(d.note.contains("40p"), "원래 문장을 근거로 보존한다");
        // 새 구조화 값도 같은 맵에서 읽힌다(구/신 혼재 파일 — 첫 마이그레이션 런이
        // 끝나기 전에 프로세스가 죽으면 실제로 이 모양이 된다).
        let mut mixed: serde_json::Value = serde_json::from_str(legacy).unwrap();
        mixed["truncated"] = serde_json::json!({
            "us:X:D": { "kind": "budget_clamped", "pages": 396, "resume_edate": "20180411" },
            "us:Y:D": "옛 문장"
        });
        let q: UsProgress = serde_json::from_value(mixed).unwrap();
        assert_eq!(q.truncated["us:X:D"].kind, StopKind::BudgetClamped);
        assert_eq!(q.truncated["us:X:D"].resume_edate, "20180411");
        assert_eq!(q.truncated["us:Y:D"].kind, StopKind::Legacy);
    }

    #[test]
    fn m2_completion_status_without_owner_preserves_legacy_without_migration() {
        let root_dir = tmp_root("m2-status-readonly");
        let root = root_dir.as_str().to_owned();
        let mut legacy = serde_json::to_value(UsProgress::default()).unwrap();
        legacy["completed"] = serde_json::json!(["us:AAPL:D"]);
        let raw = serde_json::to_vec(&legacy).unwrap();
        std::fs::create_dir_all(store_dir(&root)).unwrap();
        std::fs::write(progress_path(&root), &raw).unwrap();
        let result = load_progress(&root);
        assert!(result.completed.contains("us:AAPL:D"));
        assert_eq!(std::fs::read(progress_path(&root)).unwrap(), raw);
        assert!(!completion_snapshot_path(&root).exists());
        assert!(!completion_snapshot_backup_path(&root).exists());
        assert!(!completion_journal_path(&root).exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn transient_parser_contention_does_not_cache_skipped_completion_migration() {
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("completion-migration-parse-busy");
        let root = root_dir.as_str().to_owned();
        let owner = crate::series_ledger_store::test_owner(&root);
        *PROGRESS.lock().unwrap() = None;
        let parse = owner.parse.lock().unwrap();
        let _ = current_progress(&root);
        assert!(!completion_snapshot_path(&root).exists());
        drop(parse);
        let _ = current_progress(&root);
        assert!(completion_snapshot_path(&root).exists());
        assert!(completion_snapshot_backup_path(&root).exists());
        assert!(completion_journal_path(&root).exists());
        assert!(progress_path(&root).exists());
        *PROGRESS.lock().unwrap() = None;
        drop(owner);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn full_legacy_completion_ledger_migrates_losslessly_to_snapshot_and_journal() {
        let _progress_serial = progress_test_guard();
        let root_dir = tmp_root("completion-ledger-migration");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        *PROGRESS.lock().unwrap() = None;
        let record = CompletionRecord {
            at: "2026-08-15T03:00:00Z".into(),
            stop: StopReason {
                kind: StopKind::SourceExhausted,
                pages: 8,
                signal: Some(EndSignal::NoData),
                oldest: "20110103".into(),
                floor: String::new(),
                resume_edate: String::new(),
                retries: 0,
                note: "LS source bottom".into(),
            },
            oldest: "20110103".into(),
            rows: 3922,
        };
        let mut legacy = serde_json::to_value(UsProgress {
            mode: "backfill".into(),
            total: 2,
            done: 2,
            finished_at: Some("2026-08-15T03:00:46Z".into()),
            ..Default::default()
        })
        .unwrap();
        legacy["completed"] = serde_json::json!(["us:AAPL:D", "us:AAPL:W"]);
        legacy["completions"] = serde_json::json!({
            "us:AAPL:D": record,
            "us:AAPL:W": {
                "at": "2026-08-15T03:00:01Z",
                "stop": {"kind":"source_exhausted","pages":2,"signal":"no_data","oldest":"20110103"},
                "oldest": "20110103",
                "rows": 821
            }
        });
        std::fs::create_dir_all(store_dir(&root)).unwrap();
        std::fs::write(progress_path(&root), serde_json::to_vec(&legacy).unwrap()).unwrap();

        let mut migrated = load_progress(&root);
        assert_eq!(migrated.completed.len(), 2);
        assert_eq!(migrated.completions.len(), 2);
        assert_eq!(migrated.completions["us:AAPL:D"].rows, 3922);
        assert!(completion_snapshot_path(&root).exists());
        assert!(completion_snapshot_backup_path(&root).exists());
        assert!(completion_journal_path(&root).exists());
        let compact: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(progress_path(&root)).unwrap()).unwrap();
        assert!(compact.get("completed").is_none());
        assert!(compact.get("completions").is_none());
        assert!(
            std::fs::metadata(progress_path(&root)).unwrap().len() < 4096,
            "실행 상태 파일은 완료 원장 크기와 무관해야 한다"
        );

        // 새 완료는 snapshot 전량 재작성 없이 append journal 한 줄로 살아남는다.
        let new_key = "us:MSFT:1m".to_string();
        migrated.completed.insert(new_key.clone());
        append_completion_event(
            &root,
            &CompletionJournalEvent::Upsert {
                key: new_key.clone(),
                record: None,
            },
        )
        .unwrap();
        save_progress(&root, &migrated);
        assert!(
            std::fs::metadata(completion_journal_path(&root))
                .unwrap()
                .len()
                > 0
        );
        *PROGRESS.lock().unwrap() = None;
        let reloaded = load_progress(&root);
        assert!(reloaded.completed.contains(&new_key));
        assert_eq!(reloaded.completed.len(), 3);

        // append 도중 죽은 꼬리는 다음 이벤트 전에 잘라 JSONL 전체를 복구한다.
        use std::io::Write;
        std::fs::OpenOptions::new()
            .append(true)
            .open(completion_journal_path(&root))
            .unwrap()
            .write_all(br#"{"op":"#)
            .unwrap();
        append_completion_event(
            &root,
            &CompletionJournalEvent::Upsert {
                key: "us:NVDA:1m".into(),
                record: None,
            },
        )
        .unwrap();
        *PROGRESS.lock().unwrap() = None;
        let repaired = load_progress(&root);
        assert!(repaired.completed.contains("us:NVDA:1m"));

        *PROGRESS.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 완료 기록은 **집합이 아니라 근거**여야 한다 — `covers_since` 가 완료 키
    /// 하나에 기대어 "LS 에도 이게 전부다"를 보증하기 때문이다.
    #[test]
    fn completion_record_round_trips_its_evidence() {
        let rec = CompletionRecord {
            at: "2026-08-09T14:12:56Z".into(),
            stop: classify_backfill_stop(
                "D",
                Some(EndSignal::TrContN),
                false,
                8,
                CHART_RUNAWAY_PAGE_CAP,
                DAILY_FLOOR_DATE,
                "20110103",
            ),
            oldest: "20110103".into(),
            rows: 3922,
        };
        let text = serde_json::to_string(&rec).unwrap();
        assert!(text.contains("source_exhausted"), "{text}");
        assert!(text.contains("tr_cont_n"), "{text}");
        let back: CompletionRecord = serde_json::from_str(&text).unwrap();
        assert_eq!(back.stop.signal, Some(EndSignal::TrContN));
        assert_eq!(back.oldest, "20110103");
        assert_eq!(back.rows, 3922);
    }

    /// 명시적 operator 가드를 켠 경우에만 콜 수를 세고 소진 시 멈춘다.
    #[test]
    fn run_budget_caps_the_shared_ls_gate() {
        let mut b = RunBudget::new(5);
        assert!(!b.exhausted());
        b.spend_calls(3);
        assert!(!b.exhausted());
        assert!(
            (b.nominal_send_seconds() - 3.3).abs() < 1e-9,
            "3콜 = 명목 3.3초"
        );
        b.spend_calls(2);
        assert!(b.exhausted());
    }

    /// 기본값 0은 숨은 0콜 상한이 아니라 무제한 계량 모드다. 실제 사용량은 계속
    /// 관측하되 완료 조건은 유한 작업목록/source bottom/circuit이 맡는다.
    #[test]
    fn run_budget_without_operator_guard_only_observes_calls() {
        let mut b = RunBudget::new(NO_CALL_GUARD);
        assert!(!b.limited);
        assert_eq!(b.walk_call_limit(), None);
        assert_eq!(b.page_limit(CHART_RUNAWAY_PAGE_CAP), CHART_RUNAWAY_PAGE_CAP);
        b.spend_calls(25_000);
        assert_eq!(b.used, 25_000);
        assert_eq!(b.remaining, 0);
        assert!(!b.exhausted());
    }

    // ---------------------------------------------------------------------
    // 이번 라운드의 회귀 방어선 — 되돌리면 여기서 실패한다
    // ---------------------------------------------------------------------

    /// 이 walk 상한 안에서 게이트가 **경합 없이** 허용하는 최대 페이지 수.
    fn pages_within(walk_deadline: std::time::Duration) -> u32 {
        use crate::ls_rest::LS_PACE_INTERVAL;
        (walk_deadline.as_secs_f64() / LS_PACE_INTERVAL.as_secs_f64()).floor() as u32
    }

    /// **레그 타임아웃이 레그 기대 비용보다 작으면 안 된다.**
    ///
    /// 그 조합이 "매 런 타임아웃 → 0행 + 예산 미차감 + 커서 비전진"의 원인이었다.
    /// 종전 분봉 레그는 `FETCH_TIMEOUT_RANGED`(300초) 안에서 돌았는데, 게이트가
    /// 1.1초 직렬이라 300초 = 272p 이고 분봉 기대치는 시드 250p(보관 상한이면 368p)라
    /// 정상 성공 경로가 이미 타임아웃 경계였다.
    ///
    /// 되돌리기 검증: `backfill_leg_budget` 의 분봉 분기를 `FETCH_TIMEOUT_RANGED`
    /// 로 되돌리면 첫 단언이 실패한다.
    #[test]
    fn leg_timeout_must_exceed_the_legs_own_expected_page_cost() {
        let seed = UsProgress::default();
        for period in ["1m", "D", "W", "M", "Y"] {
            let (walk, hard) = backfill_leg_budget(period);
            let expected = expected_pages(&seed, period);
            let room = pages_within(walk);
            assert!(
                room >= expected * 2,
                "{period}: walk 상한 {walk:?}({room}p)이 기대 비용 {expected}p 의 \
                 2배도 안 된다 — 게이트 경합만 붙어도 절단이 상시화된다"
            );
            assert!(
                hard >= walk + LEG_LAST_PAGE_WORST_CASE,
                "{period}: 바깥 타임아웃({hard:?})과 walk 상한({walk:?}) 사이에 \
                 마지막 페이지 최악치({LEG_LAST_PAGE_WORST_CASE:?})가 안 들어간다 — \
                 결국 future 가 취소돼 부분 결과가 또 날아간다"
            );
        }
        // 분봉은 보관 상한(7개월 ≈ 368p)도 여유 있게 들어와야 한다.
        let (walk, _) = backfill_leg_budget("1m");
        assert!(pages_within(walk) >= 368 * 2);
    }

    /// 벽시계 상한은 **부분 결과를 살리는 방식**이어야 한다 — walk 안쪽 판정이
    /// 그 계약의 실체다(바깥 `timed_fetch` 는 future 를 취소해 전량 폐기한다).
    #[test]
    fn walk_guard_expires_only_after_its_deadline() {
        let now = std::time::Instant::now();
        let g = OverseasWalkGuard {
            deadline: Some(now + std::time::Duration::from_secs(10)),
            calls: None,
            max_calls: None,
        };
        assert!(!g.expired_at(now));
        assert!(!g.expired_at(now + std::time::Duration::from_secs(9)));
        assert!(g.expired_at(now + std::time::Duration::from_secs(10)));
        // 상한이 없으면 절대 만료되지 않는다(읽기 경로가 그렇게 부른다).
        let none = OverseasWalkGuard::default();
        assert!(!none.expired_at(now + std::time::Duration::from_secs(86_400)));
    }

    /// **분봉 재개 커서는 하루를 물리지 않는다.** 물리면 페이지 경계가 떨어진
    /// 그 날 앞부분이 어떤 런에도 다시 요청되지 않고, walk 이 보관 바닥에 닿는
    /// 순간 `SourceExhausted` 로 굳어 `covers_since` 가 구멍을 보증한다.
    ///
    /// 되돌리기 검증: `backfill_resume_edate` 를 주기 무관 `oldest-1` 로 되돌리면
    /// 첫 단언이 실패한다.
    #[test]
    fn resume_cursor_is_period_aware() {
        // 분봉 — 같은 날 재요청(merge_write 가 ts upsert 라 멱등).
        assert_eq!(backfill_resume_edate("1m", "20260316"), "20260316");
        assert_eq!(backfill_resume_edate("5m", "20260316"), "20260316");
        // 일봉 — 버킷이 하루라 하루 물리는 것이 정확하다.
        assert_eq!(backfill_resume_edate("D", "20180412"), "20180411");
        // W/M/Y — `oldest` 는 버킷의 **마지막 거래일**이라 하루만 물리면 같은 버킷
        // 안에 떨어져 그 버킷이 다른 라벨로 한 번 더 온다. 버킷 시작 하루 전으로
        // 물려야 edate 가 직전 버킷의 마지막 날이 된다.
        // 2011-01-07(금)이 속한 ISO 주는 01-03(월)~01-09 → 커서 2011-01-02.
        assert_eq!(backfill_resume_edate("W", "20110107"), "20110102");
        // 2011-01-31 → 1월 시작(01-01) 하루 전 = 2010-12-31.
        assert_eq!(backfill_resume_edate("M", "20110131"), "20101231");
        // 2011-12-30 → 2011-01-01 하루 전 = 2010-12-31.
        assert_eq!(backfill_resume_edate("Y", "20111230"), "20101231");
        // **어느 주기에서도 커서가 `oldest` 와 같은 버킷 안에 남으면 안 된다.**
        for (p, tf, oldest) in [
            ("W", "1w", "20110107"),
            ("M", "1mo", "20110131"),
            ("Y", "1y", "20111230"),
        ] {
            let cursor = backfill_resume_edate(p, oldest);
            let key = |d: &str| {
                let date = NaiveDate::parse_from_str(d, "%Y%m%d").unwrap();
                crate::series_fetch::calendar_bucket_key(
                    date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
                    tf,
                )
            };
            assert_ne!(key(&cursor), key(oldest), "{p}: 커서가 같은 버킷 안이다");
        }
        // 스토어가 비면 커서 자체가 없다.
        assert_eq!(backfill_resume_edate("1m", ""), "");
        // 날짜가 아니면 지어내지 않는다.
        assert_eq!(backfill_resume_edate("W", "bogus"), "");

        // classify 를 통해서도 같은 규약이어야 한다(호출부가 이 함수를 쓴다).
        let minute = classify_backfill_stop(
            "1m",
            None,
            false,
            250,
            CHART_RUNAWAY_PAGE_CAP,
            MINUTE_FLOOR_DATE,
            "20260316",
        );
        assert_eq!(minute.kind, StopKind::BudgetClamped);
        assert_eq!(
            minute.resume_edate, "20260316",
            "분봉은 같은 날을 다시 요청해야 그 날 앞부분이 채워진다"
        );
        let weekly = classify_backfill_stop(
            "W",
            None,
            false,
            2,
            CHART_RUNAWAY_PAGE_CAP,
            DAILY_FLOOR_DATE,
            "20110107",
        );
        assert_eq!(
            weekly.resume_edate, "20110102",
            "W 커서는 버킷 시작 하루 전이어야 유령 봉이 안 생긴다"
        );
    }

    /// 같은 날 재요청 규약은 **레그가 하루치를 넘길 수 있을 때만** 진전을 만든다.
    /// 그보다 작은 예산으로 시작하면 커서가 제자리라 런마다 게이트만 태운다.
    #[test]
    fn minute_leg_refuses_a_budget_smaller_than_one_trading_day() {
        assert!(minute_leg_pages_too_small("1m", 1));
        assert!(minute_leg_pages_too_small("1m", MINUTE_MIN_LEG_PAGES - 1));
        assert!(!minute_leg_pages_too_small("1m", MINUTE_MIN_LEG_PAGES));
        assert!(!minute_leg_pages_too_small("1m", 1_200));
        // 일봉 계열은 대상이 아니다(커서가 하루 단위라 1p 여도 진전한다).
        assert!(!minute_leg_pages_too_small("D", 1));
        // 실측 2.5~2.64p/거래일보다는 커야 의미가 있다 — 하한을 3 밑으로 내리면
        // 하루를 못 넘겨 커서가 제자리가 된다.
        assert!(!minute_leg_pages_too_small("1m", 3) || MINUTE_MIN_LEG_PAGES > 3);
        assert!(
            minute_leg_pages_too_small("1m", 2),
            "2p 로는 하루를 못 넘긴다"
        );
    }

    /// **진행 중 버킷을 스토어에 넣지 않는다.** 넣으면 그 버킷이 닫혔을 때 확정
    /// 라벨이 한 행 더 붙어 같은 달·주·해가 두 봉이 된다.
    ///
    /// 픽스처는 실측 그대로다: 2026-08-09 백필이 `M/AAPL.csv`·`Y/AAPL.csv` 꼬리에
    /// 남긴 ts=1786060800(2026-08-07)이 진행 중인 8월/2026년이었다.
    #[test]
    fn backfill_preserves_received_period_values_independent_of_settlement() {
        let partial_aug = bar_ts(2026, 8, 7);
        let july = bar_ts(2026, 7, 31);
        let last_year = bar_ts(2025, 12, 31);
        let bars = vec![
            daily_overseas_bar(last_year, "20251231"),
            daily_overseas_bar(july, "20260731"),
            daily_overseas_bar(partial_aug, "20260807"),
        ];
        // 2026-08-09 ET 12:00 — 8월도 2026년도 아직 안 닫혔다.
        let now = us_session::local_naive_to_epoch(
            NaiveDate::from_ymd_opt(2026, 8, 9)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap(),
        );
        // M: all provider rows and values remain, including the current month.
        let kept = settled_store_bars(&bars, "M", now);
        assert_eq!(
            kept.iter().map(|c| c.ts).collect::<Vec<_>>(),
            vec![last_year, july, partial_aug]
        );
        // Y: current-year rows are retained as received too.
        let kept = settled_store_bars(&bars, "Y", now);
        assert_eq!(
            kept.iter().map(|c| c.ts).collect::<Vec<_>>(),
            vec![last_year, july, partial_aug]
        );
        // W: 그 주(08-03~08-07)는 금요일에 닫혔으므로 셋 다 확정이다.
        assert_eq!(settled_store_bars(&bars, "W", now).len(), 3);
        // 이 표본의 분봉 날짜도 이미 전체 세션이 닫혔다.
        assert_eq!(settled_store_bars(&bars, "1m", now).len(), 3);
    }

    /// 같은 캘린더 버킷이 두 라벨로 남으면 **읽기와 쓰기 양쪽에서 접는다.**
    /// 이미 그 상태로 저장된 파일(2026-08-09 백필 산출물)이 자기 치유되어야 한다.
    #[tokio::test]
    async fn same_calendar_bucket_never_survives_as_two_rows() {
        let root_dir = tmp_root("us-bucket-fold");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let dir = us_store_dir(&root).join("M");
        std::fs::create_dir_all(&dir).unwrap();
        // 진행 중 8월(08-07 라벨) + 7월 확정 — 백필이 남긴 실제 모양.
        std::fs::write(
            dir.join("AAPL.csv"),
            format!(
                "{},1,2,0.5,1.5,10\n{},3,4,2.5,3.5,20\n",
                bar_ts(2026, 7, 31),
                bar_ts(2026, 8, 7)
            ),
        )
        .unwrap();
        // 8월이 닫힌 뒤 증분이 확정 라벨(08-31)을 쓴다.
        let settled = Candle::new(bar_ts(2026, 8, 31), 3.0, 9.0, 2.5, 8.0, 99.0);
        let rows = merge_write(&root, "M", "AAPL", &[settled]).await.unwrap();
        assert_eq!(rows, 2, "7월 + 8월 = 2행이어야 한다(8월이 둘이면 3행)");
        let read = read_candles(&root, "M", "AAPL");
        assert_eq!(read.len(), 2);
        assert_eq!(read[1].ts, bar_ts(2026, 8, 31), "늦은 라벨이 대표 행이다");
        assert_eq!(read[1].close, 8.0, "확정 봉의 값이 남아야 한다");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 마커는 **주기별로** 규약을 말해야 한다 — 하나로 뭉치면 그 줄은 W/M/Y 에
    /// 대해 거짓이다(실측 W 첫 봉 2011-01-07 = 그 주의 마지막 거래일).
    #[test]
    fn bar_labeling_is_declared_per_period_not_store_wide() {
        assert_eq!(bar_labeling_for("1m"), us_session::BAR_LABELING);
        assert_eq!(bar_labeling_for("60m"), us_session::BAR_LABELING);
        assert_ne!(
            bar_labeling_for("W"),
            us_session::BAR_LABELING,
            "주봉 ts 는 구간 시작이 아니다"
        );
        for p in ["W", "M", "Y"] {
            assert_eq!(bar_labeling_for(p), "bucket_last_trading_day", "{p}");
        }
        assert_eq!(bar_labeling_for("D"), "utc_midnight_of_local_trading_date");
        // 고지 문장도 주기별로 갈린다(되돌림 보정 금지를 말해야 한다).
        assert!(bar_labeling_note_for("W").contains("되돌리면 안 된다"));
        assert_eq!(bar_labeling_note_for("1m"), us_session::BAR_LABELING_NOTE);
    }
    /// BT #126: the writer's CSV reads run on the blocking pool.
    #[tokio::test(flavor = "current_thread")]
    async fn bt126_f2_merge_write_and_write_period_read_csv_off_tokio_runtime_thread() {
        let runtime_tid = std::thread::current().id();
        let root_dir = tmp_root("bt126-f2-write");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let bar = [Candle::new(bar_ts(2026, 8, 7), 1.0, 2.0, 0.5, 1.5, 10.0)];
        merge_write(&root, "D", "AAPL", &bar).await.unwrap();
        write_period(&root, "AAPL", "W", &bar, false).await.unwrap();
        write_period(&root, "AAPL", "W", &bar, false).await.unwrap();
        let path = store_file_path(&root, "W", "AAPL");
        let seen = crate::candle_csv::test_async_read_threads(&path);
        assert!(!seen.is_empty());
        assert!(seen.iter().all(|t| *t != runtime_tid), "{seen:?}");
        let proofs_path = store_file_path(&root, "D", "AAPL");
        let before = crate::candle_csv::test_read_threads(&proofs_path).len();
        let _ = committed_target_proofs_keyed_async(&root, "D", "AAPL", None, "2026-08-07").await;
        let during = crate::candle_csv::test_read_threads(&proofs_path)[before..].to_vec();
        assert!(!during.is_empty());
        assert!(during.iter().all(|t| *t != runtime_tid), "{during:?}");
    }
    #[tokio::test(flavor = "current_thread")]
    async fn bt126_f2_enqueue_premature_daily_repairs_reads_csv_off_runtime() {
        let runtime_tid = std::thread::current().id();
        let root_dir = tmp_root("bt126-f2-premature");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        let sym = usym("AAPL", true);
        let bar = [Candle::new(bar_ts(2026, 8, 7), 1.0, 2.0, 0.5, 1.5, 10.0)];
        merge_write(&root, "D", "AAPL", &bar).await.unwrap();
        let path = store_file_path(&root, "D", "AAPL");
        let before = crate::candle_csv::test_read_threads(&path).len();
        let mut st = UsUpdateState::default();
        enqueue_premature_daily_repairs_async(&root, &mut st, std::slice::from_ref(&sym), 0)
            .await
            .unwrap();
        let during = crate::candle_csv::test_read_threads(&path)[before..].to_vec();
        assert!(!during.is_empty());
        assert!(during.iter().all(|t| *t != runtime_tid), "{during:?}");
    }
    /// D509/D511: a fully empty store starts `by-id` on the first US write.
    /// Reads stay read-only (no marker/map), the first write lands only under
    /// `candle-store/us/by-id`, and the domestic `krx` path is untouched.
    #[tokio::test]
    async fn d511_empty_store_initializes_by_id_on_first_us_write_and_leaves_kr_and_paused_untouched() {
        let root_dir = tmp_root("d511-empty");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        let marker = crate::us_ticker_identity::coords::layout_marker_path(&root);
        let identity_map =
            crate::us_ticker_identity::coords::identity_dir(&root).join("identity-map.json");

        // (1) A read over `Empty` returns nothing and writes nothing.
        assert!(read_range(&root, "D", "AAPL", None, None).is_empty());
        assert!(!marker.exists(), "read must not create the layout marker");
        assert!(!identity_map.exists(), "read must not create the identity map");

        // (2) The first US writes switch the store to `by-id`.
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        merge_write(
            &root,
            "D",
            "AAPL",
            &[Candle::new(bar_ts(2026, 8, 7), 1.0, 2.0, 0.5, 1.5, 10.0)],
        )
        .await
        .unwrap();
        write_period(
            &root,
            "AAPL",
            "W",
            &[Candle::new(bar_ts(2026, 8, 7), 1.0, 2.0, 0.5, 1.5, 10.0)],
            false,
        )
        .await
        .unwrap();
        assert_eq!(
            crate::us_ticker_identity::coords::detect_layout(&root).unwrap(),
            crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 {
                active_generation: "generation-1".into()
            }
        );
        assert!(identity_map.exists());
        let by_id = store_file_path(&root, "D", "AAPL");
        assert!(by_id.starts_with(us_store_dir(&root).join("by-id")), "{by_id:?}");
        assert!(!us_store_dir(&root).join("D").join("AAPL.csv").exists());
        assert!(!us_store_dir(&root).join("W").join("AAPL.csv").exists());
        assert_eq!(read_range(&root, "D", "AAPL", None, None).len(), 1);

        // (3) The domestic `krx` coordinate is not part of the US layout.
        let krx = root_dir.to_path_buf().join("candle-store/krx/D/005930.csv");
        std::fs::create_dir_all(krx.parent().unwrap()).unwrap();
        std::fs::write(&krx, "1786060800,1,2,0.5,1.5,10\n").unwrap();
        assert_eq!(
            crate::us_ticker_identity::coords::detect_layout(&root).unwrap(),
            crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 {
                active_generation: "generation-1".into()
            }
        );
        assert_eq!(
            std::fs::read_to_string(&krx).unwrap(),
            "1786060800,1,2,0.5,1.5,10\n"
        );

        // (4) An unmigrated legacy store is never auto-initialized.
        let legacy_dir = tmp_root("d511-legacy");
        let legacy_root = legacy_dir.as_str().to_owned();
        let _legacy_owner = crate::series_ledger_store::test_owner(&legacy_root);
        let legacy_aaa = legacy_dir.to_path_buf().join("candle-store/us/D/AAA.csv");
        std::fs::create_dir_all(legacy_aaa.parent().unwrap()).unwrap();
        std::fs::write(&legacy_aaa, "1786060800,1,2,0.5,1.5,10\n").unwrap();
        merge_write(
            &legacy_root,
            "D",
            "AAPL",
            &[Candle::new(bar_ts(2026, 8, 8), 1.0, 2.0, 0.5, 1.5, 10.0)],
        )
        .await
        .unwrap();
        assert_eq!(
            crate::us_ticker_identity::coords::detect_layout(&legacy_root).unwrap(),
            crate::us_ticker_identity::coords::UsStoreLayout::LegacyV0
        );
        assert!(!crate::us_ticker_identity::coords::layout_marker_path(&legacy_root).exists());
        assert!(
            !crate::us_ticker_identity::coords::identity_dir(&legacy_root)
                .join("identity-map.json")
                .exists()
        );
        assert!(legacy_dir
            .to_path_buf()
            .join("candle-store/us/D/AAPL.csv")
            .exists());
        assert_eq!(
            std::fs::read_to_string(&legacy_aaa).unwrap(),
            "1786060800,1,2,0.5,1.5,10\n"
        );
    }

    /// D509/D511: an empty store's first campaign is planned on `by-id` and its
    /// symbols carry the active security key from the start.
    #[tokio::test]
    async fn d511_empty_target_universe_initializes_by_id_and_attaches_security_keys() {
        let root_dir = tmp_root("d511-targets");
        let root = root_dir.as_str().to_owned();
        let _ledger_owner = crate::series_ledger_store::test_owner(&root);
        // GPRO is in the SEC registry seed, so the active key is resolvable
        // before the first write (an unregistered ticker is keyed by the write).
        crate::collection_targets::test_admit(&root, &[], &["GPRO"]);

        let universe = target_universe(&root).unwrap();
        assert_eq!(
            crate::us_ticker_identity::coords::detect_layout(&root).unwrap(),
            crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 {
                active_generation: "generation-1".into()
            }
        );
        assert!(
            crate::us_ticker_identity::coords::identity_dir(&root)
                .join("identity-map.json")
                .exists()
        );
        let symbol = universe
            .iter()
            .find(|symbol| symbol.symbol == "GPRO")
            .expect("GPRO target");
        let map = crate::us_ticker_identity::IdentityMapStore::new(
            &crate::us_ticker_identity::coords::identity_dir(&root),
        )
        .load()
        .unwrap();
        let key = map
            .records()
            .iter()
            .find(|record| record.symbol == "GPRO")
            .unwrap()
            .security_key();
        assert_eq!(symbol.security_key.as_deref(), Some(key.as_str()));
    }

    /// D511 Neon 1차 검수 차단 1: an unregistered ticker's first leg carries no
    /// attached key. Resolving it before classification lets a bad-row capture
    /// record normally; the same capture without a key stays fail-closed.
    #[tokio::test]
    async fn d511_by_id_unregistered_bad_row_requires_resolved_security_key() {
        let root_dir = tmp_root("d511-badrow-key");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::us_ticker_identity::coords::initialize_by_id_layout(&root, "generation-1")
            .unwrap();
        write_us_manifest(&root, &[("AAPL", "NAS")]);
        crate::provider_bad_rows::tests::initialize(&root);
        let bars = [Candle::new(bar_ts(2026, 9, 2), 100., 101., 99., 100., 1.)];
        let key = writer_coordinate(&root, "D", "AAPL", None, Some("NAS"), &bars)
            .unwrap()
            .security_key
            .expect("provisional by-id key");

        let proof = |date: &str| {
            let raw = format!(
                r#"{{"rsp_cd":"00000","g3204OutBlock1":[{{"date":"{date}","open":"broken","high":"110","low":"90","close":"105","volume":"1"}}]}}"#
            );
            crate::candle_ingestion::ProviderProof {
                provider: "ls".into(),
                endpoint_tr: "g3204".into(),
                raw_response: raw.clone(),
                response_hash: crate::candle_csv::sha(raw.as_bytes()),
                response_at: "2026-09-02T20:00:00Z".into(),
                http_status: 200,
                ..Default::default()
            }
        };

        let page = crate::candle_provenance::scope(async {
            crate::candle_provenance::capture(proof("20260902"));
            crate::provider_bad_rows::ingestion::captured_ls_with_key(
                &root,
                "AAPL",
                "D",
                Some(&key),
            )
        })
        .await
        .unwrap();
        assert_eq!(
            page.labels.iter().filter(|label| label.bad_item_id.is_some()).count(),
            1
        );

        let error = match crate::candle_provenance::scope(async {
            crate::candle_provenance::capture(proof("20260903"));
            crate::provider_bad_rows::ingestion::captured_ls(&root, "AAPL", "D")
        })
        .await
        {
            Ok(_) => panic!("unkeyed by-id bad-row capture must fail closed"),
            Err(error) => error,
        };
        assert!(
            format!("{error:#}").contains("US observation lacks security_key"),
            "{error:#}"
        );
    }

    /// D511 Neon 1차 검수 차단 2: an unresolved `ByIdV1` symbol never falls
    /// back to a leftover legacy `{symbol}.csv`.
    #[test]
    fn d511_committed_target_proofs_does_not_fall_back_to_legacy_under_by_id() {
        let root_dir = tmp_root("d511-committed-legacy");
        let root = root_dir.as_str().to_owned();
        let _owner = crate::series_ledger_store::test_owner(&root);
        crate::us_ticker_identity::coords::initialize_by_id_layout(&root, "generation-1")
            .unwrap();
        let legacy = us_store_dir(&root).join("D").join("ZZZZ.csv");
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        std::fs::write(
            &legacy,
            format!("{},10,11,9,10,1\n", bar_ts(2026, 9, 2)),
        )
        .unwrap();
        assert_eq!(
            committed_target_proofs(&root, "D", "ZZZZ", "2026-09-02").unwrap(),
            Vec::<String>::new()
        );
    }
}

#[cfg(test)]
#[path = "us_candle_store/resume_scheduler_tests.rs"]
mod resume_scheduler_tests;
#[cfg(test)]
mod daily_retry_scale_tests;
#[cfg(test)]
mod bt67_r2_slice_pipeline_tests;
#[cfg(test)]
#[path = "us_candle_store/bt159_busy_tests.rs"]
mod bt159_busy_tests;

#[cfg(test)]
mod resume_on_boot_tests {
    use super::*;

    /// 부팅 자동 재개(`main.rs`)가 진행 파일에서 복원해야 하는 필드들이 실제로
    /// 직렬화·역직렬화를 왕복하는지 고정한다.
    ///
    /// 이 재개가 없던 동안 미장 백필은 컨테이너가 한 번만 죽어도(배포·OOM·재부팅)
    /// 사람이 다시 POST 하기 전까지 조용히 멈춰 있었다. 12,228종 규모라 며칠 도는
    /// 작업이고, 그 사이 재시작이 한 번도 없기를 기대하는 것은 운영 가정이 아니다.
    #[test]
    fn interrupted_progress_round_trips_the_fields_boot_resume_needs() {
        let mut p = UsProgress {
            running: true,
            mode: "backfill".into(),
            periods: vec!["D".into(), "W".into(), "1m".into()],
            budget_max: 4321,
            ..Default::default()
        };
        p.resume_edate.insert("us:AAPL:D".into(), "20150102".into());

        let round: UsProgress =
            serde_json::from_str(&serde_json::to_string(&p).expect("직렬화")).expect("역직렬화");

        assert!(round.running, "running=true 가 유실되면 재개가 안 걸린다");
        assert_eq!(round.periods, p.periods, "periods 가 재개 계획의 근거다");
        assert_eq!(
            round.budget_max, 4321,
            "예산을 잃으면 재개가 기본값으로 되돌아간다"
        );
        assert_eq!(
            round.resume_edate.get("us:AAPL:D").map(String::as_str),
            Some("20150102"),
            "재개 커서가 없으면 매 런이 앞부분을 재구매한다"
        );
    }

    #[test]
    fn legacy_checkpoint_periods_only_resume_enabled_coordinates() {
        let configured = vec!["1m".into(), "5m".into()];
        let checkpoint = UsProgress { periods: vec!["D".into(), "1m".into(), "3m".into()], ..Default::default() };
        assert_eq!(plan_backfill_periods(&checkpoint.periods, &configured), ["D", "1m"]);
    }

    /// 정상 종료한 런은 되살아나면 안 된다 — `running=false` 가 그 표식이다.
    #[test]
    fn a_finished_run_does_not_auto_resume() {
        let finished = UsProgress {
            running: false,
            finished_at: Some("2026-08-10T00:00:00Z".into()),
            ..Default::default()
        };
        assert!(
            !finished.running,
            "완료된 run 이 running=true 로 남으면 부팅마다 재시작된다"
        );
    }

    /// 미장 증분도 백필과 독립된 `_us_update.json`에서 부팅 재개에 필요한
    /// 실행 표식·예산·회전 커서를 잃지 않아야 한다.
    #[test]
    fn interrupted_update_round_trips_the_fields_boot_resume_needs() {
        let state = UsUpdateState {
            cursor: "NVDA".into(),
            running: true,
            budget_max: 600,
            current: "us:ORCL:D(cold)".into(),
            failed_cold: vec!["MSFT".into()],
            ..Default::default()
        };
        let round: UsUpdateState =
            serde_json::from_str(&serde_json::to_string(&state).expect("증분 상태 직렬화"))
                .expect("증분 상태 역직렬화");
        assert!(round.running);
        assert_eq!(round.budget_max, 600);
        assert_eq!(round.cursor, "NVDA");
        assert_eq!(round.current, "us:ORCL:D(cold)");
        assert_eq!(round.failed_cold, vec!["MSFT"]);
    }

}

#[cfg(test)]
mod floor_by_period_tests {
    use super::*;

    /// 주봉·월봉 하한은 **보수값**이다(상수 문서 참조 — 원인은 날짜 폭이 아니라
    /// LS g3204 의 주기별 간헐 장애였다). 값 자체를 고정해 두는 것은 의미가 있다:
    /// LS 보관 바닥(실측 2011년)보다 아래라 깊이 손실이 없고, 누가 이 값을 올리면
    /// 실제 데이터가 잘리기 시작한다.
    #[test]
    fn weekly_and_monthly_do_not_ask_ls_for_1985() {
        assert_eq!(backfill_floor("W"), "20000101");
        assert_eq!(backfill_floor("M"), "20000101");
    }

    /// 반대로 일봉·년봉은 1985 를 정상 처리한다(같은 실측: D 는 0행+정상응답,
    /// Y 는 15행 조회완료). 사용자가 정한 바닥을 여기서 깎으면 안 된다.
    #[test]
    fn daily_and_yearly_keep_the_user_chosen_1985_floor() {
        assert_eq!(backfill_floor("D"), DAILY_FLOOR_DATE);
        assert_eq!(backfill_floor("Y"), DAILY_FLOOR_DATE);
    }

    /// 분봉 하한은 성격이 다르다 — DST 환산의 물리적 한계라 LS 사정과 무관하다.
    #[test]
    fn minute_floor_is_independent_of_the_daily_family() {
        assert_eq!(backfill_floor("1m"), MINUTE_FLOOR_DATE);
        assert_ne!(backfill_floor("1m"), backfill_floor("W"));
        assert_ne!(backfill_floor("1m"), backfill_floor("D"));
    }
}

#[cfg(test)]
mod backfill_all_tests {
    use super::*;

    fn sym(symbol: &str, active: bool) -> UsSymbol {
        UsSymbol {
            security_key: None,
            symbol: symbol.to_string(),
            exchcd: "82".to_string(),
            exchange: "NAS".to_string(),
            active,
            source: vec!["master".to_string()],
            extra: Default::default(),
        }
    }

    /// 수동 P5 probe는 종목 수를 직접 제한해야 한다. 호출 예산만 40으로 줄이면
    /// 첫 종목이 페이지를 모두 써서 "서로 다른 2종목" 판별 조건을 못 채울 수 있다.
    #[test]
    fn deepen_probe_limit_is_deterministic_and_does_not_change_scheduled_scope() {
        let universe = vec![sym("MSFT", true), sym("AAPL", true), sym("AMD", true)];
        let scheduled: Vec<String> = limit_deepen_probe_symbols(universe.clone(), None)
            .into_iter()
            .map(|s| s.symbol)
            .collect();
        assert_eq!(scheduled, vec!["MSFT", "AAPL", "AMD"]);

        let probe: Vec<String> = limit_deepen_probe_symbols(universe.clone(), Some(2))
            .into_iter()
            .map(|s| s.symbol)
            .collect();
        assert_eq!(probe, vec!["AAPL", "AMD"]);
        assert_eq!(
            limit_deepen_probe_symbols(universe, Some(0)).len(),
            1,
            "0 요청도 빈 probe로 접지 않고 최소 1종을 유지한다"
        );
    }

    /// 진행률 분모가 **실제로 도는 레그 수**여야 한다. 진행 중이던 옛 캠페인의 동결
    /// 분봉 코호트가 수집 대상보다 작으면 `종목 × 주기` 로 세면 돌지 않는 분봉
    /// 레그가 분모에 남아 진행률이 영원히 100% 에 닿지 않는다.
    #[test]
    fn planned_leg_total_counts_minute_legs_on_the_reduced_universe() {
        let periods: Vec<String> = ["D", "W", "M", "Y", "1m"]
            .iter()
            .map(|p| p.to_string())
            .collect();
        // 일봉 계열 4주기 × 12,228 + 분봉 1주기 × 25.
        assert_eq!(planned_leg_total(12_228, 25, &periods), 12_228 * 4 + 25);
        // 분봉이 없으면 종전 산식과 같다.
        let daily_only: Vec<String> = DAILY_PERIODS.iter().map(|p| p.to_string()).collect();
        assert_eq!(planned_leg_total(12_228, 25, &daily_only), 12_228 * 4);
        // 분봉 구성원이 수집 대상과 같으면(동결 코호트 없음) 종목 × 주기와 같다.
        assert_eq!(planned_leg_total(25, 25, &periods), 25 * 5);
    }
}

#[cfg(test)]
#[path = "us_candle_store/cal0j_tests.rs"]
mod cal0j_tests;

// All snapshot writers remove retired symbols, including stale in-memory copies
// owned by a disjoint active run. No canonical data is read or reconstructed here.
fn checkpoint_symbol(key: &str) -> Option<&str> {
    let parts: Vec<_> = key.split(':').collect();
    match parts.as_slice() {
        ["us", "regular", symbol, _, _] | ["us", symbol, _] | [symbol, _] => Some(symbol),
        _ => None, // An unknown shape is not proof of a retired symbol.
    }
}
fn scrub_retired_progress(root: &str, p: &mut UsProgress) -> Result<()> {
    let retired = crate::candle_trash::retired_symbols(root, &p.started_at)?;
    let keep = |key: &str| !checkpoint_symbol(key).is_some_and(|symbol| retired.contains(symbol));
    p.completed.retain(|k| keep(k)); p.completions.retain(|k,_| keep(k));
    p.truncated.retain(|k,_| keep(k)); p.resume_edate.retain(|k,_| keep(k));
    p.runaway_hits.retain(|k,_| keep(k)); p.transient_streak.retain(|k,_| keep(k));
    p.minute_oldest.retain(|k,_| keep(k)); p.deepen_bottomed.retain(|k,_| keep(k));
    p.deepen_partial_day.retain(|k| keep(k)); p.deepen_edate_ignored.retain(|k,_| keep(k));
    if !keep(&p.current) { p.current.clear(); }
    Ok(())
}
fn scrub_retired_update(root: &str, st: &mut UsUpdateState) -> Result<()> {
    let retired = crate::candle_trash::retired_symbols(root, &st.started_at)?;
    let keep = |key: &str| !checkpoint_symbol(key).is_some_and(|symbol| retired.contains(symbol));
    let isolated_before = st.isolated.len();
    st.isolated.retain(|_,i| !retired.contains(&i.leg.symbol.symbol));
    let isolated_changed = st.isolated.len() != isolated_before;
    if st.inflight.as_ref().is_some_and(|i| retired.contains(&i.leg.symbol.symbol)) { st.inflight = None; }
    st.period_exhausted.retain(|k,_| keep(k));
    st.journal.settled.retain(|k,_| keep(k)); st.daily_retries.retain(|r| !retired.contains(&r.symbol));
    st.failed_cold.retain(|symbol| !retired.contains(symbol)); st.failed_legs.retain(|k| keep(k)); st.daily_no_trade_skips.retain(|k| keep(k));
    st.regular_zero_rechecks.retain(|k| keep(k)); if !keep(&st.current) { st.current.clear(); }
    if !retired.is_empty() && !st.frozen_work_ref.is_empty() {
        let (mut plan, mut legs):(UpdatePlan,Vec<UpdateLeg>)=crate::candle_due::thaw_work(root,&st.frozen_work_ref)?;
        let before=legs.len(); legs.retain(|l| !retired.contains(&l.symbol.symbol));
        if before != legs.len() {
            plan.hot.retain(|s|!retired.contains(&s.symbol)); plan.retry.retain(|s|!retired.contains(&s.symbol));
            plan.cold.retain(|s|!retired.contains(&s.symbol)); plan.boundary_cold.retain(|s|!retired.contains(&s.symbol));
            st.frozen_work_ref=crate::candle_due::freeze_work(root,&(&plan,&legs))?;
            if let Some(d)=&mut st.denominator { d.coordinates_count=legs.len(); d.coordinates_hash=crate::calendar_contract::hash(&serde_json::to_vec(&legs)?); }
            st.next_leg=0; parallel_update::project(st,&legs); st.legs_total=legs.len();
            st.frozen_plan=Some(plan); st.frozen_legs=legs;
        }
    }
    if isolated_changed {
        parallel_update::sync_isolated_summary(st);
    }
    Ok(())
}
/// Reimport invalidates one physical period, preserving other symbols/periods.
/// The caller holds maintenance admission and a durable reset receipt/backup.
pub(crate) fn reset_coordinate(root: &str, coordinate: &str) -> Result<()> {
    reset_coordinate_impl(root, coordinate, false, None)
}

/// BT #170: operator settlement knows the requested symbol. Validate it
/// against the by-id coordinate before mutating any checkpoint.
pub(crate) fn reset_coordinate_for_symbol(
    root: &str,
    coordinate: &str,
    expected_symbol: Option<&str>,
) -> Result<()> {
    reset_coordinate_impl(root, coordinate, false, expected_symbol)
}

/// BT #150: period reset keeps a previously detected basis change visible with
/// the existing `period_reset_receiving` marker until explicit reception
/// finishes. U10 settlement still clears it immediately via `reset_coordinate`.
pub(crate) fn reset_coordinate_preserving_basis(root: &str, coordinate: &str) -> Result<()> {
    reset_coordinate_impl(root, coordinate, true, None)
}

/// BT #170: a `by-id` key may not encode its ticker (`cik-...__s-...__c-...`
/// fund classes). Resolve it only from the canonical identity map, and never
/// guess when the record or caller symbol disagrees.
fn resolve_us_by_id_reset_symbol(
    root: &str,
    key: &crate::us_ticker_identity::UsSecurityKey,
    expected_symbol: Option<&str>,
) -> Result<String> {
    let expected = expected_symbol
        .map(|raw| {
            normalize_symbol(raw)
                .ok_or_else(|| anyhow::anyhow!("US reset by-id symbol unavailable"))
        })
        .transpose()?;
    if let Some(encoded) = key.symbol() {
        if let Some(expected) = expected.as_deref() {
            anyhow::ensure!(
                encoded == expected,
                "US reset by-id symbol mismatch for {expected}"
            );
        }
        return Ok(encoded);
    }
    let map = crate::us_ticker_identity::IdentityMapStore::new(
        &crate::us_ticker_identity::coords::identity_dir(root),
    )
    .load()
    .map_err(|error| anyhow::anyhow!("US reset by-id symbol unavailable: {error}"))?;
    let record = map
        .record(key)
        .ok_or_else(|| anyhow::anyhow!("US reset by-id symbol unavailable"))?;
    let symbol = normalize_symbol(&record.symbol)
        .ok_or_else(|| anyhow::anyhow!("US reset by-id symbol unavailable"))?;
    if let Some(expected) = expected.as_deref() {
        let belongs = symbol == expected
            || record
                .aliases()
                .iter()
                .any(|alias| normalize_symbol(&alias.symbol).as_deref() == Some(expected));
        anyhow::ensure!(belongs, "US reset by-id symbol mismatch for {expected}");
    }
    Ok(symbol)
}

fn resolve_us_reset_coordinate(
    root: &str,
    coordinate: &str,
    expected_symbol: Option<&str>,
) -> Result<(String, String, bool, Option<String>)> {
    crate::candle_trash::validate_coordinate(coordinate)?;
    anyhow::ensure!(coordinate.starts_with("candle-store/us/"),"US reset coordinate required");
    let parts:Vec<_>=coordinate.split('/').collect();
    match parts.as_slice() {
        ["candle-store","us","by-id",period,file] => {
            let key = file.trim_end_matches(".csv").parse::<crate::us_ticker_identity::UsSecurityKey>()?;
            let symbol = resolve_us_by_id_reset_symbol(root, &key, expected_symbol)?;
            Ok((symbol,(*period).to_string(),true,Some(key.as_str().to_owned())))
        }
        ["candle-store","us",period,file] => {
            let symbol = file.trim_end_matches(".csv").to_string();
            if let Some(expected) = expected_symbol {
                let expected = normalize_symbol(expected)
                    .ok_or_else(|| anyhow::anyhow!("US reset symbol unavailable"))?;
                anyhow::ensure!(symbol == expected, "US reset symbol mismatch for {expected}");
            }
            Ok((symbol,(*period).to_string(),false,None))
        }
        _ => Err(anyhow::anyhow!("US reset coordinate required")),
    }
}

fn reset_coordinate_impl(
    root: &str,
    coordinate: &str,
    preserve_basis: bool,
    expected_symbol: Option<&str>,
) -> Result<()> {
    let target = Path::new(root).join(coordinate);
    let (symbol,period,by_id,key_str)=resolve_us_reset_coordinate(root,coordinate,expected_symbol)?;
    crate::candle_store::period_completion::invalidate_verified(root, coordinate)?;
    let leg_symbol = symbol.clone();
    let matches = |item: &incremental::Isolation| {
        if leg_collection_csv_path(root, &item.leg).is_some_and(|path| path == target) {
            return true;
        }
        !by_id && item.leg.symbol.symbol == leg_symbol && item.leg.period == period
    };
    let keep=|key:&str| {
        let p:Vec<_>=key.split(':').collect();
        if p.len()==6 && p[0]=="us" && p[1]=="regular" && p[2]==leg_symbol && p[4]==period {
            return by_id && key_str.as_deref() != Some(p[3]);
        }
        !(matches!(p.as_slice(),["us",s,t] | ["us","regular",s,t,_] | [s,t] if *s==leg_symbol && *t==period))
    };
    if progress_path(root).try_exists()? { let _:UsProgress=serde_json::from_slice(&std::fs::read(progress_path(root))?)?; }
    if completion_snapshot_path(root).try_exists()? {read_completion_snapshot(&completion_snapshot_path(root))?;}
    if completion_journal_path(root).try_exists()? {replay_completion_journal(&completion_journal_path(root),&mut CompletionSnapshot::default())?;}
    let mut progress=load_progress(root);
    progress.completed.retain(|k|keep(k));progress.completions.retain(|k,_|keep(k));
    progress.truncated.retain(|k,_|keep(k));progress.resume_edate.retain(|k,_|keep(k));
    progress.runaway_hits.retain(|k,_|keep(k));progress.transient_streak.retain(|k,_|keep(k));
    progress.minute_oldest.retain(|k,_|keep(k));progress.deepen_bottomed.retain(|k,_|keep(k));
    progress.deepen_partial_day.retain(|k|keep(k));progress.deepen_edate_ignored.retain(|k,_|keep(k));
    if !keep(&progress.current) {progress.current.clear();}
    {
        let _io=COMPLETION_LEDGER_IO.lock().unwrap();
        write_completion_snapshot_unlocked(root,&progress)?;
        std::fs::copy(completion_snapshot_path(root),completion_snapshot_backup_path(root))?;
        std::fs::File::open(completion_snapshot_backup_path(root))?.sync_all()?;
    }
    crate::backfill_util::write_atomic(&progress_path(root),&serde_json::to_string(&progress)?)?;
    *PROGRESS.lock().unwrap()=None;
    for periods in [false,true] {
        if !native_update_path(root,periods).try_exists()? {continue;}
        let mut st=checked_update_state(root,periods)?;
        // Preserve only active basis-change entries through period-reset
        // reception; U10 and ordinary resets remove the coordinate as before.
        let preserved: Vec<(String, incremental::Isolation)> = if preserve_basis {
            st.isolated
                .iter()
                .filter(|(_, item)| {
                    matches(item)
                        && (item.state.basis_change.is_some()
                            || item.state.last_error_class == "basis_mismatch")
                })
                .map(|(key, item)| (key.clone(), item.clone()))
                .collect()
        } else {
            Vec::new()
        };
        st.isolated.retain(|_,i|!matches(i));
        if st.inflight.as_ref().is_some_and(matches) {st.inflight=None;}
        for (key, mut item) in preserved {
            if item.state.basis_change.is_none() {
                let detected_at = if item.state.last_seen_at.is_empty() {
                    item.state.first_seen_at.clone()
                } else {
                    item.state.last_seen_at.clone()
                };
                item.state.basis_change = Some(crate::basis_change::BasisChange {
                    detected_at,
                    ..Default::default()
                });
            }
            item.state.last_error_class = "period_reset_receiving".into();
            item.state.coverage_state = crate::candle_store::UpdateCoverageState::MissingRetryable;
            item.state.execution_state = crate::candle_store::UpdateExecutionState::Settled;
            item.state.resolved_at = None;
            item.state.next_retry_at = None;
            item.state.was_isolated = true;
            st.isolated.insert(key, item);
        }
        st.period_exhausted.retain(|k,_|keep(k));st.journal.settled.retain(|k,_|keep(k));st.failed_legs.retain(|k|keep(k));
        if period=="D" {
            st.daily_retries.retain(|r| {
                if r.symbol != symbol { return true; }
                match (by_id, r.security_key.as_deref()) {
                    (true, Some(k)) => key_str.as_deref() != Some(k),
                    _ => false,
                }
            });
            st.daily_no_trade_skips.retain(|k|!k.starts_with(&format!("{symbol}:")));
        }
        if !keep(&st.current) {st.current.clear();}
        st.execution_settled=false;st.coverage_complete=false;st.resume_pending=true;
        if !st.frozen_work_ref.is_empty() {
            let (plan,mut legs):(UpdatePlan,Vec<UpdateLeg>)=crate::candle_due::thaw_work(root,&st.frozen_work_ref)?;
            // Keep the reset leg in the frozen plan: its retired journal must
            // allow the normal collector to fetch it again after explicit resume.
            for leg in legs.iter_mut().filter(|l| {
                l.symbol.symbol==symbol
                    && l.period==period
                    && (!by_id
                        || l.security_key
                            .as_deref()
                            .or(l.symbol.security_key.as_deref())
                            .is_none_or(|k| key_str.as_deref() == Some(k)))
            }) {leg.completion=None;}
            st.frozen_work_ref=crate::candle_due::freeze_work(root,&(&plan,&legs))?;
            if let Some(d)=&mut st.denominator {d.coordinates_count=legs.len();d.coordinates_hash=crate::calendar_contract::hash(&serde_json::to_vec(&legs)?);}
            st.next_leg=0;parallel_update::project(&mut st,&legs);
        }
        parallel_update::retire_coordinate_journals(root,&st,&symbol,Some(period.as_str()))?;
        parallel_update::sync_isolated_summary(&mut st);
        crate::backfill_util::write_atomic(&native_update_path(root,periods),&serde_json::to_string(&st)?)?;
    }
    Ok(())
}

/// BT #150: clear the preserved basis-change row when period-reset reception
/// finishes. Other isolated failures are untouched.
pub(crate) fn finish_period_reset(root: &str, coordinate: &str) -> Result<()> {
    crate::candle_trash::checkpoint_scope(|| {
        let parts: Vec<_> = coordinate.split('/').collect();
        let period = match parts.as_slice() {
            ["candle-store", "us", "by-id", period, _] => *period,
            ["candle-store", "us", period, _] => *period,
            _ => return Ok(()),
        };
        let periods = matches!(period, "W" | "M" | "Y");
        if !native_update_path(root, periods).try_exists()? {
            return Ok(());
        }
        let target = Path::new(root).join(coordinate);
        let (symbol, by_id) = match parts.as_slice() {
            ["candle-store", "us", "by-id", _, file] => (file.trim_end_matches(".csv"), true),
            ["candle-store", "us", _, file] => (file.trim_end_matches(".csv"), false),
            _ => return Ok(()),
        };
        let mut st = checked_update_state(root, periods)?;
        let before = st.isolated.len();
        st.isolated.retain(|_, item| {
            let matching = leg_collection_csv_path(root, &item.leg)
                .is_some_and(|path| path == target)
                || (!by_id
                    && item.leg.symbol.symbol == symbol
                    && item.leg.period == period);
            !(matching
                && (item.state.basis_change.is_some()
                    || item.state.last_error_class == "period_reset_receiving"))
        });
        if st.isolated.len() != before {
            parallel_update::sync_isolated_summary(&mut st);
            crate::backfill_util::write_atomic(
                &native_update_path(root, periods),
                &serde_json::to_string(&st)?,
            )?;
        }
        Ok(())
    })
}

pub(crate) fn retire_coordinate(root: &str, coordinate: &str) -> Result<()> {
    let (symbol, _, _, _) = resolve_us_reset_coordinate(root, coordinate, None)?;
    let symbol = symbol.as_str();
    if progress_path(root).try_exists()? { let _:UsProgress=serde_json::from_slice(&std::fs::read(progress_path(root))?)?; }
    if completion_snapshot_path(root).try_exists()? { read_completion_snapshot(&completion_snapshot_path(root))?; }
    if completion_journal_path(root).try_exists()? { replay_completion_journal(&completion_journal_path(root),&mut CompletionSnapshot::default())?; }
    let mut progress = load_progress(root); scrub_retired_progress(root, &mut progress)?;
    {
        let _io = COMPLETION_LEDGER_IO.lock().unwrap();
        write_completion_snapshot_unlocked(root,&progress)?;
        // The fallback snapshot must not resurrect the removed keys either.
        std::fs::copy(completion_snapshot_path(root), completion_snapshot_backup_path(root))?;
        std::fs::File::open(completion_snapshot_backup_path(root))?.sync_all()?;
    }
    // A retired symbol cannot stay in a future frozen minute seed reference.
    if let Some(reference) = progress.minute_cohort_manifest_ref.as_deref() {
        let catalog = read_universe_manifest(root)?;
        if minute_cohort::resolve(root,reference,&catalog)?.iter().any(|s| s.symbol==symbol) { progress.minute_cohort_manifest_ref=None; }
    }
    save_progress(root,&progress);
    for periods in [false,true] {
        if !native_update_path(root,periods).try_exists()? { continue; }
        let mut st = checked_update_state(root,periods)?;
        scrub_retired_update(root,&mut st)?;
        parallel_update::retire_journals(root,&st,symbol)?;
        crate::backfill_util::write_atomic(&native_update_path(root,periods),&serde_json::to_string(&st)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod c4_f1_tests {
    use super::*;
    #[test]
    fn c4_f1_ticker_period_retirement_preserves_other_symbols() {
        let root_dir = crate::test_temp::TestTempDir::new("c4-f1");
        let root = root_dir.to_path_buf();
        let root = root.to_str().unwrap();
        let directory = Path::new(root).join("shared/candle-trash");
        std::fs::create_dir_all(&directory).unwrap();
        let mut record = serde_json::json!({"id":"trash-test","market":"us","symbol":"D","coordinates":[],
            "deleted_at":"2026-10-01T00:00:00Z","expires_at":"2026-10-08T00:00:00Z",
            "retired_at":"2026-10-09T00:00:00Z","state":"deleted"});
        let path = directory.join("us-D.json");
        std::fs::write(&path, record.to_string()).unwrap();
        let mut progress = UsProgress { completed: HashSet::from(["us:D:D".into(),"us:AAPL:D".into(),"us:AAPL:W".into()]), ..Default::default() };
        scrub_retired_progress(root, &mut progress).unwrap();
        assert_eq!(progress.completed, HashSet::from(["us:AAPL:D".into(),"us:AAPL:W".into()]));
        let mut update = UsUpdateState::default();
        update.journal.settled = BTreeMap::from([("us:regular:D:D:2026-10-01".into(),true),("us:regular:AAPL:D:2026-10-01".into(),true)]);
        update.failed_cold = vec!["D".into(),"AAPL".into()];
        update.failed_legs = vec!["us:regular:D:D:2026-10-01".into(),"us:regular:AAPL:D:2026-10-01".into()];
        scrub_retired_update(root, &mut update).unwrap();
        assert_eq!(update.journal.settled.keys().cloned().collect::<Vec<_>>(), vec!["us:regular:AAPL:D:2026-10-01"]);
        assert_eq!(update.failed_cold, vec!["AAPL"]);
        assert_eq!(update.failed_legs, vec!["us:regular:AAPL:D:2026-10-01"]);
        assert_eq!(checkpoint_symbol("AAPL:D"), Some("AAPL"));
        record["state"] = serde_json::json!("restored");
        std::fs::write(&path, record.to_string()).unwrap();
        assert!(crate::candle_trash::retired_symbols(root,"invalid-start").unwrap().is_empty());
        assert!(crate::candle_trash::retired_symbols(root,"2026-10-01T00:00:00Z").unwrap().contains("D"));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod bt137_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn state_for(root: &str, url: &str) -> Arc<EngineState> {
        Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(url)),
            candle_ingestion: Arc::new(crate::candle_ingestion::CandleIngestionService::open(root).unwrap()),
            data_root: root.to_owned(),
            gateway_internal_url: url.to_owned(),
            backtest_jobs: crate::backtester::JobStore::new(),
        })
    }

    /// `/v2/capabilities` answers after `caps_delay_ms`; `/v2/execute` after `exec_delay_ms`.
    async fn serve(caps_delay_ms: u64, exec_delay_ms: u64, date: String, caps: Arc<AtomicUsize>, calls: Arc<AtomicUsize>)
        -> (String, tokio::task::JoinHandle<()>)
    {
        let tr = collection_tr("D");
        let (out_block, out_rows) = (format!("{tr}OutBlock"), format!("{tr}OutBlock1"));
        let app = axum::Router::new()
            .route("/v2/capabilities", axum::routing::get(move || {
                let caps = caps.clone();
                async move {
                    caps.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(caps_delay_ms)).await;
                    axum::Json(serde_json::json!({"key_pool":"v1","trs":{ tr: {"healthy_keys":2,"unique_keys":2}}}))
                }
            }))
            .route("/v2/execute", axum::routing::post(move |_: axum::Json<serde_json::Value>| {
                let (calls, date) = (calls.clone(), date.clone());
                let (out_block, out_rows) = (out_block.clone(), out_rows.clone());
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(exec_delay_ms)).await;
                    axum::Json(serde_json::json!({"status":200,"headers":{"tr_cont":"N"},
                        "payload":{"rsp_cd":"00000", out_block: {}, out_rows: [
                            {"date":date,"open":100,"high":110,"low":90,"close":105,"volume":1}]},
                        "attempts":1,"result":"success","outcome_unknown":false}))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        (url, tokio::spawn(async move { axum::serve(listener, app).await.unwrap() }))
    }

    fn seed(root: &str, symbols: &[&str]) {
        crate::collection_targets::test_admit(root, &[], symbols);
        save_update_state(root, &UsUpdateState {
            daily_retries: symbols.iter().map(|s| UsDailyRetry {
                symbol: (*s).into(), exchcd: "82".into(), exchange: "NAS".into(),
                trading_date: "2099-01-02".into(), retry_at: "2000-01-01T00:00:00Z".into(),
                ..Default::default()
            }).collect(),
            ..Default::default()
        });
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn bt137_daily_retry_parallel_health_refresh_does_not_deadlock_and_honors_shutdown() {
        let _gate = crate::test_update_gate::us().await;
        // (a) Capabilities answers slowly and the 1s TTL lapses while the two
        // workers run: every retry must still complete exactly once.
        {
            let root_dir = crate::test_temp::TestTempDir::new("bt137-retry-parallel");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            seed(&root, &["A001", "A002", "A003", "A004"]);
            let (caps, calls) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
            let settled = daily_storage_settled_date(Utc::now().timestamp()).replace('-', "");
            let (url, server) = serve(300, 1300, settled, caps.clone(), calls.clone()).await;
            tokio::time::timeout(
                std::time::Duration::from_secs(30),
                run_due_daily_retries(state_for(&root, &url), 0),
            )
            .await
            .expect("daily retries must not deadlock on the capabilities refresh");
            server.abort();
            assert_eq!(calls.load(Ordering::SeqCst), 4);
            let after = checked_update_state(&root, false).unwrap();
            assert_eq!(after.daily_retries.len(), 4);
            assert!(after.daily_retries.iter().all(|e| e.attempts == 1));
            assert!(!after.daily_retry_running);
            assert_eq!(crate::candle_store::collection_gate::control(&root, "status").unwrap()["us_campaigns"], 0);
        }
        // (b) Shutdown while capabilities is still pending ends the run at once,
        // not after the 2s request timeout.
        {
            let root_dir = crate::test_temp::TestTempDir::new("bt137-retry-shutdown");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            seed(&root, &["B001", "B002"]);
            let (caps, calls) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
            let (url, server) = serve(60_000, 10, "20990102".into(), caps.clone(), calls.clone()).await;
            let run = tokio::spawn(run_due_daily_retries(state_for(&root, &url), 0));
            while caps.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            crate::candle_store::collection_gate::begin_shutdown(&root);
            // End to end may include the durable checkpoint flush, so keep the
            // overall bound generous and decide via the deterministic branch
            // counters: shutdown must win the capabilities wait, and the
            // capabilities-result (2s timeout) path must not be taken.
            tokio::time::timeout(
                std::time::Duration::from_secs(30),
                run,
            )
            .await
            .expect("shutdown must end the run promptly")
            .unwrap();
            let shutdown_exits = DAILY_RETRY_SHUTDOWN_SELECT_EXITS
                .lock()
                .unwrap()
                .get(&root)
                .copied()
                .unwrap_or(0);
            let capabilities_exits = DAILY_RETRY_CAPABILITIES_RESULT_EXITS
                .lock()
                .unwrap()
                .get(&root)
                .copied()
                .unwrap_or(0);
            assert_eq!(shutdown_exits, 1, "shutdown select branch must end the run");
            assert_eq!(capabilities_exits, 0, "capabilities timeout path must not be taken");
            assert_eq!(crate::candle_store::collection_gate::control(&root, "status").unwrap()["us_campaigns"], 0);
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            server.abort();
        }
    }
}

#[cfg(test)]
mod bt154_us_reset_tests {
    use super::*;
    use crate::candle_store::UpdateCoordinateState;

    fn us_leg(symbol: &str, security_key: Option<String>) -> UpdateLeg {
        let key_str = security_key.clone();
        UpdateLeg {
            symbol: UsSymbol {
                security_key: key_str,
                symbol: symbol.into(),
                exchcd: "82".into(),
                exchange: "NAS".into(),
                active: true,
                source: vec!["fixture".into()],
                extra: Default::default(),
            },
            period: "D".into(),
            security_key,
            tier: UpdateTier::Cold,
            daily_back_days: 30,
            target_date: "2026-09-04".into(),
            bucket_id: "2026-09-04".into(),
            completion: None,
        }
    }

    fn write_basis_isolated(root: &str, leg: UpdateLeg) -> String {
        let id = incremental::key(&leg);
        let item = incremental::Isolation {
            leg,
            state: UpdateCoordinateState {
                market: "us".into(),
                venue: "regular".into(),
                symbol: "C00".into(),
                timeframe: "D".into(),
                bucket_id: "2026-09-04".into(),
                basis_change: Some(crate::basis_change::BasisChange {
                    detected_at: "2026-09-04T01:00:00Z".into(),
                    reference_bucket: Some("2026-09-04".into()),
                    ratio: Some(0.99),
                    issue_kind: Some("basis_other".into()),
                }),
                last_error_class: "basis_mismatch".into(),
                last_error: "basis_mismatch: LS adjusted-price overlap close differs".into(),
                coverage_state: crate::candle_store::UpdateCoverageState::MissingRetryable,
                execution_state: crate::candle_store::UpdateExecutionState::Settled,
                resolved_at: None,
                was_isolated: true,
                ..Default::default()
            },
            due: None,
            denominator: None,
            supply_windows: Vec::new(),
            busy_retry_count: 0,
            busy_provider_error: None,
            busy_provider_retry_at: None,
            policy_retired_execution: None,
            minute_resume: None,
        };
        let mut st = UsUpdateState::default();
        st.isolated.insert(id.clone(), item);
        crate::backfill_util::write_atomic(
            &native_update_path(root, false),
            &serde_json::to_string(&st).unwrap(),
        )
        .unwrap();
        id
    }

    fn load_us_state(root: &str) -> UsUpdateState {
        parallel_update::load(root, false).unwrap()
    }

    #[test]
    fn bt150_us_period_reset_preserves_basis_until_finish_and_u10_reset_clears() {
        let dir = crate::test_temp::TestTempDir::new("bt150-us-reset");
        let root = dir.to_str().unwrap();
        let _owner = crate::series_ledger_store::test_owner(root);
        let coordinate = "candle-store/us/D/C00.csv";
        let id = write_basis_isolated(root, us_leg("C00", None));
        assert_eq!(crate::basis_change::load_active_changes(root).len(), 1);

        reset_coordinate_preserving_basis(root, coordinate).unwrap();
        let after = load_us_state(root);
        let held = &after.isolated[&id];
        assert_eq!(held.state.last_error_class, "period_reset_receiving");
        assert_eq!(
            held.state.basis_change.as_ref().unwrap().detected_at,
            "2026-09-04T01:00:00Z"
        );
        let active = crate::basis_change::load_active_changes(root);
        assert_eq!(active.len(), 1);
        assert!(active[0].receiving);

        finish_period_reset(root, coordinate).unwrap();
        let cleared = load_us_state(root);
        assert!(!cleared.isolated.contains_key(&id));
        assert!(crate::basis_change::load_active_changes(root).is_empty());

        // U10 settlement uses the non-preserving reset and clears immediately.
        let id = write_basis_isolated(root, us_leg("C00", None));
        reset_coordinate(root, coordinate).unwrap();
        let cleared = load_us_state(root);
        assert!(!cleared.isolated.contains_key(&id));
        assert!(crate::basis_change::load_active_changes(root).is_empty());
    }

    #[test]
    fn bt150_reset_coordinate_resolves_by_id_key_and_finish_clears_preserved_basis() {
        let dir = crate::test_temp::TestTempDir::new("bt150-us-reset-byid");
        let root = dir.to_str().unwrap();
        let _owner = crate::series_ledger_store::test_owner(root);
        crate::us_ticker_identity::coords::initialize_by_id_layout(root, "generation-1").unwrap();
        let key = crate::us_ticker_identity::UsSecurityKey::issue(
            "C00",
            "NAS",
            Some("0000000001"),
            None,
            None,
            1,
        )
        .unwrap();
        let coordinate = format!("candle-store/us/by-id/D/{}.csv", key.as_str());
        let id = write_basis_isolated(root, us_leg("C00", Some(key.as_str().to_string())));
        reset_coordinate_preserving_basis(root, &coordinate).unwrap();
        let after = load_us_state(root);
        assert!(
            after.isolated.contains_key(&id),
            "by-id key must resolve to symbol C00 for period-reset preservation: {:?}",
            after.isolated.keys().collect::<Vec<_>>()
        );
        assert_eq!(
            after.isolated[&id].state.last_error_class,
            "period_reset_receiving"
        );
        finish_period_reset(root, &coordinate).unwrap();
        let cleared = load_us_state(root);
        assert!(!cleared.isolated.contains_key(&id));
        assert!(crate::basis_change::load_active_changes(root).is_empty());
    }
}

#[cfg(test)]
mod bt170_tests {
    use super::*;
    use crate::candle_store::UpdateCoordinateState;
    use crate::us_ticker_identity::coords::initialize_by_id_layout;
    use crate::us_ticker_identity::identity_map::IdentityRecord;
    use crate::us_ticker_identity::{IdentityMapStore, UsSecurityKey};

    const EWY_KEY: &str = "cik-0000930667__s-S000004258__c-C000011962";
    const EWY_COORDINATE: &str =
        "candle-store/us/by-id/D/cik-0000930667__s-S000004258__c-C000011962.csv";

    fn ewy_key() -> UsSecurityKey {
        UsSecurityKey::issue(
            "EWY",
            "NAS",
            Some("0000930667"),
            Some("S000004258"),
            Some("C000011962"),
            1,
        )
        .unwrap()
    }

    fn register_ewy(root: &str) {
        initialize_by_id_layout(root, "bt170-generation").unwrap();
        let record = IdentityRecord::new(
            "EWY",
            "NAS",
            Some("0000930667"),
            Some("S000004258"),
            Some("C000011962"),
            1,
        )
        .unwrap();
        assert_eq!(record.security_key().as_str(), EWY_KEY);
        IdentityMapStore::new(&crate::us_ticker_identity::coords::identity_dir(root))
            .register(record)
            .unwrap();
    }

    fn us_leg(symbol: &str, security_key: Option<&str>, bucket: &str) -> UpdateLeg {
        UpdateLeg {
            symbol: UsSymbol {
                security_key: security_key.map(str::to_owned),
                symbol: symbol.into(),
                exchcd: "82".into(),
                exchange: "NAS".into(),
                active: true,
                source: vec!["fixture".into()],
                extra: Default::default(),
            },
            period: "D".into(),
            security_key: security_key.map(str::to_owned),
            tier: UpdateTier::Cold,
            daily_back_days: 30,
            target_date: bucket.into(),
            bucket_id: bucket.into(),
            completion: None,
        }
    }

    fn basis_isolation(leg: UpdateLeg) -> incremental::Isolation {
        let symbol = leg.symbol.symbol.clone();
        let bucket = leg.bucket_id.clone();
        incremental::Isolation {
            leg,
            state: UpdateCoordinateState {
                asset: "equity".into(),
                market: "us".into(),
                venue: "regular".into(),
                symbol,
                timeframe: "D".into(),
                bucket_id: bucket,
                basis_change: Some(crate::basis_change::BasisChange {
                    detected_at: "2026-09-04T01:00:00Z".into(),
                    ..Default::default()
                }),
                last_error_class: "basis_mismatch".into(),
                last_error: "basis_mismatch: fixture".into(),
                coverage_state: crate::candle_store::UpdateCoverageState::MissingRetryable,
                execution_state: crate::candle_store::UpdateExecutionState::Settled,
                was_isolated: true,
                ..Default::default()
            },
            due: None,
            denominator: None,
            supply_windows: Vec::new(),
            busy_retry_count: 0,
            busy_provider_error: None,
            busy_provider_retry_at: None,
            policy_retired_execution: None,
            minute_resume: None,
        }
    }

    fn retry(symbol: &str, key: Option<&str>, date: &str) -> UsDailyRetry {
        UsDailyRetry {
            symbol: symbol.into(),
            exchcd: "82".into(),
            exchange: "NAS".into(),
            trading_date: date.into(),
            security_key: key.map(str::to_owned),
            ..Default::default()
        }
    }

    fn write_state(root: &str, items: Vec<incremental::Isolation>, retries: Vec<UsDailyRetry>) -> Vec<String> {
        let mut st = UsUpdateState::default();
        st.campaign_id = "bt170".into();
        st.target_date = "2026-09-04".into();
        let mut ids = Vec::new();
        for item in items {
            let id = incremental::key(&item.leg);
            st.isolated.insert(id.clone(), item);
            ids.push(id);
        }
        st.daily_retries = retries;
        save_update_state(root, &st);
        ids
    }

    fn write_progress_fixture(root: &str) {
        let mut progress = UsProgress::default();
        progress.completed = HashSet::from(["us:EWY:D".into(), "us:AAPL:D".into()]);
        progress.resume_edate = BTreeMap::from([
            ("us:EWY:D".into(), "20260101".into()),
            ("us:AAPL:D".into(), "20260101".into()),
        ]);
        progress.current = "us:EWY:D".into();
        crate::candle_trash::checkpoint_scope(|| {
            write_completion_snapshot_unlocked(root, &progress).unwrap();
        });
        crate::backfill_util::write_atomic(
            &progress_path(root),
            &serde_json::to_string(&progress).unwrap(),
        )
        .unwrap();
    }

    fn assert_cleaned_and_preserved(
        after: &UsUpdateState,
        progress: &UsProgress,
        target_id: &str,
        other_id: &str,
        aapl_id: &str,
        other_key: &str,
    ) {
        assert!(!after.isolated.contains_key(target_id), "target isolated must be cleared");
        assert!(after.isolated.contains_key(other_id), "other life isolated must survive");
        assert!(after.isolated.contains_key(aapl_id), "other symbol isolated must survive");
        assert!(
            after.daily_retries.iter().all(|r| r.security_key.as_deref() != Some(EWY_KEY)),
            "target life retry must be cleared"
        );
        assert!(
            after.daily_retries.iter().any(|r| r.security_key.as_deref() == Some(other_key)),
            "other life retry for the same ticker must survive"
        );
        assert!(after.daily_retries.iter().any(|r| r.symbol == "AAPL"));
        assert!(!progress.completed.contains("us:EWY:D"));
        assert!(progress.completed.contains("us:AAPL:D"));
        assert!(!progress.resume_edate.contains_key("us:EWY:D"));
        assert!(progress.resume_edate.contains_key("us:AAPL:D"));
    }

    #[test]
    fn bt170_us_cik_by_id_reset_and_preserve_basis_resolve_from_identity_map() {
        let dir = crate::test_temp::TestTempDir::new("bt170-cik-reset");
        let root = dir.to_str().unwrap();
        let _owner = crate::series_ledger_store::test_owner(root);
        register_ewy(root);
        let key = ewy_key();
        assert_eq!(key.as_str(), EWY_KEY);
        assert_eq!(key.symbol(), None);
        let other_key = UsSecurityKey::issue(
            "EWY",
            "NAS",
            Some("0000930667"),
            Some("S000004258"),
            Some("C000011963"),
            1,
        )
        .unwrap();
        let items = || {
            vec![
                basis_isolation(us_leg("EWY", Some(EWY_KEY), "2026-09-04")),
                basis_isolation(us_leg("EWY", Some(other_key.as_str()), "2026-09-04")),
                basis_isolation(us_leg("AAPL", None, "2026-09-04")),
            ]
        };
        let retries = || {
            vec![
                retry("EWY", Some(EWY_KEY), "2026-09-04"),
                retry("EWY", Some(other_key.as_str()), "2026-09-04"),
                retry("AAPL", None, "2026-09-04"),
            ]
        };
        let ids = write_state(root, items(), retries());
        let (target_id, other_id, aapl_id) = (&ids[0], &ids[1], &ids[2]);
        write_progress_fixture(root);

        reset_coordinate_preserving_basis(root, EWY_COORDINATE).unwrap();
        let after = parallel_update::load(root, false).unwrap();
        assert!(after.isolated.contains_key(target_id));
        assert_eq!(
            after.isolated[target_id].state.last_error_class,
            "period_reset_receiving"
        );
        assert!(after.isolated.contains_key(other_id));
        assert!(after.isolated.contains_key(aapl_id));
        assert!(
            after.daily_retries.iter().all(|r| r.security_key.as_deref() != Some(EWY_KEY)),
            "period reset must clear the target life daily retry"
        );
        assert!(after
            .daily_retries
            .iter()
            .any(|r| r.security_key.as_deref() == Some(other_key.as_str())));
        assert!(after.daily_retries.iter().any(|r| r.symbol == "AAPL"));
        let progress = load_progress(root);
        assert!(!progress.completed.contains("us:EWY:D"));
        assert!(progress.completed.contains("us:AAPL:D"));
        assert!(!progress.resume_edate.contains_key("us:EWY:D"));
        assert!(progress.resume_edate.contains_key("us:AAPL:D"));
        finish_period_reset(root, EWY_COORDINATE).unwrap();
        assert!(!parallel_update::load(root, false).unwrap().isolated.contains_key(target_id));

        write_state(root, items(), retries());
        write_progress_fixture(root);
        reset_coordinate_for_symbol(root, EWY_COORDINATE, Some("EWY")).unwrap();
        let after = parallel_update::load(root, false).unwrap();
        let progress = load_progress(root);
        assert_cleaned_and_preserved(&after, &progress, target_id, other_id, aapl_id, other_key.as_str());

        write_state(root, items(), retries());
        write_progress_fixture(root);
        reset_coordinate(root, EWY_COORDINATE).unwrap();
        let after = parallel_update::load(root, false).unwrap();
        let progress = load_progress(root);
        assert_cleaned_and_preserved(&after, &progress, target_id, other_id, aapl_id, other_key.as_str());

        retire_coordinate(root, EWY_COORDINATE).unwrap();
    }

    #[test]
    fn bt170_us_cik_by_id_reset_fails_closed_on_unknown_key_or_symbol_mismatch() {
        let dir = crate::test_temp::TestTempDir::new("bt170-cik-closed");
        let root = dir.to_str().unwrap();
        let _owner = crate::series_ledger_store::test_owner(root);
        register_ewy(root);
        let unknown = UsSecurityKey::issue(
            "ZZZ",
            "NAS",
            Some("0000930668"),
            Some("S000004259"),
            Some("C000011963"),
            1,
        )
        .unwrap();
        assert_eq!(unknown.symbol(), None);
        let unknown_coordinate = format!("candle-store/us/by-id/D/{}.csv", unknown.as_str());
        let error = reset_coordinate(root, &unknown_coordinate).unwrap_err();
        assert!(
            error.to_string().contains("US reset by-id symbol unavailable"),
            "{error}"
        );
        let error = reset_coordinate_for_symbol(root, &unknown_coordinate, Some("ZZZ")).unwrap_err();
        assert!(
            error.to_string().contains("US reset by-id symbol unavailable"),
            "{error}"
        );
        let error = retire_coordinate(root, &unknown_coordinate).unwrap_err();
        assert!(
            error.to_string().contains("US reset by-id symbol unavailable"),
            "{error}"
        );

        let error = reset_coordinate_for_symbol(root, EWY_COORDINATE, Some("AAPL")).unwrap_err();
        assert!(error.to_string().contains("mismatch"), "{error}");
        let id = write_state(
            root,
            vec![basis_isolation(us_leg("EWY", Some(EWY_KEY), "2026-09-04"))],
            vec![],
        )
        .pop()
        .unwrap();
        reset_coordinate_for_symbol(root, EWY_COORDINATE, Some("ewy")).unwrap();
        assert!(!parallel_update::load(root, false).unwrap().isolated.contains_key(&id));

        let fallback = UsSecurityKey::issue("AAPL", "NAS", None, None, None, 1).unwrap();
        assert_eq!(fallback.as_str(), "fb__exch-NAS__sym-AAPL__g-001");
        assert_eq!(fallback.symbol().as_deref(), Some("AAPL"));
        let fallback_coordinate = format!("candle-store/us/by-id/D/{}.csv", fallback.as_str());
        let id = write_state(
            root,
            vec![basis_isolation(us_leg("AAPL", Some(fallback.as_str()), "2026-09-04"))],
            vec![],
        )
        .pop()
        .unwrap();
        reset_coordinate_for_symbol(root, &fallback_coordinate, Some("aapl")).unwrap();
        assert!(!parallel_update::load(root, false).unwrap().isolated.contains_key(&id));
        let error = reset_coordinate_for_symbol(root, &fallback_coordinate, Some("EWY")).unwrap_err();
        assert!(error.to_string().contains("US reset by-id"), "{error}");
    }
}

#[cfg(test)]
mod bt_ui_tests {
    use super::*;
    use crate::candle_store::{UpdateCoverageState, UpdateExecutionState};

    fn bt_ui_leg(symbol: &str) -> UpdateLeg {
        UpdateLeg {
            symbol: UsSymbol {
                security_key: None,
                symbol: symbol.into(),
                exchcd: "82".into(),
                exchange: "NAS".into(),
                active: true,
                source: vec!["fixture".into()],
                extra: BTreeMap::new(),
            },
            period: "D".into(),
            security_key: None,
            tier: UpdateTier::Hot,
            daily_back_days: 1,
            target_date: "2026-09-04".into(),
            bucket_id: "D:2026-09-04".into(),
            completion: None,
        }
    }

    fn bt_ui_item(symbol: &str, tier: UpdateTier, coverage: UpdateCoverageState) -> incremental::Isolation {
        let mut leg = bt_ui_leg(symbol);
        leg.tier = tier;
        let mut st = UsUpdateState::default();
        st.campaign_id = "bt-ui-01".into();
        let mut item = incremental::fresh(&st, &leg);
        item.state.campaign_id = "bt-ui-01".into();
        item.state.execution_state = UpdateExecutionState::Settled;
        item.state.coverage_state = coverage;
        if !coverage.is_complete() {
            item.state.last_error_class = "provider_transient".into();
        }
        item.state.was_isolated = true;
        item
    }

    fn bt_ui_basis_item(symbol: &str, coverage: UpdateCoverageState) -> incremental::Isolation {
        let mut item = bt_ui_item(symbol, UpdateTier::Hot, coverage);
        item.state.basis_change = Some(crate::basis_change::BasisChange {
            detected_at: "2026-09-04T01:00:00Z".into(),
            reference_bucket: Some("2026-09-04".into()),
            ratio: Some(0.99),
            issue_kind: Some("basis_other".into()),
        });
        item.state.last_error_class = "basis_mismatch".into();
        item
    }

    fn bt_ui_state(
        root: &str,
        symbols: &[&str],
        items: Vec<incremental::Isolation>,
        unresolved_count: usize,
    ) -> UsUpdateState {
        let legs: Vec<UpdateLeg> = symbols.iter().map(|s| bt_ui_leg(s)).collect();
        let plan = UpdatePlan {
            hot: Vec::new(),
            retry: Vec::new(),
            cold: Vec::new(),
            boundary_cold: Vec::new(),
            cold_total: 0,
            rotation_days: 0,
        };
        let manifest = serde_json::to_string(&(&plan, &legs)).unwrap();
        let reference = crate::calendar_contract::hash(manifest.as_bytes());
        let dir = Path::new(root).join("candle-store/update-campaigns");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{reference}.json")), manifest).unwrap();
        let mut st = UsUpdateState::default();
        st.campaign_id = "bt-ui-01".into();
        st.target_date = "2026-09-04".into();
        st.started_at = "2026-09-04T01:00:00Z".into();
        st.started_at_et = et_wall_clock(1_788_480_000);
        st.updated_at = "2026-09-04T10:00:00+09:00".into();
        st.legs_total = legs.len();
        st.next_leg = 0;
        st.done = 0;
        st.unresolved_count = unresolved_count;
        st.denominator = Some(crate::candle_due::Denominator {
            frozen_at: "2026-09-04T01:00:00Z".into(),
            universe_hash: "a".repeat(64),
            roster_hashes: BTreeMap::new(),
            listing_validity_hash: "b".repeat(64),
            coordinates_hash: crate::calendar_contract::hash(
                &serde_json::to_vec(&legs).unwrap(),
            ),
            coordinates_count: legs.len(),
        });
        st.frozen_work_ref = reference;
        for item in items {
            st.isolated.insert(incremental::key(&item.leg), item);
        }
        st
    }

    fn bt_ui_write_direct(root: &str, st: &UsUpdateState) {
        crate::backfill_util::write_atomic(
            &native_update_path(root, false),
            &serde_json::to_string(st).unwrap(),
        )
        .unwrap();
    }

    fn bt_ui_summary(root: &str) -> serde_json::Value {
        crate::ingestion_observability::campaign_summary_for_test(root, "us_incremental")
    }

    fn bt_ui_retire_symbol(root: &str, symbol: &str) {
        let directory = Path::new(root).join("shared/candle-trash");
        std::fs::create_dir_all(&directory).unwrap();
        let record = serde_json::json!({
            "id": format!("bt-ui-01-{symbol}"),
            "market": "us",
            "symbol": symbol,
            "coordinates": [],
            "deleted_at": "2026-09-05T00:00:00Z",
            "expires_at": "2026-09-12T00:00:00Z",
            "retired_at": "2026-09-05T00:00:00Z",
            "state": "deleted"
        });
        std::fs::write(
            directory.join(format!("us-{symbol}.json")),
            record.to_string(),
        )
        .unwrap();
    }

    #[test]
    fn bt_ui_01_reset_and_retire_keep_unresolved_count_synced_for_observability() {
        let dir = crate::test_temp::TestTempDir::new("bt-ui-01");
        let root = dir.to_str().unwrap();
        let _owner = crate::series_ledger_store::test_owner(root);

        // ① Ordinary reset removes one unresolved isolated item; observability
        // must see the refreshed count and remain available (fail-closed intact).
        let state = bt_ui_state(
            root,
            &["AAPL", "MSFT"],
            vec![
                bt_ui_item("AAPL", UpdateTier::Hot, UpdateCoverageState::MissingRetryable),
                bt_ui_item("MSFT", UpdateTier::Hot, UpdateCoverageState::MissingRetryable),
            ],
            2,
        );
        bt_ui_write_direct(root, &state);
        assert_eq!(bt_ui_summary(root)["availability"], "available");
        reset_coordinate(root, "candle-store/us/D/AAPL.csv").unwrap();
        let after = checked_update_state(root, false).unwrap();
        assert_eq!(after.isolated.len(), 1);
        assert_eq!(after.unresolved_count, 1);
        let summary = bt_ui_summary(root);
        assert_eq!(summary["availability"], "available", "{summary}");
        assert!(summary["reason"].is_null(), "{summary}");

        // ① Period reset preserving a basis item makes it unresolved; the
        // summary count must still match the retained isolated entries.
        let state = bt_ui_state(
            root,
            &["AAPL", "MSFT"],
            vec![
                bt_ui_basis_item("AAPL", UpdateCoverageState::CompleteLs),
                bt_ui_item("MSFT", UpdateTier::Hot, UpdateCoverageState::MissingRetryable),
            ],
            1,
        );
        bt_ui_write_direct(root, &state);
        assert_eq!(bt_ui_summary(root)["availability"], "available");
        reset_coordinate_preserving_basis(root, "candle-store/us/D/AAPL.csv").unwrap();
        let after = checked_update_state(root, false).unwrap();
        let preserved = after
            .isolated
            .values()
            .find(|item| item.leg.symbol.symbol == "AAPL")
            .expect("basis item preserved");
        assert_eq!(preserved.state.last_error_class, "period_reset_receiving");
        assert_eq!(after.unresolved_count, 2);
        let summary = bt_ui_summary(root);
        assert_eq!(summary["availability"], "available", "{summary}");

        // ② Retiring an unresolved symbol scrubs isolated and syncs the count.
        let state = bt_ui_state(
            root,
            &["AAPL", "MSFT"],
            vec![
                bt_ui_item("AAPL", UpdateTier::Hot, UpdateCoverageState::MissingRetryable),
                bt_ui_item("MSFT", UpdateTier::Hot, UpdateCoverageState::MissingRetryable),
            ],
            2,
        );
        bt_ui_write_direct(root, &state);
        bt_ui_retire_symbol(root, "AAPL");
        retire_coordinate(root, "candle-store/us/D/AAPL.csv").unwrap();
        let after = checked_update_state(root, false).unwrap();
        assert_eq!(after.isolated.len(), 1);
        assert_eq!(after.isolated.values().next().unwrap().leg.symbol.symbol, "MSFT");
        assert_eq!(after.unresolved_count, 1);
        let summary = bt_ui_summary(root);
        assert_eq!(summary["availability"], "available", "{summary}");

        // ③ save_update_state preserves an un-scrubbed input round-trip, while
        // the production daily-retry persistence entry point refreshes stale
        // unresolved_count/failed_cold from the isolated ledger so
        // ingestion_observability is available again.
        let dir3 = crate::test_temp::TestTempDir::new("bt-ui-01-daily-retry");
        let root3 = dir3.to_str().unwrap();
        let _owner3 = crate::series_ledger_store::test_owner(root3);
        let mut state = bt_ui_state(
            root3,
            &["AAPL", "MSFT"],
            vec![bt_ui_item(
                "MSFT",
                UpdateTier::Cold,
                UpdateCoverageState::MissingRetryable,
            )],
            99,
        );
        state.failed_cold = vec!["STALE".into()];
        save_update_state(root3, &state);
        let preserved = checked_update_state(root3, false).unwrap();
        assert_eq!(preserved.unresolved_count, 99);
        assert_eq!(preserved.failed_cold, vec!["STALE"]);
        revive_exhausted_busy_daily_retries(root3, Utc::now().timestamp()).unwrap();
        let after = checked_update_state(root3, false).unwrap();
        assert_eq!(after.unresolved_count, 1);
        assert_eq!(after.failed_cold, vec!["MSFT"]);
        let summary = bt_ui_summary(root3);
        assert_eq!(summary["availability"], "available", "{summary}");

        // ④ A directly corrupted on-disk count is still rejected closed.
        let mut state = bt_ui_state(
            root,
            &["AAPL", "MSFT"],
            vec![bt_ui_item(
                "AAPL",
                UpdateTier::Hot,
                UpdateCoverageState::MissingRetryable,
            )],
            1,
        );
        bt_ui_write_direct(root, &state);
        assert_eq!(bt_ui_summary(root)["availability"], "available");
        state.unresolved_count = 7;
        bt_ui_write_direct(root, &state);
        let corrupted = bt_ui_summary(root);
        assert_ne!(corrupted["availability"], "available", "{corrupted}");
        assert_eq!(corrupted["reason"], "inconsistent_checkpoint", "{corrupted}");
    }
}
