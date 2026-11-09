# UC-3 미장 차트 대조 journal 계약 (Claude)

승인: `uc-us-chart-overhaul-plan-20260927.md` v3 UC-3 행, G2, G4. 코드: `apps/open-trading-api/core-engine-rust/src/us_chart_reconcile.rs`. UC-4 주기 점검은 차이를 이 journal에 같은 형식으로 남긴다.

## 입력과 호출 예산

- 차트 라우트(`/api/ls/overseas/candles`)가 **이미 받은** g3203/g3204 응답만 대조한다. 비교만을 위한 공급자 호출은 없다(G2). quote seed·UC-2 오늘 칸·UC-5 표시 추정 봉은 입력이 아니다.
- 저장본 부족·변환 실패·읽기 오류로 라우트가 API 대조 전에 반환하는 경로도 같은 분류기에 `read_failed`로 들어온다. 라우트 응답(명시 실패)은 바뀌지 않는다.
- 비교·journal·재수집은 별도 task에서 돈다. 응답을 기다리게 하지 않는다.

## 정규화와 분류

- 주기: 요청 주기 = 저장 파일 주기일 때만 비교(`3m`→`1m` 집계 읽기는 `period_not_native`로 건너뜀).
- 시간 라벨: 분봉 = 구간 시작 epoch, 일봉 계열 = `normalize_daily_ts` 뒤 달력 버킷(D/ISO 주/월/해).
- 가격 기준: g3203 = `provider_intraday`, g3204 = `adjusted`. 저장 행 기준이 다르면 `fields:["price_basis"]`. 6열 legacy(`unknown`)는 `basis_unverified:true`로 값 비교.
- 원천: 저장 행의 `ls|kis|legacy_unattributed`를 기록만 하고 판정 근거로 쓰지 않는다.
- 확정 여부: 최신 확정 거래일(ET 20:00 정산, 원장 휴장 반영) 뒤 봉은 제외(`excluded_current`). 끝 신호 없는 분봉 응답의 가장 이른 거래일과 W/M/Y 가장 이른 버킷은 부분일 수 있어 제외(`dropped_partial`).
- 분류: `price_mismatch` / `api_only` / `store_only` / `read_failed` / `no_overlap`. 결과 `outcome`은 `compared|read_failed|no_overlap`.

## 재수집 intent

