# W-N7S9 1단계 검수 지시 — L/R/H 실행 계약 대비 구현 대조 · Astra · 2026-09-20

- 역할: Codex Astra(`gpt-6-astra`) 읽기 전용 검수(제품 수정·커밋 금지). 판정 Claude. 2단계(결함 수리·UI 확인)는 이 결과를 받은 뒤 Sol에게 별도 발주한다.
- 기준: 실행 계약 `docs/jobs/todo/n7s9-lrh-execution-20260920.md`(SHA256 앞 16자리 `4898962c67d2f959`, 재작성 금지, 일부 절은 일본어로 쓰여 있음 — 그대로 읽는다). 구현 후보는 현행 `main`(HEAD는 호출 메시지의 SHA; 통합 커밋 ff51c969에 포함된 상태이며 그 뒤 제품 변경 없음). 구현 보고 `docs/jobs/archive/jobs-closed-20260920/n7s9-implementation-report-20260909.md`·이전 검수 `…/n7s9-review-20260909.md`, 관측 계약 `docs/jobs/todo/n7s9-ingest-observability-contract-20260909.md`, 계획 v1.3 §3.3 T-N7S9·§4 W-N7S9.
- 대상 표면: Go `api-gateway-go/handlers/n7s9_lrh_test.go`와 그 대상 핸들러, Rust `core-engine-rust/src/ingestion_coordinates.rs`·`coordinate_retry.rs`·`persistence_coverage.rs`, 스키마 `contracts/n7s9-coordinate-{evidence,retry}-v1.schema.json`, TS `strategy_builder/frontend/src/lib/api/n7s9-lrh.ts`·`n7s9-lrh.test.ts`·`market.ts`·`overseas-market.ts`·`today-minute.ts`.

## 확인 항목
1. **계약 §2 즉시 범위 대 구현**: L endpoint(동결 manifest 전 task/leg 포함, immutable pagination, M2 logical row·receipt·CSV/proof/WAL 유계 join, 증거 없으면 정확한 null/unavailable), R 단일 native 좌표 보호 POST·durable enqueue·보존된 캠페인 좌표만 dispatch·E-CTL mapping 부재 시 native retry만, H `persistence_coverage` v1 producer→Go→TS 전달·확정 과거 D/W/M/Y 동일 행만 positive. 항목마다 구현 위치(파일:행)와 일치/불일치.
2. **§3~§6 DTO·join·인증·상한·R 상태표·H route 표** 대비 실제 타입·핸들러·라우트. 특히 §1 표 "H 전달은 자동이 아니다": `engineSeriesFacts/seriesFactsJSON`, overseas typed response, TS 선별 반환에서 `persistence_coverage` 등 필드가 소실되는 경로가 남아 있는지 파일:행으로 확정.
3. **§7.3 검사 8항**: 각 항이 실제 테스트로 존재하는지(테스트 이름·파일:행), 없는 항은 「미구현 검사」로 목록화. 구현 보고의 focused PASS(Rust 7/7·Go 4/4·TS 3/3)는 인수 근거이지 재검수가 아니므로, 검수자가 직접 `go test ./handlers -run 'TestN7S9LRH|TestN7S9' -count=1 -v`(cwd api-gateway-go)와 `node --import tsx --test src/lib/api/n7s9-lrh.test.ts`(cwd frontend)를 실행해 선택 수·exit를 적는다. Rust는 빌드 비용이 크므로 실행하지 않고 테스트 함수 목록만 `rg -n "fn n7s9_lrh_|fn n7s9" core-engine-rust/src`로 확인(빌드 캐시가 있어 5분 내 가능하면 `cargo test --offline --locked … n7s9_lrh_` 실행 가능, 결과 기록).
4. **§8 미확보 8범위**: 각 범위가 typed unavailable(`legacy_logical_online_unavailable`, `request_binding none/ambiguous/legacy_unbound`, `historical_retry_target_unsupported` 등)로 구현됐는지, positive를 발명한 곳이 없는지.
5. **UI**: 계약 §7.1의 패널이 실제 컴포넌트로 존재하는지와 전환·410·waiting/rejected·통신 실패 표시의 코드 경로(실행은 2단계 Sol이 Playwright로).
6. 결함은 「차단/비차단/권고/미확인」으로 분류하고, 2단계 Sol 수리 목록(파일:행·기대 동작·검사)을 별도 절로 낸다. 요구사항과 무관한 개선을 차단으로 올리지 않는다.

## 출력
최종 메시지에 항목 1~6 결과 + 2단계 수리 목록. 서명 Astra. 임시 파일은 샌드박스가 허용하는 곳에만 쓰고 저장소에 남기지 않는다.
