# W-M2 실행 지시 — series-date-ledger 운영 이관과 WRITE=new 전환 (2026-09-21)

- 요청 모드: plan-and-implement. 구현 담당 Sol `gpt-5.6-sol`. 검수 Astra, 판정 Claude.
- 정본: `docs/jobs/todo/m2-series-ledger-incremental-store-20260909.md`. **§6-1 순서·§6-2 상태표·§6-3 CLI 경계·§9 완료 기준을 그대로 따른다.** 이 지시서는 그 정본의 4·5단계 착수 지시이며 정본을 대체하지 않는다.
- 기준 `main` = `1bebc995`. 브랜치 `w-m2`, worktree `/home/better0101/projects/mytradingdesk/.worktrees/w-m2`.
- 공통 규칙 `PROJECT_RULES.md` 전문을 먼저 읽는다.

## 1. 사용자 승인

2026-09-21 사용자 결정: **「M2는 그냥 지수 끝나는대로 당장해. 아직 실사용하고 있지 않아 이 프로젝트는.」**

정본 §8 과 3주 계획 §8 이 4·5단계를 「운영 전환 별도 승인 필요」로 보류해 왔다. **그 승인이 나왔다.** 실사용 전이므로 점검 창·되돌리기 예행연습은 필수 조건이 아니다.

**다만 두 가지는 실사용 여부와 무관하게 유지한다** — 과거에 실제로 사고가 난 지점이다.
1. **이관 전 구 writer 를 명시적으로 멈추고 배수하고 재기동을 차단한다**(정본 §6-1 첫 단계). 시간대를 골라 조용하길 기대하는 것은 안전장치가 아니다.
2. **배포 검증에서 `--write` 를 빠뜨리지 않는다**(정본 §9 배포 직전 행). 과거에 이걸 빠뜨려 `exit 0, written=false, artifact 없음` 으로 검증만 되고 재발행이 안 된 채 성공으로 읽힌 적이 있다.

## 2. 현재 실측 (Claude, 2026-09-21)

| 항목 | 값 |
|---|---|
| 운영 원장 `data/candle-ingestion/series-date-ledger.json` | **1,067,194,471 B** (2026-09-21 16:31 갱신) |
| 정본 발행 시점(2026-09-09) 실측 | 629,482,679 B |
| 12일 증가 | **약 70%** |
| 고아 임시 파일 | `.series-date-ledger.json.1789244743154023771.tmp` 99,884,168 B (09-13), `.series-date-ledger.json.1789436124484648534.tmp` 427,383,853 B (09-15) |
| 디스크 여유 | 412 GB / 1,005 GB (58% 사용) |

정본 §1 의 좌표 수·날짜 수·분포는 629 MB 시점 값이다. **1,067 MB 현행에서 다시 측정해 이관 계획의 상한(정본 §3-A-2)이 여전히 맞는지 확인한다.** 맞지 않으면 **수치를 조용히 올리지 말고 자원 표와 설계를 다시 판정해 보고한다**(정본 §10).

## 3. 고아 임시 파일 — 먼저 판정한다

위 두 파일 527 MB 는 전체 재작성이 도중에 끊긴 흔적이다. **정본 §7 은 「복구할 candidate 를 지우면 안 된다」고 못 박았다.**

- 이관 착수 전에 **두 파일이 복구 대상인지 아닌지 판정**하고 근거를 보고한다.
- 복구 대상이 아니면 처분을 제안하되 **이 잡에서 지우지 않는다.** 판정과 제안까지만 하고 Claude 판정을 기다린다.
- 정본 §8 은 「기존 고아 tmp 5 개의 처분」을 M1 소유로 두었다. **이 둘이 그 5개와 같은 것인지 다른 것인지 확인한다** — 2026-09-20 에 5개를 처분했다는 기록이 있는데 이 둘은 그보다 앞선 날짜인데도 남아 있다.

## 4. 단계

정본 §10 의 5단계 중 1~3 은 완료돼 있다(reader-first 배포, `series-ledger-tool` 구현, 격리 gate 5 시나리오 통과 — `scripts/test-m2-ledger-gates.py` 존재, `m2_contract_` 테스트 25건 확인). **이번은 4단계와 5단계다.**

4. **이관 실행** — 정본 §6-1 의 합쳐진 순서를 그대로 따른다. 구 writer quiesce·drain·재기동 차단 → owner lock 과 불변 경계 고정 → bounded private import → import 무손실 비교 → private new 에서 필요한 WAL 좌표의 canonical·evidence 검증·redo → imported/recovered digest 및 tx 별 delta 비교 → new root·ACTIVE durable 공개 → active epoch receipt 확인 후 COMMIT/settled/APPLIED terminalize.
5. **`WRITE=new` 전환.**

**각 단계 사이에 상태를 남긴다.** 중단되면 어디서 멈췄는지와 §6-2 상태표의 어느 행에 해당하는지 보고한다. **무손실 비교는 다섯 필드로 끝내지 않는다**(정본 §6-4).

## 5. 이번 검사

- 정본 §9-0 의 `m2_contract_` 회귀. **선택 건수 0 또는 ID 누락은 실패다.**
- `scripts/test-m2-ledger-gates.py` 의 5 시나리오를 **이관 직전 현행 소스로 다시 돌린다.** 이전 통과를 재사용하지 않는다 — 기준 커밋이 `1bebc995` 로 바뀌었다.
- 이관 후 **구 reader 검증**: 네트워크 차단 복제 환경에서 최신 export 의 전 field·listing hash 비교. **보관 old 를 다시 띄워 ready 가 나오는 것은 검증이 아니다**(정본 §6-1).
- `bash scripts/validate-all.sh --full` — 주 저장소에서만 완주한다. 커밋 직전 한 번.
- 시간대 네 존: UTC · Asia/Seoul · America/New_York · **Pacific/Kiritimati**.

## 6. 금지

- **운영 source 와 test destination 을 분리한다.** 운영 데이터로 부하 실험을 하지 않는다(정본 §9 fixture·자원 행).
- `.env` 를 읽거나 수정하거나 출력하지 않는다.
- `docs/jobs/**` 커밋 금지·`git add -f` 금지.
- 운영 Redis(`mytradingdesk-redis-1`, 6379) 쓰기·`FLUSHDB` 금지. 필요하면 전용 `redis:7-alpine` 을 `127.0.0.1:6416` DB 15 로 띄우고 사용 뒤 제거한다.
- 실주문 금지. **키움은 실계좌다.** LEAN 제거 금지.
- **push 금지.** 배포는 정본 §9 「배포 직전」 절차를 따르되 **Claude 판정 전에 실행하지 않는다.**
- 주 저장소의 미커밋 문서 5건(`CLAUDE.md`, `docs/agent-dispatch-runbook.md`, `docs/backlog.md`, `docs/deployment-runbook.md`, `docs/review-notes.md`)은 Claude 소유이니 건드리지 않는다.
- **다른 잡이 브랜치 `w-idxus` 와 그 worktree 를 쓰고 있을 수 있다. 건드리지 않는다.**

## 7. 보고

