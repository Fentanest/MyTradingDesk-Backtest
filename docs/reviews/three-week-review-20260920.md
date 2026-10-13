> 이 사본은 gitignored `docs/jobs/todo/three-week-review-20260920.md`와 증거 폴더를 챗봇 열람용으로 `docs/reviews/`에 옮긴 것이다(2026-09-20, Claude). 개인정보 점검 결과 이메일·전화·계좌·키는 없었고 홈 디렉터리 경로만 `/home/<user>`로 가렸다. 본문의 `docs/jobs/todo/*.md` 정본 링크는 저장소에 없는 오프라인 문서다.

# 최근 3주 코드·작업서 대조 검수 — 2026-09-20, Codx

**판정: 최근 통합 후보는 작업서 전체 완료가 아니다. 수정하지 않고 미이행과 검증 회귀를 등록한다.** 이 문서는 기술 검수 결과이며 Claude의 감사·최종 판정 또는 배포 승인이 아니다.

## 1. 대상·확인 범위

- 기간: 2026-08-31 00:00~2026-09-20 23:59 KST, 날짜 기준 최근 21일. 이 기간 HEAD 이력은 **261커밋·1,579개 고유 변경 경로**다. 커밋별 경로를 [commits.json](three-week-review-20260920/commits.json), 요약을 [commits.tsv](three-week-review-20260920/commits.tsv)에 보존했다.
- 기존 HEAD: `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`. primary에는 기존 N13 Stage3 52개 staged 파일과 사용자의 `docs/backlog.md` 변경이 있다. 손대지 않았다.
- 별도 미커밋 통합 후보: `/home/<user>/projects/mytradingdesk-worktrees/todo-integration-20260920`, tree `4e2fa297ba1d6c4142921d37b758a7147ab2eac1`. HEAD 대비 263파일, +142,093/-1,984. **4,996개 blob을 실제 worktree와 대조해 차이 0**([소스 대조](three-week-review-20260920/candidate-live-tree-match.json)). 초기 비ASCII 경로 quoting 문제는 NUL 구분으로 고쳐 대조했다.
- 기존 HEAD와 후보를 각각 `/tmp/mtd-review-20260920/head`, `candidate`에 `git archive`로 복제해 검사했다. 제품 원본/작업자 후보는 수정하지 않았다. 운영 데이터·실계좌·브로커·주문·배포는 실행하지 않았다.
- 정본 16종의 완료/제외/착수 조건, todo·done·archive의 관련 기록, 작업자 보고서와 실제 연결 경로를 대조했다. 모든 과거 커밋의 모든 함수·모든 실행 분기를 새로 검증했다는 뜻은 아니다. 과거 완료는 원 단위의 이력으로 읽으며 현재 후보의 통과로 승격하지 않는다.
- 8/31~9/3 143커밋(제품·검사·스크립트 경로 포함 112), 9/4~9/8 97커밋(60), 9/9~9/13 19커밋(9), 9/19 2커밋(명세·규칙). 소유권 R→D→E, 리팩터/P/BL, N0/N4/Phase A 등의 완료 이력은 기존 done/CHANGELOG와 연결했다. 이번의 직접 실행은 공유 architecture 184개 및 아래 고위험 표본이다. 최근 3주 전체에 대해 일괄 무결함 판정을 내리지 않는다.

## 2. 수정이 필요한 항목

`후보` 경로는 위 통합 worktree 기준이다. **우선**은 해당 작업 또는 통합 완료를 막는 항목, **보완**은 기능/검사 계약의 국소 불일치다. 미구현을 이미 운영 중인 장애로 표현하지 않는다.

### R01 — 우선 / 신규 후보의 통합 검사 회귀 7건

기존 HEAD 대조군에서는 아래 7개가 모두 통과한다. 후보는 Go 4개, architecture 3개가 실패했다. 9/20 구현 보고의 일부 focused PASS를 최종 통합 PASS로 재사용할 수 없다.

