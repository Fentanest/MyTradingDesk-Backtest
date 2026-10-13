> # ⚠️ 이 지시서는 발주되지 않았다 — 통합 담당이 먼저 같은 수리를 했다 (Claude, 2026-09-21 17:0x)
>
> 3차 통합 Sol 이 독립적으로 같은 원인에 도달해 커밋 `b8d7fb1a`(handlers)·`a4e58c90`(kiwoom)로 수리했다. **Claude 검토 결과 수리 방식이 이 지시서의 3·4절과 일치한다** — 차단 가드·창·코드·정책 revision 무변경, 테스트에만 차단 창 밖 고정 시각(둘 다 14:00 KST) 주입, `orderguard.DefaultPolicy()` 유지, 기존 단언 약화 없음. 따라서 별도 발주하지 않는다.
>
> 아래 본문은 진단 기록으로 보존한다. 5절(같은 함정이 더 있는가)의 저장소 전수 확인은 통합 검수로 이월한다.

# 수리 지시 — 게이트웨이 주문 테스트가 16시~20시에 실패한다 (2026-09-21)

- 요청 모드: plan-and-implement. 구현 담당 Sol `gpt-5.6-sol`. 검수 Astra, 판정 Claude.
- **이 결함은 `main`(`d7fcbcc9`)에 이미 있다.** 3차 통합 후보가 물려받았을 뿐 병합이 만든 회귀가 아니다.
- 공통 규칙 `PROJECT_RULES.md` 전문을 먼저 읽는다.

## 1. 증상 — 매일 저녁 4시간 동안 전체 검증이 빨갛다

`bash scripts/validate-all.sh --full` 이 **한국시각 16:00~20:00 사이에 실행되면 게이트웨이 스위트에서 반드시 실패한다.** 그 밖의 시간에는 통과한다. 2차 통합의 full 은 15:2x 에 끝나 통과했고, 3차 통합의 full 은 16:04 에 게이트웨이 단계에 도달해 실패했다.

## 2. 원인 (Claude 가 원본으로 확정)

W-N18S 가 들여온 국내 저녁 주문 차단 가드가 **실제 시계**를 읽는다. 차단은 의도된 동작이고 옳다. 문제는 **일부 테스트가 시각을 고정하지 않아 그 차단에 걸린다**는 것이다.

실패 7건의 단일 원인이다. 응답은 모두 `422` `{"code":"n18_domestic_evening_blocked", "sent":false}` 다.

| 파일 | 실패 | 왜 |
|---|---|---|
| `handlers/orders_test.go` | `TestRegisterOrdersExecuteDryRunReturnsSuccessWithoutLiveHeader`(`:174`), `TestRegisterOrdersCancelDryRunKeepsCancelContract`(`:210`), `TestRegisterOrdersExecuteReturnsStructuredAuthError`, `TestRegisterOrdersExecuteWritesAuditEvent`, `TestRegisterOrdersLiveMutationsStopAt403WithoutConfirmation`(`:89`) | `Deps` 에 `OrderAuthority.Now` 를 주지 않아 실제 시계를 쓴다 |
| `kiwoom/client_test.go` | `TestKiwoomGroupRateErrorIsTerminalForMutationAndBlocksSibling`(`:139` 「mutation retried 0 times」), `TestKiwoomGlobalRateErrorBlocksDifferentResourceGroup`(`:174`) | `client.Call(... "/api/dostk/ordr" ...)` 가 `client.go:379/402` 의 `n18Gate` 에 먼저 막혀 **요청이 서버에 도달하지 않는다.** 그래서 재시도 횟수가 0 이 된다 |

**시계 주입 지점은 이미 둘 다 있다.**

- handlers: `n18_orders_test.go:18` 이 `&Deps{OrderAuthority: &OrderAuthority{Now: func() time.Time { return now }}}` 로 `2026-09-14T07:00:00Z`(= **16:00 KST, 차단 창 안**)를 고정하고 차단 발생을 단언한다.
- kiwoom: `client.go:484` 가 `c.OrderGuard.Now()` 를 쓴다.

## 3. 고칠 것

**차단 가드 자체는 절대 건드리지 않는다.** 시간 창도, 차단 코드도, 정책 revision 도 그대로 둔다. 테스트가 시각을 고정하게만 한다.