검사·단계마다 명령 전문·대상 SHA·선택 건수·exit·로그 절대경로 `/tmp/m2-<단계>.log` 를 적고 각 로그 첫 줄에 같은 정보를 적는다. 로그 경로 없는 통과 보고는 무효다. **`readiness 200` 만으로 이관 성공이라 보고하지 않는다**(정본 §9). 실행하지 못한 검사는 **실행 불가**로 적는다. 커밋 메시지는 한국어로 쓴다.

---

## 8. Claude 판정 — 요청된 두 건 (2026-09-21 23:2x)

### 8-1. `.env` 사본 생성 — **기각**

**비밀값 없는 `.env.example` 사본을 worktree 의 임시 `.env` 로 만들지 않는다.**

- 이 잡의 §5 는 이미 「`validate-all.sh --full` — **주 저장소에서만 완주한다**」고 적었다. worktree 에서 돌린 것이 지시 위반이다.
- 깨끗한 worktree 에는 `.env` 말고도 gitignored fixture·증거·`.venv-tests` 가 없어 어차피 완주하지 못한다(backlog 기존 항목).
- **조치**: 주 저장소에서 `git checkout --detach <w-m2 최종 SHA>` 로 후보를 올려 실행하고 끝나면 원래 상태로 되돌린다. 1·2·3차 통합이 모두 이 방식으로 완주했다.
- 가짜 `.env` 를 만들어 검사를 통과시키는 것은 **검사 우회**다. 허용하지 않는다.

### 8-2. 1 GiB 입력 상한 0.61% 여유 — **그대로 승인하지 않는다. 다만 상한을 올리지도 않는다**

**실측(Claude 재계산)**

| 항목 | 값 |
|---|---:|
| 입력 상한 `--max-input-bytes` | 1,073,741,824 B |
| 현재 원장 | 1,067,194,471 B |
| 남은 여유 | 6,547,353 B (**0.61%**) |
| 2026-09-09 → 09-21 증가 | 437,711,792 B / 12일 = **34.8 MiB/일** |
| 여유 소진까지 | **약 4.3 시간** |

**판정**: 이 상한은 원장이 629 MB 이던 시점에 정해졌고 **지금은 낡았다.** 그러나 정본 §10 의 「미동결 수치로 구현·활성화하는 우회는 허용하지 않는다 — 실패하면 수치를 조용히 올리지 말고 자원 표와 설계를 다시 판정한다」가 그대로 적용된다. **숫자만 바꾸는 것은 금지다.**

**대신 다음 순서로 푼다.**

1. **먼저 원본을 동결한다.** 정본 §6-1 의 첫 단계가 이미 「immutable source fingerprint 고정」이다. **지금 상한 아래에 있는 동안 고정 사본을 만들고 그 SHA 를 `--source-sha256` 으로 못 박는다.** 이후 원본이 계속 자라도 이관 입력은 고정된다. 사본 위치는 운영 경로 밖이며 디스크 여유는 412 GB 다.
   - **이것이 설계를 우회하는지 먼저 판정하라.** 고정 사본으로 import 한 뒤 그 시점 이후의 변경을 정본 §6-1 의 WAL redo 로 메울 수 있는지, 아니면 사본 방식이 WAL 연쇄를 끊는지 코드로 확인한다. **끊는다면 이 방법을 쓰지 않는다.**
2. **상한의 근거를 실측으로 다시 만든다.** `--max-input-bytes` 가 실제로 무엇을 보호하는지(import 중 메모리인지 시간인지) 코드로 확정하고, **입력 크기 대비 실제 자원 사용량을 계측**한다. 상한은 그 계측에서 도출한다. **1 GiB 같은 둥근 수를 다시 쓰지 않는다.**
3. 계측 결과와 새 자원표를 **정본 `m2-series-ledger-incremental-store-20260909.md` §3-A-2 에 반영**할 문안으로 제출한다. Claude 가 판정한 뒤 정본을 고친다.

**시간이 중요하다.** 하루 34.8 MiB 씩 자란다. 1번 동결을 먼저 하고 2·3번을 진행한다.

### 8-3. 지금까지의 산출물 판정

착수 전 측정·고아 임시 파일 판정·게이트 재실행·구 reader 검증·소비자 스캔은 **유효하다.** 특히 다음을 확인했다.

- 고아 임시 파일 둘 다 **EOF 절단**, 열린 handle 없음, checkpoint/manifest 없음, 9월 20일 처분한 5개와 이름·inode·SHA 모두 다른 **후속 실패 흔적**. **복구 대상 아님 판정에 동의한다.** 다만 이관이 끝날 때까지 지우지 않는다 — 이관 중 대조 자료로 남긴다.
- 날짜 항목 수가 정본의 946,775 에서 **1,747,671 로 늘었다.** 최대 좌표도 3,943 → 3,951 dates. 정본 §1 의 분포 수치가 낡았음을 함께 기록한다.

---

## 9. Claude 판정 — 시간 계약 (2026-09-22 00:1x)

### 9-1. 실측이 문제의 정체를 바꿨다

`--max-input-bytes` 는 **heap 보호값이 아니었다.** source fingerprint·스트리밍 parse·WAL 총량·export 출력의 **바이트 경계**다. Heap 은 별도 transient/coordinate cap 이, scratch 는 별도 4 GiB cap 이, 시간은 **600초 deadline** 이 따로 지킨다.

**계측**(대상 binary SHA `b3cf7ac0…`, 로그 `/tmp/m2b-resource-import-*.log`)

| 입력 | 좌표/날짜 | Wall | MaxRSS |
|---:|---:|---:|---:|
| 164,136,417 B | 7,000 / 217,000 | 96.18s | 40,200 KiB |
| 328,272,419 B | 14,000 / 434,000 | 193.85s | 50,152 KiB |
| 656,544,419 B | 28,000 / 868,000 | 439.16s | 68,816 KiB |

고정 source(56,792좌표 / 1,747,671날짜) 추정: **시간 714~911초, RSS 약 92,695 KiB.**

**따라서 막는 것은 메모리도 바이트 상한도 아니고 단일 호출 600초다.** 「4시간 뒤 이관 불가」라는 Claude 의 앞선 판단은 바이트 상한만 보고 내린 것이라 절반만 맞았다. 정정한다.

### 9-2. 입력 상한 — **제안 채택**

이번 운영 이관은 **고정 source 의 정확한 크기 `1,067,194,471 B` 와 SHA-256 `bfda6707…46bc4` 를 cap·fingerprint 로 쓴다.** 1 바이트 증가나 SHA 불일치는 거절한다. **global 1 GiB default 를 올리지 않는다.** 이것은 상한을 올리는 것이 아니라 **더 좁히는 것**이므로 정본 §10 의 금지에 해당하지 않는다.

### 9-3. 600초 deadline — **호출별 경계로 본다. resume 을 쓴다**

**선택지 (a) 채택: `exit 3` 뒤 `inspect → resume`.**

근거 넷.

1. **600초는 「이관 전체가 그 안에 끝나야 한다」는 SLA 가 아니라 단일 호출을 유계로 만드는 장치다.** 정본 §6-3 이 `--deadline-seconds` 를 공통 인자로 둔 취지가 그것이다.
2. **resume 은 설계된 경로이고 이미 게이트로 검증됐다** — 정본 §9-0 의 필수 시나리오 ② 가 「중단 → resume」이다. 우회가 아니다.
3. **재개 안전성이 확보돼 있다.** 정본 §6-2 는 「다른 source hash·epoch 의 checkpoint → resume 거절」을 못 박는다. source 가 동결돼 SHA 가 고정됐으므로 재개 대상이 바뀔 수 없다.
4. 계측상 시간을 지배하는 것은 **좌표별 payload/checkpoint fsync 횟수**다. 즉 진행 단위가 좌표이므로 재개 입자와 맞는다.

