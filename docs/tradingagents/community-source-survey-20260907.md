# 미장 커뮤니티 정서 소스 조사 (2026-09-07 새벽, Claude 정리)

> 레딧이 이 네트워크에서 막힌 뒤(API 키 승인 대기) "무엇으로 커뮤니티 정서를 볼 것인가"를 제미나이 조사 → Claude 실측 → 아스트라 코드 분석 순으로 본 결과. **결정 없음 · 계획 아님** — 아침에 읽고 결정하기 위한 메모. 실측은 전부 이 집 네트워크(KT 가정용 IP)에서 했다.

## 한 줄 결론
- **지금 바로 되는 것**: Stocktwits(운영 중) + Stocktwits **일간 강세/약세 게이지**(아직 안 씀), Yahoo Finance Conversations(크롬 위장 필요), TradingView 아이디어 부스트 수, Public.com 매수/매도 비율(값 의심), Elite Trader RSS(활동 적음).
- **안 되는 것**: Reddit(IP 차단), X(무료 읽기 0), Seeking Alpha 댓글(API 404·약관 금지), Bogleheads(종목 분류 없음).
- **조건부**: eToro(공식 키 발급하면), InvestorsHub(크롬 위장으로 열리지만 챌린지 회피 성격·약관).
- 레딧을 **통째로 대체하는 곳은 없다.** Stocktwits 가 현역이고, 레딧 키가 오면 정공법으로 붙인다.

## 표 — 10곳
| 커뮤니티 | 이 집에서 되나(실측) | 기계가 뽑을 수 있는 것 | 약관 | 판정 |
|---|---|---|---|---|
| **Stocktwits** | 일반 요청 403, **크롬 위장(curl_cffi) 200** — 우리 수집기가 이미 이 경로, 5월 이후 저장 번들 24/24 성공 | 메시지 30건+강세/약세 라벨, **`symbols/<티커>/sentiment.json` 일간 게이지**(NVDA 강세 80%·약세 20%) | 자동 수집 금지 조항 있음(선례로 쓰는 중) | ◎ 게이지만 추가하면 됨 |
| **Yahoo Finance Conversations** | 크롬 위장 + GraphQL POST(`yfc-server-query.finance.yahoo.com`) 200 | 글 본문·시각·추천수 | 자동 수집 금지 | ○ 접근 OK, **글 양이 얇은지** 확인 필요(NVDA 최신 글이 7월 스팸성) |
| **TradingView 아이디어** | 일반 요청 200 | **부스트 수**는 잡힘. 제목·롱/숏 방향은 서버 HTML 에 구조화돼 있지 않음(제미나이 주장 미확인) | 자동 수집 제한 | △ 추가 조사 |
| **Public.com** | 일반 요청 200 | `buySellRatio` — 값이 50/50 고정으로 보임 | 자동 추출 금지 | △ 값 신뢰 의심 |
| **Elite Trader** | RSS 200 | 스레드 제목·시각. 최근 글이 "2024 Stock Picks" 류 | 완화 | △ 활동 적음 |
| **InvestorsHub** | 일반 403(Cloudflare 챌린지), **크롬 위장 200**(제미나이는 "위장도 403"이라 했는데 틀림) | 미분석 | 자동 수집 금지 | △ 소형주 투기 심리엔 유일하지만 회피 성격 |
| **Seeking Alpha** | 종목 RSS 200(제목만) / 댓글 API 404 / 페이지는 위장 시 200 | 헤드라인만(Google 뉴스와 중복) | **약관 원문 확인: 로봇·스크래핑·데이터마이닝 금지** | ✗ 댓글 정서 불가 |
| **Bogleheads** | 피드 200 | 티커 분류 없음 | 완화 | ✗ 종목 정서엔 무용 |
| **eToro** | public-api 401, 개발자 포털 살아 있음 | 공식 키 받으면 소셜 피드 | 공식 API 는 허용 | 조건부 |
| **X(FinTwit)** | 미시험 — 무료 읽기 0건, Nitter 사망(제미나이 단서) | — | 금지 | ✗ |

## 레딧 자체를 가져올 방법(같은 날 실측)
- `www.reddit.com` 익명 JSON: 403 차단 페이지(호스트·컨테이너·크롬 위장 전부). `old.reddit.com`: 로그인 페이지로 돌려보냄. RSS: 1건 뒤 429. ID/PW 만으로는 불가(토큰 발급에 앱 ID 필수 — Reddit OAuth 문서 확인).
- **arctic-shift**(Pushshift 후속 공개 아카이브): 200, r/stocks 최신 글이 30초 전, 제목·본문·점수·댓글 수·업보트 비율 있음. 제3자 아카이브라 한도·지속성 미공표. "무인증 경로를 승인 우회로 쓰지 않는다"(8/28 결정)와 같은 성격인지는 사용자 판단.
- 공식 API 키(8/28 신청)가 정공법. 참조 레포 reddit-mcp-server 는 키 없이는 우리보다 나은 게 없고, 키가 오면 인증 방식만 Python 에 흡수하는 게 낫다(아스트라 분석 `docs/jobs/archive/reddit-mcp-analysis-20260906/astra.md`).

