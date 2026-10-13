# Docker Storage, Volume Mapping, and Env Reference

## 이 문서가 답하는 질문

- 어떤 경로를 반드시 볼륨으로 빼야 하는가
- Web과 CLI가 보고서를 어디에 저장하는가
- `.env`는 어떻게 읽히고, 어떤 경우에 사라지는가
- 통합 스택에서 어떤 마운트와 환경변수가 필요한가

## 한눈에 보는 결론

운영 기준으로 최소한 아래 네 가지를 먼저 정하면 된다.

| 항목 | 권장값 | 이유 |
| --- | --- | --- |
| 런타임 영속화 루트 | `/app/data` | 보고서, 캐시, 체크포인트, 메모리 로그를 한 곳에 모음 |
| Web 결과 및 CLI 실행 이력 루트 | `/app/data/reports` | Web 결과물과 CLI 중간 로그/섹션 저장 |
| 자격증명 마운트 | `/run/secrets/tradingagents-web` | Web owner 전용 allowlisted 0600 파일, read-only |
| `open-trading-api` 연결 주소 | 같은 compose면 `http://api-gateway:2997` | 서비스 이름 기반 호출이 가장 단순함 |

## 현재 이미지와 compose 기준 파일시스템

현재 `Dockerfile`과 `docker-compose.yml` 기준 경로는 아래와 같다.

| 구분 | 컨테이너 경로 | 설명 |
| --- | --- | --- |
| 앱 코드 | `/home/appuser/app` | 이미지에 복사된 소스코드와 웹 서버 실행 경로 |
| 런타임 홈 | `/app/data` | 영속화 대상 루트 |
| 결과물 루트 | `/app/data/reports` | compose가 `TRADINGAGENTS_RESULTS_DIR`로 지정 |
| 캐시 루트 | `/app/data/cache` | 체크포인트, 종목코드 캐시, 시세 캐시 |
| 메모리 로그 | `/app/data/memory/trading_memory.md` | 과거 의사결정과 회고 저장 |
| 과거 주식 캔들 | `/app/data/candle-store` | host equity store의 read-only exact mount |
| 과거 지수 캔들 | `/app/data/candle-store/index` | host index store의 read-only exact mount |

현재 통합 compose는 `${TRADINGAGENTS_DATA_DIR:-./data/tradingagents}:/app/data`를
마운트하고, equity/index candle-store를 위 두 exact 경로에 read-only로 겹쳐
마운트한다. 따라서 보고서·체크포인트는 앱 root에 유지되지만 과거 OHLCV는 쓰지 못한다.

## 반드시 영속화할 경로

### 1. 실행 결과와 보고서

| 컨테이너 경로 | 왜 필요한가 | 권장도 |
| --- | --- | --- |
| `/app/data/reports/by_date/<YYYY-MM-DD>/<TICKER>/<RUN_ID>/run_state.json` | Web 실행 상태 복구 | 필수 |
| `/app/data/reports/by_date/<YYYY-MM-DD>/<TICKER>/<RUN_ID>/message_tool.log` | 메시지와 tool 호출 추적 | 필수 |
| `/app/data/reports/by_date/<YYYY-MM-DD>/<TICKER>/<RUN_ID>/final_state_summary.json` | 최종 상태 요약, 이력 복원 | 필수 |
| `/app/data/reports/by_date/<YYYY-MM-DD>/<TICKER>/<RUN_ID>/saved_report/` | 최종 markdown/docx 산출물 | 필수 |
| `/app/data/reports/<TICKER>/TradingAgentsStrategy_logs/` | 그래프 전체 상태 로그 | 필수 |

`saved_report/` 아래에는 보통 다음과 같은 구조가 생긴다.

```text
saved_report/
  1_analysts/
  2_research/
  3_trading/
  4_risk/
  5_portfolio/
  section_docx/
  agent_docx/
  <timestamp>_<ticker>_complete_report.md
  <timestamp>_<ticker>_complete_report.docx
```

파일명은 `tradingagents/report_artifacts.py` 규칙을 따르며, 대체로 `YYYYMMDD_HHMMSS_<ticker>_<label>.ext` 형태다.

### 2. 재시작 복구와 캐시

