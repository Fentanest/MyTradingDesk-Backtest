# 공개 저장소 설치·갱신 안내

공개 저장소를 클론한 사람이 스택을 설치·갱신할 때 필요한 절차만 모은 문서입니다. 전체 설치 순서는 루트 [README](../README.md)를 따르세요. 이 저장소는 주문 실행 없이 캔들 수집·백테스트만 합니다.

## 받는 방법

공개 Git 저장소를 **클론**하고 갱신은 `git pull` 로 합니다. 압축 파일만 풀어서는 아래 `--verify`(이미지·컨테이너 revision 과 저장소 HEAD 대조)가 성립하지 않습니다. 서비스 이미지는 Docker Hub(`fentanest/mytradingdesk-backtest-*`)에서 받으므로 일반 설치에는 소스 빌드가 필요 없습니다.

## 첫 설치 순서

README 「설치」의 1~5단계를 그대로 따릅니다(`.env` 작성 → `bash scripts/init-dev-env.sh` → `docker compose pull`·`up -d` → 접속). `init-dev-env.sh` 는 이름과 달리 일반 설치의 첫 단계입니다(`data/` 디렉터리·내부 인증 시크릿·서비스별 키 파일 생성, 값은 출력하지 않고 기존 값은 보존).

첫 실행 전제(LEAN 이미지 `LEAN_ENGINE_IMAGE`, 수집 규모, 시장 달력, 디스크)는 README 「첫 실행 전제」를 따릅니다. 이 문서에서 다시 정의하지 않습니다.

## 순서 보장 기동·소스 빌드(선택)

README 의 `docker compose up -d` 는 가장 단순한 경로입니다. coordinator 를 먼저 교체하고 준비 확인 뒤 나머지를 교체하는 순서 보장이 필요하거나 소스에서 직접 빌드하려면 저장소 루트에서 아래를 씁니다. 각 명령의 종료 코드를 확인하세요.

```bash
bash scripts/deploy-compose.sh --check       # 계약·Compose 해석 확인
bash scripts/deploy-compose.sh --build-only  # 이미지 빌드만(기동 없음). exit 0 을 확인한 뒤 다음으로
bash scripts/deploy-compose.sh               # 빌드 + coordinator 준비 확인 후 순서대로 기동
bash scripts/deploy-compose.sh --verify      # 이미지·실행 컨테이너 revision 이 저장소 HEAD 와 같은지 확인
```

- 이 스크립트는 클론한 저장소의 Git HEAD 로 이미지를 빌드하고 OCI revision 라벨이 HEAD 와 같은지 검사합니다. 그래서 Git 클론이어야 하며, 빌드 입력을 커밋하지 않고 고치면 거부됩니다.
- 이 순서를 `docker compose up -d --no-deps` 로 손수 대체하지 마세요.
- `.env` 를 고친 뒤에는 `bash scripts/init-dev-env.sh` 를 다시 실행하고, 조회 키가 바뀌었으면 README 「키를 바꾼 뒤」대로 `docker compose up -d --no-deps --force-recreate ls-coordinator api-gateway` 로 두 서비스를 재생성한 뒤 healthy 를 확인하세요(일반 `up -d` 는 재생성을 보장하지 않습니다).

## 갱신

1. 먼저 `data/` 를 백업합니다(README 「백업·복원」). 진행 중인 수집이 끝났는지 확인하세요.
2. `git pull` 로 새 소스를 받습니다. `.env`·`data/` 는 추적 대상이 아니므로 그대로 남습니다.
3. `.env.example` 에 새 항목이 생겼으면 `.env` 에 반영하고 `bash scripts/init-dev-env.sh` 를 다시 실행합니다. 조회 키를 바꿨다면 README 「키를 바꾼 뒤」의 재생성 명령(`docker compose up -d --no-deps --force-recreate ls-coordinator api-gateway`)까지 실행합니다.
4. `docker compose pull` → `docker compose up -d`(또는 위 `deploy-compose.sh`).
5. 저장 포맷·달력 판본이 바뀐 릴리스는 재기동 직후 국장 달력 재결속이 필요할 수 있습니다. 롤백은 이전 이미지 태그와 백업한 `data/` 를 함께 되돌릴 때만 지원하며, 새 형식 데이터를 옛 이미지에 두지 마세요.

core-engine 은 기동 때 원장 복구에 오래(데이터가 많으면 수십 분) 걸릴 수 있습니다. unhealthy 로 보인다고 재시작을 반복하지 말고 로그의 복구 진행을 확인하세요.

## 시장 달력

국장·NXT 거래일 판정에는 `data/shared/market-calendar` 의 달력 증거가 필요합니다. 정본은 README 「빈 설치의 공식 달력 준비」입니다. **현재 한계**: 공식 달력 발행에는 2026-01-01 이전의 검증된 동결 이력(`frozen-history.json`)이 필요하고, 그 이력 사본이 없는 새 설치는 공식 달력 부트스트랩을 지원하지 않습니다(공개 번들 내려받기 `python3 scripts/market_calendar_import.py fetch --store ./data/shared/market-calendar/import` 는 가능하지만 동결 이력·공식 원장을 만들지 않음). 이 상태에서는 국장 저장이 거부되며, 이를 푸는 설계는 후속 결정 대기입니다. 이 문서는 README 보다 넓게 해석하지 않습니다.

## 첫 로그인

운영자 인증·로그인 절차는 [시스템 현황 운영자 안내](open-trading-api/system-status-operator-runbook.md)를 따르세요. 실패해도 인증을 끄는 방식으로 우회하지 마세요.