**deadline 숫자를 올리지 않는다.** 600초 그대로 두고 여러 번 재개한다.

**조건 셋을 붙인다.**

- **재개마다 동결 SHA 를 재확인한다.** 불일치면 즉시 중단한다.
- **재개 횟수와 각 회차의 진행 좌표 수를 기록한다.** 진행이 없는 재개가 반복되면 멈추고 보고한다 — 조용한 무한 재개를 금지한다.
- **부분 진행 상태로 `ACTIVE` 를 게시하지 않는다.** 정본 §6-1 의 순서를 지킨다.

### 9-4. 이관 착수 승인

**사용자가 2026-09-21 에 승인했고, 위 두 판정으로 기술 전제가 닫혔다. 이관을 진행한다.**

정본 §6-1 순서대로: 구 writer quiesce·drain·재기동 차단 → owner lock 과 불변 경계 고정 → bounded private import(재개 허용) → import 무손실 비교 → 필요한 WAL 좌표 canonical·evidence 검증·redo → digest·tx delta 비교 → `ACTIVE` durable 공개 → receipt 확인 후 terminalize → `WRITE=new`.

**여전히 금지**: push, 컨테이너 이미지 재배포, NXT 재발행. 이관과 쓰기 전환까지 수행하고 **배포는 별도 판정을 받는다.**

---

## 10. Claude 판정 — 이관 중단과 재개 계약 결함 (2026-09-22 01:2x)

### 10-1. 중단은 옳았다

Sol 이 §9-3 의 조건 「진행 없는 재개가 반복되면 멈추고 보고한다」를 정확히 적용했다.

| 호출 | 좌표 진행 | exit | 결과 |
|---|---:|---:|---|
| bounded import | 0 → 53,395 / 56,792 | 3 | 600초 deadline(정상) |
| resume 1 | 53,395 → 56,792 | 2 | 불완전 mount 로 canonical ENOENT |
| resume 2 | 56,792 → 56,792 (**0**) | 137 | private redo 가 600초 초과 후 **강제 종료** |
| resume 3 | 56,792 → 56,792 (**0**) | 2 | `resume coordinate bytes changed at line 45140` |

### 10-2. 원인 — redo 단계가 두 계약 밖에 있다 (Claude 원본 확인)

`series_ledger_store/migration.rs` 실측.

- **`:838` deadline 검사가 원본 좌표 순회 callback 안에만 있다.** private redo 루프에는 없다.
- **`:988` private redo 는 좌표를 제자리 교체한다.**
- **`:1121` `checkpoint.complete = true` 는 전체 redo 가 끝난 뒤에만 기록된다.**
- **`:870` 재개는 `index < resumed_from` 좌표를 읽어 `existing.bytes != bytes` 로 원본 파생 바이트와 비교한다.**

결과: redo 도중 종료되면 ① deadline 이 안 걸려 **SIGKILL(137)** 로 죽고 ② 체크포인트는 `complete=false` 인데 디스크에는 원본 바이트와 교체 바이트가 **섞여 있고** ③ 다음 재개의 원본 바이트 검사가 이미 교체된 좌표에서 반드시 실패한다. **영구히 재개 불가다.**

**redo 단계가 deadline 계약과 재개 유효성 계약 양쪽 밖에 있는 것이 결함의 본체다.** 수치나 시간을 올려서 푸는 문제가 아니다.

### 10-3. 현재 후보 — 폐기한다 (삭제는 하지 않는다)

`m2c-20260922-operational` 후보는 `next_coordinate=56792`, `complete=false`, `candidate_bytes=782,878,672` 다. 디스크 상태가 **원본 바이트와 redo 교체 바이트의 알 수 없는 혼합**이고 그 경계를 기록한 것이 없다.

- **이 후보로 재개하지 않는다.** Sol 의 「현재 후보에 추가 resume 을 수행하면 안 된다」에 동의한다.
- **삭제하지 않는다.** 정본 §7 「복구할 candidate 를 지우면 안 된다」와 수리 검증용 대조 자료로 보존한다.
- 수리 뒤 **새 migration ID 로 처음부터** 다시 한다. 동결 source 는 그대로 쓴다(SHA `bfda6707…46bc4`, 보관 old 원장과 일치 확인됨).

### 10-4. 운영 복구 — Claude 가 직접 수행함

이관을 위해 멈춘 **코어 엔진 컨테이너가 54분간 내려가 있었다**(`exited 137`, restart=`no`). 원장 writer 뿐 아니라 데스크 API·웹소켓·전략 평가·워치봇이 같은 컨테이너다.

정본 §6-2 가 이 상태를 정의한다 — 「`ACTIVE` 없음 + 완료·중단 candidate 존재 | **live reader 는 candidate 를 선택하지 않음**」. `inspect` 도 `active_state=legacy` 로 확인됐다. 따라서 재기동은 안전하다.

**Claude 가 `docker start` 로 복구했다.** 실측: `running`, `RestartCount=0`, `GET :2998/health/ready` **200**, `GET :2997/api/health` **200**. 이미지·설정 변경 없음, 재배포 아님.

**후속(backlog)**: 구 writer 가 60초 안에 정상 종료하지 못해 exit 137 이 됐다. graceful stop 창이 짧을 가능성이 있다. 다음 이관 전에 확인한다.

### 10-5. 다음

1. redo 단계를 **deadline 계약 안으로** 넣는다 — 초과 시 `exit 3` 으로 깨끗이 나온다. SIGKILL 을 재개 경로로 쓰지 않는다.
2. redo 진행을 **체크포인트에 남긴다** — 재개가 어느 좌표까지 교체됐는지 알아야 한다. 원본 바이트 검사를 이미 교체된 좌표에 적용하지 않는다.
3. **private redo 도중 중단 회귀를 추가한다.** 정본 §9-0 의 필수 시나리오 ②(중단 → resume)가 redo 구간을 덮지 못했다는 것이 이번에 드러났다.
4. 수리·검증 뒤 새 migration ID 로 이관을 다시 시도한다.

---

## 11. Claude 판정 — 이관 완료와 공개 조건 (2026-09-22 03:2x)

### 11-1. 이관은 승인 범위까지 완료됐다

새 migration ID `m2e-20260922-operational`, epoch `0bf07231…677ca`. 상태표 종료 행은 **`ACTIVE` 없음 + 완료 candidate 존재**이고 실제 health 도 `selection=Legacy`, `write=old` 다. 운영은 여전히 기존 원장을 쓴다.

| 항목 | 결과 |
|---|---:|
| 좌표 | 56,792 / 56,792 |
| 날짜 항목 | 1,747,671 / 1,747,671 |
| private redo | 682 / 682 |
| **resume 횟수** | **0** |
| checkpoint | `complete=true` |
| verify | exit 0, `next_action=activate` |

