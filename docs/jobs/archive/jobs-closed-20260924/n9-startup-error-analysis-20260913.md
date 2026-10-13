# N9 기동 소켓 오류 원인 분리 — 2026-09-13 / Codx·Astra

**분석 완료. N9-10의 기동 오류0 기준은 미달(74건)이며 수리·재기동 관측은 아직이다.** 확정한 국소 결함은 새 feed의 WS 출발 IP가 host 허용목록에 들어갔는지 기다리지 않고 첫 연결을 시작할 수 있다는 점이다. 재시도가 첫 연결1000ms 간격과 별도인 것도 실제 함수로 확인했다. 운영74건을 모두 방화벽이나 공급자 IP 제한으로 귀속할 증거는 없다.

## 범위와 고정 근거

PROJECT_RULES 전문 및 N9 정본 §N9-10/11을 읽고 systematic-debugging 절차로 관련 경계만 대조했다. `.env`의 사용자 운영값1000ms·소켓60 상한은 parent 인수값으로 유지하고 실제 환경을 읽거나 변경하지 않았다. 이 분석이 새 운영 수치·방화벽 허용 확대·실계좌 시험을 결정하지 않는다.

검수 공간은 `/tmp/todo-execution-20260909/n9-startup-analysis/`다. source-intake/end-check는 관련50파일의 실제 SHA를 기록한다. 정본 ignored 문서1을 제외한49 tracked source는 **배포7f631ad1df42a60ea91bae17f5c8b3e5a5ed9bcc의 git blob과 byte 동일**하다. 모듈 헤더의 coordinator-first 목적과 기동/재접속 pacing 분리 결정을 먼저 읽었다. primary/0a full 사본·제품·index·HEAD·운영 설정 수정0이다.

| 입력 | 실제 SHA-256 및 범위 |
|---|---|
| 고정 `integration-feed-first10min.json` | `a45ac8023241ad9af43f09982bfd40f29491665e4b0b5468eca313c378cfa660` |
| root host timeline | `0c0f298cd43031b663fb473ac2f23d3089dd5bae870bfd13909afb3762c57fe0` |
| root socket error form whitelist | `7981e455609e933d76dda10b2d9c52cf49490e96a8be895615f0295af49e422c` |
| 원 feed 로그 fingerprint | `65332c96502047c69d1f4f8450f51059fd8c6117ee791954469834aa13283391`, 7,042,678B. 위 두 feed 요약의 raw fingerprint 일치. 원문은 보존하지 않은 root 추출이며 본 검수자는 raw 재조회하지 않음 |

실제 feed container `929676543a823e856a1bb65a4f1f7b4f3c3f0fc2de73ba683cf64a2f917507dd`는 관측 전후 동일, revision7f, restart0/OOMfalse다. UTC2026-09-12 15:19:17.111023(=KST9/13 00:19:17.111023) 기동부터10분 고정창이다. `analyze.py`가 원74행을 at+shard로 root 추가74행과1:1 join했다. 시각은 모두 명시 UTC이며 로그 로컬 표시를 임의9시간 보정하지 않았다.

## 실제74건 분리

| 원 관측 분류 | 건수 | 첫~마지막 UTC | host 최초 적용 전 | 추가 error form |
|---|---:|---|---:|---|
| connection_refused | 12 | 15:19:18.131831~15:19:24.136409 | 12 | dial_tcp12 |
| EOF | 32 | 15:19:28.141910~15:23:41.428966 | 0 | bare EOF32 |
| I/O timeout | 22 | 15:20:28.127579~15:20:49.127719 | 0 | dial_tcp22 |
| read_timeout | 8 | 15:22:11.052411~15:22:16.170224 | 0 | 추가 whitelist는 other8; 원 관측 read_timeout8과 exact join |

합계12+32+22+8=74. 등록 응답10003=0, reconnect storm 경고0이며 **이 둘의0이 네트워크/공급자 제한 부재를 증명하지 않는다**. 오류 로그 시각은 실패가 끝난 시각이지 일반적인 SYN 시작시각이 아니다.