1. `TestN17CacheFirstHitAndEqualityKeepOneDeadline`: `handlers/market_overseas_chart_absolute_test.go:99`의 `n17Key`는 옛 키를 조회한다. 제품 `market_overseas_chart.go:965`는 `view/includeToday`까지 포함한다. 실제 저장 여부와 무관하게 `first not stored`로 실패한다.
2. `TestN17CacheStaleDeadlineEqualityIsNotServed`: 같은 옛 키 때문에 zero entry를 읽어 hard deadline 대조가 실패한다.
3. `TestN17CacheDelayedFailureRechecksStaleAndRetainsFacts`: `market_overseas_chart_absolute_test.go:185`의 exact golden에 새 provider/persistence 필드가 반영되지 않았다. 새 응답과 소비자 fixture를 함께 검토해야 한다. **이 세 실패만으로 캐시 만료의 제품 의미가 잘못됐다고 단정하지 않는다.**
4. `TestN4ETFOfficialRawExamplesAndSourceHashes/t1901`: 고정 fixture는 LS 명세 SHA `914f3ccd…`를 요구하지만 후보가 `docs/broker-apis/ls-sec-openapi-tr-field-spec.json`을 교체했다. HEAD는 원본과 일치하고 후보만 다르다. [정확한 해시](three-week-review-20260920/n4-source-drift.json). 증거 원본을 보존하거나 새 원문/응답 위치를 검증해 fixture 계보를 연결해야 한다. 해시 기대값만 바꾸면 안 된다.
5. `test_track_d_volume_cutover_uses_app_roots_and_exact_domain_mounts`: `tests/architecture/compose_contracts.py:500`의 exact mount 목록이 새 N14/N17 mount와 맞지 않는다. 좁은 RW/RO 권한을 유지하는지 검토한 후 검사 계약을 맞춰야 한다.
6. `test_strategy_preview_rejects_live_only_graphs_before_any_market_data_read`: `tests/architecture/backtester_contracts.py:49`가 교체된 예전 함수명을 `.index()`로 찾다가 실패한다. 새 조회 경로에도 live-only 차단 선행을 확인하도록 수리해야 한다. 검사 삭제로 해결하지 않는다.
7. `test_frontend_hex_colors_live_in_shared_design_tokens`: `DeskFeaturePanels.tsx:243,257`에 `#d97706` fallback이 새로 추가됐다. 공용 색 토큰 계약과 불일치한다.

근거: [후보 Go](three-week-review-20260920/gateway-handlers-retry.log), [HEAD Go](three-week-review-20260920/head-control.log), [후보 architecture](three-week-review-20260920/architecture.log), [HEAD architecture 표본](three-week-review-20260920/architecture-head-control.log), [색 토큰 위치](three-week-review-20260920/hex-color-offenders.json).

### R02 — 우선 / N14-B 화면 소비 연결 누락

정본 §3.3~3.5는 저장·조회뿐 아니라 API decoder→normalizer→quote-only store→데스크·포트 연결, `include_stale=true` bootstrap, snapshot/SSE 양 순서 병합을 요구한다. 후보 frontend 전체에 이 opt-in 호출이 없고 `desk/live/stream.ts`는 기존 SSE 틱 변환을 유지한다. 서버 영속 writer와 API가 있어도 브라우저가 마지막 시세를 가져오지 않는다.

남은 것: 표시용 snapshot DTO/nullable quoted_at 보존, exact 축 bootstrap, 거래일/시각 우선 병합, source/stale 표시, 양 순서·늦은 응답 회귀 및 desktop/mobile 검증. 실제 화면을 이번에 열지 않았으므로 '무한 대기 재현'으로 보고하지 않는다. 작성자 보고의 backend 완료를 B 전체 완료로 읽지 않는다.

### R03 — 우선 / N14-I 미구현과 차단 사유의 부정확성

원 정본 §3-1 I1/I2에는 이미 `valuation_basis=last_known_estimate`, source 3종, nullable quoted_at/price_date, 표시용 날짜 basis, 서버가 계산하는 최초 미래 `next_revaluation_at`, 재계산 식별자가 있다. 작성자가 이들을 일괄 '정본에 없음'으로 보고한 것은 맞지 않는다. 세부 선택 우선순위 등 남은 빈칸은 별도로 특정할 수 있으나, 명시된 계약 전체를 외부 사실 부족으로 돌릴 수 없다.

실제 `PortfolioPanel.tsx:207~217`은 유효 quote.ts 없는 행을 빼고 1초마다 projection을 호출한다. `pricing.go`·resolver·프런트에는 위 estimate/next-revaluation 연결이 없다. strict 계산을 약화하지 않고 원 정본의 표시용 경로를 구현하고, 입력 불변/만료 전 요청 0·만료 후 재계산 1회를 확인해야 한다.

### R04 — 보완 / N14-J 현재가 색이 여전히 매입 손익 기준

정본 §3-2는 현재가 열만 당일 normalized change 방향으로 바꾸고 증명이 없으면 중립으로 표시하도록 한다. 후보 `PortfolioPanel.tsx:332,339`는 `native.gross_profit_loss` 방향을 현재가에도 그대로 사용한다. 'direction unavailable'을 기록한 것과 실제 중립 렌더 구현은 다르다. 예: 매입 대비 이익이지만 오늘 하락한 종목에서 계약과 다른 색이 나온다. 다른 손익 열은 유지해야 한다.