**수리가 실증됐다.** G2 가 **import 중단과 private redo 중단 두 흐름 모두** `exit 3 → resume exit 0 → verify exit 0` 를 보였다. §10-5 가 지적한 게이트 공백이 메워졌다.

**무손실 비교가 전수다.** 전 키 집합·모든 논리 필드·eligibility·root header/stats/window/scan_complete·payload·listing hash 를 비교했고, WAL 682건 각각을 `tx_id`·`new_sha`·`ledger_epoch`·`projection_digest` 로 canonical projection 과 대조했다. `unsupported_prepared_abort=false`.

### 11-2. 계측 추정이 빗나갔다 — 기록해 둔다

§9-1 의 계측 추정은 **714~911초**였고 「단일 600초 호출로는 못 끝낸다」가 판정 근거였다. 실제로는 **resume 0회로 완주**했다. 합성 fixture 의 좌표 밀도와 실제 원장의 밀도가 달랐던 것으로 보인다. **추정이 보수적이었던 것은 다행이나, 그 추정을 근거로 내린 §9-3 판정의 전제가 정확하지 않았음을 기록한다.** resume 계약을 고친 것 자체는 독립적으로 옳았다 — 실제로 그 결함이 1차 시도를 영구히 막았다.

### 11-3. 공개 전 조건 — 되돌아갈 수 있음을 먼저 증명한다

**`ACTIVE` 공개는 되돌리기가 어려워지는 지점이다. 그 전에 탈출 경로가 실제로 작동함을 확인한다.**

정본 §9 「검수」 행이 **구 reader 검증**을 요구하고, §6-1 이 그 방법을 「**네트워크 차단 복제 환경**에서 최신 export 의 **전 field·listing hash** 비교」로 못 박았다. 그리고 「보관 old 를 다시 띄워 ready 가 나오는 사실은 최신 export 검증이 아니다」라고 명시했다. 이전 잡에서 이 검증은 **미실행**이었다(ACTIVE·export 부재).

**따라서 공개 순서를 이렇게 정한다.**

1. **완료 candidate 에서 export 한다.**
2. **네트워크 차단 복제 환경의 구 reader** 가 그 export 를 받아들이는지 확인한다. **전 field 와 listing hash 를 비교**한다. readiness 200 만으로 판정하지 않는다.
3. 위가 통과해야 **`ACTIVE` durable 공개 → receipt 확인 후 terminalize → `WRITE=new`** 로 간다.
4. 전환 후 실제 health 가 `selection`·`write` 를 새 저장소로 보고하는지 확인한다.
5. **커밋 직전 `validate-all.sh --full` 을 주 저장소에서 완주**시킨다. 가짜 `.env` 금지.

실사용 전이라 점검 창은 필요 없지만 **되돌아갈 수 있는지 먼저 아는 것**은 실사용 여부와 무관하다.

### 11-4. 운영 관찰 — backlog

- **graceful stop 창 60초가 부족하다.** 두 번의 quiesce 가 각각 `60.266초`·`60.275초`로 창을 전부 소비하고 `exit 137` 로 끝났다. 재현성이 확인됐다. 이관 중 강제 종료는 바람직하지 않다. 창 연장 또는 종료 경로 단축을 별도로 다룬다.
- **frozen 파일 UID 불일치로 첫 import 가 `OwnerMismatch` 즉시 거절됐다.** Sol 이 **frozen 원본을 바꾸지 않고** 컨테이너 UID 0 소유의 바이트 동일 read-only stage 를 만들어 해결했다. 원본 불변을 지킨 처리로 옳다. 다만 이관 절차에 UID 요건이 문서화돼 있지 않다 — 정본 §6-3 에 추가 대상.

### 11-5. 승인

**11-3 의 1·2 단계(export → 네트워크 차단 구 reader 전 field·listing hash 비교)를 먼저 수행하고 그 결과를 보고한다. 통과하면 같은 잡에서 3·4·5 로 진행한다. 실패하면 공개하지 말고 보고한다.**

push 와 컨테이너 이미지 재배포와 NXT 재발행은 여전히 금지다. 그리고 **어떤 결과로 끝나든 구 writer 를 정상 복구하고 확인해 보고한다.**

---

## 12. Claude 판정 — 롤백이 실제로 필요했고 작동했다 (2026-09-22 04:0x)

### 12-1. §11-3 의 조건이 그대로 적중했다

**공개 전에 되돌아갈 수 있음을 먼저 증명하라**고 요구했다. 같은 잡 안에서 **실제로 되돌려야 했고, 되돌아갔다.**

| 단계 | 결과 |
|---|---|
| 완료 candidate export | 통과. 700,318,835 B, SHA `e99ce93f…3d53f` |
| **네트워크 차단 구 reader 전 필드 검증** | **통과.** 전 필드 직렬화 SHA 양쪽 동일 `69dde381…caff3`, listing `kr`/`us`/`KR`/`absent` 일치. `--network none --read-only --cap-drop ALL --user 65534` |
| `ACTIVE` 공개·terminalize | 통과. receipt installed/published/terminalized 전부 `true`, WAL 682 전건 확인 |
| **`WRITE=new` 실제 health** | **실패.** 시작 복구가 WAL 682건을 도는 중 `CapacityExceeded: retained memory budget`, 507 좌표 pending |
| **durable rollback** | **수행.** 영수증 `ACTIVE.rollback-m2e-20260922-operational.json`, SHA `1ecbb811…e716` |

**탈출 경로를 미리 증명하지 않았다면 메모리 실패를 만난 그 시점에 되돌릴 수 있는지조차 몰랐을 것이다.** 정본 §9 가 구 reader 검증을 요구한 이유가 이것이다.

### 12-2. 현재 운영 상태 (Claude 직접 확인)

```
series_ledger = {"ready": true, "selection": "Legacy", "write": "old"}
core ready=200  gateway=200  health=healthy  restarts=0
```

정본 §6-2 상태표 종료 행: **`ACTIVE` 없음 + 완료 candidate 존재.** 운영은 기존 원장을 쓴다. 완료 candidate·이전 폐기 candidate·고아 임시 파일 둘 모두 보존됐다.

### 12-3. 메모리 수리 `81f9e9fc` — 상한을 올리지 않았다

**시작 시 WAL 검사가 메타데이터를 무제한 캐시하던 것**이 원인이다. 수리는 `max_metadata_lock_pin_cache_bytes` 로 캐시를 유계화했고, **상한을 한 페이지로 줄이면 실제로 `CapacityExceeded` 가 나는지** 검사하는 회귀를 넣었다. 즉 경계를 없앤 것이 아니라 **경계가 지켜지는지 검사**한다. 정본 §10 의 「수치를 조용히 올리지 말라」를 지켰다.

**Clippy 허용목록 49 → 31 (Claude 승인).** `M2-후속` 이 31 → 13 으로 **18개 줄었다.** M2 작업이 그동안 미배선이던 코드를 실제로 쓰게 만들어 `dead_code` 진단이 사라졌고, 낡은 항목은 검사기가 실패시키므로 삭제가 **필수**다. 각 항목의 `release_condition` 이 예고한 그대로다. **증가가 아니라 감소이며 부채 상환이다.** 계약 고정값도 49→31, `M2-후속` 31→13 으로 파일과 일치한다.

### 12-4. 절차 문서에 추가할 실측 (정본 §6-3 대상)