host refresh는 15:19:05.462~15.760 동안 identity retry5회, 18.476 실패,23.505 재시작, **24.893285 applied**다. 최초refused12가 그 이전에만 나온 시간상 정합성은 있다. 첫 실패 샤드0~6의 상대 시각은0/1.002/2.002/3.000/4.000/5.000/6.005초로1000ms 첫-launch 설정과 부합한다. 이 구간에는 같은 shard의 추가refused5회도 섞였다.

57/57 연결을 처음 관측한 health 표본은15:21:19.108198, 기동+121.997초다. 이후53/57·56/57로 다시 감소했고 마지막 오류는+264.318초다. 이 표본을 정확한 전소켓 연결 완료 순간이나 모든 구독 ACK 완료로 세지 않는다. aggregate subscribed만으로 N9-11의 국장22개별 목표·완료를 판정하지 않는다.

## 소스로 확정한 경계

1. **coordinator-first가 새 feed identity까지 보증하지 않는다.** `scripts/deploy-compose.sh:245,290`은 coordinator만 먼저 `up --no-deps`한 뒤 healthy를 확인하고 전체 `up --wait`를 한다. 사이에는 기존 feed/core가 host refresh의 source identity를 제공한다는 것이 헤더의 의도다. 그러나 전체교체 뒤 새 feed IP를 기다리는 별도 gate는 없다.
2. `ls-coordinator/firewall_state.go:131`의 Ready는 state의 freshness/boot/fingerprint/exact address-set 형식을 검증하고 **coordinator 자신의 localIPv4와 RestSource를 대조**한다. WSSources는 정렬·유일2개를 검사하지만 현재 요청 feed의 출발 IP는 인수가 아니다. `/v2/ws-token`은 서명 확인 뒤 `WSToken→Ready→token`이며 `r.RemoteAddr`를 WS membership에 연결하지 않는다(`main.go:91`, `egress.go:1010`). fresh old WS set+현재 coordinator 조합이 통과할 수 있다.
3. host `enforce-ls-egress-firewall.sh:591,611,653`은 세 container identity를 모두 읽고 유계 retry한다. 이미 검증한 fresh state/kernel set이 있으면 identity 실패 때 원 freshness를 유지해 보존한다. 이는 기존 정상 통신 보호 계약이며, 새 feed가 구 set을 자신의 허가로 간주해도 된다는 뜻이 아니다. source-missing 상황에서 허용범위를 넓히거나 fail-closed를 제거하는 수리는 기각한다.
4. feed `main.go:359,456,525`는 WS token/t8436 성공 후 goroutine을 index×connectStagger만큼 미뤄 `Shard.Run`을 시작한다. **현재 feed의 WS local identity 대기는 없다.** token 단계가422이면 cold loop가 기다리지만,200이면 모든 소켓 연결 전에도 init state는 streaming이 된다. 실제 health.ready는 연결률 등을 별도로 보므로 streaming 문자열만 정상 근거로 쓰면 안 된다.
5. `wsmanager.go:511,571`은 실제 매 재시도 `Run→serve→DefaultDialer.DialContext`를 거친다. `connectStagger`는 이 루프에 없다. `reconnectWait`는 별도 reconnectStagger×대기샤드수와 half/full backoff 지터를 쓴다(`:177,217`). 이는 기존 헤더가 의도적으로 분리한 장중 복구 정책이다. 따라서 **1000ms는 첫-launch 간격이지 모든 실제 신규 접속 시도의 최소 간격이라는 보장이 아니다.** 첫 연결 실패의 재시도가 아직 시작 중인 다른 샤드와 섞이는 현상은 확정했지만, 기존 의도적 정책을 근거 없이 신규 회귀라고 이름 붙이지 않는다.

## offline 실제 함수 실험

제품을 바꾸지 않은 feed 사본 및 firewall gate 사본에서 Go `-race`를 실행했다. 실제 네트워크 연결은0이다. coordinator는 custom RoundTripper, WS는 NetDialContext errno mock 또는 net.Pipe만 썼다. 합성 secret64B는 t.TempDir에서 만들었고 운영 secret은 접근하지 않았다. gate는 원 firewall_state.go/test fixture와 기존 envDefault의 정확 함수사본만 사용했다.