### R05 — 보완 / N2 서버 필수화와 UI 검사 불일치

N2 §9는 모든 신규·수정·실행 잡의 세션을 필수화한다. 서버 normalize/validate 호출자는 실제 존재한다. 그러나 `runtime-events.ts:138`과 `WatchBotJobForm.tsx:800`은 quote_tick일 때만 차단/필수 라벨을 적용한다. 실제 UI 함수를 빈 세션으로 실행한 결과 bar_close/session_open/session_close는 모두 reasons=[]다([재현](three-week-review-20260920/n2-ui-repro-cwd.log), [스크립트](three-week-review-20260920/n2-ui-repro.mjs)). 서버 422에 앞서 같은 입력 조건을 폼에 반영해야 한다. 서버를 우회해 주문됐다는 주장은 하지 않는다.

### R06 — 우선 / N14-D 큐와 송신 admission 미연결

정본 §5.2/5.5는 자동 updater·backfill·retry/fallback·repair의 확정 W/M/Y leg에 같은 주말 admission을 적용하고, 서명된 start/end를 coordinator 각 물리 송신 직전까지 전달하도록 한다. 후보 `weekend_period_queue.rs`는 제품 모듈로 등록됐지만 생성/사용 호출은 자체 테스트뿐이다. Rust/Go coordinator에는 실행 창 전달 계약이 아직 없다([호출 검색](three-week-review-20260920/runtime-call-sites.json)).

큐를 비활성으로 둔 것은 게이트 위반을 피했지만 **D 제품 연결 완료는 아니다**. transport capability 구현·서명/재시도·KIS 보충 경계·실제 호출자 연결·창 밖 송신 0 증명이 남았다. 단순 외부 운영 관측 대기가 아니다.

### R07 — 우선 / N14-E0/E/F는 gateway 일부와 준비 상태

batch policy loader는 실제 `main.go`에 연결돼 있으므로 미연결로 보지 않는다. 그러나 정본 §6/§12의 E0 하네스/측정치와 Rust bytes cap·chunk/cycle deadline·취소·회차 공유 consumer가 없다. policy 부재 시 503으로 차단하는 것은 적절하지만, endpoint 단위검사만으로 E 완성 또는 F cap 검증 완료가 되지 않는다. 측정 하네스 자체도 남은 코드 작업이다.

### R08 — 우선 / N14-G 저장소 adapter·writer/reader 통합 누락

`portfolio/key_rotation.go`의 Open/Resume 사용자는 테스트뿐이다. 정본 §7.2/7.3의 pricing override·fingerprint·snapshot v1/v2·overview·automation/audit·Service cache bundle 연결과 전체 writer의 generation admission이 없다. 상태기계와 callback fixture는 준비 모듈이며, 실제 키 회전 실행의 제외와 **제품 adapter 미구현**을 구분해야 한다. 실제 계좌/키 이관은 이번에도 실행하지 않았다.

### R09 — 우선 / N13 F1/F4의 필수 코드 범위가 남음

작업자 스스로 F1 raw 거래 소비자 전체의 proof-bearing wrapper 전환과 preview allowlist를 미완으로 보고했다. F4도 proven historical cache에만 상한을 적용했고 legacy cache와의 합산 예산·공유 allocation/pinned 참조 계수·부하 하네스가 남았다. 정본 §7.14/§8 단계5는 이 범위를 요구한다. 운영 RSS 수치 확정만 남은 것이 아니다. 현 candidate의 F2/schema3 변경은 별도 양 reader/publisher/rollback 검증 전 배포할 수 없다.

### R10 — 우선 / N17 실제 Redis 권위 경계 검증 누락

이번 독립 실행 `go test ./... -run '^TestWriterAuthority' -count=1 -v`에서 초기화 1 PASS, `DurabilityActivationAndAtomicCommit`와 `RedisLossRotatesDurableEpoch` **2 SKIP**이다([원출력](three-week-review-20260920/n17-authority.log)). 작성자도 동일 미실행을 명시했다. 단위검사 또는 feed `go test ./...` exit 0은 실제 Lua·pub/sub·Redis 재시작/축출 펜스 검증의 대체가 아니다. 격리 Redis를 지정해 필요한 경계를 확인해야 하며 운영 Redis로 이 검사를 실행하면 안 된다.

### R11 — 미완 / N16-A1·D2 및 N13-U10의 준비 코드

