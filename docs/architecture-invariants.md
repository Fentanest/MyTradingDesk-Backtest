# Architecture Invariants — 캔들 저장소

BT-P4(2026-10-25) 현재 구조 불변식이다. WTS의 시장 데스크·워치봇·분석 bundle 경계는 이 저장소 실행 계약에서 제외됐다. 제품·세션 계약은 project-contracts.md, 권한·검증 단계는 PROJECT_RULES.md가 정본이다.

## 엔진과 데이터

- Go gateway가 백테스트 요청을 분기한다. 국장 KRX/J 단순 단일 시계열은 공식 LEAN, NXT/NX·통합/UN·미국장·다단계/그래프·비교는 Rust 재생 엔진이다. NXT·통합·미장의 명시 `engine=lean` 또는 LEAN 직접 요청은 `LEAN_MARKET_CONTEXT_UNSUPPORTED`로 거부한다. LEAN을 제거하거나 다른 거래소 봉을 KRX/J 봉으로 대체하지 않는다.
- 전략은 `.kis.yaml`과 공유 schema를 따른다. UI 전략 빌더 삭제는 백테스트 parser·지표·LEAN 코드 생성기의 삭제가 아니다.
- 과거 데이터의 유일 원천은 candle-store다. 국장 캔들=한투, 미장=LS이며 소비 요청에서 결손을 브로커 호출로 자동 보충하지 않는다.
- equity 새 적재는 수집 대상 ∧ 휴지통 아님을 모든 입구에서 판정한다. 수집 대상 파일이 구성원의 유일 입력이다.
- Core 단일 writer·게시 세대·원장 정체성을 유지한다. 휴지통은 읽기 가시성, 영구 삭제는 U30 retirement 정산으로 구별한다.
- 국장 일봉 가격=정규장 15:30, 거래량=하루 전체, 20:10 이후 확정이다. 국장 거래소·미장 전략 세션 선택과 닫힌 W/M/Y 계약을 보존한다.
- 비용은 공유 정본 표로 계산하고 증권사 선택·공식 기본 요율·날짜별 세금·슬리피지 기본 0을 두 엔진에 적용한다.

## 서비스·보호 경계

- Compose는 backtester-ui·lean-backtester·ls-coordinator·api-gateway·core-engine·nxt-archiver·web-gateway 7서비스다. 주문 전송·계좌·실시간 feed·Redis를 실행 구성에 다시 넣지 않는다.
- 브라우저는 web-gateway 기본 8081의 `/backtest`와 same-origin API 허용목록을 사용한다. 내부 service port와 host loopback 진단 port를 구별한다.
- 변경 API는 운영자 Bearer·challenge·멱등 원장을 유지한다. 토큰은 브라우저 메모리에서만 보관한다.
- 각 서비스는 자기 root에만 쓰고 공유 데이터는 exact RW/RO mount를 따른다. LEAN Docker socket은 자식 LEAN 실행에만 사용한다.
- 하드 readiness 의존은 Core·LEAN·LS coordinator 3개다. 프로세스 liveness·데이터 readiness·수집 진행을 구별한다.
- 모바일에서도 수집 대상·저장 표·휴지통·백테스트 기능에 접근할 수 있어야 한다.

## 변경 검증

관련 코드·직접 소비자·계약 검사를 선정한다. 문서만 바꾸면 문서/저장소·환경 예시 정합성을 확인한다. 최종 제품 후보의 전체 검사·이미지·운영 게이트는 검증 가이드와 배포 런북을 따른다. 과거 WTS 시험이나 0건 실행을 현행 제품 통과로 세지 않는다.

— Codx
