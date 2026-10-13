# Generated Code Policy

이 저장소에는 수기 수정 대상과 코드 생성 산출물이 섞여 있다. 리팩토링 시 이 경계를 먼저 지키는 것이 안전하다.

## 직접 수정 금지 경로

- `apps/open-trading-api/api-gateway-go/handlers/generated_*.go`
- `apps/open-trading-api/*/frontend/src/lib/api/generated/*.ts`
- `apps/open-trading-api/*/frontend/src/generated/frontend-shared/**`

위 파일은 수기 수정 대신 codegen 입력과 생성 스크립트를 수정한다.

## 수정 원칙

1. 생성 결과가 잘못됐으면 입력 스펙 또는 생성기를 먼저 찾는다.
2. 생성 파일에 기능을 덧붙여야 하면 wrapper/helper/service 계층을 바깥에 만든다.
3. 생성 파일 옆에 얇은 어댑터를 두고, 앱 로직은 어댑터 밖으로 밀어낸다.

## 주요 생성 진입점

- 전체 재생성·드리프트 판정: `scripts/check-generated-drift.py`
  (`make -C apps/open-trading-api check-generated-drift`도 같은 스크립트 호출)
- TR registry: `apps/open-trading-api/tools/build_tr_registry.py --pretty`
- TypeScript SDK (두 프런트 각각 base·index와 Quote 7개만 생성, 주문·계좌 출력 없음): `apps/open-trading-api/tools/codegen/gen_ts_sdk.py`
- Go generated handlers (Quote 7개만 생성, 주문·계좌 직접 생성 거부): `apps/open-trading-api/tools/codegen/`
- 캔들 저장소는 Rust WS metadata를 생성하지 않는다. WS 계약·registry 원본은 보존한다.
- Frontend shared mirror: `apps/open-trading-api/scripts/sync-frontend-shared.mjs`

전체 판정은 59개 파일을 경로별로 명시한 허용목록에 한해서만
`git diff --exit-code -- <paths>`를 실행한다. 현재 파일 glob으로 기대 목록을 만들거나
디렉터리 전체를 diff 범위로 승인하지 않는다. 삭제 유지 중인
`apps/open-trading-api/docs/openapi.yaml`은 되살리지 않고
`.pytest_cache/phase2-openapi.yaml`과 별도 임시 출력의 바이트를 비교한다.

체크인 계약 JSON은 이 게이트에서 파일 존재와 구조를 확인한다. 언어별 시간표 및
시장 이벤트 값의 바인딩은 각 계약 소비자의 기존 테스트(Track 4·P1 Track B 포함)가 소유한다.

## 리뷰 체크리스트

- 생성 파일에 직접 수정이 들어가 있지 않은가
- wrapper만 수정해도 해결되는 변경을 생성 파일에 넣지 않았는가
- CHANGELOG와 관련 문서가 실제 수정 지점을 가리키는가

## N16 intraday evidence 번들

`contracts/intraday-evidence-bundle.inputs.json`의 명시 입력16개와 출력6개만 `tools/codegen/gen_intraday_evidence_bundle.py`로 생성한다. schema/US contract는 원문 bytes를 복사하고 policy는 판정 소스의 content binding이다. 수기 generated 수정은 금지하며 `--check`가 누락·내용차이·예상 외 번들을 검사한다. Rust/Go 런타임과 frontend build context에 같은 schema를 공급한다.
