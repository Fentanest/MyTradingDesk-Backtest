# 캔들 수집·저장 데이터 운영자 런북

브라우저 진입점은 기본 `http://localhost:8081/backtest/collection-targets`와 `/backtest/markets/candle-store`다. 옛 `/trading/system/status` 화면·Redis batch 계측·실시간 키 현황은 이 저장소에서 제공하지 않는다. `/api/system/status`는 Gateway의 진단 API로 남지만 현재 nginx 브라우저 API 허용목록에는 없다. 승인된 호스트 도구는 loopback `3097`에서 조회한다. 운영 변경은 별도 승인된 배포·정비 범위에서만 실행한다.

## 운영자 토큰

- 호스트 파일: `data/secrets/api-gateway/operator-token`
- 컨테이너 파일: `/run/secrets/api-gateway/operator-token`
- 환경 변수: `OPERATOR_TOKEN_FILE=/run/secrets/api-gateway/operator-token`
- 권한: 부모 디렉터리 `0750`, 파일 `0640`
- 최초 생성: `scripts/provision-runtime-secrets.sh`를 실행한다. 스크립트와 애플리케이션은 값을 출력하지 않는다.

토큰 파일은 선택 사항이다. 파일이 없어도 API Gateway와 `/health/ready`는 기동하며, `/api/system/ops/*`와 수집 대상·삭제·복원 등 보호 변경은 `503`으로 fail-closed된다.

Gateway는 토큰을 시작할 때 한 번만 읽는다. 회전할 때는 새 값을 임시 파일에 `0640`으로 만들고 원자 교체한 뒤 `api-gateway`를 recreate/restart해야 한다. 파일만 바꾸면 실행 중 프로세스의 인증 값은 바뀌지 않는다.

브라우저에서는 수집 대상 화면의 운영자 토큰 입력란에 운영자가 직접 넣는다. 값은 현재 React mount의 메모리에만 있고 local storage, session storage, URL, 서버 로그, 감사 원장에 저장하지 않는다. 화면을 새로 고치거나 떠나면 다시 입력한다.

## 보호 실행 순서

수집 대상 화면은 사용자의 변경 조작에 대해 아래 challenge와 mutation을 차례로 보낸다. 옛 시스템 현황 백필 제어 화면은 제공하지 않는다.

1. 작업 종류, 정확히 하나의 scope(`all`, `asset`, `symbol`, `request_id`), 멱등키를 정한다.
2. `POST /api/system/ops/challenges`로 challenge를 발급한다. challenge는 고정 principal `operator`와 operation class, scope, 멱등키에 결합되며 TTL은 60초이고 한 번만 쓸 수 있다.
3. 같은 결합값과 challenge ID로 mutation을 호출한다.
4. Gateway는 principal×operation class rate bucket을 검사하고, 실행 전에 intent를 `fsync`한다. intent 저장 실패 시 upstream을 호출하지 않고 `503`을 반환한다.
5. Gateway는 작업 종류에 맞는 코어/소유자 내부 API만 호출하고 결과도 `fsync`한다. 멱등 replay는 upstream을 다시 호출하지 않는다.

mutation 한도는 operation class별 분당 6회, 자격증명 수동 검증은 분당 10회다. 초과 응답은 HTTP `429`, `Retry-After` 헤더와 `retry_after` 본문 필드를 함께 준다.

감사 원장은 `data/api-gateway/audit/operator-ledger-YYYYMM.jsonl`이다. 파일은 `0640`, 디렉터리는 `0750`이며 symlink를 거부한다. 원장에는 정해진 10개 sanitized 필드만 있고 원문 scope 중 요청 ID는 digest 처리된다. URL, query, request body, raw error, bearer, `X-User-Id`는 기록하지 않는다.

## 수집 대상 변경

국장·미장 탭에서 전체/목록과 검색·추가·빼기를 사용한다. 첫 이행은 두 시장 모두 전체다. 국장 전체는 현재 마스터, 미장 전체는 매니페스트 전 종목의 D/W/M/Y·분봉이다. NXT는 국장 대상과 로스터의 교집합이다. 수집 대상 파일이 equity 구성원의 유일 입력이며 WTS 관심종목이나 env로 종목을 정하지 않는다.

추가하면 새 적재 요청을 만들고 대기·진행·완료·실패·미확인 상태를 다시 조회한다. 빼기는 새 수집만 멈추고 데이터는 유지한다. 재추가는 새 요청으로 재개한다. 목록→전체는 새로 포함된 종목의 완료 키만 해제하고 기존 백필 캠페인을 즉시 시작한다. 직전에도 대상이던 종목은 그대로다. 진행 계획은 동결하고 실행 직전 제외된 레그를 `target_removed`로 정산하므로 분모가 줄지 않는다.

미장 전체는 코어가 자가 시작·재개한다. 별도 수동 POST·minute_days·keepalive는 필요 없다. 정기 갱신·딥닝은 Compose 기본 켬이며 KST 04:00~09:00 창 제한은 폐기됐다. 기본 정기 갱신 ET 16:00(KST 05:00 EDT / 06:00 EST)이 시작되면 시드·딥닝 백필은 다음 레그에서 양보한다. 초기 시드 약 15일·일일 전체 갱신 약 9시간은 예상 규모이며 완료 보장이 아니다.

