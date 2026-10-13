# context-service 소스트리 데이터 이관 manifest (2026-09-01)

> 기준 HEAD: `99782ab126f54dec5a84f34580513c98394195e1`
> 원본: `apps/context-service/data/context-service`
> 운영 원장: `data/context-service` (Compose bind mount, 이관 중 무수정)
> 상태: Track 7 이관 완료 — 원본 17파일 SHA-256·백업·live-wins 처분 고정

## 판정

소스트리의 17파일은 운영 Compose가 쓰는 원장이 아니라 과거 로컬/호스트 실행 잔재다.
운영 파일과 이름이 같더라도 소스트리 값을 운영 원장으로 복사하거나 덮어쓰지 않는다.
`./data/<그룹>` 볼륨 재배치도 이 작업의 목표가 아니므로 기각한다.

## 원본 manifest

| 상대 경로 | Git 상태 | bytes | 소스트리 SHA-256 |
| --- | --- | ---: | --- |
| `bundles/kr/005930/2026-05-23/bundle.json` | tracked | 147314 | `3bf7f9030329ffd2c377e7950b7ac94ab74e7d6376edfebf906c9ea932ff63da` |
| `bundles/kr/005930/latest.json` | tracked | 147314 | `3bf7f9030329ffd2c377e7950b7ac94ab74e7d6376edfebf906c9ea932ff63da` |
| `diagnostics/bundle-build-history.jsonl` | tracked, 사용자 dirty | 50475 | `9889febcecf1367c19d25f06e2cebcfa70f5e57a9a61691e4ac6e1bdbcc44fc8` |
| `diagnostics/sec-outbound-audit.jsonl` | ignored | 4407 | `52a5dc5f196842fd5fc806e6544f69301e9b63ecda4d6820f0cbbe446e5cae9d` |
| `diagnostics/sec-outbound-state.json` | ignored | 256 | `8221ff314cd9fe13386e34a52fc39488a9bdf3e40ed4479e51a9d8d66e7d524e` |
| `diagnostics/sec-outbound-test-reconciliation-20260826.json` | ignored | 857 | `487a57e4324d80d7db7cdec5c13a3e30ee380970755e82a858b674ec11733ce4` |
| `normalized/kr/005930/latest.json` | tracked | 111208 | `3c5b6cbe3c574bbba08d96969aa6f824a6e2386d9ee0709ec8a82076f3347d3a` |
| `nps/briefings/20260727-KRX.json` | tracked | 526 | `55bce1dea03637a071ae104d93b99f3d0eeb09eae1a315718063bafe7082b349` |
| `nps/briefings/20260727-NXT.json` | tracked | 526 | `faaf76c8e7d1e7868216420367996e07e05c9f6f1cbc354d95968178ec1c3e3e` |
| `nps/briefings/20260728-KRX.json` | tracked | 526 | `8d7618c4dffa89c83524d7ae1abf752b090e279f12bb46b8dcbe00de5e32bbd9` |
| `nps/briefings/20260728-NXT.json` | tracked | 526 | `b3943bd67a092fad299bda1124f6a2ad7cb7c563d18e9acccfbd549bcab44ca4` |
| `nps/briefings/latest.json` | tracked | 526 | `b3943bd67a092fad299bda1124f6a2ad7cb7c563d18e9acccfbd549bcab44ca4` |
| `nps/holdings-latest.json` | tracked, 사용자 dirty | 730 | `91b2523d6e3cf74d12fae7c745be0e3daf7444574986934885b3df233530dc3e` |
| `nps/state.json` | tracked | 295 | `8a86aa6c1fd7bab9135f70ae1405e95169bb5360a45e6de91fb9b55452b96b6f` |
| `raw/kr/005930/latest.json` | tracked | 28077 | `676e54110fa7b5f7af54db69405e1a5e2cd3fc1294d8ddcfddddc5e7296dd158` |
| `raw/kr/005930/raw_20260727T142622Z.json` | tracked | 4013 | `9264502339c6897d5ba8e00a1ed2ae7f7733067a5800be770dd32fa2206a9148` |
| `raw/kr/005930/raw_20260728T141400Z.json` | tracked | 28077 | `676e54110fa7b5f7af54db69405e1a5e2cd3fc1294d8ddcfddddc5e7296dd158` |