## 원본 TradingAgents 는 레딧을 어떻게 긁나 (2026-09-07 09:30, Opus·아스트라 병렬 분석 → Claude 대조)
- 원본(`a33fd4c`)도 **키 없는 공개 RSS 한 가지**(우리 포크와 같은 코드 — 3-way 병합으로 받아옴). JSON 403 → RSS 후퇴(`3543e53`), 429 백오프(`eeb84aa`). PRAW/API 키 수집기는 **원본 역사에 없음**(`git log -S'import praw'` 0건).
- 초기판(2025-06)의 사전 다운로드 JSONL 로더(`reddit_data/{global_news,company_news}/*.jsonl`)는 2026-02 삭제. **생성 스크립트·샘플 데이터 0건**(원작자 개인 캐시 경로).
- 이식 가치: ① 포크 고유의 룩어헤드 날짜 창 필터가 운영 경로(`context-service …/us_reddit.py`)엔 빠져 있음(TA 사본에만) → 소형 수정 ② 옛 JSONL 로더의 스키마·UTC 날짜 선택은 외부 사본(arctic-shift)으로 JSONL 을 공급할 때 재사용 가능 — 8/28 "무인증 우회 금지" 결정과의 정합은 사용자 판단.
- 원문: `docs/jobs/archive/reddit-upstream-analysis-20260907/{opus,astra}.md`.

## 펀더멘탈 축(같은 날 실측, 참고)
- 키 없이: SEC EDGAR(companyfacts 503개 항목·전문검색) · Google 뉴스 RSS(US/KR) · HN Algolia(대형 기술주만) · ApeWisdom(797 티커 언급수, 글 없음).
- 보유 키: Finnhub 애널리스트 추천·실적 서프라이즈·내부자 감성·지표 50종(소셜/뉴스 감성은 유료 403) · OpenDART 공시.
- 우리 SEC 처리 현황: 약 40개 항목 정리 + QoQ/YoY 성장률까지는 함. **비율 지표(이익률·ROE·부채비율·FCF)는 직접 계산하지 않고 Finnhub 값을 씀.**

## 공통 주의
- 크롬 위장(curl_cffi)에 기대는 소스는 Cloudflare 지문 갱신 때 한꺼번에 깨진다 → 소스마다 "없음" 상태 계약 필수(Stocktwits 어댑터 규약).
- 원본 파일: 제미나이 조사·Claude 검증본은 세션 작업 폴더(`gemini-community-out.md`, `community-VERIFIED-20260907.md`), 아스트라 코드 분석은 `docs/jobs/archive/community-analysis-20260907/astra.md`(완료 시).

## 아스트라 코드 분석 결과 (01:22 완료, 원문 `docs/jobs/archive/community-analysis-20260907/astra.md` 65 KB)

**우선순위 — "비용 대비 값어치" 순, 단 셋 다 조건부**
| 순위 | 무엇 | 왜 | 투입 전 조건 |
|---|---|---|---|
| 1 | **Stocktwits 일간 강세/약세 게이지 추가** | 새 사이트가 아니라 지금 쓰는 소스의 보강 — 종목 매핑·크롬 위장·포맷터·운영 선례를 그대로 재사용, 라벨 기반이라 방향이 명확 | 게이지 fixture 완비, 메시지 표본과 게이지의 분모·기준일 분리, 게이지만 실패해도 메시지 경로는 살리기, 과거(백테스트) 사용 금지 |
| 2 | **Yahoo Conversations 제한 도입 후보** | 종목별 JSON(본문·시각·추천수)이 확인돼 HTML 파싱보다 코드가 적음 | **최근 창에 스팸 아닌 종목 관련 글이 실제로 있는지 먼저 확인** — 지금 확보한 NVDA 표본은 7월 스팸 1건 + null 이라 유효 최신 정서 0건. null/GraphQL 오류/얇은 풀 처리 계약 |
| 3 | Elite Trader RSS 선택적 보조 | 일반 RSS 라 크롬 지문 의존 없음, 파서 작음 | 제목뿐이라 방향 판정 불가·활동 적음 → 기대효용 작음. "새 소스 3개 즉시 추가" 기준이면 **자료가 그 수를 못 채운다**(숫자 맞추려고 Public 고정값·TradingView 부스트를 올리지 않음) |

**기각·보류(재개 조건)**: Seeking Alpha 댓글 — 댓글 엔드포인트·권한 자체가 없음(RSS 헤드라인 용도로 바꾸면 별도 검토) / Bogleheads — ETF·자산배분 범위로만 / Public.com — 50/50 고정값 원인 규명 전 금지, "플랫폼 거래행동 지표"로 유형 분리 / TradingView·iHub — 실제 내용(제목·본문·방향·시각) fixture 확보 전 보류 / X·eToro — 공식 읽기 권한이 있어야 함.

**코드 쪽에서 미리 못박아야 할 것(SOL 착수 전)**: ① 소스마다 "없음/실패/얇음" 을 문자열이 아니라 구조 상태로도 내보내기(현행은 `<… unavailable>` 문자열과 패널 상태가 다름) ② 크롬 지문·한도·예산을 소스별로 분리(하나 깨져도 나머지 유지) ③ 티커 매핑·시간대(UTC 보관, 시장 존 표시)·백테스트 look-ahead 창 ④ context-service secret allowlist·번들 TTL·스레드풀 배선.

**프롬프트 쪽**: 현행 감성 프롬프트가 "세 소스(뉴스·Stocktwits·Reddit)" 를 고정으로 전제하고, 신뢰도 스키마가 "하나라도 5건 미만이면 low / 셋 다 있으면 high" 라 — 소스를 더하면 얇은 RSS 하나가 늘 low 를 만들거나 3개만으로 high 가 나올 수 있음. 소스 추가 전에 **실제 제공된 소스만** 세도록 프롬프트·스키마 지시를 같이 고쳐야 함. engagement(추천·댓글 수)는 "관심도"이지 "방향"이 아니며 플랫폼 간 숫자 합산 금지 — 보수적 가중 초안은 원문 §4.2.
