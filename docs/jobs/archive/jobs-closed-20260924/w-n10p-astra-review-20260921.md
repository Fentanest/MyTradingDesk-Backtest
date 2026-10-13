# W-N10P Astra 검수 결과 요약 (gpt-6-astra, 2026-09-21, 포워더 동기 반환 — Claude가 원문 요지 보관)

종합: 차단 1(N10 production 착수 게이트에 한정), 비차단 3, 권고 2, 미확인 1. 대상 w-n10p HEAD 8338f478.

1. [차단·N10 착수] primary(원 label)/auxiliary(+5m) 규약 불일치가 N10 정본 :630-631 「두 계열 규약 정렬」 요구를 미충족. fixture Reader(`backtester/fixtures/n10p_lean_ondata/main.py:12`)와 재현기 38-41행이 불일치를 성공 기대값으로 고정 → 현상 재현 성공을 정렬 완료로 인수 불가. 기존 generator 문제이며 준비 산출물의 신규 회귀 아님. → Claude가 N10 정본에 정렬 범위·순서 기록(2026-09-21).
2. [비차단] amend 전 검사 재사용 유효: `git diff --stat b643d3d1 1da8c43a` 7파일 +34/−70, `b643d3d1 HEAD`는 계측 Python 1파일 +9/−4만; Rust crate·fixture·mapping JSON·LEAN fixture·재현기 `--exit-code` 차이 없음, 관련 11파일 바이트 동일(최종 8338f478 기준).
3. [비차단] resolver 테스트 6개(lib.rs:269-348: dispatch·15:00/15:20/15:30 경계·settled_at/proof 거부·결손행·중복 label·미검증 축) 4TZ 각 6/6 exit 0(원로그 대조; TZ 순회는 외부 명령).
4. [비차단] 범위·위생: 신규 12파일 818줄, 후보 소유 파일 수정·LEAN 제거·docs/jobs 없음, `git diff --check` exit 0, clean. mapping JSON은 synthetic proof 명시, 하네스 `support_limit=False`·`policy_frozen=False`. LEAN 원로그 63-66행 관측 4행(primary 09:00→09:00, auxiliary 09:00→09:05, Time==EndTime, Slice 05:00/05:05) — OnData 관측 성공으로만 재사용(로그에 통계 ERROR 있음).
5. [미확인] LEAN 독립 실행: Astra 샌드박스 read-only로 exit 1(Docker 미도달). CSV/관측 SHA-256 3종은 sha256sum·로그 재구성으로 일치 확인, 이미지 digest fdfa19f8…는 원로그·재현기·Compose 일치(새 실행 검증 아님).
6. [권고] 재현기 46행 `America/New_York` 고정 문자열 → 엔진 `TimeZone.Id` 관측 포함. 7. [권고] 재현기 12행 `docker run`에 `--pull=never` 부재.
→ 권고 2건은 W-N10P-b로 반영 발주.
