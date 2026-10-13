# MK-4 KIS REST 봉 보충 키 풀

승계 정본: `docs/jobs/todo/multikey-rest-collection-plan-20260927.md` v3.1 D7. 캔들 프로젝트 키 계약: 분리 계획 §1 U7·§8·§10, SPLIT-P5D. 구현: Codx.

## 소유와 허용 범위

캔들 프로젝트는 `KIS_PROD_APP_1`·`KIS_PROD_SEC_1`을 기존 PROD 발급자로, `KIS_PROD_APP_2`·`KIS_PROD_SEC_2`와 `KIS_PROD_APP_3`·`KIS_PROD_SEC_3`을 추가 수집 발급자로 사용한다. 기존 번호 파일 규약에 따라 owner secret materializer가 각각 `kis-prod-app-1~3`·`kis-prod-sec-1~3`을 만들고, Config의 `MyApp/MySec`·`KISApp2/KISSec2`·`KISApp3/KISSec3`에 직접 로드한다. Compose의 `/run/secrets/api-gateway:ro` 디렉터리 마운트로 세 쌍을 전달하며 값을 환경에 복사하지 않는다.

짝 없는 #2·#3은 제외한다. 같은 앱키는 번호와 secret 값에 관계없이 먼저 등록된 소유자 하나로 합친다(PROD → #2 → #3 순서). 따라서 #3이 PROD 또는 #2와 같으면 토큰·single-flight·예약·예산을 추가하지 않는다. 고유 #3은 #2와 같은 키별 토큰·예산 규칙을 사용한다. `auth.CollectionManagers()` → `kis.newCollectionPool()`이 이 연결을 담당한다. WTS와 키를 공유하지 않으며 발급·배치는 사용자 몫이다.

풀은 `origin=ingestion`, `GET`, 다음 경로·TR·주기의 정확한 조합만 허용한다.

| 경로 | TR | 주기 |
|---|---|---|
| `/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice` | `FHKST03010100` | D/W/M/Y |
| `/uapi/domestic-stock/v1/quotations/inquire-time-dailychartprice` | `FHKST03010230` | 1분(J·NX, KH-1 2026-10-03) |
| `/uapi/overseas-price/v1/quotations/dailyprice` | `HHDFS76240000` | D/W/M (`GUBN=0/1/2`) |

채권·해외지수 보충과 수동·계좌 조회는 기존 PROD 경로를 사용한다. 주문은 PROD 한 키이며 `outcome_unknown` 뒤 다른 키로 재송신하지 않는다. 코어의 KIS execution-only origin 검사는 유지하며 코어는 #2·#3 자격증명을 받지 않는다.

SPLIT-P5D는 키 번호 배선과 소유 계약만 다루며 위 tuple 표와 `collectionTuple`·`collectionPeriod`를 변경하지 않는다. 기준 소스의 다른 P5 작업으로 생긴 tuple 문서 차이는 P5D 보고서에 이월한다.

## 토큰 발급 예약

Go와 Rust는 **앱키 원문 바이트의 SHA-256 앞 16바이트(소문자 hex 32자리)**를 같은 식별자로 쓴다. 고정 벡터: `abc` → `ba7816bf8f01cfea414140de5dae2223`. 키·secret·토큰은 예약 파일에 기록하지 않는다.

두 컨테이너의 기존 공유 RW 마운트 `data/shared/kis-token-issuance` 아래 `<지문>.lock`과 `<지문>.json`을 쓴다. 파일 잠금 inode를 유지하고 JSON만 임시 파일+fsync+rename+디렉터리 fsync로 교체한다. 형식은 `version=1`, `last_issue_ms`, `next_allowed_ms`이며 시각은 UTC epoch milliseconds다.

발급 전 nonblocking exclusive flock을 얻고 `next_allowed_ms`를 확인한다. 발급 시각과 다음 허용 시각(+60초)을 **송신 전에 영속화**한다. 응답 완료·실패·취소까지 잠금을 유지하고 다음 허용 시각을 완료 시각+60초 이상으로 연장한다. 경쟁자와 cooldown 중 요청은 오류로 끝난다. 기록 손상·스토리지 접근 실패는 발급 허가가 아니다. 재시작·키 슬롯 이동으로 예약을 초기화하지 않는다. Go의 짧은 tokenP 재시도는 제거했다.

게이트웨이 토큰 파일도 `api-gateway-<지문>.json`(0600)이다. 이전 mode 파일은 일치하는 유효 토큰만 이전하며, core의 기존 파일은 예약 참여 범위를 유지하기 위해 그대로 둔다. core는 기존 FNV 지문을 옛 캐시를 읽을 때만 허용하고 새 기록과 공유 예약에는 SHA-256을 쓴다. 최초 배포에서는 두 발급 경로가 이 버전으로 전환되어야 공통 예약 계약이 성립한다. 구 버전과 동시 운영하거나 예약 파일을 삭제하면 보장이 성립하지 않는다.

