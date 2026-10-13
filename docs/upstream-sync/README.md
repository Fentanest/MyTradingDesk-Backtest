# Upstream Sync Ledger (외부 프로젝트 업스트림 병합 원장)

이 폴더는 **외부 오픈소스 원본(upstream)을 우리 포크 버전에 병합**할 때마다 그 작업·변경내용·근거·커밋내역을 남기는 영구 기록이다. 계획/설계 문서는 작업 중 `docs/jobs/todo`에서 오프라인 관리하고, 종결 시 핵심 결과·후속을 `CHANGELOG.md`·`docs/backlog.md`에 남긴 뒤 원문을 오프라인 아카이브로 묶는다. 이 원장은 git에 커밋해 히스토리로 남긴다.

## 대상 외부 프로젝트
- **TradingAgents** — LLM 종목분석. upstream: https://github.com/TauricResearch/TradingAgents → 원장: [tradingagents.md](tradingagents.md)
- **open-trading-api** — 한투 OpenAPI Go+Rust 포팅 + 실시간/주문 워크스페이스 → 원장: [open-trading-api.md](open-trading-api.md)
- (그 외 외부 원본을 포크에 병합하면 여기 `<project>.md` 추가)

## 원장 파일당 기록 규칙
각 sync 엔트리(최신이 위)에 다음을 남긴다:
1. **일자 / 상태** (계획·진행중·완료)
2. **버전 범위 & upstream SHA** (예: `v0.2.5 (65537..) → v0.3.1 (5a3d1..)`)
3. **upstream 커밋 목록** (`git log --oneline <from>..<to>`) — 무엇이 왜 바뀌었는지 추적용
4. **파일 분류** (겹침=수동병합 / 업스트림전용=클린 / 로컬전용=유지 / add-add 충돌)
5. **확정 결정** (계획 문서 링크 + 요약)
6. **작업 로그** (페이즈별 진행, 충돌 해소 방식)
7. **검증** (테스트·스모크 결과)
8. **결과 포크 커밋** (이 병합으로 우리 저장소에 생긴 커밋 SHA·메시지)

## 원본 클론 위치(로컬 대조용)
- TradingAgents: `/home/better0101/projects/mytradingdesk-refer/TradingAgents`
- open-trading-api: `/home/better0101/projects/mytradingdesk-refer/open-trading-api`

---

# 3-way 병합 스캐폴드

우리 포크는 업스트림 저장소를 fork 한 게 아니라 **vendoring**(`apps/<project>` 에 트리만 복사)이라
자체 git 히스토리가 없다. 그래서 업스트림을 따라잡으려면 임시 저장소에 공통조상을 인공적으로 세우고
3-way merge 를 돌려야 한다. 그 스캐폴드를 만드는 스크립트가

    scripts/upstream-merge-scaffold.sh

이다. **비파괴적**이다 — 업스트림 클론과 `apps/<project>` 는 읽기만 하고 모든 쓰기는 작업
디렉터리(기본 `/tmp/upstream-merge-scaffold/...`) 안에서만 일어난다.

## 왜 overlay 가 아니라 "동기화" 여야 하는가

3-way merge 에서 git 은 `base` 대비 `ours` 가 그 파일을 건드렸는지로 판단한다.
따라서 `ours` 커밋은 **실제 포크 트리와 1:1** 이어야 한다.

- ❌ **overlay** — base(업스트림 태그)를 체크아웃한 자리에 로컬 트리를 *덮어쓰기만* 하는 방식.
  포크가 **삭제한** 파일이 base 사본으로 그대로 남는다. git 은 그걸 "우리는 안 건드림"으로 읽고
  업스트림 버전을 **조용히 채택**한다. 충돌도, 경고도 없다.
- ✅ **동기화** — base 트리를 통째로 비우고 포크 트리 파일만 넣은 뒤 `git add -A`.
  추가·수정·**삭제**가 전부 인덱스에 잡혀 `ours` 가 포크 델타를 정확히 표현한다.
  (개별 `git rm` 을 호출하는 것과 결과는 같지만 누락 가능성이 없다.)