국장 투자자 수급은 전 종목 별도 수집으로 유지한다. 지수·채권·파생·투자자 수급은 수집 대상·휴지통 메뉴가 제어하지 않는다. 공개 equity 등재 폼은 제거됐고 결손 승격·좌표 재시도도 비대상·휴지통 판정을 우회하지 못한다.

## 저장 데이터·삭제 이력

저장 표에서 시장·종목·봉·기간·크기·수집 여부를 확인하고 체크박스로 선택 삭제한다. 명시 삭제는 수집 대상 여부나 전체/목록 모드와 무관하게 막지 않으며, 수집 대상 설정은 유지한다.

명시 삭제는 요청 즉시 retirement 영구 삭제 정산을 수행하고 완료 뒤 `deleted`를 반환한다. 삭제한 데이터는 복원할 수 없다. 「삭제 이력」은 삭제 기록을 보여 주며, 과거 7일 유예 시절에 남은 기존 `trashed` 이력만 기존 만료 기한 안에서 수동 복원할 수 있다(수동 복원 자체는 수집 대상 추가가 아니다). 만료 뒤 또는 `deleting` 정산 진행 중에는 수동 복원을 거부한다. 대상 재추가·목록→전체 전환은 기존 `trashed` 이력을 사유와 함께 자동 복원한다. 이 자동 복원은 만료/삭제 완료 표식을 해제해 새 적재를 허용할 수 있지만 영구 삭제된 원본을 복구하지는 않으며, 진행 중 `deleting`은 중단하지 않는다. 새 정상 저장 행은 과거 삭제 이력 때문에 숨기지 않는다.

writer/inflight·정비 잠금과 해당 종목을 포함하는 미장 동결 계획이 영구 삭제 정산을 기다리게 할 수 있다(자동 수집 정지 파일은 막지 않는다). 대기 중인 `deleting` 기록은 데이터가 다시 공개된다는 뜻이 아니다. 긴 시드가 끝날 때까지 대기할 수 있다. U30 retirement의 정본 삭제·게시·원장 dates/완료 키/checkpoint/WAL 정산과 정본 밖 백업 보존은 [저장 계약](runtime-architecture-and-storage.md)을 따른다. 백업 번들 폐기는 이 메뉴의 범위 밖이다.

저장 데이터 조회는 서버 집계 캐시를 사용한다. 캐시가 빈 복제본에서 22.8초 실측이 있었고 Gateway 제한은 30초다. 화면은 진행 Promise를 공유하며 로딩 동안 갱신·페이지 조작을 잠근다. 자동 데이터 폴링은 하지 않는다. 지연을 빈 데이터로 판정하지 않는다.

## 공개 API와 부분 처리

아래 경로는 Gateway 기준이고 시장은 `kr|us`다. 변경 5경로는 운영자 Bearer·범위 결합 challenge·멱등 키를 요구한다. GET은 변경 인증 없이 읽기 전용이다. 토큰 입력은 수집 대상 화면에서도 React 메모리에만 보관한다.

| 요청 | 의미 |
| --- | --- |
| `GET /api/collection-targets/{market}` | 모드·목록·판 |
| `GET …/progress` | 종목별 적재 진행 |
| `PUT …/mode` | 전체/목록 전환 |
| `POST …/symbols` | 종목 추가 |
| `DELETE …/symbols/{code}` | 수집에서 빼기 |
| `GET …/data` | 저장 표: coordinates/timeframe/bytes/range·collection_target·delete_allowed/delete_reason |
| `GET …/trash` | 삭제 이력(과거 휴지통 기록 포함): Record·status·remaining_seconds |
| `POST …/trash` | 선택 종목 즉시 영구 삭제 정산 |
| `POST …/trash/restore` | 과거 `trashed` 이력 복원(기한 안) |

일반 4xx·5xx는 공통 error envelope이고 내부 사유는 details로 보존한다. 부분 처리 `207`은 성공 응답으로 본문을 감싸지 않는다. 성공한 `items`/`restored`·`failed`·`pending`을 나누어 표시하며 **pending만 새 범위·새 멱등 키**로 다시 요청한다. 207은 운영자 원장에 성공 기록되므로 같은 키를 재전송해 나머지가 실행된다고 가정하지 않는다. 이미 처리된 종목과 결과 미확인 종목을 임의로 다시 보내지 않는다.

상태 사유는 `target_removed`=수집에서 제외, `not_collection_target`=수집 대상 아님, `not_collected`=수집하지 않는 데이터로 표시한다. 데이터가 없는 이유와 통신 실패를 구분한다.

## 상태 진단과 자격증명

호스트 진단용 운영자 자격증명 수동 검증은 `kis`·`ls` 두 ID의 고정 읽기 요청만 허용한다. 삭제된 Toss·Finnhub·context/TradingAgents 검증 표면은 제공하지 않는다. 브라우저 nginx는 이 수동 검증 경로를 공개하지 않는다.