| 컨테이너 경로 | 예시 | 왜 필요한가 | 권장도 |
| --- | --- | --- | --- |
| `/app/data/cache/checkpoints/<TICKER>.db` | LangGraph SQLite checkpoint | 중단 실행 재개 | 필수 |
| `/app/data/cache/opendart/corp_codes.json` | OpenDART 종목 코드 캐시 | 한국 공시 조회 안정성 | 권장 |
| `/app/data/cache/sec/company_tickers.json` | SEC ticker map | 미국 공시 조회 안정성 | 권장 |
| `/app/data/candle-store/{krx,nxt,us}/D/*.csv` | 정본 주식 OHLCV(read-only) | 가격·기술지표·회고 | 필수 |
| `/app/data/candle-store/index/{krx,us}/D/*.csv` | 정본 지수 OHLCV(read-only) | benchmark·context | 필수 |

캐시는 지워도 재생성되지만, 체크포인트 DB는 복구 기능 그 자체에 쓰인다. 체크포인트를 켤 계획이면 `cache/` 전체를 함께 영속화하는 편이 낫다.

### 3. 메모리 로그

| 컨테이너 경로 | 설명 | 권장도 |
| --- | --- | --- |
| `/app/data/memory/trading_memory.md` | 과거 결정과 회고 누적 | 필수 |

이 파일이 사라지면 과거 학습 맥락이 끊긴다.

### 4. 선택적 입력 데이터

| 컨테이너 경로 | 관련 env | 설명 | 권장도 |
| --- | --- | --- | --- |
| `/app/data/toss-exports` | `TOSSINVEST_COMMUNITY_EXPORT_DIR` | Toss HTML export 디렉터리 | 선택 |
| `/app/data/toss-exports/<file>.html` | `TOSSINVEST_COMMUNITY_EXPORT_PATH` | 단일 HTML export 파일 | 선택 |

이 입력 볼륨은 읽기 전용으로 두는 것이 안전하다.

## Web과 CLI 저장 구조 차이

### Web 런타임

Web은 실행마다 `run_id`를 만들고 아래 구조를 사용한다.

```text
<results_dir>/
  by_date/
    <analysis_date>/
      <ticker>/
        <run_id>/
          reports/
          run_state.json
          message_tool.log
          final_state_summary.json
          saved_report/
```

각 파일의 의미는 다음과 같다.

- `run_state.json`: 진행 중 상태 스냅샷
- `message_tool.log`: UI 메시지와 tool 호출 로그
- `final_state_summary.json`: 최종 상태, 개별 보고서, 토론 히스토리, signal
- `saved_report/`: 최종 md/docx 산출물

Web은 서버 재시작 시 `run_state.json`과 `final_state_summary.json`을 읽어 이전 실행을 복원한다.

### CLI 런타임

CLI는 "실행 중간 저장"과 "최종 저장"이 분리되어 있다.

```text
<results_dir>/
  <ticker>/
    <analysis_date>/
      reports/
      message_tool.log
```

`reports/`는 실행 중간에 갱신되는 섹션별 markdown이다. 최종 합본과 세부 산출물은 사용자가 저장을 선택했을 때 `save_report_to_disk()`가 별도 경로에 쓴다.

CLI 기본 제안 저장 경로는 아래와 같다.

```text
./reports/<ticker>_<YYYYMMDD_HHMMSS>/
  1_analysts/
  2_research/
  3_trading/
  4_risk/
  5_portfolio/
  <timestamp>_<ticker>_complete_report.md
```

즉 Docker 영속화 관점에서는 `results_dir`만 보는 것으로 CLI 최종 저장 위치를 모두 설명할 수는 없다. 운영 시 CLI를 같이 쓴다면, 사용자가 최종 저장 대상으로 어디를 넣는지 팀 규칙을 정해두는 편이 좋다.

## 설정과 자격증명 로딩 방식

### 어떻게 읽히는가

패키지 import 시 `tradingagents/__init__.py`가 현재 작업 디렉터리 기준으로 다음 파일을 읽는다.

1. `.env`
2. `.env.enterprise`

즉 로컬 실행이든 Docker 실행이든, 프로세스 시작 시점에 CWD에서 찾을 수 있는 파일이 기준이 된다.

### 지금 compose에서 실제로 일어나는 일

