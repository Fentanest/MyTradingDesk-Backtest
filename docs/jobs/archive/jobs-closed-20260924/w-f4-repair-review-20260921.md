# W-F4 수리 검수 지시 — 커밋 `7a84f30e` (2026-09-21)

- 검수 담당 Astra `gpt-6-astra`. **제품 코드·테스트·설정 수정 금지, 커밋·push·배포 금지.** 빌드와 검사 실행, `/tmp` 로그 작성은 허용이자 필수다.
- 대상: 브랜치 `w-f4`, 검수 SHA `7a84f30e`, 직전 SHA `e7499b89`. worktree `/home/better0101/projects/mytradingdesk/.worktrees/w-f4`.
- 배경 지시서: `docs/jobs/todo/w-f4-repair-20260921.md`. 공통 규칙 `PROJECT_RULES.md` 를 먼저 읽는다.

## 1. 무엇을 고쳤는가

축출된 캐시 인덱스가 예산에서 빠진 채 메모리에 남던 결함을 고쳤다. 예산이 resident 마다 캐시의 인덱스 정리 콜백을 들고 있다가 축출 시 제품 경로에서 직접 호출한다. `metrics()` 의 정리 부작용은 제거했고 `is_resident` 는 삭제됐다.

## 2. 검수 초점 — 이 넷을 본다

1. **락 순서와 교착.** 정리 콜백이 캐시 자신의 락을 다시 잡는 구조다. Claude 가 1차로 확인한 바는 이렇다. `admit` 에서 `cleanup()` 이 `state` 락을 놓은 뒤 `_admission` 만 든 채 호출되고, 두 캐시 모두 `admit` 호출 시 자기 락을 잡지 않으며 인덱스 삽입은 한 문장 안에서 락을 잡았다 놓는다. **이 분석을 그대로 믿지 말고 독립 확인하라.** 특히 `Drop for CandleAllocation` 이 `state` 락을 잡는데 `drop(victim)` 이 어떤 락을 든 채 실행되는지, `register_index_cleanup` 의 즉시 `cleanup()` 경로, `pin`·`remove` 경로를 본다. **다중 스레드 동시 put/get/축출 재현을 실제로 돌려라.**
2. **누수가 정말 사라졌는가.** churn 증거는 45회 축출 뒤 resident 3개·인덱스 3개 일치다. 되돌림 관찰을 하라 — 정리 콜백 등록을 없애면 반례가 실패하는가.
3. **과금 정합.** 정리 콜백이 키 사본을 하나 더 들고 있어 `bookkeeping_bytes` 를 2배로 계산한다. 실제로 두 사본이 맞는지, 과소·과대 계상이 아닌지 본다.
4. **하네스 공백이 실제로 메워졌는가.** 실제 CSV·proof 로드 경로를 타는지, transient 가 서로 다른 종목인지, 초과 working set churn 이 진짜 축출을 일으키는지.

## 3. 바뀌지 않아야 할 것

공유 예산 합산, pin 중복 과금 방지, 마지막 pin 해제, typed 거부 경로, 세션별 키 구분, `R_limit` null 유지. 이 중 하나라도 약해졌으면 차단이다.

## 4. 이번 검사

- `e7499b89..7a84f30e` diff 전체를 읽는다.
- `cargo test --locked n13_f4_`, `n13_f3_`, `n13_f1_`, F2→F1/F3 invalidation, 그리고 `historical_reader::tests::n13_f4_eviction_reclaims_legacy_and_historical_indexes` 를 실제로 돌린다. **선택 건수 0 은 통과가 아니라 실패다.**
- 동시성 재현을 새로 만들어 돌린다. 임시 재현 코드는 `/tmp` 에 두고 제품 트리에 넣지 않는다.
- `CARGO_TARGET_DIR=/tmp/mtd-w-f4-target` 을 쓴다. 이미 따뜻하다.
- `validate-all.sh --full` 은 돌리지 않는다. 3차 통합 후보로 이월한다.
- **주 저장소에서 다른 잡이 detached HEAD 로 전체 검증 중이다.** 주 저장소의 git 상태를 바꾸지 않는다. 읽기만 한다.

## 5. 금지

`.env` 접근 금지. `docs/jobs/**` 커밋 금지·`git add -f` 금지. 운영 Redis(`mytradingdesk-redis-1`, 6379) 쓰기·`FLUSHDB` 금지. 실주문 금지, **키움은 실계좌다.** push·배포 금지. 주 저장소 미커밋 문서 5건(`CLAUDE.md`, `docs/agent-dispatch-runbook.md`, `docs/backlog.md`, `docs/deployment-runbook.md`, `docs/review-notes.md`)은 Claude 소유이니 건드리지 않는다.

## 6. 보고

검사마다 명령 전문·대상 SHA·선택 건수·exit·로그 절대경로 `/tmp/f4rev-<검사>.log` 를 적고 각 로그 첫 줄에 같은 정보를 적는다. 소견은 차단·비차단·권고·미확인으로 나눈다. 차단에는 파일·줄 위치, 도달 조건, 사용자에게 보이는 증상을 적는다. 수리하지 않는다.