`GET /api/system/status`는 core-engine·lean-backtester·ls-coordinator의 명시 health를 병렬 probe하고 5초 캐시한다. `/health/ready`·`/api/health`의 하드 의존도 같은 3개다. 수집 inventory와 관측 summary, Gateway KIS·coordinator LS 자격증명 상태를 조합하고 내부 URL·원문 오류·비밀값을 반환하지 않는다. Docker socket discovery와 WTS 서비스 필수 판정은 없다.

NXT freshness는 기대 최신 거래일과 archive 최신 거래일을 비교한다. 등록 종목 수·1행 이상 시계열·목표 완료를 구별한다. 누적 완료 수만으로 현재 진행 중이라고 보고하지 않고 최신 수집 시각·레그 진행·실제 프로세스를 확인한다.

LS 자격증명 파일이 없으면 미장 갱신·재시도·백필·딥닝은 공급자 호출과 진행 소모 없이 대기/종료 사유 `no_ls_credentials`를 남긴다. 코어 liveness는 유지된다. 정기 pending과 재적재 대기를 보존하며 키 부재를 수집 완료로 판정하지 않는다. 복제본 ②(목록 전환 뒤 실제 미장 캠페인 재개)는 LS 부재로 미확인이다. 반복 경고와 공통 즉시 실패의 잔여 비용은 backlog로 관리한다.

## 정비·출고 인수

U10 정지→작업→재개는 `paused=true`뿐 아니라 **drained=true, writers=0, inflight=0, us_campaigns=0, maintenance=false**를 확인한 뒤 정비를 시작한다. 현재 레그의 네트워크·정산 종료까지 기다릴 수 있다. resume 응답 뒤 실제 다음 레그 진행을 확인한다.

기동 시 **기존 period_reset 영수증 복구 → 휴지통 deleting 정산 → WAL 재생**과 startup write admission 성공을 확인한다. 자동 수집 정지 파일이 있어도 은퇴 정산과 일반 reset 복구는 수행한다. 실패 원문·미정산 영수증을 보존하고 복구·쓰기 차단 해제를 확인하기 전 정상 수집 재개로 판정하지 않는다.

복제본 C4-F1은 WAL 29,769개·약 108GB 읽기에서 기준선 47.7분, deleting 복구 포함 45.3분이었다. 이는 운영 기동 시간 보장이 아니다. BT-BOOT-FAST의 임시 core healthcheck 유예는 3000초, 배포 wait 기본값은 3600초다. unhealthy만 보고 복구 중 프로세스를 재시작하지 말고 최신 로그·진행·readiness를 대조한다.

매 기동에서 완결 WAL+settled+현재 Bound receipt로 종결 분류된 좌표는 CSV/proof/raw를
재검증하지 않는다. 첫 기동부터 적용되며 별도 이관은 없다. `skipped_settled`는 content
검증 성공 건수가 아니다. 같은 boot_id의 skipped/full/pending, 단계 시간, 최근 진행 시각과
구간 증가량을 인수 기록에 함께 남긴다. 다음 쓰기·완료 판정에서 잠복 손상이 발견될 수
있으며 ready/pending 0을 전수 감사 완료로 해석하지 않는다. BT-BOOT-AUDIT은 별도 후속이다.

coordinator 대기와 전체 compose wait가 모두 3600초를 사용하므로 coordinator 장애 판정도
늦어질 수 있다. 기존 600초 override 여부와 실제 서비스 시작/health를 확인한다. 수리 뒤
grace/wait 축소는 승인 복제본·첫 운영 기동의 실측을 근거로 함께 수행하며, 자동 축소는
없다. 상세 기준은 내부 운영자용 배포 런북(공개 패키지 미포함)의 BT-BOOT-FAST 절이며, 공개 사용자는 [설치·갱신 안내](../public-deploy.md)를 따른다.

출고 전 LS 비밀 파일의 존재/권한(값 제외)·미장 갱신 스위치와 실제 진행 캠페인을 확인한다. 정기 갱신 장시간·15일 시드 때문에 「09시 이후면 안전」 같은 고정 창은 없다. drain→출고·기동 복구→달력 재결속/readiness→resume과 다음 레그 확인은 내부 운영자용 배포 런북(공개 패키지 미포함)을 따른다.

## 백테스트 증권사 선택

화면은 증권사 선택을 필수로 한다. 선택 증권사의 시장·거래소·상품별 공식 기본 수수료를 적용하고 우대 수수료·슬리피지는 사용자가 입력한다(슬리피지 기본 0). API broker 생략은 기존 공통 기본값 호환을 유지하되 증권사마다 다른 항목은 명시값 없으면 거부한다. 체결일별 과거 세율·미장 SEC/FINRA는 [비용 계약](lean-backtester-architecture.md#거래-비용)을 따른다. 증권사 선택은 수집 원천을 바꾸지 않는다.

— Codx (BT-P4, 2026-10-25)