**실제 사고 기록**: v0.2.5 → v0.3.1 병합(Sync #1)에서 overlay 스캐폴드를 쓴 탓에 포크가 의도적으로
지운 **21개 파일**이 되살아났다 — 앱 레벨 `.gitignore`/`CHANGELOG.md`/`README.md`/`docker-compose.yml`/
`main.py`/`test.py` 6개(규칙 2·4 위반)와 모놀리식 테스트 15개. 그때는 복사 단계에서 화이트리스트로
걸러냈지만, 화이트리스트는 사람이 기억해야 유지되므로 다음엔 못 잡는다.

동기화 방식에서는 이 21개가 `ours` 에서 `D` 로 잡히고, 그중 업스트림이 손댄 16개는
`DU`(우리가 삭제, 업스트림이 수정) **충돌로 올라와 명시적 판단을 강제**한다. 나머지 5개
(`main.py`, `test.py`, `tests/test_dataflows_config.py`, `tests/test_model_validation.py`,
`tests/test_ticker_symbol_handling.py`)는 업스트림이 손대지 않아 삭제 상태 그대로 유지된다.

## 사용법

```bash
scripts/upstream-merge-scaffold.sh \
  --upstream ~/projects/mytradingdesk-refer/TradingAgents \
  --local    ~/projects/mytradingdesk/apps/tradingagents \
  --from v0.3.1 --to v0.4.0
```

| 인자 | 뜻 |
| --- | --- |
| `--upstream <경로>` | 업스트림 원본 클론 (읽기 전용) |
| `--local <경로>` | 우리 포크 트리 (읽기 전용) |
| `--from <태그>` | 현재 포크가 갈라져 나온 지점 = 공통조상(`base`). 원장의 직전 sync `to` 값 |
| `--to <태그>` | 이번에 받아올 업스트림 지점(`theirs`) |
| `--work <경로>` | 작업 디렉터리 (기본 `${TMPDIR:-/tmp}/upstream-merge-scaffold/...`) |
| `--local-rev <리비전>` | 로컬 트리를 디스크가 아니라 이 git 리비전에서 재현 (과거 병합 재현·검증용) |
| `--include-untracked` | 추적 파일 + ignore 되지 않은 미추적 파일까지 포함 |
| `--fs-scan` | 파일 목록을 git 대신 파일시스템 스캔으로 생성 (`__pycache__` 등 제외) |
| `--expect-deletions <N>` | 포크 삭제 파일 수가 N 이 아니면 실패 |
| `--verify-only` | 검증까지만 하고 merge 는 생략 |
| `--force` | 작업 디렉터리가 비어있지 않아도 지우고 시작 |

종료 코드: `0` 성공(충돌은 정상 산출물) / `2` 사용법·환경 오류 / `3` 검증 실패 / `4` 충돌 이외의 merge 실패.

기본값은 `git ls-files` 기준(= 커밋된 포크 트리)이다. `__pycache__`·`.pytest_cache`·`*.egg-info`
같은 빌드 잔재가 `ours` 에 섞이지 않는다.

## 산출물

작업 디렉터리 안에:

| 경로 | 내용 |
| --- | --- |
| `repo/` | 스캐폴드 git 저장소. `base`/`ours`/`theirs` 브랜치, merge 결과(충돌 포함)가 `ours` 에 있음 |
| `report/summary.txt` | 요약 (델타 수, 충돌 수, 삭제 목록) |
| `report/deletions-expected.txt` | base 에 있는데 포크에 없는 파일 — **스크립트가 git 과 무관하게 직접 계산** |
| `report/deletions-actual.txt` | `git diff --name-status --no-renames base ours` 의 `D` 항목 |
| `report/conflicts.txt` | 충돌 파일 (상태코드 `UU`/`AA`/`UD`/`DU`/`AU`/`UA`/`DD` 별) |
| `report/upstream-new-files.txt` | `base..theirs` 의 `A` — 클린 적용될 업스트림 신규 파일 |
| `report/base-to-ours.name-status.txt` | 포크 델타 전체 |
| `report/merge-output.txt` | `git merge` 원문 출력 |

## 검증 단계 (이 스크립트의 핵심)

`deletions-expected` 는 **파일 목록 집합 연산**으로, `deletions-actual` 은 **git 이 판단한 diff** 로
각각 독립적으로 구한다. 두 목록이 한 줄이라도 다르면 `ours` 가 포크 트리와 1:1 이 아니라는 뜻이므로
스크립트가 종료코드 3 으로 멈춘다. 즉 **overlay 회귀는 구조적으로 불가능**하다.
(`.gitignore` 로 인해 파일이 스테이징에서 빠지는 경로도 `git add -A -f` 로 막아둔다.)

## 병합 절차 (스캐폴드 이후)

1. `report/summary.txt` 로 델타 규모 확인, `report/conflicts.txt` 로 충돌 분류 파악.
2. `repo/` 에서 충돌 해소 → `git add` → `git commit`.
   - `DU`(우리가 삭제, 업스트림이 수정)는 **포크가 의도적으로 지운 파일**이다.
     기본 판단은 `git rm` (삭제 유지). 되살릴 거면 원장에 사유를 적는다.
   - `AA`(양쪽 신규)는 같은 경로에 독립 구현이 생긴 것이므로 어느 쪽을 남길지 원장에 기록.
3. 병합 트리를 `apps/<project>` 로 복사하기 **전에** `report/deletions-actual.txt` 를 다시 훑는다.
   그 목록의 파일이 병합 결과에 살아 있으면 복사에서 제외한다.
4. 테스트·스모크 → 원장(`<project>.md`)에 결과·커밋 SHA 기록.

## 회귀 테스트

    bash scripts/tests/upstream-merge-scaffold.test.sh

합성 픽스처(업스트림 저장소 + 포크 트리)로 삭제 감지·충돌 분류·비파괴성·가드를 검증한다.
특히 "업스트림이 손대지 않은 삭제 파일이 병합 결과에 되살아나지 않는다"가 overlay 회귀 가드다.

## 검증 실적 (2026-07-27, v0.2.5 → v0.3.1 재현)

병합 직전 포크 트리(`322bacd^`)를 `--local-rev` 로 재현해 같은 병합을 다시 돌린 결과:

```
base 파일수 111 / 포크 파일수 646
포크 델타  : 추가 556 / 수정 40 / 삭제 21 (기대 21)   ← 삭제 대조 일치
업스트림 신규(base..theirs A): 49
충돌       : 47건  (UU 29 · AA 1 · UD 1 · DU 16)
```

`DU` 16건이 Sync #1 때 **조용히 되살아났던 파일들**이다. 당시 스캐폴드는 충돌 31건만 보고했고
이 16건은 아예 충돌로 잡히지 않았다.

```bash
scripts/upstream-merge-scaffold.sh \
  --upstream ~/projects/mytradingdesk-refer/TradingAgents \
  --local    ~/projects/mytradingdesk/apps/tradingagents \
  --local-rev 322bacd^ --from v0.2.5 --to v0.3.1 --expect-deletions 21
```