이번에 절차에 없던 실패가 둘 나왔다. 둘 다 Sol 이 안전하게 우회했으나 **문서화되지 않으면 다음에 또 막힌다.**

- **`EXDEV` — cross-filesystem rename.** 첫 activation 이 `exit 3` 으로 실패했고 `ACTIVE` 는 공개되지 않았다(불변 확인). 동일 파일시스템 stage 로 재수행해 통과. **work-dir 와 data-root 가 같은 파일시스템이어야 한다**는 요건이 §6-3 에 없다.
- **`OwnerMismatch` — frozen 파일 UID.** import 가 즉시 거절됐다. frozen 원본을 바꾸지 않고 컨테이너 UID 소유의 바이트 동일 read-only stage 로 해결. **UID 요건이 §6-3 에 없다.**

### 12-5. 다음

메모리 수리 `81f9e9fc` 를 검수받고, 통과하면 **같은 순서로 다시 시도**한다 — export → 구 reader 검증 → `ACTIVE` → `WRITE=new` health → 실패 시 롤백. 이번에 그 순서가 실제로 작동함이 증명됐으므로 그대로 쓴다.

---

## 13. Claude 판정 — 메모리 수리 검수 통과, 재시도 승인 (2026-09-22 05:0x)

### 13-1. 원인과 수리 (Claude 원본 확인)

**원인**: 시작 복구가 WAL 682건을 순회하는 동안 **단일 read view 가 이미 사용한 metadata page 를 계속 보유**했다. 메모리가 트랜잭션 수에 비례해 늘어난다.

**수리** `81f9e9fc`: `candle_wal.rs:1438` 이 각 WAL projection 뒤 `view.release_cached_metadata_pages()` 를 호출하고, `reader.rs:502` 의 그 메서드가 **ACTIVE·root pin 은 유지한 채** 디코딩된 페이지만 비운다. 주석이 근거를 적었다 — 시작 검사는 좌표를 하나씩 소비하므로 이전 페이지 보유가 스냅샷 일관성을 강화하지 않고 유계 캐시만 소모한다.

**검증 대상 일치 확인**: `validate-all --full` 이 통과한 후보 `96548076` 과 브랜치 `81f9e9fc` 의 **tree 가 `e8c37ea70577` 로 동일**하고 diff 가 비어 있다(Claude 확인). 커밋 해시만 다르고 내용은 같다.

### 13-2. 검수 판정 — 차단 0

Claude 가 검수 초점을 **일관성**에 몰았다. 이유: 메모리 초과는 health 에서 드러나 롤백되지만 **일관성이 깨지면 실패가 조용하다.**

| 공격 | 결과 |
|---|---|
| 캐시 해제 후 동시 writer 가 같은 bucket 갱신 | **기존 메타데이터 스냅샷 유지됨** |
| 변조·삭제·epoch 불일치 재읽기 | **거절됨** |
| WAL **8,192건 / 256 bucket** 복구 2회 | 통과. metadata peak **689,286 B**, 시험 프로세스 max RSS **59.6 MiB** |
| 되돌림 관찰 | release 호출만 제거 시 원본 회귀가 `CapacityExceeded`·exit 101 |

실패했던 682건의 **12배 규모에서 유계**임이 실측됐다. Clippy 순감 18개는 **실제 운영 경로 연결에 따른 정리**로 확인됐고 P0 검사 약화도 없다.

**권고 채택**: 이번 스냅샷 공격 반례를 **정식 회귀로 편입**한다. 임시 재현으로 끝내지 않는다.

### 13-3. 재시도 승인

**§11-3 의 순서를 그대로 쓴다.** 그 순서가 이번에 실제로 작동함이 증명됐다 — 롤백까지 포함해서.

1. 완료 candidate export
2. 네트워크 차단 구 reader 전 field·listing hash 비교
3. `ACTIVE` durable 공개 → receipt 확인 → terminalize
4. `WRITE=new` 전환 후 **실제 health 가 `selection`·`write` 를 새 저장소로 보고하는지 확인**
5. 실패하면 **durable rollback**
6. 커밋 직전 `validate-all --full` 을 주 저장소에서 완주

**실측된 절차 요건 둘을 처음부터 반영한다**(§12-4): work-dir 와 data-root 를 **같은 파일시스템**에 둔다(`EXDEV` 회피), frozen source 의 **UID 를 도구 실행 UID 와 맞춘 read-only stage** 를 쓴다(원본 불변).

어떤 결과로 끝나든 **구 writer 를 복구하고 확인해 보고한다.**

---

## 14. Claude 판정 — 낡은 후보 거절은 옳았다. 이관은 한 창에서 끝내야 한다 (2026-09-22 05:3x)

### 14-1. Sol 의 중단 판정을 지지한다

완료 candidate 를 공개하지 않고 멈춘 것이 **옳다.**

| 항목 | 값 |
|---|---|
| candidate 전 필드 SHA | `69dde381…caff3` |
| quiesced legacy 전 필드 SHA | `5f188dac…1145` |
| listing hash | 일치 |
| 현재 legacy 크기 | **1,107,959,318 B** |

listing hash 만 보고 통과시켰다면 **동결 이후 쓰인 데이터를 잃었을 것이다.** 정본 §6-4 가 「무손실 비교는 다섯 필드로 증명되지 않는다」고 한 이유가 이것이다. 전 필드 비교가 실제로 사고를 막았다.

구 reader 검증은 이번에도 통과했다(전 필드 SHA `69dde381…caff3`, listing 4종 일치). **후보 자체는 건전하다. 낡았을 뿐이다.**

### 14-2. 원인 — Claude 결정의 부작용

**동결 이후 운영 writer 가 다시 돌았다.** 1차 시도가 `WRITE=new` 에서 실패했을 때 Claude 가 코어 엔진을 복구했다(§12-2). 서비스 복구 자체는 옳았다 — 데스크·전략·워치봇이 같은 컨테이너이고 54분째 내려가 있었다.

그러나 그 결과 **이관 중간에 원장이 앞서 나갔다.** 재기동 시 legacy WAL 복구까지 겹쳐 원장이 `1,067,194,471` → `1,107,959,318` B 로 **40.8 MB** 늘었다.

**교훈: 이관은 단일 quiesce 창 안에서 끝나야 한다.** 중간에 writer 를 되살리면 후보가 낡는다. 정본 §6-1 의 순서는 그 전제를 암묵적으로 깔고 있으나 **명시돼 있지 않다.** §6-3 에 요건으로 추가할 대상이다(§12-4 의 둘과 함께).

### 14-3. 다음 시도 — 조건

1. **최신 legacy 를 새로 동결한다.** `max-input-bytes` 는 **새 동결본의 정확한 크기**를 쓴다. 기존 `1,067,194,471` 을 재사용하지 않고, 전역 1 GiB 기본값도 올리지 않는다. 「조용히 올리지 않는다」는 §9-2 와 같은 원칙이다.
2. **새 migration ID·새 epoch 로 만든다.** `m2e-20260922-operational` 은 낡았으므로 활성화하지 않는다. **삭제하지도 않는다** — 대조 자료다.
3. **전 과정을 한 quiesce 창 안에서 끝낸다.** 동결 → import → verify → 구 reader 검증 → `ACTIVE` → `WRITE=new` → health 까지 writer 를 내린 채 진행한다. **중간에 되살리지 않는다.**
4. **health 가 실패하면 롤백하고 그때 writer 를 복구한다.** 그 경로는 §12-1 에서 실증됐다.
5. 끝나면 **어떤 결과든 writer 를 복구하고 확인 보고한다.**

