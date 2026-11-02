# BT-BADROW-RECHECK-PAUSE 보고 (Sonnet)
- 수리: provider_bad_rows/recheck.rs — `tick_once` 는 시작 시 기존 `collection_gate::collector` guard 획득(실패=pause/maintenance 면 쓰기 없이 Ok 로 건너뜀), `register` 도 같은 guard 를 runtime_write 앞에서 획득(pause 중이면 `collectors_paused_or_maintenance` 오류로 거절). guard 는 함수 끝까지 유지되어 drained 판정에 잡힘. 해제 후 다음 tick 에서 정상 재개.
- 검사: 신규 `candle_ingestion::tests::badrow_recheck_tick_and_register_respect_collector_pause`(pause 중 tick 파일 불변·job 0·수동 register 거절·drained=true / resume 후 tick 이 1건 등록). `cargo test --bin core-engine-rust -- provider_bad_rows unit2_fix1 unit2_refetch` 19 passed, 0 failed (CARGO_BUILD_JOBS=2). 전체 회귀 미실행(통합 때).
- 제안: tick 내 finished() 정산이 pause 중에도 멈추는 점은 의도(정산도 쓰기)이나, 필요하면 pause 중 정산 허용 여부를 검수에서 판단.

## 수리 1회차

- 담당: Sonnet. 대상: 검수 P2-1.
- 원인: `collectors_paused_or_maintenance`가 `http.rs::reply` 허용 목록에 없어 503 `badrow_state_unavailable`로 변환됨.
- 수리: ① `http.rs::reply`에서 해당 코드를 기존 409(CONFLICT) 도메인 오류 묶음에 추가(새 상태 체계 없음). Go 프록시는 4xx를 `rejected`로 감사하고 본문을 그대로 전달하므로 변경 없음. ② `ProviderBadRowsPanel.tsx::errorText`에 409 + `payload.error.code` 일치 분기를 추가해 「수집 정지 또는 점검 중이라 등록되지 않았습니다. 수집 재개 후 다시 시도해 주세요.」 표시.
- 검사: `cargo test --bin core-engine-rust collector_pause_refusal` exit 0, 1 passed(응답 경계: 409 / 코드 보존 / resumable=false). 화면 분기는 `tsc --noEmit` 오류 없음만 확인(errorText 비공개라 별도 단위 시험·브라우저 확인은 하지 않음 — 미실행).
- 미실행: 전체 회귀, Go 핸들러 시험, 실제 브라우저.

서명: Claude
