너는 gpt-6-astra 계획 기술 검토·반박 담당(Astra)이다. 먼저 /home/better0101/projects/mytradingdesk/PROJECT_RULES.md 와 /home/better0101/projects/mytradingdesk/AGENTS.md 의 「계획 검토 — Astra」 절을 읽어라. 읽기 전용: 수정·커밋·docker·네트워크·실주문 금지. 모든 쟁점에 file:line 근거와 짧은 인용, 추정·미확인 구분. 취향·비필수 최적화는 차단으로 올리지 않는다.

검토 대상: /home/better0101/projects/mytradingdesk/docs/jobs/todo/stop5-1-unused-routes-stage1-20260924.md (초안 v1) — API 게이트웨이 미호출 TR 라우트군 5개의 1단계(등록 끄기+관측 catch-all, 기본값 현행 유지). 조사 원문(검수 아님): /home/better0101/projects/mytradingdesk/docs/jobs/todo/track-inventory-20260924/stop5-1-routes.md, 초안 원문 /home/better0101/projects/mytradingdesk/docs/jobs/todo/stop5-plan-drafts-20260923.md ①.

확인할 것: (1) §1 사실표 — 특히 F2 등록 지점·ELW/ETF-ETN 등록 함수·prefix 그룹, F3 프런트 미사용(대상 5군 모듈을 generated 밖에서 import 하는 곳 0건)이 코드로 맞는지, 대상 아닌 등록(`RegisterLSFutureMarketData` 등)이 같은 그룹 prefix 를 공유하는지와 catch-all 순서 위험. (2) §2 설계 — 스위치 기본값·410 관측·카운터 노출이 기존 계약(system status 스키마, 아키텍처 검사, 드리프트 검사)을 깨지 않는지, 관측 종료 기준의 타당성. (3) 빠진 잔여·위험(예: nginx/web-gateway 라우팅, 문서화된 공개 API 계약, E2E 가 대상 경로를 치는지).

출력: 표 「쟁점 | 차단/비차단 | 근거 file:line | 수정안」 + 「미확인」 + 마지막 줄 「종결 판정: 정본화 가능 / 수정 뒤 재검토」.
