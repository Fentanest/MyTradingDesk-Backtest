## Intraday validation executed artifact operations

이 디렉터리는 `run_intraday_validation_suite.py --execute`로 실제 smoke를 돌린 뒤,
그 결과를 `baseline`과 `comparison`으로 안정적으로 승격하는 운영 체크리스트를 담는다.

### 권장 시작점: pipeline 한 번으로 report/gate/publish 묶기

```bash
python apps/open-trading-api/backtester/validation/run_intraday_validation_pipeline.py \
  --start-date 2026-05-01 \
  --end-date 2026-05-31 \
  --execute \
  --promote-baseline \
  --pretty
```

- 이 명령은 `suite -> assertion -> publish -> promotion manifest`를 한 번에 묶는다.
- 실행 후 `validation/reports/index.json`도 함께 갱신돼 최신 report와 최신 executed report를 바로 확인할 수 있다.
- 결과 report 디렉터리에는 아래 파일이 함께 남는다.
  - `assertion.json`
  - `publish.json`
  - `promotion_manifest.json`
  - `pipeline.json`
  - `report_index.json`
  - `report.md`
- reports 루트에도 아래 파일이 함께 남는다.
  - `index.json`
  - `README.md`
- 실제 운영에서는 이 pipeline을 기본 레일로 쓰고, 아래 단계별 명령은 수동 재실행/디버깅용으로 보는 편이 안전하다.

### 1. executed suite report 생성

```bash
python apps/open-trading-api/backtester/validation/run_intraday_validation_suite.py \
  --start-date 2026-05-01 \
  --end-date 2026-05-31 \
  --execute \
  --pretty
```

- 결과 디렉터리에는 최소한 아래 파일이 있어야 한다.
  - `manifest.json`
  - `backtest.json`
  - `watchbot.json`
  - `summary.json`

### 2. report assertion 통과 확인

```bash
python apps/open-trading-api/backtester/validation/assert_intraday_validation_report.py \
  --report /abs/path/to/report_dir \
  --pretty
```

- `passed: true`가 아니면 baseline 승격을 멈춘다.

### 3. promotion manifest 생성

```bash
python apps/open-trading-api/backtester/validation/build_intraday_validation_promotion_manifest.py \
  --report-dir /abs/path/to/report_dir \
  --baselines-dir apps/open-trading-api/backtester/validation/baselines \
  --comparisons-dir apps/open-trading-api/backtester/validation/comparisons \
  --pretty
```

- 이 manifest는 아래를 한 번에 고정한다.
  - canonical report 이름
  - baseline snapshot 예정 경로
  - 비교 기준 baseline
  - comparison artifact 예정 경로
  - 실제 실행에 쓸 명령문

### 보고서 빠르게 읽기

- pipeline이 남기는 `report.md`는 같은 report 디렉터리의 핵심 상태를 Markdown 한 장으로 요약한다.
- 따라서 실제 execute 이후에는 `summary.json`, `assertion.json`, `publish.json`을 따로 열기 전에 `report.md`부터 읽는 흐름이 가장 빠르다.
- 여러 run을 한 번에 훑고 싶을 때는 `validation/reports/README.md`를 먼저 열면 최신 report, 최신 executed report, 최근 run 상태 표를 바로 볼 수 있다.
- committed 기준선과 비교 이력은 각각 `validation/baselines/DASHBOARD.md`, `validation/comparisons/DASHBOARD.md`에서 빠르게 훑을 수 있다.
- 세 축을 한 번에 보고 싶을 때는 `validation/OVERVIEW.md`를 먼저 열면 최신 report / baseline / comparison과 핵심 대시보드 경로를 바로 확인할 수 있다.
- overview에서 바로 실행으로 이어가려면 같은 문서의 `Common Commands` 블록을 기준으로 pipeline 실행과 baseline check를 시작하는 흐름이 가장 빠르다.
- reports/baselines/comparisons 대시보드도 각각 최신 artifact 경로와 자주 쓰는 명령을 같이 보여주므로, 실제 운영에서는 `OVERVIEW.md -> 필요한 DASHBOARD/README -> latest artifact` 순으로 내려가는 편이 가장 빠르다.
- baseline 승격이 필요한 경우에는 overview나 reports dashboard의 `publish_intraday_validation_artifacts.py` 명령 블록을 그대로 시작점으로 쓰는 편이 가장 덜 헷갈린다.

### 4. baseline / comparison artifact publish

```bash
python apps/open-trading-api/backtester/validation/publish_intraday_validation_artifacts.py \
  --report-dir /abs/path/to/report_dir \
  --baselines-dir apps/open-trading-api/backtester/validation/baselines \
  --comparisons-dir apps/open-trading-api/backtester/validation/comparisons \
  --promote-baseline \
  --pretty
```

- 이 단계는
  - 현재 executed report를 canonical baseline snapshot으로 승격하고
  - 직전 committed baseline이 있으면 comparison JSON도 함께 남긴다.

### 5. baseline 대비 회귀 확인

```bash
python apps/open-trading-api/backtester/validation/check_intraday_validation_against_baseline.py \
  --current /abs/path/to/report_dir \
  --baselines-dir apps/open-trading-api/backtester/validation/baselines \
  --pretty
```

### 6. baseline 인덱스/비교 산출물 확인

```bash
python apps/open-trading-api/backtester/validation/index_intraday_validation_baselines.py \
  --baselines-dir apps/open-trading-api/backtester/validation/baselines \
  --pretty
```

### 7. 운영 메모

- `reports/`는 gitignore 대상이다. 기준 결과를 남기려면 `baselines/`와 `comparisons/` 산출물이 필요하다.
- baseline 승격 전에는 `summary.json`의 `overall_status`뿐 아니라 `backtest`와 `watchbot` 섹션의 `passed/failed/partial/planned` 분포를 함께 본다.
- smoke를 위해 Docker나 임시 컨테이너를 띄웠다면, 실행 후 모두 종료한다.