- N16 `n16_writer_receipt_adapter.rs:6`의 채택 SHA가 None이고 `consume_writer_receipt` 호출은 자체 테스트뿐이다. A1 positive receipt 연결이 없으며 D2는 비활성 prototype이다. index anchor/lossless source authority 미확정은 정당한 보류지만 전체 A/D 완료가 아니다.
- N13-U10은 공식 TR/key/normalizer만 있고 `SubscriptionsFor` 등록·Redis writer·Go SSE/poll·UI positive 경로를 켜지 않았다. lifecycle/폐기 정책이 확정되면 구현·연결·검증이 필요하다. typed unavailable은 안전한 중간 상태다.
- N10 네 게이트 중 계측 하네스/native60 resolver/LEAN fixture/선행 SHA가 남았다. 'N10 gate audit 완료'와 N10 구현 완료를 구분한다.

### R12 — 기록 / 전체 완료 표현과 증거 관리

9/20 sweep 보고의 '코드로 닫을 수 없는 잔여'에는 R02~R09처럼 구현·연결·계측 코드가 포함돼 있다. 사용자가 수동 검수를 나중에 시작하겠다고 한 것은 미완 코드를 외부 게이트로 바꾸는 허가가 아니다. 기존 보고서는 원문으로 보존하고 이 판정으로 현재 상태를 정정한다.

통합 후보의 full/strict TZ·N14 desktop/mobile·N15 신규 화면·N17 Redis 등의 필수 증거가 완결되지 않았다. 기존 묶음 결과는 해당 SHA/범위만 재사용한다. 현재 확인한 회귀를 고치기 전 전체 검사 성공/제품 완료/배포 완료로 표시하면 안 된다.

## 3. 정본 16종의 현재 판정

| 정본 | 판정과 남은 소유 |
|---|---|
| N1 | 본체와 B3 offline 분류 구현 이력 있음. 117좌표 중 coverage certified=0인 결과를 완료 증명으로 바꾸지 않음. 최종 결손/재수집 후속 유지 |
| N2 | §11은 기존 완료. §1~10 후보 구현 있음. R05와 후보 연계/검증 잔여로 전체 완료 아님 |
| N7 | 본체·관측 O 기존 완료. 운영 census/coverage 잔여는 별개. 과거 universe/D등록/최신일 관측을 현재 운영 실측이라고 부르지 않음 |
| N9 | 첫10분 socket error 0 완료 조건 미달 기록 유지. 이후 reconnect 회복은 다른 조건이며 실패를 지우지 않음 |
| N13 | Stage1/U7/U9/U11 기존 완료 이력과 Stage3 후보를 구분. U10·F1/F4·F2 cutover 및 R01 미완 |
| N14 | A핵심/B0/H 기존 완료. A2·backend B·C 등 후보 있음. R02~R04/R06~R08 때문에 B/I/J/D/E/F/G 전체 완료 아님 |
| N15 | A1 독립 완료. B/C/E/F 후보와 unavailable 경계 있음. N17 연결 검사 회귀·실제 신규 화면 검증 잔여로 상위 보관 불가 |
| N16 | C1/B/D1 후보 있음. A1·D2 준비/미연결, index anchor 미정 및 필수검사 잔여. 상위 유지 |
| N16-A0 | 독립 범위 종결 확인. 역사 source 7/7 HEAD 일치, 신규 후보 observation 3 PASS. 정본·보고·검수·종결 기록 보관 이동 |
| M1 | 계측/설정 배포와 9/10 관측 인수 이력 있음. 보호 격리 tmp 처분 결정은 미정으로 보존. 삭제하지 않음 |
| N18 | A0 제품 차단과 A1~F offline 후보를 구분. 일부 필수 Rust/TZ·통합 검증 및 감독 실주문 미완. 사용자가 시험 조건 '미정'이라고 한 상태를 유지 |
| N10 | production 미착수. 네 착수 게이트의 구체 산출물이 남음 |
| M2 | reader-first 기존 완료, 도구/G1~G5 격리 후보 PASS 보고 있음. 운영 이관·WRITE=new 미실행. 현 작업에서 운영 전환하지 않음 |
| N17 | 기존 Go/Rust 절대기한 완료 이력 있음. 신규 ingress/allocator/provider candidate는 R01/R10과 mount/init/quiesce/rollback 운영 게이트 잔여 |
| N7S9 | O 독립 완료 이력. L/R/H 후보는 M2/공유 proof와 통합 검증이 남음. 원 정본은 유지 |
| N4-ETF | 원 발행 E0/E1/E1′/E2/E5는 역사상 완료. E2 미입증/E5 미확인은 허용된 종료, E3/E4는 별도 후속. 다만 신규 후보 R01-4가 있어 이번에는 원 정본을 todo에 유지하고 회귀 연결 |

