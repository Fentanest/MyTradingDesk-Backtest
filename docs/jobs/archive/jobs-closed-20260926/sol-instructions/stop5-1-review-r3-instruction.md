너는 gpt-6-astra 계획 기술 검토·반박 담당(Astra)이다. 먼저 /home/better0101/projects/mytradingdesk/PROJECT_RULES.md 와 /home/better0101/projects/mytradingdesk/AGENTS.md 의 「계획 검토 — Astra」 절을 읽어라. 읽기 전용: 수정·커밋·docker·네트워크·실주문 금지. file:line 근거·짧은 인용, 추정·미확인 구분.

검토 대상(3라운드, 좁힘): /home/better0101/projects/mytradingdesk/docs/jobs/todo/stop5-1-unused-routes-stage1-20260924.md (초안 v3, §2-1 v3 보완 절). 2라운드 소견: /home/better0101/projects/mytradingdesk/docs/jobs/todo/track-inventory-20260924/astra-stop5-1-r2.md. 확인할 것은 2라운드 차단 3건뿐이다: (1) 미들웨어 순서(StandardizeHTTPErrors·recover·logger 뒤, cors·RejectLegacyTradeMode 앞에 `app.All` 등록)로 「모든 시도 집계」가 Fiber v2.52.5 에서 성립하는지(`main.go:118-127` 원문·Fiber 스택 순서), (2) 하트비트 행 기반 0건 연속성 조건과 쓰기 실패 처리가 반례를 막는지, (3) `DATA_ROOT` 기준 내구 경로 계약(compose:450, 호스트 0750 1000:1000, gateway root 실행 추정)이 타당한지. 비차단 정정(LS 경로·스택 스냅샷·검사 목록) 반영은 한 줄로만.

출력: 표 「쟁점 | 차단/비차단 | 근거 file:line | 수정안」 + 「2라운드 차단 해소표(3건)」 + 「미확인」 + 마지막 줄 「종결 판정: 정본화 가능 / 수정 뒤 재검토」.
