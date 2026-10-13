# 자격증명 보관 판정 — 2026-09-03

## 판정

현 단일 호스트 개인 데스크는 환경 설정과 owner별 read-only secret-file 체계를 유지·강화한다.
`tradingagents-web`, `tradingagents-cli`, `context-service`, `api-gateway`는 더 이상 루트 `.env` 전체를 받지 않는다. 각 서비스는
정확한 filename allowlist만 startup 시 읽고 symlink, 비정규 파일, 과도한 권한, 필수 파일
누락을 fail-closed한다. 자격증명 값은 프로세스 환경으로 Compose 주입하지 않으므로 원래
credential key 이름도 `/proc/*/environ`에 나타나지 않는다.

TradingAgents 일반 실행 DTO의 provider/OpenDART/KRX/BOK 키와 `persist_env`는 제거됐다.
추가 필드는 Pydantic `extra="forbid"`로 422이며 Web과 CLI 모두 `runtime_env.json`을 읽거나
쓰지 않는다. CLI에서 대화형으로 넣은 provider 키는 현재 프로세스 메모리에만 남는다.
기존 평문 저장을 권한만 강화해 계속 쓰는 안은 요청이 장기 비밀을 생성할 수 있어 기각했다.

Gateway의 run/cancel/requeue/watch-job mutation은 기존 operator bearer로 보호한다. 별도
TradingAgents 토큰을 만들거나 브라우저 저장소에 토큰을 남기는 안은 기각했다. 보드 입력은
React 컴포넌트 메모리에만 존재한다.

## 배치와 회전

- 이관: `python3 scripts/materialize-owner-secret-files.py`는 루트 `.env`의 allowlisted 값만
  `data/secrets/{tradingagents-web,tradingagents-cli,api-gateway}/`와 operator token에서 분리된
  `data/secrets/context-service/credentials/`에 0600으로 원자 배치하며 값을 출력하지 않는다.
- 적용: secret-file은 startup-only다. 파일 교체 후 대상 서비스 recreate가 필요하다.
- 후속 credential manager의 순서는 `stage → 제공자별 read-only 검증 → atomic promote →
  대상 consumer 명시 reload`로 고정한다. 각 단계는 actor, credential id, version/fingerprint,
  시각, 검증 result class, reload 대상/결과, rollback 결과를 값 없이 감사한다.
- operator token과 portfolio HMAC key는 credential manager UI 대상에서 영구 제외한다.

## 전면 UI 관리가 우세해지는 조건

다중 호스트 또는 HA, 고빈도 회전, 비기술 운영자가 직접 교체해야 하는 환경, 중앙 RBAC가
필요한 환경에서는 KMS/Vault 같은 외부 비밀 저장소를 전제로 한 전면 UI 관리가 파일 운영보다
우세하다. 현 단일 호스트 개인 데스크는 이 조건에 해당하지 않으며, 7 consumer의 reload,
버전, rollback, 동시 회전을 아직 한 트랜잭션으로 보장하지 못하므로 쓰기 전용 UI는 구현하지
않는다.
