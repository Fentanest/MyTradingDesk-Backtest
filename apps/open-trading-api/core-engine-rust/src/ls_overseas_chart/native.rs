use super::*;

/// LS 가 **"이 종목/구간에 자료가 없다"**고 답한 빈 결과인가(실패로 인한 0행이 아니라).
/// `genuine_empty` 는 `ls_rest` 가 IGW40011/0행 응답에서 세운다.
pub(crate) fn is_genuine_empty(data: &ChartResult) -> bool {
    data.fetch.candles.is_empty() && data.fetch.genuine_empty
}

// --- 스토어(과거) + LS(오늘) 조립 -------------------------------------------

/// 스토어 파일이 갖고 있는 사실. **파일을 통째로 읽지 않는다** —
/// [`crate::us_candle_store::coverage`] 가 첫 줄과 꼬리 4KB 만 본다.
///
/// 스토어를 쓰기로 결정하기 **전에** 부른다. 쓰든 안 쓰든 "이 종목을 어디까지
/// 팠나"는 응답이 말해야 하는 사실이고(요구 3), 그것을 스토어 사용 여부 뒤에
/// 숨기면 적재가 얕은 종목이 LS 폴백에 가려 영영 안 보인다.
#[derive(Clone, Default)]
pub(crate) struct StoreFacts {
    /// 실제로 읽어 낼 파일의 주기. 요청 타임프레임과 다를 수 있다(3m → 1m 집계).
    pub(crate) period: String,
    /// 가장 오래된 봉 / 가장 최신 봉의 현지(ET) 날짜 YYYYMMDD.
    pub(crate) from: String,
    pub(crate) to: String,
}

pub(crate) fn store_facts(data_root: &str, symbol: &str, timeframe: &str) -> StoreFacts {
    let Some(period) = crate::us_candle_store::backing_period(data_root, symbol, timeframe) else {
        return StoreFacts::default();
    };
    let (from, to) =
        crate::us_candle_store::coverage(data_root, &period, symbol).unwrap_or_default();
    StoreFacts { period, from, to }
}

/// 스토어 봉 + 라이브 봉을 **ts 키**로 병합(라이브 우선). 분봉 전용 —
/// 두 소스가 같은 `interval_start` 규약이라 ts 가 같으면 같은 봉이다.
pub(crate) fn merge_minute_by_ts(
    store: Vec<OverseasCandle>,
    live: Vec<OverseasCandle>,
) -> Vec<OverseasCandle> {
    let mut map: std::collections::BTreeMap<i64, OverseasCandle> =
        std::collections::BTreeMap::new();
    for c in store {
        map.insert(c.ts, c);
    }
    for c in live {
        map.insert(c.ts, c); // 오늘 봉이 스토어를 덮고 확장한다
    }
    map.into_values().collect()
}

/// 스토어 봉 + 라이브 봉을 **캘린더 버킷 키**로 병합(라이브 우선). 일봉 계열 전용.
///
/// ts 키를 쓰지 않는 이유는 국장 `series_fetch::merge_store_and_live_daily` 와 같다:
/// W/M/Y 는 진행 중 버킷이 날마다 다른 ts 로 오므로 ts 로만 보면 같은 주가 두 봉으로
/// 남는다. 미장 g3204 의 W/M/Y 스탬프 규약은 아직 미검증이라, 버킷 키로 접으면
/// 어느 규약이든(버킷 시작/마지막 거래일) 중복이 생기지 않는다.
pub(crate) fn merge_daily_by_bucket(
    store: Vec<OverseasCandle>,
    live: Vec<OverseasCandle>,
    period: &str,
) -> Vec<OverseasCandle> {
    if live.is_empty() {
        return store;
    }
    let timeframe = crate::series_fetch::normalize_signal_timeframe(period);
    let live_buckets: std::collections::HashSet<(i32, u32, u32)> = live
        .iter()
        .filter_map(|c| crate::series_fetch::calendar_bucket_key(c.ts, &timeframe))
        .collect();
    let mut out: Vec<OverseasCandle> = store
        .into_iter()
        .filter(|c| {
            crate::series_fetch::calendar_bucket_key(c.ts, &timeframe)
                .is_none_or(|k| !live_buckets.contains(&k))
        })
        .collect();
    out.extend(live);
    out.sort_by_key(|c| c.ts);
    out.dedup_by_key(|c| c.ts);
    out
}

