# Gemini 결과 인수 — Codx, 2026-09-20

사용자 명시 승인 뒤 gemini-3.8-flash-high, plan 모드로 제한된 소스/문서 사본을 조사했다. 모델 resolver 로그에서 실제 요청 ID를 확인했고 종료 exit 0이다. 원 결과는 gemini-out.md에 보존한다. 브라우저를 열거나 UI 상호작용을 실행하지 않았다.

## 채택·보강

- N14-B: 프런트 전체의 include_stale 호출 부재를 root가 별도로 검색하고 stream/REST 경로와 대조했다. snapshot DTO/quote-store/bootstrap 미연결을 채택한다. 실제 화면 무한 대기는 이번에 실행 관찰하지 않았으므로 증상 확정으로 쓰지 않는다.
- N14-I: PortfolioPanel의 유효 ts 필터/반복 계산과 pricing 요청에 estimate/date basis/next_revaluation_at 부재를 확인했다. 원 정본 §3-1에 상당수 계약이 이미 있으므로 보고서의 포괄적 '계약 부재'를 정정한다.
- N14-J: 현재가 색이 native gross P&L 방향을 사용한다. 원 정본은 당일 등락 방향을 요구하므로 불일치다.
- N2: UI runtime-events 검사와 필수 라벨이 quote_tick에만 제한됨을 채택한다. 실제 함수를 빈 세션의 bar_close/session_open/session_close로 실행해 세 경우 모두 차단사유 []를 재현했다.

## 기각·범위 정정

- 'validate_config_market_session 실제 호출자 없음'은 잘못이다. Gemini 사본에 모든 Rust 파일을 주지 않았다. 실제 후보에는 control.rs:57, evaluation.rs:342, manager_api.rs:870, decision.rs:252 등 호출자가 있다. 서버 우회/오주문 가설을 채택하지 않는다.
- 'Phase B 후속 정본 없음'도 잘못이다. 실제 todo/n17-todaybar-authority-phase-b-20260909.md가 있고 N16-D1/D2와 소유를 나눈다. 해당 파일을 제공하지 않은 것을 저장소 부재로 해석했다.
- 'done은 git 관리 디렉터리'는 근거 없다. jobs/done은 기존 오프라인 보관 위치다. 새 작업은 현 규칙의 archive를 사용한다.
- 뒤 시점에 수리 작업이 생겼다는 사실만으로 앞 시점의 완료 선언을 허위로 단정하지 않는다. 소유권 R→D→E 순서와 실제 최종 커밋을 함께 읽는다.
- N16-A0의 기존 전체검사/배포는 9/13 종결 기록과 검증한 archive에 있다. Gemini의 포괄적 '배포 남음'은 현재 신규 후보와 당시 독립단위를 섞었으므로 채택하지 않는다.
- N4 E3/E4와 모든 실제 계좌요율 검증은 현재 발행 완료 조건이 아니다. 원 발행은 미입증/미확인으로 종료 가능하다. 다만 신규 후보의 원본 hash 회귀는 root가 별도 발견했으므로 현 후보를 통과로 판정하지 않는다.

이 결과는 보충 증거이며 Claude의 감사·최종 판정이나 Astra의 전체 검수를 대신하지 않는다.