**시간 여유는 있다.** 현재 05:3x KST, 다음 적재는 16:10 KST 다. 실측상 import 약 600초, 재시작 후 legacy WAL 복구 약 6분이다.

### 14-4. 관찰 — graceful stop 은 180초로도 부족했다

`docker stop --time 180` 도 결국 `exit 137` 이었다. 60초·180초 모두 창을 전부 소비한다. 종료 경로 자체가 오래 걸린다는 뜻이며 단순 창 연장으로 풀리지 않는다. backlog 항목을 **「창 연장」이 아니라 「종료 경로 조사」로 고쳐 적는다.**

### 14-5. 검수 권고 채택 확인

스냅샷 공격 반례 2건이 `tests.rs:2309` 에 정식 회귀로 편입됐다(커밋 `5c5cec6a`, 2 passed exit 0). 임시 재현으로 끝내지 않았다.

---

## 15. Claude 판정 — 입력 상한 계약 재판정 (2026-09-22 09:5x)

### 15-1. 정지 전에 멈춘 것이 옳다

Sol 이 **writer 를 내리기 전에** cap 계약 충돌을 발견하고 중단했다. 서비스를 내린 뒤 발견했다면 또 한 번 헛되이 원장만 키웠을 것이다(§14-2 의 40.8 MB 증가가 그 결과였다).

### 15-2. §9-2 판정이 더는 성립하지 않는다

§9-2 에서 「고정 source 의 정확한 크기를 cap 으로 쓴다 — **올리는 것이 아니라 더 좁히는 것**이므로 정본 §10 의 금지에 해당하지 않는다」고 판정했다. **그 논리는 크기가 1 GiB 아래일 때만 성립한다.**

| 항목 | 값 |
|---|---:|
| 전역 기본 cap | 1,073,741,824 B |
| 현재 원장 | **1,110,116,901 B** |
| 초과분 | 36,375,077 B |

이제 정확한 크기를 쓰는 것은 **전역 기본값을 넘는 것**이다. 도구가 `CLI may lower but not raise the adopted caps` 로 거절한 것이 맞다. **정본 §10 대로 자원표와 설계를 다시 판정한다.**

### 15-3. 실측 — 1 GiB 는 자원 근거가 아니다

§9-1 과 §13-2 의 실측을 모으면 결론이 분명하다.

| 측정 | 값 |
|---|---|
| import 164 MB / 7,000좌표 | 96.18s, RSS 40,200 KiB |
| import 328 MB / 14,000좌표 | 193.85s, RSS 50,152 KiB |
| import 656 MB / 28,000좌표 | 439.16s, RSS 68,816 KiB |
| **실제 1,067 MB 이관** | **단일 600초 호출로 완주, resume 0** |
| 검수 WAL 8,192건 / 256 bucket | metadata peak 689,286 B, 프로세스 RSS 59.6 MiB |
| 디스크 여유 | 412 GB |

`max-input-bytes` 의 정체는 **§9-1 에서 이미 확인됐다** — heap 보호값이 아니라 source fingerprint·스트리밍 parse·WAL 총량·export 출력의 **바이트 경계**다. Heap 은 별도 transient/coordinate cap 이, scratch 는 별도 4 GiB cap 이, 시간은 600초 deadline 이 지킨다.

**따라서 1 GiB 는 측정에서 도출된 안전 한계가 아니다.** 1.1 GB 입력에서 메모리도 시간도 문제가 아님이 실측됐다. 이 사실을 정본 §3-A-2 에 적어 **다음 사람이 이 숫자를 안전 경계로 오해하지 않게** 한다.

### 15-4. 판정 — source-bound 예외를 승인한다

Sol 의 권고안을 채택한다. **전역 1 GiB 기본값은 그대로 두고**, `import`·`resume`·`verify`·`activate` 에서만 다음을 **모두** 만족할 때 source-bound 상한을 허용한다.

1. `--max-input-bytes` 가 동결 source 의 **실제 byte 길이와 정확히 같을 것.** `>=` 도, 반올림도, 여유분도 허용하지 않는다.
2. **SHA 가 일치할 것.**

**이것은 상한을 올리는 것이 아니라 대상을 하나로 못 박는 것이다.** 「N 바이트까지 아무거나」가 아니라 「이 해시를 가진 이 파일 하나」다. 임의의 큰 입력을 밀어 넣는 우회로 쓸 수 없으므로 기존 전역 상한보다 **오히려 좁다.**

**필수 회귀 셋.** 하나라도 빠지면 미완이다.
- 크기가 source 와 **정확히 같지 않은** cap 은 거절된다(크든 작든).
- 크기는 같으나 **SHA 가 다르면** 거절된다.
- **다른 경로에서는 전역 1 GiB 기본값이 그대로** 적용된다.

### 15-5. 다음

1. 위 계약 변경을 구현하고 회귀 셋을 붙인다.
2. 정본 §3-A-2 에 **실측 표와 「1 GiB 는 자원 근거가 아니다」**를 반영할 문안을 제출한다. Claude 판정 후 정본을 고친다.
3. 검증 뒤 **§14-3 의 단일 정지 창 조건 그대로** 이관을 재개한다.

**이관을 그 전에 착수하지 않는다.** 그리고 이번에도 어떤 결과든 writer 를 복구하고 확인 보고한다.

---

## 16. Claude 판정 — source 결속이 파싱까지 이어지지 않는다 (2026-09-22 10:3x)

### 16-1. 검수가 잡아낸 구멍 (Claude 원본 확인)

검수 잡(`task-mubzggdv-caabr8`)은 **중간에 실패**했으나 발견을 남겼고, **Claude 가 원본으로 확인했다.**

- `fingerprint_with_exact_bytes`(`migration.rs:341`)는 읽기 전후로 dev·inode·길이·mtime 과 실제 읽은 바이트를 대조한다. **이 검사는 지문 읽기에만 적용된다.**
- **실제 파싱은 `migration.rs:751` 에서 경로를 다시 연다.** 그리고 `metadata().len() > caps.max_input_bytes` 만 본다. **파싱한 바이트의 SHA 도, 지문 대상과의 inode·dev 일치도 확인하지 않는다.**
- 검수 지적대로 **`verify` 에는 파싱 후 source 재검사도 없다.**

**따라서 지문을 찍은 파일과 실제로 읽은 파일이 같다는 보장이 없다.** 그 사이에 경로가 다른 내용을 가리키면 **다른 내용이 검증된 후보가 될 수 있다.**

### 16-2. 이것이 §15-4 판정의 전제를 흔든다

§15-4 에서 source-bound cap 을 승인한 근거가 **「SHA 가 일치할 것 — 대상을 하나로 못 박는 것이므로 기존 전역 상한보다 오히려 좁다」**였다. **그 못이 파싱까지 이어지지 않으므로 그 주장은 현재 코드에서 성립하지 않는다.**