상위 작업과 개별 완료 보고를 함께 옮기지 않았다. 과거 `docs/jobs/done` 6건과 9/9 회수 문서 8건은 이미 보관 중이며 재구현 대상으로 되돌리지 않았다. Phase A의 Phase B 후속은 N17에 실제 존재한다.

## 4. 실행·재사용·실행 불가

| 검사 | 대상·결과 | 처리 |
|---|---|---|
| feed `^TestObservation` | 후보 top-level 3 PASS, skip 0 | 새 실행. 최초 샌드박스 localhost bind 실패 로그도 보존; 허용된 localhost 재실행 통과 |
| gateway handlers `^Test(N4ETF\|N14(E\|G)\|N17)` | 후보 18 PASS / 4 FAIL | 새 실행, R01 |
| gateway pricing/portfolio/marketdata 같은 선택 | 12 PASS, 실패/skip 0 | 최초 묶음에서 완료된 이 세 패키지 결과 재사용. handlers의 환경 실패와 혼동하지 않음 |
| HEAD Go 실패 대조군 4개 | 4 PASS | 신규 후보 회귀로 분류 |
| architecture entrypoint | 후보 179 PASS / 5 FAIL | 새 실행. 3개는 HEAD에서 PASS, 2개는 snapshot에 Git 메타 부재 |
| architecture Git 문맥 보충 2개 | 1 PASS / 1 실행환경 실패 | 남은 실패는 `.env` 미복제. 비밀 env를 가져와 검사를 억지 통과시키지 않음. 운영 배포 검사 통과로 세지 않음 |
| HEAD architecture 실패 대조군 3개 | 3 PASS | R01-5~7 신규 후보 회귀 |
| N15 A1 시간 라벨 | 4TZ 각각 5 PASS / 0 FAIL / 0 SKIP | 신규 후보 실행. 브라우저 실행을 뜻하지 않음 |
| N2 UI 순수 함수 반례 | 빈 세션 3종 차단사유 [] | 결함 재현 성공. 최초 cwd alias 로딩 실패는 분리 보존 |
| N17 WriterAuthority | 1 PASS / 2 SKIP | Redis 실제 경계 미검증 |
| 보관 archive 2개 | tar 해시 2/2, 멤버 42/42 일치 | observation closure 및 N4 조사 역사 증거 재사용 |
| 신규 전체 full/strict TZ, 브라우저, 운영 실측 | 미실행 | 검수자는 전체 작성자 검사를 복제하지 않음. 전체 통과/운영 완료 주장 금지 |

재현 명령과 raw 로그는 [증거 폴더](three-week-review-20260920/)에 있다. 후보 소스는 모든 새 검사 중 동일 tree다. 명령 필터의 PASS 건수는 최상위 검사 기준이며 subtest와 더하지 않았다.

## 5. Gemini 보충 검수

처음에는 자동 승인 검토가 저장소 내용의 외부 Gemini 전송 승인 부족을 이유로 거부해 실행되지 않았다. 이후 사용자가 명시 승인했고, 비밀·운영 데이터·브로커 원문을 제외한 입력 사본에 `gemini-3.8-flash-high`, plan 모드로 조사했다. exit 0, 모델 resolver 확인. 제품 수정과 브라우저 실행은 없다.

[Gemini 원문](three-week-review-20260920/gemini-out.md)과 [root 채택/기각](three-week-review-20260920/gemini-adoption.md)을 분리 보존했다. 제한된 사본에 없는 파일을 저장소 전체의 부재로 해석한 서버 호출자·N17 문서 관련 주장은 기각했다. N2 UI 반례는 실제 함수로 재현했다.

## 6. 문서 이동·보존

완료가 확인된 N16-A0 3건과 관측 종결 기록, N15-A1 보고, N14-H 종결 보고 **6건**을 `../archive/review-closed-20260920/`로 이동한다. [이동 목록/근거](review-closed-20260920/INDEX.md), 원문 hash manifest를 함께 둔다. 부모 N16/N15/N14와 INDEX의 참조를 새 위치로 연결한다. 원문 판정·실패 기록은 지우지 않는다.

제품 소스/테스트/설정·기존 index·사용자 backlog 변경, commit/push/배포는 수행하지 않았다. 장기 요약은 [docs/code-work-review-20260920.md](../code-work-review-20260920.md)다.