- 창은 거래일 기준: 끝 = 최신 확정 거래일, 시작 = 가장 이른 `price_mismatch|api_only` 거래일. 상한 `US_CHART_RECONCILE_MINUTE_TRADING_DAYS`(기본 5)·`US_CHART_RECONCILE_DAILY_TRADING_DAYS`(기본 60). 상한 밖 차이는 `beyond_cap_unrepaired`로 남기고 재수집 의무에 넣지 않는다(comparison `recollection.beyond_cap_obligations`). 진행 중 합류한 후속 창도 같은 거래일 상한(가장 최근 관측의 하한) 안에서만 넓히며, 후속에서 상한 밖으로 밀린 의무는 `event:"beyond_cap_unrepaired"`로 남긴다.
- 저장본 뒤처짐(`read_failed`·`no_overlap`)은 저장 끝 다음 거래일부터만 이어 쓴다. 그 시작이 상한 밖이면 `deferred_beyond_cap`, 꼬리가 최신이면 `deferred_tail_fresh`, 파일이 없으면 `deferred_no_store`(부분 저장본을 새로 만들지 않음).
- `store_only`만 있으면 재수집하지 않는다(G4). 저장본 전용 행은 지우지 않고 `store_only_unresolved`로 남긴다.
- 재수집은 `background-repair/backfill` lane(UC 검증 예산 밖)으로 나가고 `merge_write`(원장·proof·WAL)로만 쓴다. 같은 (종목·주기)는 진행 중이면 `suppressed_duplicate`/`merged_followup`(새 교정 의무가 있으면 합류), 끝난 뒤 `US_CHART_RECONCILE_RETRY_SECONDS`(기본 600) 동안 `suppressed_cooldown`이다.
- 중복 억제와 재시도 자격은 분리돼 있다. 같은 입력의 반복 관측은 journal을 다시 쓰지 않지만, 조치가 남은 입력(실패·미해결·대기 중 억제)은 재시도 대기가 끝나면 다시 제출되고 그 제출은 journal에 남는다.
- 교정 의무 = 최초 비교의 `price_mismatch|api_only` 좌표와 관측 지문(`fingerprint` = 비교된 API 봉 값·가격 기준·원천의 해시). 같은 좌표라도 지문이 다르면 다른 의무이고 중복으로 버리지 않는다(수리 8). 해결은 재조회·검증한 값의 지문과 같거나, 실행 시작 전에 이미 알던 의무일 때만이다(실행의 조회가 그 관측보다 나중이므로). 실행 중 합류한 다른 지문의 의무는 남아 같은 항목을 다시 대기시킨다. 후속 intent로 넘어가며, 재수집 응답에서 빠지거나 재조회가 어긋나면 `verify.unresolved`에 남는다. 완료(`succeeded`)는 병합 뒤 proven 재조회 검증이 깨끗할 때만이다. 병합했지만 검증이 남으면 `unresolved`, 병합 전 실패는 `failed`.
- W/M/Y는 기존 N14-D 작업 이력 큐(`candle-store/_weekend-period-queue.json`)에 **종목·주기당 활성 항목 하나**로 넣는다(수리 7, 세대 없음). 키는 `market=us`, `venue=uc3:{exchcd}`, 종목, 주기, `bucket_id=uc3-reconcile`(날짜 창·세대 없음), `source_cursor=uc3_reconcile`이다. `eligibility_snapshot`은 스키마 2 상태 `{schema:2, exchcd, from, to, floor, obligations, store_only, revision, comparison_id}`다.
- 새 관측·합류는 **큐 잠금 안에서** 그 항목에 병합한다. 창은 합집합이되 상한 하한(가장 늦은 값) 아래로 넓히지 않고, 의무·저장본 전용은 병합하며, 내용이 바뀌면 `revision`이 오른다. 항목이 없으면 만들고, 완료·격리된 항목은 다시 연다(시도 초기화). comparison의 `recollection.weekend`는 `{state:"queued", upsert:created|merged|unchanged|reopened, window{from,to,obligations,revision}}`다.
- 구동기는 요일·시간창·기능 탐지 없이 일반 coordinator 경로로 g3204를 보낸다. 기존 `execution_window` 입력은 인증·저널 메타데이터로만 유지하고 송신 허가로 쓰지 않는다. 사용자가 정지한 자동 수집은 broker 호출·시도 소비 없이 기다린다. 실행이 끝나면 잠금 안에서 판정한다. 실행한 의무 가운데 확인된 것을 빼고, 남은 의무(실행 중 합류분 포함)나 넓어진 창이 있으면 같은 항목을 곧바로 다시 Queued로 둔다(`uc3_reconcile_merged_during_run`). 성공이고 남은 것이 없으면 Completed다. 미해결이면 기존 broker pacing과 동일한 시도 예산 안에서 재시도하고, 3회째에 격리한다(LS 없음·해석 불가·적재 실패도 기존 의미를 유지한다). 격리할 때는 남은 의무를 `event:"weekend_isolated"`(`reason`, `unresolved`)로 남긴다.
- 재기동 복구(`resume_weekend_intents`)는 활성 항목만 보고 항목당 구동기 하나를 띄운다. 수리 6 이전의 세대 키(`uc3-reconcile:{from}-{to}[:{세대}]`) 항목은 단일 항목으로 병합 이관하고, 원래 항목은 `uc3_reconcile_migrated_to_single_item`으로 격리한다. 갱신기 항목(다른 venue·bucket)의 이력은 보존한다. 신규 수집/조회 admission은 이 큐를 예약하거나 시간창을 만들지 않는다.
- W/M/Y 버킷의 확정 여부는 실행 시각이 아니라 요청 종료일(`to` = g3204 edate) 기준이다. 버킷 마지막 거래일이 `to`보다 뒤면 부분 버킷이라 저장하지 않는다.
- 쓰고 나면 코어 차트 캐시의 해당 종목을 비우고 종목별 교정 세대를 올린다. 교정 전에 읽기를 시작한 조회는 세대가 바뀌었으면 결과를 캐시에 게시하지 않는다(응답으로만 사용). 그 뒤 proven reader로 다시 읽어 수리 좌표를 대조한다. Go·프런트 캐시는 자기 만료 시각까지 이전 본문을 줄 수 있다.