/// 응답 본문 조립 — 확정 과거는 스토어-only, LS는 오늘 leg 전용이다.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn build_chart(
    state: &Arc<EngineState>,
    ls: Option<&crate::ls_rest::LsAuth>,
    symbol: &str,
    exchcd: &'static str,
    period: &'static str,
    ncnt: Option<u32>,
    edate: &str,
    days_arg: Option<u32>,
    include_today: bool,
    budget: std::time::Duration,
    live_override: Option<OverseasChartFetch>,
) -> Result<ChartResult, String> {
    let now = chrono::Utc::now().timestamp();
    // UC-3: 이 조회가 이미 받은 API 응답(또는 대조 전 반환 사유)만 넘긴다 — 추가 호출
    // 없음(G2). 비교·journal·재수집은 별도 task 라 응답을 막지 않는다.
    let reconcile = |timeframe: &str,
                     api: Option<crate::us_chart_reconcile::ApiRows>,
                     store_error: Option<String>| {
        crate::us_chart_reconcile::dispatch(
            state,
            crate::us_chart_reconcile::Observation {
                symbol: symbol.to_string(),
                exchcd: exchcd.to_string(),
                timeframe: timeframe.to_string(),
                api,
                store_error,
                now,
            },
        );
    };
    let intraday = crate::intraday_adapter::begin_us(&state.data_root, edate, days_arg, ncnt, now);
    let history_snapshot = {
        let data_root = state.data_root.clone();
        tokio::task::spawn_blocking(move || {
            crate::historical_reader::HistoricalAuthorityProof::capture(&data_root)
                .map(crate::historical_reader::HistoricalReadSnapshot::new)
        })
        .await
        .map_err(|error| format!("historical_authority_unavailable: {error}"))?
        .map(Arc::new)
        .map_err(|error| format!("historical_authority_unavailable: {error}"))?
    };

    match ncnt {
        Some(n) => {
            let days = normalize_minute_days(days_arg, n);
            let known_closed = known_us_closed_dates(&state.data_root);
            let range = minute_range_plan(edate, days, include_today, now, &known_closed)?;
            // 하한은 넉넉하게 잡는다 — 주말·연휴 때문에 캘린더 일수와 거래일 수가
            // 어긋나므로 LS에는 넓게 요청한다. 이 값은 provider walk 경계일 뿐
            // **필수 스토어 범위가 아니다** — 그 범위는 `range.history_read_from`이다.
            // 그리고 `sdate == edate` 는 절대 만들지 않는다: LS 는 그 축약형을
            // "하한 없음"으로 해석해 날짜 범위를 무시하고 최신부터 통째로 준다
            // (국장 실측 근거는 series_fetch::bucket_start_yyyymmdd 주석).
            let sdate = us_session::shift_yyyymmdd(edate, -(days as i64 * 2 + 5));
            let max_pages = minute_max_pages(n, days);
            let timeframe = format!("{n}m");
            // 커버리지 조회는 스토어를 이번에 쓸지와 **무관하게** 한다 — 첫 줄 +
            // 꼬리 4KB 만 읽는 값싼 호출이고(`us_candle_store::coverage`), "이 종목을
            // 어디까지 팠나"는 응답이 언제나 말해야 하는 사실이다.
            let facts = store_facts(&state.data_root, symbol, &timeframe);
            let (store_from, store_to) = (facts.from.clone(), facts.to.clone());
            let history_floor_ts = range
                .history_read_from
                .as_deref()
                .map(|date| store_floor_ts(date, true));
            let history_ceil_ts = range
                .history_required_to
                .as_deref()
                .map(|date| store_floor_ts(&us_session::shift_yyyymmdd(date, 1), true));
            let stored = if minute_store_leg_usable(&range, &store_to) {
                load_us_store_proven_async(
                    state,
                    &history_snapshot,
                    symbol,
                    &timeframe,
                    history_floor_ts,
                    history_ceil_ts,
                )
                .await
                .inspect_err(|error| reconcile(&timeframe, None, Some(error.clone())))?
            } else {
                vec![]
            };
            let completed_history_covered = range.completed_trading_dates.is_empty()
                || (!stored.is_empty()
                    && range.history_read_from.as_deref().is_some_and(|floor| {
                        crate::us_candle_store::timeframe_covers_since(
                            &state.data_root,
                            symbol,
                            &timeframe,
                            floor,
                        )
                    }));
            let decision = minute_leg_decision(
                include_today,
                range.current_requested,
                completed_history_covered,
            );

            if decision == MinuteLegDecision::StoreMiss {
                let request = crate::candle_ingestion::submit_store_miss_async(
                    state.candle_ingestion.clone(),
                    crate::historical_reader::HistoricalKey {
                        asset: crate::historical_reader::AssetClass::EquityUs,
                        market: "us".to_string(),
                        symbol: symbol.to_string(),
                        timeframe: timeframe.clone(),
                        physical_id: None,
                        identity_map_revision: None,
                    },
                    history_floor_ts,
                    history_ceil_ts,
                )
                .await
                .map_err(|error| error.to_string())?;
                let reason = format!(
                    "candle-store range insufficient for {symbol}/{timeframe}; backfill={}",
                    request.idempotency_key
                );
                reconcile(
                    &timeframe,
                    None,
                    Some(format!("store_insufficient: {reason}")),
                );
                return Err(reason);
            }

            // 부분 스토어는 provider 결과와 이어 붙이지 않는다. 앞뒤 사이에 구멍이
            // 생긴 시계열보다 제한된 provider 결과 + `truncated` 고지가 낫다.
            let store_read_rows = stored.len();
            let store_bars: Vec<OverseasCandle> = if completed_history_covered {
                stored
                    .iter()
                    .map(|c| crate::us_candle_store::from_store_candle(c, true))
                    .filter(|c| minute_plan_contains(&range, c))
                    .collect()
            } else {
                Vec::new()
            };
            let store_used = !store_bars.is_empty();

            let mut prov = Provenance {
                source: if store_used { "store" } else { "" }.to_string(),
                store_from,
                store_to,
                store_read_rows,
                store_period: facts.period,
                store_used,
                // 분봉은 창이 곧 요청 폭이다 — `days`(거래일 수)가 미지정이어도
                // 주기별 기본 폭이 있고, 화면은 그 폭만 그린다. 일봉 계열처럼
                // "가진 것 전부"가 기본이 아니므로 언제나 창이 걸린 상태다.
                store_window_applied: true,
                store_window_from: range.history_read_from.clone().unwrap_or_default(),
                include_today,
                ..Default::default()
            };
            let mut fetch = OverseasChartFetch {
                tr: "g3203".to_string(),
                ..Default::default()
            };
            let mut live_bars: Vec<OverseasCandle> = Vec::new();
            if decision == MinuteLegDecision::FetchLive {
                // 스토어 miss도 **같은 요청 창·같은 페이지 상한·같은 예산**의 g3203
                // leg를 탄다. 과거 전량 walk를 되살리는 경로는 없다.
                // UC-4: a periodic check already joined the prior observation with
                // its connected tail. That combined
                // observation takes the place of the provider walk; every step
                // below (assessment, merge, UC-3 comparison) is unchanged.
                let live = match (live_override, ls) {
                    (Some(joined), _) => Ok(joined),
                    (None, Some(ls)) => tokio::time::timeout(
                        budget,
                        ls.fetch_overseas_minute_chart(
                            exchcd,
                            symbol,
                            n,
                            &sdate,
                            edate,
                            max_pages,
                            Some(&sdate),
                            // 읽기 경로는 벽시계 상한을 walk 에 넘기지 않는다 — 바깥
                            // `budget` 타임아웃이 이미 사용자 대기 시간을 묶고, 이 경로는
                            // 부분 결과를 스토어에 커밋하지 않으므로 취소돼도 잃을 진전이
                            // 없다(백필 레그와 다른 점이다).
                            None,
                        ),
                    )
                    .await
                    .map_err(|_| format!("LS 예산({budget:?}) 초과"))
                    .and_then(|r| r.map_err(|e| e.to_string())),
                    (None, None) => Err(
                        "LS central egress is not configured; 분봉 provider leg를 실행할 수 없다"
                            .to_string(),
                    ),
                };
                match live {
                    Ok(mut f) => {
                        if n == 1 {
                            prov.api_observation = Some(f.clone());
                        }
                        reconcile(
                            &timeframe,
                            Some(crate::us_chart_reconcile::ApiRows::from_fetch(&f)),
                            None,
                        );
                        let assessment = assess_minute_provider_fetch(
                            &range,
                            std::mem::take(&mut f.candles),
                            completed_history_covered,
                            f.truncated,
                            max_pages,
                            days,
                        );
                        let MinuteProviderAssessment {
                            candles,
                            received_rows,
                            truncated,
                            issue,
                        } = assessment;
                        live_bars = candles;
                        f.truncated = truncated;
                        fetch = f;
                        // provider가 실제 반환한 행수와 요청 필터 뒤 화면 행수를 분리한다.
                        // 과거 `to`를 무시한 120행을 0행/no_row로 지우면 시장 무자료와
                        // provider 범위 미확보를 구분할 수 없다.
                        prov.live_leg_rows = received_rows;
                        match issue {
                            Some(MinuteProviderIssue::RangeUnavailable(reason)) => {
                                prov.live_leg_outcome = "error".to_string();
                                prov.provider_error_class = "range_unavailable".to_string();
                                prov.provider_error_message = reason.clone();
                                prov.live_error = Some(reason.clone());
                                prov.truncated_reason = reason;
                            }
                            Some(MinuteProviderIssue::Incomplete(reason)) => {
                                prov.live_leg_outcome = "bars".to_string();
                                prov.provider_error_class = "range_incomplete".to_string();
                                prov.provider_error_message = reason.clone();
                                prov.truncated_reason = reason;
                            }
                            None => {
                                prov.live_leg_outcome = if live_bars.is_empty() {
                                    "no_row"
                                } else {
                                    "bars"
                                }
                                .to_string();
                            }
                        }
                        prov.source = if store_used {
                            if live_bars.is_empty() {
                                "store"
                            } else {
                                "store+live"
                            }
                        } else {
                            "live"
                        }
                        .to_string();
                    }
                    Err(reason) => {
                        // 완료 이력이 있으면 과거 봉 + current 실패 사유를 내준다.
                        // 쓸 수 있는 스토어도 없으면 사유 없는 빈 성공을 만들지 않고
                        // provider typed 오류를 그대로 위로 보낸다.
                        if !store_used {
                            return Err(reason);
                        }
                        tracing::debug!("us chart {symbol}: 분봉 LS 조회 실패({reason})");
                        prov.provider_error_class = "ls_g3203".to_string();
                        prov.provider_error_message = crate::util::redact_provider_message(&reason);
                        prov.live_leg_outcome = "error".to_string();
                        prov.live_error = Some(prov.provider_error_message.clone());
                    }
                }
            } else {
                prov.live_leg_outcome = "skipped".to_string();
                prov.skipped_reason = if !include_today {
                    "include_today_disabled"
                } else if range.current_requested {
                    "current_already_covered"
                } else {
                    "requested_history_covered"
                }
                .to_string();
            }
            // 레그별 행수는 **응답에 실제로 남은 봉** 기준으로 센다. 병합·거래일
            // 컷 전 개수를 실으면 게이트웨이 분류(`store_rows>0 && live_rows>0`
            // → "store+ls")가 화면에 없는 봉을 근거로 삼는다.
            let live_ts: std::collections::HashSet<i64> = live_bars.iter().map(|c| c.ts).collect();
            let mut merged = merge_minute_by_ts(store_bars, live_bars);
            keep_recent_trading_days(&mut merged, days as usize);
            if fetch.truncated && prov.truncated_reason.is_empty() {
                prov.truncated_reason = minute_read_cap_reason(max_pages, days);
            }
            prov.live_rows = merged.iter().filter(|c| live_ts.contains(&c.ts)).count();
            prov.store_rows = merged.len() - prov.live_rows;
            fetch.candles = merged;
            finalize_current_bar_authority(&mut prov, &fetch.candles, period, ncnt, now);
            prov.intraday = Some(intraday.finish());
            Ok(ChartResult { fetch, prov })
        }
        None => {
            let win = daily_windows(period, edate, days_arg);
            let DailyWindows {
                explicit_sdate,
                guard_sdate,
                fetch_sdate: _,
                store_floor,
                explicit_days: _,
            } = win;

            // 라이브 레그(1페이지)가 스토어 최신일부터 오늘까지를 **한 번에** 덮을 수
            // 있어야 두 레그 사이에 구멍이 안 생긴다. 일봉 계열은 1페이지가 500행이라
            // 창을 넓혀도 콜이 늘지 않으므로, `back` 을 스토어 지연만큼 늘린다.
            // 그래도 모자라면(적재가 몇 년 멈춤) 스토어를 아예 쓰지 않는다.
            let facts = store_facts(&state.data_root, symbol, period);
            let base_back = daily_live_base_back(period);
            let need_back = calendar_days_between(&facts.to, edate).map(|d| d + 2);
            let back = need_back.unwrap_or(base_back).max(base_back);
            let store_bridgeable = need_back.is_some() && back <= daily_live_max_back(period);
            let ceil_ts = store_floor_ts(edate, false);
            let stored = if store_bridgeable {
                load_us_store_proven_async(
                    state,
                    &history_snapshot,
                    symbol,
                    period,
                    store_floor,
                    Some(ceil_ts),
                )
                .await
                .inspect_err(|error| reconcile(period, None, Some(error.clone())))?
            } else {
                vec![]
            };
            let covered = !stored.is_empty()
                && crate::us_candle_store::timeframe_covers_since(
                    &state.data_root,
                    symbol,
                    period,
                    &guard_sdate,
                );

            if !covered {
                let request = crate::candle_ingestion::submit_store_miss_async(
                    state.candle_ingestion.clone(),
                    crate::historical_reader::HistoricalKey {
                        asset: crate::historical_reader::AssetClass::EquityUs,
                        market: "us".to_string(),
                        symbol: symbol.to_string(),
                        timeframe: period.to_string(),
                        physical_id: None,
                        identity_map_revision: None,
                    },
                    store_floor,
                    Some(ceil_ts),
                )
                .await
                .map_err(|error| error.to_string())?;
                let reason = format!(
                    "candle-store range insufficient for {symbol}/{period}; backfill={}",
                    request.idempotency_key
                );
                reconcile(period, None, Some(format!("store_insufficient: {reason}")));
                return Err(reason);
            }

            let store_read_rows = stored.len();
            let mut store_bars: Vec<OverseasCandle> = stored
                .iter()
                .map(|c| crate::us_candle_store::from_store_candle(c, false))
                .collect();
            if !include_today {
                store_bars
                    .retain(|c| !crate::us_candle_store::is_unsettled_daily_bar(c.ts, period, now));
            }
            let mut prov = Provenance {
                source: "store".to_string(),
                store_from: facts.from,
                store_to: facts.to,
                store_read_rows,
                store_period: facts.period,
                store_used: true,
                store_window_applied: explicit_sdate.is_some(),
                store_window_from: explicit_sdate.clone().unwrap_or_default(),
                include_today,
                ..Default::default()
            };
            let mut fetch = OverseasChartFetch {
                tr: "g3204".to_string(),
                gubun: String::new(),
                ..Default::default()
            };
            let mut live_bars: Vec<OverseasCandle> = Vec::new();
            // 분봉과 같은 가드 — 닫힌 구간 + 최신 스토어에서는 LS 콜 0.
            let daily_leg_allowed = official_daily_live_leg_allowed(period, now);
            if include_today && daily_leg_allowed && us_live_leg_needed(&prov.store_to, now) {
                // 진행 중 버킷 + 스토어 지연 구간을 1페이지(500행)로 덮는다.
                // `back` 은 위에서 스토어 최신일까지 늘려 둔 값이다.
                let live_sdate = us_session::shift_yyyymmdd(edate, -back);
                let live = match ls {
                    Some(ls) => tokio::time::timeout(
                        budget,
                        ls.fetch_overseas_daily_chart(
                            exchcd,
                            symbol,
                            period,
                            &live_sdate,
                            edate,
                            1,
                            None,
                        ),
                    )
                    .await
                    .map_err(|_| format!("LS 예산({budget:?}) 초과"))
                    .and_then(|r| r.map_err(|e| e.to_string())),
                    None => {
                        Err("LS central egress is not configured; 오늘 봉은 생략한다".to_string())
                    }
                };
                match live {
                    Ok(f) => {
                        // quote seed 는 아래에서 따로 붙으므로 여기 행은 g3204 응답뿐이다.
                        reconcile(
                            period,
                            Some(crate::us_chart_reconcile::ApiRows::from_fetch(&f)),
                            None,
                        );
                        prov.source = "store+live".to_string();
                        fetch.gubun = f.gubun.clone();
                        fetch.market_open_local = f.market_open_local.clone();
                        fetch.market_close_local = f.market_close_local.clone();
                        fetch.timediff = f.timediff.clone();
                        fetch.pages = f.pages;
                        live_bars = f.candles;
                        prov.live_leg_rows = live_bars.len();
                        prov.live_leg_outcome = if live_bars.is_empty() {
                            "no_row"
                        } else {
                            "bars"
                        }
                        .to_string();
                    }
                    Err(reason) => {
                        tracing::debug!(
                            "us chart {symbol}/{period}: 오늘 봉 LS 조회 실패({reason})"
                        );
                        prov.provider_error_class = "ls_g3204".to_string();
                        prov.provider_error_message = crate::util::redact_provider_message(&reason);
                        prov.live_leg_outcome = "error".to_string();
                        prov.live_error = Some(prov.provider_error_message.clone());
                    }
                }
            } else {
                prov.live_leg_outcome = "skipped".to_string();
                prov.skipped_reason = if !include_today {
                    "include_today_disabled"
                } else if !daily_leg_allowed {
                    "official_daily_not_open"
                } else {
                    "live_leg_not_needed"
                }
                .to_string();
            }
            // g3101에는 날짜가 없으므로 **정규장 안에서만** 날짜를 부여해 보존한다.
            // g3204가 이미 당일 행을 주더라도 16:00 뒤 no-row 회귀에 대비해 최신
            // 공식 OHLCV를 덮어 쓴다. AFTER에는 LS를 새로 호출하지 않고 같은 날짜로
            // 보존된 값만 읽는다. W/M/Y는 기간 누적 계약이 없어 금지한다.
            let now_session = us_session::at(now);
            let mut captured_seed: Option<LoadedRegularDailySeed> = None;
            // N15-R3-5: a failed capture is kept as an authority outcome.
            let mut seed_capture_failed = false;
            if quote_seed_capture_allowed(period, include_today, &now_session) {
                if let Some(ls) = ls {
                    match tokio::time::timeout(
                        budget,
                        ls.fetch_overseas_quote_detail(exchcd, symbol),
                    )
                    .await
                    {
                        Ok(Ok(payload)) => {
                            if let Some(seed) =
                                quote_seed_from_g3101(&payload, &now_session.trading_date)
                            {
                                preserve_regular_daily_seed(
                                    &state.data_root,
                                    exchcd,
                                    symbol,
                                    &seed,
                                    now,
                                );
                                captured_seed = Some(LoadedRegularDailySeed {
                                    candle: seed,
                                    captured_at: rfc3339_epoch(now),
                                });
                            }
                        }
                        Ok(Err(error)) => {
                            seed_capture_failed = true;
                            tracing::debug!("us chart {symbol}/D: g3101 quote seed 실패({error})")
                        }
                        Err(_) => {
                            seed_capture_failed = true;
                            tracing::debug!(
                                "us chart {symbol}/D: g3101 quote seed 예산({budget:?}) 초과"
                            )
                        }
                    }
                } else {
                    // No LS egress: the seed source could not be asked.
                    seed_capture_failed = true;
                }
            }
            let has_current_daily = live_bars
                .iter()
                .any(|bar| bar.trading_date == now_session.trading_date);
            let expected_store_date = now_session.trading_date.replace('-', "");
            let store_promoted =
                !prov.store_to.is_empty() && prov.store_to.as_str() >= expected_store_date.as_str();
            let overlay_allowed = quote_seed_overlay_allowed(
                period,
                include_today,
                &now_session,
                has_current_daily,
                store_promoted,
            );
            let seed = if overlay_allowed {
                captured_seed.or_else(|| {
                    load_regular_daily_seed(
                        &state.data_root,
                        exchcd,
                        symbol,
                        &now_session.trading_date,
                    )
                })
            } else {
                None
            };
            prov.quote_seed_outcome =
                quote_seed_outcome(overlay_allowed, seed.is_some(), seed_capture_failed)
                    .to_string();
            if let Some(seed) = seed {
                prov.quote_seed_ts = Some(seed.candle.ts);
                prov.provider_captured_at = seed.captured_at;
                prov.source = "store+quote_seed".to_string();
                live_bars.push(seed.candle);
            }
            // 분봉과 같은 이유로 레그별 행수는 **병합 뒤 남은 봉** 기준이다.
            let live_ts: std::collections::HashSet<i64> = live_bars.iter().map(|c| c.ts).collect();
            let merged = merge_daily_by_bucket(store_bars, live_bars, period);
            prov.live_rows = merged.iter().filter(|c| live_ts.contains(&c.ts)).count();
            prov.store_rows = merged.len() - prov.live_rows;
            fetch.candles = merged;
            finalize_current_bar_authority(&mut prov, &fetch.candles, period, ncnt, now);
            prov.intraday = Some(intraday.finish());
            Ok(ChartResult { fetch, prov })
        }
    }
}