| 시험 | 선택/실측 결과 |
|---|---|
| `TestN9ProbeCoordinatorReadyCannotIdentifyCurrentFeedIP` | 1PASS. 현재 coordinator IP 일치·WS는 구2주소·새 feed주소 부재인데 Ready=nil. 반대로 coordinator 자신의 IP불일치는 거절 |
| `TestN9ProbeRESTSuccessStartsWSBeforeLocalIdentityReady` | 1PASS(결함 재현). mock token/t8436 200 뒤 실제 connectInitialShards/startShards가 WS dial1 수행, init streaming/retry0. 합성 local identity는 허가되지 않은 전제. 로그21ms는20ms 취소정리까지 포함한 관측 상계이며 SYN latency 실측으로 쓰지 않음 |
| `TestN9ProbeCoordinatorBlockedHasNoWSDial` | 1PASS 대조. mock422가 오면 WS dial0, 유계 backoff7회 뒤 context 취소. 시험만1~2ms backoff를 명시 인수했으며 운영1~30초는 변경0 |
| `TestN9ProbeActualRetryBypassesConnectStagger` | 1PASS(동작 재현). 실제 Shard.Run의 mockdial2회 간격 **828.323ms**, 명시 connect1000ms보다 짧다. reconnect300ms는 원 fallback을 명시했고 취소 후 shardsDown0 |
| `TestN9ProbeEOFPhaseContrast` | top-level1PASS/subcase3PASS. net.Pipe peer를 TLS handshake 중 닫으면 bare EOF·upgradefalse; HTTP 응답 전 닫으면 unexpected EOF·upgradefalse; upgrade 후 닫으면 gorilla close1006·upgradetrue |

고유 top-level **5개 PASS**, 그 안의 EOF3subcase를 중복 합산하지 않았다. `feed.log`, `gate.log`, `eof-phase.log`와 선택 목록·argv·환경·exit는 evidence에 고정했다. 이 PASS는 원인 분리 실험의 기대 관찰이 맞았다는 뜻이며 N9 기동 오류0 달성이 아니다.

재현 cwd `/tmp/todo-execution-20260909/n9-startup-analysis/feed`에서 초기3개는 `go test -race -count=1 -run '^TestN9Probe' -v .` 실행 당시 EOF파일 추가 전 exact3선택이었다. 이후 EOF파일만 추가해 `go test -race -count=1 -run '^TestN9ProbeEOFPhaseContrast$' -v .` exact1을 실행했다. 재사용 시 초기3개는 `-run '^TestN9Probe(RESTSuccessStartsWSBeforeLocalIdentityReady|CoordinatorBlockedHasNoWSDial|ActualRetryBypassesConnectStagger)$'`로 고정한다. gate cwd는 sibling `gate`, `go test -race -count=1 -run '^TestN9Probe' -v .` exact1이다. 환경은 GOPROXY=off/GOSUMDB=off/TZ=UTC/LS_FEED_CONNECT_STAGGER_MS=1000/LS_FEED_RECONNECT_STAGGER_MS=300을 명시했다. HOME은 기존 offline Go module cache 조회 목적만 인수했다. `ConfigFromEnv`·운영 시작 main은 실행하지 않았다.

Gorilla v1.5.3의 실제 pinned cache `client.go`/`conn.go`를 함께 SHA 고정했다. DefaultDialer handshake timeout45초, 프레임 읽기의 EOF→close1006 변환을 소스로 대조했다. 따라서 실제 bare EOF32는 **TLS handshake 중 종료와 양립하며 이미 정상 업그레이드한 WebSocket의 단순 EOF와는 다른 형식**이다. 그래도 당시 오류 phase·TLS trace·원격 주체를 수집하지 않았으므로32건 전부 TLS peer rate-limit이었다고 확정하지 않는다. dial_tcp22도 연결 단계 시간초과는 식별되지만 원격 차단·경로 장애의 귀속은 미확정이다. read_timeout8에는 임의 앱 read-deadline 원인을 붙이지 않는다(receive는 새 deadline을 설정하지 않는다).

## 판정과 최소 수리안

**확정:** 새 feed의 WS membership 확인 누락, 첫-launch와 실제 재시도 pacing의 차이, N9-10 오류0 미달. **강한 시간상 가설:** 초기refused12가 재생성된 feed의 host 허가 준비 창과 관계됨. 당시 해당 src주소의 kernel reject 증거/old-new source-set 원문이 없으므로12개별 원인을 확정하지 않는다. **미확정:** 이후EOF32/dialtimeout22/readtimeout8의 공급자·네트워크 귀속과1000ms 운영값의 충분성.