현재 `docker-compose.yml`은 Web에 아래 두 가지를 한다.

1. 비밀이 아닌 `TRADINGAGENTS_*` 설정만 명시적으로 환경에 둔다.
2. `data/secrets/tradingagents-web`을 `/run/secrets/tradingagents-web`에 read-only로 마운트한다.

`tradingagents/secret_files.py`는 exact filename allowlist와 `O_NOFOLLOW`, regular-file,
0600, 필수 파일 검사를 거친 값만 startup에 읽는다. Web은 루트 `.env` 전체를 받지 않고,
일반 run DTO도 키를 받지 않는다. Web/CLI 모두 `runtime_env.json`을 읽거나 쓰지 않으며 CLI
대화형 키는 현재 프로세스에서만 유효하다. CLI의 `.env` owner 분리는 backlog다.

### 권장 전략

| 방식 | 추천 상황 | 비고 |
| --- | --- | --- |
| owner secret-file 마운트 | 현재 Web 운영 | 현재 기본 전략 |
| 루트 `.env`를 `env_file`로 주입 | 아직 이관하지 않은 CLI 단독 실행 | 후속 owner 분리 대상 |
| `.env.enterprise`를 별도 파일로 관리 | Azure 등 추가 설정 분리 | 선택 사항 |
| 외부 secret manager + 환경변수 주입 | 운영 환경, 팀 협업 | 가장 안전 |
| 외부 secret manager | 다중 호스트/HA·고빈도 회전·중앙 RBAC | KMS/Vault 전제 |

## 통합 스택 기준 권장 볼륨 매핑

운영 기준 추천 매핑은 아래와 같다.

| 호스트 경로 | 컨테이너 경로 | 모드 | 용도 |
| --- | --- | --- | --- |
| `${TRADINGAGENTS_DATA_DIR:-./data/tradingagents}` | `/app/data` | `rw` | 결과물, 캐시, 체크포인트, 메모리 로그 |
| `${TRADINGAGENTS_TOSS_EXPORTS_DIR:-./data/tradingagents/toss-exports}` | `/app/data/toss-exports` | `ro` | Toss HTML export 입력 |
| `./data/secrets/tradingagents-web` | `/run/secrets/tradingagents-web` | `ro` | allowlisted Web 자격증명 |

image entrypoint는 root로 시작하되 `/app/data` 전체를 재귀 `chown`하지 않는다. RW인
`reports/cache/memory/state` 네 child만 UID/GID 1000으로 맞춘 뒤 `gosu`로 강등한다.
`toss-exports`는 TradingAgents와 context-service가 함께 읽는 exact RO overlay이므로
entrypoint가 소유권·내용을 건드리지 않는다.

## 권장 compose 예시

```yaml
services:
  tradingagents:
    build: .
    environment:
      TRADINGAGENTS_RESULTS_DIR: /app/data/reports
      TRADINGAGENTS_CACHE_DIR: /app/data/cache
      TRADINGAGENTS_MEMORY_LOG_PATH: /app/data/memory/trading_memory.md
      TRADINGAGENTS_STATE_DIR: /app/data/state
      OPEN_TRADING_API_BASE_URL: http://api-gateway:2997
      OPEN_TRADING_API_MODE: prod
      TOSSINVEST_COMMUNITY_EXPORT_DIR: /app/data/toss-exports
    volumes:
      - ${TRADINGAGENTS_DATA_DIR:-./data/tradingagents}:/app/data
      - ${TRADINGAGENTS_TOSS_EXPORTS_DIR:-./data/tradingagents/toss-exports}:/app/data/toss-exports:ro
    depends_on:
      - open-trading-api
```

같은 Docker network라면 `OPEN_TRADING_API_BASE_URL=http://api-gateway:2997`처럼 서비스 이름을 직접 쓰는 편이 좋다. 호스트에서 따로 띄운 경우에만 `host.docker.internal` 경로를 쓴다.

## 한국장 연동 시 환경변수 기준

현재 통합 스택에서 최소한 아래 변수들을 같이 검토하면 된다.

### 필수에 가까운 값