pub(crate) fn next_us_open_after(now: i64) -> i64 {
    let mut probe = now + 60;
    let end = now + 8 * 86_400;
    while probe <= end {
        if us_session::at(probe).open {
            return probe;
        }
        probe += 60;
    }
    now + 6 * 3600
}

pub(crate) fn next_regular_open_after(now: i64) -> i64 {
    let mut probe = now + 60;
    let end = now + 8 * 86_400;
    while probe <= end {
        let session = us_session::at(probe);
        if session.open && session.code == us_session::REGULAR {
            return probe;
        }
        probe += 60;
    }
    now + 24 * 3600
}

pub(crate) fn rfc3339_epoch(ts: i64) -> String {
    crate::util::epoch_to_rfc3339(ts)
}

/// D 현재 봉의 권위 단계가 바뀌는 다음 ET 경계(평일 09:30 / 16:00 / 20:00)를
/// TTL 상한으로 돌려준다. 경계가 기본 TTL보다 멀면 다음 정상 재조회가 다시 계산하므로
/// 표식을 세우지 않는다.
pub(crate) fn daily_authority_retry(now: i64, ttl: std::time::Duration) -> (i64, bool) {
    let default_retry = now + ttl.as_secs() as i64;
    let local = us_session::local_naive_from_epoch(now);
    let minute = local.time().hour() * 60 + local.time().minute();
    let weekend = matches!(local.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun);
    let hour = if !weekend && minute < 9 * 60 + 30 {
        Some(9)
    } else if minute < 16 * 60 {
        Some(16)
    } else if minute < 20 * 60 {
        Some(20)
    } else {
        None
    };
    let boundary_local = hour.and_then(|hour| {
        let minute = if hour == 9 { 30 } else { 0 };
        local.date().and_hms_opt(hour, minute, 0)
    });
    let Some(boundary_local) = boundary_local else {
        return (default_retry, false);
    };
    let boundary = us_session::local_naive_to_epoch(boundary_local);
    if boundary > now && boundary < default_retry {
        (boundary, true)
    } else {
        (default_retry, false)
    }
}

