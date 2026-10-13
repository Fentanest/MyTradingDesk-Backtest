> 사본(2026-09-20, Claude): 원본은 gitignored `docs/jobs/archive/review-closed-20260920/`. `../../todo/` 링크는 오프라인 정본이다.

# 검수 후 완료 문서 보관 — 2026-09-20, Codx

사용자가 최근 3주 작업 검수와 완료 문서 이동을 지시했다. 아래 6건의 원문을 수정 없이 옮겼다. [MANIFEST.json](MANIFEST.json)에 이동 전후 SHA-256과 경로가 있다. 현재 통합 후보 전체의 완료·배포 판정이 아니다.

| 이동 문서 | 완료 근거 | 살아 있는 후속 |
|---|---|---|
| [N16-A0 정본](n16a0-observation-facts-20260909.md) | 독립 검수·9/13 종결, 7개 원 소스 HEAD 일치, 신규 후보 observation 3 PASS | [N16 상위](../../todo/n16-intraday-minute-cache-plan-20260909.md). A1/B/C/D·index anchor는 별개 |
| [N16-A0 구현 보고](n16a0-implementation-report-20260909.md) | 위와 같음. 당시 '배포 미완'은 아래 후속 종결 기록과 함께 읽음 | N16 상위 |
| [N16-A0 독립 검수](n16a0-review-20260909.md) | 원 focused/race/400회 probe와 후속 통합 종결 이력 보존 | 새 candidate의 N17 Redis 권위 검사는 별도 미완 |
| [관측 독립 종결](observation-standalone-closure-20260913.md) | archive tar/manifest·원소스 대조 확인 | [N7S9](../../todo/n7s9-ingest-observability-contract-20260909.md)의 L/R/H와 N7 운영 coverage는 열린 상태 |
| [N15-A1 날짜 라벨 보고](n15a1-completion-report-20260909.md) | 원 구현/검사/배포 이력, 신규 후보 4TZ 각5 PASS. 이번 새 브라우저 실행 없음 | [N15](../../todo/n15-us-session-candles-plan-20260908.md)의 B/C/E/F |
| [N14-H 반박 채택 종결](n14h-n10-adoption-20260909.md) | 인수한 N10 SHA `09a6b1fc…`가 현 문서와 일치. H는 설계 인계 단위 | [N10](../../todo/n10-bar-selection-plan-20260905.md) 네 production 게이트 |

관측 종결 원문의 '부모 참조 때문에 이동하지 않음'은 당시 보관 결정이다. 이번 사용자 지시에 따라 이동하고 부모/지도에 새 참조를 추가했다. 역사 원문은 덮어쓰지 않았다.

N4 현재 발주 범위는 역사상 완료됐으나 신규 통합 후보의 원본 해시 검사 회귀가 확인되어 이번에는 todo에 유지한다. 이를 E3/E4 계산 활성화 미완 때문이라고 혼동하지 않는다.

전체 검수·미이행·회귀 근거는 [검수 보고](../../todo/three-week-review-20260920.md)에 있다. 기존 done/ 및 9/9 archive 문서는 현재 위치를 유지한다.