- `OPENAI_API_KEY` 또는 사용 중인 LLM provider 키
- `OPEN_TRADING_API_BASE_URL`
- `OPEN_TRADING_API_MODE`
- `SEC_API_USER_AGENT`
- `SEC_REQUEST_MIN_INTERVAL_SECONDS` (기본 1.1초, 운영은 1초 미만 거부)

### 한국장 기능을 넓힐 때 필요한 값

- `OPENDART_API_KEY`
- `KRX_OPENAPI_KEY`
- `BOK_ECOS_API_KEY`
- `TOSSINVEST_COMMUNITY_EXPORT_PATH`
- `TOSSINVEST_COMMUNITY_EXPORT_DIR`
- `TOSSINVEST_COMMUNITY_HTML`

전체 변수명은 `.env.example`와 `.env.enterprise.example`를 기준으로 보는 것이 가장 정확하다.

## Git에 올리지 말아야 할 것

다음 항목은 코드가 아니라 운영 데이터로 취급하는 편이 안전하다.

- `.env`
- `.env.enterprise`
- `data/tradingagents/`
- `data/tradingagents/toss-exports/`
- 로컬 HTML/JS 추출물
- 개인용 DOCX, 최종 보고서 산출물

`SEC_API_USER_AGENT` 예시는 placeholder일 뿐이다. 운영 context-service는 이 값이 없으면
공유 공인 IP를 보호하기 위해 SEC 요청을 네트워크 전에 거부하므로, 반드시 실제 연락
가능한 `MyTradingDesk contact@example.com` 형태로 덮어쓴다. `Mozilla/5.0` 등
브라우저 사칭 UA와 연락처 없는 UA는 네트워크 전에 거부한다. 무-UA 비교 테스트도 같은
네트워크의 자동화 분류를 악화시킬 수 있어 운영망에서 실행하지 않는다.

모든 SEC HTTP는 context-service의 단일 영속 유량 게이트를 지난다. 기본 요청 시작 간격은
1.1초이며 프로세스 재기동과 동시 caller도 `diagnostics/sec-egress-rate-state.json`과
파일 잠금을 공유한다. 403/429는 마지막 응답부터 최소 24시간, transport/5xx는 5초부터
최대 5분까지 지수 backoff하며 `Retry-After`가 더 길면 그 값을 따른다. 이는 SEC의 공식
일일 할당량을 뜻하지 않는다. 임의의 일일 총량은 두지 않고 캐시로 중복 호출을 줄이며,
간격을 1초 미만으로 설정하면 발신 전에 fail-closed한다.

`SEC_RECOVERY_DIAGNOSTIC_ANCHOR`는 상시 설정이 아니다. 브라우저에서 정확한 SEC URL이
성공해 IP 전체 차단 가설이 깨졌는데 자동화 요청만 403인 경우, 마지막 실제 `sent` UTC
anchor와 정확히 같은 값을 잠시 넣어 ops 인증·nonce·명시 확인을 거친 ticker-map 진단 한
건만 24시간 게이트 전에 허용한다. 그 요청이 새 anchor를 쓰는 순간 값은 자동으로 무효가
되며, 운영 cache나 일반 TradingAgents SEC admission을 열지 않는다. 전송 구현이나 선언형
연락처를 교정한 full recovery는 같은 exact anchor에
`confirm_edgar_client_request_shape`를 명시한 경우에만 map→submissions→companyfacts를 이어가며,
세 artifact와 재무 panel이 모두 유효해야 일반 admission을 연다. 구 HTTP/2·browser-TLS 확인
플래그는 더 이상 복구 예외로 인정하지 않는다.

## 통합 체크리스트

1. `/app/data` 전체를 영속화한다.
2. Web 자격증명은 `scripts/materialize-owner-secret-files.py`로 owner 파일을 배치하고 대상 서비스를 recreate한다.
3. `OPEN_TRADING_API_BASE_URL`를 실제 네트워크 구조에 맞춘다.
4. `TRADINGAGENTS_RESULTS_DIR`, `TRADINGAGENTS_CACHE_DIR`, `TRADINGAGENTS_MEMORY_LOG_PATH`를 명시한다.
5. Toss export 입력은 read-only 볼륨으로 분리한다.
6. `.env`, `data/secrets/`, `data/`, 개인 산출물은 Git에 올리지 않는다. `runtime_env.json`은 사용하지 않는다.