## 수집 예산과 물리 송신

`KIS_COLLECTION_RPS` 기본값 10, `KIS_PROD_COLLECTION_PERCENT` 기본값 50이다. 두 환경 설정은 선택 operator 입력이며 Compose에서 게이트웨이에 전달한다. 기본 수집 간격은 PROD 200ms, 추가 키 100ms 이상이다. 짧은 실측의 무초과율을 장시간 안정성으로 간주하지 않는다. 통합 뒤 실측으로 운용률을 확인한다.

예산은 TR별이 아닌 고유 키별이다. 가장 이른 가용 키를 선택하고 동률이면 PROD를 먼저 선택한다. 선택한 키는 토큰 준비부터 응답까지 점유한다. 응답/취소 뒤 다음 간격을 잡는 보수적 방식이므로 실제 처리량은 응답 지연에 따라 낮아진다. 토큰 준비가 늦어져도 적립된 permit이 한꺼번에 나가지 않는다.

한 업무 요청의 물리 시도는 1회다. redirect·재사용 연결의 암묵 GET 재송신을 막고, EGW00201·EGW00123·transport 오류에서 키를 바꿔 재송신하지 않는다. window hook은 토큰 준비와 예산 대기 뒤 실제 송신 직전에 실행한다. KH-1(2026-10-03)부터 국내 D/W/M/Y 고정 창(D 30·W 400·M 1200·Y 4000일) 거부 대신 **코어가 지정한 페이지 창**을 받고, 「물리 시도 1회」는 **페이지당 송신 1회·숨은 재송신 없음**으로 읽는다(좌표·실행별 물리 호출 상한과 재기동 뒤 잔여 예산은 코어 저널). CAL-0c 오래된 target 범위, 미국 Y·분봉 거부는 유지한다.

## MK-4b 활성화 전 수리

풀에서도 기존 PROD와 같은 `EGW00123` 판정으로 실제 송신 키의 메모리 사용자 별칭·디스크 캐시를 폐기하고 세대를 올린다. 늦게 도착한 구 세대 오류는 새 세대를 폐기하지 않는다. 업무 응답은 재송신 없이 그대로 실패로 반환하며, **다음 적격 요청의 토큰 준비**에서 single-flight로 한 번 재발급한다. 재발급은 기존 공유 예약의 60초 간격을 지킨다.

선택 시 fresh 토큰이 없는 키의 발급 중·공유 예약 잠금·쿨다운을 확인해 제외한다. fresh 토큰이 있으면 예약 쿨다운 중에도 기존처럼 사용할 수 있다(만료 10분 전 토큰 폴백을 추가하지 않는다). 다른 적격 키를 기존 예산으로 선택하며, 전부 불가하면 기존 tokenP 오류로 끝난다. 점유 중 키는 기존 취소 가능한 대기를 유지한다.

관측 식별자는 PROD `kis:prod`, 고유 추가 키 #2 `kis:collection:2`, #3 `kis:collection:3`이다. tokenP·업무 성공/실패가 동일 소유자 라벨로 기록되며 상태 API가 추가 행을 제공한다. 상태 화면은 기존 동적 행으로 표시하고 #2·#3 수동 검증은 기존 허용 목록 밖이라 비활성이다. 기존 REST 메트릭의 `mode="prod"`는 운영 모드 집계로 보존하며, `open_trading_api_kis_credential_results_total`에 `logical_credential`, `operation_class`, `result_class`를 제공한다. 과거 PROD로 기록된 결과는 소급 재분류하지 않는다.

## 통합 인계

번호 env 이름·materializer·Config allowlist·Compose owner 마운트를 함께 유지한다. `.env` 내용이나 운영 키를 읽지 않고 합성 입력으로 전달 계약을 검사한다. 이 작업은 운영 materializer 실행·키 배치·배포를 수행하지 않는다. 실제 키 발급·배치와 최종 통합 검사는 총괄이 회수한다.

LS는 `LS_PROD_APP_1~3`·`LS_PROD_SEC_1~3`을 materializer가 `ls-prod-app-1~3`·`ls-prod-sec-1~3`으로 만들고 coordinator 전용 디렉터리에 전달한다. `loadCollectionCredentialFiles()` → `newEgressTransport()` → `newCredentialPool()`이 모든 번호를 기존 REST 슬롯으로 연결한다. 짝 없는 키는 제외하고 같은 앱키는 합친다. 기존 `ws_keys.go`의 1~3 슬롯과 `key_pool.go`의 수집 허용 TR·키별 상태·예산 계약을 유지한다. 토스·키움 키는 캔들 프로젝트 env 계약과 materializer에 없다.
