# N16 A/B/D 잔여 실행 경계 — Astra 판정 인수, 2026-09-20

## 기준

- 상위 정본: `n16-intraday-minute-cache-plan-20260909.md`
- 구현 기준 사본: N16-C1 및 N2가 반영된 `c1_chain-20260919`
- N17 writer authority는 `n15_chain-20260919`에서 진행 중인 별도 소유다. N16은 allocator/fence를 다시 만들지 않는다.
- 지수 앵커, full-capture, 능동 heartbeat 정책은 선택하지 않는다.

## 즉시 구현

### B — passive transport와 writer 실패 종료

- 기존 transport 사실에서 수신·저장·거부·commit-unknown을 typed counter/result로 노출한다.
- writer 오류는 성공이나 무응답으로 접지 않고 terminal typed unavailable/error로 끝낸다.
- heartbeat를 새로 송신하거나 broker/feed 트래픽을 늘리지 않는다.

### D1 — provider-only 장중 분봉 캐시

- provider가 자기서술한 축·거래일·기간·generation을 통과한 1분봉만 admission한다.
- 합계 64MiB, 항목 상한 16MiB, TTL 20초를 적용하고 LRU/예약량을 계측한다.
- cache key는 market/session/symbol/period/source generation을 포함한다.
- cache hit도 원래 absolute expiry와 provenance를 보존한다. 만료·축 불일치·generation 불일치·권위 부재는 miss/unavailable이다.
- 영속 적재나 positive persistence coverage로 승격하지 않는다.

## 조건부 연결

### A1 — N17 결과 소비

- N17의 `WriterReceipt`/`WriterCommitOutcome`과 최종 공유 파일 SHA를 직렬 인수한 뒤에만 수신 관측구간과 저장 revision을 결속한다.
- N16에서 별도 authority allocator, epoch, active-token fence를 만들지 않는다.
- 상위 정본에 전체 byte 수/완전 포착 판정이 없으므로 증명되지 않은 구간은 partial/unavailable로 보존한다.

### D2 — 준비만

- 현 Redis LIST의 timestamp 필터를 delta 권위로 부르지 않는다.
- 원자 snapshot/change-index prototype, retention/overflow/crash recovery fixture를 추가할 수 있으나, positive overlay 활성화는 원천 무손실 권위가 생길 때까지 unavailable로 둔다.

## 집중 회귀

- cache key 축 격리, 20초 equality 만료, 64MiB/16MiB admission, LRU pin/예약량, generation 교체, crash/restart empty cache.
- passive counter에서 accepted/rejected-retired/authority-unavailable/commit-unknown 구별.
- N17 authority 부재·구버전 producer·지수 입력은 typed unavailable이며 양성 상태를 합성하지 않는다.

## 제외

- 지수 anchor 선택, 실브로커/실피드 호출, 실주문, 배포, 운영 cache 활성화, D2 positive overlay, 전체 검사.