최소 우선 수리는 기존 **`/v2/ws-token`의 authenticated `ls-market-feed` 요청**에 WS 출발 identity 확인을 결속하는 것이다. 새 endpoint·feed secret mount·광역 방화벽 허용은 필요하지 않다. coordinator의 이미 검증한 fresh state의 WSSources에 실제 direct `r.RemoteAddr` IP가 포함되는지 token/cache 반환 이전에 확인하고 부재/잘못된 peer는 기존422로 반환하면 feed의 기존 bounded cold retry가 이를 기다릴 수 있다. JSON body의 주장 IP나 X-Forwarded-For를 권위로 쓰지 않는다. 기존 core/probe caller의 권한 의미를 이번 feed 수리로 광역 변경하지 않는다. 구현 전 현재 direct Compose 연결과 해당 caller 경계에 한정해 실제 route 테스트로 인수할 사항이다.

coordinator healthy 한 번을 기다리는 deploy 순서만 늘리거나 고정sleep을 넣는 대안은 기각한다. 이전 healthy는 새 feed source의 증명이 아니고 refresh 소요는 고정상수가 아니다. host 검증 실패를 healthy로 덮는 것도 기각한다.

pacing은 **우선 identity 결함을 수리한 다음** 같은1000ms/60으로 재관측해 분리한다. 첫 성공 전 cold retry와 새 shard의 실제 Dial이 같은1000ms 발행 슬롯을 사용하도록 좁게 묶는 안은 N9의 첫 기동 안정화 수리 후보이다. 다만 기존 장중 성공 소켓 재접속의 별도 빠른 정책을 전부1000ms로 바꾸거나 새로운 자원 수치를 도입하지 않는다. 지금 실험은 접속 총시도가 첫-launch보다 빠름을 증명했을 뿐 그것이 나머지62건 원인임을 증명하지 않아, 이 후보를 이미 확정·구현된 정책으로 쓰지 않는다.

집중 수리 반례는 (a) fresh state/current coordinator+oldWS에 새 feed peer→token 반환/WS0·422, (b) state refresh가 같은peer를 포함→정상시작, (c) stale/blocked/malformed peer·위조body/XFF→불통과, (d) 대기중context취소→dial0, (e) 실제 초기 dial 실패를 주입해 첫-launch·cold retry 순서와 취소시 pending slot 누수0, (f) 기존 established lone/mass reconnect 계약 보존이다. phase 로그를 보충할 때는 dial/TLS/HTTP-upgrade/receive 구분·attempt/시간·shard/generation·오류 enum만 남기고 URL/IP·토큰·응답 body를 공개하지 않는다.

## 재기동/07:55 관측 인수 계획

승인된 구현·배포 담당이 실제 수리이미지 revision/imageID와1000ms/60 적용을 확인한 다음 **그 새 container 기동시각부터10분** 같은 collector로 관측한다. host identity 적용시각 및 local pending/error와 외부 dial/read 실패를 분리하고, 모든 소켓의 연결·구독목표/ACK·세대별 변화를 함께 보존한다. 예전57/57 한 표본 또는 init.streaming을 전구간 오류0로 바꾸지 않는다. 첫 local-boundary 수리만으로 오류0이 아니면 남은 phase별 오류에서 다음 좁은 원인을 취합한다.

N9-11은 별도 실제07:55 KST rebuild를 관측해 재연결 완료시각과08:00:00 직전/직후 bracket, **유일 국장 socket ID22개 전부 연결 및 각 expected subscription 완료**를 확인해야 한다. 이 야간cold-start122초/264초 수치를 다음07:55 완료시각으로 대체하지 않는다. 이미 예약된 관측 timer를 본 분석에서 변경하거나 재기동하지 않았다.

이번 분석의 운영 재시작·env/방화벽수정·broker호출·제품수리·전체검사·배포 게이트는 모두0/미실행이다. root가 요청 whitelist만 추가 수집했으며 본 검수자는 고정 JSON만 인수했다. 요청 범위의 원인 분리는 종료하고 실제 수리·검수·새 기동 관측을 후속으로 남긴다.
