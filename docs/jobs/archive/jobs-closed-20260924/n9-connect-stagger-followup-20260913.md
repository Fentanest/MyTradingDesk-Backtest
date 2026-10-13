# N9-10 접속 간격 후속 실행 기록 — Codx, 2026-09-13

정본 `n9-feed-observability-plan-20260904.md` §10은 1000ms의 다음 기동에서 socket 오류0을 관측하고 미달이면 간격을 재조정하도록 지시한다. 이번3d863803의 새 feed peer 허가 대기는 코드/독립검수/실제배포 인수 완료이며, 이 후속은 실제10분 결과를 바탕으로 정본의 운영값 조정을 수행할 단위다. 첫10분 observer 종료 전에는 판단하지 않는다.

현재 실제 feed CID38d18aac2d95801e41e389cd85e56a620170c519181efc1dfc522a9fcd6203e9, 기동16:45:46.513935 UTC, 관측끝16:55:46.513935 UTC. 실제 selected env는 connect1000/reconnect300/register30ms/일일07:55다. MaxSockets는 실제 env override가 없는 compiled config.go 기본60이며 health actual57이다. 원문/선택 메타는 `/tmp/todo-execution-20260909/n9-third-batch-pacing-intake.json`. 전체환경/비밀값을 보고서에 싣지 않았다.

10분 오류0 미달일 때 **다음 정본 제품배포부터** connect 간격만2000ms로 시험한다. 선택 근거는 정본의 재조정 지시와 현행1000ms의 미달이다. 2000ms가 오류를 없앤다는 입증이나 공급자 rate limit의 확정값이 아니다. cap60/실제57 기준 마지막샤드 launch 지연은(60-1)*2=118초/(57-1)*2=112초이며 총기동/구독 완료나07:55→08:00 여유는 네트워크·등록·재시도까지 실측해야 한다. 이 산술을 실제완주로 세지 않는다. 장중reconnect300ms/등록30ms/상한60/일일07:55/주문/원천정책은 바꾸지 않는다.

실제 변경은 .env의 LS_FEED_CONNECT_STAGGER_MS 한 줄이다. 전후선택값·전체bytesSHA·단일행외bytes동일·mode보존을 기록하고 기존 env계약 검사로 검증한다. 현재observer CID를 중간 재시작하지 않는다. 다음이미지배포 시 해당값을 인수해 새CID에서같은10분 observer를 실행하고 actual env도 대조한다. 9/13·14 07:55 예약관측의 실제08:00 KR소켓 연결·구독 결과로 창 여유를 판정한다.

현재 이 문서는 실행전 준비이며 설정변경/새재기동0이다. 실제10분 집계와 값변경 여부는 아래에 추가한다.

## 실제10분 집계·설정변경

3d863803 새CID의21개 health표본과 같은창 bounded로그를 확인했다. socket42개는 모두EOF이며 연결거부/I/O/read timeout/10003/storm/미분류0이다. 모두첫3분 안에 발생했고 같은CID/restart0/OOMfalse로57/57연결을 회복했다. 7f의74오류와 조건이 완전히 같은 대조실험이 아니므로 감소율을 수리효과로 확정하지 않는다. N9오류0 기준은미달이다.

정본 §10에 따라 .env의 connect1000→2000ms 한 줄만 변경했다. 원래inode/mode/owner와 나머지bytes불변을 확인했고 `.venv-tests/bin/python scripts/verify-env-contracts.py --check` exit0. 실제컨테이너는재생성하지 않아현재1000ms이며 다음정본제품배포부터2000ms가 적용된다. 후속새CID의첫10분과07:55창검증은미완이다. 증거 `/tmp/todo-execution-20260909/n9-stagger-adjustment-20260913.json`.

## 353e7b20 실제 2000ms 관측 — 오류0 미달

2026-09-13 KST03:31:30.620966~03:41:30.620966의 같은 새 feed CID bbeb8639ae1c… 로그를 집계했다. socket193=I/O timeout64+read timeout15+EOF114, refused/10003/storm/미분류0이다. restart0/OOMfalse. 2000ms가 오류를 제거하지 못했고 이 관측을 통과로 바꾸지 않는다. 이전 1000ms 결과와 통제 대조가 아니므로 증가 원인 역시 간격으로 확정하지 않는다.

초기 observer가 종료코드143으로 중단되어 후반 observer를 재개했다. 재개한 실시간 health 표본은 후반만이며 전체10분 건강 상태라고 쓰지 않는다. 로그 창은 실제 StartedAt부터 정확10분을 재수집했다. 증거 `/tmp/todo-execution-20260909/fourth-batch-feed-first10min-resumed/integration-feed-first10min.json`에 실제 표본시각·로그hash·분류를 남겼다. default deploy는 초기feed unhealthy로 exit1, 같은CID의 자체회복 뒤 재빌드/재생성 없이 --verify exit0으로 재개하고 전체 runtime/NXT 게이트를 통과했다.

현재 connect2000/reconnect300/register30ms/07:55를 실제 컨테이너에서 대조했다. 오류 원인이 미확정이므로 간격을 또 올리거나 장중 정책을 바꾸지 않는다. 미완 N9 기준과 예약07:55 검증은 유지한다.

## 4424fb3c 첫10분 실제 관측

UTC2026-09-12 19:41:15.404820~19:51:15.404820, 고정CID27a05f3a1082e779dd931665e3680f6875d8c07f524dab640a63452cd3e5b7ba. socket42=EOF42, I/O/read timeout·refused·10003·storm·미분류0. health표본21개, 동일CID/restart0/OOMfalse·마지막57/57연결. observer exit0은수집완료이고오류0기준은FAIL이다. 2000ms설정의앞선193건관측과이번42건을동일부하대조로간주하지않는다. 수치추가조정/재시작0이며기존07:54:50예약을유지한다.

원출력 `/tmp/todo-execution-20260909/fifth-batch-feed-first10min/integration-feed-first10min.json`, SHA9d1303c1e67e15dbdfa633ae2183eb5ba1dfd1a1521f1721d6649abd4b3c4773. 원시로그는정확창의4912256bytes를읽었고SHA9389c2544ad8bfdce010c1c7832b18698019910ee5f406c076a8d257c3ed952d로결속했다.

## ca1b251a 첫10분 실제 관측

UTC2026-09-12 20:26:11.095395~20:36:11.095395, 같은CIDa5cd4a36fa4169b2c8c0907e531b4626bfcf15a7a8750d320c39862494e42132. socket81=EOF81이고 다른 timeout/refused/10003/storm/미분류0이다. 실제health표본21개, 마지막57/57·restart0/OOMfalse이다. observer exit0은 수집 완료이며 오류0 기준은FAIL이다. 오류 원인과 간격의 인과를 확인하지 못했으므로 설정 추가변경/재시작0, 아침07:55 예약을 유지한다.

원결과 SHAc53dc5dd256c1ba716a6778db695e97221cc17eeda062a0303778d9ecea06df7, 정확창 로그4916813bytes/SHAda373c9b204bcb2f4fc4409890131e41241b95d625398676b48e6cdcf0f31b0f. 배포 core기동 대기실패와 피드EOF는 다른 관측이며 하나의 원인으로 합치지 않는다.