**기존부터 있던 구멍이며 이번 cap 변경이 만든 것은 아니다.** 다만 cap 변경이 SHA 결속에 **의존**하게 만들었으므로, 이관 전에 반드시 막는다.

### 16-3. 수리 요구

1. **파싱하면서 해시하고 지문 SHA 와 대조한다.** 파싱이 끝난 뒤 불일치면 실패한다. 파싱 전에 한 번 더 읽어 해시하는 방식은 같은 창을 다시 만드므로 채택하지 않는다 — **실제로 파싱에 쓰인 바이트**를 해시해야 한다.
2. **파싱용으로 연 파일이 지문 대상과 같은 dev·inode 인지 확인한다.** 경로 재해석으로 다른 파일이 열리는 것을 막는다.
3. **`verify` 에도 같은 결속을 적용한다.** 파싱 후 source 재검사가 없다는 지적을 그대로 닫는다.
4. 가능하면 **지문 단계에서 연 파일 핸들을 파싱까지 재사용**해 재오픈 자체를 없앤다. 그것이 가장 확실하다. 구조상 불가능하면 1·2로 대신하고 이유를 적는다.

**필수 회귀**: 지문 뒤 파싱 전에 경로가 다른 내용을 가리키도록 바꾸면 **거절**된다. 크기가 같은 다른 내용도 거절된다(크기만 보는 현행 검사를 통과하는 경우).

### 16-4. 이관은 이것이 닫힐 때까지 착수하지 않는다

§15-5 의 「검증 뒤 이관 재개」 조건에 이 항목을 추가한다. 운영 데이터를 새 저장소로 옮기는 작업이 **어떤 바이트를 읽었는지 증명하지 못하는 상태**로 진행되면 안 된다.

---

## 17. Claude 판정 — full 실패는 우리가 남긴 작업 디렉터리 때문이다 (2026-09-22 11:0x)

### 17-1. 실패 내용

`validate-all --full` 이 `41a369cc` 에서 **280 passed / 8 failed** 로 중단됐다. 8건 전부 `tests/architecture/n13_f1_raw_consumer_contracts.py` 다. `_repo_sources()` 의 `rg --files --hidden -0 --glob '!data/**'` 가 권한 제한 디렉터리를 만나 `exit 2` 로 죽는다.

**원인은 기존 결함이 아니라 이관 작업이 저장소 안에 남긴 디렉터리다.**

```
/home/better0101/projects/mytradingdesk/.m2g-migration-work-20260922/candidates   (drwx------ root)
```

`.gitignore` 에도 안 잡히고 `data/**` 제외에도 안 걸린다. **검사가 저장소 오염을 정확히 잡아낸 것이다.**

### 17-2. 원인은 Claude 지시의 누락

§12-4 에서 **「work-dir 와 data-root 를 같은 파일시스템에 둬라」**고만 적었다. data-root 가 저장소 안(`data/`)이므로 Sol 이 저장소 루트를 골랐다. **「저장소 작업 트리 밖」이라는 조건을 빠뜨린 것이 Claude 잘못이다.**

**EXDEV 의 정체도 정정한다.** 호스트에서는 저장소·`data/`·`/tmp` 가 **모두 같은 파일시스템**이다(`dev=64512` 동일, 단일 `/` 마운트). 따라서 앞선 `EXDEV` 는 호스트가 아니라 **컨테이너 안의 마운트 차이** 때문이다 — 컨테이너의 `/tmp` 와 바인드된 `/app/data` 가 다른 마운트다. §12-4 의 서술을 이렇게 좁힌다.

### 17-3. 올바른 work-dir — `data/m2-migration-work/`

세 조건을 동시에 만족한다.

| 조건 | 충족 근거 |
|---|---|
| 컨테이너 안에서 `/app/data` 와 같은 바인드 트리 → `EXDEV` 없음 | `data/` 가 그대로 바인드된다 |
| git 오염 없음 | `.gitignore:80` 의 `data/**` |
| 저장소 전체 소스 스캔 제외 | `RUNTIME_SOURCE_SCAN_EXCLUSIONS` 의 `data/**` |

**정본 §6-3 에 work-dir 요건으로 추가한다.**

### 17-4. 잔여 디렉터리 처리

`.m2g-migration-work-20260922` 는 **이관 전에 멈춘 잡(m2g)** 이 만든 것이고 호스트에서 보이는 크기는 8 KB 다. `candidates` 는 root 소유라 Claude 가 읽을 수 없다.

- **Sol 이 도구로 내용을 확인해 판정한다.** 복구 대상 candidate 가 들어 있으면 보존하고 `data/` 아래로 옮긴다.
- 비어 있거나 복구 대상이 아니면 제거한다. **Claude 가 임의로 지우지 않는다** — 정본 §7 의 「복구할 candidate 를 지우면 안 된다」를 지킨다.
- 운영 데이터 안의 실제 candidate(`m2e-20260922-operational`, `m2c-…`)와 rollback marker 와 고아 임시 파일 둘은 그대로 둔다.

### 17-5. 다음

1. 잔여 디렉터리를 판정·처리한다.
2. `validate-all --full` 을 다시 완주시킨다.
3. 통과하면 **work-dir 를 `data/m2-migration-work/` 로 두고** 단일 정지 창 이관을 수행한다.

---

## 18. Claude 실행·판정 — 배포 후 이관 2회, 공개 전 중단 (2026-09-23, 사용자 1회 예외)

증거: `.git/agent-ops/evidence/integ-4/` (`m2-*`·`m2m-*` 로그, reader stdout, diff·residual·judge). 도구 `series-ledger-tool` SHA `ba64a867…`(integ-4 소스 빌드), 실행 이미지 = 배포된 core `sha256:ec19d847…`(`b68c9cd0`).

### 18-1. 선행 — 배포 없이는 이관 불가였다
운영 core 가 9/12 `ca1b251a` 이미지였고 §12 의 `WRITE=new` 실패를 고친 `81f9e9fc` 가 미배포였다. 4차 통합 + 전체 배포(`b68c9cd0`)를 먼저 했다(review-notes 2026-09-23).

### 18-2. 1차 `m2k-20260923-operational` — 달력 미마운트로 증명 필드 소실
| 단계 | 결과 |
|---|---|
| quiesce | `docker stop --time 180` → 180초, exit 137 |
| 동결 | 1,192,100,662 B, SHA `ef4e4c1b…` |
| import | exit 0, **394초, resume 0**, epoch `b5122d40…` (작업 폴더를 미리 만들지 않아 첫 호출은 exit 3 즉시) |
| verify | exit 0, 141초. 좌표 56,792 · 날짜 1,976,328 · redo 784 |
| export(격리 복제) | exit 0, 773,966,391 B |
| 옛 reader 전 필드 | 양쪽 exit 0. listing 4종 동일, **직렬화 SHA 불일치**(export `48ed13d4…` / legacy `d4a814c8…`) |

차이는 redo 784 좌표뿐이며 **`calendar_proof_id` 1,381,754 건이 export 에서 빈 값**. 원인: 도구 컨테이너에 `data/shared` 미마운트 → `project_wal_coordinate` 의 `load_market_calendar(..).ok()` 가 `None`. 나머지 21건(좌표 `us/D/EDTK.csv` 하나)은 SIGKILL 시점 legacy 미반영 WAL 이며 **writer 재기동 뒤 legacy 와 21/21 일치**를 확인했다. → 공개하지 않음, writer 복구(11:20, `Legacy/old`).

