# open-trading-api 작업 메모

전역 규칙은 루트 [AGENTS.md](../../AGENTS.md), 현재 구조는 [PROJECT_STRUCTURE_AND_SERVICES.md](../../PROJECT_STRUCTURE_AND_SERVICES.md)가 정본이다. 이 저장소는 주문 없는 캔들 수집·백테스트 상품이다.

- `api-gateway-go/`: Go/Fiber HTTP 경계, 한투 조회·달력 증거, 코어/LEAN 중계와 운영자 인증.
- `core-engine-rust/`: 캔들·원장 단일 writer, 수집 대상·휴지통·재적재·Rust 백테스트.
- `backtester/`: Next.js UI·LEAN backend·전략 schema·공식 비용표. 국장은 LEAN/Rust, 미장은 Rust 재생.
- `ls-coordinator/`: LS 자격증명·조회 TR 허용목록·직렬 전송 원장.
- `frontend-shared/`: 남은 백테스터 공용 소스·미러. 생성 경로에서 수정한다.

`strategy_builder/`·LS 실시간 feed·Redis·주문/계좌 라우트·공개 원본 예제와 upstream MCP는 제거됐다. backtester 자체 `kis_mcp`와 LEAN 실행 경로는 별개로 남아 있다. 삭제된 경로를 되살리지 않는다.

현재 운영 문서는 [인덱스](../../docs/open-trading-api/README.md), [저장 계약](../../docs/open-trading-api/runtime-architecture-and-storage.md), [운영자 런북](../../docs/open-trading-api/system-status-operator-runbook.md)을 따른다. 국장 원천은 한투, 미장은 LS이며 수집 대상이 equity 구성원의 유일 입력이다. 과거 WTS 결정·검수 문서는 당시 근거로만 사용한다.

— Codx (BT-P4, 2026-10-25)