1. `handlers/orders_test.go` 의 위 5개 테스트가 `OrderAuthority.Now` 로 **차단 창 밖의 고정 시각**을 쓰게 한다. 예: `2026-09-14T02:00:00Z`(= 11:00 KST). 정확한 값은 구현자가 정하되 **16:00~20:00 KST 밖**이어야 하고 그 근거를 주석 한 줄로 남긴다.
2. `kiwoom/client_test.go` 의 위 2개 테스트가 클라이언트의 `OrderGuard.Now` 로 같은 성격의 고정 시각을 쓰게 한다. 주입 경로가 없으면 **테스트에서 주입 가능한 최소 seam 만** 추가한다. 제품 기본 동작은 실제 시계 그대로다.
3. 고정 시각은 **테스트가 검증하려는 대상과 무관해야 한다.** 요율 제한·재시도·감사 기록·403 우선순위를 보는 테스트가 시간 때문에 결과가 달라지면 안 된다.

## 4. 바꾸지 말 것

- 저녁 차단의 창·코드·메시지·`policy_revision`.
- `n18_orders_test.go` 가 **차단 창 안 시각으로 차단을 단언하는 것**. 이 커버리지가 사라지면 가드가 무방비가 된다.
- 주문 의미·세션 판정·거래소 코드 매핑. **키움은 실계좌다 — 코드 추측도 실주문 테스트도 금지.**

## 5. 함께 확인할 것 — 같은 함정이 더 있는가

저녁 차단 가드에 걸릴 수 있는데 시각을 고정하지 않은 테스트가 더 있는지 **게이트웨이 전체에서** 찾는다. `n18Gate`·`OrderAuthority`·주문 라우트를 타는 테스트를 훑고, 발견하면 같은 방식으로 고정한다. 없으면 없다고 적는다. 확장자별 repo-wide 검색으로 확인하고 현재 디렉터리만 보지 않는다.

## 6. 이번 검사

1. **수리 전 재현**: 지금은 16시~20시 KST 안이므로 그대로 실패한다. 실패 로그를 남긴다. 창 밖이면 `TZ` 로는 재현되지 않는다(가드가 존을 코드에 명시하므로 — 규칙 13). 그때는 고정 시각을 창 안으로 넣어 재현한다.
2. **수리 후**: `go test -count=1 ./...` 를 `api-gateway-go` 에서 돌린다. **선택 건수 0 은 실패다.**
3. **시각 불변 확인**: 같은 스위트를 **차단 창 안과 밖 두 시점 기준으로** 통과시킨다. 고정 시각을 쓰므로 실제 벽시계와 무관해야 한다.
4. 시간대 존 네 개에서 돌린다: UTC · Asia/Seoul · America/New_York · **Pacific/Kiritimati**. Pacific/Honolulu 는 UTC+14 대체가 아니다.
5. `validate-all.sh --full` 은 이번 잡에서 돌리지 않는다. 통합 후보에서 회수한다.

## 7. 별건 — 같이 고치지 않는다

`TestN13U11Retained3mResponsesShowDateAndLimitDefect` 도 실패하지만 **원인이 다르다.** `docs/jobs/archive/n13-rebuttal-20260907/u11-raw/000660-J-3m-130.json` 을 읽는데 그 경로가 git 에서 제외돼 있어 **깨끗한 worktree 에서만** 실패한다. 주 저장소에서는 통과한다. 이미 backlog 에 있다. 이번 범위가 아니다.

## 8. 작업 공간·금지

- 브랜치와 worktree 는 **Claude 가 발주 시점에 지정한다**(3차 통합 잡이 쓰고 있는 공간과 겹치지 않게). 지정된 곳에서만 작업한다.
- 주 저장소에서 git 상태를 바꾸지 않는다. 다른 잡이 쓰고 있을 수 있다. 커밋은 cwd 가 주 저장소일 때만 가능하다.
- 주 저장소의 미커밋 문서 5건(`CLAUDE.md`, `docs/agent-dispatch-runbook.md`, `docs/backlog.md`, `docs/deployment-runbook.md`, `docs/review-notes.md`)은 Claude 소유다. 건드리지 않는다.
- `.env` 접근 금지. `docs/jobs/**` 커밋 금지·`git add -f` 금지. 운영 Redis(`mytradingdesk-redis-1`, 6379) 쓰기·`FLUSHDB` 금지. push·배포 금지. LEAN 제거 금지.

## 9. 보고

검사마다 명령 전문·대상 SHA·선택 건수·exit·로그 절대경로 `/tmp/n18clk-<검사>.log` 를 적고 각 로그 첫 줄에 같은 정보를 적는다. 수리 전 실패 로그와 수리 후 통과 로그를 둘 다 남긴다. 로그 경로 없는 통과 보고는 무효다. 실행하지 못한 검사는 **실행 불가**로 적는다. 커밋 메시지는 한국어로 쓴다.