집계: 17파일 = tracked 14(사용자 dirty 2 포함) + ignored 3.

## 보존·대조·제거 기록

### 2단계 — source-only 보존 위치

운영 원장에 동명 파일이 없는 아래 3파일은 Git 제외 오프라인 경로
`docs/jobs/todo/track7-context-source-backup-20260901/source-only/`에 상대 경로를
그대로 보존한다.

- `diagnostics/sec-outbound-test-reconciliation-20260826.json`
- `raw/kr/005930/raw_20260727T142622Z.json`
- `raw/kr/005930/raw_20260728T141400Z.json`

운영 원장에 복사하는 방식은 live-wins 계약을 흐리고 과거 잔재를 현행 증거로 오인하게
하므로 기각했다. 백업은 `docs/jobs/todo/**`라 Git 추적·배포 이미지에 들어가지 않는다.

복사 뒤 SHA-256을 다시 계산해 세 파일 모두 위 manifest 값과 일치했다.

### 3단계 — 시작 dirty 별도 보존

시작 시점부터 사용자가 수정한 두 파일은 다른 잔재와 섞지 않고
`docs/jobs/todo/track7-context-source-backup-20260901/user-dirty/`에 상대 경로를
그대로 보존했다.

| 상대 경로 | 백업 SHA-256 |
| --- | --- |
| `diagnostics/bundle-build-history.jsonl` | `9889febcecf1367c19d25f06e2cebcfa70f5e57a9a61691e4ac6e1bdbcc44fc8` |
| `nps/holdings-latest.json` | `91b2523d6e3cf74d12fae7c745be0e3daf7444574986934885b3df233530dc3e` |

두 백업 해시는 이관 직전 소스트리 해시와 일치한다. 운영 원장 동명 파일 해시 대조와
최종 처분은 후속 단계가 완료되는 즉시 기록한다.

### 4단계 — 운영 원장 무덮어쓰기 대조

운영 원장에 동명 파일이 있는 14건은 모두 소스트리와 SHA-256이 달랐다. 따라서 14건
전부 운영 원장을 승자로 판정했고 소스트리 내용을 운영 원장에 쓰지 않았다.

| 상대 경로 | 운영 원장 SHA-256 | 판정 |
| --- | --- | --- |
| `bundles/kr/005930/2026-05-23/bundle.json` | `647fd98df07021e39ea0e52b9af18d4094a87b68cf1747ba75a3d548cd9f7d49` | live 승자 |
| `bundles/kr/005930/latest.json` | `647fd98df07021e39ea0e52b9af18d4094a87b68cf1747ba75a3d548cd9f7d49` | live 승자 |
| `diagnostics/bundle-build-history.jsonl` | `d4af7a5d9e6be51133409121fd3db3d6a51bea0c2977c2ad97a64414a97dbe73` | live 승자 |
| `diagnostics/sec-outbound-audit.jsonl` | `8e17a956d2466fec720c1e47043c292ecf442707352f5452fabd62ea8f59d14e` | live 승자 |
| `diagnostics/sec-outbound-state.json` | `1492941465c9cbb4adae00c40970f516dd0f00ad99961c3cf5a2f44e957de382` | live 승자 |
| `normalized/kr/005930/latest.json` | `eac5503b53744315f5d7f16ce17c4f901e65ce7c14f6c3dd15be222f5963bc3e` | live 승자 |
| `nps/briefings/20260727-KRX.json` | `235a2fd1f50bb277d2edc246f0b1d30915f523d312409678e0ceeff7efb30cf2` | live 승자 |
| `nps/briefings/20260727-NXT.json` | `219c75f0cd5093bde97fd4d75ee264dab6ac58253751de8b638fd89b372a912d` | live 승자 |
| `nps/briefings/20260728-KRX.json` | `53cd781358aef5f1964e5910a87db541d26d70abdf206fb64210d3461cb4bb96` | live 승자 |
| `nps/briefings/20260728-NXT.json` | `3bf7ba3170f2d1b741f1b5d09723bdb54f7d86797c6e76302ab80aa8cda44856` | live 승자 |
| `nps/briefings/latest.json` | `7c0fbb1e5ece6f1d83ba418e37cba0bda01c5c0ae638c1bcaa1c7ed1304a98d4` | live 승자 |
| `nps/holdings-latest.json` | `bdb133d8eb088a4e5efc1c5fb53cb3802414ff1bd150afc1b1ccc356a4d1162c` | live 승자 |
| `nps/state.json` | `6d058899d43c1e6ee2626743d3b65dfb57c69c1374762745dc515b49ee39405a` | live 승자 |
| `raw/kr/005930/latest.json` | `4ea7465188832bd81f3f4b8a6db5155edfb0ad7ffae3c845f5318013adccc8dd` | live 승자 |

