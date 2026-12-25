    use super::*;

    async fn bt124_r1_miss_threads(symbol: &'static str, ncnt: Option<u32>, seed: Option<(&str, &str)>) -> (std::thread::ThreadId, Vec<std::thread::ThreadId>, String) {
        let runtime_tid = std::thread::current().id();
        let root_dir = crate::test_temp::TestTempDir::new(&format!("bt124-r1-{symbol}"));
        let root = root_dir.to_path_buf();
        crate::collection_targets::test_admit(&root, &[], &[symbol]);
        if let Some((period, row)) = seed {
            let path = root.join(format!("candle-store/us/{period}/{symbol}.csv"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("{row}\n")).unwrap();
        }
        let state = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: None,
            candle_ingestion: Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap(),
            ),
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        });
        let result = build_chart(
            &state, None, symbol, "82", if ncnt.is_some() { "1" } else { "D" }, ncnt,
            "20260903", None, false, std::time::Duration::from_secs(5), None,
        ).await;
        let reason = result.err().unwrap_or_default();
        let mut threads: Vec<_> = crate::candle_ingestion::REGISTER_REQUIRED_THREADS.lock().unwrap().iter()
            .filter(|(s, _)| s == symbol).map(|(_, tid)| *tid).collect();
        let loads: Vec<_> = LOAD_US_STORE_THREADS.lock().unwrap().iter()
            .filter(|(s, _)| s == symbol).map(|(_, tid)| *tid).collect();
        // A seeded store must reach the proven loader (and so read_required).
        assert_eq!(loads.is_empty(), seed.is_none(), "{symbol}: loader calls {loads:?}");
        threads.extend(loads);
        (runtime_tid, threads, reason)
    }

    // R1-b: a partial store makes the *read* (load_us_store_proven -> read_required
    // -> emit_store_miss -> register_required) run, not only the later submit.
    #[tokio::test(flavor = "current_thread")]
    async fn bt124_r1b_us_daily_partial_store_read_registers_off_tokio_runtime_thread() {
        let (runtime_tid, threads, reason) =
            bt124_r1_miss_threads("NVDA", None, Some(("D", "1788307200,10,12,9,11,5"))).await;
        assert!(reason.contains("historical_data_unavailable") || reason.contains("candle-store range insufficient"), "{reason}");
        assert!(!threads.is_empty());
        assert!(threads.iter().all(|tid| *tid != runtime_tid));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt124_r1b_us_minute_partial_store_read_registers_off_tokio_runtime_thread() {
        let (runtime_tid, threads, reason) =
            bt124_r1_miss_threads("AMD", Some(5), Some(("5m", "1788442200,10,12,9,11,5"))).await;
        assert!(reason.contains("historical_data_unavailable") || reason.contains("candle-store range insufficient"), "{reason}");
        assert!(!threads.is_empty());
        assert!(threads.iter().all(|tid| *tid != runtime_tid));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt124_r1_us_daily_store_miss_registers_off_tokio_runtime_thread() {
        let (runtime_tid, threads, reason) = bt124_r1_miss_threads("AAPL", None, None).await;
        assert!(reason.contains("candle-store range insufficient"), "{reason}");
        assert!(!threads.is_empty());
        assert!(threads.iter().all(|tid| *tid != runtime_tid));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt124_r1_us_minute_store_miss_registers_off_tokio_runtime_thread() {
        let (runtime_tid, threads, reason) = bt124_r1_miss_threads("MSFT", Some(5), None).await;
        assert!(reason.contains("candle-store range insufficient"), "{reason}");
        assert!(!threads.is_empty());
        assert!(threads.iter().all(|tid| *tid != runtime_tid));
    }

    fn n7s9_2f_h_tree_bytes(
        root: &std::path::Path,
    ) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
        fn walk(
            root: &std::path::Path,
            at: &std::path::Path,
            out: &mut std::collections::BTreeMap<std::path::PathBuf, Vec<u8>>,
        ) {
            let Ok(entries) = std::fs::read_dir(at) else {
                return;
            };
            let mut entries = entries
                .filter_map(std::result::Result::ok)
                .collect::<Vec<_>>();
            entries.sort_by_key(std::fs::DirEntry::path);
            for entry in entries {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else if path.is_file() {
                    out.insert(
                        path.strip_prefix(root).unwrap().to_path_buf(),
                        std::fs::read(path).unwrap(),
                    );
                }
            }
        }
        let mut out = std::collections::BTreeMap::new();
        walk(root, root, &mut out);
        out
    }

    /// 단일 비행 잠금은 **캐시 키별**이다 — 같은 키는 하나를 공유해 중복 LS 콜을
    /// 접고, **다른 키는 서로를 기다리지 않는다.**
    ///
    /// 종전에는 키 없는 전역 잠금이라 데스크 첫 로드가 던지는 `SYM|D` 와 `SYM|3m` 이
    /// 코어엔진에서 직렬화됐다(실측: 단독 2.3/2.4초 → 동시 2.9/6.3초). 이 테스트가
    /// 깨지면 그 회귀가 돌아온 것이다.
    #[test]
    fn fetch_gate_is_per_cache_key_and_reclaims_dead_entries() {
        let a1 = fetch_gate("82AAPL|g3204|D|auto|20260816|t1|v4depth");
        let a2 = fetch_gate("82AAPL|g3204|D|auto|20260816|t1|v4depth");
        let b = fetch_gate("82AAPL|g3203|3|1|20260816|t1|v4depth");
        assert!(Arc::ptr_eq(&a1, &a2), "같은 키는 같은 잠금을 공유한다");
        assert!(
            !Arc::ptr_eq(&a1, &b),
            "다른 키가 같은 잠금을 쓰면 직렬화된다"
        );
        // 같은 키의 잠금을 잡고 있는 동안 다른 키는 즉시 잠글 수 있다(비직렬).
        let held = a1.try_lock().expect("첫 요청이 자기 키를 잡는다");
        assert!(a2.try_lock().is_err(), "같은 키 중복은 여전히 1콜로 접힌다");
        assert!(b.try_lock().is_ok(), "다른 키는 기다리지 않는다");
        drop(held);

        // 마지막 참조가 사라지면 엔트리는 죽고, 다음 요청은 새 잠금을 받는다
        // (맵이 키 수만큼 무한히 자라지 않는다).
        let key = "82ZZZZ|g3204|D|auto|20260816|t1|v4depth";
        let ptr = Arc::as_ptr(&fetch_gate(key));
        {
            let map = FETCH_GATES
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(map.get(key).map(std::sync::Weak::strong_count), Some(0));
        }
        let again = fetch_gate(key);
        assert_ne!(Arc::as_ptr(&again), ptr);
    }

    /// 동시 비행 상한은 **최악 페이지 수 × 페이스 간격**이 요청 예산 안에 들도록
    /// 역산한 값이다. 이 상한이나 페이지 상한을 올리면 뒤쪽 요청이 "느리지만 성공"
    /// 에서 "예산 초과 실패"로 바뀌므로, 그 순간을 여기서 잡는다.
    #[test]
    fn inflight_limit_stays_inside_the_request_budget() {
        let pace = crate::ls_rest::LS_PACE_INTERVAL.as_secs_f64();
        let worst_minute = (1..=5u32)
            .flat_map(|days| [1u32, 3, 5, 10, 15, 30, 60, 120, 240].map(|n| (n, days)))
            .map(|(n, days)| minute_max_pages(n, days))
            .max()
            .unwrap();
        let worst_daily = ["D", "W", "M", "Y"]
            .into_iter()
            .flat_map(|p| [None, Some(20_000u32)].map(|d| daily_max_pages(p, d)))
            .max()
            .unwrap();
        let cost = |pages: u32| FETCH_MAX_INFLIGHT as f64 * pages as f64 * pace;
        assert!(
            cost(worst_minute) <= MINUTE_BUDGET.as_secs_f64(),
            "분봉 최악 {worst_minute}p × 동시 {FETCH_MAX_INFLIGHT} = {:.1}초 > 예산 {:?}",
            cost(worst_minute),
            MINUTE_BUDGET
        );
        assert!(
            cost(worst_daily) <= DAILY_BUDGET.as_secs_f64(),
            "일봉 최악 {worst_daily}p × 동시 {FETCH_MAX_INFLIGHT} = {:.1}초 > 예산 {:?}",
            cost(worst_daily),
            DAILY_BUDGET
        );
        // UC-2 own-prefix route skips the provider-D and quote-seed legs.
        let forming = 4;
        assert!(cost(forming) <= MINUTE_BUDGET.as_secs_f64());
    }

    /// Only an opted-in D request carries F. W/M/Y, minutes and the desk minute
    /// view stay free of it; legacy callers (no token) keep the old body.

    fn bar(date: &str, time: &str) -> OverseasCandle {
        let state = us_session::from_local(date, time);
        OverseasCandle {
            ts: us_session::local_yyyymmdd_hhmmss_to_epoch(date, time),
            local_date: date.to_string(),
            local_time: time.to_string(),
            trading_date: state
                .as_ref()
                .map(|s| s.trading_date.clone())
                .unwrap_or_default(),
            session: state.as_ref().map(|s| s.code),
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 10.0,
            amount: 15.0,
        }
    }

    /// 조립 결과 한 개. 출처는 "스토어 없이 LS 전 구간"(= 스토어 도입 전과 같은
    /// 상태)으로 둔다 — 아래 render 테스트들은 스토어와 무관한 응답 형태를 본다.
    fn fetch_with(bars: Vec<OverseasCandle>) -> ChartResult {
        ChartResult {
            fetch: OverseasChartFetch {
                tr: "g3203".into(),
                candles: bars,
                ..Default::default()
            },
            prov: Provenance {
                source: "ls_g3203".into(),
                include_today: true,
                current_bar_state: "present".into(),
                retry_at: "2099-01-01T00:00:00Z".into(),
                ..Default::default()
            },
        }
    }

    #[tokio::test]
    async fn n7s9_2f_h_route_us_chart_calls_actual_handler() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let root_dir = crate::test_temp::TestTempDir::new("n7s9-2f-h-us-route");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let worker_starts = crate::backfill_util::test_watch_worker_starts(root.to_str().unwrap());
        let mut fixture = fetch_with(vec![bar("20260903", "160000")]);
        fixture.fetch.tr = "g3204".into();
        fixture.fetch.gubun = "2".into();
        fixture.prov.include_today = false;
        store_cache(
            &format!("82AAPL|g3204|D|auto|20260903|t0|legacy|{BAR_LABEL_CACHE_TOKEN}"),
            Arc::new(fixture),
            DAILY_TTL,
            DAILY_STALE,
        );
        let broker_calls = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let counted = broker_calls.clone();
        let app = axum::Router::new().fallback(move || {
            let counted = counted.clone();
            async move {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                StatusCode::INTERNAL_SERVER_ERROR
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let candle_ingestion = Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap(),
        );
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{address}"
            ))),
            candle_ingestion,
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        });
        let before_files = n7s9_2f_h_tree_bytes(&root);
        // fixture별 워커 시작 시도는 예약된 task가 실행되기 전에도 기록된다.
        assert!(worker_starts.snapshot().is_empty());
        let before_requests = engine.candle_ingestion.snapshot();
        assert!(before_requests.is_empty());
        assert!(!engine
            .candle_ingestion
            .coordinate_retries
            .test_worker_active());
        let Json(body) = ls_overseas_candles(
            State(engine.clone()),
            Path("AAPL".into()),
            Query(OverseasChartQuery {

                exchange: Some("NAS".into()),
                period: Some("D".into()),
                session: Some("all".into()),
                days: None,
                to: Some("20260903".into()),
                limit: Some(100),
                include_today: Some("0".into()),

                validation: None,
            }),
        )
        .await
        .expect("actual US chart handler");
        assert_eq!(body["count"], 1);
        assert_eq!(body["persistence_coverage"]["identity"]["market"], "us");
        assert_eq!(body["persistence_coverage"]["identity"]["timeframe"], "D");
        assert_eq!(body["persistence_coverage"]["status"], "unavailable");
        assert_eq!(
            body["persistence_coverage"]["reason"],
            "history_binding_unavailable"
        );
        assert!(
            worker_starts.snapshot().is_empty(),
            "{:?}",
            worker_starts.snapshot()
        );
        assert_eq!(n7s9_2f_h_tree_bytes(&root), before_files);
        assert_eq!(engine.candle_ingestion.snapshot(), before_requests);
        assert!(!engine
            .candle_ingestion
            .coordinate_retries
            .test_worker_active());
        assert_eq!(broker_calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        server.abort();
        reset_cache_for_test();
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }

    /// N15-R3-2 actual handler: the F block rides on a cached D body only when
    /// requested, is computed per response (never stored in `CHART_CACHE`), and
    /// an unavailable calendar yields an identity-less discard, not old F.
    #[tokio::test]
    // The std guard only serializes tests sharing CHART_CACHE; the
    // current-thread test runtime has no other task that could take it.
    #[allow(clippy::await_holding_lock)]
    async fn base_route_render_and_cache_identity() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let root_dir = crate::test_temp::TestTempDir::new("n15-r32-route");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Keep the route's date and cache fixture on one fixed axis. A forming
        // D request deliberately uses the t0 base during daytime/premarket,
        // while the legacy request uses t1; both keys must have the same base.
        let edate = "20260903";
        let mut fixture = fetch_with(vec![bar("20260903", "160000")]);
        fixture.fetch.tr = "g3204".into();
        fixture.prov.include_today = true;
        let base = Arc::new(fixture);
        let key = format!("82AAPL|g3204|D|auto|{edate}|t1|legacy|{BAR_LABEL_CACHE_TOKEN}");
        let forming_key = format!("82AAPL|g3204|D|auto|{edate}|t0|legacy|{BAR_LABEL_CACHE_TOKEN}");
        store_cache(&key, base.clone(), DAILY_TTL, DAILY_STALE);
        store_cache(&forming_key, base, DAILY_TTL, DAILY_STALE);
        let candle_ingestion = Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap(),
        );
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: None,
            candle_ingestion,
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        });
        let before_files = n7s9_2f_h_tree_bytes(&root);
        let call = |include_today: bool| {
            let engine = engine.clone();
            async move {
                let Json(body) = ls_overseas_candles(
                    State(engine),
                    Path("AAPL".into()),
                    Query(OverseasChartQuery {

                        exchange: Some("82".into()),
                        period: Some("D".into()),
                        session: None,
                        days: None,
                        to: Some("20260903".into()),
                        limit: None,
                        include_today: Some(if include_today { "1" } else { "0" }.into()),

                        validation: None,
                    }),
                )
                .await
                .expect("actual US chart handler");
                body
            }
        };
        let legacy = call(true).await;
        assert!(legacy.get("session_forming").is_none());
        assert_eq!(legacy["candles"].as_array().unwrap().len(), 1);
        let cached = load_cache(&key, false).expect("base cache hit");
        let rendered = render("AAPL", "82", "D", None, None, 10, &cached, false, None);
        assert!(rendered.get("session_forming").is_none());
        let forming_cached = load_cache(&forming_key, false).expect("forming base cache hit");
        assert!(Arc::ptr_eq(&cached, &forming_cached));
        let forming_rendered = render(
            "AAPL",
            "82",
            "D",
            None,
            None,
            10,
            &forming_cached,
            false,
            None,
        );
        assert!(forming_rendered.get("session_forming").is_none());
        let no_today_legacy = call(false).await;
        assert!(no_today_legacy.get("session_forming").is_none());
        assert_eq!(no_today_legacy["candles"], legacy["candles"]);
        assert_eq!(n7s9_2f_h_tree_bytes(&root), before_files);
        reset_cache_for_test();
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }

    /// N15-R3-5 (F-6 (3)): the exception is the D today cell only. A forming
    /// W/M/Y bar stays the provider period bar through the actual handler, even
    /// when a caller sends the F token: no block, no seed, no own synthesis.
    #[tokio::test]
    #[allow(clippy::await_holding_lock)]
    async fn n15_f_r35_actual_route_wmy_keep_provider_period_bars_without_f() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let root_dir = crate::test_temp::TestTempDir::new("n15-r35-wmy");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let edate = us_session::today_local_yyyymmdd();
        let candle_ingestion = Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap(),
        );
        let engine = Arc::new(EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: None,
            candle_ingestion,
            data_root: root.to_string_lossy().into_owned(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        });
        let before_files = n7s9_2f_h_tree_bytes(&root);
        for period in ["W", "M", "Y"] {
            let mut provider = bar("20260903", "160000");
            provider.local_time = String::new();
            provider.session = None;
            provider.open = 90.0;
            provider.high = 99.0;
            provider.low = 88.0;
            provider.close = 97.0;
            provider.volume = 12345.0;
            let mut fixture = fetch_with(vec![provider.clone()]);
            fixture.fetch.tr = "g3204".into();
            fixture.prov.source = "store+live".into();
            fixture.prov.current_bar_ts = Some(provider.ts);
            fixture.prov.current_bar_finality = "forming".into();
            fixture.prov.quote_seed_outcome = "not_applicable".into();
            let key =
                format!("82AAPL|g3204|{period}|auto|{edate}|t1|legacy|{BAR_LABEL_CACHE_TOKEN}");
            store_cache(&key, Arc::new(fixture), DAILY_TTL, DAILY_STALE);
            let call = || {
                let engine = engine.clone();
                async move {
                    let Json(body) = ls_overseas_candles(
                        State(engine),
                        Path("AAPL".into()),
                        Query(OverseasChartQuery {

                            exchange: Some("82".into()),
                            period: Some(period.into()),
                            session: None,
                            days: None,
                            to: None,
                            limit: None,
                            include_today: Some("1".into()),

                            validation: None,
                        }),
                    )
                    .await
                    .expect("actual US chart handler");
                    body
                }
            };
            let opted = call().await;
            assert!(opted.get("session_forming").is_none(), "{period}");
            let current = &opted["candles"][0];
            assert_eq!(current["close"], 97.0, "{period}");
            assert_eq!(current["volume"], 12345.0, "{period}");
            assert!(current.get("origin").is_none(), "{period}: {current}");
            assert_eq!(opted["quote_seed_outcome"], "not_applicable");
        }
        assert_eq!(n7s9_2f_h_tree_bytes(&root), before_files);
        reset_cache_for_test();
        drop(engine);
        let _ = std::fs::remove_dir_all(root);
    }

    /// N15-R3-5 (F-6 (2)): the quote seed's outcome is an authority field of
    /// the base D, never only a debug log line.
    #[test]
    fn n15_f_r35_quote_seed_outcome_is_reported_not_logged() {
        assert_eq!(quote_seed_outcome(false, false, true), "not_applicable");
        assert_eq!(quote_seed_outcome(false, true, false), "not_applicable");
        assert_eq!(quote_seed_outcome(true, true, true), "applied");
        assert_eq!(quote_seed_outcome(true, true, false), "applied");
        assert_eq!(quote_seed_outcome(true, false, true), "error");
        assert_eq!(quote_seed_outcome(true, false, false), "no_row");
        let mut fixture = fetch_with(vec![]);
        fixture.fetch.tr = "g3204".into();
        fixture.prov.current_bar_state = "missing_retryable".into();
        fixture.prov.live_leg_outcome = "no_row".into();
        fixture.prov.quote_seed_outcome = "error".into();
        let body = render("AAPL", "82", "D", None, None, 10, &fixture, false, None);
        assert_eq!(body["quote_seed_outcome"], "error");
        assert_eq!(body["live_leg_outcome"], "no_row");
        fixture.prov.quote_seed_outcome = String::new();
        let body = render("AAPL", "82", "1m", Some(1), None, 10, &fixture, false, None);
        assert!(body["quote_seed_outcome"].is_null());
    }

    /// 거래소 별칭 정규화 — 아멕스는 별도 코드가 없고 81(뉴욕/아멕스)로 묶인다.
    #[test]
    fn exchange_aliases_map_to_ls_exchcd() {
        for raw in ["NYS", "nyse", "AMS", "amex", "81", "us-nyse"] {
            assert_eq!(normalize_exchcd(Some(raw)), "81", "{raw}");
        }
        for raw in ["NAS", "nasdaq", "82", "", "??"] {
            assert_eq!(normalize_exchcd(Some(raw)), "82", "{raw}");
        }
        assert_eq!(normalize_exchcd(None), "82");
        assert_eq!(exchange_label("81"), "NYS");
        assert_eq!(exchange_label("82"), "NAS");
    }

    /// 주기 정규화 — 분봉은 ncnt 로, 일봉 계열은 D/W/M/Y 로.
    #[test]
    fn period_normalizes_to_minute_ncnt_or_daily_code() {
        assert_eq!(normalize_period(Some("1m")), (Some(1), "1m"));
        assert_eq!(normalize_period(Some("15M")), (Some(15), "1m"));
        assert_eq!(normalize_period(Some("30")), (Some(30), "1m"));
        assert_eq!(normalize_period(Some("60min")), (Some(60), "1m"));
        assert_eq!(normalize_period(Some("D")), (None, "D"));
        assert_eq!(normalize_period(Some("weekly")), (None, "W"));
        assert_eq!(normalize_period(Some("M")), (None, "M"));
        assert_eq!(normalize_period(Some("Y")), (None, "Y"));
        // 알 수 없는 값/범위 밖은 1분봉으로 안전하게 떨어진다.
        assert_eq!(normalize_period(Some("banana")), (Some(1), "1m"));
        assert_eq!(normalize_period(Some("9999m")), (Some(1), "1m"));
        assert_eq!(normalize_period(None), (Some(1), "1m"));
    }

    /// `1M`(대문자) = 월봉, `1m`(소문자) = 1분봉. 회귀 고정.
    ///
    /// 종전에는 대문자화를 먼저 해서 `1M` 이 목록에 없었고, 숫자 폴스루로 떨어져
    /// **월봉 요청에 1분봉**이 나갔다(실측: `period=1M&limit=50` → tr g3203, 1분 간격).
    /// `1D`/`1W`/`1Y` 는 목록에 있는데 `1M` 만 빠진 비대칭이라 월봉만 조용히 어긋났다.
    #[test]
    fn uppercase_1m_is_monthly_and_lowercase_1m_is_one_minute() {
        assert_eq!(
            normalize_period(Some("1M")),
            (None, "M"),
            "대문자 1M = 월봉"
        );
        assert_eq!(
            normalize_period(Some(" 1M ")),
            (None, "M"),
            "공백은 다듬고 케이스는 지킨다"
        );
        assert_eq!(
            normalize_period(Some("1m")),
            (Some(1), "1m"),
            "소문자 1m = 1분봉"
        );
        // 나머지 월봉 어휘와 이웃 주기 별칭은 종전 그대로다.
        assert_eq!(normalize_period(Some("1MO")), (None, "M"));
        assert_eq!(normalize_period(Some("1mo")), (None, "M"));
        assert_eq!(normalize_period(Some("month")), (None, "M"));
        assert_eq!(normalize_period(Some("m")), (None, "M"));
        assert_eq!(normalize_period(Some("1D")), (None, "D"));
        assert_eq!(normalize_period(Some("1W")), (None, "W"));
        assert_eq!(normalize_period(Some("1Y")), (None, "Y"));
        // 1 이 아닌 수 + 대문자 M 은 분봉이다(전부 대문자로 보내던 호출자 보호).
        assert_eq!(normalize_period(Some("15M")), (Some(15), "1m"));
        assert_eq!(normalize_period(Some("240M")), (Some(240), "1m"));
    }

    /// 거래소 축 결정 — 요청값 > 유니버스 매니페스트 > 기본값(나스닥).
    ///
    /// 매니페스트 경유가 없으면 `exchange` 를 안 싣는 호출자에게 NYSE 종목이
    /// 사유 없는 0봉으로 나간다(실측: IBM 0봉 / `&exchange=NYS` 200봉).
    #[test]
    fn exchange_axis_prefers_query_then_manifest_then_default() {
        let fixture_dir = crate::test_temp::TestTempDir::new("ls-overseas-chart-exchcd");
        let dir = fixture_dir.to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().to_string();
        std::fs::create_dir_all(
            crate::us_candle_store::manifest_path(&root)
                .parent()
                .expect("manifest parent"),
        )
        .unwrap();
        std::fs::write(
            crate::us_candle_store::manifest_path(&root),
            r#"[
              {"symbol":"IBM","exchcd":"81","exchange":"NYS","active":true,"source":["watchlist"]},
              {"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":true,"source":["watchlist"]}
            ]"#,
        )
        .unwrap();

        // 1) 요청이 축을 말하면 매니페스트보다 우선한다(호출자가 옳다고 본다).
        assert_eq!(
            resolve_exchcd(&root, Some("NAS"), "IBM"),
            ("82", exchange_basis::QUERY)
        );
        // 2) 미지정이면 매니페스트가 답한다 — 이것이 GE/IBM/KO 0봉을 없앤다.
        assert_eq!(
            resolve_exchcd(&root, None, "IBM"),
            ("81", exchange_basis::MANIFEST)
        );
        assert_eq!(
            resolve_exchcd(&root, Some("  "), "IBM"),
            ("81", exchange_basis::MANIFEST),
            "공백만 있는 값은 미지정이다"
        );
        // 3) 매니페스트에도 없으면 종전 기본값이되, 그 사실을 응답이 밝힌다.
        assert_eq!(
            resolve_exchcd(&root, None, "NOPE"),
            ("82", exchange_basis::DEFAULT)
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 반대 축은 81 ↔ 82 두 값뿐이다(LS 해외 차트 TR 규약).
    #[test]
    fn cross_axis_flips_between_the_two_ls_exchange_codes() {
        assert_eq!(other_exchcd("82"), "81");
        assert_eq!(other_exchcd("81"), "82");
    }

    /// 프로브로 알아낸 축은 **기억되고 다음 요청이 처음부터 그 축을 쓴다.**
    ///
    /// 기억하지 않으면 같은 URL 이 번갈아 다른 답을 낸다: 첫 요청은 반대 축에서
    /// 200봉을 찾아 내주지만 그 봉은 반대 축 캐시 키에 들어가고, 추측 축 키에는
    /// 빈 결과가 남아 두 번째 요청이 캐시 히트로 0봉을 돌려준다.
    #[test]
    fn probed_exchange_axis_is_remembered_for_later_requests() {
        // 매니페스트가 없는 임시 루트 — 프로브 기억이 유일한 단서가 되게 한다.
        let root_dir = crate::test_temp::TestTempDir::new("ls-overseas-chart-probe");
        let root = root_dir.as_str().to_owned();
        let symbol = format!("PROBE{}", std::process::id());

        assert_eq!(
            resolve_exchcd(&root, None, &symbol),
            ("82", exchange_basis::DEFAULT),
            "기억 전에는 종전 기본값(추측)이고 그 사실을 밝힌다"
        );
        remember_probed_exchcd(&symbol, "81");
        assert_eq!(
            resolve_exchcd(&root, None, &symbol),
            ("81", exchange_basis::PROBED),
            "기억 후에는 곧장 맞는 축으로 간다 — 빈 캐시에 히트하지 않는다"
        );
        // 요청이 축을 명시하면 기억보다 요청이 우선이다(호출자가 옳다고 본다).
        assert_eq!(
            resolve_exchcd(&root, Some("NAS"), &symbol),
            ("82", exchange_basis::QUERY)
        );
    }

    /// 축 근거는 응답 최상위에 실린다 — 조용한 빈 배열을 남기지 않기 위한 필드다.
    #[test]
    fn exchange_basis_is_attached_to_the_payload() {
        let body = with_exchange_basis(json!({"count": 0}), exchange_basis::RETRY_EMPTY);
        assert_eq!(body["exchange_source"], json!("cross_axis_retry_empty"));
        assert_eq!(body["count"], json!(0), "기존 필드를 덮지 않는다");
    }

    /// 페이지 상한이 LS 초당1 예산 안에 머무는지 — 한 요청이 5콜(5.5초)을 넘지
    /// 않아야 게이트웨이 타임아웃 안에 끝난다.
    #[test]
    fn page_caps_stay_inside_the_ls_budget() {
        // 1분봉만 3페이지(1,320행/거래일), 나머지는 기본 폭에서 1페이지다.
        assert_eq!(minute_max_pages(1, 1), 3);
        assert_eq!(minute_max_pages(1, 5), 5);
        for ncnt in [1u32, 3, 5, 10, 15, 30, 60, 120, 240] {
            for days in 1..=max_minute_days(ncnt) {
                assert!(minute_max_pages(ncnt, days) <= 5, "{ncnt}m/{days}d");
            }
            // 주기별 **기본** 폭은 어떤 주기에서도 1분봉(3페이지)을 넘지 않는다.
            assert!(
                minute_max_pages(ncnt, default_minute_days(ncnt)) <= 3,
                "{ncnt}m 기본 폭이 3페이지를 넘는다"
            );
        }
        // 1200 캘린더일 ≈ 828 거래일 → 500행 페이지 2장.
        assert_eq!(daily_max_pages("D", Some(1200)), 2);
        assert_eq!(daily_max_pages("D", Some(20_000)), 3);
        assert_eq!(daily_max_pages("W", Some(20_000)), 1);
        assert_eq!(daily_max_pages("D", Some(100)), 1);
        // 미지정도 종전 기본 창(1,200일)과 **같은 페이지 수**다 — 깊이만 늘고
        // 콜 비용은 그대로여야 한다.
        for period in ["D", "W", "M", "Y"] {
            assert_eq!(
                daily_max_pages(period, None),
                daily_max_pages(period, Some(DAILY_LEGACY_DEFAULT_DAYS)),
                "{period} 미지정 요청이 종전보다 비싸졌다"
            );
        }
    }

    /// `days` 미지정 요청의 LS 하한은 **이미 지불하는 페이지가 담는 만큼**이다.
    ///
    /// 종전 1,200일 창은 월봉 1페이지(500행)에 39봉만 담아 오고 461행을 비운 채
    /// 같은 1.1초를 썼다. 깊이는 페이지가 정하고, 우리가 고른 숫자가 정하지 않는다.
    #[test]
    fn unspecified_days_asks_for_as_much_as_the_pages_can_carry() {
        // 페이지가 담는 폭 = daily_live_max_back × 페이지 수(요청 상한에서 멈춤).
        assert_eq!(daily_default_back("D"), 724 * 2);
        assert_eq!(daily_default_back("W"), 3_500);
        assert_eq!(daily_default_back("M"), 15_200);
        assert_eq!(daily_default_back("Y"), DAILY_MAX_BACK_DAYS);
        for period in ["D", "W", "M", "Y"] {
            // 종전 창보다 좁아지는 주기가 하나라도 있으면 그건 회귀다.
            assert!(
                daily_default_back(period) >= DAILY_LEGACY_DEFAULT_DAYS as i64,
                "{period} 기본 폭이 종전보다 좁다"
            );
            assert!(daily_default_back(period) <= DAILY_MAX_BACK_DAYS);
        }
        // 월봉 기준 41년 — 종전 39.4개월에서 실제 LS 보유(2011-01~)를 덮는 폭이 됐다.
        assert!(daily_default_back("M") as f64 / 30.44 > 480.0);
    }

    /// **이번 회귀의 핵심 규약**: 일봉 계열 `days` 미지정 요청은 스토어 읽기에
    /// 창을 걸지 않는다. 명시하면 그때만 창이 선다.
    #[test]
    fn store_read_window_exists_only_when_the_request_asked_for_one() {
        let edate = "20260809";

        // 미지정 — 읽기 하한이 아예 없다(= 스토어 전량).
        let auto = daily_windows("M", edate, None);
        assert_eq!(auto.store_floor, None, "미지정 요청에 읽기 창이 섰다");
        assert_eq!(auto.explicit_sdate, None);
        // 문턱은 종전 폭 그대로 — 넓히면 2011년까지 판 스토어가 매번 LS 로 떨어진다.
        assert_eq!(
            auto.guard_sdate,
            us_session::shift_yyyymmdd(edate, -(DAILY_LEGACY_DEFAULT_DAYS as i64))
        );
        // 미스 경로 하한만 페이지가 담는 만큼 넓다.
        assert_eq!(
            auto.fetch_sdate,
            us_session::shift_yyyymmdd(edate, -daily_default_back("M"))
        );

        // 명시 — 세 하한이 전부 같은 날짜다(요청자가 폭을 정했으므로).
        let asked = daily_windows("M", edate, Some(1200));
        let sdate = us_session::shift_yyyymmdd(edate, -1200);
        assert_eq!(asked.explicit_sdate.as_deref(), Some(sdate.as_str()));
        assert_eq!(asked.guard_sdate, sdate);
        assert_eq!(asked.fetch_sdate, sdate);
        assert_eq!(asked.store_floor, Some(store_floor_ts(&sdate, false)));

        // clamp 는 종전 그대로 1..=20,000.
        assert_eq!(daily_windows("D", edate, Some(0)).explicit_days, Some(1));
        assert_eq!(
            daily_windows("D", edate, Some(999_999)).explicit_days,
            Some(DAILY_MAX_BACK_DAYS as u32)
        );
    }

    /// 회귀 방지 — 굵은 주기가 1 거래일 상한에 묶여 MA20 조차 못 그리던 붕괴
    /// (실측 240분봉 6봉 / 120분봉 11봉 / 60분봉 22봉)를 다시 열지 않는다.
    ///
    /// 기준은 "MA120·볼린저(20)·RSI14 를 계산할 만큼의 봉"이고, 비용 기준은
    /// "기본 폭에서 1페이지"다(1분봉만 3페이지).
    #[test]
    fn coarse_minute_periods_get_enough_bars_for_ma120_in_one_page() {
        for (ncnt, min_bars) in [(60u32, 300usize), (120, 300), (240, 300)] {
            let days = default_minute_days(ncnt);
            let bars = minute_rows_per_trading_day(ncnt) as usize * days as usize;
            assert!(
                bars >= min_bars,
                "{ncnt}분봉 기본 폭 {days}거래일 = {bars}봉 (MA120 미달)"
            );
            assert_eq!(
                minute_max_pages(ncnt, days),
                1,
                "{ncnt}분봉이 1페이지를 넘는다"
            );
        }
        // 1/3/5분봉은 종전 그대로 1 거래일이다(비용 회귀 금지).
        for ncnt in [1u32, 3, 5] {
            assert_eq!(
                default_minute_days(ncnt),
                1,
                "{ncnt}분봉 기본 폭이 바뀌었다"
            );
        }
        // 상한도 주기별이다 — 1~15분봉은 종전 5일 그대로.
        for ncnt in [1u32, 3, 5, 10, 15] {
            assert_eq!(max_minute_days(ncnt), 5, "{ncnt}분봉 상한이 바뀌었다");
        }
        assert!(max_minute_days(240) >= 60);
    }

    /// **닫힌 미장 + 최신 스토어 = LS 콜 0.** 국장 `daily_live_leg_needed` 가 국장
    /// 첫 로드를 4.39초 → 0.036초로 만든 그 가드의 미장 판이다. 콜 1개당 LS 전역
    /// 페이스 1.1초이므로, 이 판정이 뒤집히면 그대로 지연으로 돌아온다.
    #[test]
    fn us_live_leg_is_skipped_only_when_the_store_already_covers_the_last_trading_day() {
        // 2026-08-16(일) 13:08 ET = 미장 CLOSED, 봉이 존재할 수 있는 마지막
        // 거래일은 금요일 2026-08-14 다.
        let sunday = us_session::local_yyyymmdd_hhmmss_to_epoch("20260816", "130800");
        assert!(!us_session::at(sunday).open, "주말은 닫혀 있어야 한다");
        assert!(
            !us_live_leg_needed("20260814", sunday),
            "금요일까지 차 있으면 주말에는 LS 가 더할 것이 없다"
        );
        assert!(
            !us_live_leg_needed("20260815", sunday),
            "스토어가 더 최신이어도 마찬가지다"
        );
        // 실측 스토어 상태(핫 25종 마지막 봉 2026-08-11)는 아직 금요일에 못 미친다
        // → 가드가 통과되고 라이브 레그가 그 공백을 메운다. 이 케이스에서 콜을
        // 없애면 8/12~8/14 확정봉 3행이 화면에서 사라진다.
        assert!(
            us_live_leg_needed("20260811", sunday),
            "스토어가 밀려 있으면 라이브 레그가 그 구간을 이어야 한다"
        );
        // 세션이 열려 있으면 스토어가 아무리 최신이어도 진행 중 봉 때문에 필요하다.
        let regular = us_session::local_yyyymmdd_hhmmss_to_epoch("20260814", "103000");
        assert!(us_session::at(regular).open);
        assert!(us_live_leg_needed("20260814", regular));
        // 파싱 불가한 커버리지(스토어 없음)는 **보수적으로 필요**로 본다.
        assert!(us_live_leg_needed("", sunday));
    }

    /// 스토어 히트 경로가 스토어 미스 경로보다 **비싼 콜을 쓰지 않는다**.
    /// (종전에는 스토어가 채워질수록 3콜 → 5콜로 늘었다.)
    #[test]
    fn store_hit_live_leg_never_costs_more_than_the_store_miss_leg() {
        // 종전 리터럴은 `minute_max_pages(2)` = **5** 였다(주기 무시). 종전 산식
        // `(days*2+1).clamp(2,5)` 도 days=1 에 3, days=2 에 5 를 냈다. 아래 실측
        // 기반 값들을 못박아 두면 둘 중 무엇이 되살아나도 여기서 깨진다.
        //
        // 행수는 [`minute_rows_per_trading_day`] = 1,320/ncnt 이고 페이지는 500행이다.
        for (ncnt, days, pages) in [
            (3u32, 1u32, 1u32), // 440행 — 데스크 기본 요청. 종전 산식이면 3.
            (3, 2, 2),          //   880행. 종전 리터럴/산식이면 5.
            (1, 1, 3),          // 1,320행 — 1분봉만 여러 페이지다.
            (1, 2, 5),          // 2,640행 → 6페이지지만 상한 5에서 잘린다.
            (240, 1, 1),        //     5행.
        ] {
            assert_eq!(minute_max_pages(ncnt, days), pages, "{ncnt}m/{days}d");
        }
        // 그리고 히트 레그가 미스 레그보다 **비싸질 수 없다**: 두 레그는 같은
        // `(ncnt, days)` 로 같은 함수를 부르므로, 이 함수가 그 두 인자 말고 다른
        // 것에 의존하지 않는다는 사실이 곧 그 보장이다(호출 순서·횟수 무관).
        for ncnt in [1u32, 3, 5, 15, 60, 240] {
            for days in 1..=max_minute_days(ncnt) {
                let first = minute_max_pages(ncnt, days);
                assert_eq!(
                    minute_max_pages(ncnt, days),
                    first,
                    "{ncnt}m/{days}d 비결정적"
                );
                assert!(first <= 5, "{ncnt}m/{days}d 가 LS 예산 상한을 넘는다");
            }
        }
        // 스토어 레그가 기여할 수 없는 폭(days=1)에서는 스토어를 읽지 않는다는 규약을
        // 산식으로 고정한다: keep_recent_trading_days(1) 이 남기는 거래일은 진행 중
        // 거래일 하나뿐이고, 그 거래일은 스토어에 절대 들어가지 않는다.
        assert_eq!(default_minute_days(1), 1);
    }

    #[test]
    fn n15_d_cache_cold_days_one_runs_live_before_any_store_miss() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "103000");
        let plan =
            minute_range_plan("20260908", 1, true, now, &std::collections::HashSet::new()).unwrap();
        assert!(plan.current_requested);
        assert!(plan.completed_trading_dates.is_empty());
        assert!(!minute_store_leg_usable(&plan, ""));
        assert_eq!(
            minute_leg_decision(true, plan.current_requested, true),
            MinuteLegDecision::FetchLive
        );
    }

    #[test]
    fn n15_d_cache_hit_keeps_successful_live_provenance() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let key = format!("82NFLX|g3203|1|1|20260908|t1|{BAR_LABEL_CACHE_TOKEN}");
        let mut result = fetch_with(vec![bar("20260908", "103000")]);
        result.prov.source = "live".into();
        result.prov.live_rows = 1;
        result.prov.live_leg_rows = 1;
        result.prov.live_leg_outcome = "bars".into();
        store_cache(&key, Arc::new(result), MINUTE_TTL, MINUTE_STALE);
        let hit = load_cache(&key, false).expect("cache hit");
        assert_eq!(hit.prov.source, "live");
        assert_eq!(hit.prov.live_leg_outcome, "bars");
        assert_eq!(hit.fetch.candles.len(), 1);
        reset_cache_for_test();
    }

    #[test]
    fn n15_d_explicit_historical_store_miss_uses_bounded_live_leg() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "103000");
        let plan =
            minute_range_plan("20260831", 3, true, now, &std::collections::HashSet::new()).unwrap();
        assert!(!plan.current_requested);
        assert_eq!(
            plan.completed_trading_dates,
            ["20260827", "20260828", "20260831"]
        );
        assert_eq!(plan.history_read_from.as_deref(), Some("20260826"));
        assert_eq!(
            minute_leg_decision(true, false, false),
            MinuteLegDecision::FetchLive
        );
        assert!(minute_plan_contains(&plan, &bar("20260831", "103000")));
        assert!(
            !minute_plan_contains(&plan, &bar("20260908", "103000")),
            "과거 edate를 무시한 최신 응답을 섞으면 안 된다"
        );
        assert_eq!(minute_max_pages(1, 3), 5, "기존 페이지 상한 유지");
    }

    #[test]
    fn n15_d_closed_and_holiday_days_read_the_last_completed_session() {
        let sunday = us_session::local_yyyymmdd_hhmmss_to_epoch("20260816", "130000");
        let weekend = minute_range_plan(
            "20260816",
            1,
            true,
            sunday,
            &std::collections::HashSet::new(),
        )
        .unwrap();
        assert!(!weekend.current_requested);
        assert_eq!(weekend.completed_trading_dates, ["20260814"]);
        assert_eq!(weekend.history_read_from.as_deref(), Some("20260813"));

        // 2026-09-07 Labor Day. 시각표만 보면 월요일이라 열려 있지만 정본 달력의
        // 휴장 증거가 current를 끄고 직전 금요일 완료 이력을 요구해야 한다.
        let holiday_now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260907", "103000");
        assert!(us_session::at(holiday_now).open, "시각표 대조군");
        let closed = [chrono::NaiveDate::from_ymd_opt(2026, 9, 7).unwrap()]
            .into_iter()
            .collect();
        let holiday = minute_range_plan("20260907", 1, true, holiday_now, &closed).unwrap();
        assert!(!holiday.current_requested);
        assert_eq!(holiday.completed_trading_dates, ["20260904"]);
        assert!(minute_store_leg_usable(&holiday, "20260904"));
    }

    #[test]
    fn n15_d_current_unavailable_is_not_a_fake_empty_success() {
        let mut result = fetch_with(vec![]);
        result.fetch.genuine_empty = true;
        result.prov.source = "live".into();
        result.prov.include_today = true;
        result.prov.live_leg_outcome = "no_row".into();
        result.prov.current_bar_state = "missing_retryable".into();
        let body = render(
            "NFLX",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &Arc::new(result),
            false,
            None,
        );
        assert_eq!(body["count"], 0);
        assert_ne!(body["empty_reason"], Value::Null);
        assert_eq!(body["live_leg_outcome"], "no_row");
        assert_eq!(body["current_bar_state"], "missing_retryable");
    }

    #[test]
    fn n15_d_true_history_gap_keeps_the_typed_store_miss_decision() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "103000");
        let closed = [chrono::NaiveDate::from_ymd_opt(2026, 9, 7).unwrap()]
            .into_iter()
            .collect();
        let plan = minute_range_plan("20260908", 1, false, now, &closed).unwrap();
        assert!(!plan.current_requested);
        assert_eq!(plan.completed_trading_dates, ["20260904"]);
        assert_eq!(plan.history_read_from.as_deref(), Some("20260903"));
        assert_eq!(
            minute_leg_decision(false, false, false),
            MinuteLegDecision::StoreMiss
        );
        assert_eq!(
            minute_leg_decision(false, false, true),
            MinuteLegDecision::StoreOnly
        );
    }

    /// 페이지 상한은 날짜별 한 봉으로 지울 수 없고, 중간 완료 거래일 공백도
    /// provider 종료 신호만으로 완전 이력이 되지 않는다.
    #[test]
    fn n15_d_provider_page_cap_and_middle_gap_stay_incomplete() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "103000");
        let plan =
            minute_range_plan("20260831", 3, true, now, &std::collections::HashSet::new()).unwrap();

        let capped = assess_minute_provider_fetch(
            &plan,
            vec![
                bar("20260827", "042000"),
                bar("20260828", "093000"),
                bar("20260831", "093000"),
            ],
            false,
            true,
            5,
            3,
        );
        assert!(capped.truncated, "날짜별 한 봉으로 페이지 절단을 지웠다");
        assert!(matches!(
            capped.issue,
            Some(MinuteProviderIssue::Incomplete(ref reason))
                if reason.contains("앞 경계")
        ));

        let gap = assess_minute_provider_fetch(
            &plan,
            vec![bar("20260827", "093000"), bar("20260831", "093000")],
            false,
            false,
            5,
            3,
        );
        assert!(gap.truncated);
        assert!(matches!(
            gap.issue,
            Some(MinuteProviderIssue::Incomplete(ref reason))
                if reason.contains("20260828")
        ));

        // 넓힌 sdate에 못 닿았어도 최신→과거 walk가 요청 첫 거래일보다 과거로
        // 실제 넘어갔다면 요청 범위는 완결이다. 이 증거가 있어야만 절단을 지운다.
        let crossed = assess_minute_provider_fetch(
            &plan,
            vec![
                bar("20260826", "093000"),
                bar("20260827", "093000"),
                bar("20260828", "093000"),
                bar("20260831", "093000"),
            ],
            false,
            true,
            5,
            3,
        );
        assert!(!crossed.truncated);
        assert!(crossed.issue.is_none());
        assert_eq!(
            crossed.candles.len(),
            3,
            "경계 증거용 과거 봉은 응답에서 제외"
        );
    }

    #[test]
    fn w4_empty_and_partial_chart_json_preserves_rows_without_evidence_permission() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908","103000");
        let plan = minute_range_plan("20260908",1,true,now,&std::collections::HashSet::new()).unwrap();
        let assessment = assess_minute_provider_fetch(&plan,vec![],false,false,3,1);
        assert!(assessment.issue.is_none());
        assert!(!assessment.truncated);
        assert_eq!(assessment.received_rows,0);
        let mut empty = fetch_with(vec![]);
        empty.fetch.genuine_empty = true;
        empty.prov.live_leg_outcome = "no_row".into();
        let body = render("AAPL","82","1m",Some(1),None,100,&Arc::new(empty),false,None);
        assert_eq!(body["candles"],json!([]));
        assert_eq!(body["count"],0);
        assert_eq!(body["empty_kind"],"axis_empty");
        let input = bar("20260908","093200");
        let mut partial = fetch_with(vec![input.clone()]);
        partial.fetch.truncated = true;
        partial.fetch.parse_errors = 1;
        partial.prov.intraday = Some(json!({"error":"generation_unavailable:calendar"}));
        let body = render("AAPL","82","1m",Some(1),None,100,&Arc::new(partial),false,None);
        assert_eq!(body["count"],1);
        assert_eq!(body["candles"][0]["ts"],input.ts);
        assert_eq!((body["candles"][0]["open"].as_f64(),body["candles"][0]["high"].as_f64(),body["candles"][0]["low"].as_f64(),body["candles"][0]["close"].as_f64(),body["candles"][0]["volume"].as_f64()),(Some(1.),Some(2.),Some(0.5),Some(1.5),Some(10.)));
        assert_eq!(body["intraday_evidence_result"]["error"],"generation_unavailable:calendar");
        assert_eq!(body["truncated"],true);
    }

    #[test]
    fn n15_d_out_of_range_provider_rows_are_not_axis_empty() {
        let now = us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "103000");
        let plan =
            minute_range_plan("20260831", 1, true, now, &std::collections::HashSet::new()).unwrap();
        let outside = assess_minute_provider_fetch(
            &plan,
            vec![bar("20260908", "093000"), bar("20260908", "093100")],
            false,
            false,
            3,
            1,
        );
        assert_eq!(outside.received_rows, 2, "필터 전 provider 행수를 잃었다");
        assert!(outside.candles.is_empty());
        let reason = match outside.issue {
            Some(MinuteProviderIssue::RangeUnavailable(reason)) => reason,
            other => panic!("범위 미확보 분류가 아니다: {other:?}"),
        };

        let mut result = fetch_with(vec![]);
        result.fetch.truncated = true;
        result.prov.source = "live".into();
        result.prov.live_leg_rows = outside.received_rows;
        result.prov.live_leg_outcome = "error".into();
        result.prov.live_error = Some(reason.clone());
        result.prov.provider_error_class = "range_unavailable".into();
        result.prov.provider_error_message = reason.clone();
        result.prov.truncated_reason = reason;
        let body = render(
            "NFLX",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &Arc::new(result),
            false,
            None,
        );
        assert_eq!(body["count"], 0);
        assert_eq!(body["empty_kind"], "fetch_failed");
        assert_ne!(body["empty_kind"], "axis_empty");
        assert_eq!(body["live_leg_rows"], 2);
        assert_eq!(body["live_leg_outcome"], "error");
        assert_eq!(body["provider_error_class"], "range_unavailable");
        assert!(body["empty_reason"]
            .as_str()
            .is_some_and(|text| text.contains("provider가 요청 범위를 확보하지 못했다")));
    }

    /// 일봉 계열 라이브 레그가 스토어 지연을 **1페이지 안에서** 잇는지.
    #[test]
    fn daily_live_window_bridges_the_store_lag() {
        assert_eq!(calendar_days_between("20260701", "20260807"), Some(37));
        assert_eq!(calendar_days_between("", "20260807"), None);
        // 30 거래일쯤 멈춘 스토어(≈43 캘린더일)는 D 의 1페이지 한도(724일) 안이라
        // 창을 넓혀 잇는다.
        assert!(43 + 2 <= daily_live_max_back("D"));
        // 3년 멈춘 스토어는 못 잇는다 → 스토어를 쓰지 않고 종전 LS 경로로 간다.
        assert!(1100 > daily_live_max_back("D"));
        assert!(daily_live_base_back("Y") < daily_live_max_back("Y"));
    }

    /// 캘린더가 아니라 **응답에 실제로 있는 거래일**로 자른다 — 주말/공휴일 지식이
    /// 필요 없고, 토스 캘린더 같은 외부 소스에 의존하지 않는다.
    #[test]
    fn recent_trading_days_cut_uses_dates_present_in_the_response() {
        let mut bars = vec![
            bar("20260806", "093000"),
            bar("20260806", "160000"),
            bar("20260807", "093000"),
            bar("20260807", "160000"),
        ];
        keep_recent_trading_days(&mut bars, 1);
        assert_eq!(bars.len(), 2);
        assert!(bars.iter().all(|b| b.local_date == "20260807"));

        let mut bars = vec![bar("20260806", "093000"), bar("20260807", "093000")];
        keep_recent_trading_days(&mut bars, 5);
        assert_eq!(bars.len(), 2, "요청 일수보다 적으면 그대로 둔다");
    }

    /// D14-c: 분봉의 `pre`/`regular`/`after` 는 한 줄 시간순이고, `daytime` 만
    /// 따로 남는다. 세션 필터가 정확히 일치해야 하는 것은 `daytime` 과 일봉뿐이다.
    #[test]
    fn minute_session_tokens_are_chronological_and_daytime_stays_separate() {
        // 2026-08-06 은 목요일이다. 목요일 21:30 ET 야간은 거래일이 금요일이라
        // 열려 있고(주간거래), 금요일 21:30 이었다면 거래일이 토요일이라 closed 다
        // — 계약본의 거래일 기준 주말 판정을 그대로 탄다.
        let data = Arc::new(fetch_with(vec![
            bar("20260806", "213000"), // daytime (거래일 2026-08-07)
            bar("20260807", "061500"), // premarket
            bar("20260807", "093000"), // regular
            bar("20260807", "151500"), // regular
            bar("20260807", "171500"), // after
        ]));
        for token in [
            us_session::PREMARKET,
            us_session::REGULAR,
            us_session::AFTER,
        ] {
            let filter = normalize_chart_session(Some(1), Some(token));
            assert_eq!(filter, None, "{token} 분봉 요청은 시간순으로 정규화된다");
            let out = render("AAPL", "82", "1m", Some(1), filter, 3000, &data, false, None);
            assert_eq!(out["count"], 4, "{token}");
            assert_eq!(out["session"], "all", "{token}");
            let times: Vec<_> = out["candles"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["local_time"].as_str().unwrap())
                .collect();
            assert_eq!(times, ["061500", "093000", "151500", "171500"], "{token}");
            for c in out["candles"].as_array().unwrap() {
                assert_ne!(c["session"], "daytime");
            }
        }
        // daytime 만 자기 필터를 유지한다.
        let filter = normalize_chart_session(Some(1), Some(us_session::DAYTIME));
        assert_eq!(filter, Some(us_session::DAYTIME));
        let daytime = render("AAPL", "82", "1m", Some(1), filter, 3000, &data, false, None);
        assert_eq!(daytime["count"], 1);
        assert_eq!(daytime["session"], "daytime");
        assert_eq!(daytime["candles"][0]["session"], "daytime");
        // 야간 봉의 거래일은 익일이다 — 이 값으로 잘라야 오버나이트 곡선이
        // 자정에서 두 조각 나지 않는다.
        assert_eq!(daytime["candles"][0]["trading_date"], "2026-08-07");
        assert_eq!(daytime["candles"][0]["local_date"], "20260806");

        let all = render("AAPL", "82", "1m", Some(1), None, 3000, &data, false, None);
        assert_eq!(all["count"], 4);
        assert_eq!(all["total_count"], 5);
        assert_eq!(all["session_counts"]["regular"], 2);
        assert_eq!(all["session_counts"]["after"], 1);
        assert_eq!(all["session_counts"]["daytime"], 1);
        assert_eq!(all["session_counts"]["closed"], 0);
        assert_eq!(all["session_unlabeled"], 0);

        // 일봉 계열의 세션 정규화는 기존 그대로다(정확 일치).
        let filter = normalize_chart_session(None, Some(us_session::REGULAR));
        assert_eq!(filter, Some(us_session::REGULAR));
        let daily = render("AAPL", "82", "D", None, filter, 3000, &data, false, None);
        assert_eq!(daily["count"], 2);
        assert_eq!(daily["session"], "regular");
    }

    /// 240m 경계 봉: 16:00 시작(애프터)은 포함, 20:00 시작(주간거래)은 제외.
    #[test]
    fn chronological_minute_filter_keeps_the_after_boundary_bar() {
        let data = Arc::new(fetch_with(vec![
            bar("20260806", "040000"), // premarket 04:00~08:00
            bar("20260806", "080000"), // premarket→regular 08:00~12:00
            bar("20260806", "160000"), // after 16:00~20:00
            bar("20260806", "200000"), // daytime 20:00~24:00
        ]));
        let out = render("AAPL", "82", "240m", Some(240), None, 3000, &data, false, None);
        let times: Vec<_> = out["candles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["local_time"].as_str().unwrap())
            .collect();
        assert_eq!(times, ["040000", "080000", "160000"]);
        assert_eq!(out["count"], 3);
        assert_eq!(out["session_counts"]["daytime"], 1);
    }

    /// 봉이 없을 때 **왜** 없는지가 항상 실린다. 조용한 빈 배열은 프론트가
    /// "이 세션엔 데이터가 없다"로 오독해 다른 세션으로 폴백하게 만든다.
    #[test]
    fn empty_results_always_carry_a_reason() {
        // (1) 세션 필터가 걸러낸 경우 — 전체엔 봉이 있다고 말해 준다.
        let data = Arc::new(fetch_with(vec![bar("20260807", "093000")]));
        let out = render(
            "AAPL",
            "82",
            "1m",
            Some(1),
            Some(us_session::AFTER),
            3000,
            &data,
            false,
            None,
        );
        assert_eq!(out["count"], 0);
        assert_eq!(out["total_count"], 1);
        assert!(out["empty_reason"].as_str().unwrap().contains("after"));
        // 기계 분기 어휘도 함께 — 국장(`store_routes::empty_series_kind`)과 같은 표다.
        assert_eq!(out["empty_kind"], "window");

        // (2) LS 가 자료 없음으로 답한 경우.
        let mut genuine = fetch_with(vec![]);
        genuine.fetch.genuine_empty = true;
        let out = render(
            "ZZZZ",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &Arc::new(genuine),
            false,
            None,
        );
        assert!(out["empty_reason"].as_str().unwrap().contains("IGW40011"));
        assert_eq!(out["empty_kind"], "axis_empty");

        // (3) stale 응답은 사유와 stale 표식을 함께 단다.
        let out = render(
            "AAPL",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &data,
            true,
            Some("LS 예산 초과"),
        );
        assert_eq!(out["stale"], true);
        assert_eq!(out["error"], "LS 예산 초과");

        // (4) 봉이 있으면 두 필드 모두 null — "행이 있는데 사유가 붙는" 일은 없다.
        let out = render("AAPL", "82", "1m", Some(1), None, 3000, &data, false, None);
        assert_eq!(out["count"], 1);
        assert!(out["empty_reason"].is_null());
        assert!(out["empty_kind"].is_null());
    }

    /// 응답이 현지 벽시계를 그대로 들고 나간다 — 프론트가 타임존을 다시
    /// 계산할 필요가 없어야 한다(요구사항 3). `ts`/`local_time` 은 구간 **시작**,
    /// `ts_end`/`local_time_end` 는 구간 끝(= LS 원문 라벨)이다.
    #[test]
    fn response_carries_local_wall_clock_with_both_interval_edges() {
        let data = Arc::new(fetch_with(vec![bar("20260807", "093000")]));
        let out = render("AAPL", "82", "1m", Some(1), None, 3000, &data, false, None);
        let c = &out["candles"][0];
        assert_eq!(c["local_date"], "20260807");
        assert_eq!(c["local_time"], "093000");
        assert_eq!(c["session"], "regular");
        assert_eq!(c["trading_date"], "2026-08-07");
        assert_eq!(out["bar_labeling"], us_session::BAR_LABELING);
        // 구간은 [ts, ts_end) 반열림이고 폭은 정확히 한 주기다.
        assert_eq!(c["local_time_end"], "093100");
        assert_eq!(c["local_date_end"], "20260807");
        assert_eq!(
            c["ts_end"].as_i64().unwrap() - c["ts"].as_i64().unwrap(),
            60
        );
        // ts 는 EDT(UTC-4) 기준 절대 epoch — 2026-08-07 09:30 ET = 13:30 UTC.
        assert_eq!(c["ts"].as_i64().unwrap(), 1_786_109_400);
        // KST(+9)로 해석하면(프론트 toKstTimestamp 버그) 13시간 어긋난다.
        assert_ne!(
            c["ts"].as_i64().unwrap(),
            crate::candle_time::kst_naive_to_epoch(
                chrono::NaiveDate::from_ymd_opt(2026, 8, 7)
                    .unwrap()
                    .and_hms_opt(9, 30, 0)
                    .unwrap()
            )
        );
        assert_eq!(out["timezone"], us_session::ZONE_NAME);
        assert_eq!(out["session_exact"], true);
        assert!(out["session_note"].as_str().unwrap().contains("귀속"));
    }

    /// `session_exact` 는 **격자가 세션 경계를 나누는가**다(주기 크기가 아니다).
    ///
    /// 종전 정의(`ncnt == 1`)는 두 방향으로 틀렸다: 1분봉도 끝 라벨 때문에 경계마다
    /// 한 봉씩 어긋나 있었고(= true 가 거짓말), 15분봉은 경계 570/960/1200/240 을
    /// 모두 나누므로 실제로는 정확한데 false 로 말하고 있었다.
    #[test]
    fn session_exactness_follows_grid_alignment_not_bucket_size() {
        let data = Arc::new(fetch_with(vec![bar("20260807", "093000")]));
        for (ncnt, want) in [(1u32, true), (3, true), (15, true), (7, false), (4, false)] {
            let out = render(
                "AAPL",
                "82",
                "1m",
                Some(ncnt),
                None,
                3000,
                &data,
                false,
                None,
            );
            assert_eq!(out["session_exact"], want, "{ncnt}분");
            assert_eq!(out["period"], format!("{ncnt}m"));
            // 추측(자정 정렬 격자 전제)임을 응답이 밝힌다.
            assert_eq!(out["session_exact_basis"], us_session::SESSION_EXACT_BASIS);
        }
        // 일봉 계열은 세션 개념이 없으므로 정확성을 주장하지 않는다.
        let out = render("AAPL", "82", "D", None, None, 3000, &data, false, None);
        assert_eq!(out["session_exact"], false);
    }

    /// 주간거래 창이 LS 헤더에서 확인됐는지를 응답이 스스로 말한다(요구 3).
    /// KIS BAQ 와의 한 시간 차이도 같은 필드에 남는다.
    #[test]
    fn daytime_window_states_its_source_and_the_kis_order_window_gap() {
        // 실측 헤더(2026-08-07 AAPL/NAS): s_time=200000, e_time=180000.
        let mut f = fetch_with(vec![bar("20260806", "213000")]);
        f.fetch.market_open_local = "200000".into();
        f.fetch.market_close_local = "180000".into();
        let out = render(
            "AAPL",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &Arc::new(f),
            false,
            None,
        );
        let src = &out["daytime_window_source"];
        assert_eq!(src["start_local"], "200000");
        assert_eq!(src["basis"], "ls_g3203_s_time");
        assert_eq!(src["confirmed_by_ls_header"], true);
        let note = src["note"].as_str().unwrap();
        assert!(note.contains("KST 10:00"), "{note}");
        assert!(note.contains("BAQ"), "{note}");
        // A header is shown as received, without promoting it to an all-date
        // supply verdict. Only a dated policy window may carry that state.
        let hours = out["market_hours_note"].as_str().unwrap();
        assert!(hours.contains("18:00"), "{hours}");
        assert!(hours.contains("미확인"), "{hours}");
        assert!(!hours.contains("공급 종료"), "{hours}");

        // 헤더가 다른 값을 주면 "계약본 표 단독"이라고 정직하게 말한다.
        let mut f = fetch_with(vec![bar("20260806", "213000")]);
        f.fetch.market_open_local = "210000".into();
        let out = render(
            "AAPL",
            "82",
            "1m",
            Some(1),
            None,
            3000,
            &Arc::new(f),
            false,
            None,
        );
        assert_eq!(out["daytime_window_source"]["basis"], "contract_table_only");
        assert_eq!(
            out["daytime_window_source"]["confirmed_by_ls_header"],
            false
        );
    }

    /// `date` 가 현지가 아니라 한국 일자였다면 ts 가 미래로 튄다 — 조용히 보정하지
    /// 않고 플래그를 세워 프로브가 필요함을 알린다(CLAUDE.md 19 추측 금지).
    #[test]
    fn future_timestamps_flag_a_suspect_date_basis() {
        let future = chrono::Utc::now().timestamp() + 30 * 3600;
        let mut b = bar("20260807", "093000");
        b.ts = future;
        let data = Arc::new(fetch_with(vec![b]));
        let out = render("AAPL", "82", "1m", Some(1), None, 3000, &data, false, None);
        assert_eq!(out["local_date_basis"], "suspect_kst");

        let sane = Arc::new(fetch_with(vec![bar("20260807", "093000")]));
        let out = render("AAPL", "82", "1m", Some(1), None, 3000, &sane, false, None);
        assert_eq!(out["local_date_basis"], "local");
    }

    /// 일봉은 세션 라벨을 지어내지 않는다.
    #[test]
    fn daily_series_have_no_invented_session_labels() {
        let daily = OverseasCandle {
            ts: us_session::local_yyyymmdd_hhmmss_to_epoch("20260807", ""),
            local_date: "20260807".into(),
            local_time: String::new(),
            trading_date: "2026-08-07".into(),
            session: None,
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 10.0,
            amount: 15.0,
        };
        let mut f = fetch_with(vec![daily]);
        f.fetch.tr = "g3204".into();
        f.fetch.gubun = "2".into();
        f.prov.source = "ls_g3204".into();
        let out = render(
            "AAPL",
            "82",
            "D",
            None,
            None,
            3000,
            &Arc::new(f),
            false,
            None,
        );
        assert_eq!(out["candles"][0]["session"], Value::Null);
        assert_eq!(out["session_unlabeled"], 1);
        assert_eq!(out["period"], "D");
        assert_eq!(out["gubun"], "2");
        assert_eq!(out["source"], "ls_g3204");
    }

    /// `CHART_CACHE` 는 프로세스 전역이라 이를 만지는 테스트는 **서로 직렬화해야
    /// 한다**. cargo 는 테스트를 스레드로 병렬 실행하므로, 직렬화가 없으면 한
    /// 테스트의 `reset_cache_for_test()` 가 다른 테스트의 적재와 단언 사이에
    /// 끼어들어 간헐 실패한다(실제로 `cache_evicts_on_total_bars_...` 가
    /// `entries: 4` 를 기대하는 자리에서 `2` 를 받아 깨졌다).
    /// 잠금 자체가 검사 대상이 아니므로 poisoning 은 무시하고 통과시킨다 —
    /// 안 그러면 먼저 깨진 테스트 하나가 나머지를 전부 가짜로 실패시킨다.
    static CACHE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_chart_cache() -> std::sync::MutexGuard<'static, ()> {
        CACHE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }


    /// Inject the prior 1m desk observation for `symbol` under the route's key.


    /// UC-3: 재수집 뒤 그 종목의 캐시만 두 거래소 축 모두 비운다(다른 종목·접두 겹침 유지).
    #[test]
    fn uc3_invalidate_symbol_cache_drops_only_that_symbol() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let keys = [
            format!("82AAPL|g3204|D|auto|20260925|t0|legacy|{BAR_LABEL_CACHE_TOKEN}"),
            format!("81AAPL|g3203|1|1|20260925|t1|legacy|{BAR_LABEL_CACHE_TOKEN}"),
            format!("82AAPLX|g3204|D|auto|20260925|t0|legacy|{BAR_LABEL_CACHE_TOKEN}"),
            format!("82MSFT|g3204|D|auto|20260925|t0|legacy|{BAR_LABEL_CACHE_TOKEN}"),
        ];
        for key in &keys {
            store_cache(key, Arc::new(fetch_with(vec![])), DAILY_TTL, DAILY_STALE);
        }
        assert_eq!(invalidate_symbol_cache("aapl"), 2);
        assert!(load_cache(&keys[0], true).is_none());
        assert!(load_cache(&keys[1], true).is_none());
        assert!(load_cache(&keys[2], true).is_some());
        assert!(load_cache(&keys[3], true).is_some());
        reset_cache_for_test();
    }

    /// 캐시는 (거래소·종목·TR·주기·구간)만으로 키를 만든다 — 세션/limit 이 키에
    /// 들어가면 탭을 옮길 때마다 LS 를 다시 때린다(CLAUDE.md 7).
    #[test]
    fn cache_round_trip_ignores_session_and_limit() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let key = format!("82AAPL|g3203|1|1|20260807|t1|{BAR_LABEL_CACHE_TOKEN}");
        assert!(load_cache(&key, false).is_none());
        store_cache(
            &key,
            Arc::new(fetch_with(vec![bar("20260807", "093000")])),
            MINUTE_TTL,
            MINUTE_STALE,
        );
        assert!(load_cache(&key, false).is_some());
        // 만료 창을 0 으로 주면 미스여야 한다(TTL 이 실제로 적용된다는 확인).
        let expired = format!("{key}|expired");
        store_cache(
            &expired,
            Arc::new(fetch_with(vec![bar("20260807", "093000")])),
            std::time::Duration::ZERO,
            std::time::Duration::ZERO,
        );
        assert!(load_cache(&expired, false).is_none());
        // 규약 세대가 키에 박혀 있어야 구·신 본문이 한 캐시에 섞이지 않는다.
        assert!(load_cache("82AAPL|g3203|1|1|20260807", false).is_none());
        // `include_today` 도 키의 일부다 — 안 그러면 옵트아웃 요청이 오늘 봉이
        // 들어 있는 캐시를 그대로 받아 "확정만"이 거짓말이 된다.
        let optout = format!("82AAPL|g3203|1|1|20260807|t0|{BAR_LABEL_CACHE_TOKEN}");
        assert!(load_cache(&optout, false).is_none());
        reset_cache_for_test();
    }

    /// 캐시가 **봉 수**로도 묶인다 — 일봉 계열이 스토어 전량을 담게 되면서
    /// 엔트리 하나가 828봉에서 수천 봉으로 커졌고, 엔트리 수만 세면 그 증가가
    /// 그대로 메모리 증가가 된다.
    #[test]
    fn cache_evicts_on_total_bars_not_only_on_entry_count() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        // 상한을 혼자 넘는 엔트리 하나 — 캐시를 비우고 자기만 남는다(무한 루프 없음).
        let huge = std::iter::repeat_with(|| bar("20260807", "093000"))
            .take(8)
            .collect::<Vec<_>>();
        let deep = Arc::new(fetch_with(huge));
        for i in 0..4 {
            store_cache(
                &format!("bars-key-{i}"),
                deep.clone(),
                MINUTE_TTL,
                MINUTE_STALE,
            );
        }
        let (entries, bars) = {
            let cache = CHART_CACHE.lock().unwrap();
            (cache.len(), cached_bars(&cache))
        };
        // 상한(2,000,000봉)에는 한참 못 미치므로 넷 다 살아 있어야 한다 —
        // 봉 기준 축출이 정상 규모에서 과잉 동작하지 않는다는 확인.
        assert_eq!(entries, 4);
        assert_eq!(bars, 32);
        assert!(bars < CACHE_MAX_BARS);
        reset_cache_for_test();
    }

    #[test]
    fn missing_retryable_is_never_stored_in_rust_chart_cache() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let mut data = fetch_with(vec![bar("20260807", "093000")]);
        data.prov.current_bar_state = "missing_retryable".into();
        store_cache("missing", Arc::new(data), MINUTE_TTL, MINUTE_STALE);
        assert!(load_cache("missing", true).is_none());
    }

    #[test]
    fn not_expected_rust_cache_never_crosses_retry_at() {
        let _serial = lock_chart_cache();
        reset_cache_for_test();
        let retry_ts = chrono::Utc::now().timestamp() + 37;
        let mut data = fetch_with(vec![]);
        data.prov.current_bar_state = "not_expected".into();
        data.prov.retry_at = rfc3339_epoch(retry_ts);
        store_cache(
            "not-expected",
            Arc::new(data),
            std::time::Duration::from_secs(600),
            std::time::Duration::from_secs(12 * 3600),
        );
        let retry_at =
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(retry_ts.max(0) as u64);
        let cache = CHART_CACHE.lock().unwrap();
        let entry = cache.get("not-expected").unwrap();
        assert!(entry.fresh_expires_at <= retry_at);
        assert!(entry.stale_expires_at <= retry_at);
        drop(cache);
        reset_cache_for_test();
    }

    /// g3204 D 저장 확정(익일 평일 09:30 ET) 경계를 캐시 TTL 이 가로지르지 않는다.
    #[test]
    fn daily_settlement_0930_boundary_cuts_0925_cache_and_finality_stays_provisional() {
        let et = |y, m, d, hh, mi| {
            us_session::local_naive_to_epoch(
                chrono::NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(hh, mi, 0)
                    .unwrap(),
            )
        };
        let long = std::time::Duration::from_secs(8 * 3600);
        let (retry, is_boundary) = daily_authority_retry(et(2026, 12, 7, 9, 25), long);
        assert_eq!(retry, et(2026, 12, 7, 9, 30));
        assert!(is_boundary, "09:25 ET 캐시는 09:30 ET 정산 경계에서 절단된다");
        let (retry, is_boundary) = daily_authority_retry(et(2026, 12, 7, 9, 31), long);
        assert_eq!(retry, et(2026, 12, 7, 16, 0));
        assert!(is_boundary);
        // ET 20:05 에도 당일 D 현재 봉은 부분 거래량이므로 final 이 아니다.
        assert_eq!(
            current_bar_finality("D", None, true, et(2026, 12, 7, 20, 5)),
            "provisional"
        );
    }

    #[test]
    fn current_daily_cache_never_crosses_close_or_settlement_authority_boundary() {
        let _serial = lock_chart_cache();
        for (key, now_text, boundary_text) in [
            (
                "forming-close",
                "2026-09-03T19:59:30Z",
                "2026-09-03T20:00:00Z",
            ),
            (
                "provisional-final",
                "2026-09-03T23:59:30Z",
                "2026-09-04T00:00:00Z",
            ),
        ] {
            reset_cache_for_test();
            let now = chrono::DateTime::parse_from_rfc3339(now_text)
                .unwrap()
                .timestamp();
            let boundary = chrono::DateTime::parse_from_rfc3339(boundary_text)
                .unwrap()
                .timestamp();
            let (retry, is_boundary) = daily_authority_retry(now, DAILY_TTL);
            assert_eq!(retry, boundary);
            assert!(is_boundary);

            let mut data = fetch_with(vec![bar("20260903", "160000")]);
            data.prov.current_bar_state = "present".into();
            data.prov.current_bar_finality = if key == "forming-close" {
                "forming".into()
            } else {
                "provisional".into()
            };
            data.prov.retry_at = rfc3339_epoch(retry);
            data.prov.authority_boundary_retry = true;
            store_cache(key, Arc::new(data), DAILY_TTL, DAILY_STALE);

            let cache = CHART_CACHE.lock().unwrap();
            let entry = cache.get(key).unwrap();
            let limit =
                std::time::UNIX_EPOCH + std::time::Duration::from_secs(boundary.max(0) as u64);
            assert!(entry.fresh_expires_at <= limit);
            assert!(entry.stale_expires_at <= limit);
            drop(cache);
        }
        reset_cache_for_test();
    }

    #[test]
    fn g3101_quote_seed_requires_complete_official_ohlcv() {
        let valid = json!({"g3101OutBlock": {
            "price":"105.5", "open":"100", "high":"110", "low":"99", "volume":"1234",
            "amount":"130000"
        }});
        let seed = quote_seed_from_g3101(&valid, "2026-09-03").expect("valid seed");
        assert_eq!(seed.trading_date, "2026-09-03");
        assert_eq!(seed.close, 105.5);
        assert_eq!(seed.volume, 1234.0);

        let missing_volume = json!({"g3101OutBlock": {
            "price":"105.5", "open":"100", "high":"110", "low":"99"
        }});
        assert!(quote_seed_from_g3101(&missing_volume, "2026-09-03").is_none());
    }

    #[test]
    fn g3101_quote_seed_capture_and_overlay_have_distinct_time_boundaries() {
        let regular = us_session::at(
            chrono::DateTime::parse_from_rfc3339("2026-09-03T15:33:00Z")
                .unwrap()
                .timestamp(),
        );
        assert!(quote_seed_capture_allowed("D", true, &regular));
        assert!(!quote_seed_capture_allowed("D", false, &regular));
        assert!(quote_seed_overlay_allowed(
            "D", true, &regular, false, false
        ));
        assert!(!quote_seed_overlay_allowed(
            "D", true, &regular, true, false
        ));
        assert!(!quote_seed_overlay_allowed(
            "D", true, &regular, false, true
        ));
        for period in ["W", "M", "Y"] {
            assert!(!quote_seed_capture_allowed(period, true, &regular));
            assert!(!quote_seed_overlay_allowed(
                period, true, &regular, false, false
            ));
        }

        let premarket = us_session::at(
            chrono::DateTime::parse_from_rfc3339("2026-09-03T10:00:00Z")
                .unwrap()
                .timestamp(),
        );
        assert!(!quote_seed_capture_allowed("D", true, &premarket));
        assert!(!quote_seed_overlay_allowed(
            "D", true, &premarket, false, false
        ));

        let after = us_session::at(
            chrono::DateTime::parse_from_rfc3339("2026-09-03T21:30:00Z")
                .unwrap()
                .timestamp(),
        );
        assert_eq!(after.code, us_session::AFTER);
        assert!(!quote_seed_capture_allowed("D", true, &after));
        assert!(quote_seed_overlay_allowed("D", true, &after, false, false));
    }

    #[test]
    fn official_daily_live_leg_starts_at_regular_open_and_stops_after_aftermarket() {
        let at = |text| {
            chrono::DateTime::parse_from_rfc3339(text)
                .unwrap()
                .timestamp()
        };
        assert!(!official_daily_live_leg_allowed(
            "D",
            at("2026-09-03T01:00:00Z")
        )); // daytime
        assert!(!official_daily_live_leg_allowed(
            "D",
            at("2026-09-03T12:00:00Z")
        )); // premarket
        assert!(official_daily_live_leg_allowed(
            "D",
            at("2026-09-03T14:00:00Z")
        )); // regular
        assert!(official_daily_live_leg_allowed(
            "D",
            at("2026-09-03T21:30:00Z")
        )); // after
        assert!(!official_daily_live_leg_allowed(
            "D",
            at("2026-09-04T01:00:00Z")
        )); // next daytime
        assert!(official_daily_live_leg_allowed(
            "W",
            at("2026-09-03T01:00:00Z")
        ));
    }

    #[test]
    fn regular_quote_seed_is_durably_preserved_and_reused_only_for_the_same_date() {
        let root_dir = crate::test_temp::TestTempDir::new("us-regular-seed");
        let root = root_dir.to_path_buf();
        let _ = std::fs::remove_dir_all(&root);
        let payload = json!({"g3101OutBlock": {
            "price":"105.5", "open":"100", "high":"110", "low":"99", "volume":"1234"
        }});
        let seed = quote_seed_from_g3101(&payload, "2026-09-03").unwrap();
        preserve_regular_daily_seed(
            root.to_string_lossy().as_ref(),
            "82",
            "aapl",
            &seed,
            chrono::DateTime::parse_from_rfc3339("2026-09-03T15:33:00Z")
                .unwrap()
                .timestamp(),
        );
        let restored =
            load_regular_daily_seed(root.to_string_lossy().as_ref(), "82", "AAPL", "2026-09-03")
                .expect("same-date durable seed");
        assert_eq!(restored.candle.trading_date, "2026-09-03");
        assert_eq!(restored.candle.close, 105.5);
        assert_eq!(restored.captured_at, "2026-09-03T15:33:00+00:00");
        assert!(load_regular_daily_seed(
            root.to_string_lossy().as_ref(),
            "82",
            "AAPL",
            "2026-09-04"
        )
        .is_none());
        let ledger =
            std::fs::read_to_string(regular_daily_seed_path(root.to_string_lossy().as_ref()))
                .expect("durable ledger");
        assert!(ledger.contains("captured_at"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn current_daily_authority_distinguishes_seed_missing_and_not_expected() {
        let regular_now = chrono::DateTime::parse_from_rfc3339("2026-09-03T15:33:00Z")
            .unwrap()
            .timestamp();
        let payload = json!({"g3101OutBlock": {
            "price":"105.5", "open":"100", "high":"110", "low":"99", "volume":"1234"
        }});
        let seed = quote_seed_from_g3101(&payload, "2026-09-03").unwrap();
        let mut seeded = fetch_with(vec![seed.clone()]);
        seeded.prov.quote_seed_ts = Some(seed.ts);
        finalize_current_bar_authority(
            &mut seeded.prov,
            &seeded.fetch.candles,
            "D",
            None,
            regular_now,
        );
        assert_eq!(seeded.prov.current_bar_state, "seeded");
        assert_eq!(seeded.prov.current_bar_source, "quote_seed");
        let body = render("AAPL", "82", "D", None, None, 10, &seeded, false, None);
        assert_eq!(body["candles"][0]["origin"], "quote_seed");

        let weekly_bar = quote_seed_from_g3101(&payload, "2026-08-31").unwrap();
        let mut weekly = fetch_with(vec![weekly_bar]);
        finalize_current_bar_authority(
            &mut weekly.prov,
            &weekly.fetch.candles,
            "W",
            None,
            regular_now,
        );
        assert_eq!(
            weekly.prov.current_bar_state, "present",
            "현재 주의 공식 봉은 행 날짜가 오늘과 달라도 같은 버킷이다",
        );

        let mut missing = fetch_with(vec![]);
        finalize_current_bar_authority(
            &mut missing.prov,
            &missing.fetch.candles,
            "D",
            None,
            regular_now,
        );
        assert_eq!(missing.prov.current_bar_state, "missing_retryable");
        assert!(missing.prov.current_bar_ts.is_none());

        let after_now = chrono::DateTime::parse_from_rfc3339("2026-09-03T21:30:00Z")
            .unwrap()
            .timestamp();
        let mut provisional = fetch_with(vec![seed]);
        provisional.prov.quote_seed_ts = provisional.fetch.candles.first().map(|bar| bar.ts);
        finalize_current_bar_authority(
            &mut provisional.prov,
            &provisional.fetch.candles,
            "D",
            None,
            after_now,
        );
        assert_eq!(provisional.prov.current_bar_state, "seeded");
        assert_eq!(provisional.prov.current_bar_finality, "provisional");

        let premarket_now = chrono::DateTime::parse_from_rfc3339("2026-09-03T10:00:00Z")
            .unwrap()
            .timestamp();
        finalize_current_bar_authority(
            &mut missing.prov,
            &missing.fetch.candles,
            "D",
            None,
            premarket_now,
        );
        assert_eq!(missing.prov.current_bar_state, "not_expected");
        let daytime_now = chrono::DateTime::parse_from_rfc3339("2026-09-03T01:00:00Z")
            .unwrap()
            .timestamp();
        finalize_current_bar_authority(
            &mut missing.prov,
            &missing.fetch.candles,
            "D",
            None,
            daytime_now,
        );
        assert_eq!(missing.prov.current_bar_state, "not_expected");

        let closed_now = chrono::DateTime::parse_from_rfc3339("2026-09-05T15:33:00Z")
            .unwrap()
            .timestamp();
        finalize_current_bar_authority(
            &mut missing.prov,
            &missing.fetch.candles,
            "D",
            None,
            closed_now,
        );
        assert_eq!(missing.prov.current_bar_state, "not_expected");
    }

    /// `include_today` 파싱 — 이 경로는 기본 ON 이다(국장 `/api/candles/:code` 는
    /// 기본 OFF). 스토어를 붙였다고 화면에서 오늘 봉이 사라지면 안 되기 때문이다.
    #[test]
    fn include_today_defaults_on_for_the_chart_route() {
        assert!(parse_include_today(None));
        assert!(parse_include_today(Some("")));
        assert!(parse_include_today(Some("1")));
        for off in ["0", "false", "no", "OFF", " off "] {
            assert!(!parse_include_today(Some(off)), "{off}");
        }
    }

    /// 스토어 봉과 라이브 봉은 **ts 키**로 합쳐지고 라이브가 이긴다 — 두 소스가
    /// 같은 `interval_start` 규약이므로 ts 가 같으면 같은 봉이다.
    #[test]
    fn minute_merge_lets_live_override_the_store_on_the_same_ts() {
        let mut store = bar("20260807", "093000");
        store.close = 1.0;
        store.volume = 100.0;
        let older = bar("20260807", "092900");
        let mut live = bar("20260807", "093000");
        live.close = 2.0;
        live.volume = 200.0;
        let newer = bar("20260807", "093100");
        let merged = merge_minute_by_ts(vec![older, store], vec![live, newer]);
        assert_eq!(merged.len(), 3, "겹치는 분이 두 봉으로 남으면 안 된다");
        assert_eq!(merged[1].close, 2.0, "라이브가 스토어를 덮는다");
        assert_eq!(merged[1].volume, 200.0);
        // ts 오름차순이 유지된다.
        assert!(merged.windows(2).all(|w| w[0].ts < w[1].ts));
    }

    /// 일봉 계열은 **캘린더 버킷 키**로 합친다 — W/M/Y 는 진행 중 버킷이 날마다
    /// 다른 ts 로 오므로 ts 로만 보면 같은 주가 두 봉으로 남는다(국장 실측 근거는
    /// series_fetch::merge_store_and_live_daily 주석).
    #[test]
    fn daily_merge_collapses_the_in_progress_bucket() {
        let daily = |date: &str| OverseasCandle {
            ts: us_session::local_yyyymmdd_hhmmss_to_epoch(date, ""),
            local_date: date.to_string(),
            local_time: String::new(),
            trading_date: us_session::hyphenate_yyyymmdd(date),
            session: None,
            open: 1.0,
            high: 2.0,
            low: 0.5,
            close: 1.5,
            volume: 10.0,
            amount: 0.0,
        };
        // 스토어에 2026-08-03(월) 스탬프의 주봉이, 라이브에 같은 주 08-07(금)
        // 스탬프의 진행 중 주봉이 온다 — ts 는 다르지만 같은 ISO 주다.
        let merged = merge_daily_by_bucket(
            vec![daily("20260727"), daily("20260803")],
            vec![daily("20260807")],
            "W",
        );
        assert_eq!(merged.len(), 2, "같은 주가 두 봉으로 남으면 안 된다");
        assert_eq!(
            merged[1].local_date, "20260807",
            "라이브 봉이 그 주를 대표한다"
        );
        // D 는 버킷 == 날짜라 결국 날짜 upsert 다.
        let d = merge_daily_by_bucket(
            vec![daily("20260806"), daily("20260807")],
            vec![daily("20260807")],
            "D",
        );
        assert_eq!(d.len(), 2);
        // 라이브가 없으면 스토어 그대로(무해한 no-op).
        let none = merge_daily_by_bucket(vec![daily("20260806")], vec![], "D");
        assert_eq!(none.len(), 1);
    }

    // --- 스토어 깊이 회귀 (고정 픽스처) -----------------------------------
    //
    // 아래 픽스처는 실측 스토어 파일의 **모양**을 그대로 재현한다
    // (`data/candle-store/equity/us/{D,W,M,Y}/AAPL.csv`, 2026-08-09 실측):
    //   D 3,922행 first_ts=1294012800(2011-01-03) last_ts=1786060800(2026-08-07)
    //   W   821행 first_ts=1294358400(2011-01-07)
    //   M   188행 first_ts=1296432000(2011-01-31)
    //   Y    16행 first_ts=1325203200(2011-12-30)
    // 행수와 경계 ts 를 실측에 맞췄고 OHLCV 는 자리 채움이다 — 검증 대상이 값이
    // 아니라 **몇 행이 나오는가**이기 때문이다.

    /// 임시 데이터 루트 + 일봉 계열 픽스처 스토어.
    fn daily_store_fixture(tag: &str) -> crate::test_temp::TestTempDir {
        let root = crate::test_temp::TestTempDir::new(&format!("ls-overseas-store-{tag}"));
        for (period, bars) in [
            ("D", fixture_daily_bars()),
            ("W", fixture_weekly_bars()),
            ("M", fixture_monthly_bars()),
            ("Y", fixture_yearly_bars()),
        ] {
            let dir = crate::us_candle_store::us_store_dir(root.as_str()).join(period);
            std::fs::create_dir_all(&dir).unwrap();
            let mut buf = String::new();
            for ts in bars {
                buf.push_str(&format!("{ts},1,2,0.5,1.5,10\n"));
            }
            std::fs::write(dir.join("AAPL.csv"), buf).unwrap();
        }
        root
    }

    /// 일봉 ts = 그 ET 날짜의 UTC 자정.
    fn day_ts(y: i32, m: u32, d: u32) -> i64 {
        chrono::NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
    }

    /// 2011-01-03 ~ 2026-08-07 의 평일(주말만 제외). 실측 3,922행에 가까운 규모이며,
    /// 검증에 필요한 성질은 "1,200일 창보다 훨씬 깊다"이다.
    fn fixture_daily_bars() -> Vec<i64> {
        use chrono::Datelike;
        let mut out = Vec::new();
        let mut d = chrono::NaiveDate::from_ymd_opt(2011, 1, 3).unwrap();
        let end = chrono::NaiveDate::from_ymd_opt(2026, 8, 7).unwrap();
        while d <= end {
            if d.weekday().num_days_from_monday() < 5 {
                out.push(d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp());
            }
            d = d.succ_opt().unwrap();
        }
        out
    }

    /// 2011-01-07 부터 매주 금요일 + 진행 중 주(2026-08-07).
    fn fixture_weekly_bars() -> Vec<i64> {
        let mut out = Vec::new();
        let mut d = chrono::NaiveDate::from_ymd_opt(2011, 1, 7).unwrap();
        let end = chrono::NaiveDate::from_ymd_opt(2026, 8, 7).unwrap();
        while d <= end {
            out.push(d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp());
            d += chrono::Duration::days(7);
        }
        out
    }

    /// 2011-01-31 ~ 2026-07-31 월말 187봉 + 진행 중 월(2026-08-07) = **실측 188행**.
    fn fixture_monthly_bars() -> Vec<i64> {
        let mut out = Vec::new();
        for y in 2011..=2026 {
            for m in 1..=12u32 {
                if y == 2026 && m > 7 {
                    break;
                }
                let first_next = if m == 12 {
                    chrono::NaiveDate::from_ymd_opt(y + 1, 1, 1).unwrap()
                } else {
                    chrono::NaiveDate::from_ymd_opt(y, m + 1, 1).unwrap()
                };
                let last = first_next.pred_opt().unwrap();
                out.push(last.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp());
            }
        }
        out.push(day_ts(2026, 8, 7));
        out
    }

    /// 2011-12-30 ~ 2025-12-31 연말 15봉 + 진행 중 해(2026-08-07) = **실측 16행**.
    fn fixture_yearly_bars() -> Vec<i64> {
        let mut out = vec![day_ts(2011, 12, 30)];
        for y in 2012..=2025 {
            out.push(day_ts(y, 12, 31));
        }
        out.push(day_ts(2026, 8, 7));
        out
    }

    /// 스토어 히트 경로가 읽는 행수 — [`build_chart`] 의 일봉 스토어 레그와 **같은
    /// canonical reader 계약과 같은 파일을 읽고 동일 창을 적용한다.
    fn store_leg_rows(root: &str, period: &str, edate: &str, days: Option<u32>) -> usize {
        struct TestSink;
        impl crate::historical_reader::BackfillSink for TestSink {
            fn submit(
                &self,
                _request: crate::historical_reader::BackfillRequest,
            ) -> Result<(), String> {
                Ok(())
            }
        }
        let win = daily_windows(period, edate, days);
        let key = crate::historical_reader::HistoricalKey {
            asset: crate::historical_reader::AssetClass::EquityUs,
            market: "us".to_string(),
            symbol: "AAPL".to_string(),
            timeframe: period.to_string(),
            physical_id: None,
            identity_map_revision: None,
        };
        let mut rows =
            match crate::historical_reader::read_required(root, key, None, None, &TestSink) {
                Ok(rows) => rows,
                Err(crate::historical_reader::HistoricalReadError::StoreMiss(_)) => return 0,
                Err(error) => panic!("canonical store read failed: {error}"),
            };
        let ceil = store_floor_ts(edate, false);
        rows.retain(|row| win.store_floor.is_none_or(|floor| row.ts >= floor) && row.ts <= ceil);
        rows.len()
    }

    /// **관측된 결함의 회귀 고정.** 월봉 요청이 188행을 갖고도 41봉만 돌려줬다.
    ///
    /// 범인은 `daily_max_pages` 가 아니었다 — 그 캡은 스토어 **미스** 경로에서만
    /// 불리고, M 은 어차피 1페이지(500개월)라 닿을 수도 없다. 실제 원인은 기본
    /// `days=1200` 이 `store_floor_ts` 를 거쳐 디스크 읽기 하한이 된 것이고,
    /// 1200/30.44 = 39.4 개월이 관측된 41봉과 정확히 일치한다.
    #[test]
    fn monthly_store_hit_returns_every_stored_bar_not_a_1200_day_window() {
        let root_dir = daily_store_fixture("monthly");
        let root = root_dir.as_str();
        let edate = "20260809";

        // 픽스처가 실측 파일과 같은 규모인지 먼저 못박는다.
        assert_eq!(fixture_monthly_bars().len(), 188, "실측 M 188행");

        // 수정 전 동작(창 1,200일)을 재현 — 이것이 관측된 41봉이다.
        assert_eq!(
            store_leg_rows(root, "M", edate, Some(1200)),
            41,
            "1,200일 창은 39.4개월 = 41봉이다(관측된 증상)"
        );
        // 수정 후: 폭을 지정하지 않으면 **가진 것 전부**.
        assert_eq!(
            store_leg_rows(root, "M", edate, None),
            188,
            "스토어가 188행인데 그보다 적게 나가면 백필한 의미가 없다"
        );

    }

    /// 주기별(D/W/M/Y) 전부 — 스토어가 깊으면 깊은 만큼 다 나간다.
    #[test]
    fn every_daily_period_serves_its_full_store_depth() {
        let root_dir = daily_store_fixture("periods");
        let root = root_dir.as_str();
        let edate = "20260809";
        for (period, expected) in [
            ("D", fixture_daily_bars().len()),
            ("W", fixture_weekly_bars().len()),
            ("M", fixture_monthly_bars().len()),
            ("Y", fixture_yearly_bars().len()),
        ] {
            assert_eq!(
                store_leg_rows(root, period, edate, None),
                expected,
                "{period} 스토어 전량이 안 나온다"
            );
            // 명시 창은 종전 그대로 존중한다(호출자가 폭을 정했으면 그게 옳다).
            assert!(
                store_leg_rows(root, period, edate, Some(400)) < expected,
                "{period} 명시 창이 무시됐다"
            );
        }
    }

    /// 스토어가 없으면 읽을 것도 없다 — 종전 LS 경로로 떨어지는 조건이 그대로다.
    #[test]
    fn missing_store_reads_nothing_and_keeps_the_ls_fallback_window() {
        let root_dir = crate::test_temp::TestTempDir::new("ls-overseas-store-none");
        let missing = root_dir.join("missing");
        let root = missing.to_str().unwrap();
        assert_eq!(store_leg_rows(root, "M", "20260809", None), 0);
        assert_eq!(store_leg_rows(root, "D", "20260809", Some(1200)), 0);
        // 폴백 경로의 하한/페이지는 스토어 유무와 무관하게 정해진다.
        let win = daily_windows("D", "20260809", None);
        assert_eq!(
            win.fetch_sdate,
            us_session::shift_yyyymmdd("20260809", -daily_default_back("D"))
        );
        assert_eq!(daily_max_pages("D", win.explicit_days), 2);
    }

    /// 요청 `limit` 이 가진 것보다 크면 **가진 만큼 전부** 나간다.
    #[test]
    fn limit_larger_than_the_series_returns_everything() {
        let bars: Vec<OverseasCandle> = (1..=188)
            .map(|i| {
                let mut c = bar("20260807", "093000");
                c.ts = 1_000_000 + i as i64 * 86_400;
                c
            })
            .collect();
        let result = fetch_with(bars);

        // limit > 보유 → 전량 + "안 잘렸다".
        let body = render("AAPL", "82", "M", None, None, 20_000, &result, false, None);
        assert_eq!(body["count"], json!(188));
        assert_eq!(body["total_count"], json!(188));
        assert_eq!(body["limit_truncated"], json!(false));
        assert_eq!(body["limit"], json!(20_000));

        // limit < 보유 → 최신 우선으로 자르고 **그 사실을 밝힌다**.
        let cut = render("AAPL", "82", "M", None, None, 50, &result, false, None);
        assert_eq!(cut["count"], json!(50));
        assert_eq!(cut["total_count"], json!(188), "전체 개수는 그대로 밝힌다");
        assert_eq!(cut["limit_truncated"], json!(true));
        let first = cut["candles"][0]["ts"].as_i64().unwrap();
        assert_eq!(first, 1_000_000 + 139 * 86_400, "최신 50봉이 남아야 한다");
    }

    /// 일봉 계열 기본 `limit` 은 하한 1985-01-01 까지의 거래일 수보다 크다 —
    /// **기본값이 깊이를 자르지 않는다.** 분봉은 종전 3,000 그대로다.
    #[test]
    fn default_limit_never_caps_a_full_daily_history() {
        assert_eq!(default_limit(Some(1)), 3_000);
        assert_eq!(default_limit(Some(240)), 3_000);
        // 1985-01-01 ~ 2026 = 42년 × 약 252 거래일 ≈ 10,600행.
        assert!(default_limit(None) > 42 * 252);
        // 실측 AAPL D 3,922행이 종전 기본값 3,000 에 잘렸다.
        assert!(default_limit(None) > 3_922);
    }

    /// `store_coverage` 가 최고령 봉·최신 봉·행수를 싣는다(요구 3).
    #[test]
    fn store_coverage_reports_oldest_newest_and_row_count() {
        let mut result = fetch_with(vec![bar("20260807", "093000")]);
        result.prov = Provenance {
            source: "store+live".into(),
            store_rows: 187,
            live_rows: 1,
            store_from: "20110131".into(),
            store_to: "20260807".into(),
            store_read_rows: 188,
            store_period: "M".into(),
            store_used: true,
            store_window_applied: false,
            store_window_from: String::new(),
            include_today: true,
            ..Default::default()
        };
        let body = render("AAPL", "82", "M", None, None, 20_000, &result, false, None);
        let cov = &body["store_coverage"];
        assert_eq!(cov["from"], json!("20110131"), "가장 오래된 봉");
        assert_eq!(cov["to"], json!("20260807"), "가장 최신 봉");
        assert_eq!(cov["rows"], json!(188), "스토어에서 읽어 온 행수");
        assert_eq!(cov["period"], json!("M"), "어느 파일에서 읽었는가");
        assert_eq!(cov["used"], json!(true));
        assert_eq!(cov["window_applied"], json!(false));
        assert_eq!(body["truncated"], json!(false));
        assert_eq!(body["truncated_reason"], json!(""));
    }

    /// 스토어를 **안 쓴** 응답도 적재 깊이는 밝힌다 — 숨기면 얕은 적재가 LS 폴백
    /// 뒤에 가려져 영영 안 보인다.
    #[test]
    fn store_depth_is_reported_even_when_the_response_fell_back_to_ls() {
        let mut result = fetch_with(vec![bar("20260807", "093000")]);
        result.fetch.truncated = true;
        result.prov = Provenance {
            source: "ls_g3204".into(),
            live_rows: 1,
            store_from: "20260601".into(),
            store_to: "20260610".into(),
            store_period: "D".into(),
            store_used: false,
            truncated_reason: daily_read_cap_reason(3),
            include_today: true,
            ..Default::default()
        };
        let body = render("AAPL", "82", "D", None, None, 20_000, &result, false, None);
        let cov = &body["store_coverage"];
        assert_eq!(cov["from"], json!("20260601"));
        assert_eq!(
            cov["used"],
            json!(false),
            "이번엔 안 썼다는 사실까지 밝힌다"
        );
        assert_eq!(cov["rows"], json!(0));
        assert!(
            cov["note"].as_str().unwrap().contains("쓰지 않았다"),
            "안 쓴 커버리지를 이 차트의 출처로 읽게 두면 안 된다: {}",
            cov["note"]
        );
        assert_eq!(body["truncated"], json!(true));
        assert!(
            body["truncated_reason"]
                .as_str()
                .unwrap()
                .contains("읽기 페이지 상한 3p"),
            "왜 잘렸는지를 말해야 화면이 '이게 전부'로 읽지 않는다"
        );

        // 파일 자체가 없으면 커버리지는 null 이다(0 으로 지어내지 않는다).
        let bare = fetch_with(vec![bar("20260807", "093000")]);
        let body = render("AAPL", "82", "D", None, None, 20_000, &bare, false, None);
        assert_eq!(body["store_coverage"], Value::Null);
    }

    /// 스토어 봉을 응답 모양으로 되돌릴 때 세션/거래일이 ts 에서 복원된다 —
    /// 스토어에 세션을 저장하지 않기로 한 결정이 성립하려면 이게 참이어야 한다.
    #[test]
    fn store_rows_restore_their_session_from_the_timestamp_alone() {
        let src = bar("20260806", "213000"); // 야간 주간거래(거래일은 익일)
        let stored =
            crate::candle::Candle::new(src.ts, src.open, src.high, src.low, src.close, src.volume);
        let back = crate::us_candle_store::from_store_candle(&stored, true);
        assert_eq!(back.local_date, "20260806");
        assert_eq!(back.local_time, "213000");
        assert_eq!(back.session, Some(us_session::DAYTIME));
        assert_eq!(back.trading_date, "2026-08-07");
        // 저장하지 않은 거래대금은 0 이고, 응답이 store_coverage.note 로 고지한다.
        assert_eq!(back.amount, 0.0);
    }

    /// 가을 DST 종료 일요일(2026-11-01): 01:xx ET 끝 라벨은 재라벨 뒤에도 `closed`,
    /// 일요일 20:00 EST 개시~월요일 프리마켓 직전은 정확한 EST(UTC-5) epoch 의 `daytime`.
    #[test]
    fn fall_dst_sunday_closed_and_monday_daytime_open_relabel_correctly() {
        use crate::ls_rest::parse_g3203_candles;
        let utc = |d: u32, h: u32, m: u32| {
            chrono::NaiveDate::from_ymd_opt(2026, 11, d)
                .unwrap()
                .and_hms_opt(h, m, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        };
        let build = |labels: &[(&str, &str)], ncnt: u32| {
            let rows: Vec<Value> = labels
                .iter()
                .map(|(d, t)| {
                    json!({"date": d, "loctime": t, "open": 1.0, "high": 1.0,
                           "low": 1.0, "close": 1.0, "exevol": 1, "amount": 0})
                })
                .collect();
            let raw = parse_g3203_candles(&json!({ "g3203OutBlock1": rows }));
            let mut bars = raw.clone();
            relabel_minute_bars_to_interval_start(&mut bars, ncnt);
            (raw, bars)
        };

        // 1) 일요일 01:xx 끝 라벨 → closed, 거래일 2026-11-01(일요일).
        for ncnt in [1u32, 5, 240] {
            let (raw, bars) = build(&[("20261101", "015500"), ("20261101", "020000")], ncnt);
            assert_eq!(bars.len(), 2);
            for (r, b) in raw.iter().zip(&bars) {
                assert_eq!(b.session, Some(us_session::CLOSED), "ncnt={ncnt} {}", r.local_time);
                assert_eq!(b.trading_date, "2026-11-01");
                assert_eq!(r.ts - b.ts, ncnt as i64 * 60);
            }
        }
        // 02:00 끝 라벨은 EST 로 해석된다(01:59 EST 직후) — EDT 로 1시간 어긋나지 않는다.
        let (raw, _) = build(&[("20261101", "020000")], 1);
        assert_eq!(raw[0].ts, utc(1, 7, 0));

        // 2) 월요일 거래일 주간거래 개시·자정 넘김·프리마켓 개시.
        type Case<'a> = (
            u32,
            &'a [(&'a str, &'a str)],
            &'a [(i64, &'a str, &'a str, &'a str)],
        );
        let cases: [Case; 3] = [
            (
                1,
                &[
                    ("20261101", "200100"),
                    ("20261101", "235900"),
                    ("20261102", "000000"),
                    ("20261102", "035900"),
                    ("20261102", "040000"),
                    ("20261102", "040100"),
                ],
                &[
                    (utc(2, 1, 0), "20261101", "200000", "daytime"),
                    (utc(2, 4, 58), "20261101", "235800", "daytime"),
                    (utc(2, 4, 59), "20261101", "235900", "daytime"),
                    (utc(2, 8, 58), "20261102", "035800", "daytime"),
                    (utc(2, 8, 59), "20261102", "035900", "daytime"),
                    (utc(2, 9, 0), "20261102", "040000", "premarket"),
                ],
            ),
            (
                5,
                &[("20261101", "200500"), ("20261102", "000000"), ("20261102", "040000")],
                &[
                    (utc(2, 1, 0), "20261101", "200000", "daytime"),
                    (utc(2, 4, 55), "20261101", "235500", "daytime"),
                    (utc(2, 8, 55), "20261102", "035500", "daytime"),
                ],
            ),
            (
                240,
                &[("20261102", "000000"), ("20261102", "040000")],
                &[
                    (utc(2, 1, 0), "20261101", "200000", "daytime"),
                    (utc(2, 5, 0), "20261102", "000000", "daytime"),
                ],
            ),
        ];
        for (ncnt, labels, expect) in cases {
            let (raw, bars) = build(labels, ncnt);
            assert_eq!(bars.len(), labels.len(), "ncnt={ncnt}");
            assert!(bars.windows(2).all(|w| w[0].ts < w[1].ts), "ncnt={ncnt} 오름차순");
            for (r, b) in raw.iter().zip(&bars) {
                assert_eq!(r.ts - b.ts, ncnt as i64 * 60, "ts_end - ts == ncnt*60");
                assert_eq!(b.trading_date, "2026-11-02", "ncnt={ncnt} {}", b.local_time);
            }
            for (b, (ts, d, t, sess)) in bars.iter().zip(expect.iter()) {
                assert_eq!(b.ts, *ts, "ncnt={ncnt} {d} {t} EST epoch");
                assert_eq!((b.local_date.as_str(), b.local_time.as_str()), (*d, *t));
                assert_eq!(b.session, Some(*sess), "ncnt={ncnt} {d} {t}");
            }
        }
    }
