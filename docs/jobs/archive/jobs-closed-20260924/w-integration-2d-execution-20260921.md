# 2차 통합 마무리 지시 (2차-d) — N17 테스트 기대값 정정과 main ff · 2026-09-21

- 요청 모드: plan-and-implement. 통합 담당 Sol `gpt-5.6-sol`. 판정 Claude.
- 브랜치 `integ-2`, 현행 HEAD `31be1a35`. 작업 공간은 worktree `/home/better0101/projects/mytradingdesk/.worktrees/integ-2`.
- 선행: 2차-c(`task-muaoxmw4-o3x3rf`) 완료. Clippy 177/181(신규·증가 0, stale allowlist 0), freshness·persistence 집중 검사 통과, 격리 Redis 제거 완료. **`validate-all --full` 이 프런트 단위 691건 중 1건 실패로 끝나 ff 미실행.**

## 1. 고칠 것 — 딱 한 줄

`apps/open-trading-api/strategy_builder/frontend/src/lib/api/overseas-market-cache-authority.test.ts` 23번째 줄

```
assert.equal(first.persistenceCoverage.reason,"identity_mismatch");
```

를 `"invalid_metadata"` 기대로 바꾼다.

**근거(Claude 판정)**: 제품 코드가 맞고 테스트 기대값이 낡았다.

- fixture `api-gateway-go/handlers/testdata/n17-expired-overseas.json` 의 `persistence_coverage.identity` 는 여섯 필드가 모두 빈 문자열이다. **이 fixture 는 2차 통합에서 바뀌지 않았다.**
- 바뀐 것은 디코더다. `n7s9-lrh.ts` 의 `persistenceIdentity` 가 `text(...)`(빈 문자열 허용)에서 `nonempty(...) && length <= 128` 로 강화됐다. 이 강화는 W-N7S9-2c(`b01dab84`)가 Astra 차단 「decoder 필수 필드 결손 수용·Go parity 불일치」를 해소하며 **의도적으로** 넣은 것이다.
- 강화된 검사는 `n7s9-lrh.ts:80` 에서 먼저 걸리고, identity 비교(`:82`)는 그 뒤다. 따라서 빈 identity 는 `invalid_metadata` 로 나온다.
- 의미상으로도 맞다. 빈 identity 는 「다른 레코드의 영수증」이 아니라 「identity 를 주장하지 않는 응답」이다.
- **안전 등급 변화 없음**: 두 경로 모두 `status: "unavailable"` 을 낸다. 권위 만료의 정확한 사유는 같은 테스트가 검사하는 `intradayEvidence.verdict.reason === "cache_authority_expired"` 가 이미 들고 있다.
- **identity_mismatch 검사 자체는 사라지지 않는다.** `n7s9-lrh.test.ts:28` 이 유효한 identity 에 대해 `{ symbol: "000660" }` 불일치를 따로 검사하며, 그 테스트는 이번 실행에서 통과했다.

주석이 필요하면 「빈 identity 는 권위 철회이며 강화된 필수 필드 검사에서 invalid_metadata 로 분류된다」는 취지를 한 줄로 남긴다. **fixture 와 제품 코드는 바꾸지 않는다.**

## 2. 바꾸지 말 것

- `n7s9-lrh.ts` 의 강화된 검사를 되돌리지 않는다. 그것이 이번 통합에 들어온 수리다.
- Go fixture `n17-expired-overseas.json` 을 바꾸지 않는다. 등록된 Go stale handler 가 실제로 내보내는 바이트다.
- 같은 테스트의 나머지 단언(봉 2개·close 312.7·volume 56235·`missing_retryable`·`cache_authority_expired`·만료 시각)을 건드리지 않는다.
- Clippy 기준선 181 을 올리지 않는다. 현재 177 이다.

## 3. 검사

1. 고친 뒤 해당 파일 단독 실행으로 통과를 확인한다.
2. **`bash scripts/validate-all.sh --full` 을 주 저장소에서 한 번 완주시킨다.** 깨끗한 worktree 에는 gitignored fixture·증거·`.venv-tests` 가 없어 완주하지 못한다. `git checkout --detach <integ-2 최종 SHA>` 로 후보를 올려 실행하고 끝나면 `main` 으로 복귀한다. 이전 실행 결과를 재사용하지 않는다 — main 으로 보낼 최종 후보의 전수 결과가 필요하다.
3. 시간대 검사는 `validate-all --full` 이 `tz-matrix-test.sh all --strict` 를 이미 부르므로 따로 중복 실행하지 않는다. 존은 UTC · Asia/Seoul · America/New_York · **Pacific/Kiritimati** 넷이다.

## 4. 작업 공간·금지

- **주 저장소의 미커밋 문서 다섯 개는 Claude 소유다**: `CLAUDE.md`, `docs/agent-dispatch-runbook.md`, `docs/backlog.md`, `docs/deployment-runbook.md`, `docs/review-notes.md`. `stash`·`checkout --`·`reset`·`clean` 으로 건드리지 않는다. 2차-c 가 장시간 실행 중 3건의 동시 변경을 보존한 것과 같게 처리한다.
- **다른 잡이 worktree `.worktrees/w-f4` 에서 동시에 작업 중이다.** 그 작업 공간과 브랜치 `w-f4` 를 건드리지 않는다.
- `.env` 를 읽거나 수정하거나 출력하지 않는다. `docs/jobs/**` 는 gitignored 다. 커밋하지 않고 `git add -f` 를 쓰지 않는다.
- 운영 Redis(`mytradingdesk-redis-1`, 6379)에 쓰지 않는다. `FLUSHDB` 금지. 필요하면 전용 `redis:7-alpine` 을 `127.0.0.1:6409` DB 15 로 띄우고 사용 뒤 제거한다.
- 실주문 금지. **키움은 실계좌다.** LEAN 은 제거하지 않는다. push·배포 금지.

## 5. 보고

검사마다 명령 전문·대상 SHA·**선택 건수**·exit·로그 절대경로 `/tmp/integ2d-<검사>.log` 를 적고 각 로그 첫 줄에 같은 정보를 적는다. 로그 경로 없는 통과 보고는 무효다. 선택 건수 0 은 실패다. 실행하지 못한 검사는 **실행 불가**로 적는다.

## 6. 종료

`validate-all --full` 이 통과하면 CHANGELOG 를 갱신해 커밋하고 `integ-2` 를 `main` 으로 fast-forward 한 뒤 종료한다. **push 는 하지 않는다.** 실패하면 실패 단계와 원로그만 남기고 ff 하지 않는다.
