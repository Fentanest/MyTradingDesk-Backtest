# M1-A 계측 감사 교정 보고

- 등급: `m1_a_instrumentation_validation_failed` (계측 도구 검증 실패)
- 원시 자료: `/tmp/m1-measure.NJKJHG` (수정하지 않음)
- synthetic 기여 판정: `unknown`
- 08:56 사고 인과/OOM 판정: `unknown`
- process 상태 342건: `{'censored': 1, 'not_run': 298, 'success': 43}`
- cell 상태 114건: `{'censored': 1, 'not_run': 99, 'success': 14}`
- 미실행/실패 사유: `{'archive_seam_case_unavailable': 126, 'budget_exhausted': 172, 'timeout': 1}`
- 계측 검증 실패: `['current_revision_priority_violated', 'planned_process_identity_accounting_incomplete', 'required_archive_seam_case_unavailable', 'required_measurement_proc_fields_missing', 'tool_validation_semantic_contract_missing', 'transport_boundary_unavailable_unmeasured']`
- 자원 제한 사유(별도): `{'budget_exhausted': 172, 'timeout': 1}`
- 원시 status 행/가중 process 수: `144/338`
- 보정 status 행/계획 process 수: `342/342`
- 계측 process 필수 proc 필드 완비: `0/43`
- transport 계측: `null / unmeasured_no_injectable_boundary`; 기존 상수·자기시험 counter를 사용하지 않음
- 전체 예산 elapsed/overrun: `14540.446668s/140.446668s`
- cgroup readback: `True`; network namespace: `True`
- 운영 원장·운영 코드·배포·브로커/주문·외부 호출은 사용하지 않았다.
- 누락 표본을 보간하지 않았으므로 지배/보조/기각 판정은 내리지 않는다.

## 교정 근거와 원본 보존

이 문서는 감사 후 교정본이다. 최초 제출물은 `report-original.md`,
`summary-original.json`, `summary-rerun-original.json`,
`case-status-original.jsonl`에 그대로 보존했다. 공식 원시 트리 19,475개 파일의
SHA-256 목록은 `audit/raw-file-sha256.txt`이며, 교정 전후 전체 목록을 `cmp`한 결과는
0이었다. 교정 명령은 원시 루트와 다른 출력 루트를 강제하는 다음 명령이다.

```bash
python3 scripts/m1-ledger-bench.py summarize \
  --input /tmp/m1-measure.NJKJHG \
  --output /tmp/m1-measure.audit-NJKJHG-r3.th3R5z/summary.json \
  --criteria m1-a-v2 --immutable-source
```

`--immutable-source`는 resolved output이 source와 같거나 그 아래이면 파일·디렉터리를
쓰기 전에 거부한다. 따라서 `/tmp/m1-measure.NJKJHG/audit-child/summary.json`도 허용되지
않는다.

원시 status 144행은 cell 단위 `planned_process_runs=3`와 repetition 행이 섞여 있다.
이를 process identity로 풀면 338건뿐이며, 7b/2c의 100MB projection-single r1/r2 네
건이 없다. 교정 `case-status.jsonl`은 네 identity를
`not_run:budget_exhausted` 파생 행으로 명시해 계획 342건을 빠짐없이 열거하지만,
파생 행으로 계측 성공을 만들지 않으며 원시 회계 결함을 등급 3 사유로 유지한다.

## 등급 3과 자원 한계의 분리

필수 history/joint 42 cells의 archive seam 부재, 성공 process 43건 전부의 필수
`/proc` 필드 부재, transport 상수 0으로 인한 실제 계측 부재, semantic validation
계약 부재, 현재 revision보다 f2/7b를 먼저 수행한 순서 위반, 네 status identity
누락은 도구 검증 실패다. 이 결함들은 4시간 예산 소진이나 timeout과 별개이므로
등급 2로 분류할 수 없다. 반대로 예산 미실행 172건과 timeout 1건은
`resource_limitation_reasons`에 따로 남겼다.

`environment.json.created_at`부터 최초 summary 시각까지는 14,540.446668초로 고정
예산보다 140.446668초 길다. 구 runner에는 preflight 진입 시각이 없어 시작점은
`legacy_environment_created_at_after_preflight`로 명시했다. 초과분은 새 child 예산으로
재사용하지 않고 post-deadline cleanup/summarize overrun으로 분리했다.

## 후속 도구 수리

- 100MB 실패 lane을 `lane-state.json`에 영속하고 같은 lane의 큰 크기·seq·2-writer
  확대를 차단한다.
- budget 소진 뒤에도 실행하지 않은 모든 repetition identity를 개별 기록한다.
- current `2c62fccb`의 ledger→history→joint 시도 전에는 역사 revision 실행을 거부한다.
- preflight 첫 child 전부터 하나의 14,400초 시계를 쓰며 모든 child 시작 전에 남은
  시간을 다시 확인한다. guard의 work-deadline overrun과 cleanup 시간을 분리한다.
- 허용된 archive patch 안에는 주입 가능한 실제 transport boundary가 없다. helper만
  부르는 deny counter는 실제 transport 시도를 관측하지 못하므로 제거했다. validation은
  `archive_transport_boundary_not_injectable`, attempts `null`로 반드시 실패하고 교정
  summary는 `null / unmeasured_no_injectable_boundary`를 유지한다.
- trace는 fixture manifest/SHA 확인을 마친 뒤 `run_guarded` 직전에 전체 deadline을 다시
  읽는다. 그 사이 예산이 끝나면 `not_run:budget_exhausted`만 기록하고 child를 시작하지
  않는다.
- 원문의 unified diff context 공백을 바꾸지 않으면서 `archive.patch.gz`로 패키징했다.
  각 파일을 풀어 계산한 SHA-256은 manifest의
  `1eb7528205309da78ff519822cc9cc2b739909a5caf5e41e3f0121813443bae3`와 일치한다.

첫 후속 커밋에서 실행했던 helper-local deny stub Rust 자체시험은 실제 transport boundary와
연결되지 않았으므로 잔여 감사에서 증거로 기각했다. 현재 helper와 검증 계약에서는 해당
stub·counter·label이 모두 제거됐으며, 그 과거 자체시험을 transport 계측 성공으로 세지
않는다.

운영 Rust, 원장, CSV, tmp, Docker, compose/env, 브로커, 키움, 주문, 외부 network,
배포는 이 교정에서 접근하거나 변경하지 않았다. M1-B도 착수하지 않았다.