## journal

경로 `{data_root}/candle-store/_us_reconcile_journal.jsonl`(16MiB 넘으면 `.jsonl.1`로 회전). 한 줄 = 한 JSON, `contract:"uc3_reconcile_journal_v1"`.

- `event:"comparison"`: `id`, `recorded_at`, `observed_at`, `symbol`, `exchcd`, `request_timeframe`, `period`, `api{tr,source,price_basis,request_generation,first_page_requested_at,completed_at,rows,settled_rows,excluded_current,dropped_partial,end_signal,truncated}|null`, `store{period,rows_in_window,last_date,read_error}`, `outcome`, `window{from,to}|null`, `counts{matched,price_mismatch,api_only,store_only}`, `findings[≤50]{kind,key,trading_date,fields,api,store,reason,basis_unverified}`, `findings_truncated`, `store_only_unresolved{count,keys[≤200],truncated}`, `recollection{plan{decision,…},intent{submit,…}|null,obligations,weekend?}`.
- `event:"recollection"`(신규 전송의 `execution_window`는 생략 가능, 구 기록은 보존): `comparison_id`, `recorded_at`, `symbol`, `exchcd`, `period`, `window{from,to}`, `report{outcome:succeeded|unresolved|failed,error,lane,execution_window,pages,fetched_rows,merged_rows,stored_rows,excluded_current,cache_entries_invalidated,verify{checked,matched,mismatched,basis_or_source_mismatched,obligations,obligations_resolved,store_only_retained,store_only_missing,read_error,unresolved[{key,trading_date,reason}]}}`.
- `event:"periodic_correction"`(UC-4): 직전 API 관측과 연결된 g3203 꼬리의 **확인 범위에서 값이 달랐고 합친 차트 재구성이 성공했을 때만** 쓴다. `id`, `recorded_at`, `observed_at`, `symbol`, `exchcd`, `request_timeframe:"1m"`, `period:"1m"`, `api{tr,source,price_basis,request_generation,first_page_requested_at,completed_at,pages,end_signal,reached_prior_boundary}`, `prior{request_generation,api_authority_before}`, `outcome:"corrected"`, `window{from,to}`, `boundary{before,after,advanced}`, `counts{matched,price_mismatch,api_only,prior_only}`, `findings[≤50]{kind,key,trading_date,fields,api,prior}`, `findings_truncated`를 남긴다. 이 이벤트의 `prior_only`는 **직전 API 관측에만 있던 행**이며 저장본 전용 행(`store_only`)과 다르다. 저장본 대조·재수집은 별도 `comparison`/`recollection` 이벤트가 소유한다. 미연결·예산 건너뜀·차이 없음은 기록하지 않는다.
- `event:"periodic_check_failure"`(UC-4): 꼬리 응답에 스키마·파싱 오류가 있어 확인 범위를 승인하지 못하면 기존 표시·경계를 유지하고 `outcome:"failed"`, `reason:"tail_parse_failed"`, `retained_prior:true`, `api{tr,source,price_basis,request_generation,first_page_requested_at,completed_at,pages,parse_errors}`, `prior{request_generation,api_authority_before}`, `boundary{before,after,advanced:false}`와 공통 `id`·시각·종목·주기를 기록한다. 이 항목은 교정 성공·저장본 삭제·경계 전진의 증거가 아니다.
- 차이 없는 `compared`는 기록하지 않는다. journal은 표시·전략 입력이 아니며 저장본 완전성 증거도 아니다.