집계: live 동일 0, live 상이 14, source-only 3. source-only는 2단계 오프라인
백업만 보존하며 live에 합치지 않는다.

### 5단계 — scoped 제거와 재생성 차단

ignored 3파일은 제거 전에
`docs/jobs/todo/track7-context-source-backup-20260901/ignored/`에 상대 경로 그대로
복사했고, 아래 SHA-256이 원본 manifest와 일치했다.

| 상대 경로 | ignored 백업 SHA-256 |
| --- | --- |
| `diagnostics/sec-outbound-audit.jsonl` | `52a5dc5f196842fd5fc806e6544f69301e9b63ecda4d6820f0cbbe446e5cae9d` |
| `diagnostics/sec-outbound-state.json` | `8221ff314cd9fe13386e34a52fc39488a9bdf3e40ed4479e51a9d8d66e7d524e` |
| `diagnostics/sec-outbound-test-reconciliation-20260826.json` | `487a57e4324d80d7db7cdec5c13a3e30ee380970755e82a858b674ec11733ce4` |

그 뒤에만 tracked 14파일을 경로 한정 `git rm`으로 제거하고 ignored 3파일을 명시
경로로 제거했다. `.gitignore`는 개별 SEC 파일 3개 대신
`apps/context-service/data/context-service/` 전체를 제외해 같은 소스트리 런타임 루트가
다시 생기는 것을 차단한다. 제거 직후
`find apps/context-service/data/context-service -type f`는 0건이다.

### 6단계 — 재발 경로 수리

`apps/context-service/service/config.py`에서 `Path.cwd()`와 상대
`./data/context-service` 후보를 제거했다. 우선순위는 명시
`CONTEXT_SERVICE_DATA_ROOT` → 모듈 위치에서 확인한 저장소 최상위
`data/context-service` → 컨테이너 고정 `/app/data/context-service`다. 소스 checkout이
아닌 환경에서 임의 cwd 아래를 런타임 원장으로 만드는 fallback은 두지 않는다.

모듈 헤더에 소스트리 fallback 기각 사유를 남겼고 architecture 계약은 cwd·상대 후보 부재,
저장소 최상위 탐색, 전체 legacy root ignore를 단언한다. 관련 architecture/config 테스트는
27건 통과했다.

## 완료 확인

- `find apps/context-service/data/context-service -type f`: 0건
- source-only 3, 사용자 dirty 2, ignored 3의 오프라인 백업 SHA-256: 원본 manifest와 일치
- 운영 원장 동명 14파일: 소스트리와 전부 상이, live 승자·덮어쓰기 0건
- Compose resolved semantic diff: services/secrets 0건
- 서비스 계약: 기본 15+cli 1, source-build 13서비스/12이미지, healthcheck 14개 유지
- `pytest tests/architecture/compose_contracts.py`: 7 passed
- `scripts/deploy-compose.sh --check`: 통과
- `scripts/validate-all.sh --baseline`: exit 0