pub(crate) fn finalize_current_bar_authority(
    prov: &mut Provenance,
    candles: &[OverseasCandle],
    period: &str,
    ncnt: Option<u32>,
    now: i64,
) {
    let session = us_session::at(now);
    prov.trading_date = session.trading_date.clone();
    prov.expected_source_axis = "official_regular".to_string();
    let expected_ts = ncnt.map(|minutes| {
        let step = i64::from(minutes) * 60;
        now.div_euclid(step) * step
    });
    let expected_daily_bucket = if ncnt.is_none() {
        chrono::NaiveDate::parse_from_str(&session.trading_date, "%Y-%m-%d")
            .ok()
            .and_then(|date| date.and_hms_opt(0, 0, 0))
            .and_then(|date| {
                crate::series_fetch::calendar_bucket_key(
                    date.and_utc().timestamp(),
                    &crate::series_fetch::normalize_signal_timeframe(period),
                )
            })
    } else {
        None
    };
    let current = candles.iter().rev().find(|bar| {
        expected_ts
            .map(|expected| bar.ts == expected)
            .unwrap_or_else(|| {
                crate::series_fetch::calendar_bucket_key(
                    bar.ts,
                    &crate::series_fetch::normalize_signal_timeframe(period),
                ) == expected_daily_bucket
            })
    });
    prov.current_bar_ts = current.map(|bar| bar.ts);
    prov.expected_bucket = expected_ts
        .map(|ts| ts.to_string())
        .unwrap_or_else(|| session.trading_date.clone());
    prov.state_as_of = rfc3339_epoch(now);
    prov.current_bar_finality = current_bar_finality(period, ncnt, current.is_some(), now);
    prov.provider_finality =
        crate::provider_finality::current_provider_finality(current.is_some(), ncnt.is_some())
            .as_str()
            .to_string();
    if current.is_some() && prov.provider_captured_at.is_empty() {
        prov.provider_captured_at = prov.state_as_of.clone();
    }
    prov.authority_boundary_retry = false;
    if current.is_some_and(|bar| Some(bar.ts) == prov.quote_seed_ts) {
        prov.current_bar_state = "seeded".to_string();
        prov.current_bar_source = "quote_seed".to_string();
        let (retry, boundary) = daily_authority_retry(now, DAILY_TTL);
        prov.retry_at = rfc3339_epoch(retry);
        prov.authority_boundary_retry = boundary;
    } else if current.is_some() {
        prov.current_bar_state = "present".to_string();
        prov.current_bar_source = if prov.source.is_empty() {
            format!("ls_{}", if ncnt.is_some() { "g3203" } else { "g3204" })
        } else {
            prov.source.clone()
        };
        let ttl = if ncnt.is_some() {
            MINUTE_TTL
        } else {
            DAILY_TTL
        };
        let (retry, boundary) = if ncnt.is_none() && period == "D" {
            daily_authority_retry(now, ttl)
        } else {
            (now + ttl.as_secs() as i64, false)
        };
        prov.retry_at = rfc3339_epoch(retry);
        prov.authority_boundary_retry = boundary;
    } else if ncnt.is_none()
        && period == "D"
        && !matches!(session.code, us_session::REGULAR | us_session::AFTER)
    {
        prov.current_bar_state = "not_expected".to_string();
        prov.retry_at = rfc3339_epoch(next_regular_open_after(now));
    } else if !session.open {
        prov.current_bar_state = "not_expected".to_string();
        prov.retry_at = rfc3339_epoch(next_us_open_after(now));
    } else {
        prov.current_bar_state = "missing_retryable".to_string();
        prov.retry_at = rfc3339_epoch(now);
    }
}

pub(crate) fn current_bar_finality(period: &str, ncnt: Option<u32>, exists: bool, now: i64) -> String {
    if !exists {
        return String::new();
    }
    if ncnt.is_some() || period != "D" {
        return "forming".to_string();
    }
    let local = us_session::local_naive_from_epoch(now);
    let minute = local.time().hour() * 60 + local.time().minute();
    // g3204 당일 봉은 ET 20:00 에도 야간 정산 전 부분 거래량이다(2026-12-07 실측).
    // 저장 확정은 익일 평일 09:30 ET 이므로 그 전까지 "final" 로 표기하지 않는다.
    if minute < 16 * 60 {
        "forming"
    } else {
        "provisional"
    }
    .to_string()
}