### 18-3. 2차 `m2m-20260923-operational` — verify 600초 초과
`data/shared` 를 `/host/data/core-engine/shared` 로 ro 마운트. 동결 1,192,120,957 B, SHA `f742387a…`. import exit 3(redo 343/784 에서 deadline) → resume exit 0(449초, redo 784, `complete=true`, epoch `9c0c1dcc…`) → **verify exit 3 `verify deadline exceeded`(600초)**. verify 에는 resume 이 없다. 원인: 투영이 좌표마다 달력을 재적재. → 공개하지 않음, writer 복구(12:07, `Legacy/old`, NXT ready).

### 18-4. 판정
- **이관 불가 — 코드 수리 대상(Sol)**: 투영 호출자가 달력을 한 번 적재해 넘기도록. 600초 cap 상향은 기각(§10).
- **달력 필수 마운트**를 정본 §6-3 에 추가했다. §14 의 「낡은 후보」 판정 때도 이 누락이 함께 있었을 가능성이 높다 — 그날 비교는 이것을 구별하지 못했다.
- **다음 시도 판정 기준**(스크립트 `m2judge.py`, 1차 결과를 달력 필드로만 FAIL 시킴을 확인): listing 4종 동일 · series 필드 차이 0 · legacy 전용 날짜 0 · `calendar_proof_id` 차이 0 · 날짜 필드 차이는 `proof_id/observed_rows_hash/observed_rows/proof_kind/state` 만 · 차이 좌표 ≤ redo tx · export 전용 날짜 = recovered − imported.
- **⚠️ 날짜 상한**: 동결 시점 1,976,328 / 2,000,000. 9/23 16:10 적재 뒤 초과 추정 → 수리 뒤에도 상한 재판정이 먼저다.
- 보존: 후보 `m2k`·`m2m` 작업 폴더, 동결본(`data/m2-migration-source/`), 정지 시점 원장 백업(`~/mtd-backups/20260923-m2`, `-m2m`), 배포 전 전체 백업(`~/mtd-backups/20260923-predeploy`, 29 G + pg_dumpall). **삭제하지 않는다**(§7).

## 19. 3차 `m2n-20260923-operational` — 달력 1회 적재 수리 후, 증명 재계산으로 공개 보류 (2026-09-23 13:1x–13:4x)

수리 `w-m2cal` `101be466`(import/resume/verify 가 `OnceCell` 로 달력 1회 적재, 기존 함수는 래퍼 — 운영 writer 동작 불변). `m2_contract_` 33/33(TZ=UTC). 도구 SHA `79225526…`.
| 단계 | 결과 |
|---|---|
| 동결 | 1,192,269,787 B, SHA `90ab94e7…` |
| import | exit 0, **561초 단일 호출**, epoch `0a5a5630…` |
| verify | exit 0, **222초** |
| export | exit 0, 862,529,430 B |
| 판정(`m2judge.py`) | **FAIL** — `calendar_proof_id` 차이 **5,432**(1차 1,381,754 → 99.6% 해소). 그 밖 조건 전부 통과(export 전용 날짜 11 = recovered−imported, proof 필드 10) |

남은 5,432 = 서로 다른 해시 5,346 + legacy 빈 값 86. 원인: private redo 가 **이미 legacy 에 반영된 WAL 784 tx 를 현재 달력으로 다시 투영**하며 행이 닿은 날짜의 `calendar_proof_id` 를 재계산(`project_wal_coordinate_with_calendar` 는 rows 의 날짜만 교체). 원 반영 이후 달력 항목이 바뀐 날짜만 다르다(us/D 4,348 · kr/D 974 · 29개월 분포). **정본 §6-4 「현재 proof 를 다시 계산해 옛 값을 대체하지 않는다」 위반** → 기준을 사후에 낮추지 않고 공개 보류, writer 복구 13:43(`Legacy/old`, NXT ready). 후보 보존.

### 19-1. 사용자 결정 (2026-09-23 13:5x) — A 채택
사용자: 「A로 진행, 확인안한건도 한번에 다 진행. M2이관 작업을 완전히 끝내버려.」 → **정본 §6-4 의 예외**: private redo 가 이미 반영된 WAL 을 현재 달력으로 재투영하며 생기는 `calendar_proof_id` **갱신은 허용**한다(예: KRX 2026-04-20 — 옛 번호 `e033…` 은 현재 달력·아카이브 어디에도 없고, 새 번호 `873a…` 는 「확정·개장」 기록을 가리킨다. 수집 상태·행 수 불변). 직접 대조 1,153건은 전부 확정·개장, 나머지 4,279건은 replay 생성 번호라 미확인인 채로 사용자가 수용. **빈 값으로의 변경은 여전히 0 이어야 한다**(판정 v2 `m2judge2.py`: m2n PASS, m2k FAIL 로 대조 확인). 변경 목록 전수를 증거로 남긴다.

## 20. ✅ M2 이관 완료 — `m2p-20260923-operational` (2026-09-23 13:54–14:17, Claude 실행·판정)

| 단계 | 결과 |
|---|---|
| quiesce | 13:54:52 stop, 180초 exit 137. 원장 13:46:47 이후 불변 |
| 백업 | `~/mtd-backups/20260923-m2p/candle-ingestion` |
| 동결 | 1,192,276,552 B, SHA `cc4fa9b4…` |
| import | exit 0, 554초 단일 호출, epoch `bc9ee6c4…` |
| verify | exit 0, 228초 |
| export(격리 복제) | exit 0 |
| 옛 reader ×2 | exit 0 / exit 0 |
| 판정 v2 | **PASS** — listing 4종 동일, series 필드 차이 0, 날짜 추가·삭제 0, 행 증명 차이 0, `calendar_proof_id` 갱신 5,849(714 좌표)·**빈 값 0**. 변경 전수 `evidence/integ-4/m2p-calendar-proof-changed.json` |
| activate | exit 0, `active_state=new`, ACTIVE SHA `551beea7…` (14:16:41) |
| WRITE=new | `docker start` → **20초 만에 ready**, `selection=New`, `write=new`, NXT ready, restarts 0, RSS 277 MiB |

- 도구: `series-ledger-tool` SHA `79225526…`(`101be466`), 실행 이미지 = 배포 core `ec19d847…`(`b68c9cd0`). 필수 마운트 `data/shared`(ro) 포함.
- 코어 정지 누계(오늘): 10:55–11:20, 11:29–12:07, 13:17–13:43, 13:54–14:17.
- **되돌리기 경로**: core 정지 → `ACTIVE.json` 을 `ACTIVE.rollback-m2p-…` 로 dirfd rename+fsync(9/22 실증) → legacy JSON 으로 복귀. 단 **legacy JSON 은 14:16 이후 갱신되지 않으므로** 전환 후 쓰기분은 export 로 되살려야 하며 export 는 날짜 상한 2,000,000 에 걸린다(현재 1,976,6xx). 상한 재판정 필요(backlog).
- 남은 관측: 16:10 적재가 새 저장소로 쓰이는지(16:40 자동 점검), 사후 Astra 검수(`101be466` + 판정 v2 예외).
