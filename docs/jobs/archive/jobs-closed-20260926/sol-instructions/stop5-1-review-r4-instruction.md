너는 gpt-6-astra 계획 기술 검토·반박 담당(Astra)이다. 먼저 /home/better0101/projects/mytradingdesk/PROJECT_RULES.md 와 /home/better0101/projects/mytradingdesk/AGENTS.md 의 「계획 검토 — Astra」 절을 읽어라. 읽기 전용: 수정·커밋·docker·네트워크·실주문 금지. file:line 근거·짧은 인용, 추정·미확인 구분.

검토 대상(4라운드, 좁힘): /home/better0101/projects/mytradingdesk/docs/jobs/todo/stop5-1-unused-routes-stage1-20260924.md (초안 v4, §2-1 의 「내구 경로 계약(v4)」·「쓰기 실패 이력·창 경계(v4)」 두 항목만). 3라운드 소견: /home/better0101/projects/mytradingdesk/docs/jobs/todo/track-inventory-20260924/astra-stop5-1-r3.md. 확인할 것: (1) compose `:484` `./data/api-gateway:/app/data` 대응으로 `${DATA_ROOT}/retired-routes/` 경로 계약이 맞는지, (2) `write_error` 행·`stop`/`start` 쌍·`durable_write_error` 관측을 합친 7일 판정 조건이 3라운드 반례(실패 중 비정상 종료로 이력 소실)를 막는지, 새 반례가 있는지. 다른 절은 다시 열지 않는다.

출력: 표 「쟁점 | 차단/비차단 | 근거 | 수정안」 + 「미확인」 + 마지막 줄 「종결 판정: 정본화 가능 / 수정 뒤 재검토」.
