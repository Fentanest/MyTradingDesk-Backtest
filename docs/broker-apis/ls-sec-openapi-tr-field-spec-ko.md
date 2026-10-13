# LS증권 OpenAPI 전체 TR 필드 명세 (자동 추출)

> **2026-06-30 Claude — LS 포털 백엔드 JSON 전수 추출.** `GET /api/apis/public?size=100`(41그룹) → `/api/apis/guide/tr/{group_id}`(TR목록) → `/api/apis/guide/tr/property/{tr_id}`(필드명세). 총 **41그룹·364 TR·16,141 필드**. 코드 레전드 형식은 `코드@의미`. 타입은 LS `property_type` 코드 매핑(A0001=String·A0002=Array·A0003=Object·A0004=Number·A0005=Object Array). 원본 raw JSON [`./ls-sec-openapi-tr-field-spec.json`](./ls-sec-openapi-tr-field-spec.json)(도커 제외). 업종 차트 신규 TR(t8408/09/29)·구 TR 폐지는 [구조서](./ls-sec-openapi-structure-and-functional-spec-ko.md) 참조.
>
> **2026-08-10 Claude — 해외주식·부속 TR 29종 포털 라이브 재수집 전수 대조.** 시세(g3101/g3102/g3104/g3106/g3190)·실시간(AS0~AS4/GSC/GSH)·주문(COSAT00301/COSAT00311/COSMT00300/COSAT00400)·계좌(COSAQ00102/COSAQ01400/COSOQ00201/COSOQ02701)·차트(g3103/g3202/g3203/g3204)·부속(JIF/MK2/CUR/t3518/t3521)의 전 필드·전 설명문을 포털 백엔드에서 재수집해 본 문서와 대조 — 필드명·한글명·필수·타입·길이·설명 및 URL·유량(초당 건수) 전부 일치 확인(기존 章 배치 그대로, 신규 필드표 추가 불요). 유일한 실차이는 COSAT00400 요청 3필드(TrxTpCode/OrdprcPtnCode/RsvOrdCndiCode)의 코드값 설명으로, 해당 절에 정정 주석으로 명시. JIF `jangubun`(9:미국주식 포함)·`jstatus` 코드표는 원본과 일치하며 주간거래(데이타임) 전용 장상태 코드는 포털 원본에도 부재.


## [선물/옵션] 시세 — `/futureoption/market-data` (30 TR)

### t2111 · 선물/옵션현재가(시세)조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2111InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 단축코드 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t2111OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 9.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `change` | 전일대비 | Y | Number | 9.2 |  |
| `jnilclose` | 전일종가 | Y | Number | 9.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `mgjv` | 미결제량 | Y | Number | 8 |  |
| `mgjvdiff` | 미결제증감 | Y | Number | 8 |  |
| `open` | 시가 | Y | Number | 9.2 |  |
| `high` | 고가 | Y | Number | 9.2 |  |
| `low` | 저가 | Y | Number | 9.2 |  |
| `uplmtprice` | 상한가 | Y | Number | 9.2 |  |
| `dnlmtprice` | 하한가 | Y | Number | 9.2 |  |
| `high52w` | 52최고가 | Y | Number | 9.2 |  |
| `low52w` | 52최저가 | Y | Number | 9.2 |  |
| `basis` | 베이시스 | Y | Number | 9.2 |  |
| `recprice` | 기준가 | Y | Number | 9.2 |  |
| `theoryprice` | 이론가 | Y | Number | 9.2 |  |
| `glyl` | 괴리율 | Y | Number | 6.3 |  |
| `cbhprice` | CB상한가 | Y | Number | 9.2 |  |
| `cblprice` | CB하한가 | Y | Number | 9.2 |  |
| `lastmonth` | 만기일 | Y | String | 8 |  |
| `jandatecnt` | 잔여일 | Y | Number | 8 |  |
| `pricejisu` | 종합지수 | Y | Number | 9.2 |  |
| `jisusign` | 종합지수전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `jisuchange` | 종합지수전일대비 | Y | Number | 9.2 |  |
| `jisudiff` | 종합지수등락율 | Y | Number | 6.2 |  |
| `kospijisu` | KOSPI200지수 | Y | Number | 9.2 |  |
| `kospisign` | KOSPI200전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `kospichange` | KOSPI200전일대비 | Y | Number | 9.2 |  |
| `kospidiff` | KOSPI200등락율 | Y | Number | 6.2 |  |
| `listhprice` | 상장최고가 | Y | Number | 9.2 |  |
| `listlprice` | 상장최저가 | Y | Number | 9.2 |  |
| `delt` | 델타 | Y | Number | 6.4 |  |
| `gama` | 감마 | Y | Number | 6.4 |  |
| `ceta` | 세타 | Y | Number | 6.4 |  |
| `vega` | 베가 | Y | Number | 6.4 |  |
| `rhox` | 로우 | Y | Number | 6.4 |  |
| `gmprice` | 근월물현재가 | Y | Number | 9.2 |  |
| `gmsign` | 근월물전일대비구분 | Y | String | 1 |  |
| `gmchange` | 근월물전일대비 | Y | Number | 9.2 |  |
| `gmdiff` | 근월물등락율 | Y | Number | 6.2 |  |
| `theorypriceg` | 이론가 | Y | Number | 9.2 |  |
| `histimpv` | 역사적변동성 | Y | Number | 6.2 |  |
| `impv` | 내재변동성 | Y | Number | 6.2 |  |
| `sbasis` | 시장BASIS | Y | Number | 9.2 |  |
| `ibasis` | 이론BASIS | Y | Number | 9.2 |  |
| `gmfutcode` | 근월물종목코드 | Y | String | 8 |  |
| `actprice` | 행사가 | Y | Number | 6.2 |  |
| `greeks_time` | 거래소민감도수신시간 | Y | String | 6 |  |
| `greeks_confirm` | 거래소민감도확정여부 | Y | String | 8 |  |
| `danhochk` | 단일가호가여부 | Y | String | 1 |  |
| `yeprice` | 예상체결가 | Y | Number | 9.2 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 1 |  |
| `jnilychange` | 예상체결가전일종가대비 | Y | Number | 9.2 |  |
| `jnilydrate` | 예상체결가전일종가등락율	 | Y | Number | 6.2 |  |
| `alloc_gubun` | 배분구분(1:배분개시2:배분해제0:미발생) | Y | String | 1 |  |
| `bjandatecnt` | 잔여일(영업일) | Y | Number | 8 |  |
| `focode` | 종목코드 | Y | String | 8 |  |
| `dy_gubun` | 실시간가격제한여부(0:대상아님1:적용중2:미적용중3:일시해제)	 | Y | String | 1 |  |
| `dy_uplmtprice` | 실시간상한가 | Y | Number | 9.2 |  |
| `dy_dnlmtprice` | 실시간하한가 | Y | Number | 9.2 |  |
| `updnstep_gubun` | 가격제한폭확대(0:미확대1:확대2:대상아님) | Y | String | 1 |  |
| `upstep` | 상한적용단계 | Y | String | 2 |  |
| `dnstep` | 하한적용단계 | Y | String | 2 |  |
| `uplmtprice_3rd` | 3단계상한가 | Y | Number | 9.2 |  |
| `dnlmtprice_3rd` | 3단계하한가 | Y | Number | 9.2 |  |
| `expct_ccls_q` | 예상체결수량 | Y | Number | 9 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t2112 · 선물/옵션현재가호가조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2112InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2112OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 9.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 / 2:상승 / 3:보합 / 4:하한 / 5:하락 |
| `change` | 전일대비 | Y | Number | 9.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `stimeqrt` | 거래량전일동시간비율 | Y | Number | 6.2 |  |
| `jnilclose` | 전일종가 | Y | Number | 9.2 |  |
| `offerho1` | 매도호가1 | Y | Number | 9.2 |  |
| `bidho1` | 매수호가1 | Y | Number | 9.2 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 8 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 8 |  |
| `dcnt1` | 매도호가건수1 | Y | Number | 8 |  |
| `scnt1` | 매수호가건수1 | Y | Number | 8 |  |
| `offerho2` | 매도호가2 | Y | Number | 9.2 |  |
| `bidho2` | 매수호가2 | Y | Number | 9.2 |  |
| `offerrem2` | 매도호가수량2 | Y | Number | 8 |  |
| `bidrem2` | 매수호가수량2 | Y | Number | 8 |  |
| `dcnt2` | 매도호가건수2 | Y | Number | 8 |  |
| `scnt2` | 매수호가건수2 | Y | Number | 8 |  |
| `offerho3` | 매도호가3 | Y | Number | 9.2 |  |
| `bidho3` | 매수호가3 | Y | Number | 9.2 |  |
| `offerrem3` | 매도호가수량3 | Y | Number | 8 |  |
| `bidrem3` | 매수호가수량3 | Y | Number | 8 |  |
| `dcnt3` | 매도호가건수3 | Y | Number | 8 |  |
| `scnt3` | 매수호가건수3 | Y | Number | 8 |  |
| `offerho4` | 매도호가4 | Y | Number | 9.2 |  |
| `bidho4` | 매수호가4 | Y | Number | 9.2 |  |
| `offerrem4` | 매도호가수량4 | Y | Number | 8 |  |
| `bidrem4` | 매수호가수량4 | Y | Number | 8 |  |
| `dcnt4` | 매도호가건수4 | Y | Number | 8 |  |
| `scnt4` | 매수호가건수4 | Y | Number | 8 |  |
| `offerho5` | 매도호가5 | Y | Number | 9.2 |  |
| `bidho5` | 매수호가5 | Y | Number | 9.2 |  |
| `offerrem5` | 매도호가수량5 | Y | Number | 8 |  |
| `bidrem5` | 매수호가수량5 | Y | Number | 8 |  |
| `dcnt5` | 매도호가건수5 | Y | Number | 8 |  |
| `scnt5` | 매수호가건수5 | Y | Number | 8 |  |
| `dvol` | 매도호가총수량 | Y | Number | 8 |  |
| `svol` | 매수호가총수량 | Y | Number | 8 |  |
| `toffernum` | 총매도호가건수 | Y | Number | 8 |  |
| `tbidnum` | 총매수호가건수 | Y | Number | 8 |  |
| `time` | 수신시간 | Y | String | 6 |  |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t2106 · 선물/옵션현재가시세메모  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2106InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `code` | 종목코드 | Y | String | 8 |  |
| `nrec` | 건수 | Y | String | 2 | t2106InBlock1 의 개수 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |

**t2106InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `indx` | 인덱스 | Y | String | 1 | t2106InBlock1 의 Occurs 순서(0부터 시작) |
| `gubn` | 조건구분 | Y | String | 1 | 1:시세 2:최고저가 3:Pivot 4:이동평균선 |
| `dat1` | 데이타1 | Y | String | 1 | 1:시가 2:고가 3:저가 4:가중평균가 |
| `dat2` | 데이타2 | Y | String | 8 | 1:당일 2:전일 |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2106OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `nrec` | 출력건수 | Y | String | 2 | t2106OutBlock1 의 개수 |

**t2106OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `indx` | 인덱스 | Y | String | 1 | t2106InBlock1 의 indx와 동일 |
| `gubn` | 조건구분 | Y | String | 1 | 1:시세 2:최고저가 3:Pivot 4:이동평균선 t2106InBlock1의 gubn과 동일 |
| `vals` | 출력값 | Y | String | 8 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t2212 · 선물옵션시간대별체결조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2212InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 단축코드 | Y | String | 8 |  |
| `cvolume` | 특이거래량 | Y | Number | 12 | 체결수량 >= cvolume |
| `stime` | 시작시간 | Y | String | 4 | 체결시간 >= stime(hhmm) / |
| `etime` | 종료시간 | Y | String | 4 | 체결시간 <= etime(hhmm) / |
| `cts_time` | 시간CTS | Y | String | 10 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2212OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_time` | 시간CTS | Y | String | 10 | 연속조회키 / 연속 조회시 이 값을 InBlock의 cts_time 필드에 넣어준다. |

**t2212OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 9.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 9.2 |  |
| `cvolume` | 체결수량 | Y | Number | 8 |  |
| `chdegree` | 체결강도 | Y | Number | 8.2 |  |
| `offerho` | 매도호가 | Y | Number | 9.2 |  |
| `bidho` | 매수호가 | Y | Number | 9.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `openyak` | 미결수량 | Y | Number | 8 |  |
| `jnilopenupdn` | 미결전일증감 | Y | Number | 8 |  |
| `ibasis` | 이론BASIS | Y | Number | 9.2 |  |
| `sbasis` | 시장BASIS | Y | Number | 9.2 |  |
| `kasis` | 괴리율 | Y | Number | 6.2 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `j_openupdn` | 미결직전증감 | Y | Number | 8 |  |
| `n_msvolume` | 누적매수체결량 | Y | Number | 12 |  |
| `n_mdvolume` | 누적매도체결량 | Y | Number | 12 |  |
| `s_msvolume` | 누적순매수체결량 | Y | Number | 12 |  |
| `n_mschecnt` | 누적매수체결건수 | Y | Number | 8 |  |
| `n_mdchecnt` | 누적매도체결건수 | Y | Number | 8 |  |
| `s_mschecnt` | 누적순매수체결건수 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t2214 · 기간별주가  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2214InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `futcheck` | 선물최근월물 | Y | String | 1 | 0:default / 1:최근월물만연결 |
| `date` | 날짜 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 date 값으로 설정 |
| `cts_code` | CTS종목코드 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_code 값으로 설정 |
| `lastdate` | 전종목만기일 | Y | String | 8 |  |
| `cnt` | 조회요청건수 | Y | Object | 3 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2214OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 날짜 | Y | String | 8 | 연속조회키 / 연속 조회시 이 값을 InBlock의 date 필드에 넣어준다. |
| `cts_code` | CTS종목코드 | Y | String | 8 | 연속조회키 / 연속 조회시 이 값을 InBlock의 cts_code 필드에 넣어준다. |
| `lastdate` | 전종목만기일 | Y | String | 8 |  |
| `nowfutyn` | 최근월선물여부 | Y | String | 1 |  |

**t2214OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 9.2 |  |
| `high` | 고가 | Y | Number | 9.2 |  |
| `low` | 저가 | Y | Number | 9.2 |  |
| `close` | 종가 | Y | Number | 9.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 / 2:상승 / 3:보합 / 4:하한 / 5:하락 |
| `change` | 전일대비 | Y | Number | 9.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `diff_vol` | 거래증가율 | Y | Number | 10.2 |  |
| `openyak` | 미결수량 | Y | Number | 8 |  |
| `openyakupdn` | 미결증감 | Y | Number | 8 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t2210 · 선물옵션시간대별체결조회(단일출력용)  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2210InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 단축코드 | Y | String | 8 |  |
| `cvolume` | 특이거래량 | Y | Number | 12 | 체결수량 >= cvolume |
| `stime` | 시작시간 | Y | String | 4 | 체결시간 >= stime(hhmm) |
| `etime` | 종료시간 | Y | String | 4 | 체결시간 <= etime(hhmm) |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2210OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mdvolume` | 매도체결수량 | Y | Number | 8 |  |
| `mdchecnt` | 매도체결건수 | Y | Number | 8 |  |
| `msvolume` | 매수체결수량 | Y | Number | 8 |  |
| `mschecnt` | 매수체결건수 | Y | Number | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t2301 · 옵션전광판  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2301InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `yyyymm` | 월물 | Y | String | 6 | ex) 미니,정규 : '200604' 위클리 : 'W1 ' |
| `gubun` | 미니구분(M:미니G:정규) | Y | String | 1 | M: 미니 G: 정규 W: 위클리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2301OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `histimpv` | 역사적변동성 | Y | Number | 4 |  |
| `jandatecnt` | 옵션잔존일 | Y | Number | 4 |  |
| `cimpv` | 콜옵션대표IV | Y | Number | 6.3 |  |
| `pimpv` | 풋옵션대표IV | Y | Number | 6.3 |  |
| `gmprice` | 근월물현재가 | Y | Number | 6.2 |  |
| `gmsign` | 근월물전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `gmchange` | 근월물전일대비 | Y | Number | 6.2 |  |
| `gmdiff` | 근월물등락율 | Y | Number | 6.2 |  |
| `gmvolume` | 근월물거래량 | Y | Number | 12 |  |
| `gmshcode` | 근월물선물코드 | Y | String | 8 |  |

**t2301OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `actprice` | 행사가 | Y | Number | 6.2 |  |
| `optcode` | 콜옵션코드 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `iv` | IV | Y | Number | 6.2 |  |
| `mgjv` | 미결제약정 | Y | Number | 12 |  |
| `mgjvupdn` | 미결제약정증감 | Y | Number | 12 |  |
| `offerho1` | 매도호가 | Y | Number | 6.2 |  |
| `bidho1` | 매수호가 | Y | Number | 6.2 |  |
| `cvolume` | 체결량 | Y | Number | 12 |  |
| `delt` | 델타 | Y | Number | 6.4 |  |
| `gama` | 감마 | Y | Number | 6.4 |  |
| `vega` | 베가 | Y | Number | 6.4 |  |
| `ceta` | 쎄타 | Y | Number | 6.4 |  |
| `rhox` | 로우 | Y | Number | 6.4 |  |
| `theoryprice` | 이론가 | Y | Number | 6.2 |  |
| `impv` | 내재가치 | Y | Number | 6.2 |  |
| `timevl` | 시간가치 | Y | Number | 6.2 |  |
| `jvolume` | 잔고수량 | Y | Number | 12 |  |
| `parpl` | 평가손익 | Y | Number | 12 |  |
| `jngo` | 청산가능수량 | Y | Number | 6 |  |
| `offerrem1` | 매도잔량 | Y | Number | 12 |  |
| `bidrem1` | 매수잔량 | Y | Number | 12 |  |
| `open` | 시가 | Y | Number | 6.2 |  |
| `high` | 고가 | Y | Number | 6.2 |  |
| `low` | 저가 | Y | Number | 6.2 |  |
| `atmgubun` | ATM구분 | Y | String | 1 | 0:선물 1:ATM 2:ITM 3:OTM |
| `jisuconv` | 지수환산 | Y | Number | 6.2 |  |
| `value` | 거래대금 | Y | Number | 12 |  |

**t2301OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `actprice` | 행사가 | Y | Number | 6.2 |  |
| `optcode` | 풋옵션코드 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `iv` | IV | Y | Number | 6.2 |  |
| `mgjv` | 미결제약정 | Y | Number | 12 |  |
| `mgjvupdn` | 미결제약정증감 | Y | Number | 12 |  |
| `offerho1` | 매도호가 | Y | Number | 6.2 |  |
| `bidho1` | 매수호가 | Y | Number | 6.2 |  |
| `cvolume` | 체결량 | Y | Number | 12 |  |
| `delt` | 델타 | Y | Number | 6.4 |  |
| `gama` | 감마 | Y | Number | 6.4 |  |
| `vega` | 베가 | Y | Number | 6.4 |  |
| `ceta` | 쎄타 | Y | Number | 6.4 |  |
| `rhox` | 로우 | Y | Number | 6.4 |  |
| `theoryprice` | 이론가 | Y | Number | 6.2 |  |
| `impv` | 내재가치 | Y | Number | 6.2 |  |
| `timevl` | 시간가치 | Y | Number | 6.2 |  |
| `jvolume` | 잔고수량 | Y | Number | 12 |  |
| `parpl` | 평가손익 | Y | Number | 12 |  |
| `jngo` | 청산가능수량 | Y | Number | 6 |  |
| `offerrem1` | 매도잔량 | Y | Number | 12 |  |
| `bidrem1` | 매수잔량 | Y | Number | 12 |  |
| `open` | 시가 | Y | Number | 6.2 |  |
| `high` | 고가 | Y | Number | 6.2 |  |
| `low` | 저가 | Y | Number | 6.2 |  |
| `atmgubun` | ATM구분 | Y | String | 1 | 0:선물 1:ATM 2:ITM 3:OTM |
| `jisuconv` | 지수환산 | Y | Number | 6.2 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t2407 · 선물옵션호가잔량비율챠트  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2407InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 단축코드 | Y | String | 8 |  |
| `bgubun` | 분구분 | Y | String | 1 | 0:30초 / 1:분 |
| `nmin` | N분 | Y | Object | 2 | bgubun = 1 인 경우 N분 입력값 |
| `etime` | 종료시간 | Y | String | 4 | etime 이전 시간대를 조회함 |
| `hgubun` | 호가구분 | Y | String | 1 | 0@총 호가잔량 / 1@1차 호가잔량 / 2@2차 호가잔량 / 3@3차 호가잔량 / 4@4차 호가잔량 / 5@5차 호가잔량 |
| `cnt` | 조회건수 | Y | Object | 3 |  |
| `cts_time` | 시간CTS | Y | String | 6 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2407OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mdvolume` | 매도체결수량 | Y | Number | 12 |  |
| `mdchecnt` | 매도체결건수 | Y | Number | 8 |  |
| `msvolume` | 매수체결수량 | Y | Number | 12 |  |
| `mschecnt` | 매수체결건수 | Y | Number | 8 |  |
| `cts_time` | 시간CTS | Y | String | 6 | 연속조회키 / 연속 조회시 이 값을 InBlock의 cts_time 필드에 넣어준다. |

**t2407OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 6 |  |
| `price` | 현재가 | Y | Number | 9.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 / 2:상승 / 3:보합 / 4:하한 / 5:하락 |
| `change` | 전일대비 | Y | Number | 9.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `cvolume` | 체결수량 | Y | Number | 8 |  |
| `offerho1` | 매도1호가 | Y | Number | 9.2 |  |
| `bidho1` | 매수1호가 | Y | Number | 9.2 |  |
| `offerrem` | 매도수량 | Y | Number | 8 |  |
| `bidrem` | 매수수량 | Y | Number | 8 |  |
| `offercnt` | 매도건수 | Y | Number | 8 |  |
| `bidcnt` | 매수건수 | Y | Number | 8 |  |
| `c_offerrem` | 매도증감수량 | Y | Number | 8 |  |
| `c_bidrem` | 매수증감수량 | Y | Number | 8 |  |
| `c_offercnt` | 매도증감건수 | Y | Number | 8 |  |
| `c_bidcnt` | 매수증감건수 | Y | Number | 8 |  |
| `r_bidrem` | 매수수량비율 | Y | Number | 6.2 |  |
| `r_bidcnt` | 매수건수비율 | Y | Number | 6.2 |  |
| `r_sign` | 매수비율구분 | Y | String | 1 | 2:매수수량비율 > 100 / 5:매수수량비율 <= 100 |
| `date` | 일자 | Y | Object | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t2424 · 미결제약정추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2424InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 종목코드 | Y | String | 8 |  |
| `bdgubun` | 분일구분 | Y | String | 1 | 0:30초 / 1:분 / 2:일 |
| `nmin` | N분 | Y | Object | 3 | t2424InBlock.bdgubun 이 1인 경우 N분 |
| `tcgubun` | 당일연결구분 | Y | String | 1 | 0:전체 / 1:당일 |
| `cnt` | 조회건수 | Y | Object | 4 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2424OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `price` | 현재가 | Y | Number | 9.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 / 2:상승 / 3:보합 / 4:하한 / 5:하락 |
| `change` | 전일대비 | Y | Number | 9.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결수량 | Y | Number | 8 |  |
| `volume` | 누적거래량 | Y | Number | 15 |  |
| `openyak` | 미결제수량 | Y | Number | 8 |  |

**t2424OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `dt` | 일자시간 | Y | String | 14 |  |
| `open` | 시가 | Y | Number | 9.2 |  |
| `high` | 고가 | Y | Number | 9.2 |  |
| `low` | 저가 | Y | Number | 9.2 |  |
| `close` | 종가 | Y | Number | 9.2 |  |
| `openopenyak` | 미결제시량 | Y | Number | 8 |  |
| `highopenyak` | 미결제고량 | Y | Number | 8 |  |
| `lowopenyak` | 미결제저량 | Y | Number | 8 |  |
| `closeopenyak` | 미결제종량 | Y | Number | 8 |  |
| `openupdn` | 미결증감 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t2522 · 주식선물기초자산조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2522InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dummy` | Dummy | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2522OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cnt` | 건수 | Y | Number | 5 |  |

**t2522OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `bsc_asts_nm` | 기초자산명 | Y | String | 40 |  |
| `bsc_asts_is_cd` | 기초자산종목코드 | Y | String | 6 |  |
| `bsc_asts_id` | 기초자산ID | Y | String | 3 |  |
| `nmc_is_shrt_cd` | 최근월물종목코드 | Y | String | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8401 · 주식선물마스터조회(API용)  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8401InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dummy` | Dummy | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8401OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `basecode` | 기초자산코드 | Y | String | 9 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8402 · 주식선물현재가조회(API용)  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8402InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 단축코드 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8402OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `jnilclose` | 전일종가 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `stimeqrt` | 거래량전일동시간비율 | Y | Number | 6.2 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `mgjv` | 미결제량 | Y | Number | 8 |  |
| `mgjvdiff` | 미결제증감 | Y | Number | 8 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `uplmtprice` | 상한가 | Y | Number | 8 |  |
| `dnlmtprice` | 하한가 | Y | Number | 8 |  |
| `high52w` | 52최고가 | Y | Number | 8 |  |
| `low52w` | 52최저가 | Y | Number | 8 |  |
| `basis` | 베이시스 | Y | Number | 6.2 |  |
| `recprice` | 기준가 | Y | Number | 8 |  |
| `theoryprice` | 이론가 | Y | Number | 8 |  |
| `glyl` | 괴리율 | Y | Number | 6.3 |  |
| `lastmonth` | 만기일 | Y | String | 8 |  |
| `jandatecnt` | 잔여일 | Y | Number | 8 |  |
| `pricejisu` | 종합지수 | Y | Number | 10.2 |  |
| `jisusign` | 종합지수전일대비구분 | Y | String | 1 |  |
| `jisuchange` | 종합지수전일대비 | Y | Number | 10.2 |  |
| `jisudiff` | 종합지수등락율 | Y | Number | 6.2 |  |
| `kospijisu` | KOSPI200지수 | Y | Number | 10.2 |  |
| `kospisign` | KOSPI200전일대비구분 | Y | String | 1 |  |
| `kospichange` | KOSPI200전일대비 | Y | Number | 10.2 |  |
| `kospidiff` | KOSPI200등락율 | Y | Number | 6.2 |  |
| `listhprice` | 상장최고가 | Y | Number | 8 |  |
| `listlprice` | 상장최저가 | Y | Number | 8 |  |
| `delt` | 델타 | Y | Number | 6.4 |  |
| `gama` | 감마 | Y | Number | 6.4 |  |
| `ceta` | 세타 | Y | Number | 6.4 |  |
| `vega` | 베가 | Y | Number | 6.4 |  |
| `rhox` | 로우 | Y | Number | 6.4 |  |
| `gmprice` | 근월물현재가 | Y | Number | 8 |  |
| `gmsign` | 근월물전일대비구분 | Y | String | 1 |  |
| `gmchange` | 근월물전일대비 | Y | Number | 8 |  |
| `gmdiff` | 근월물등락율 | Y | Number | 6.2 |  |
| `theorypriceg` | 이론가 | Y | Number | 8 |  |
| `histimpv` | 역사적변동성 | Y | Number | 6.2 |  |
| `impv` | 내재변동성 | Y | Number | 6.2 |  |
| `sbasis` | 시장BASIS | Y | Number | 8 |  |
| `ibasis` | 이론BASIS | Y | Number | 8 |  |
| `gmfutcode` | 근월물종목코드 | Y | String | 8 |  |
| `actprice` | 행사가 | Y | Number | 8 |  |
| `shcode` | 기초자산단축코드 | Y | String | 6 |  |
| `basehname` | 기초자산한글명 | Y | String | 20 |  |
| `baseprice` | 기초자산현재가 | Y | Number | 8 |  |
| `basesign` | 기초자산현재가대비구분 | Y | String | 1 |  |
| `basechange` | 기초자산현재가전일대비 | Y | Number | 8 |  |
| `basediff` | 기초자산등락률 | Y | Number | 6.2 |  |
| `basevol` | 기초자산거래량 | Y | Number | 12 |  |
| `baseprevol` | 기초자산전일거래량 | Y | Number | 12 |  |
| `basebidprc` | 기초자산매수호가 | Y | Number | 9 |  |
| `baseaskprc` | 기초자산매도호가 | Y | Number | 9 |  |
| `basefornetbid` | 기초자산외국계회원사순매수 | Y | Number | 12 |  |
| `prodgrp` | 상품군 | Y | String | 20 |  |
| `mulcnt` | 승수 | Y | Number | 12.8 |  |
| `danhochk` | 단일가호가여부 | Y | String | 1 |  |
| `yeprice` | 예상체결가 | Y | Number | 8 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 1 |  |
| `jnilychange` | 예상체결가전일종가대비 | Y | Number | 8 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | Number | 6.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8403 · 주식선물호가조회(API용)  (초당 10)

_요청_

**t8403InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8403OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `stimeqrt` | 거래량전일동시간비율 | Y | Number | 6.2 |  |
| `jnilclose` | 전일종가 | Y | Number | 8 |  |
| `offerho1` | 매도호가1 | Y | Number | 8 |  |
| `bidho1` | 매수호가1 | Y | Number | 8 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 8 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 8 |  |
| `dcnt1` | 매도호가건수1 | Y | Number | 8 |  |
| `scnt1` | 매수호가건수1 | Y | Number | 8 |  |
| `offerho2` | 매도호가2 | Y | Number | 8 |  |
| `bidho2` | 매수호가2 | Y | Number | 8 |  |
| `offerrem2` | 매도호가수량2 | Y | Number | 8 |  |
| `bidrem2` | 매수호가수량2 | Y | Number | 8 |  |
| `dcnt2` | 매도호가건수2 | Y | Number | 8 |  |
| `scnt2` | 매수호가건수2 | Y | Number | 8 |  |
| `offerho3` | 매도호가3 | Y | Number | 8 |  |
| `bidho3` | 매수호가3 | Y | Number | 8 |  |
| `offerrem3` | 매도호가수량3 | Y | Number | 8 |  |
| `bidrem3` | 매수호가수량3 | Y | Number | 8 |  |
| `dcnt3` | 매도호가건수3 | Y | Number | 8 |  |
| `scnt3` | 매수호가건수3 | Y | Number | 8 |  |
| `offerho4` | 매도호가4 | Y | Number | 8 |  |
| `bidho4` | 매수호가4 | Y | Number | 8 |  |
| `offerrem4` | 매도호가수량4 | Y | Number | 8 |  |
| `bidrem4` | 매수호가수량4 | Y | Number | 8 |  |
| `dcnt4` | 매도호가건수4 | Y | Number | 8 |  |
| `scnt4` | 매수호가건수4 | Y | Number | 8 |  |
| `offerho5` | 매도호가5 | Y | Number | 8 |  |
| `bidho5` | 매수호가5 | Y | Number | 8 |  |
| `offerrem5` | 매도호가수량5 | Y | Number | 8 |  |
| `bidrem5` | 매수호가수량5 | Y | Number | 8 |  |
| `dcnt5` | 매도호가건수5 | Y | Number | 8 |  |
| `scnt5` | 매수호가건수5 | Y | Number | 8 |  |
| `offerho6` | 매도호가6 | Y | Number | 8 |  |
| `bidho6` | 매수호가6 | Y | Number | 8 |  |
| `offerrem6` | 매도호가수량6 | Y | Number | 8 |  |
| `bidrem6` | 매수호가수량6 | Y | Number | 8 |  |
| `dcnt6` | 매도호가건수6 | Y | Number | 8 |  |
| `scnt6` | 매수호가건수6 | Y | Number | 8 |  |
| `offerho7` | 매도호가7 | Y | Number | 8 |  |
| `bidho7` | 매수호가7 | Y | Number | 8 |  |
| `offerrem7` | 매도호가수량7 | Y | Number | 8 |  |
| `bidrem7` | 매수호가수량7 | Y | Number | 8 |  |
| `dcnt7` | 매도호가건수7 | Y | Number | 8 |  |
| `scnt7` | 매수호가건수7 | Y | Number | 8 |  |
| `offerho8` | 매도호가8 | Y | Number | 8 |  |
| `bidho8` | 매수호가8 | Y | Number | 8 |  |
| `offerrem8` | 매도호가수량8 | Y | Number | 8 |  |
| `bidrem8` | 매수호가수량8 | Y | Number | 8 |  |
| `dcnt8` | 매도호가건수8 | Y | Number | 8 |  |
| `scnt8` | 매수호가건수8 | Y | Number | 8 |  |
| `offerho9` | 매도호가9 | Y | Number | 8 |  |
| `bidho9` | 매수호가9 | Y | Number | 8 |  |
| `offerrem9` | 매도호가수량9 | Y | Number | 8 |  |
| `bidrem9` | 매수호가수량9 | Y | Number | 8 |  |
| `dcnt9` | 매도호가건수9 | Y | Number | 8 |  |
| `scnt9` | 매수호가건수9 | Y | Number | 8 |  |
| `offerho10` | 매도호가10 | Y | Number | 8 |  |
| `bidho10` | 매수호가10 | Y | Number | 8 |  |
| `offerrem10` | 매도호가수량10 | Y | Number | 8 |  |
| `bidrem10` | 매수호가수량10 | Y | Number | 8 |  |
| `dcnt10` | 매도호가건수10 | Y | Number | 8 |  |
| `scnt10` | 매수호가건수10 | Y | Number | 8 |  |
| `dvol` | 매도호가총수량 | Y | Number | 8 |  |
| `svol` | 매수호가총수량 | Y | Number | 8 |  |
| `toffernum` | 총매도호가건수 | Y | Number | 8 |  |
| `tbidnum` | 총매수호가건수 | Y | Number | 8 |  |
| `time` | 수신시간 | Y | String | 6 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8404 · 주식선물시간대별체결조회(API용)  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8404InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 단축코드 | Y | String | 8 |  |
| `cvolume` | 특이거래량 | Y | Number | 12 | 거래량 > 특이거래량 |
| `stime` | 시작시간 | Y | String | 4 | 장시작시간 이후 |
| `etime` | 종료시간 | Y | String | 4 | 장종료시간 이전 |
| `cts_time` | 시간CTS | Y | String | 10 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8404OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_time` | 시간CTS | Y | String | 10 | 연속조회키 연속 조회시 이 값을 InBlock의 cts_time 필드에 넣어준다. |

**t8404OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `change` | 전일대비 | Y | Number | 8 |  |
| `cvolume` | 체결수량 | Y | Number | 8 |  |
| `chdegree` | 체결강도 | Y | Number | 8.2 |  |
| `offerho` | 매도호가 | Y | Number | 8 |  |
| `bidho` | 매수호가 | Y | Number | 8 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `openyak` | 미결수량 | Y | Number | 8 |  |
| `jnilopenupdn` | 미결전일증감 | Y | Number | 8 |  |
| `ibasis` | 이론BASIS | Y | Number | 8 |  |
| `sbasis` | 시장BASIS | Y | Number | 8 |  |
| `kasis` | 괴리율 | Y | Number | 6.2 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `j_openupdn` | 미결직전증감 | Y | Number | 8 |  |
| `n_msvolume` | 누적매수체결량 | Y | Number | 12 |  |
| `n_mdvolume` | 누적매도체결량 | Y | Number | 12 |  |
| `s_msvolume` | 누적순매수체결량 | Y | Number | 12 |  |
| `n_mschecnt` | 누적매수체결건수 | Y | Number | 8 |  |
| `n_mdchecnt` | 누적매도체결건수 | Y | Number | 8 |  |
| `s_mschecnt` | 누적순매수체결건수 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8405 · 주식선물기간별주가(API용)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8405InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `futcheck` | 선물최근월물 | Y | String | 1 | 0:default 1:최근월물만연결 |
| `date` | 날짜 | Y | String | 8 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 date 값으로 설정 |
| `cts_code` | CTS종목코드 | Y | String | 8 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 cts_code 값으로 설정 |
| `lastdate` | 전종목만기일 | Y | String | 8 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 lastdate 값으로 설정 |
| `cnt` | 조회요청건수 | Y | Object | 3 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8405OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 날짜 | Y | String | 8 | 연속조회키 연속 조회시 이 값을 InBlock의 date 필드에 넣어준다. |
| `cts_code` | CTS종목코드 | Y | String | 8 | 연속조회키 연속 조회시 이 값을 InBlock의 cts_code 필드에 넣어준다. |
| `lastdate` | 전종목만기일 | Y | String | 8 | 연속조회키 연속 조회시 이 값을 InBlock의 lastdate 필드에 넣어준다. |
| `nowfutyn` | 최근월선물여부 | Y | String | 1 |  |

**t8405OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `diff_vol` | 거래증가율 | Y | Number | 10.2 |  |
| `openyak` | 미결수량 | Y | Number | 8 |  |
| `openyakupdn` | 미결증감 | Y | Number | 8 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8406 · 주식선물틱분별체결조회(API용)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8406InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 단축코드 | Y | String | 8 |  |
| `cgubun` | 챠트구분 | Y | String | 1 | T:틱차트 B:분차트 |
| `bgubun` | 분구분 | Y | Object | 3 | 차트구분이 'B'일때만 체크 0: 30초 0초과 : n분 |
| `cnt` | 조회건수 | Y | Object | 3 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8406OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `chetime` | 시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `change` | 전일대비 | Y | Number | 8 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `openyak` | 미결수량 | Y | Number | 8 |  |
| `openupdn` | 미결증감 | Y | Number | 8 |  |
| `cvolume` | 체결수량 | Y | Number | 8 |  |
| `s_mschecnt` | 매수순간체결건수 | Y | Number | 8 |  |
| `s_mdchecnt` | 매도순간체결건수 | Y | Number | 8 |  |
| `ss_mschecnt` | 순매수순간체결건수 | Y | Number | 8 |  |
| `s_mschevol` | 매수순간체결량 | Y | Number | 12 |  |
| `s_mdchevol` | 매도순간체결량 | Y | Number | 12 |  |
| `ss_mschevol` | 순매수순간체결량 | Y | Number | 12 |  |
| `chdegvol` | 체결강도(거래량) | Y | Number | 8.2 |  |
| `chdegcnt` | 체결강도(건수) | Y | Number | 8.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8426 · 상품선물마스터조회(API용)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8426InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dummy` | Dummy | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8426OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8427 · 과거데이터시간대별조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8427InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `fo_gbn` | 선물옵션구분 | Y | String | 1 | F:선물 O:옵션 |
| `yyyy` | 조회년도 | Y | String | 4 | YYYY |
| `mm` | 조회월 | Y | String | 2 | MM |
| `cp_gbn` | 옵션콜풋구분 | Y | String | 1 | 2:콜 3:풋 |
| `actprice` | 옵션행사가 | Y | Number | 6.2 |  |
| `focode` | 선물옵션코드 | Y | String | 8 |  |
| `dt_gbn` | 일분구분 | Y | String | 1 | D:일 M:분 |
| `min_term` | 분간격 | Y | String | 2 |  |
| `date` | 날짜 | Y | String | 8 | 다음 조회시 OutBlock의 date 값 입력 처음 조회시 Space |
| `time` | 시간 | Y | String | 6 | 다음 조회시 OutBlock의 time 값 입력 처음 조회시 Space |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8427OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 선물옵션코드 | Y | String | 8 |  |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |

**t8427OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 6.2 |  |
| `high` | 고가 | Y | Number | 6.2 |  |
| `low` | 저가 | Y | Number | 6.2 |  |
| `close` | 종가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `diff_vol` | 거래증가율 | Y | Number | 10.2 |  |
| `openyak` | 미결수량 | Y | Number | 8 |  |
| `openyakupdn` | 미결증감 | Y | Number | 8 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8467 · 지수선물마스터조회API용  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8467InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | V:변동성지수선물 / S:섹터지수선물 / Q:코스닥150지수선물 / 그 이외의 값은 코스피200지수선물 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8467OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `uplmtprice` | 상한가 | Y | Number | 9.2 |  |
| `dnlmtprice` | 하한가 | Y | Number | 9.2 |  |
| `jnilclose` | 전일종가 | Y | Number | 9.2 |  |
| `jnilhigh` | 전일고가 | Y | Number | 9.2 |  |
| `jnillow` | 전일저가 | Y | Number | 9.2 |  |
| `recprice` | 기준가 | Y | Number | 9.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8433 · 지수옵션마스터조회API용  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8433InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dummy` | Dummy | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8433OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `hprice` | 상한가 | Y | Number | 6.2 |  |
| `lprice` | 하한가 | Y | Number | 6.2 |  |
| `jnilclose` | 전일종가 | Y | Number | 6.2 |  |
| `jnilhigh` | 전일고가 | Y | Number | 6.2 |  |
| `jnillow` | 전일저가 | Y | Number | 6.2 |  |
| `recprice` | 기준가 | Y | Number | 6.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8434 · 선물/옵션멀티현재가조회  (초당 3)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8434InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `qrycnt` | 건수 | Y | Number | 3 | 최대50개까지 |
| `focode` | 단축코드 | Y | String | 400 | 구분자 없이 종목코드를 붙여서 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8434OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `checnt` | 체결건수 | Y | Number | 8 |  |
| `focode` | 단축코드 | Y | String | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8435 · 파생종목마스터조회API용  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8435InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분(MF/MO) | Y | String | 2 | MF : 미니선물 / MO : 미니옵션 / WK : 코스피200위클리옵션 / SF : 코스닥150선물 / QW : 코스닥150위클리옵션 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8435OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `uplmtprice` | 상한가 | Y | Number | 6.2 |  |
| `dnlmtprice` | 하한가 | Y | Number | 6.2 |  |
| `jnilclose` | 전일종가 | Y | Number | 6.2 |  |
| `jnilhigh` | 전일고가 | Y | Number | 6.2 |  |
| `jnillow` | 전일저가 | Y | Number | 6.2 |  |
| `recprice` | 기준가 | Y | Number | 6.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t9943 · 지수선물마스터조회API용  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9943InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | V:변동성지수선물 S:섹터지수선물 그 이외의 값은 코스피200지수선물 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9943OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t9944 · 지수옵션마스터조회API용  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9944InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dummy` | Dummy | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9944OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8455 · KRX야간파생 마스터조회(API용)  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8455InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분(NF/NC/NM/NO) | Y | String | 2 | - 선물 gubun / NFU : KOSPI200선물 / NMF : 미니선물 / NQF : 코스닥150선물 / NCF : 상품선물 / - 옵션 gubun / NOP : KOSPI200옵션 / NMO : 미니옵션 / NQO : 코스닥150옵션 / NWO : 위클리옵션 |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8455OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `shcode` | 종목코드 | Y | String | 8 |  |
| `expcode` | 표준코드 | Y | String | 12 |  |
| `tradeunit` | 거래승수 | Y | Number | 21.8 |  |
| `atmgb` | ATM구분(1:ATM2:ITM3:OTM) | Y | String | 1 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |

### t8456 · KRX야간파생 시세조회(API용)  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8456InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 단축코드 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8456OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `jnilclose` | 전일종가 | Y | Number | 6.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `open` | 시가 | Y | Number | 6.2 |  |
| `high` | 고가 | Y | Number | 6.2 |  |
| `low` | 저가 | Y | Number | 6.2 |  |
| `recprice` | 기준가 | Y | Number | 6.2 |  |
| `theoryprice` | 이론가 | Y | Number | 6.2 |  |
| `actprice` | 행사가 | Y | Number | 6.2 |  |
| `impv` | 내재가치 | Y | Number | 6.2 |  |
| `timevl` | 시간가치 | Y | Number | 6.2 |  |
| `kospijisu` | KOSPI200지수 | Y | Number | 6.2 |  |
| `kospisign` | KOSPI200전일대비구분 | Y | String | 1 |  |
| `kospichange` | KOSPI200전일대비 | Y | Number | 6.2 |  |
| `kospidiff` | KOSPI200등락율 | Y | Number | 6.2 |  |
| `cmeprice` | CME야간선물현재가 | Y | Number | 6.2 |  |
| `cmesign` | CME야간선물전일대비구분 | Y | String | 1 |  |
| `cmechange` | CME야간선물전일대비 | Y | Number | 6.2 |  |
| `cmediff` | CME야간선물등락율 | Y | Number | 6.2 |  |
| `cmefocode` | CME야간선물종목코드 | Y | String | 8 |  |
| `uplmtprice` | 정규장적용상한가 | Y | Number | 6.2 |  |
| `dnlmtprice` | 정규장적용하한가 | Y | Number | 6.2 |  |
| `focode` | 단축코드 | Y | String | 8 |  |
| `yeprice` | 예상체결가 | Y | Number | 6.2 |  |
| `ysign` | 전일대비구분 | Y | String | 1 |  |
| `ychange` | 전일대비 | Y | Number | 6.2 |  |
| `ydiff` | 등락율 | Y | Number | 6.2 |  |
| `danhochk` | 단일가호가여부 | Y | String | 1 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `jnilvalue` | 전일거래대금 | Y | Number | 12 |  |
| `uplmtprice_3rd` | 정규장3단계상한가 | Y | Number | 6.2 |  |
| `dnlmtprice_3rd` | 정규장3단계하한가 | Y | Number | 6.2 |  |
| `ndv_uplmtprice` | 야간장_적용상한가 | Y | Number | 6.2 |  |
| `ndv_dnlmtprice` | 야간장_적용하한가 | Y | Number | 6.2 |  |
| `ndv_rt_uplmtprice` | 야간장_실시간상한가 | Y | Number | 6.2 |  |
| `ndv_rt_dnlmtprice` | 야간장_실시간하한가 | Y | Number | 6.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |

### t8457 · KRX야간파생 호가조회(API용)  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8457InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8457OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `jnilclose` | 전일종가 | Y | Number | 6.2 |  |
| `offerho1` | 매도호가1 | Y | Number | 6.2 |  |
| `bidho1` | 매수호가1 | Y | Number | 6.2 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 8 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 8 |  |
| `dcnt1` | 매도호가건수1 | Y | Number | 8 |  |
| `scnt1` | 매수호가건수1 | Y | Number | 8 |  |
| `offerho2` | 매도호가2 | Y | Number | 6.2 |  |
| `bidho2` | 매수호가2 | Y | Number | 6.2 |  |
| `offerrem2` | 매도호가수량2 | Y | Number | 8 |  |
| `bidrem2` | 매수호가수량2 | Y | Number | 8 |  |
| `dcnt2` | 매도호가건수2 | Y | Number | 8 |  |
| `scnt2` | 매수호가건수2 | Y | Number | 8 |  |
| `offerho3` | 매도호가3 | Y | Number | 6.2 |  |
| `bidho3` | 매수호가3 | Y | Number | 6.2 |  |
| `offerrem3` | 매도호가수량3 | Y | Number | 8 |  |
| `bidrem3` | 매수호가수량3 | Y | Number | 8 |  |
| `dcnt3` | 매도호가건수3 | Y | Number | 8 |  |
| `scnt3` | 매수호가건수3 | Y | Number | 8 |  |
| `offerho4` | 매도호가4 | Y | Number | 6.2 |  |
| `bidho4` | 매수호가4 | Y | Number | 6.2 |  |
| `offerrem4` | 매도호가수량4 | Y | Number | 8 |  |
| `bidrem4` | 매수호가수량4 | Y | Number | 8 |  |
| `dcnt4` | 매도호가건수4 | Y | Number | 8 |  |
| `scnt4` | 매수호가건수4 | Y | Number | 8 |  |
| `offerho5` | 매도호가5 | Y | Number | 6.2 |  |
| `bidho5` | 매수호가5 | Y | Number | 6.2 |  |
| `offerrem5` | 매도호가수량5 | Y | Number | 8 |  |
| `bidrem5` | 매수호가수량5 | Y | Number | 8 |  |
| `dcnt5` | 매도호가건수5 | Y | Number | 8 |  |
| `scnt5` | 매수호가건수5 | Y | Number | 8 |  |
| `dvol` | 매도호가총수량 | Y | Number | 8 |  |
| `svol` | 매수호가총수량 | Y | Number | 8 |  |
| `toffernum` | 총매도호가건수 | Y | Number | 8 |  |
| `tbidnum` | 총매수호가건수 | Y | Number | 8 |  |
| `time` | 수신시간 | Y | String | 6 |  |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |

### t8458 · KRX야간파생 시간대별체결(API용)  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8458InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 단축코드 | Y | String | 8 |  |
| `cvolume` | 특이거래량 | Y | Number | 12 |  |
| `stime` | 시작시간 | Y | String | 4 |  |
| `etime` | 종료시간 | Y | String | 4 |  |
| `cts_time` | 시간CTS | Y | String | 10 |  |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8458OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_time` | 시간CTS | Y | String | 10 |  |

**t8458OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `chetime` | 시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `cvolume` | 체결수량 | Y | Number | 8 |  |
| `chdegree` | 체결강도 | Y | Number | 8.2 |  |
| `offerho` | 매도호가 | Y | Number | 6.2 |  |
| `bidho` | 매수호가 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `n_msvolume` | 누적매수체결량 | Y | Number | 12 |  |
| `n_mdvolume` | 누적매도체결량 | Y | Number | 12 |  |
| `s_msvolume` | 누적순매수체결량 | Y | Number | 12 |  |
| `n_mschecnt` | 누적매수체결건수 | Y | Number | 8 |  |
| `n_mdchecnt` | 누적매도체결건수 | Y | Number | 8 |  |
| `s_mschecnt` | 누적순매수체결건수 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |

### t8459 · KRX야간파생 기간별주가(API용)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8459InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `futcheck` | 선물최근월물 | Y | String | 1 |  |
| `date` | 날짜 | Y | String | 8 |  |
| `cts_code` | CTS종목코드 | Y | String | 8 |  |
| `lastdate` | 전종목만기일 | Y | String | 8 |  |
| `cnt` | 조회요청건수 | Y | Object | 3 |  |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8459OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 날짜 | Y | String | 8 |  |
| `cts_code` | CTS종목코드 | Y | String | 8 |  |
| `lastdate` | 전종목만기일 | Y | String | 8 |  |
| `nowfutyn` | 최근월선물여부 | Y | String | 1 |  |

**t8459OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 6.2 |  |
| `high` | 고가 | Y | Number | 6.2 |  |
| `low` | 저가 | Y | Number | 6.2 |  |
| `close` | 종가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `diff_vol` | 거래증가율 | Y | Number | 10.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |

### t8460 · KRX야간파생 옵션 전광판  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8460InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `yyyymm` | 월물(혹은주물WN) | Y | String | 6 |  |
| `gubun` | 구분(G:원지수W:위클리) | Y | String | 1 | M:미니 / G:원지수 / Q:코스닥 / W:위클리 |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8460OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gmprice` | 근월물현재가 | Y | Number | 6.2 |  |
| `gmsign` | 근월물전일대비구분 | Y | String | 1 |  |
| `gmchange` | 근월물전일대비 | Y | Number | 6.2 |  |
| `gmdiff` | 근월물등락율 | Y | Number | 6.2 |  |
| `gmvolume` | 근월물거래량 | Y | Number | 12 |  |
| `gmshcode` | 근월물선물코드 | Y | String | 8 |  |

**t8460OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `actprice` | 행사가 | Y | Number | 6.2 |  |
| `optcode` | 콜옵션코드 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `offerho1` | 매도호가 | Y | Number | 6.2 |  |
| `bidho1` | 매수호가 | Y | Number | 6.2 |  |
| `cvolume` | 체결량 | Y | Number | 12 |  |
| `impv` | 내재가치 | Y | Number | 6.2 |  |
| `timevl` | 시간가치 | Y | Number | 6.2 |  |
| `offerrem1` | 매도잔량 | Y | Number | 12 |  |
| `bidrem1` | 매수잔량 | Y | Number | 12 |  |
| `open` | 시가 | Y | Number | 6.2 |  |
| `high` | 고가 | Y | Number | 6.2 |  |
| `low` | 저가 | Y | Number | 6.2 |  |
| `atmgubun` | ATM구분 | Y | String | 1 |  |
| `jisuconv` | 지수환산 | Y | Number | 6.2 |  |

**t8460OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `actprice` | 행사가 | Y | Number | 6.2 |  |
| `optcode` | 풋옵션코드 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `offerho1` | 매도호가 | Y | Number | 6.2 |  |
| `bidho1` | 매수호가 | Y | Number | 6.2 |  |
| `cvolume` | 체결량 | Y | Number | 12 |  |
| `impv` | 내재가치 | Y | Number | 6.2 |  |
| `timevl` | 시간가치 | Y | Number | 6.2 |  |
| `offerrem1` | 매도잔량 | Y | Number | 12 |  |
| `bidrem1` | 매수잔량 | Y | Number | 12 |  |
| `open` | 시가 | Y | Number | 6.2 |  |
| `high` | 고가 | Y | Number | 6.2 |  |
| `low` | 저가 | Y | Number | 6.2 |  |
| `atmgubun` | ATM구분 | Y | String | 1 |  |
| `jisuconv` | 지수환산 | Y | Number | 6.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |


## [기타] 시간조회 — `/etc/time-search` (1 TR)

### t0167 · 서버시간조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t0167InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `id` | id | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t0167OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dt` | 일자(YYYYMMDD) | Y | String | 8 |  |
| `time` | 시간(HHMMSSssssss) | Y | String | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] 거래원 — `/stock/exchange` (3 TR)

### t1752 · 종목별상위회원사  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1752InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `traddate1` | 조회날짜1 | Y | String | 8 | 기간 조회시 시작일(YYYYMMDD) |
| `traddate2` | 조회날짜2 | Y | String | 8 | 기간 조회시 종료일(YYYYMMDD) |
| `fwgubun1` | 외국계구분 | Y | String | 1 | 0 : 전체 / 1 : 외국계 회원사만 조회 |
| `cts_idx` | CTSIDX | Y | Number | 4 | OutBlock 동일필드 연속조회시 입력 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1752OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `fwdvl` | 외국계매도 | Y | Number | 12 |  |
| `fwsvl` | 외국계매수 | Y | Number | 12 |  |
| `cts_idx` | CTSIDX | Y | Number | 4 |  |

**t1752OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tradname` | 회원사 | Y | String | 20 |  |
| `tradmdvol` | 매도수량 | Y | Number | 12 |  |
| `tradmsvol` | 매수수량 | Y | Number | 12 |  |
| `tradmssvol` | 순매수 | Y | Number | 12 |  |
| `wintrd` | 창구거래 | Y | Number | 12 |  |
| `winrat` | 비중 | Y | Number | 6.1 |  |
| `tradno` | 회원사코드 | Y | String | 3 |  |
| `wgubun` | 외국계여부 | Y | String | 1 |  |
| `swinrat` | 순비중 | Y | Number | 6.1 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1764 · 회원사리스트  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1764InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `gubun1` | 구분1 | Y | String | 1 | 0 or 1 : 전회원사조회 0,1 이외의 값 입력시 InBlock.shcode 종목으로 거래가 있는 회원사만 조회됨 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1764OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `rank` | 순위 | Y | Number | 4 |  |
| `tradno` | 거래원번호 | Y | String | 3 |  |
| `tradname` | 거래원이름 | Y | String | 20 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1771 · 종목별회원사추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1771InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `tradno` | 거래원코드 | Y | String | 3 | 거래원코드 / t1764 를 조회한 후 t1764OutBlock 의 tradno 의 값을 사용 |
| `gubun1` | 구분1 | Y | String | 1 | 0 : 시간별 / 1 : 일별 |
| `traddate1` | 거래원날짜1 | Y | String | 8 | 일별 조회시 사용 / OutBlock1.traddate >= InBlock.traddate1 |
| `traddate2` | 거래원날짜2 | Y | String | 8 | 일별 조회시 사용 / OutBlock1.traddate <= InBlock.traddate2 |
| `cts_idx` | CTSIDX | Y | Number | 4 | 처음 조회시 Space 입력 / 다음 조회시 OutBlock의 cts_idx 값을 입력 |
| `cnt` | 요청건수 | Y | Object | 3 |  |
| `exchgubun` | 거래소구분 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1771OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_idx` | CTSIDX | Y | Number | 4 |  |

**t1771OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `traddate` | 날짜 | Y | String | 8 |  |
| `tradtime` | 시간 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 대비구분 | Y | String | 1 |  |
| `change` | 대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tradmdcha` | 매도 | Y | Number | 12 |  |
| `tradmscha` | 매수 | Y | Number | 12 |  |
| `tradmdval` | 매도대금 | Y | Number | 18 |  |
| `tradmsval` | 매수대금 | Y | Number | 18 |  |
| `tradmsscha` | 순매수 | Y | Number | 12 |  |
| `tradmttvolume` | 누적순매수 | Y | Number | 12 |  |
| `tradavg` | 평균단가 | Y | Number | 8 |  |
| `tradmttavg` | 누적평균단가 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] 종목검색 — `/stock/item-search` (8 TR)

### t1809 · 신호조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1809InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 신호구분 | Y | String | 1 | '0' |
| `jmGb` | 종목구분 | Y | String | 1 | '0' |
| `jmcode` | 종목코드 | Y | String | 6 |  |
| `cts` | NEXTKEY | Y | String | 30 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 cts 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1809OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts` | NEXTKEY | Y | String | 30 |  |

**t1809OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 일자 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `signal_id` | 신호ID | Y | String | 4 |  |
| `signal_desc` | 신호명 | Y | String | 300 |  |
| `point` | 신호강도 | Y | String | 3 |  |
| `keyword` | 뉴스신호키워드 | Y | String | 40 |  |
| `seq` | 신호별구분 | Y | String | 24 |  |
| `gubun` | 신호구분 | Y | String | 2 |  |
| `jmcode` | 신호종목 | Y | String | 6 |  |
| `price` | 종목가격 | Y | Number | 7 |  |
| `sign` | 종목등락부호 | Y | String | 1 |  |
| `chgrate` | 대비등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 9 |  |
| `datetime` | 신호일시 | Y | String | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1825 · 종목Q클릭검색(씽큐스마트)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1825InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `search_cd` | 검색코드 | Y | String | 4 | t1826OutBlock의 search_cd 참조 |
| `gubun` | 구분(0:전체1:코스피2:코스닥) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1825OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `JongCnt` | 검색종목수 | Y | Number | 4 |  |

**t1825OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `signcnt` | 연속봉수 | Y | Number | 3 |  |
| `close` | 현재가 | Y | Number | 9 |  |
| `change` | 전일대비 | Y | Number | 9 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 10 |  |
| `volumerate` | 거래량전일대비율 | Y | Number | 6.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1826 · 종목Q클릭검색리스트조회(씽큐스마트)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1826InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `search_gb` | 검색구분(0:핵심검색1:지표검색2:시세동향3:투자자동향) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1826OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `search_cd` | 검색코드 | Y | String | 4 |  |
| `search_nm` | 검색명 | Y | String | 40 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1852 · 파일저장종목 실시간검색  (초당 1)

_요청_

**t1852InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `flag` | 등록구분 | Y | String | 1 | E : 등록 / D : 해지 |
| `sservergb` | 서버구분 | Y | String | 1 | I : 운영 / S : 모의투자 |
| `sFileData` | sFileData | Y | String | 26779 | 대상파일 binaryType 오픈 > base64 incoding > utf8 incoding |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1852OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `sysfalg` | 전략구분 | Y | String | 1 | S:시스템 / U:사용자 |
| `flag` | 등록구분 | Y | String | 1 | E:등록 / D:삭제 / M:시간상관 |
| `sresultflag` | 결과값 | Y | String | 1 | S : 정상 / F : 등록불가 / E : 오류 |
| `time` | 등록시간 | Y | String | 6 |  |
| `alertnum` | 신호번호 | Y | String | 11 | 실시간 키 |
| `errmsg` | 메시지 | Y | String | 40 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1856 · 파일저장종목검색  (초당 1)

_요청_

**t1856InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `sFileData` | sFileData | Y | String | 26779 | 대상파일 binaryType 오픈 > base64 incoding > utf8 incoding |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1856OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `sCallGubun` | 콜구분 | Y | String | 4 |  |
| `OutFieldCount` | OutFieldCount | Y | Number | 2 |  |
| `sOutListPacketSize` | 한종목크기 | Y | Number | 4 |  |
| `sFindTime` | 현재시간 | Y | String | 8 |  |
| `sTotalJongCnt` | 결과종목수 | Y | Number | 4 |  |

**t1856OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 종목코드 | Y | String | 7 |  |
| `hname` | 종목명 | Y | String | 40 |  |
| `price` | 현재가 | Y | Number | 9 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 9 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `JobFlag` | 종목상태 | Y | String | 1 | N: 진입 / R: 재진입 / 0: 이탈 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1866 · 서버저장조건 리스트조회  (초당 1)

_요청_

**t1866InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `user_id` | 로그인ID | Y | String | 8 |  |
| `gb` | 조회구분 | Y | String | 1 | 0 : 그룹+조건리스트 조회 / 1 : 그룹리스트조회 / 2 : 그룹명에 속한 조건리스트조회 |
| `group_name` | 연속키 | Y | String | 40 | 조회구분 2일 경우만 입력 |
| `cont` | 연속여부 | Y | String | 1 | 연속여부 0, 1(다음데이타 있음) |
| `cont_key` | 연속키 | Y | String | 40 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1866OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `result_count` | 저장조건수 | Y | Number | 5 |  |
| `cont` | 연속여부 | Y | String | 1 |  |
| `cont_key` | 연속키 | Y | String | 40 |  |

**t1866OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `query_index` | 서버저장인덱스 | Y | String | 12 |  |
| `group_name` | 그룹명 | Y | String | 40 |  |
| `query_name` | 조건저장명 | Y | String | 40 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1859  · 서버저장조건 조건검색  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1859InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `query_index` | 서버저장인덱스 | Y | String | 12 | t1866 TR에서 조회한 t1866OutBlock1.query_index |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1859OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `result_count` | 검색종목수 | Y | Number | 5 |  |
| `result_time` | 포착시간 | Y | String | 6 |  |
| `text` | 전략설명 | Y | String | 200 |  |

**t1859OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 종목코드 | Y | String | 7 |  |
| `hname` | 종목명 | Y | String | 40 |  |
| `price` | 현재가 | Y | Number | 9 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 9 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1860 · 서버저장조건 실시간검색  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1860InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `sSysUserFlag` | 사용자구분 | Y | String | 1 | 'U' 고정 |
| `sFlag` | Flag | Y | String | 1 | 'E:'등록, 'D':중지 |
| `sAlertNum` | 실시간 검색키 | Y | String | 11 | Flag 값 / 'D':중지 일떄만 입력 - 등록 요청 시 수신받은 t1860OutBlock.sAlertNum 값 |
| `query_index` | 서버저장인덱스 | Y | String | 12 | t1866 TR에서 조회한 t1866OutBlock1.query_index |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1860OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `sSysUserFlag` | 사용자구분 | Y | String | 1 |  |
| `sFlag` | Flag | Y | String | 1 |  |
| `sResultFlag` | 결과플레그 | Y | String | 1 | 'S':성공, 그 외 실패 |
| `sTime` | 현재시간 | Y | String | 6 |  |
| `sAlertNum` | 실시간키 | Y | String | 11 | t1860InBlock의 Flag가 'E:'등록, 일때 수신 / 'AFR(사용자조건검색실시간)' TR의 'gsRealKey' 입력값 = sAlertNum 을 입력하면 조건검색 결과를 실시간으로 수신받을 수 있음 |
| `Msg` | 메세지 | Y | String | 40 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] 시세 — `/stock/market-data` (25 TR)

### t1101 · 주식현재가호가조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1101InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1101OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `jnilclose` | 전일종가 | Y | Number | 8 |  |
| `offerho1` | 매도호가1 | Y | Number | 8 |  |
| `bidho1` | 매수호가1 | Y | Number | 8 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 12 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 12 |  |
| `preoffercha1` | 직전매도대비수량1 | Y | Number | 12 |  |
| `prebidcha1` | 직전매수대비수량1 | Y | Number | 12 |  |
| `offerho2` | 매도호가2 | Y | Number | 8 |  |
| `bidho2` | 매수호가2 | Y | Number | 8 |  |
| `offerrem2` | 매도호가수량2 | Y | Number | 12 |  |
| `bidrem2` | 매수호가수량2 | Y | Number | 12 |  |
| `preoffercha2` | 직전매도대비수량2 | Y | Number | 12 |  |
| `prebidcha2` | 직전매수대비수량2 | Y | Number | 12 |  |
| `offerho3` | 매도호가3 | Y | Number | 8 |  |
| `bidho3` | 매수호가3 | Y | Number | 8 |  |
| `offerrem3` | 매도호가수량3 | Y | Number | 12 |  |
| `bidrem3` | 매수호가수량3 | Y | Number | 12 |  |
| `preoffercha3` | 직전매도대비수량3 | Y | Number | 12 |  |
| `prebidcha3` | 직전매수대비수량3 | Y | Number | 12 |  |
| `offerho4` | 매도호가4 | Y | Number | 8 |  |
| `bidho4` | 매수호가4 | Y | Number | 8 |  |
| `offerrem4` | 매도호가수량4 | Y | Number | 12 |  |
| `bidrem4` | 매수호가수량4 | Y | Number | 12 |  |
| `preoffercha4` | 직전매도대비수량4 | Y | Number | 12 |  |
| `prebidcha4` | 직전매수대비수량4 | Y | Number | 12 |  |
| `offerho5` | 매도호가5 | Y | Number | 8 |  |
| `bidho5` | 매수호가5 | Y | Number | 8 |  |
| `offerrem5` | 매도호가수량5 | Y | Number | 12 |  |
| `bidrem5` | 매수호가수량5 | Y | Number | 12 |  |
| `preoffercha5` | 직전매도대비수량5 | Y | Number | 12 |  |
| `prebidcha5` | 직전매수대비수량5 | Y | Number | 12 |  |
| `offerho6` | 매도호가6 | Y | Number | 8 |  |
| `bidho6` | 매수호가6 | Y | Number | 8 |  |
| `offerrem6` | 매도호가수량6 | Y | Number | 12 |  |
| `bidrem6` | 매수호가수량6 | Y | Number | 12 |  |
| `preoffercha6` | 직전매도대비수량6 | Y | Number | 12 |  |
| `prebidcha6` | 직전매수대비수량6 | Y | Number | 12 |  |
| `offerho7` | 매도호가7 | Y | Number | 8 |  |
| `bidho7` | 매수호가7 | Y | Number | 8 |  |
| `offerrem7` | 매도호가수량7 | Y | Number | 12 |  |
| `bidrem7` | 매수호가수량7 | Y | Number | 12 |  |
| `preoffercha7` | 직전매도대비수량7 | Y | Number | 12 |  |
| `prebidcha7` | 직전매수대비수량7 | Y | Number | 12 |  |
| `offerho8` | 매도호가8 | Y | Number | 8 |  |
| `bidho8` | 매수호가8 | Y | Number | 8 |  |
| `offerrem8` | 매도호가수량8 | Y | Number | 12 |  |
| `bidrem8` | 매수호가수량8 | Y | Number | 12 |  |
| `preoffercha8` | 직전매도대비수량8 | Y | Number | 12 |  |
| `prebidcha8` | 직전매수대비수량8 | Y | Number | 12 |  |
| `offerho9` | 매도호가9 | Y | Number | 8 |  |
| `bidho9` | 매수호가9 | Y | Number | 8 |  |
| `offerrem9` | 매도호가수량9 | Y | Number | 12 |  |
| `bidrem9` | 매수호가수량9 | Y | Number | 12 |  |
| `preoffercha9` | 직전매도대비수량9 | Y | Number | 12 |  |
| `prebidcha9` | 직전매수대비수량9 | Y | Number | 12 |  |
| `offerho10` | 매도호가10 | Y | Number | 8 |  |
| `bidho10` | 매수호가10 | Y | Number | 8 |  |
| `offerrem10` | 매도호가수량10 | Y | Number | 12 |  |
| `bidrem10` | 매수호가수량10 | Y | Number | 12 |  |
| `preoffercha10` | 직전매도대비수량10 | Y | Number | 12 |  |
| `prebidcha10` | 직전매수대비수량10 | Y | Number | 12 |  |
| `offer` | 매도호가수량합 | Y | Number | 12 |  |
| `bid` | 매수호가수량합 | Y | Number | 12 |  |
| `preoffercha` | 직전매도대비수량합 | Y | Number | 12 |  |
| `prebidcha` | 직전매수대비수량합 | Y | Number | 12 |  |
| `hotime` | 수신시간 | Y | String | 8 |  |
| `yeprice` | 예상체결가격 | Y | Number | 8 |  |
| `yevolume` | 예상체결수량 | Y | Number | 12 |  |
| `yesign` | 예상체결전일구분 | Y | String | 1 |  |
| `yechange` | 예상체결전일대비 | Y | Number | 8 |  |
| `yediff` | 예상체결등락율 | Y | Number | 6.2 |  |
| `tmoffer` | 시간외매도잔량 | Y | Number | 12 |  |
| `tmbid` | 시간외매수잔량 | Y | Number | 12 |  |
| `ho_status` | 동시구분 | Y | String | 1 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `uplmtprice` | 상한가 | Y | Number | 8 |  |
| `dnlmtprice` | 하한가 | Y | Number | 8 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `krx_midprice` | KRX중간가격 | Y | Number | 8 |  |
| `krx_offermidsumrem` | KRX매도중간가잔량합계수량 | Y | Number | 9 |  |
| `krx_bidmidsumrem` | KRX매수중간가잔량합계수량  | Y | Number | 9 |  |
| `krx_midsumrem` | KRX중간가잔량합계수량 | Y | Number | 9 |  |
| `krx_midsumremgubun` | KRX중간가잔량구분 | Y | String | 1 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1102 · 주식현재가(시세)조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1102InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| ` exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1102OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `recprice` | 기준가(평가가격) | Y | Number | 8 |  |
| `avg` | 가중평균 | Y | Number | 8 |  |
| `uplmtprice` | 상한가(최고호가가격) | Y | Number | 8 |  |
| `dnlmtprice` | 하한가(최저호가가격) | Y | Number | 8 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `volumediff` | 거래량차 | Y | Number | 12 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `opentime` | 시가시간 | Y | String | 6 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `hightime` | 고가시간 | Y | String | 6 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `lowtime` | 저가시간 | Y | String | 6 |  |
| `high52w` | 52최고가 | Y | Number | 8 |  |
| `high52wdate` | 52최고가일 | Y | String | 8 |  |
| `low52w` | 52최저가 | Y | Number | 8 |  |
| `low52wdate` | 52최저가일 | Y | String | 8 |  |
| `exhratio` | 소진율 | Y | Number | 6.2 |  |
| `per` | PER | Y | Number | 6.2 |  |
| `pbrx` | PBRX | Y | Number | 6.2 |  |
| `listing` | 상장주식수(천) | Y | Number | 12 |  |
| `jkrate` | 증거금율 | Y | Number | 8 |  |
| `memedan` | 수량단위 | Y | String | 5 |  |
| `offernocd1` | 매도증권사코드1 | Y | String | 3 |  |
| `bidnocd1` | 매수증권사코드1 | Y | String | 3 |  |
| `offerno1` | 매도증권사명1 | Y | String | 6 |  |
| `bidno1` | 매수증권사명1 | Y | String | 6 |  |
| `dvol1` | 총매도수량1 | Y | Number | 8 |  |
| `svol1` | 총매수수량1 | Y | Number | 8 |  |
| `dcha1` | 매도증감1 | Y | Number | 8 |  |
| `scha1` | 매수증감1 | Y | Number | 8 |  |
| `ddiff1` | 매도비율1 | Y | Number | 6.2 |  |
| `sdiff1` | 매수비율1 | Y | Number | 6.2 |  |
| `offernocd2` | 매도증권사코드2 | Y | String | 3 |  |
| `bidnocd2` | 매수증권사코드2 | Y | String | 3 |  |
| `offerno2` | 매도증권사명2 | Y | String | 6 |  |
| `bidno2` | 매수증권사명2 | Y | String | 6 |  |
| `dvol2` | 총매도수량2 | Y | Number | 8 |  |
| `svol2` | 총매수수량2 | Y | Number | 8 |  |
| `dcha2` | 매도증감2 | Y | Number | 8 |  |
| `scha2` | 매수증감2 | Y | Number | 8 |  |
| `ddiff2` | 매도비율2 | Y | Number | 6.2 |  |
| `sdiff2` | 매수비율2 | Y | Number | 6.2 |  |
| `offernocd3` | 매도증권사코드3 | Y | String | 3 |  |
| `bidnocd3` | 매수증권사코드3 | Y | String | 3 |  |
| `offerno3` | 매도증권사명3 | Y | String | 6 |  |
| `bidno3` | 매수증권사명3 | Y | String | 6 |  |
| `dvol3` | 총매도수량3 | Y | Number | 8 |  |
| `svol3` | 총매수수량3 | Y | Number | 8 |  |
| `dcha3` | 매도증감3 | Y | Number | 8 |  |
| `scha3` | 매수증감3 | Y | Number | 8 |  |
| `ddiff3` | 매도비율3 | Y | Number | 6.2 |  |
| `sdiff3` | 매수비율3 | Y | Number | 6.2 |  |
| `offernocd4` | 매도증권사코드4 | Y | String | 3 |  |
| `bidnocd4` | 매수증권사코드4 | Y | String | 3 |  |
| `offerno4` | 매도증권사명4 | Y | String | 6 |  |
| `bidno4` | 매수증권사명4 | Y | String | 6 |  |
| `dvol4` | 총매도수량4 | Y | Number | 8 |  |
| `svol4` | 총매수수량4 | Y | Number | 8 |  |
| `dcha4` | 매도증감4 | Y | Number | 8 |  |
| `scha4` | 매수증감4 | Y | Number | 8 |  |
| `ddiff4` | 매도비율4 | Y | Number | 6.2 |  |
| `sdiff4` | 매수비율4 | Y | Number | 6.2 |  |
| `offernocd5` | 매도증권사코드5 | Y | String | 3 |  |
| `bidnocd5` | 매수증권사코드5 | Y | String | 3 |  |
| `offerno5` | 매도증권사명5 | Y | String | 6 |  |
| `bidno5` | 매수증권사명5 | Y | String | 6 |  |
| `dvol5` | 총매도수량5 | Y | Number | 8 |  |
| `svol5` | 총매수수량5 | Y | Number | 8 |  |
| `dcha5` | 매도증감5 | Y | Number | 8 |  |
| `scha5` | 매수증감5 | Y | Number | 8 |  |
| `ddiff5` | 매도비율5 | Y | Number | 6.2 |  |
| `sdiff5` | 매수비율5 | Y | Number | 6.2 |  |
| `fwdvl` | 외국계매도합계수량 | Y | Number | 12 |  |
| `ftradmdcha` | 외국계매도직전대비 | Y | Number | 12 |  |
| `ftradmddiff` | 외국계매도비율 | Y | Number | 6.2 |  |
| `fwsvl` | 외국계매수합계수량 | Y | Number | 12 |  |
| `ftradmscha` | 외국계매수직전대비 | Y | Number | 12 |  |
| `ftradmsdiff` | 외국계매수비율 | Y | Number | 6.2 |  |
| `vol` | 회전율 | Y | Number | 6.2 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `value` | 누적거래대금 | Y | Number | 12 |  |
| `jvolume` | 전일동시간거래량 | Y | Number | 12 |  |
| `highyear` | 연중최고가 | Y | Number | 8 |  |
| `highyeardate` | 연중최고일자 | Y | String | 8 |  |
| `lowyear` | 연중최저가 | Y | Number | 8 |  |
| `lowyeardate` | 연중최저일자 | Y | String | 8 |  |
| `target` | 목표가 | Y | Number | 8 |  |
| `capital` | 자본금 | Y | Number | 12 |  |
| `abscnt` | 유동주식수 | Y | Number | 12 |  |
| `parprice` | 액면가 | Y | Number | 8 |  |
| `gsmm` | 결산월 | Y | String | 2 |  |
| `subprice` | 대용가 | Y | Number | 8 |  |
| `total` | 시가총액 | Y | Number | 12 |  |
| `listdate` | 상장일 | Y | String | 8 |  |
| `name` | 전분기명 | Y | String | 10 |  |
| `bfsales` | 전분기매출액 | Y | Number | 12 |  |
| `bfoperatingincome` | 전분기영업이익 | Y | Number | 12 |  |
| `bfordinaryincome` | 전분기경상이익 | Y | Number | 12 |  |
| `bfnetincome` | 전분기순이익 | Y | Number | 12 |  |
| `bfeps` | 전분기EPS | Y | Number | 13.2 |  |
| `name2` | 전전분기명 | Y | String | 10 |  |
| `bfsales2` | 전전분기매출액 | Y | Number | 12 |  |
| `bfoperatingincome2` | 전전분기영업이익 | Y | Number | 12 |  |
| `bfordinaryincome2` | 전전분기경상이익 | Y | Number | 12 |  |
| `bfnetincome2` | 전전분기순이익 | Y | Number | 12 |  |
| `bfeps2` | 전전분기EPS | Y | Number | 13.2 |  |
| `salert` | 전년대비매출액 | Y | Number | 7.2 |  |
| `opert` | 전년대비영업이익 | Y | Number | 7.2 |  |
| `ordrt` | 전년대비경상이익 | Y | Number | 7.2 |  |
| `netrt` | 전년대비순이익 | Y | Number | 7.2 |  |
| `epsrt` | 전년대비EPS | Y | Number | 7.2 |  |
| `info1` | 락구분 | Y | String | 10 |  |
| `info2` | 관리/급등구분 | Y | String | 10 |  |
| `info3` | 정지/연장구분 | Y | String | 10 |  |
| `info4` | 투자/불성실구분 | Y | String | 12 |  |
| `janginfo` | 장구분 | Y | String | 10 |  |
| `t_per` | T.PER | Y | Number | 6.2 |  |
| `tonghwa` | 통화ISO코드 | Y | String | 3 |  |
| `dval1` | 총매도대금1 | Y | Number | 18 |  |
| `sval1` | 총매수대금1 | Y | Number | 18 |  |
| `dval2` | 총매도대금2 | Y | Number | 18 |  |
| `sval2` | 총매수대금2 | Y | Number | 18 |  |
| `dval3` | 총매도대금3 | Y | Number | 18 |  |
| `sval3` | 총매수대금3 | Y | Number | 18 |  |
| `dval4` | 총매도대금4 | Y | Number | 18 |  |
| `sval4` | 총매수대금4 | Y | Number | 18 |  |
| `dval5` | 총매도대금5 | Y | Number | 18 |  |
| `sval5` | 총매수대금5 | Y | Number | 18 |  |
| `davg1` | 총매도평단가1 | Y | Number | 8 |  |
| `savg1` | 총매수평단가1 | Y | Number | 8 |  |
| `davg2` | 총매도평단가2 | Y | Number | 8 |  |
| `savg2` | 총매수평단가2 | Y | Number | 8 |  |
| `davg3` | 총매도평단가3 | Y | Number | 8 |  |
| `savg3` | 총매수평단가3 | Y | Number | 8 |  |
| `davg4` | 총매도평단가4 | Y | Number | 8 |  |
| `savg4` | 총매수평단가4 | Y | Number | 8 |  |
| `davg5` | 총매도평단가5 | Y | Number | 8 |  |
| `savg5` | 총매수평단가5 | Y | Number | 8 |  |
| `ftradmdval` | 외국계매도대금 | Y | Number | 18 |  |
| `ftradmsval` | 외국계매수대금 | Y | Number | 18 |  |
| `ftradmdvag` | 외국계매도평단가 | Y | Number | 8 |  |
| `ftradmsvag` | 외국계매수평단가 | Y | Number | 8 |  |
| `info5` | 투자주의환기 | Y | String | 8 |  |
| `spac_gubun` | 기업인수목적회사여부 | Y | String | 1 |  |
| `issueprice` | 발행가격 | Y | Number | 8 |  |
| `alloc_gubun` | 배분적용구분코드(1:배분발생2:배분해제그외:미발생) | Y | String | 1 |  |
| `alloc_text` | 배분적용구분 | Y | String | 8 |  |
| `shterm_text` | 단기과열/VI발동 | Y | String | 10 |  |
| `svi_uplmtprice` | 정적VI상한가 | Y | Number | 8 |  |
| `svi_dnlmtprice` | 정적VI하한가 | Y | Number | 8 |  |
| `low_lqdt_gu` | 저유동성종목여부 | Y | String | 1 |  |
| `abnormal_rise_gu` | 이상급등종목여부 | Y | String | 1 |  |
| `lend_text` | 대차불가표시 | Y | String | 8 |  |
| `ty_text` | ETF/ETN투자유의 | Y | String | 8 |  |
| `nxt_janginfo` | NXT장구분 | Y | String | 10 |  |
| `nxt_shterm_text` | NXT단기과열/VI발동 | Y | String | 10 |  |
| `nxt_svi_uplmtprice` | NXT정적VI상한가 | Y | Number | 8 |  |
| `nxt_svi_dnlmtprice` | NXT정적VI하한가 | Y | Number | 8 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1104 · 주식현재가시세메모  (초당 3)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1104InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `code` | 종목코드 | Y | String | 6 |  |
| `nrec` | 건수 | Y | String | 2 | t1104InBlock1 의 개수 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |

**t1104InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `indx` | 인덱스 | Y | String | 1 | t1104InBlock1 의 Occurs Index(0부터 시작) |
| `gubn` | 조건구분 | Y | String | 1 | 1:시세 / 2:최고저가 / 3:Pivot / 4:이동평균선 |
| `dat1` | 데이타1 | Y | String | 1 | 1:시가 / 2:고가 / 3:저가 / 4:가중평균가 |
| `dat2` | 데이타2 | Y | String | 8 | 1:당일 / 2:전일 |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1104OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `nrec` | 출력건수 | Y | String | 2 |  |

**t1104OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `indx` | 인덱스 | Y | String | 1 |  |
| `gubn` | 조건구분 | Y | String | 1 |  |
| `vals` | 출력값 | Y | String | 8 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1105 · 주식피봇/디마크조회  (초당 3)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1105InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1105OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `pbot` | 피봇 | Y | Number | 8 |  |
| `offer1` | 1차저항 | Y | Number | 8 |  |
| `supp1` | 1차지지 | Y | Number | 8 |  |
| `offer2` | 2차저항 | Y | Number | 8 |  |
| `supp2` | 2차지지 | Y | Number | 8 |  |
| `stdprc` | 기준가격 | Y | Number | 8 |  |
| `offerd` | D저항 | Y | Number | 8 |  |
| `suppd` | D지지 | Y | Number | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1109 · 시간외체결량  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1109InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `dan_chetime` | 체결cts | Y | String | 10 | 연속조회시 OutBlock의 동일필드 입력 |
| `idx` | IDX | Y | Number | 4 | 연속조회시 OutBlock의 동일필드 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1109OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `ctsshcode` | 종목cts | Y | String | 6 |  |
| `ctschetime` | 체결cts | Y | String | 10 |  |
| `idx` | IDX | Y | Number | 4 |  |

**t1109OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `dan_chetime` | 시간 | Y | String | 10 |  |
| `dan_price` | 현재가 | Y | Number | 8 |  |
| `dan_sign` | 전일대비구분 | Y | String | 1 |  |
| `dan_change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `dan_cvolume` | 체결량 | Y | Number | 8 |  |
| `chdegree` | 체결강도 | Y | Number | 9.2 |  |
| `dan_volume` | 누적거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1301 · 주식시간대별체결조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1301InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `cvolume` | 특이거래량 | Y | Number | 12 | 거래량 > 특이거래량 |
| `starttime` | 시작시간 | Y | String | 4 | 장시작시간 이후 |
| `endtime` | 종료시간 | Y | String | 4 | 장종료시간 이전 |
| `cts_time` | 시간CTS | Y | String | 10 | 연속조회시 OutBlock의 동일필드 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1301OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_time` | 시간CTS | Y | String | 10 |  |

**t1301OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결수량 | Y | Number | 12 |  |
| `chdegree` | 체결강도 | Y | Number | 8.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `mdvolume` | 매도체결수량 | Y | Number | 12 |  |
| `mdchecnt` | 매도체결건수 | Y | Number | 8 |  |
| `msvolume` | 매수체결수량 | Y | Number | 12 |  |
| `mschecnt` | 매수체결건수 | Y | Number | 8 |  |
| `revolume` | 순체결량 | Y | Number | 12 |  |
| `rechecnt` | 순체결건수 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1302 · 주식분별주가조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1302InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `gubun` | 작업구분 | Y | String | 1 | 0:30초 / 1:1분 / 2:3분 / 3:5분 / 4:10분 / 5:30분 / 6:60분 |
| `time` | 시간 | Y | String | 6 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `cnt` | 건수 | Y | Number | 3 | 1이상 900 이하 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1302OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `cts_time` | 시간CTS | Y | String | 6 |  |

**t1302OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 6 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `chdegree` | 체결강도 | Y | Number | 8.2 |  |
| `mdvolume` | 매도체결수량 | Y | Number | 12 |  |
| `msvolume` | 매수체결수량 | Y | Number | 12 |  |
| `revolume` | 순매수체결량 | Y | Number | 12 |  |
| `mdchecnt` | 매도체결건수 | Y | Number | 8 |  |
| `mschecnt` | 매수체결건수 | Y | Number | 8 |  |
| `rechecnt` | 순체결건수 | Y | Number | 8 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `cvolume` | 체결량 | Y | Number | 12 |  |
| `mdchecnttm` | 매도체결건수(시간) | Y | Number | 8 |  |
| `mschecnttm` | 매수체결건수(시간) | Y | Number | 8 |  |
| `totofferrem` | 매도잔량 | Y | Number | 12 |  |
| `totbidrem` | 매수잔량 | Y | Number | 12 |  |
| `mdvolumetm` | 시간별매도체결량 | Y | Number | 12 |  |
| `msvolumetm` | 시간별매수체결량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1305 · 기간별주가  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1305InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `dwmcode` | 일주월구분 | Y | Number | 1 | 1@일, 2@주, 3@월 |
| `date` | 날짜 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 date 값으로 설정 / |
| `idx` | IDX | Y | Number | 4 | 사용안함(Space) |
| `cnt` | 건수 | Y | Number | 4 | 1 이상 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1305OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cnt` | CNT | Y | Number | 4 |  |
| `date` | 날짜 | Y | String | 8 |  |
| `idx` | IDX | Y | Number | 4 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

**t1305OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `diff_vol` | 거래증가율 | Y | Number | 10.2 |  |
| `chdegree` | 체결강도 | Y | Number | 6.2 |  |
| `sojinrate` | 소진율 | Y | Number | 6.2 |  |
| `changerate` | 회전율 | Y | Number | 6.2 |  |
| `fpvolume` | 외인순매수 | Y | Number | 12 |  |
| `covolume` | 기관순매수 | Y | Number | 12 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `value` | 누적거래대금(단위:백만) | Y | Number | 12 |  |
| `ppvolume` | 개인순매수 | Y | Number | 12 |  |
| `o_sign` | 시가대비구분 | Y | String | 1 |  |
| `o_change` | 시가대비 | Y | Number | 8 |  |
| `o_diff` | 시가기준등락율 | Y | Number | 6.2 |  |
| `h_sign` | 고가대비구분 | Y | String | 1 |  |
| `h_change` | 고가대비 | Y | Number | 8 |  |
| `h_diff` | 고가기준등락율 | Y | Number | 6.2 |  |
| `l_sign` | 저가대비구분 | Y | String | 1 |  |
| `l_change` | 저가대비 | Y | Number | 8 |  |
| `l_diff` | 저가기준등락율 | Y | Number | 6.2 |  |
| `marketcap` | 시가총액(단위:백만) | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1308 · 주식시간대별체결조회챠트  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1308InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `starttime` | 시작시간 | Y | String | 4 | 장시작시간 이후(hhmm) |
| `endtime` | 종료시간 | Y | String | 4 | 장종료시간 이전(hhmm) |
| `bun_term` | 분간격 | Y | String | 2 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1308OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

**t1308OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결수량 | Y | Number | 8 |  |
| `chdegvol` | 체결강도(거래량) | Y | Number | 8.2 |  |
| `chdegcnt` | 체결강도(건수) | Y | Number | 8.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `mdvolume` | 매도체결수량 | Y | Number | 12 |  |
| `mdchecnt` | 매도체결건수 | Y | Number | 8 |  |
| `msvolume` | 매수체결수량 | Y | Number | 12 |  |
| `mschecnt` | 매수체결건수 | Y | Number | 8 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1310 · 주식당일전일분틱조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1310InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `daygb` | 당일전일구분 | Y | String | 1 | 0:당일 / 1:전일 |
| `timegb` | 분틱구분 | Y | String | 1 | 0:분 / 1:틱 |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `endtime` | 종료시간 | Y | String | 4 | 처음 조회시 시간 입력값. / t1310OutBlock1.chetime <= endtime 인 데이터 조회됨. |
| `cts_time` | 시간CTS | Y | String | 10 | 처음 조회시 Space / 다음 조회시 t1310OutBlock.cts_time 값 입력 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1310OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `cts_time` | 시간CTS | Y | String | 10 |  |

**t1310OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결수량 | Y | Number | 12 |  |
| `chdegree` | 체결강도 | Y | Number | 8.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `mdvolume` | 매도체결수량 | Y | Number | 12 |  |
| `mdchecnt` | 매도체결건수 | Y | Number | 8 |  |
| `msvolume` | 매수체결수량 | Y | Number | 12 |  |
| `mschecnt` | 매수체결건수 | Y | Number | 8 |  |
| `revolume` | 순체결량 | Y | Number | 12 |  |
| `rechecnt` | 순체결건수 | Y | Number | 8 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1404 · 관리/불성실/투자유의조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1404InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0:전체 1:코스피 2:코스닥 |
| `jongchk` | 종목체크 | Y | String | 1 | 1:관리 2:불성실공시 3:투자유의 4.투자환기 |
| `cts_shcode` | 종목코드_CTS | Y | String | 6 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 cts_shcode 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1404OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_shcode` | 종목코드_CTS | Y | String | 6 |  |

**t1404OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `date` | 지정일 | Y | String | 8 |  |
| `tprice` | 지정일주가 | Y | Number | 8 |  |
| `tchange` | 지정일대비 | Y | Number | 8 |  |
| `tdiff` | 대비율 | Y | Number | 6.2 |  |
| `reason` | 사유 | Y | String | 4 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `edate` | 해제일 | Y | String | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1405 · 투자경고/매매정지/정리매매조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1405InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0:전체 / 1:코스피 / 2:코스닥 |
| `jongchk` | 종목체크 | Y | String | 1 | 1 : 투자경고 / 2 : 매매정지 / 3 : 정리매매 / 4 : 투자주의 / 5 : 투자위험 / 6 : 위험예고 / 7 : 단기과열지정 / 8 : 이상급등종목 / 9 : 상장주식수 부족 |
| `cts_shcode` | 종목코드_CTS | Y | String | 6 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_shcode 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1405OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `cts_shcode` | 종목코드_CTS | Y | String | 6 |  |

**t1405OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `date` | 지정일 | Y | String | 8 |  |
| `edate` | 해제일 | Y | String | 8 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1410 · 초저유동성조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1410InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0:전체 1:코스피 2:코스닥 |
| `cts_shcode` | 종목코드_CTS | Y | String | 6 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 cts_shcode 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1410OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_shcode` | 종목코드_CTS | Y | String | 6 |  |

**t1410OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1422 · 상/하한  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1422InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `qrygb` | 조회구분 | Y | String | 1 | 1:20종목씩 조회 / 2:전체조회 |
| `gubun` | 구분 | Y | String | 1 | 0:전체 / 1:코스피 / 2:코스닥 |
| `jnilgubun` | 전일구분 | Y | String | 1 | 0:당일 / 1:전일 |
| `sign` | 상하한구분 | Y | String | 1 | 1:상한 / 4:하한 |
| `jc_num` | 대상제외 | Y | Number | 12 | 대상제외값(설정시 저장됨) / 증거금50 : 0x00400000 / 증거금100 : 0x00800000 / 증거금50/100 : 0x00200000 / 관리종목 : 0x00000080 / 시장경보 : 0x00000100 / 거래정지 : 0x00000200 / 우선주 : 0x00004000 / 투자유의 : 0x04000000 / 정리매매 : 0x01000000 / 불성실공시 : 0x80000000 |
| `sprice` | 시작가격 | Y | Number | 8 | 현재가 >= sprice |
| `eprice` | 종료가격 | Y | Number | 8 | 현재가 <= eprice |
| `volume` | 거래량 | Y | Number | 12 | 거래량 >= volume |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1422OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cnt` | CNT | Y | Number | 4 |  |
| `idx` | IDX | Y | Number | 4 |  |

**t1422OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `diff_vol` | 거래증가율 | Y | Number | 10.2 |  |
| `offerrem1` | 매도잔량 | Y | Number | 12 |  |
| `bidrem1` | 매수잔량 | Y | Number | 12 |  |
| `last` | 최종진입 | Y | String | 6 |  |
| `lmtdaycnt` | 연속 | Y | Number | 8 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1427 · 상/하한가직전  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1427InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `qrygb` | 조회구분 | Y | String | 1 | 1:20종목씩 조회 / 그외:전체조회 |
| `gubun` | 구분 | Y | String | 1 | 0:전체 / 1:코스피 / 2:코스닥 |
| `signgubun` | 상하한가구분 | Y | String | 1 | 1:상한직전 / 2:하한직전 |
| `diff` | 등락율 | Y | Number | 3 | 등락율 / signgubun 이 '1'(상한직전)인 경우 diff 이상 / signgubun 이 '1'(상한직전)인 경우 -diff 이하 |
| `jc_num` | 대상제외 | Y | Number | 12 | 대상제외값(설정시 저장됨) / Default:000000000000 / 000000000128(0x00000080):관리종목 / 000000000256(0x00000100):시장경보 / 000000000512(0x00000200):거래정지 / 000000016384(0x00004000):우선주 / 000002097152(0x00200000):증거금50/100 / 000004194304(0x00400000):증거금50 / 000008388608(0x00800000):증거금100 / 000016777216(0x01000000):정리매매 / 000067108864(0x04000000):투자유의 / 002147483648(0x80000000):불성실공시 / ex) 관리종목, 시장경보 종목 제외시 : 000000000384( 128 + 256 ) |
| `sprice` | 시작가격 | Y | Number | 8 | 현재가 >= sprice |
| `eprice` | 종료가격 | Y | Number | 8 | 현재가 <= eprice |
| `volume` | 거래량 | Y | Number | 12 | 거래량 >= volume |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `jshex` | 전일상하한제외 | Y | String | 1 | c' or 'C' 입력시 / 전일 상/하한가 제외 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1427OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cnt` | CNT | Y | Number | 4 |  |
| `idx` | IDX | Y | Number | 4 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |

**t1427OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `diff_vol` | 거래증가율 | Y | Number | 10.2 |  |
| `lmtprice` | 상한가/하한가 | Y | Number | 8 |  |
| `rate` | 대비율 | Y | Number | 12.2 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `lmtdaycnt` | 연속 | Y | Number | 8 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `total` | 시가총액 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1442 · 신고/신저가  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1442InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0:전체 / 1:코스피 / 2:코스닥 |
| `type1` | 신고신저 | Y | String | 1 | 0:신고 / 1:신저 |
| `type2` | 기간 | Y | String | 1 | 0@전일 / 1@5일 / 2@10일 / 3@20일 / 4@60일 / 5@90일 / 6@52주 / 7@년중 |
| `type3` | 유지여부 | Y | String | 1 | 0:일시돌파 / 1:돌파유지 |
| `jc_num` | 대상제외 | Y | Number | 12 | 대상제외값(설정시 저장됨) / 증거금50 : 0x00400000 / 증거금100 : 0x00800000 / 증거금50/100 : 0x00200000 / 관리종목 : 0x00000080 / 시장경보 : 0x00000100 / 거래정지 : 0x00000200 / 우선주 : 0x00004000 / 투자유의 : 0x04000000 / 정리매매 : 0x01000000 / 불성실공시 : 0x80000000 |
| `sprice` | 시작가격 | Y | Number | 8 | 현재가 >= sprice |
| `eprice` | 종료가격 | Y | Number | 8 | 현재가 <= eprice |
| `volume` | 거래량 | Y | Number | 12 | 거래량 >= volume |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `jc_num2` | 대상제외2 | Y | Number | 12 | 기본 => 000000000000 / 상장지수펀드 => 000000000001 / 선박투자회사 => 000000000002 / 스펙 => 000000000004 / ETN => 000000000008(0x00000008) / 투자주의 => 000000000016(0x00000010) / 투자위험 => 000000000032(0x00000020) / 위험예고 => 000000000064(0x00000040) / 담보불가 => 000000000128(0x00000080) / 두개 이상 제외시 해당 값을 합산한다. |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1442OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1442OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `pastprice` | 이전가 | Y | Number | 8 |  |
| `pastsign` | 이전가대비구분 | Y | String | 1 |  |
| `pastchange` | 이전가대비 | Y | Number | 8 |  |
| `pastdiff` | 이전가대비율 | Y | Number | 6.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1449 · 가격대별매매비중조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1449InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `dategb` | 일자구분 | Y | String | 1 | 1@당일 2@전일 3@당일+전일 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1449OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `msvolume` | 매수체결량 | Y | Number | 12 |  |
| `mdvolume` | 매도체결량 | Y | Number | 12 |  |

**t1449OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `price` | 체결가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `tickdiff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결수량 | Y | Number | 12 |  |
| `diff` | 비중 | Y | Number | 6.2 |  |
| `mdvolume` | 매도체결량 | Y | Number | 12 |  |
| `msvolume` | 매수체결량 | Y | Number | 12 |  |
| `msdiff` | 매수비율 | Y | Number | 6.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1471 · 시간대별호가잔량추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1471InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `gubun` | 분구분 | Y | String | 2 | 00:30초 / 01:1분 / 02:2분 / 03:3분 / ..... |
| `time` | 시간 | Y | String | 6 | 기본값 : Space, 현재시간을 기준으로 함 / 연속조회시에 직전 조회결과인 / OutBlock의 time 값으로 설정 |
| `cnt` | 자료개수 | Y | String | 3 | 요청건수( 1 이상 500 이하값만 유효) / ex) 10건 요청시 "010" |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1471OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `time` | 시간CTS | Y | String | 6 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |

**t1471OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `time` | 체결시간 | Y | String | 6 |  |
| `preoffercha1` | 메도증감 | Y | Number | 12 |  |
| `offerrem1` | 매도우선잔량 | Y | Number | 12 |  |
| `offerho1` | 매도우선호가 | Y | Number | 8 |  |
| `bidho1` | 매수우선호가 | Y | Number | 8 |  |
| `bidrem1` | 매수우선잔량 | Y | Number | 12 |  |
| `prebidcha1` | 매수증감 | Y | Number | 12 |  |
| `totofferrem` | 총매도 | Y | Number | 12 |  |
| `totbidrem` | 총매수 | Y | Number | 12 |  |
| `totsun` | 순매수 | Y | Number | 12 |  |
| `msrate` | 매수비율 | Y | Number | 6.2 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1475 · 체결강도추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1475InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `vptype` | 상승하락 | Y | String | 1 | 시간별/일별 구분 0 : 시간별 1 : 일별 |
| `datacnt` | 데이터개수 | Y | Number | 4 | 스페이스 입력시 최대 20개 데이터 조회됨. |
| `date` | 기준일자 | Y | Number | 8 | 다음 조회시 입력. 이전 조회시 OutBlock.date값 입력 |
| `time` | 기준시간 | Y | Number | 6 | 다음 조회시 입력. 이전 조회시 OutBlock.time값 입력 |
| `rankcnt` | 랭크카운터 | Y | Number | 3 | 미사용 필드. |
| `gubun` | 조회구분 | Y | String | 1 | 일반 조회 : 0 차트 조회 : 1 OutBlock1의 volume 필드 값 구분함. 일반 : 누적거래량, 차트 : 체결량 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1475OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 기준일자 | Y | Number | 8 |  |
| `time` | 기준시간 | Y | Number | 6 |  |
| `rankcnt` | 랭크카운터 | Y | Number | 3 |  |

**t1475OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `datetime` | 일자 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `todayvp` | 당일VP | Y | Number | 8.2 |  |
| `ma5vp` | 5일MAVP | Y | Number | 8.2 |  |
| `ma20vp` | 20일MAVP | Y | Number | 8.2 |  |
| `ma60vp` | 60일MAVP | Y | Number | 8.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1486 · 시간별예상체결가  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1486InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `cts_time` | 시간CTS | Y | String | 10 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `cnt` | 조회건수 | Y | Object | 4 | 0020 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1486OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_time` | 시간CTS | Y | String | 10 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

**t1486OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 8 |  |
| `price` | 예상체결가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 예상체결량 | Y | Number | 12 |  |
| `offerho1` | 매도호가 | Y | Number | 8 |  |
| `bidho1` | 매수호가 | Y | Number | 8 |  |
| `offerrem1` | 매도잔량 | Y | Number | 12 |  |
| `bidrem1` | 매수잔량 | Y | Number | 12 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1488 · 예상체결가등락율상위조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1488InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 거래소구분 | Y | String | 1 | 0:전체 1:코스피 2:코스닥 |
| `sign` | 상하락구분 | Y | String | 1 | 1:상승 2:하락 |
| `jgubun` | 장구분 | Y | String | 1 | 1:장전 2:장후 3:직전대비 |
| `jongchk` | 종목체크 | Y | String | 12 | 대상제외값 0x00000080:관리종목 0x00000100:시장경보 0x00000200:거래정지 0x00004000:우선주 0x00200000:증거금50/100 0x00400000:증거금50 0x00800000:증거금100 0x01000000:정리매매 0x04000000:투자유의 0x80000000:불성실공시 |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `volume` | 거래량 | Y | String | 1 | 전체@0 1만주이상@1 5만주이상@2 10만주이상@3 50만주이상@4 백만주이상@5 |
| `yesprice` | 예상체결시작가격 | Y | Number | 8 | yesprice <= 예상체결가 인 종목 |
| `yeeprice` | 예상체결종료가격 | Y | Number | 8 | 예상체결가 <= yeeprice 인 종목 |
| `yevolume` | 예상체결량 | Y | Number | 12 | 예상체결량 >= yevolume 인 종목 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1488OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1488OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `offerrem` | 매도잔량 | Y | Number | 12 |  |
| `offerho` | 매도호가 | Y | Number | 8 |  |
| `bidho` | 매수호가 | Y | Number | 8 |  |
| `bidrem` | 매수잔량 | Y | Number | 12 |  |
| `cnt` | 연속일수 | Y | Number | 4 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `jkrate` | 증거금율 | Y | String | 3 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8407 · API용주식멀티현재가조회  (초당 5)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8407InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `nrec` | 건수 | Y | Number | 3 | 최대 50개까지 |
| `shcode` | 종목코드 | Y | String | 300 | 구분자 없이 종목코드를 붙여서 입력 / 078020, 000660, 005930 을 전송시 '078020000660005930' 을 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8407OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `hname` | 종목명 | Y | String | 40 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `offerho` | 매도호가 | Y | Number | 8 |  |
| `bidho` | 매수호가 | Y | Number | 8 |  |
| `cvolume` | 체결수량 | Y | Number | 8 |  |
| `chdegree` | 체결강도 | Y | Number | 9.2 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `value` | 거래대금(백만) | Y | Number | 12 |  |
| `offerrem` | 우선매도잔량 | Y | Number | 12 |  |
| `bidrem` | 우선매수잔량 | Y | Number | 12 |  |
| `totofferrem` | 총매도잔량 | Y | Number | 12 |  |
| `totbidrem` | 총매수잔량 | Y | Number | 12 |  |
| `jnilclose` | 전일종가 | Y | Number | 8 |  |
| `uplmtprice` | 상한가 | Y | Number | 8 |  |
| `dnlmtprice` | 하한가 | Y | Number | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8450 · (통합)주식현재가호가조회2 API용  (초당 10)

_요청_

**t8450InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8450OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `jnilclose` | 전일종가(기준가) | Y | Number | 8 |  |
| `offerho1` | 매도호가1 | Y | Number | 8 |  |
| `bidho1` | 매수호가1 | Y | Number | 8 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 12 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 12 |  |
| `offerho2` | 매도호가2 | Y | Number | 8 |  |
| `bidho2` | 매수호가2 | Y | Number | 8 |  |
| `offerrem2` | 매도호가수량2 | Y | Number | 12 |  |
| `bidrem2` | 매수호가수량2 | Y | Number | 12 |  |
| `offerho3` | 매도호가3 | Y | Number | 8 |  |
| `bidho3` | 매수호가3 | Y | Number | 8 |  |
| `offerrem3` | 매도호가수량3 | Y | Number | 12 |  |
| `bidrem3` | 매수호가수량3 | Y | Number | 12 |  |
| `offerho4` | 매도호가4 | Y | Number | 8 |  |
| `bidho4` | 매수호가4 | Y | Number | 8 |  |
| `offerrem4` | 매도호가수량4 | Y | Number | 12 |  |
| `bidrem4` | 매수호가수량4 | Y | Number | 12 |  |
| `offerho5` | 매도호가5 | Y | Number | 8 |  |
| `bidho5` | 매수호가5 | Y | Number | 8 |  |
| `offerrem5` | 매도호가수량5 | Y | Number | 12 |  |
| `bidrem5` | 매수호가수량5 | Y | Number | 12 |  |
| `offerho6` | 매도호가6 | Y | Number | 8 |  |
| `bidho6` | 매수호가6 | Y | Number | 8 |  |
| `offerrem6` | 매도호가수량6 | Y | Number | 12 |  |
| `bidrem6` | 매수호가수량6 | Y | Number | 12 |  |
| `offerho7` | 매도호가7 | Y | Number | 8 |  |
| `bidho7` | 매수호가7 | Y | Number | 8 |  |
| `offerrem7` | 매도호가수량7 | Y | Number | 12 |  |
| `bidrem7` | 매수호가수량7 | Y | Number | 12 |  |
| `offerho8` | 매도호가8 | Y | Number | 8 |  |
| `bidho8` | 매수호가8 | Y | Number | 8 |  |
| `offerrem8` | 매도호가수량8 | Y | Number | 12 |  |
| `bidrem8` | 매수호가수량8 | Y | Number | 12 |  |
| `offerho9` | 매도호가9 | Y | Number | 8 |  |
| `bidho9` | 매수호가9 | Y | Number | 8 |  |
| `offerrem9` | 매도호가수량9 | Y | Number | 12 |  |
| `bidrem9` | 매수호가수량9 | Y | Number | 12 |  |
| `offerho10` | 매도호가10 | Y | Number | 8 |  |
| `bidho10` | 매수호가10 | Y | Number | 8 |  |
| `offerrem10` | 매도호가수량10 | Y | Number | 12 |  |
| `bidrem10` | 매수호가수량10 | Y | Number | 12 |  |
| `offer` | 매도호가수량합 | Y | Number | 12 |  |
| `bid` | 매수호가수량합 | Y | Number | 12 |  |
| `hotime` | 수신시간 | Y | String | 8 |  |
| `yeprice` | 예상체결가격 | Y | Number | 8 |  |
| `yevolume` | 예상체결수량 | Y | Number | 12 |  |
| `yesign` | 예상체결전일구분 | Y | String | 1 |  |
| `yechange` | 예상체결전일대비 | Y | Number | 8 |  |
| `yediff` | 예상체결등락율 | Y | Number | 6.2 |  |
| `tmoffer` | 시간외매도잔량 | Y | Number | 12 |  |
| `tmbid` | 시간외매수잔량 | Y | Number | 12 |  |
| `ho_status` | 동시구분 | Y | String | 1 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `uplmtprice` | 상한가 | Y | Number | 8 |  |
| `dnlmtprice` | 하한가 | Y | Number | 8 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `nxt_offerrem1` | NXT매도호가수량1 | Y | Number | 12 |  |
| `nxt_bidrem1` | NXT매수호가수량1 | Y | Number | 12 |  |
| `nxt_offerrem2` | NXT매도호가수량2 | Y | Number | 12 |  |
| `nxt_bidrem2` | NXT매수호가수량2 | Y | Number | 12 |  |
| `nxt_offerrem3` | NXT매도호가수량3 | Y | Number | 12 |  |
| `nxt_bidrem3` | NXT매수호가수량3 | Y | Number | 12 |  |
| `nxt_offerrem4` | NXT매도호가수량4 | Y | Number | 12 |  |
| `nxt_bidrem4` | NXT매수호가수량4 | Y | Number | 12 |  |
| `nxt_offerrem5` | NXT매도호가수량5 | Y | Number | 12 |  |
| `nxt_bidrem5` | NXT매수호가수량5 | Y | Number | 12 |  |
| `nxt_offerrem6` | NXT매도호가수량6 | Y | Number | 12 |  |
| `nxt_bidrem6` | NXT매수호가수량6 | Y | Number | 12 |  |
| `nxt_offerrem7` | NXT매도호가수량7 | Y | Number | 12 |  |
| `nxt_bidrem7` | NXT매수호가수량7 | Y | Number | 12 |  |
| `nxt_offerrem8` | NXT매도호가수량8 | Y | Number | 12 |  |
| `nxt_bidrem8` | NXT매수호가수량8 | Y | Number | 12 |  |
| `nxt_offerrem9` | NXT매도호가수량9 | Y | Number | 12 |  |
| `nxt_bidrem9` | NXT매수호가수량9 | Y | Number | 12 |  |
| `nxt_offerrem10` | NXT매도호가수량10 | Y | Number | 12 |  |
| `nxt_bidrem10` | NXT매수호가수량10 | Y | Number | 12 |  |
| `nxt_offer` | NXT매도호가수량합 | Y | Number | 12 |  |
| `nxt_bid` | NXT매수호가수량합 | Y | Number | 12 |  |
| `nxt_yeprice` | NXT예상체결가격 | Y | Number | 12 |  |
| `nxt_yevolume` | NXT예상체결수량 | Y | Number | 12 |  |
| `nxt_yesign` | NXT예상체결전일구분 | Y | String | 1 |  |
| `nxt_yechange` | NXT예상체결전일대비 | Y | Number | 8 |  |
| `nxt_yediff` | NXT예상체결등락율 | Y | Number | 6.2 |  |
| `nxt_ho_status` | NXT동시구분 | Y | String | 1 |  |
| `unx_offerrem1` | 통합매도호가수량1 | Y | Number | 12 |  |
| `unx_bidrem1` | 통합매수호가수량1 | Y | Number | 12 |  |
| `unx_offerrem2` | 통합매도호가수량2 | Y | Number | 12 |  |
| `unx_bidrem2` | 통합매수호가수량2 | Y | Number | 12 |  |
| `unx_offerrem3` | 통합매도호가수량3 | Y | Number | 12 |  |
| `unx_bidrem3` | 통합매수호가수량3 | Y | Number | 12 |  |
| `unx_offerrem4` | 통합매도호가수량4 | Y | Number | 12 |  |
| `unx_bidrem4` | 통합매수호가수량4 | Y | Number | 12 |  |
| `unx_offerrem5` | 통합매도호가수량5 | Y | Number | 12 |  |
| `unx_bidrem5` | 통합매수호가수량5 | Y | Number | 12 |  |
| `unx_offerrem6` | 통합매도호가수량6 | Y | Number | 12 |  |
| `unx_bidrem6` | 통합매수호가수량6 | Y | Number | 12 |  |
| `unx_offerrem7` | 통합매도호가수량7 | Y | Number | 12 |  |
| `unx_bidrem7` | 통합매수호가수량7 | Y | Number | 12 |  |
| `unx_offerrem8` | 통합매도호가수량8 | Y | Number | 12 |  |
| `unx_bidrem8` | 통합매수호가수량8 | Y | Number | 12 |  |
| `unx_offerrem9` | 통합매도호가수량9 | Y | Number | 12 |  |
| `unx_bidrem9` | 통합매수호가수량9 | Y | Number | 12 |  |
| `unx_offerrem10` | 통합매도호가수량10 | Y | Number | 12 |  |
| `unx_bidrem10` | 통합매수호가수량10 | Y | Number | 12 |  |
| `unx_offer` | 통합매도호가수량합 | Y | Number | 12 |  |
| `unx_bid` | 통합매수호가수량합 | Y | Number | 12 |  |
| `krx_midprice` | KRX중간가격 | Y | Number | 8 |  |
| `krx_offermidsumrem` | KRX매도중간가잔량합계수량 | Y | Number | 9 |  |
| `krx_bidmidsumrem` | KRX매수중간가잔량합계수량 | Y | Number | 9 |  |
| `nxt_midprice` | NXT중간가격 | Y | Number | 8 |  |
| `nxt_offermidsumrem` | NXT매도중간가잔량합계수량 | Y | Number | 9 |  |
| `nxt_bidmidsumrem` | NXT매수중간가잔량합계수량 | Y | Number | 9 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |
| `krx_midsumrem` | KRX중간가잔량합계수량 | Y | Number | 9 |  |
| `krx_midsumremgubun` | KRX중간가잔량구분(''없음'1'매도'2'매수) | Y | String | 1 |  |
| `nxt_midsumrem` | NXT중간가잔량합계수량 | Y | Number | 9 |  |
| `nxt_midsumremgubun` | NXT중간가잔량구분(''없음'1'매도'2'매수) | Y | String | 1 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8454 · (통합)주식시간대별체결2 API용  (초당 1)

_요청_

**t8454InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `cvolume` | 특이거래량 | Y | Number | 12 |  |
| `starttime` | 시작시간 | Y | String | 4 |  |
| `endtime` | 종료시간 | Y | String | 4 |  |
| `cts_time` | 시간CTS | Y | String | 10 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8454OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `cts_time` | 시간CTS | Y | String | 10 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

**t8454OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결수량 | Y | Number | 12 |  |
| `chdegree` | 체결강도 | Y | Number | 8.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `mdvolume` | 매도체결수량 | Y | Number | 12 |  |
| `mdchecnt` | 매도체결건수 | Y | Number | 8 |  |
| `msvolume` | 매수체결수량 | Y | Number | 12 |  |
| `mschecnt` | 매수체결건수 | Y | Number | 8 |  |
| `revolume` | 순체결량 | Y | Number | 12 |  |
| `rechecnt` | 순체결건수 | Y | Number | 8 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t9945 · 주식마스터조회API용  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9945InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분(KSP:1KSD:2) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9945OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 40 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `etfchk` | ETF구분 | Y | String | 1 |  |
| `nxt_chk` | NXT상장구분 | Y | String | 1 | 1:NXT 거래소 제공 / 0:NXT 거래소 미제공 |
| `filler` | filler | Y | String | 4 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [선물/옵션] 실시간 시세 — `/websocket/futureoption` (31 TR)

### C01 · 선물주문체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `accno` | 계좌번호 | Y | String | 	11 |  |
| `user` | 조작자ID | Y | String | 	8 |  |
| `seq` | 일련번호 | Y | String | 11 |  |
| `trcode` | trcode | Y | String | 	11 |  |
| `megrpno` | 매칭그룹번호 | Y | String | 2 |  |
| `boardid` | 보드ID | Y | String | 2 |  |
| `memberno` | 회원번호 | Y | String | 	5 |  |
| `bpno` | 지점번호 | Y | String | 	5 |  |
| `ordno` | 주문번호 | Y | String | 	10 |  |
| `ordordno` | 원주문번호 | Y | String | 	10 |  |
| `expcode` | 종목코드 | Y | String | 	12 |  |
| `yakseq` | 약정번호 | Y | String | 	11 |  |
| `cheprice` | 체결가격 | Y | String | 	11.2 |  |
| `chevol` | 체결수량 | Y | String | 	10 |  |
| `sessionid` | 세션ID | Y | String | 	2 |  |
| `chedate` | 체결일자 | Y | String | 	8 |  |
| `chetime` | 체결시각 | Y | String | 	9 |  |
| `spdprc1` | 최근월체결가격 | Y | String | 	11.2 |  |
| `spdprc2` | 차근월체결가격 | Y | String | 	11.2 |  |
| `dosugb` | 매도수구분 | Y | String | 	1 |  |
| `accno1` | 계좌번호1 | Y | String | 	12 |  |
| `sihogagb` | 시장조성호가구분 | Y | String | 	1 |  |
| `jakino` | 위탁사번호 | Y | String | 	5 |  |
| `daeyong` | 대용주권계좌번호 | Y | String | 	12 |  |
| `mem_filler` | mem_filler | Y | String | 7 |  |
| `mem_accno` | mem_accno | Y | String | 11 |  |
| `mem_filler` | mem_filler1 | Y | String | 42 |  |

### CD0 · 상품선물실시간상하한가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `gubun` | 접속매매여부 | Y | String | 	1 |  |
| `dy_gubun` | 실시간가격제한여부 | Y | String | 	1 |  |
| `dy_uplmtprice` | 실시간상한가 | Y | String | 	8.2 |  |
| `dy_dnlmtprice` | 실시간하한가 | Y | String | 	8.2 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |

### FC9 · KOSPI200선물체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `chetime` | 체결시간 | Y | String | 6 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 9.2 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `price` | 현재가 | Y | String | 9.2 |  |
| `open` | 시가 | Y | String | 9.2 |  |
| `high` | 고가 | Y | String | 9.2 |  |
| `low` | 저가 | Y | String | 9.2 |  |
| `cgubun` | 체결구분 | Y | String | 	1 |  |
| `cvolume` | 체결량 | Y | String | 	6 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `value` | 누적거래대금 | Y | String | 	12 |  |
| `mdvolume` | 매도누적체결량 | Y | String | 	12 |  |
| `mdchecnt` | 매도누적체결건수 | Y | String | 	8 |  |
| `msvolume` | 매수누적체결량 | Y | String | 	12 |  |
| `mschecnt` | 매수누적체결건수 | Y | String | 	8 |  |
| `cpower` | 체결강도 | Y | String | 	9.2 |  |
| `offerho1` | 매도호가1 | Y | String | 9.2 |  |
| `bidho1` | 매수호가1 | Y | String | 9.2 |  |
| `openyak` | 미결제약정수량 | Y | String | 	8 |  |
| `k200jisu` | KOSPI200지수 | Y | String | 9.2 |  |
| `theoryprice` | 이론가 | Y | String | 9.2 |  |
| `kasis` | 괴리율 | Y | String | 6.2 |  |
| `sbasis` | 시장BASIS | Y | String | 9.2 |  |
| `ibasis` | 이론BASIS | Y | String | 9.2 |  |
| `openyakcha` | 미결제약정증감 | Y | String | 	8 |  |
| `jgubun` | 장운영정보 | Y | String | 	2 |  |
| `jnilvolume` | 전일동시간대거래량 | Y | String | 	12 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |

### FD0 · KOSPI200선물실시간상하한가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `gubun` | 접속매매여부 | Y | String | 	1 |  |
| `dy_gubun` | 실시간가격제한여부 | Y | String | 	1 |  |
| `dy_uplmtprice` | 실시간상한가 | Y | String | 	8.2 |  |
| `dy_dnlmtprice` | 실시간하한가 | Y | String | 	8.2 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |

### FH9 · KOSPI200선물호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `offerho1` | 매도호가1 | Y | String | 9.2 |  |
| `bidho1` | 매수호가1 | Y | String | 9.2 |  |
| `offerrem1` | 매도호가수량1 | Y | String | 	6 |  |
| `bidrem1` | 매수호가수량1 | Y | String | 	6 |  |
| `offercnt1` | 매도호가건수1 | Y | String | 	5 |  |
| `bidcnt1` | 매수호가건수1 | Y | String | 	5 |  |
| `offerho2` | 매도호가2 | Y | String | 9.2 |  |
| `bidho2` | 매수호가2 | Y | String | 9.2 |  |
| `offerrem2` | 매도호가수량2 | Y | String | 	6 |  |
| `bidrem2` | 매수호가수량2 | Y | String | 	6 |  |
| `offercnt2` | 매도호가건수2 | Y | String | 	5 |  |
| `bidcnt2` | 매수호가건수2 | Y | String | 	5 |  |
| `offerho3` | 매도호가3 | Y | String | 9.2 |  |
| `bidho3` | 매수호가3 | Y | String | 9.2 |  |
| `offerrem3` | 매도호가수량3 | Y | String | 	6 |  |
| `bidrem3` | 매수호가수량3 | Y | String | 	6 |  |
| `offercnt3` | 매도호가건수3 | Y | String | 	5 |  |
| `bidcnt3` | 매수호가건수3 | Y | String | 	5 |  |
| `offerho4` | 매도호가4 | Y | String | 9.2 |  |
| `bidho4` | 매수호가4 | Y | String | 9.2 |  |
| `offerrem4` | 매도호가수량4 | Y | String | 	6 |  |
| `bidrem4` | 매수호가수량4 | Y | String | 	6 |  |
| `offercnt4` | 매도호가건수4 | Y | String | 	5 |  |
| `bidcnt4` | 매수호가건수4 | Y | String | 	5 |  |
| `offerho5` | 매도호가5 | Y | String | 9.2 |  |
| `bidho5` | 매수호가5 | Y | String | 9.2 |  |
| `offerrem5` | 매도호가수량5 | Y | String | 	6 |  |
| `bidrem5` | 매수호가수량5 | Y | String | 	6 |  |
| `offercnt5` | 매도호가건수5 | Y | String | 	5 |  |
| `bidcnt5` | 매수호가건수5 | Y | String | 	5 |  |
| `totofferrem` | 매도호가총수량 | Y | String | 	6 |  |
| `totbidrem` | 매수호가총수량 | Y | String | 	6 |  |
| `totoffercnt` | 매도호가총건수 | Y | String | 	5 |  |
| `totbidcnt` | 매수호가총건수 | Y | String | 	5 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |
| `danhochk` | 단일가호가여부 | Y | String | 	1 |  |
| `alloc_gubun` | 배분적용구분 | Y | String | 	1 |  |

### FX9 · KOSPI200선물가격제한폭확대  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `upstep` | 적용상한단계 | Y | String | 	2 |  |
| `dnstep` | 적용하한단계 | Y | String | 	2 |  |
| `uplmtprice` | 적용상한가 | Y | String | 9.2 |  |
| `dnlmtprice` | 적용하한가 | Y | String | 9.2 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |

### H01 · 선물주문정정취소  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |

### JC0 · 주식선물체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `futcode` | 단축코드 | Y | String | 8 |  |
| `chetime` | 체결시간 | Y | String | 6 |  |
| `sign` | 대비기호 | Y | String | 1 |  |
| `change` | 전일대비 | Y | String | 10 |  |
| `drate` | 등락율 | Y | String | 6.2 |  |
| `price` | 현재가 | Y | String | 10 |  |
| `open` | 시가 | Y | String | 10 |  |
| `high` | 고가 | Y | String | 10 |  |
| `low` | 저가 | Y | String | 10 |  |
| `cgubun` | 체결구분 | Y | String | 1 |  |
| `cvolume` | 체결량 | Y | String | 6 |  |
| `volume` | 누적거래량 | Y | String | 12 |  |
| `value` | 누적거래대금 | Y | String | 15 |  |
| `mdvolume` | 매도누적체결량 | Y | String | 12 |  |
| `mdchecnt` | 매도누적체결건수 | Y | String | 8 |  |
| `msvolume` | 매수누적체결량 | Y | String | 12 |  |
| `mschecnt` | 매수누적체결건수 | Y | String | 8 |  |
| `cpower` | 체결강도 | Y | String | 9.2 |  |
| `offerho1` | 매도호가1 | Y | String | 10 |  |
| `bidho1` | 매수호가1 | Y | String | 10 |  |
| `openyak` | 미결제약정수량 | Y | String | 8 |  |
| `k200jisu` | KOSPI200지수 | Y | String | 6.2 |  |
| `theoryprice` | 이론가 | Y | String | 8 |  |
| `kasis` | 괴리율 | Y | String | 6.3 |  |
| `sbasis` | 시장BASIS | Y | String | 6 |  |
| `ibasis` | 이론BASIS | Y | String | 6 |  |
| `openyakcha` | 미결제약정증감 | Y | String | 8 |  |
| `jgubun` | 장운영정보 | Y | String | 2 |  |
| `jnilvolume` | 전일동시간대거래량 | Y | String | 12 |  |
| `basprice` | 기초자산현재가 | Y | String | 8 |  |

### JD0 · 주식선물실시간상하한가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `gubun` | 접속매매여부 | Y | String | 	1 |  |
| `dy_gubun` | 실시간가격제한여부 | Y | String | 	1 |  |
| `dy_uplmtprice` | 실시간상한가 | Y | String | 	10 |  |
| `dy_dnlmtprice` | 실시간하한가 | Y | String | 	10 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |

### JH0 · 주식선물호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `futcode` | 단축코드 | Y | String | 	8 |  |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `offerho1` | 매도호가1 | Y | String | 	10 |  |
| `bidho1` | 매수호가1 | Y | String | 	10 |  |
| `offerrem1` | 매도호가수량1 | Y | String | 	7 |  |
| `bidrem1` | 매수호가수량1 | Y | String | 	7 |  |
| `offercnt1` | 매도호가건수1 | Y | String | 	5 |  |
| `bidcnt1` | 매수호가건수1 | Y | String | 	5 |  |
| `offerho2` | 매도호가2 | Y | String | 	10 |  |
| `bidho2` | 매수호가2 | Y | String | 	10 |  |
| `offerrem2` | 매도호가수량2 | Y | String | 	7 |  |
| `bidrem2` | 매수호가수량2 | Y | String | 	7 |  |
| `offercnt2` | 매도호가건수2 | Y | String | 	5 |  |
| `bidcnt2` | 매수호가건수2 | Y | String | 	5 |  |
| `offerho3` | 매도호가3 | Y | String | 	10 |  |
| `bidho3` | 매수호가3 | Y | String | 	10 |  |
| `offerrem3` | 매도호가수량3 | Y | String | 	7 |  |
| `bidrem3` | 매수호가수량3 | Y | String | 	7 |  |
| `offercnt3` | 매도호가건수3 | Y | String | 	5 |  |
| `bidcnt3` | 매수호가건수3 | Y | String | 	5 |  |
| `offerho4` | 매도호가4 | Y | String | 	10 |  |
| `bidho4` | 매수호가4 | Y | String | 	10 |  |
| `offerrem4` | 매도호가수량4 | Y | String | 	7 |  |
| `bidrem4` | 매수호가수량4 | Y | String | 	7 |  |
| `offercnt4` | 매도호가건수4 | Y | String | 	5 |  |
| `bidcnt4` | 매수호가건수4 | Y | String | 	5 |  |
| `offerho5` | 매도호가5 | Y | String | 	10 |  |
| `bidho5` | 매수호가5 | Y | String | 	10 |  |
| `offerrem5` | 매도호가수량5 | Y | String | 	7 |  |
| `bidrem5` | 매수호가수량5 | Y | String | 	7 |  |
| `offercnt5` | 매도호가건수5 | Y | String | 	5 |  |
| `bidcnt5` | 매수호가건수5 | Y | String | 	5 |  |
| `offerho6` | 매도호가6 | Y | String | 	10 |  |
| `bidho6` | 매수호가6 | Y | String | 	10 |  |
| `offerrem6` | 매도호가수량6 | Y | String | 	7 |  |
| `bidrem6` | 매수호가수량6 | Y | String | 	7 |  |
| `offercnt6` | 매도호가건수6 | Y | String | 	5 |  |
| `bidcnt6` | 매수호가건수6 | Y | String | 	5 |  |
| `offerho7` | 매도호가7 | Y | String | 	10 |  |
| `bidho7` | 매수호가7 | Y | String | 	10 |  |
| `offerrem7` | 매도호가수량7 | Y | String | 	7 |  |
| `bidrem7` | 매수호가수량7 | Y | String | 	7 |  |
| `offercnt7` | 매도호가건수7 | Y | String | 	5 |  |
| `bidcnt7` | 매수호가건수7 | Y | String | 	5 |  |
| `offerho8` | 매도호가8 | Y | String | 	10 |  |
| `bidho8` | 매수호가8 | Y | String | 	10 |  |
| `offerrem8` | 매도호가수량8 | Y | String | 	7 |  |
| `bidrem8` | 매수호가수량8 | Y | String | 	7 |  |
| `offercnt8` | 매도호가건수8 | Y | String | 	5 |  |
| `bidcnt8` | 매수호가건수8 | Y | String | 	5 |  |
| `offerho9` | 매도호가9 | Y | String | 	10 |  |
| `bidho9` | 매수호가9 | Y | String | 	10 |  |
| `offerrem9` | 매도호가수량9 | Y | String | 	7 |  |
| `bidrem9` | 매수호가수량9 | Y | String | 	7 |  |
| `offercnt9` | 매도호가건수9 | Y | String | 	5 |  |
| `bidcnt9` | 매수호가건수9 | Y | String | 	5 |  |
| `offerho10` | 매도호가10 | Y | String | 	10 |  |
| `bidho10` | 매수호가10 | Y | String | 	10 |  |
| `offerrem10` | 매도호가수량10 | Y | String | 	7 |  |
| `bidrem10` | 매수호가수량10 | Y | String | 	7 |  |
| `offercnt10` | 매도호가건수10 | Y | String | 	5 |  |
| `bidcnt10` | 매수호가건수10 | Y | String | 	5 |  |
| `totofferrem` | 매도호가총수량 | Y | String | 	8 |  |
| `totbidrem` | 매수호가총수량 | Y | String | 	8 |  |
| `totoffercnt` | 매도호가총건수 | Y | String | 	5 |  |
| `totbidcnt` | 매수호가총건수 | Y | String | 	5 |  |
| `danhochk` | 단일가호가여부 | Y | String | 	1 |  |
| `alloc_gubun` | 배분적용구분 | Y | String | 	1 |  |

### JX0 · 주식선물가격제한폭확대  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `upstep` | 적용상한단계 | Y | String | 	2 |  |
| `dnstep` | 적용하한단계 | Y | String | 	2 |  |
| `uplmtprice` | 적용상한가 | Y | String | 	10 |  |
| `dnlmtprice` | 적용하한가 | Y | String | 	10 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |

### O01 · 선물접수  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |

### OC0 · KOSPI200옵션체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `chetime` | 체결시간 | Y | String | 	6 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	6.2 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `price` | 현재가 | Y | String | 	6.2 |  |
| `open` | 시가 | Y | String | 	6.2 |  |
| `high` | 고가 | Y | String | 	6.2 |  |
| `low` | 저가 | Y | String | 	6.2 |  |
| `cgubun` | 체결구분 | Y | String | 	1 |  |
| `cvolume` | 체결량 | Y | String | 	6 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `value` | 누적거래대금 | Y | String | 	12 |  |
| `mdvolume` | 매도누적체결량 | Y | String | 	12 |  |
| `mdchecnt` | 매도누적체결건수 | Y | String | 	8 |  |
| `msvolume` | 매수누적체결량 | Y | String | 	12 |  |
| `mschecnt` | 매수누적체결건수 | Y | String | 	8 |  |
| `cpower` | 체결강도 | Y | String | 	9.2 |  |
| `offerho1` | 매도호가1 | Y | String | 	6.2 |  |
| `bidho1` | 매수호가1 | Y | String | 	6.2 |  |
| `openyak` | 미결제약정수량 | Y | String | 	8 |  |
| `k200jisu` | KOSPI200지수 | Y | String | 	6.2 |  |
| `eqva` | KOSPI등가 | Y | String | 	7.2 |  |
| `theoryprice` | 이론가 | Y | String | 	6.2 |  |
| `impv` | 내재변동성 | Y | String | 	6.2 |  |
| `openyakcha` | 미결제약정증감 | Y | String | 	8 |  |
| `timevalue` | 시간가치 | Y | String | 	6.2 |  |
| `jgubun` | 장운영정보 | Y | String | 	2 |  |
| `jnilvolume` | 전일동시간대거래량 | Y | String | 	12 |  |
| `optcode` | 단축코드 | Y | String | 	8 |  |

### OD0 · KOSPI200옵션실시간상하한가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `gubun` | 접속매매여부 | Y | String | 	1 |  |
| `dy_gubun` | 실시간가격제한여부 | Y | String | 	1 |  |
| `dy_uplmtprice` | 실시간상한가 | Y | String | 	8.2 |  |
| `dy_dnlmtprice` | 실시간하한가 | Y | String | 	8.2 |  |
| `opttcode` | 단축코드 | Y | String | 	8 |  |

### OH0 · KOSPI200옵션호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `offerho1` | 매도호가1 | Y | String | 	6.2 |  |
| `bidho1` | 매수호가1 | Y | String | 	6.2 |  |
| `offerrem1` | 매도호가수량1 | Y | String | 	7 |  |
| `bidrem1` | 매수호가수량1 | Y | String | 	7 |  |
| `offercnt1` | 매도호가건수1 | Y | String | 	5 |  |
| `bidcnt1` | 매수호가건수1 | Y | String | 	5 |  |
| `offerho2` | 매도호가2 | Y | String | 	6.2 |  |
| `bidho2` | 매수호가2 | Y | String | 	6.2 |  |
| `offerrem2` | 매도호가수량2 | Y | String | 	7 |  |
| `bidrem2` | 매수호가수량2 | Y | String | 	7 |  |
| `offercnt2` | 매도호가건수2 | Y | String | 	5 |  |
| `bidcnt2` | 매수호가건수2 | Y | String | 	5 |  |
| `offerho3` | 매도호가3 | Y | String | 	6.2 |  |
| `bidho3` | 매수호가3 | Y | String | 	6.2 |  |
| `offerrem3` | 매도호가수량3 | Y | String | 	7 |  |
| `bidrem3` | 매수호가수량3 | Y | String | 	7 |  |
| `offercnt3` | 매도호가건수3 | Y | String | 	5 |  |
| `bidcnt3` | 매수호가건수3 | Y | String | 	5 |  |
| `offerho4` | 매도호가4 | Y | String | 	6.2 |  |
| `bidho4` | 매수호가4 | Y | String | 	6.2 |  |
| `offerrem4` | 매도호가수량4 | Y | String | 	7 |  |
| `bidrem4` | 매수호가수량4 | Y | String | 	7 |  |
| `offercnt4` | 매도호가건수4 | Y | String | 	5 |  |
| `bidcnt4` | 매수호가건수4 | Y | String | 	5 |  |
| `offerho5` | 매도호가5 | Y | String | 	6.2 |  |
| `bidho5` | 매수호가5 | Y | String | 	6.2 |  |
| `offerrem5` | 매도호가수량5 | Y | String | 	7 |  |
| `bidrem5` | 매수호가수량5 | Y | String | 	7 |  |
| `offercnt5` | 매도호가건수5 | Y | String | 	5 |  |
| `bidcnt5` | 매수호가건수5 | Y | String | 	5 |  |
| `totofferrem` | 매도호가총수량 | Y | String | 	7 |  |
| `totbidrem` | 매수호가총수량 | Y | String | 	7 |  |
| `totoffercnt` | 매도호가총건수 | Y | String | 	5 |  |
| `totbidcnt` | 매수호가총건수 | Y | String | 	5 |  |
| `optcode` | 단축코드 | Y | String | 	8 |  |
| `danhochk` | 단일가호가여부 | Y | String | 	1 |  |
| `alloc_gubun` | 배분적용구분 | Y | String | 	1 |  |

### OMG · KOSPI200옵션민감도  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `chetime` | 체결시간 | Y | String | 6 |  |
| `actprice` | 행사가 | Y | String | 	6.2 |  |
| `k200jisu` | KOSPI200지수 | Y | String | 	6.2 |  |
| `fut200jisu` | 선물가격 | Y | String | 	6.2 |  |
| `price` | 현재가 | Y | String | 	6.2 |  |
| `capimpv` | 대표내재변동성 | Y | String | 	6.2 |  |
| `impv` | 내재변동성 | Y | String | 	6.2 |  |
| `delt` | 델타(블랙숄즈) | Y | String | 	7.4 |  |
| `gama` | 감마(블랙숄즈) | Y | String | 	7.4 |  |
| `ceta` | 세타(블랙숄즈) | Y | String | 	7.4 |  |
| `vega` | 베가(블랙숄즈) | Y | String | 	7.4 |  |
| `rhox` | 로우(블랙숄즈) | Y | String | 	7.4 |  |
| `theoryprice` | 이론가(블랙숄즈) | Y | String | 	6.2 |  |
| `bimpv` | 전일가내재변동성 | Y | String | 	6.2 |  |
| `offerimpv` | 매도가내재변동성 | Y | String | 	6.2 |  |
| `bidimpv` | 매수가내재변동성 | Y | String | 	6.2 |  |
| `optcode` | 옵션코드 | Y | String | 	8 |  |

### OX0 · KOSPI200옵션가격제한폭확대  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `upstep` | 적용상한단계 | Y | String | 	2 |  |
| `dnstep` | 적용하한단계 | Y | String | 	2 |  |
| `uplmtprice` | 적용상한가 | Y | String | 	6.2 |  |
| `dnlmtprice` | 적용하한가 | Y | String | 	6.2 |  |
| `opttcode` | 단축코드 | Y | String | 	8 |  |

### YC3 · 상품선물예상체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `ychetime` | 예상체결시간 | Y | String | 	6 |  |
| `yeprice` | 예상체결가격 | Y | String | 	9.2 |  |
| `yevolume` | 예상체결수량 | Y | String | 	6 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 	1 |  |
| `jnilchange` | 예상체결가전일종가대비 | Y | String | 	9.2 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | String | 	9.2 |  |
| `shcode` | 단축코드 | Y | String | 	8 |  |

### YF9 · 지수선물예상체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `ychetime` | 예상체결시간 | Y | String | 	6 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `yeprice` | 예상체결가격 | Y | String | 9.2 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 	1 |  |
| `jnilchange` | 예상체결가전일종가대비 | Y | String | 9.2 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | String | 9.2 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |
| `expct_ccls_q` | 예상체결수량 | Y | String | 9 |  |

### YJC · 주식선물예상체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `ychetime` | 예상체결시간 | Y | String | 	6 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `yeprice` | 예상체결가격 | Y | String | 	10 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 	1 |  |
| `jnilchange` | 예상체결가전일종가대비 | Y | String | 	10 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | String | 	6.2 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |
| `expct_ccls_q` | 예상체결수량 | Y | String | 9 |  |

### YOC · 지수옵션예상체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `ychetime` | 예상체결시간 | Y | String | 	6 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `yeprice` | 예상체결가격 | Y | String | 	6.2 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 	1 |  |
| `jnilchange` | 예상체결가전일종가대비 | Y | String | 	6.2 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | String | 	6.2 |  |
| `optcode` | 단축코드 | Y | String | 	8 |  |
| `expct_ccls_q` | 예상체결수량 | Y | String | 9 |  |

### DC0 · KRX야간파생 체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tr_type` | 거래 Type | Y | String | 1 |  |
| `tr_key` | 단축코드 | N | String | 8 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자 | Y | String | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `chetime` | 체결시간 | Y | String | 6 |  |
| `change` | 전일대비 | Y | String | 	6.2 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `price` | 현재가 | Y | String | 	6.2 |  |
| `open` | 시가 | Y | String | 	6.2 |  |
| `high` | 고가 | Y | String | 	6.2 |  |
| `low` | 저가 | Y | String | 	6.2 |  |
| `cgubun` | 체결구분 | Y | String | 	1 |  |
| `cvolume` | 체결량 | Y | String | 	6 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `value` | 누적거래대금 | Y | String | 	12 |  |
| `mdvolume` | 매도누적체결량 | Y | String | 	12 |  |
| `mdchecnt` | 매도누적체결건수 | Y | String | 	8 |  |
| `msvolume` | 매수누적체결량 | Y | String | 	12 |  |
| `mschecnt` | 매수누적체결건수 | Y | String | 	8 |  |
| `cpower` | 체결강도 | Y | String | 	9.2 |  |
| `offerho1` | 매도호가1 | Y | String | 	6.2 |  |
| `bidho1` | 매수호가1 | Y | String | 	6.2 |  |
| `openyak` | 미결제약정수량 | Y | String | 	8 |  |
| `k200jisu` | KOSPI200지수 | Y | String | 	6.2 |  |
| `theoryprice` | 이론가 | Y | String | 	6.2 |  |
| `kasis` | 괴리율 | Y | String | 	6.2 |  |
| `sbasis` | 시장BASIS | Y | String | 	6.2 |  |
| `ibasis` | 이론BASIS | Y | String | 	6.2 |  |
| `openyakcha` | 미결제약정증감 | Y | String | 	8 |  |
| `jgubun` | 장운영정보 | Y | String | 	2 |  |
| `jnilvolume` | 전일동시간대거래량 | Y | String | 	12 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |
| `eqva` | KOSPI등가 | Y | Number | 7.2 |  |
| `impv` | 내재변동성 | Y | Number | 6.2 |  |
| `timevalue` | 시간가치 | Y | Number | 6.2 |  |

### O02 · KRX야간파생 선물접수  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tr_type` | 거래 Type | Y | String | 1 |  |
| `tr_key` | 단축코드 | N | String | 8 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `lineseq` | 라인일련번호 | Y | Number | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `accno` | 계좌번호 | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `len` | 헤더길이 | Y | Number | 6 |  |
| `gubun` | 헤더구분 | Y | String | 1 |  |
| `compress` | 압축구분 | Y | String | 1 |  |
| `encrypt` | 암호구분 | Y | String | 1 |  |
| `offset` | 공통시작지점 | Y | Number | 3 |  |
| `trcode` | TRCODE | Y | String | 8 |  |
| `compid` | 이용사번호 | Y | String | 3 |  |
| `userid` | 사용자ID | Y | String | 16 |  |
| `media` | 접속매체 | Y | String | 2 |  |
| `ifid` | I/F일련번호 | Y | String | 3 |  |
| `seq` | 전문일련번호 | Y | String | 9 |  |
| `trid` | TR추적ID | Y | String | 16 |  |
| `pubip` | 공인IP | Y | String | 12 |  |
| `prvip` | 사설IP | Y | String | 12 |  |
| `pcbpno` | 처리지점번호 | Y | String | 3 |  |
| `bpno` | 지점번호 | Y | String | 3 |  |
| `termno` | 단말번호 | Y | String | 8 |  |
| `lang` | 언어구분 | Y | String | 1 |  |
| `proctm` | AP처리시간 | Y | Number | 9 |  |
| `msgcode` | 메세지코드 | Y | String | 4 |  |
| `outgu` | 메세지출력구분 | Y | String | 1 |  |
| `compreq` | 압축요청구분 | Y | String | 1 |  |
| `funckey` | 기능키 | Y | String | 4 |  |
| `reqcnt` | 요청레코드개수 | Y | Number | 4 |  |
| `filler` | 예비영역 | Y | String | 6 |  |
| `cont` | 연속구분 | Y | String | 1 |  |
| `contkey` | 연속키값 | Y | String | 18 |  |
| `varlen` | 가변시스템길이 | Y | Number | 2 |  |
| `varhdlen` | 가변해더길이 | Y | Number | 2 |  |
| `varmsglen` | 가변메시지길이 | Y | Number | 2 |  |
| `trsrc` | 조회발원지 | Y | String | 1 |  |
| `eventid` | I/F이벤트ID | Y | String | 4 |  |
| `ifinfo` | I/F정보 | Y | String | 4 |  |
| `filler1` | 예비영역 | Y | String | 41 |  |
| `trcode1` | tr코드 | Y | String | 4 |  |
| `firmno` | 회사번호 | Y | String | 3 |  |
| `acntno` | 계좌번호 | Y | String | 11 |  |
| `acntno1` | 계좌번호 | Y | String | 9 |  |
| `acntnm` | 계좌명 | Y | String | 40 |  |
| `brnno` | 지점번호 | Y | String | 3 |  |
| `ordmktcode` | 주문시장코드 | Y | String | 2 |  |
| `ordno1` | 주문번호 | Y | String | 3 |  |
| `ordno` | 주문번호 | Y | Number | 7 |  |
| `orgordno1` | 원주문번호 | Y | String | 3 |  |
| `orgordno` | 원주문번호 | Y | Number | 7 |  |
| `prntordno` | 모주문번호 | Y | String | 3 |  |
| `prntordno1` | 모주문번호 | Y | Number | 7 |  |
| `isuno` | 종목번호 | Y | String | 12 |  |
| `fnoIsuno` | 선물옵션종목번호 | Y | String | 8 |  |
| `fnoIsunm` | 선물옵션종목명 | Y | String | 40 |  |
| `pdgrpcode` | 상품군분류코드 | Y | String | 2 |  |
| `fnoIsuptntp` | 선물옵션종목유형구분 | Y | String | 1 |  |
| `bnstp` | 매매구분 | Y | String | 1 |  |
| `mrctp` | 정정취소구분 | Y | String | 1 |  |
| `ordqty` | 주문수량 | Y | Number | 16 |  |
| `hogatype` | 호가유형코드 | Y | String | 2 |  |
| `mmgb` | 거래유형코드 | Y | String | 2 |  |
| `ordprc` | 주문가격 | Y | Number | 13.2 |  |
| `unercqty` | 미체결수량 | Y | Number | 16 |  |
| `commdacode` | 통신매체 | Y | String | 2 |  |
| `peeamtcode` | 수수료합산코드 | Y | String | 2 |  |
| `mgempno` | 관리사원 | Y | String | 9 |  |
| `fnotrdunitamt` | 선물옵션거래단위금액 | Y | Number | 19.8 |  |
| `trxtime` | 처리시각 | Y | String | 9 |  |
| `strtgcode` | 전략코드 | Y | String | 6 |  |
| `grpId` | 그룹Id | Y | String | 20 |  |
| `ordseqno` | 주문회차 | Y | String | 10 |  |
| `ptflno` | 포트폴리오번호 | Y | String | 10 |  |
| `bskno` | 바스켓번호 | Y | String | 10 |  |
| `trchno` | 트렌치번호 | Y | String | 10 |  |
| `Itemno` | 아이템번호 | Y | String | 10 |  |
| `userId` | 주문자Id | Y | String | 16 |  |
| `opdrtnno` | 운영지시번호 | Y | String | 12 |  |
| `rjtcode` | 부적격코드 | Y | String | 3 |  |
| `mrccnfqty` | 정정취소확인수량 | Y | Number | 16 |  |
| `orgordunercqty` | 원주문미체결수량 | Y | Number | 16 |  |
| `orgordmrcqty` | 원주문정정취소수량 | Y | Number | 16 |  |
| `ctrcttime` | 약정시각(체결시각) | Y | String | 8 |  |
| `ctrctno` | 약정번호 | Y | String | 10 |  |
| `execprc` | 체결가격 | Y | Number | 13.2 |  |
| `execqty` | 체결수량 | Y | Number | 16 |  |
| `newqty` | 신규체결수량 | Y | Number | 16 |  |
| `qdtqty` | 청산체결수량 | Y | Number | 16 |  |
| `lastqty` | 최종결제수량 | Y | Number | 16 |  |
| `lallexecqty` | 전체체결수량 | Y | Number | 16 |  |
| `allexecamt` | 전체체결금액 | Y | Number | 16 |  |
| `fnobalevaltp` | 잔고평가구분 | Y | String | 1 |  |
| `bnsplamt` | 매매손익금액 | Y | Number | 16 |  |
| `fnoIsuno1` | 선물옵션종목번호1 | Y | String | 8 |  |
| `bnstp1` | 매매구분1 | Y | String | 1 |  |
| `execprc1` | 체결가1 | Y | Number | 13.2 |  |
| `newqty1` | 신규체결수량1 | Y | Number | 16 |  |
| `qdtqty1` | 청산체결수량1 | Y | Number | 16 |  |
| `allexecamt1` | 전체체결금액1 | Y | Number | 16 |  |
| `fnoIsuno2` | 선물옵션종목번호2 | Y | String | 8 |  |
| `bnstp2` | 매매구분2 | Y | String | 1 |  |
| `execprc2` | 체결가2 | Y | Number | 13.2 |  |
| `newqty2` | 신규체결수량2 | Y | Number | 16 |  |
| `lqdtqty2` | 청산체결수량2 | Y | Number | 16 |  |
| `allexecamt2` | 전체체결금액2 | Y | Number | 16 |  |
| `dps` | 예수금 | Y | Number | 16 |  |
| `ftsubtdsgnamt` | 선물대용지정금액 | Y | Number | 16 |  |
| `mgn` | 증거금 | Y | Number | 16 |  |
| `mnymgn` | 증거금현금 | Y | Number | 16 |  |
| `ordableamt` | 주문가능금액 | Y | Number | 16 |  |
| `mnyordableamt` | 주문가능현금액 | Y | Number | 16 |  |
| `fnoIsuno_1` | 잔고종목번호1 | Y | String | 8 |  |
| `bnstp_1` | 잔고매매구분1 | Y | String | 1 |  |
| `unsttqty_1` | 미결제수량1 | Y | Number | 16 |  |
| `lqdtableqty_1` | 주문가능수량1 | Y | Number | 16 |  |
| `avrprc_1` | 평균가1 | Y | Number | 13.2 |  |
| `fnoIsuno_2` | 잔고종목번호2 | Y | String | 8 |  |
| `bnstp_2` | 잔고매매구분2 | Y | String | 1 |  |
| `unsttqty_2` | 미결제수량2 | Y | Number | 16 |  |
| `lqdtableqty_2` | 주문가능수량2 | Y | Number | 16 |  |
| `avrprc_2` | 평균가2 | Y | Number | 13.2 |  |

### C02 · KRX야간파생 선물체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tr_type` | 거래 Type | Y | String | 1 |  |
| `tr_key` | 단축코드 | N | String | 8 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `accno` | 계좌번호 | Y | String | 	11 |  |
| `user` | 조작자ID | Y | String | 	8 |  |
| `seq` | 일련번호 | Y | String | 11 |  |
| `trcode` | trcode | Y | String | 	11 |  |
| `megrpno` | 매칭그룹번호 | Y | String | 2 |  |
| `boardid` | 보드ID | Y | String | 2 |  |
| `memberno` | 회원번호 | Y | String | 	5 |  |
| `bpno` | 지점번호 | Y | String | 	5 |  |
| `ordno` | 주문번호 | Y | String | 	10 |  |
| `ordordno` | 원주문번호 | Y | String | 	10 |  |
| `expcode` | 종목코드 | Y | String | 	12 |  |
| `yakseq` | 약정번호 | Y | String | 	11 |  |
| `cheprice` | 체결가격 | Y | String | 	11.2 |  |
| `chevol` | 체결수량 | Y | String | 	10 |  |
| `sessionid` | 세션ID | Y | String | 	2 |  |
| `chedate` | 체결일자 | Y | String | 	8 |  |
| `chetime` | 체결시각 | Y | String | 	9 |  |
| `spdprc1` | 최근월체결가격 | Y | String | 	11.2 |  |
| `spdprc2` | 차근월체결가격 | Y | String | 	11.2 |  |
| `dosugb` | 매도수구분 | Y | String | 	1 |  |
| `accno1` | 계좌번호1 | Y | String | 	12 |  |
| `sihogagb` | 시장조성호가구분 | Y | String | 	1 |  |
| `jakino` | 위탁사번호 | Y | String | 	5 |  |
| `daeyong` | 대용주권계좌번호 | Y | String | 	12 |  |
| `mem_filler` | mem_filler | Y | String | 7 |  |
| `mem_accno` | mem_accno | Y | String | 11 |  |
| `mem_filler` | mem_filler1 | Y | String | 42 |  |

### DH0 · KRX야간파생 호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tr_type` | 거래 Type | Y | String | 1 |  |
| `tr_key` | 단축코드 | N | String | 8 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `offerho1` | 매도호가1 | Y | String | 	6.2 |  |
| `bidho1` | 매수호가1 | Y | String | 	6.2 |  |
| `offerrem1` | 매도호가수량1 | Y | String | 	6 |  |
| `bidrem1` | 매수호가수량1 | Y | String | 	6 |  |
| `offercnt1` | 매도호가건수1 | Y | String | 	5 |  |
| `bidcnt1` | 매수호가건수1 | Y | String | 	5 |  |
| `offerho2` | 매도호가2 | Y | String | 	6.2 |  |
| `bidho2` | 매수호가2 | Y | String | 	6.2 |  |
| `offerrem2` | 매도호가수량2 | Y | String | 	6 |  |
| `bidrem2` | 매수호가수량2 | Y | String | 	6 |  |
| `offercnt2` | 매도호가건수2 | Y | String | 	5 |  |
| `bidcnt2` | 매수호가건수2 | Y | String | 	5 |  |
| `offerho3` | 매도호가3 | Y | String | 	6.2 |  |
| `bidho3` | 매수호가3 | Y | String | 	6.2 |  |
| `offerrem3` | 매도호가수량3 | Y | String | 	6 |  |
| `bidrem3` | 매수호가수량3 | Y | String | 	6 |  |
| `offercnt3` | 매도호가건수3 | Y | String | 	5 |  |
| `bidcnt3` | 매수호가건수3 | Y | String | 	5 |  |
| `offerho4` | 매도호가4 | Y | String | 	6.2 |  |
| `bidho4` | 매수호가4 | Y | String | 	6.2 |  |
| `offerrem4` | 매도호가수량4 | Y | String | 	6 |  |
| `bidrem4` | 매수호가수량4 | Y | String | 	6 |  |
| `offercnt4` | 매도호가건수4 | Y | String | 	5 |  |
| `bidcnt4` | 매수호가건수4 | Y | String | 	5 |  |
| `offerho5` | 매도호가5 | Y | String | 	6.2 |  |
| `bidho5` | 매수호가5 | Y | String | 	6.2 |  |
| `offerrem5` | 매도호가수량5 | Y | String | 	6 |  |
| `bidrem5` | 매수호가수량5 | Y | String | 	6 |  |
| `offercnt5` | 매도호가건수5 | Y | String | 	5 |  |
| `bidcnt5` | 매수호가건수5 | Y | String | 	5 |  |
| `totofferrem` | 매도호가총수량 | Y | String | 	6 |  |
| `totbidrem` | 매수호가총수량 | Y | String | 	6 |  |
| `totoffercnt` | 매도호가총건수 | Y | String | 	5 |  |
| `totbidcnt` | 매수호가총건수 | Y | String | 	5 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |
| `danhochk` | 단일가호가여부 | Y | String | 	1 |  |
| `alloc_gubun` | 배분적용구분 | Y | String | 	1 |  |

### H02 · KRX야간파생 선물정정취소  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `token` | 접근토큰 | Y | String | 1000 |  |
| `tr_key` | 단축코드 | N | String | 8 |  |
| `tr_type` | 거래 Type | Y | String | 1 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `lineseq` | 라인일련번호 | Y | Number | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `accno` | 계좌번호 | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `seq` | 일련번호 | Y | Number | 11 |  |
| `trcode` | trcode | Y | String | 11 |  |
| `megrpno` | 매칭그룹번호 | Y | String | 2 |  |
| `boardid` | 보드ID | Y | String | 2 |  |
| `memberno` | 회원번호 | Y | String | 5 |  |
| `bpno` | 지점번호 | Y | String | 5 |  |
| `ordno` | 주문번호 | Y | String | 10 |  |
| `orgordno` | 원주문번호 | Y | String | 10 |  |
| `expcode` | 종목코드 | Y | String | 12 |  |
| `dosugb` | 매도수구분 | Y | String | 1 |  |
| `mocagb` | 정정취소구분 | Y | String | 1 |  |
| `accno1` | 계좌번호1 | Y | String | 12 |  |
| `qty2` | 호가수량 | Y | Number | 10 |  |
| `price` | 호가가격 | Y | Number | 11.2 |  |
| `ordgb` | 주문유형 | Y | String | 1 |  |
| `hogagb` | 호가구분 | Y | String | 1 |  |
| `sihogagb` | 시장조성호가구분 | Y | String | 11 |  |
| `tradid` | 자사주신고서ID | Y | String | 5 |  |
| `treacode` | 자사주매매방법 | Y | String | 1 |  |
| `askcode` | 매도유형코드 | Y | String | 2 |  |
| `creditcode` | 신용구분코드 | Y | String | 2 |  |
| `jakigb` | 위탁자기구분 | Y | String | 2 |  |
| `trustnum` | 위탁사번호 | Y | String | 5 |  |
| `ptgb` | 프로그램구분 | Y | String | 2 |  |
| `substonum` | 대용주권계좌번호 | Y | String | 12 |  |
| `accgb` | 계좌구분코드 | Y | String | 2 |  |
| `accmarggb` | 계좌증거금코드 | Y | String | 2 |  |
| `nationcode` | 국가코드 | Y | String | 3 |  |
| `investgb` | 투자자구분 | Y | String | 4 |  |
| `forecode` | 외국인코드 | Y | String | 2 |  |
| `medcode` | 주문매체구분 | Y | String | 1 |  |
| `ordid` | 주문식별자번호 | Y | String | 12 |  |
| `macid` | MAC주소 | Y | String | 12 |  |
| `orddate` | 호가일자 | Y | String | 8 |  |
| `rcvtime` | 회원사주문시각 | Y | String | 9 |  |
| `mem_filler` | mem_filler | Y | String | 7 |  |
| `mem_accno` | mem_accno | Y | String | 11 |  |
| `mem_filler1` | mem_filler1 | Y | String | 42 |  |
| `ordacpttm` | 매칭접수시간 | Y | String | 9 |  |
| `qty` | 실정정취소수량 | Y | Number | 10 |  |
| `autogb` | 자동취소구분 | Y | String | 1 |  |
| `rejcode` | 거부사유 | Y | String | 4 |  |
| `prgordde` | 프로그램호가신고 | Y | String | 1 |  |
| `trdr_id` | 거래자ID | Y | String | 6 |  |
| `ord_grp_no` | 호가그룹번호 | Y | String | 2 |  |
| `smp_cd` | 자전거래방지코드 | Y | String | 1 |  |
| `ord_cond_prc` | 호가조건가격 | Y | Number | 11.2 |  |
| `trd_mkt_choic_tp_cd` | 거래시장선택구분코드 | Y | String | 1 |  |
| `srtsell_id` | 공매도ID | Y | String | 10 |  |

### DD0 · KRX야간파생 실시간상하한가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tr_type` | 거래 Type | Y | String | 1 |  |
| `tr_key` | 단축코드 | N | String | 8 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `gubun` | 접속매매여부 | Y | String | 	1 |  |
| `dy_gubun` | 실시간가격제한여부 | Y | String | 	1 |  |
| `dy_uplmtprice` | 실시간상한가 | Y | String | 	8.2 |  |
| `dy_dnlmtprice` | 실시간하한가 | Y | String | 	8.2 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |

### DX0 · KRX야간파생 가격제한폭확대  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tr_type` | 거래 Type | Y | String | 1 |  |
| `tr_key` | 단축코드 | N | String | 8 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `upstep` | 적용상한단계 | Y | String | 	2 |  |
| `dnstep` | 적용하한단계 | Y | String | 	2 |  |
| `uplmtprice` | 적용상한가 | Y | String | 	6.2 |  |
| `dnlmtprice` | 적용하한가 | Y | String | 	6.2 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |

### DYC · KRX야간파생 예상체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tr_type` | 거래 Type | Y | String | 1 |  |
| `tr_key` | 단축코드 | N | String | 8 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `ychetime` | 예상체결시간 | Y | String | 	6 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `yeprice` | 예상체결가격 | Y | String | 	6.2 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 	1 |  |
| `jnilchange` | 예상체결가전일종가대비 | Y | String | 	6.2 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | String | 	6.2 |  |
| `futcode` | 단축코드 | Y | String | 	8 |  |
| `expct_ccls_q` | 예상체결수량 | Y | String | 9 |  |

### DBM · KRX야간파생 투자자매매현황  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tr_type` | 거래 Type | Y | String | 1 |  |
| `tr_key` | 단축코드 | N | String | 5 | ※ 실시간(DBM,DBT) 키값 - 5자리 / - 시간대(tm_rng) + 선옵구분(fot_clsf_cd) + 기초자산(bsc_asts_id) / - ex) 주간 코스피200선물 실시간키값 : DFK2I / 시간대(tm_rng) / D : 주간 / N : 야간 / U : 통합 / 선옵구분(fot_clsf_cd) / F : 선물 / C : Call옵션 / P : Put옵션 / S : 스프레드 / 기초자산ID(bsc_asts_id) / K2I : KP200선물/옵션 / MKI : 미니KP200선물/옵션 / KQI : 코스닥150선물/옵션 / WKM : 위클리옵션-월 / WKI : 위클리옵션-목 / BM3 : 국채3년선물 / BMA : 국채10년선물 / USD : 미국달러선물 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tjjcode` | 투자자코드 | Y | String | 4 |  |
| `tjjtime` | 수신시간 | Y | String | 8 |  |
| `msvolume` | 매수거래량 | Y | String | 8 |  |
| `mdvolume` | 매도거래량 | Y | String | 8 |  |
| `msvol` | 거래량순매수 | Y | String | 8 |  |
| `p_msvol` | 거래량순매수직전대비 | Y | String | 8 |  |
| `msvalue` | 매수거래대금 | Y | String | 6 |  |
| `mdvalue` | 매도거래대금 | Y | String | 6 |  |
| `msval` | 거래대금순매수 | Y | String | 6 |  |
| `p_msval` | 거래대금순매수직전대비 | Y | String | 6 |  |
| `fottjjcode` | 파생상품투자자코드 | Y | String | 5 |  |

### DBT · KRX야간파생 투자자별현황  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tr_type` | 거래 Type | Y | String | 1 |  |
| `tr_key` | 단축코드 | N | String | 5 | ※ 실시간(DBM,DBT) 키값 - 5자리 / - 시간대(tm_rng) + 선옵구분(fot_clsf_cd) + 기초자산(bsc_asts_id) / - ex) 주간 코스피200선물 실시간키값 : DFK2I / 시간대(tm_rng) / D : 주간 / N : 야간 / U : 통합 / 선옵구분(fot_clsf_cd) / F : 선물 / C : Call옵션 / P : Put옵션 / S : 스프레드 / 기초자산ID(bsc_asts_id) / K2I : KP200선물/옵션 / MKI : 미니KP200선물/옵션 / KQI : 코스닥150선물/옵션 / WKM : 위클리옵션-월 / WKI : 위클리옵션-목 / BM3 : 국채3년선물 / BMA : 국채10년선물 / USD : 미국달러선물 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 |  |
| `tjjtime` | 수신시간 | Y | String | 8 |  |
| `tjjcode1` | 투자자코드1(개인) | Y | String | 4 |  |
| `msvolume1` | 매수거래량1 | Y | String | 8 |  |
| `mdvolume1` | 매도거래량1 | Y | String | 8 |  |
| `msvol1` | 거래량순매수1 | Y | String | 8 |  |
| `msvalue1` | 매수거래대금1 | Y | String | 6 |  |
| `mdvalue1` | 매도거래대금1 | Y | String | 6 |  |
| `msval1` | 거래대금순매수1 | Y | String | 6 |  |
| `tjjcode2` | 투자자코드2(외국인) | Y | String | 4 |  |
| `msvolume2` | 매수거래량2 | Y | String | 8 |  |
| `mdvolume2` | 매도거래량2 | Y | String | 8 |  |
| `msvol2` | 거래량순매수2 | Y | String | 8 |  |
| `msvalue2` | 매수거래대금2 | Y | String | 6 |  |
| `mdvalue2` | 매도거래대금2 | Y | String | 6 |  |
| `msval2` | 거래대금순매수2 | Y | String | 6 |  |
| `tjjcode3` | 투자자코드3(기관계) | Y | String | 4 |  |
| `msvolume3` | 매수거래량3 | Y | String | 8 |  |
| `mdvolume3` | 매도거래량3 | Y | String | 8 |  |
| `msvol3` | 거래량순매수3 | Y | String | 8 |  |
| `msvalue3` | 매수거래대금3 | Y | String | 6 |  |
| `mdvalue3` | 매도거래대금3 | Y | String | 6 |  |
| `msval3` | 거래대금순매수3 | Y | String | 6 |  |
| `tjjcode4` | 투자자코드4(증권) | Y | String | 4 |  |
| `msvolume4` | 매수거래량4 | Y | String | 8 |  |
| `mdvolume4` | 매도거래량4 | Y | String | 8 |  |
| `msvol4` | 거래량순매수4 | Y | String | 8 |  |
| `msvalue4` | 매수거래대금4 | Y | String | 6 |  |
| `mdvalue4` | 매도거래대금4 | Y | String | 6 |  |
| `msval4` | 거래대금순매수4 | Y | String | 6 |  |
| `tjjcode5` | 투자자코드5(투신) | Y | String | 4 |  |
| `msvolume5` | 매수거래량5 | Y | String | 8 |  |
| `mdvolume5` | 매도거래량5 | Y | String | 8 |  |
| `msvol5` | 거래량순매수5 | Y | String | 8 |  |
| `msvalue5` | 매수거래대금5 | Y | String | 6 |  |
| `mdvalue5` | 매도거래대금5 | Y | String | 6 |  |
| `msval5` | 거래대금순매수5 | Y | String | 6 |  |
| `tjjcode6` | 투자자코드6(은행) | Y | String | 4 |  |
| `msvolume6` | 매수거래량6 | Y | String | 8 |  |
| `mdvolume6` | 매도거래량6 | Y | String | 8 |  |
| `msvol6` | 거래량순매수6 | Y | String | 8 |  |
| `msvalue6` | 매수거래대금6 | Y | String | 6 |  |
| `mdvalue6` | 매도거래대금6 | Y | String | 6 |  |
| `msval6` | 거래대금순매수6 | Y | String | 6 |  |
| `tjjcode7` | 투자자코드7(보험) | Y | String | 4 |  |
| `msvolume7` | 매수거래량7 | Y | String | 8 |  |
| `mdvolume7` | 매도거래량7 | Y | String | 8 |  |
| `msvol7` | 거래량순매수7 | Y | String | 8 |  |
| `msvalue7` | 매수거래대금7 | Y | String | 6 |  |
| `mdvalue7` | 매도거래대금7 | Y | String | 6 |  |
| `msval7` | 거래대금순매수7 | Y | String | 6 |  |
| `tjjcode8` | 투자자코드8(종금) | Y | String | 4 |  |
| `msvolume8` | 매수거래량8 | Y | String | 8 |  |
| `mdvolume8` | 매도거래량8 | Y | String | 8 |  |
| `msvol8` | 거래량순매수8 | Y | String | 8 |  |
| `msvalue8` | 매수거래대금8 | Y | String | 6 |  |
| `mdvalue8` | 매도거래대금8 | Y | String | 6 |  |
| `msval8` | 거래대금순매수8 | Y | String | 6 |  |
| `tjjcode9` | 투자자코드9(기금) | Y | String | 4 |  |
| `msvolume9` | 매수거래량9 | Y | String | 8 |  |
| `mdvolume9` | 매도거래량9 | Y | String | 8 |  |
| `msvol9` | 거래량순매수9 | Y | String | 8 |  |
| `msvalue9` | 매수거래대금9 | Y | String | 6 |  |
| `mdvalue9` | 매도거래대금9 | Y | String | 6 |  |
| `msval9` | 거래대금순매수9 | Y | String | 6 |  |
| `tjjcode10` | 투자자코드10(선물업자) | Y | String | 4 |  |
| `msvolume10` | 매수거래량10 | Y | String | 8 |  |
| `mdvolume10` | 매도거래량10 | Y | String | 8 |  |
| `msvol10` | 거래량순매수10 | Y | String | 8 |  |
| `msvalue10` | 매수거래대금10 | Y | String | 6 |  |
| `mdvalue10` | 매도거래대금10 | Y | String | 6 |  |
| `msval10` | 거래대금순매수10 | Y | String | 6 |  |
| `tjjcode11` | 투자자코드11(기타) | Y | String | 4 |  |
| `msvolume11` | 매수거래량11 | Y | String | 8 |  |
| `mdvolume11` | 매도거래량11 | Y | String | 8 |  |
| `msvol11` | 거래량순매수11 | Y | String | 8 |  |
| `msvalue11` | 매수거래대금11 | Y | String | 6 |  |
| `mdvalue11` | 매도거래대금11 | Y | String | 6 |  |
| `msval11` | 거래대금순매수11 | Y | String | 6 |  |
| `fottjjcode` | 파생상품투자자코드 | Y | String | 5 |  |
| `tjjcode0` | 투자자코드0(사모펀드) | Y | String | 4 |  |
| `msvolume0` | 매수거래량0 | Y | String | 8 |  |
| `mdvolume0` | 매도거래량0 | Y | String | 8 |  |
| `msvol0` | 거래량순매수0 | Y | String | 8 |  |
| `msvalue0` | 매수거래대금0 | Y | String | 6 |  |
| `mdvalue0` | 매도거래대금0 | Y | String | 6 |  |
| `msval0` | 거래대금순매수0 | Y | String | 6 |  |


## 접근토큰 폐기 — `/oauth2/revoke` (1 TR)

### revoke · 접근토큰 폐기  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | OAuth2 호출 Request Body 데이터 포맷으로 "application/x-www-form-urlencoded 설정" |
| `appkey` | 고객 앱Key | Y | String | 100 | 포탈에서 발급된 고객의 앱Key |
| `appsecretkey` | 고객 앱 비밀Key | Y | String | 36 | 포탈에서 발급된 고객의 앱 비밀Key |
| `token_type_hint` | 토큰 유형 hint | Y | String | 36 | access_token, refresh_token 토큰 타입 |
| `token` | 접근토큰 | Y | String | 256 | G/W 에서 발급하는 접근토큰 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `code` | 응답코드 | Y | String | 3 |  |
| `content-type` | 컨텐츠타입 | Y | String | 100 | OAuth2 응답 Response Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `message` | 응답메시지 | Y | String | 100 | 응답메시지 |


## [주식] 투자정보 — `/stock/investinfo` (8 TR)

### t3102 · 뉴스본문  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3102InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `sNewsno` | 뉴스번호 | Y | String | 24 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3102OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `sJongcode` | 뉴스종목 | Y | String | 6 |  |

**t3102OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `sBody` | 뉴스본문 | Y | String | 100 |  |

**t3102OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `sTitle` | 뉴스타이틀 | Y | String | 300 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t3202 · 종목별증시일정  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3202InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `date` | 조회일자 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3202OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `recdt` | 기준일 | Y | String | 8 |  |
| `tableid` | 테이블아이디 | Y | String | 6 |  |
| `upgu` | 업무구분 | Y | String | 2 | 01:유상증자 02:무상증가 03:배당 04:감자 05:합병/분할 06:매수청구 07:실권주 08:액면교체 09:주주총회 10:상호변경 11:국내CB전환 12:해외CB전환 13:해외BW행사 14:스톡옵션행사 |
| `custno` | 발행체번호 | Y | String | 5 |  |
| `custnm` | 발행회사명 | Y | String | 80 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `upunm` | 업무명 | Y | String | 20 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t3320 · FNG_요약  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3320InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gicode` | 종목코드 | Y | String | 7 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3320OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `upgubunnm` | 업종구분명 | Y | String | 40 |  |
| `sijangcd` | 시장구분 | Y | String | 1 |  |
| `marketnm` | 시장구분명 | Y | String | 10 |  |
| `company` | 한글기업명 | Y | String | 100 |  |
| `baddress` | 본사주소 | Y | String | 100 |  |
| `btelno` | 본사전화번호 | Y | String | 20 |  |
| `gsyyyy` | 최근결산년도 | Y | String | 4 |  |
| `gsmm` | 결산월 | Y | String | 2 |  |
| `gsym` | 최근결산년월 | Y | String | 6 |  |
| `lstprice` | 주당액면가 | Y | Number | 12 |  |
| `gstock` | 주식수 | Y | Number | 12 |  |
| `homeurl` | Homepage | Y | String | 50 |  |
| `grdnm` | 그룹명 | Y | String | 30 |  |
| `foreignratio` | 외국인 | Y | Number | 6.2 |  |
| `irtel` | 주담전화 | Y | String | 30 |  |
| `capital` | 자본금 | Y | Number | 12 |  |
| `sigavalue` | 시가총액 | Y | Number | 12 |  |
| `cashsis` | 배당금 | Y | Number | 12 |  |
| `cashrate` | 배당수익율 | Y | Number | 13.2 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `jnilclose` | 전일종가 | Y | Number | 8 |  |
| `notice1` | 위험고지구분1_정리매매 | Y | String | 1 |  |
| `notice2` | 위험고지구분2_투자위험 | Y | String | 1 |  |
| `notice3` | 위험고지구분3_단기과열 | Y | String | 1 |  |

**t3320OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `gicode` | 기업코드 | Y | String | 7 |  |
| `gsym` | 결산년월 | Y | String | 6 |  |
| `gsgb` | 결산구분 | Y | String | 1 |  |
| `per` | PER | Y | Number | 13.2 |  |
| `eps` | EPS | Y | Number | 13 |  |
| `pbr` | PBR | Y | Number | 13.2 |  |
| `roa` | ROA | Y | Number | 13.2 |  |
| `roe` | ROE | Y | Number | 13.2 |  |
| `ebitda` | EBITDA | Y | Number | 13.2 |  |
| `evebitda` | EVEBITDA | Y | Number | 13.2 |  |
| `par` | 액면가 | Y | Number | 13.2 |  |
| `sps` | SPS | Y | Number | 13.2 |  |
| `cps` | CPS | Y | Number | 13.2 |  |
| `bps` | BPS | Y | Number | 13 |  |
| `t_per` | T.PER | Y | Number | 13.2 |  |
| `t_eps` | T.EPS | Y | Number | 13 |  |
| `peg` | PEG | Y | Number | 13.2 |  |
| `t_peg` | T.PEG | Y | Number | 13.2 |  |
| `t_gsym` | 최근분기년도 | Y | String | 6 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t3341 · 재무순위종합  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3341InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 시장구분 | Y | String | 1 | 0:전체 1:코스피 2:코스닥 |
| `gubun1` | 순위구분(1:매출액증가율2:영업이익증가율
3:세전계속이익증가율4:부채비율5:유보율
6:EPS7:BPS8:ROE9:PERa:PBRb:PEG) | Y | String | 1 | 1@매출액증가율 2@영업이익증가율 3@세전계속이익증가율 4@부채비율 5@유보율 6@EPS 7@BPS 8@ROE 9@PER : 오름차순 a@PBR : 오름차순 b@PEG : 오름차순 |
| `gubun2` | 대비구분 | Y | String | 1 | 1 고정 |
| `idx` | IDX | Y | Number | 4 | idx 첫조회시 space 연속조회시 Outblock의 idx 값 세팅 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3341OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cnt` | CNT | Y | Number | 4 |  |
| `idx` | IDX | Y | Number | 4 |  |

**t3341OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `rank` | 순위 | Y | Number | 4 |  |
| `hname` | 기업명 | Y | String | 20 |  |
| `salesgrowth` | 매출액증가율 | Y | Number | 12 |  |
| `operatingincomegrowt` | 영업이익증가율 | Y | Number | 12 |  |
| `ordinaryincomegrowth` | 경상이익증가율 | Y | Number | 12 |  |
| `liabilitytoequity` | 부채비율 | Y | Number | 12 |  |
| `enterpriseratio` | 유보율 | Y | Number | 12 |  |
| `eps` | EPS | Y | Number | 12 |  |
| `bps` | BPS | Y | Number | 12 |  |
| `roe` | ROE | Y | Number | 12 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `per` | PER | Y | Number | 13.2 |  |
| `pbr` | PBR | Y | Number | 13.2 |  |
| `peg` | PEG | Y | Number | 13.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t3401 · 투자의견  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3401InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 9 |  |
| `gubun1` | 구분 | Y | String | 1 |  |
| `tradno` | 회원사코드 | Y | String | 3 |  |
| `cts_date` | IDXDATE | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3401OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_date` | IDXDATE | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 대비속성 | Y | String | 1 |  |
| `change` | 대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |

**t3401OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 종목코드 | Y | String | 9 |  |
| `tradno` | 회원사코드 | Y | String | 3 |  |
| `date` | 의견일자 | Y | String | 8 |  |
| `tradname` | 회원사명 | Y | String | 30 |  |
| `bopn` | 투자의견변경후 | Y | String | 30 |  |
| `nopn` | 투자의견변경전 | Y | String | 30 |  |
| `boga` | 목표가변경전 | Y | Number | 12 |  |
| `noga` | 목표가변경후 | Y | Number | 12 |  |
| `close` | 의견일종가 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t3518 · 해외실시간지수  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3518InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `kind` | 종목종류 | Y | String | 1 | S:해외지수 F:해외선물 R:환율/금리 |
| `symbol` | SYMBOL | Y | String | 16 |  |
| `cnt` | 입력건수 | Y | Number | 4 |  |
| `jgbn` | 조회구분 | Y | String | 1 | 0:일 1:주 2:월 3:분 4:틱 |
| `nmin` | N분 | Y | Number | 3 | jgbn이 3인 경우에 n분 |
| `cts_date` | CTS_DATE | Y | String | 8 | 다음 조회시 OutBlock의 cts_date 입력 처음 조회시 스페이스 |
| `cts_time` | CTS_TIME | Y | String | 6 | 다음 조회시 OutBlock의 cts_time 입력 처음 조회시 스페이스 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3518OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_date` | CTS_DATE | Y | String | 8 |  |
| `cts_time` | CTS_TIME | Y | String | 6 |  |

**t3518OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 일자 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 9.4 | ※ 종목종류별 가격 소수점 자리수 - S(해외지수) : 9.2 - F(해외선물) : 9.2 - R(환율/금리) : 9.4 |
| `high` | 고가 | Y | Number | 9.4 | ※ 종목종류별 가격 소수점 자리수 - S(해외지수) : 9.2 - F(해외선물) : 9.2 - R(환율/금리) : 9.4 |
| `low` | 저가 | Y | Number | 9.4 | ※ 종목종류별 가격 소수점 자리수 - S(해외지수) : 9.2 - F(해외선물) : 9.2 - R(환율/금리) : 9.4 |
| `price` | 현재가 | Y | Number | 9.4 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 9.4 |  |
| `uprate` | 등락율 | Y | Number | 9.4 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `bidho` | 매수호가 | Y | Number | 9.4 |  |
| `offerho` | 매도호가 | Y | Number | 9.4 |  |
| `bidrem` | 매수잔량 | Y | Number | 12 |  |
| `offerrem` | 매도잔량 | Y | Number | 12 |  |
| `kind` | 종목종류 | Y | String | 1 |  |
| `symbol` | SYMBOL | Y | String | 16 |  |
| `exid` | EXID | Y | String | 4 |  |
| `kodate` | 한국일자 | Y | String | 8 |  |
| `kotime` | 한국시간 | Y | String | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t3521 · 해외지수조회(API용)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t3521InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `kind` | 종목종류 | Y | String | 1 | S : 해외지수 / R : 해외환율 / F : 해외선물 |
| `symbol` | SYMBOL | Y | String | 16 | 해외지수/환율/선물 SYMBOL / ----- 주요해외지수 SYMBOL ----- / DJI@DJI : 다우산업 / NAS@IXIC : 나스닥 종합 / SPI@SPX : S&P 500 / USI@SOXX : 필라델피아 반도체 / NII@NI225 : 니케이 225 / TWS@TI01 : 대만 가권 / SHS@000002 : 상해 A / SHS@000003 : 상해 B / SGI@STI : 싱가폴 STI / HSI@HSI : 항셍 / PAS@CAC40 : 프랑스 CAC 40 / LNS@FTSE100 : 영국 FTSE 100 / XTR@DAX30 : 독일 DAX 30 / ----- 주요해외환율 SYMBOL ----- / USDKRWSMBS : 원/달러 / USDJPYCOMP : 일본 엔/달러 / EURUSDCOMP : 달러/유로 / JPYKRWCOMP : 한국 원/일본 엔 / USDCNYCOMP : 중국 위안/달러 / ----- 주요해외선물 SYMBOL ----- / SPT@DU : 두바이유 현물 / NYM@CL : WTI 11-10 / COM@GC : 금 11-09 / LME@ZDA : 아연 3M / LME@CDA : 전기동 3M |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8428 · 증시주변자금추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8428InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `fdate` | from일자 | Y | String | 8 | 출력 기간의 시작일 |
| `tdate` | to일자 | Y | String | 8 | 출력 기간의 종료일 |
| `gubun` | 구분 | Y | String | 1 | 1:예탁금 2:수익증권 |
| `key_date` | 날짜 | Y | String | 8 | 다음 조회시 사용함. 다음 조회시 OutBlock의 date 필드값 입력. 처음 조회시 Space |
| `upcode` | 업종코드 | Y | String | 3 | 001:코스피 301:코스닥 |
| `cnt` | 조회건수 | Y | Object | 3 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8428OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 날짜CTS | Y | String | 8 |  |
| `idx` | IDX | Y | Number | 4 |  |

**t8428OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 일자 | Y | String | 8 |  |
| `jisu` | 지수 | Y | Number | 7.2 |  |
| `sign` | 대비구분 | Y | String | 1 |  |
| `change` | 대비 | Y | Number | 6.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `custmoney` | 고객예탁금_억원 | Y | Number | 12 |  |
| `yecha` | 예탁증감_억원 | Y | Number | 12 |  |
| `vol` | 회전율 | Y | Number | 6.2 |  |
| `outmoney` | 미수금_억원 | Y | Number | 12 |  |
| `trjango` | 신용잔고_억원 | Y | Number | 12 |  |
| `futymoney` | 선물예수금_억원 | Y | Number | 12 |  |
| `stkmoney` | 주식형_억원 | Y | Number | 8 |  |
| `mstkmoney` | 혼합형_억원(주식) | Y | Number | 8 |  |
| `mbndmoney` | 혼합형_억원(채권) | Y | Number | 8 |  |
| `bndmoney` | 채권형_억원 | Y | Number | 8 |  |
| `bndsmoney` | 필러(구.단기채권) | Y | Number | 8 |  |
| `mmfmoney` | MMF_억원(주식) | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] 프로그램 — `/stock/program` (7 TR)

### t1631 · 프로그램매매종합조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1631InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 1:거래소 / 2:코스닥 |
| `dgubun` | 일자구분 | Y | String | 1 | 1:당일조회 / 2:기간조회 |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `edate` | 종료일자 | Y | String | 8 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1631OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cdhrem` | 매도차익미체결잔량 | Y | Number | 8 |  |
| `bdhrem` | 매도비차익미체결잔량 | Y | Number | 8 |  |
| `tcdrem` | 매도차익주문수량 | Y | Number | 8 |  |
| `tbdrem` | 매도비차익주문수량 | Y | Number | 8 |  |
| `cshrem` | 매수차익미체결잔량 | Y | Number | 8 |  |
| `bshrem` | 매수비차익미체결잔량 | Y | Number | 8 |  |
| `tcsrem` | 매수차익주문수량 | Y | Number | 8 |  |
| `tbsrem` | 매수비차익주문수량 | Y | Number | 8 |  |

**t1631OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `offervolume` | 매도수량 | Y | Number | 8 |  |
| `offervalue` | 매도금액 | Y | Number | 12 |  |
| `bidvolume` | 매수수량 | Y | Number | 8 |  |
| `bidvalue` | 매수금액 | Y | Number | 12 |  |
| `volume` | 순매수수량 | Y | Number | 8 |  |
| `value` | 순매수금액 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1632 · 시간대별프로그램매매추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1632InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0@거래소 / 1@코스닥 |
| `gubun1` | 금액수량구분 | Y | String | 1 | 0:금액 / 1:수량 |
| `gubun2` | 직전대비증감 | Y | String | 1 | 1:직전대비증감 |
| `gubun3` | 전일구분 | Y | String | 1 | 1:전일분 |
| `date` | 일자 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 date 값으로 설정 |
| `time` | 시간 | Y | String | 6 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 time 값으로 설정 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1632OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 날짜CTS | Y | String | 8 |  |
| `time` | 시간CTS | Y | String | 6 |  |
| `idx` | IDX | Y | Number | 4 |  |
| `ex_gubun` | 거래소별구분코드 | Y | String | 2 |  |

**t1632OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 8 |  |
| `k200jisu` | KP200 | Y | Number | 6.2 |  |
| `sign` | 대비구분 | Y | String | 1 |  |
| `change` | 대비 | Y | Number | 6.2 |  |
| `k200basis` | BASIS | Y | Number | 6.2 |  |
| `tot3` | 전체순매수 | Y | Number | 12 |  |
| `tot1` | 전체매수 | Y | Number | 12 |  |
| `tot2` | 전체매도 | Y | Number | 12 |  |
| `cha3` | 차익순매수 | Y | Number | 12 |  |
| `cha1` | 차익매수 | Y | Number | 12 |  |
| `cha2` | 차익매도 | Y | Number | 12 |  |
| `bcha3` | 비차익순매수 | Y | Number | 12 |  |
| `bcha1` | 비차익매수 | Y | Number | 12 |  |
| `bcha2` | 비차익매도 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1633 · 기간별프로그램매매추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1633InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 시장구분 | Y | String | 1 | 0@거래소 / 1@코스닥 |
| `gubun1` | 금액수량구분 | Y | String | 1 | 0:금액 / 1:수량 |
| `gubun2` | 수치누적구분 | Y | String | 1 | 0@수치 / 1@누적 |
| `gubun3` | 일주월구분 | Y | String | 1 | 1@일 / 2@주 / 3@월 |
| `fdate` | from일자 | Y | String | 8 |  |
| `tdate` | to일자 | Y | String | 8 |  |
| `gubun4` | 직전대비증감구분 | Y | String | 1 | 0:Default / 1:직전대비증감 |
| `date` | 날짜 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 date 값으로 설정 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1633OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 날짜 | Y | String | 8 |  |
| `idx` | IDX | Y | Number | 4 |  |

**t1633OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 일자 | Y | String | 8 |  |
| `jisu` | KP200 | Y | Number | 10.2 |  |
| `sign` | 대비구분 | Y | String | 1 |  |
| `change` | 대비 | Y | Number | 10.2 |  |
| `tot3` | 전체순매수 | Y | Number | 12 |  |
| `tot1` | 전체매수 | Y | Number | 12 |  |
| `tot2` | 전체매도 | Y | Number | 12 |  |
| `cha3` | 차익순매수 | Y | Number | 12 |  |
| `cha1` | 차익매수 | Y | Number | 12 |  |
| `cha2` | 차익매도 | Y | Number | 12 |  |
| `bcha3` | 비차익순매수 | Y | Number | 12 |  |
| `bcha1` | 비차익매수 | Y | Number | 12 |  |
| `bcha2` | 비차익매도 | Y | Number | 12 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1636 · 종목별프로그램매매동향  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1636InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0:코스피 / 1:코스닥 |
| `gubun1` | 금액수량구분 | Y | String | 1 | 0:수량 / 1:금액 |
| `gubun2` | 정렬기준 | Y | String | 1 | 0:시가총액비중 / 1:순매수상위 / 2:순매도상위 / 3:매도상위 / 4:매수상위 |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `cts_idx` | IDXCTS | Y | Number | 4 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_idx 값으로 설정 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1636OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_idx` | IDXCTS | Y | Number | 4 |  |

**t1636OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `rank` | 순위 | Y | Number | 8 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 대비구분 | Y | String | 1 |  |
| `change` | 대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `svalue` | 순매수금액 | Y | Number | 12 |  |
| `offervalue` | 매도금액 | Y | Number | 12 |  |
| `stksvalue` | 매수금액 | Y | Number | 12 |  |
| `svolume` | 순매수수량 | Y | Number | 12 |  |
| `offervolume` | 매도수량 | Y | Number | 12 |  |
| `stksvolume` | 매수수량 | Y | Number | 12 |  |
| `sgta` | 시가총액 | Y | Number | 15 |  |
| `rate` | 비중 | Y | Number | 6.2 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |
| `mkcap_cmpr_val` | 시총대비순매수비중 | Y | Number | 6.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1637 · 종목별프로그램매매추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1637InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun1` | 수량금액구분(0:수량1:금액) | Y | String | 1 |  |
| `gubun2` | 시간일별구분(0:시간1:일자) | Y | String | 1 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `date` | 일자 | Y | String | 8 | 일별 연속 조회시에 이전 조회한 OutBlock1의 마지막 Row의 date 값으로 설정 |
| `time` | 시간 | Y | String | 6 | 시간별 연속 조회시에 이전 조회한 OutBlock1의 마지막 Row의 time 값으로 설정 |
| `cts_idx` | IDXCTS(9999:차트) | Y | Number | 4 | 차트 조회시에만 9999로 입력 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1637OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_idx` | IDXCTS | Y | Number | 4 |  |

**t1637OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 일자 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 대비구분 | Y | String | 1 |  |
| `change` | 대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `svalue` | 순매수금액 | Y | Number | 15 |  |
| `offervalue` | 매도금액 | Y | Number | 15 |  |
| `stksvalue` | 매수금액 | Y | Number | 15 |  |
| `svolume` | 순매수수량 | Y | Number | 12 |  |
| `offervolume` | 매도수량 | Y | Number | 12 |  |
| `stksvolume` | 매수수량 | Y | Number | 12 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1640 · 프로그램매매종합조회(미니)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1640InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 2 | 11@거래소전체 / 12@거래소차익 / 13@거래소비차익 / 21@코스닥전체 / 22@코스닥차익 / 23@코스닥비차익 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1640OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `offervolume` | 매도수량 | Y | Number | 8 |  |
| `bidvolume` | 매수수량 | Y | Number | 8 |  |
| `volume` | 순매수수량 | Y | Number | 8 |  |
| `offerdiff` | 매도증감 | Y | Number | 8 |  |
| `biddiff` | 매수증감 | Y | Number | 8 |  |
| `sundiff` | 순매수증감 | Y | Number | 8 |  |
| `basis` | 베이시스 | Y | Number | 6.2 |  |
| `offervalue` | 매도금액 | Y | Number | 12 |  |
| `bidvalue` | 매수금액 | Y | Number | 12 |  |
| `value` | 순매수금액 | Y | Number | 12 |  |
| `offervaldiff` | 매도금액증감 | Y | Number | 12 |  |
| `bidvaldiff` | 매수금액증감 | Y | Number | 12 |  |
| `sunvaldiff` | 순매수증감 | Y | Number | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1662 · 시간대별프로그램매매추이(차트)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1662InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0@코스피 / 1@코스닥 |
| `gubun1` | 금액수량구분 | Y | String | 1 | 0:금액 / 1:수량 |
| `gubun3` | 전일구분 | Y | String | 1 | 0:당일 / 1:전일 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1662OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `time` | 시간 | Y | String | 6 |  |
| `k200jisu` | KP200 | Y | Number | 6.2 |  |
| `sign` | 대비구분 | Y | String | 1 |  |
| `change` | 대비 | Y | Number | 6.2 |  |
| `k200basis` | BASIS | Y | Number | 6.2 |  |
| `tot3` | 전체순매수 | Y | Number | 12 |  |
| `tot1` | 전체매수 | Y | Number | 12 |  |
| `tot2` | 전체매도 | Y | Number | 12 |  |
| `cha3` | 차익순매수 | Y | Number | 12 |  |
| `cha1` | 차익매수 | Y | Number | 12 |  |
| `cha2` | 차익매도 | Y | Number | 12 |  |
| `bcha3` | 비차익순매수 | Y | Number | 12 |  |
| `bcha1` | 비차익매수 | Y | Number | 12 |  |
| `bcha2` | 비차익매도 | Y | Number | 12 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] 상위종목 — `/stock/high-item` (9 TR)

### t1441 · 등락율상위  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1441InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun1` | 구분 | Y | String | 1 | 0:전체 / 1:코스피 / 2:코스닥 |
| `gubun2` | 상승하락 | Y | String | 1 | 0: 상승률 / 1: 하락률 / 2: 보합 |
| `gubun3` | 당일전일 | Y | String | 1 | 0: 당일 / 1: 전일 |
| `jc_num` | 대상제외 | Y | Number | 12 | 대상제외값 / 증거금50 : 0x00400000 / 증거금100 : 0x00800000 / 증거금50/100 : 0x00200000 / 관리종목 : 0x00000080 / 시장경보 : 0x00000100 / 거래정지 : 0x00000200 / 우선주 : 0x00004000 / 투자유의 : 0x04000000 / 정리매매 : 0x01000000 / 불성실공시 : 0x80000000 |
| `sprice` | 시작가격 | Y | Number | 8 | 현재가 >= sprice |
| `eprice` | 종료가격 | Y | Number | 8 | 현재가 <= eprice |
| `volume` | 거래량 | Y | Number | 12 | 거래량 >= volume |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `jc_num2` | 대상제외2 | Y | Number | 12 | 기본 => 000000000000 / 상장지수펀드 => 000000000001 / 선박투자회사 => 000000000002 / 스펙 => 000000000004 / ETN => 000000000008(0x00000008) / 투자주의 => 000000000016(0x00000010) / 투자위험 => 000000000032(0x00000020) / 위험예고 => 000000000064(0x00000040) / 담보불가 => 000000000128(0x00000080) / 두개 이상 제외시 해당 값을 합산한다. |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1441OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1441OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `offerrem1` | 매도잔량 | Y | Number | 12 |  |
| `offerho1` | 매도호가 | Y | Number | 12 |  |
| `bidho1` | 매수호가 | Y | Number | 12 |  |
| `bidrem1` | 매수잔량 | Y | Number | 12 |  |
| `updaycnt` | 연속 | Y | Number | 4 |  |
| `jnildiff` | 전일등락율 | Y | Number | 6.2 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `voldiff` | 거래량대비율 | Y | Number | 8.2 |  |
| `value` | 거래대금 | Y | Number | 15 |  |
| `total` | 시가총액 | Y | Number | 12 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1444 · 시가총액상위  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1444InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `idx` | IDX | Y | Number | 4 | 처음 조회시 Space 연속 조회시 이전 조회한 OutBlock의 idx 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1444OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1444OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `vol_rate` | 거래비중 | Y | Number | 6.2 |  |
| `total` | 시가총액 | Y | Number | 12 |  |
| `rate` | 비중 | Y | Number | 6.2 |  |
| `for_rate` | 외인비중 | Y | Number | 6.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1452 · 거래량상위  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1452InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0:전체 1:코스피 2:코스닥 |
| `jnilgubun` | 전일구분 | Y | String | 1 | 1:당일 2:전일 |
| `sdiff` | 시작등락율 | Y | Number | 3 | 현재등락율 >= sdiff |
| `ediff` | 종료등락율 | Y | Number | 3 | 현재등락율 <= ediff |
| `jc_num` | 대상제외 | Y | Number | 12 | 대상제외값 (0x00000080)관리종목 => 000000000128 (0x00000100)시장경보 => 000000000256 (0x00000200)거래정지 => 000000000512 (0x00004000)우선주 => 000000016384 (0x00200000)증거금50 => 000008388608 (0x01000000)정리매매 => 000016777216 (0x04000000)투자유의 => 000067108864 (0x80000000)불성실공시 => -02147483648 두개 이상 제외시 해당 값을 합산한다 예)관리종목 + 시장경보 = 000000000128 + 000000000256 = 000000000384 |
| `sprice` | 시작가격 | Y | Number | 8 | 현재가 >= sprice |
| `eprice` | 종료가격 | Y | Number | 8 | 현재가 <= eprice |
| `volume` | 거래량 | Y | Number | 12 | 거래량 >= volume |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1452OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1452OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `vol` | 회전율 | Y | Number | 6.2 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `bef_diff` | 전일비 | Y | Number | 10.2 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1463 · 거래대금상위  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1463InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0 : 전체 / 1 : 코스피 / 2 : 코스닥 |
| `jnilgubun` | 전일구분 | Y | String | 1 | 0 : 당일 / 1 : 전일 |
| `jc_num` | 대상제외 | Y | Number | 12 | 대상제외값 / (0x00000080)관리종목 => 000000000128 / (0x00000100)시장경보 => 000000000256 / (0x00000200)거래정지 => 000000000512 / (0x00004000)우선주 => 000000016384 / (0x00200000)증거금50 => 000008388608 / (0x01000000)정리매매 => 000016777216 / (0x04000000)투자유의 => 000067108864 / (0x80000000)불성실공시 => -02147483648 / 두개 이상 제외시 해당 값을 합산한다 / 예)관리종목 + 시장경보 = 000000000128 + 000000000256 = 000000000384 |
| `sprice` | 시작가격 | Y | Number | 8 | 현재가 >= sprice |
| `eprice` | 종료가격 | Y | Number | 8 | 현재가 <= eprice |
| `volume` | 거래량 | Y | Number | 12 | 거래량 >= volume |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `jc_num2` | 대상제외2 | Y | Number | 12 | 기본 => 000000000000 / 상장지수펀드 => 000000000001 / 선박투자회사 => 000000000002 / 스펙 => 000000000004 / ETN => 000000000008(0x00000008) / 투자주의 => 000000000016(0x00000010) / 투자위험 => 000000000032(0x00000020) / 위험예고 => 000000000064(0x00000040) / 담보불가 => 000000000128(0x00000080) / 두개 이상 제외시 해당 값을 합산한다. |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1463OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1463OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `jnilvalue` | 전일거래대금 | Y | Number | 12 |  |
| `bef_diff` | 전일비 | Y | Number | 10.2 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `filler` | filler | Y | String | 1 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `total` | 시가총액 | Y | Number | 12 |  |

### t1466 · 전일동시간대비거래급증  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1466InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0 : 전체 / 1 : 코스피 / 2 : 코스닥 |
| `type1` | 전일거래량 | Y | String | 1 | 0@1주 이상 / 1@1만주 이상 / 2@5만주 이상 / 3@10만주 이상 / 4@20만주 이상 / 5@50만주 이상 / 6@100만주 이상 |
| `type2` | 거래급등율 | Y | String | 1 | 0@전체 / 1@2000%이하 / 2@1500%이하 / 3@1000%이하 / 4@500%이하 / 5@100%이하 / 6@50%이하 |
| `jc_num` | 대상제외 | Y | Number | 12 | 대상제외값 / (0x00000080)관리종목 => 000000000128 / (0x00000100)시장경보 => 000000000256 / (0x00000200)거래정지 => 000000000512 / (0x00004000)우선주 => 000000016384 / (0x00200000)증거금50 => 000008388608 / (0x01000000)정리매매 => 000016777216 / (0x04000000)투자유의 => 000067108864 / (0x80000000)불성실공시 => -02147483648 / 두개 이상 제외시 해당 값을 합산한다 / 예)관리종목 + 시장경보 = 000000000128 + 000000000256 = 000000000384 |
| `sprice` | 시작가격 | Y | Number | 8 | 현재가 >= sprice |
| `eprice` | 종료가격 | Y | Number | 8 | 현재가 <= eprice |
| `volume` | 거래량 | Y | Number | 12 | 거래량 >= volume |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `jc_num2` | 대상제외2 | Y | Number | 12 | 기본 => 000000000000 / 상장지수펀드 => 000000000001 / 선박투자회사 => 000000000002 / 스펙 => 000000000004 / ETN => 000000000008(0x00000008) / 투자주의 => 000000000016(0x00000010) / 투자위험 => 000000000032(0x00000020) / 위험예고 => 000000000064(0x00000040) / 담보불가 => 000000000128(0x00000080) / 두개 이상 제외시 해당 값을 합산한다. |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1466OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hhmm` | 현재시분 | Y | String | 5 |  |
| `idx` | IDX | Y | Number | 4 |  |

**t1466OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `stdvolume` | 전일거래량 | Y | Number | 12 |  |
| `volume` | 당일거래량 | Y | Number | 12 |  |
| `voldiff` | 거래급등율 | Y | Number | 8.2 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1481 · 시간외등락율상위  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1481InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun1` | 구분 | Y | String | 1 | 0:전체 / 1:코스피 / 2:코스닥 |
| `gubun2` | 상승하락 | Y | String | 1 | 0: 상승률 / 1: 하락률 |
| `jongchk` | 종목체크 | Y | String | 1 | 0: 전체 / 1: 우선제외 / 2: 관리제외 / 3: 우선관리제외 |
| `volume` | 거래량 | Y | String | 1 | 0: 전체거래량 / 1: 1천주 이상 / 2: 5천주 이상 / 3: 1만주 이상 / 4: 5만주 이상 / 5: 10만주 이상 / 6: 50만주 이상 / 7: 100만주 이상 |
| `idx` | IDX | Y | Number | 4 | 연속조회시 OutBlock의 idx 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1481OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `idx` | IDX | Y | Number | 4 |  |

**t1481OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `offerrem1` | 매도잔량 | Y | Number | 12 |  |
| `bidrem1` | 매수잔량 | Y | Number | 12 |  |
| `offerho1` | 매도호가 | Y | Number | 12 |  |
| `bidho1` | 매수호가 | Y | Number | 12 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `value` | 누적거래대금 | Y | Number | 12 |  |
| `total` | 시가총액(억) | Y | Number | 12 | 2026.01.15 16시 이후 적용예정 |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1482 · 시간외거래량상위  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1482InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `sort_gbn` | 정렬구분 | Y | Number | 1 | 0: 거래량 / 1: 거래대금 |
| `gubun` | 구분 | Y | String | 1 | 0: 전체 / 1: 코스피 / 2: 코스닥 |
| `jongchk` | 거래량 | Y | String | 1 | 0: 전체 / 1: 우선제외 / 2: 관리제외 / 3: 우선관리제외 |
| `idx` | IDX | Y | Number | 4 | 연속조회시 OutBlock의 idx 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1482OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1482OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `vol` | 회전율 | Y | Number | 6.2 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `value` | 누적거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1489 · 예상체결량상위조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1489InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 거래소구분 | Y | String | 1 | 0:전체 1:코스피 2:코스닥 |
| `jgubun` | 장구분 | Y | String | 1 | 0:장전 1:장후 |
| `jongchk` | 종목체크 | Y | String | 12 | 대상제외값(설정시 저장됨) 증거금50 : 0x00400000 증거금100 : 0x00800000 증거금50/100 : 0x00200000 관리종목 : 0x00000080 시장경보 : 0x00000100 거래정지 : 0x00000200 우선주 : 0x00004000 투자유의 : 0x04000000 정리매매 : 0x01000000 불성실공시 : 0x80000000 |
| `idx` | IDX | Y | Number | 4 | 다음 조회시 사용 첫 조회시 Space |
| `yesprice` | 예상체결시작가격 | Y | Number | 8 | yesprice <= 예상체결가 인 종목 |
| `yeeprice` | 예상체결종료가격 | Y | Number | 8 | 예상체결가 <= yeeprice 인 종목 |
| `yevolume` | 예상체결량 | Y | Number | 12 | 예상체결량 >= yevolume 인 종목 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1489OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1489OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 예상거래량 | Y | Number | 12 |  |
| `offerho` | 매도호가 | Y | Number | 8 |  |
| `bidho` | 매수호가 | Y | Number | 8 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1492 · 단일가예상등락율상위  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1492InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun1` | 구분 | Y | String | 1 | 0: 전체 1: 코스피 2: 코스닥 |
| `gubun2` | 상승하락 | Y | String | 1 | 0: 상승률 1: 하락률 |
| `jongchk` | 종목체크 | Y | String | 1 | 전체@0 우선제외@1 관리제외@2 우선관리제외@3 |
| `volume` | 거래량 | Y | String | 1 | 전체거래량@0 1백주 이상@1 5백주 이상@2 1천주 이상@3 5천주 이상@4 1만주 이상@5 5만주 이상@6 50만주 이상@6 100만주 이상@7 |
| `idx` | IDX | Y | Number | 4 | 연속조회시 OutBlock의 idx 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1492OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1492OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 예상체결가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `yevolume` | 예상체결량 | Y | Number | 12 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `offerrem1` | 매도잔량 | Y | Number | 12 |  |
| `bidrem1` | 매수잔량 | Y | Number | 12 |  |
| `offerho1` | 매도호가 | Y | Number | 12 |  |
| `bidho1` | 매수호가 | Y | Number | 12 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `value` | 누적거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] 차트 — `/stock/chart` (7 TR)

### t1665 · 기간별투자자매매추이(차트)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1665InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `market` | 시장구분 | Y | String | 1 | 1@코스피 / 2@KP200 / 3@코스닥 / 4@선물 / 5@풋옵션 / 6@콜옵션 |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `gubun2` | 수치구분(1:수치2:누적) | Y | String | 1 |  |
| `gubun3` | 단위구분(1:일2:주3:월) | Y | String | 1 |  |
| `from_date` | 시작날짜 | Y | String | 8 |  |
| `to_date` | 종료날짜 | Y | String | 8 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1665OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `mcode` | 시장코드 | Y | String | 8 |  |
| `mname` | 시장명 | Y | String | 20 |  |
| `ex_upcode` | 거래소별업종코드 | Y | String | 4 |  |

**t1665OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 일자 | Y | String | 8 |  |
| `sv_08` | 개인수량 | Y | Number | 12 |  |
| `sv_17` | 외인계수량(등록+미등록) | Y | Number | 12 |  |
| `sv_18` | 기관계수량 | Y | Number | 12 |  |
| `sv_01` | 증권수량 | Y | Number | 12 |  |
| `sv_03` | 투신수량 | Y | Number | 12 |  |
| `sv_04` | 은행수량 | Y | Number | 12 |  |
| `sv_02` | 보험수량 | Y | Number | 12 |  |
| `sv_05` | 종금수량 | Y | Number | 12 |  |
| `sv_06` | 기금수량 | Y | Number | 12 |  |
| `sv_07` | 기타수량 | Y | Number | 12 |  |
| `sv_00` | 사모펀드수량 | Y | Number | 12 |  |
| `sv_09` | 등록외국인수량 | Y | Number | 12 |  |
| `sv_10` | 미등록외국인수량 | Y | Number | 12 |  |
| `sv_11` | 국가수량 | Y | Number | 12 |  |
| `sv_99` | 기타계수량(기타+국가) | Y | Number | 12 |  |
| `sa_08` | 개인금액 | Y | Number | 12 |  |
| `sa_17` | 외인계금액(등록+미등록) | Y | Number | 12 |  |
| `sa_18` | 기관계금액 | Y | Number | 12 |  |
| `sa_01` | 증권금액 | Y | Number | 12 |  |
| `sa_03` | 투신금액 | Y | Number | 12 |  |
| `sa_04` | 은행금액 | Y | Number | 12 |  |
| `sa_02` | 보험금액 | Y | Number | 12 |  |
| `sa_05` | 종금금액 | Y | Number | 12 |  |
| `sa_06` | 기금금액 | Y | Number | 12 |  |
| `sa_07` | 기타금액 | Y | Number | 12 |  |
| `sa_00` | 사모펀드금액 | Y | Number | 12 |  |
| `sa_09` | 등록외국인금액 | Y | Number | 12 |  |
| `sa_10` | 미등록외국인금액 | Y | Number | 12 |  |
| `sa_11` | 국가금액 | Y | Number | 12 |  |
| `sa_99` | 기타계금액(기타+국가) | Y | Number | 12 |  |
| `jisu` | 시장지수 | Y | Number | 7.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8410 · API전용주식차트(일주월년)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8410InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `gubun` | 주기구분(2:일3:주4:월5:년) | Y | String | 1 |  |
| `qrycnt` | 요청건수(최대-압축:2000비압축:500) | Y | Number | 4 | OPENAPI에서는 압축 미제공 |
| `sdate` | 시작일자 | Y | String | 8 | 조회구간종료일 / Space:기본값 |
| `edate` | 종료일자 | Y | String | 8 | 처음조회기준일(LE) / 처음조회일 경우 이 값 기준으로 조회 |
| `cts_date` | 연속일자 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_date 값으로 설정 |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 | OPENAPI에서는 압축 미제공 |
| `sujung` | 수정주가여부(Y:적용N:비적용) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8410OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `jisiga` | 전일시가 | Y | Number | 8 |  |
| `jihigh` | 전일고가 | Y | Number | 8 |  |
| `jilow` | 전일저가 | Y | Number | 8 |  |
| `jiclose` | 전일종가 | Y | Number | 8 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 8 |  |
| `dihigh` | 당일고가 | Y | Number | 8 |  |
| `dilow` | 당일저가 | Y | Number | 8 |  |
| `diclose` | 당일종가 | Y | Number | 8 |  |
| `highend` | 상한가 | Y | Number | 8 |  |
| `lowend` | 하한가 | Y | Number | 8 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |
| `svi_uplmtprice` | 정적VI상한가 | Y | Number | 8 |  |
| `svi_dnlmtprice` | 정적VI하한가 | Y | Number | 8 |  |

**t8410OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 12 |  |
| `high` | 고가 | Y | Number | 12 |  |
| `low` | 저가 | Y | Number | 12 |  |
| `close` | 종가 | Y | Number | 12 |  |
| `jdiff_vol` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `jongchk` | 수정구분 | Y | Number | 13 |  |
| `rate` | 수정비율 | Y | Number | 6.2 |  |
| `pricechk` | 수정주가반영항목 | Y | Number | 13 |  |
| `ratevalue` | 수정비율반영거래대금 | Y | Number | 12 |  |
| `sign` | 종가등락구분(1:상한2:상승3:보합4:하한5:하락주식일만사용) | Y | String | 1 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8411 · 주식차트(틱/n틱)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8411InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `ncnt` | 단위(n틱) | Y | Number | 4 |  |
| `qrycnt` | 요청건수(최대-압축:2000비압축:500) | Y | Number | 4 |  |
| `nday` | 조회영업일수(0:미사용1>=사용) | Y | String | 1 |  |
| `sdate` | 시작일자 | Y | String | 8 | 기본값 : Space / (edate(필수입력) 기준으로 qrycnt 만큼 조회) / 조회구간을 설정하여 필터링 하고 싶은 경우 입력 |
| `stime` | 시작시간(현재미사용) | Y | String | 6 |  |
| `edate` | 종료일자 | Y | String | 8 | 처음조회기준일(LE) / 처음조회일 경우 이 값 기준으로 조회 / ("99999999" 혹은 '당일') |
| `etime` | 종료시간(현재미사용) | Y | String | 6 |  |
| `cts_date` | 연속일자 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_date 값으로 설정 |
| `cts_time` | 연속시간 | Y | String | 10 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8411OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `jisiga` | 전일시가 | Y | Number | 8 |  |
| `jihigh` | 전일고가 | Y | Number | 8 |  |
| `jilow` | 전일저가 | Y | Number | 8 |  |
| `jiclose` | 전일종가 | Y | Number | 8 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 8 |  |
| `dihigh` | 당일고가 | Y | Number | 8 |  |
| `dilow` | 당일저가 | Y | Number | 8 |  |
| `diclose` | 당일종가 | Y | Number | 8 |  |
| `highend` | 상한가 | Y | Number | 8 |  |
| `lowend` | 하한가 | Y | Number | 8 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**t8411OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 10 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `jdiff_vol` | 거래량 | Y | Number | 12 |  |
| `jongchk` | 수정구분 | Y | Number | 13 |  |
| `rate` | 수정비율 | Y | Number | 6.2 |  |
| `pricechk` | 수정주가반영항목 | Y | Number | 13 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8412 · 주식차트(N분)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8412InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `ncnt` | 단위(n분) | Y | Number | 4 |  |
| `qrycnt` | 요청건수(최대-압축:2000비압축:500) | Y | Number | 4 |  |
| `nday` | 조회영업일수(0:미사용1>=사용) | Y | String | 1 |  |
| `sdate` | 시작일자 | Y | String | 8 | 기본값 : Space / (edate(필수입력) 기준으로 qrycnt 만큼 조회) / 조회구간을 설정하여 필터링 하고 싶은 경우 입력 |
| `stime` | 시작시간(현재미사용) | Y | String | 6 |  |
| `edate` | 종료일자 | Y | String | 8 | 처음조회기준일(LE) / 처음조회일 경우 이 값 기준으로 조회 / ("99999999" 혹은 '당일') |
| `etime` | 종료시간(현재미사용) | Y | String | 6 |  |
| `cts_date` | 연속일자 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_date 값으로 설정 |
| `cts_time` | 연속시간 | Y | String | 10 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8412OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `jisiga` | 전일시가 | Y | Number | 8 |  |
| `jihigh` | 전일고가 | Y | Number | 8 |  |
| `jilow` | 전일저가 | Y | Number | 8 |  |
| `jiclose` | 전일종가 | Y | Number | 8 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 8 |  |
| `dihigh` | 당일고가 | Y | Number | 8 |  |
| `dilow` | 당일저가 | Y | Number | 8 |  |
| `diclose` | 당일종가 | Y | Number | 8 |  |
| `highend` | 상한가 | Y | Number | 8 |  |
| `lowend` | 하한가 | Y | Number | 8 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**t8412OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 10 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `jdiff_vol` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `jongchk` | 수정구분 | Y | Number | 13 |  |
| `rate` | 수정비율 | Y | Number | 6.2 |  |
| `sign` | 종가등락구분(1:상한2:상승3:보합4:하한5:하락) | Y | String | 1 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8451 · (통합)주식챠트(일주월년) API용  (초당 1)

_요청_

**t8451InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `gubun` | 주기구분(2:일3:주4:월5:년) | Y | String | 1 |  |
| `qrycnt` | 요청건수(최대:500) | Y | Number | 4 |  |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `edate` | 종료일자 | Y | String | 8 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `comp_yn` | 압축여부(N:비압축) | Y | String | 1 | N:비압축 / OPEN API 압축 미제공 |
| `sujung` | 수정주가여부(Y:적용N:비적용) | Y | String | 1 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8451OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `jisiga` | 전일시가 | Y | Number | 8 |  |
| `jihigh` | 전일고가 | Y | Number |  |  |
| `jilow` | 전일저가 | Y | Number | 8 |  |
| `jiclose` | 전일종가 | Y | Number | 8 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 8 |  |
| `dihigh` | 당일고가 | Y | Number | 8 |  |
| `dilow` | 당일저가 | Y | Number | 8 |  |
| `diclose` | 당일종가 | Y | Number | 8 |  |
| `highend` | 상한가 | Y | Number | 8 |  |
| `lowend` | 하한가 | Y | Number | 8 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |
| `svi_uplmtprice` | 정적VI상한가 | Y | Number | 8 |  |
| `svi_dnlmtprice` | 정적VI하한가 | Y | Number | 8 |  |
| `nxt_fm_s_time` | NXT프리마켓장시작시간(HHMMSS) | Y | String | 6 |  |
| `nxt_fm_e_time` | NXT프리마켓장종료시간(HHMMSS) | Y | String | 6 |  |
| `nxt_fm_dshmin` | NXT프리마켓동시호가처리시간(MM:분) | Y | String | 2 |  |
| `nxt_am_s_time` | NXT에프터마켓장시작시간(HHMMSS) | Y | String | 6 |  |
| `nxt_am_e_time` | NXT에프터마켓장종료시간(HHMMSS) | Y | String | 6 |  |
| `nxt_am_dshmin` | NXT에프터마켓동시호가처리시간(MM:분) | Y | String | 2 |  |

**t8451OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 12 |  |
| `high` | 고가 | Y | Number | 12 |  |
| `low` | 저가 | Y | Number | 12 |  |
| `close` | 종가 | Y | Number | 12 |  |
| `jdiff_vol` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `jongchk` | 수정구분 | Y | Number | 13 |  |
| `rate` | 수정비율 | Y | Number | 6.2 |  |
| `pricechk` | 수정주가반영항목 | Y | Number | 13 |  |
| `ratevalue` | 수정비율반영거래대금 | Y | Number | 12 |  |
| `sign` | 종가등락구분(1:상한2:상승3:보합4:하한5:하락주식일만사용) | Y | String | 1 | 1:상한2:상승3:보합4:하한5:하락주식일만사용 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8452 · (통합)주식챠트(N분) API용  (초당 1)

_요청_

**t8452InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `ncnt` | 단위(n분) | Y | Number | 4 |  |
| `qrycnt` | 요청건수(최대:500) | Y | Number | 4 |  |
| `nday` | 조회영업일수(0:미사용1>=사용) | Y | String | 1 |  |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `stime` | 시작시간(현재미사용) | Y | String | 6 |  |
| `edate` | 종료일자 | Y | String | 8 |  |
| `etime` | 종료시간(현재미사용) | Y | String | 6 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `comp_yn` | 압축여부(N:비압축) | Y | String | 1 | N:비압축 / OPEN API 압축 미제공 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8452OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `jisiga` | 전일시가 | Y | Number | 8 |  |
| `jihigh` | 전일고가 | Y | Number | 8 |  |
| `jilow` | 전일저가 | Y | Number | 8 |  |
| `jiclosev` | 전일종가 | Y | Number | 8 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 8 |  |
| `dihigh` | 당일고가 | Y | Number | 8 |  |
| `dilow` | 당일저가 | Y | Number | 8 |  |
| `diclose` | 당일종가 | Y | Number | 8 |  |
| `highend` | 상한가 | Y | Number | 8 |  |
| `lowend` | 하한가 | Y | Number | 8 |  |
| `cts_date` | 연속일자 | Y | Number | 8 |  |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |
| `nxt_fm_s_time` | NXT프리마켓장시작시간(HHMMSS) | Y | String | 6 |  |
| `nxt_fm_e_time` | NXT프리마켓장종료시간(HHMMSS) | Y | String | 6 |  |
| `nxt_fm_dshmin` | NXT프리마켓동시호가처리시간(MM:분) | Y | String | 2 |  |
| `nxt_am_s_time` | NXT에프터마켓장시작시간(HHMMSS) | Y | String | 6 |  |
| `nxt_am_e_time` | NXT에프터마켓장종료시간(HHMMSS) | Y | String | 6 |  |
| `nxt_am_dshmin` | NXT에프터마켓동시호가처리시간(MM:분) | Y | String | 2 |  |

**t8452OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 10 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `jdiff_vol` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `jongchk` | 수정구분 | Y | Number | 13 |  |
| `rate` | 수정비율 | Y | Number | 6.2 |  |
| `sign` | 종가등락구분(1:상한2:상승3:보합4:하한5:하락) | Y | String | 1 | 1:상한2:상승3:보합4:하한5:하락 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8453 · (통합)주식챠트(틱/N틱) API용  (초당 1)

_요청_

**t8453InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `ncnt` | 단위(n틱) | Y | Number | 4 |  |
| `qrycnt` | 요청건수(최대:500) | Y | Number | 4 |  |
| `nday` | 조회영업일수(0:미사용1>=사용) | Y | String | 1 |  |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `stime` | 시작시간(현재미사용) | Y | String | 6 |  |
| `edate` | 종료일자 | Y | String | 8 |  |
| `etime` | 종료시간(현재미사용) | Y | String | 6 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `comp_yn` | 압축여부(N:비압축) | Y | String | 1 | N:비압축 / OPEN API 압축 미제공 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8453OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `jisiga` | 전일시가 | Y | Number | 8 |  |
| `jihigh` | 전일고가 | Y | Number | 8 |  |
| `jilow` | 전일저가 | Y | Number | 8 |  |
| `jicloseㅍ` | 전일종가 | Y | Number | 8 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 8 |  |
| `dihigh` | 당일고가 | Y | Number | 8 |  |
| `dilow` | 당일저가 | Y | Number | 8 |  |
| `diclose` | 당일종가 | Y | Number | 8 |  |
| `highend` | 상한가 | Y | Number | 8 |  |
| `lowend` | 하한가 | Y | Number | 8 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |
| `nxt_fm_s_time` | NXT프리마켓장시작시간(HHMMSS) | Y | String | 6 |  |
| `nxt_fm_e_time` | NXT프리마켓장종료시간(HHMMSS) | Y | String | 6 |  |
| `nxt_fm_dshmin` | NXT프리마켓동시호가처리시간(MM:분) | Y | String | 2 |  |
| `nxt_am_s_time` | NXT에프터마켓장시작시간(HHMMSS) | Y | String | 6 |  |
| `nxt_am_e_time` | NXT에프터마켓장종료시간(HHMMSS) | Y | String | 6 |  |
| `nxt_am_dshmin` | NXT에프터마켓동시호가처리시간(MM:분) | Y | String | 2 |  |

**t8453OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 10 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `jdiff_vol` | 거래량 | Y | Number | 12 |  |
| `jongchk` | 수정구분 | Y | Number | 13 |  |
| `rate` | 수정비율 | Y | Number | 6.2 |  |
| `pricechk` | 수정주가반영항목 | Y | Number | 13 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] ETF — `/stock/etf` (5 TR)

### t1901 · ETF현재가(시세)조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1901InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1901OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `recprice` | 기준가 | Y | Number | 8 |  |
| `avg` | 가중평균 | Y | Number | 8 |  |
| `uplmtprice` | 상한가 | Y | Number | 8 |  |
| `dnlmtprice` | 하한가 | Y | Number | 8 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `volumediff` | 거래량차 | Y | Number | 12 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `opentime` | 시가시간 | Y | String | 6 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `hightime` | 고가시간 | Y | String | 6 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `lowtime` | 저가시간 | Y | String | 6 |  |
| `high52w` | 52최고가 | Y | Number | 8 |  |
| `high52wdate` | 52최고가일 | Y | String | 8 |  |
| `low52w` | 52최저가 | Y | Number | 8 |  |
| `low52wdate` | 52최저가일 | Y | String | 8 |  |
| `exhratio` | 소진율 | Y | Number | 6.2 |  |
| `flmtvol` | 외국인보유수량 | Y | Number | 12 |  |
| `per` | PER | Y | Number | 6.2 |  |
| `listing` | 상장주식수(천) | Y | Number | 12 |  |
| `jkrate` | 증거금율 | Y | Number | 8 |  |
| `vol` | 회전율 | Y | Number | 6.2 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `value` | 누적거래대금 | Y | Number | 12 |  |
| `highyear` | 연중최고가 | Y | Number | 8 |  |
| `highyeardate` | 연중최고일자 | Y | String | 8 |  |
| `lowyear` | 연중최저가 | Y | Number | 8 |  |
| `lowyeardate` | 연중최저일자 | Y | String | 8 |  |
| `upname` | 업종명 | Y | String | 20 |  |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `upprice` | 업종현재가 | Y | Number | 7.2 |  |
| `upsign` | 업종전일비구분 | Y | String | 1 |  |
| `upchange` | 업종전일대비 | Y | Number | 6.2 |  |
| `updiff` | 업종등락율 | Y | Number | 6.2 |  |
| `futname` | 선물최근월물명 | Y | String | 20 |  |
| `futcode` | 선물최근월물코드 | Y | String | 8 |  |
| `futprice` | 선물현재가 | Y | Number | 6.2 |  |
| `futsign` | 선물전일비구분 | Y | String | 1 |  |
| `futchange` | 선물전일대비 | Y | Number | 6.2 |  |
| `futdiff` | 선물등락율 | Y | Number | 6.2 |  |
| `nav` | NAV | Y | Number | 8.2 |  |
| `navsign` | NAV전일대비구분 | Y | String | 1 |  |
| `navchange` | NAV전일대비 | Y | Number | 8.2 |  |
| `navdiff` | NAV등락율 | Y | Number | 6.2 |  |
| `cocrate` | 추적오차율 | Y | Number | 6.2 |  |
| `kasis` | 괴리율 | Y | Number | 6.2 |  |
| `subprice` | 대용가 | Y | Number | 10 |  |
| `offerno1` | 매도증권사코드1 | Y | String | 6 |  |
| `bidno1` | 매수증권사코드1 | Y | String | 6 |  |
| `dvol1` | 총매도수량1 | Y | Number | 8 |  |
| `svol1` | 총매수수량1 | Y | Number | 8 |  |
| `dcha1` | 매도증감1 | Y | Number | 8 |  |
| `scha1` | 매수증감1 | Y | Number | 8 |  |
| `ddiff1` | 매도비율1 | Y | Number | 6.2 |  |
| `sdiff1` | 매수비율1 | Y | Number | 6.2 |  |
| `offerno2` | 매도증권사코드2 | Y | String | 6 |  |
| `bidno2` | 매수증권사코드2 | Y | String | 6 |  |
| `dvol2` | 총매도수량2 | Y | Number | 8 |  |
| `svol2` | 총매수수량2 | Y | Number | 8 |  |
| `dcha2` | 매도증감2 | Y | Number | 8 |  |
| `scha2` | 매수증감2 | Y | Number | 8 |  |
| `ddiff2` | 매도비율2 | Y | Number | 6.2 |  |
| `sdiff2` | 매수비율2 | Y | Number | 6.2 |  |
| `offerno3` | 매도증권사코드3 | Y | String | 6 |  |
| `bidno3` | 매수증권사코드3 | Y | String | 6 |  |
| `dvol3` | 총매도수량3 | Y | Number | 8 |  |
| `svol3` | 총매수수량3 | Y | Number | 8 |  |
| `dcha3` | 매도증감3 | Y | Number | 8 |  |
| `scha3` | 매수증감3 | Y | Number | 8 |  |
| `ddiff3` | 매도비율3 | Y | Number | 6.2 |  |
| `sdiff3` | 매수비율3 | Y | Number | 6.2 |  |
| `offerno4` | 매도증권사코드4 | Y | String | 6 |  |
| `bidno4` | 매수증권사코드4 | Y | String | 6 |  |
| `dvol4` | 총매도수량4 | Y | Number | 8 |  |
| `svol4` | 총매수수량4 | Y | Number | 8 |  |
| `dcha4` | 매도증감4 | Y | Number | 8 |  |
| `scha4` | 매수증감4 | Y | Number | 8 |  |
| `ddiff4` | 매도비율4 | Y | Number | 6.2 |  |
| `sdiff4` | 매수비율4 | Y | Number | 6.2 |  |
| `offerno5` | 매도증권사코드5 | Y | String | 6 |  |
| `bidno5` | 매수증권사코드5 | Y | String | 6 |  |
| `dvol5` | 총매도수량5 | Y | Number | 8 |  |
| `svol5` | 총매수수량5 | Y | Number | 8 |  |
| `dcha5` | 매도증감5 | Y | Number | 8 |  |
| `scha5` | 매수증감5 | Y | Number | 8 |  |
| `ddiff5` | 매도비율5 | Y | Number | 6.2 |  |
| `sdiff5` | 매수비율5 | Y | Number | 6.2 |  |
| `fwdvl` | 외국계매도합계수량 | Y | Number | 12 |  |
| `ftradmdcha` | 외국계매도직전대비 | Y | Number | 12 |  |
| `ftradmddiff` | 외국계매도비율 | Y | Number | 6.2 |  |
| `fwsvl` | 외국계매수합계수량 | Y | Number | 12 |  |
| `ftradmscha` | 외국계매수직전대비 | Y | Number | 12 |  |
| `ftradmsdiff` | 외국계매수비율 | Y | Number | 6.2 |  |
| `upname2` | 참고지수명 | Y | String | 20 |  |
| `upcode2` | 참고지수코드 | Y | String | 3 |  |
| `upprice2` | 참고지수현재가 | Y | Number | 7.2 |  |
| `jnilnav` | 전일NAV | Y | Number | 8.2 |  |
| `jnilnavsign` | 전일NAV전일대비구분 | Y | String | 1 |  |
| `jnilnavchange` | 전일NAV전일대비 | Y | Number | 8.2 |  |
| `jnilnavdiff` | 전일NAV등락율 | Y | Number | 6.2 |  |
| `etftotcap` | 순자산총액(억원) | Y | Number | 12 |  |
| `spread` | 스프레드 | Y | Number | 6.2 |  |
| `leverage` | 레버리지 | Y | Number | 2 |  |
| `taxgubun` | 과세구분 | Y | String | 1 |  |
| `opcom_nmk` | 운용사 | Y | String | 20 |  |
| `lp_nm1` | LP1 | Y | String | 20 |  |
| `lp_nm2` | LP2 | Y | String | 20 |  |
| `lp_nm3` | LP3 | Y | String | 20 |  |
| `lp_nm4` | LP4 | Y | String | 20 |  |
| `lp_nm5` | LP5 | Y | String | 20 |  |
| `etf_cp` | 복제방법 | Y | String | 10 |  |
| `etf_kind` | 상품유형(Filler) | Y | String | 10 |  |
| `vi_gubun` | VI발동해제 | Y | String | 10 |  |
| `etn_kind_cd` | ETN상품분류 | Y | String | 20 |  |
| `lastymd` | ETN만기일 | Y | String | 8 |  |
| `payday` | ETN지급일 | Y | String | 8 |  |
| `lastdate` | ETN최종거래일 | Y | String | 8 |  |
| `issuernmk` | ETN발행시장참가자 | Y | String | 20 |  |
| `last_sdate` | ETN만기상환가격결정시작일 | Y | String | 8 |  |
| `last_edate` | ETN만기상환가격결정종료일 | Y | String | 8 |  |
| `lp_holdvol` | ETNLP보유수량 | Y | String | 12 |  |
| `listdate` | 상장일 | Y | String | 8 |  |
| `etp_gb` | ETP상품구분코드 | Y | String | 1 |  |
| `etn_elback_yn` | ETN조기상환가능여부 | Y | String | 1 |  |
| `settletype` | 최종결제 | Y | String | 2 |  |
| `idx_asset_class1` | 지수자산분류코드(대분류) | Y | String | 2 |  |
| `ty_text` | ETF/ETN투자유의 | Y | String | 8 |  |
| `leverage2` | 추적수익률배수 | Y | Number | 6.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1902 · ETF시간별추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1902InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `time` | 시간 | Y | String | 6 | 연속조회키 연속 조회시 이 값을 InBlock의 time 필드에 넣어준다. |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1902OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `time` | 시간 | Y | String | 6 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `upname` | 업종지수명 | Y | String | 20 |  |

**t1902OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `navdiff` | NAV대비 | Y | Number | 9.2 |  |
| `nav` | NAV | Y | Number | 9.2 |  |
| `navchange` | 전일대비 | Y | Number | 9.2 |  |
| `crate` | 추적오차 | Y | Number | 9.2 |  |
| `grate` | 괴리 | Y | Number | 9.2 |  |
| `jisu` | 지수 | Y | Number | 8.2 |  |
| `jichange` | 전일대비 | Y | Number | 8.2 |  |
| `jirate` | 전일대비율 | Y | Number | 8.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1903 · ETF일별추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1903InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `date` | 일자 | Y | String | 8 | 연속조회키 연속 조회시 이 값을 InBlock의 date 필드에 넣어준다. |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1903OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자 | Y | String | 8 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `upname` | 업종지수명 | Y | String | 20 |  |

**t1903OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 일자 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `navdiff` | NAV대비 | Y | Number | 9.2 |  |
| `nav` | NAV | Y | Number | 9.2 |  |
| `navchange` | 전일대비 | Y | Number | 9.2 |  |
| `crate` | 추적오차 | Y | Number | 9.2 |  |
| `grate` | 괴리 | Y | Number | 9.2 |  |
| `jisu` | 지수 | Y | Number | 8.2 |  |
| `jichange` | 전일대비 | Y | Number | 8.2 |  |
| `jirate` | 전일대비율 | Y | Number | 8.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1904 · ETF구성종목조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1904InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | ETF단축코드 | Y | String | 6 |  |
| `date` | PDF적용일자 | Y | String | 8 |  |
| `sgb` | 정렬기준(1:평가금액2:증권수) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1904OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `chk_tday` | 당일구분 | Y | String | 1 |  |
| `date` | PDF적용일자 | Y | String | 8 |  |
| `price` | ETF현재가 | Y | Number | 8 |  |
| `sign` | ETF전일대비구분 | Y | String | 1 |  |
| `change` | ETF전일대비 | Y | Number | 8 |  |
| `diff` | ETF등락율 | Y | Number | 6.2 |  |
| `volume` | ETF누적거래량 | Y | Number | 12 |  |
| `nav` | NAV | Y | Number | 8.2 |  |
| `navsign` | NAV전일대비구분 | Y | String | 1 |  |
| `navchange` | NAV전일대비 | Y | Number | 8.2 |  |
| `navdiff` | NAV등락율 | Y | Number | 6.2 |  |
| `jnilnav` | 전일NAV | Y | Number | 8.2 |  |
| `jnilnavsign` | 전일NAV전일대비구분 | Y | String | 1 |  |
| `jnilnavchange` | 전일NAV전일대비 | Y | Number | 8.2 |  |
| `jnilnavdiff` | 전일NAV등락율 | Y | Number | 6.2 |  |
| `upname` | 업종명 | Y | String | 20 |  |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `upprice` | 업종현재가 | Y | Number | 7.2 |  |
| `upsign` | 업종전일비구분 | Y | String | 1 |  |
| `upchange` | 업종전일대비 | Y | Number | 6.2 |  |
| `updiff` | 업종등락율 | Y | Number | 6.2 |  |
| `futname` | 선물최근월물명 | Y | String | 20 |  |
| `futcode` | 선물최근월물코드 | Y | String | 8 |  |
| `futprice` | 선물현재가 | Y | Number | 6.2 |  |
| `futsign` | 선물전일비구분 | Y | String | 1 |  |
| `futchange` | 선물전일대비 | Y | Number | 6.2 |  |
| `futdiff` | 선물등락율 | Y | Number | 6.2 |  |
| `upname2` | 참고지수명 | Y | String | 20 |  |
| `upcode2` | 참고지수코드 | Y | String | 3 |  |
| `upprice2` | 참고지수현재가 | Y | Number | 7.2 |  |
| `etftotcap` | 순자산총액(단위:억) | Y | Number | 12 |  |
| `etfnum` | 구성종목수 | Y | Number | 4 |  |
| `etfcunum` | CU주식수 | Y | Number | 12 |  |
| `cash` | 현금 | Y | Number | 12 |  |
| `opcom_nmk` | 운용사명 | Y | String | 20 |  |
| `tot_pval` | 전종목평가금액합 | Y | Number | 12 |  |
| `tot_sigatval` | 전종목구성시가총액합 | Y | Number | 12 |  |

**t1904OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 단축코드 | Y | String | 12 |  |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `value` | 거래대금(백만) | Y | Number | 12 |  |
| `icux` | 단위증권수(계약수/원화현금/USD현금/창고증권) | Y | Number | 12 |  |
| `parprice` | 액면금액/설정현금액 | Y | Number | 12 |  |
| `pvalue` | 평가금액 | Y | Number | 12 |  |
| `sigatvalue` | 구성시가총액 | Y | Number | 12 |  |
| `profitdate` | PDF적용일자 | Y | String | 8 |  |
| `weight` | 비중(평가금액) | Y | Number | 6.2 |  |
| `diff2` | ETF종목과등락차 | Y | Number | 6.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1906 · ETFLP호가  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1906InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1906OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `lp_offerrem1` | LP매도호가수량1 | Y | Number | 12 |  |
| `lp_bidrem1` | LP매수호가수량1 | Y | Number | 12 |  |
| `lp_offerrem2` | LP매도호가수량2 | Y | Number | 12 |  |
| `lp_bidrem2` | LP매수호가수량2 | Y | Number | 12 |  |
| `lp_offerrem3` | LP매도호가수량3 | Y | Number | 12 |  |
| `lp_bidrem3` | LP매수호가수량3 | Y | Number | 12 |  |
| `lp_offerrem4` | LP매도호가수량4 | Y | Number | 12 |  |
| `lp_bidrem4` | LP매수호가수량4 | Y | Number | 12 |  |
| `lp_offerrem5` | LP매도호가수량5 | Y | Number | 12 |  |
| `lp_bidrem5` | LP매수호가수량5 | Y | Number | 12 |  |
| `lp_offerrem6` | LP매도호가수량6 | Y | Number | 12 |  |
| `lp_bidrem6` | LP매수호가수량6 | Y | Number | 12 |  |
| `lp_offerrem7` | LP매도호가수량7 | Y | Number | 12 |  |
| `lp_bidrem7` | LP매수호가수량7 | Y | Number | 12 |  |
| `lp_offerrem8` | LP매도호가수량8 | Y | Number | 12 |  |
| `lp_bidrem8` | LP매수호가수량8 | Y | Number | 12 |  |
| `lp_offerrem9` | LP매도호가수량9 | Y | Number | 12 |  |
| `lp_bidrem9` | LP매수호가수량9 | Y | Number | 12 |  |
| `lp_offerrem10` | LP매도호가수량10 | Y | Number | 12 |  |
| `lp_bidrem10` | LP매수호가수량10 | Y | Number | 12 |  |
| `jnilclose` | 전일종가 | Y | Number | 8 |  |
| `offerho1` | 매도호가1 | Y | Number | 8 |  |
| `bidho1` | 매수호가1 | Y | Number | 8 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 12 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 12 |  |
| `preoffercha1` | 직전매도대비수량1 | Y | Number | 12 |  |
| `prebidcha1` | 직전매수대비수량1 | Y | Number | 12 |  |
| `offerho2` | 매도호가2 | Y | Number | 8 |  |
| `bidho2` | 매수호가2 | Y | Number | 8 |  |
| `offerrem2` | 매도호가수량2 | Y | Number | 12 |  |
| `bidrem2` | 매수호가수량2 | Y | Number | 12 |  |
| `preoffercha2` | 직전매도대비수량2 | Y | Number | 12 |  |
| `prebidcha2` | 직전매수대비수량2 | Y | Number | 12 |  |
| `offerho3` | 매도호가3 | Y | Number | 8 |  |
| `bidho3` | 매수호가3 | Y | Number | 8 |  |
| `offerrem3` | 매도호가수량3 | Y | Number | 12 |  |
| `bidrem3` | 매수호가수량3 | Y | Number | 12 |  |
| `preoffercha3` | 직전매도대비수량3 | Y | Number | 12 |  |
| `prebidcha3` | 직전매수대비수량3 | Y | Number | 12 |  |
| `offerho4` | 매도호가4 | Y | Number | 8 |  |
| `bidho4` | 매수호가4 | Y | Number | 8 |  |
| `offerrem4` | 매도호가수량4 | Y | Number | 12 |  |
| `bidrem4` | 매수호가수량4 | Y | Number | 12 |  |
| `preoffercha4` | 직전매도대비수량4 | Y | Number | 12 |  |
| `prebidcha4` | 직전매수대비수량4 | Y | Number | 12 |  |
| `offerho5` | 매도호가5 | Y | Number | 8 |  |
| `bidho5` | 매수호가5 | Y | Number | 8 |  |
| `offerrem5` | 매도호가수량5 | Y | Number | 12 |  |
| `bidrem5` | 매수호가수량5 | Y | Number | 12 |  |
| `preoffercha5` | 직전매도대비수량5 | Y | Number | 12 |  |
| `prebidcha5` | 직전매수대비수량5 | Y | Number | 12 |  |
| `offerho6` | 매도호가6 | Y | Number | 8 |  |
| `bidho6` | 매수호가6 | Y | Number | 8 |  |
| `offerrem6` | 매도호가수량6 | Y | Number | 12 |  |
| `bidrem6` | 매수호가수량6 | Y | Number | 12 |  |
| `preoffercha6` | 직전매도대비수량6 | Y | Number | 12 |  |
| `prebidcha6` | 직전매수대비수량6 | Y | Number | 12 |  |
| `offerho7` | 매도호가7 | Y | Number | 8 |  |
| `bidho7` | 매수호가7 | Y | Number | 8 |  |
| `offerrem7` | 매도호가수량7 | Y | Number | 12 |  |
| `bidrem7` | 매수호가수량7 | Y | Number | 12 |  |
| `preoffercha7` | 직전매도대비수량7 | Y | Number | 12 |  |
| `prebidcha7` | 직전매수대비수량7 | Y | Number | 12 |  |
| `offerho8` | 매도호가8 | Y | Number | 8 |  |
| `bidho8` | 매수호가8 | Y | Number | 8 |  |
| `offerrem8` | 매도호가수량8 | Y | Number | 12 |  |
| `bidrem8` | 매수호가수량8 | Y | Number | 12 |  |
| `preoffercha8` | 직전매도대비수량8 | Y | Number | 12 |  |
| `prebidcha8` | 직전매수대비수량8 | Y | Number | 12 |  |
| `offerho9` | 매도호가9 | Y | Number | 8 |  |
| `bidho9` | 매수호가9 | Y | Number | 8 |  |
| `offerrem9` | 매도호가수량9 | Y | Number | 12 |  |
| `bidrem9` | 매수호가수량9 | Y | Number | 12 |  |
| `preoffercha9` | 직전매도대비수량9 | Y | Number | 12 |  |
| `prebidcha9` | 직전매수대비수량9 | Y | Number | 12 |  |
| `offerho10` | 매도호가10 | Y | Number | 8 |  |
| `bidho10` | 매수호가10 | Y | Number | 8 |  |
| `offerrem10` | 매도호가수량10 | Y | Number | 12 |  |
| `bidrem10` | 매수호가수량10 | Y | Number | 12 |  |
| `preoffercha10` | 직전매도대비수량10 | Y | Number | 12 |  |
| `prebidcha10` | 직전매수대비수량10 | Y | Number | 12 |  |
| `offer` | 매도호가수량합 | Y | Number | 12 |  |
| `bid` | 매수호가수량합 | Y | Number | 12 |  |
| `preoffercha` | 직전매도대비수량합 | Y | Number | 12 |  |
| `prebidcha` | 직전매수대비수량합 | Y | Number | 12 |  |
| `hotime` | 수신시간 | Y | String | 8 |  |
| `yeprice` | 예상체결가격 | Y | Number | 8 |  |
| `yevolume` | 예상체결수량 | Y | Number | 12 |  |
| `yesign` | 예상체결전일구분 | Y | String | 1 |  |
| `yechange` | 예상체결전일대비 | Y | Number | 8 |  |
| `yediff` | 예상체결등락율 | Y | Number | 6.2 |  |
| `tmoffer` | 시간외매도잔량 | Y | Number | 12 |  |
| `tmbid` | 시간외매수잔량 | Y | Number | 12 |  |
| `ho_status` | 동시구분 | Y | String | 1 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `uplmtprice` | 상한가 | Y | Number | 8 |  |
| `dnlmtprice` | 하한가 | Y | Number | 8 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `krx_midprice` | KRX중간가격 | Y | Number | 8 |  |
| `krx_offermidsumrem` | KRX매도중간가잔량합계수량 | Y | Number | 9 |  |
| `krx_bidmidsumrem` | KRX매수중간가잔량합계수량  | Y | Number | 9 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [해외주식] 시세 — `/overseas-stock/market-data` (5 TR)

### g3101 · 해외주식 API 현재가 조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `g3101InBlock` | g3101InBlock | Y | Object |  |  |
| `delaygb` | 지연구분 | Y | String | 1 | R |
| `keysymbol` | KEY종목코드 | Y | String | 18 | ex)82TSLA |
| `exchcd` | 거래소코드 | Y | String | 2 | 81 : 뉴욕/아멕스, 82 : 나스닥 |
| `symbol` | 종목코드 | Y | String | 16 | ex)TSLA |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부 Y:연속○ N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `g3101OutBlock` | g3101OutBlock | Y | Object |  |  |
| `delaygb` | 지연구분 | Y | String | 1 | R |
| `keysymbol` | KEY종목코드 | Y | String | 18 | ex)82TSLA |
| `exchcd` | 거래소코드 | Y | String | 2 | 81 : 뉴욕/아멕스, 82 : 나스닥 |
| `exchange` | 거래소ID | Y | String | 4 | 81 : 뉴욕/아멕스, 82 : 나스닥 |
| `suspend` | 거래상태 | Y | String | 1 | Y:정지 N: 보통 |
| `sellonly` | 매매구분 | Y | String | 1 | 0:매매가능 / 1:매도만가능 / 2:매매불가 |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `korname` | 한글종목명 | Y | String | 64 |  |
| `induname` | 업종한글명 | Y | String | 40 |  |
| `low52p` | 52주최저가 | Y | Number | 15.6 |  |
| `floatpoint` | 소숫점자릿수 | Y | String | 1 |  |
| `currency` | 외환코드 | Y | String | 4 |  |
| `price` | 현재가 | Y | Number | 15.6 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `diff` | 전일대비 | Y | Number | 15.6 |  |
| `rate` | 등락률 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 16 |  |
| `amount` | 거래대금 | Y | Number | 15 |  |
| `high52p` | 52주최고가 | Y | Number | 15.6 |  |
| `uplimit` | 상한가 | Y | Number | 15.6 |  |
| `dnlimit` | 하한가 | Y | Number | 15.6 |  |
| `open` | 시가 | Y | Number | 15.6 |  |
| `high` | 고가 | Y | Number | 15.6 |  |
| `low` | 저가 | Y | Number | 15.6 |  |
| `perv` | PER | Y | Number | 9.2 |  |
| `epsv` | EPS | Y | Number | 9.2 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부 Y:연속○ N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |

### g3102 · 해외주식 API 시간대별  (초당 10)

_요청_

**g3102InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `delaygb` | 지연구분 | Y | String | 1 | R |
| `keysymbol` | KEY종목코드 | Y | String | 18 | ex) 82TSLA |
| `exchcd` | 거래소코드 | Y | String | 2 | 81 : 뉴욕/아멕스, 82 : 나스닥 |
| `readcnt` | 조회갯수 | Y | Number | 4 |  |
| `cts_seq` | 연속시퀀스 | Y | Number | 17 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 Y:연속○ N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**g3102OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `cts_seq` | 연속시퀀스 | Y | Number | 17 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**g3102OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `locdate` | 현지일자 | Y | String | 8 |  |
| `loctime` | 현지시간 | Y | String | 6 |  |
| `kordate` | 한국일자 | Y | String | 8 |  |
| `kortime` | 한국시간 | Y | String | 6 |  |
| `price` | 현재가 | Y | Number | 15.6 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `diff` | 전일대비 | Y | Number | 15.6 |  |
| `rate` | 등락률 | Y | Number | 6.2 |  |
| `open` | 시가 | Y | Number | 15.6 |  |
| `high` | 고가 | Y | Number | 15.6 |  |
| `low` | 저가 | Y | Number | 15.6 |  |
| `exevol` | 체결량 | Y | Number | 10 |  |
| `cgubun` | 체결구분 | Y | String | 1 |  |
| `floatpoint` | 소숫점자릿수 | Y | String | 1 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 Y:연속○ N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### g3104 · 해외주식 API 종목정보 조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**g3104InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**g3104OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `exchange` | 거래소ID | Y | String | 4 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `korname` | 한글종목명 | Y | String | 64 |  |
| `engname` | 영문종목명 | Y | String | 64 |  |
| `exchange_name` | 거래소명 | Y | String | 16 |  |
| `nation_name` | 국가명 | Y | String | 16 |  |
| `induname` | 업종명 | Y | String | 40 |  |
| `instname` | 증권종류 | Y | String | 16 |  |
| `floatpoint` | 소숫점자릿수 | Y | String | 1 |  |
| `currency` | 거래통화 | Y | String | 4 |  |
| `suspend` | 거래상태 | Y | String | 1 |  |
| `sellonly` | 매매구분 | Y | String | 1 |  |
| `share` | 발행주식수 | Y | Number | 16 |  |
| `untprc` | 호가단위 | Y | Number | 15.6 |  |
| `bidlotsize` | 매수주문단위 | Y | String | 4 |  |
| `asklotsize` | 매도주문단위 | Y | String | 4 |  |
| `volume` | 거래량 | Y | Number | 16 |  |
| `amount` | 거래대금 | Y | Number | 16 |  |
| `pcls` | 전일종가 | Y | Number | 15.6 |  |
| `clos` | 기준가 | Y | Number | 15.6 |  |
| `open` | 시가 | Y | Number | 15.6 |  |
| `high` | 고가 | Y | Number | 15.6 |  |
| `low` | 저가 | Y | Number | 15.6 |  |
| `high52p` | 52주고가 | Y | Number | 15.6 |  |
| `low52p` | 52주저가 | Y | Number | 15.6 |  |
| `shareprc` | 시가총액 | Y | Number | 16 |  |
| `perv` | PER | Y | Number | 9.2 |  |
| `epsv` | EPS | Y | Number | 9.2 |  |
| `exrate` | 환율 | Y | Number | 15.2 |  |
| `bidlotsize2` | 매수주문단위2 | Y | String | 8 |  |
| `asklotsize2` | 매도주문단위2 | Y | String | 8 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |

### g3106 · 해외주식 API 현재가호가 조회  (초당 10)

_요청_

**g3106InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**g3106OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `korname` | 한글종목명 | Y | String | 64 |  |
| `price` | 현재가 | Y | Number | 15.6 |  |
| `floatpoint` | 소숫점자릿수 | Y | String | 1 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `diff` | 전일대비 | Y | Number | 15.6 |  |
| `rate` | 등락률 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 16 |  |
| `amount` | 누적거래대금 | Y | Number | 15 |  |
| `jnilclose` | 전일종가 | Y | Number | 15.6 |  |
| `open` | 시가 | Y | Number | 15.6 |  |
| `high` | 고가 | Y | Number | 15.6 |  |
| `low` | 저가 | Y | Number | 15.6 |  |
| `hotime` | 호가수신시간 | Y | String | 6 |  |
| `offerho1` | 매도호가1 | Y | Number | 15.6 |  |
| `bidho1` | 매수호가1 | Y | Number | 15.6 |  |
| `offercnt1` | 매도호가건수1 | Y | String | 10 |  |
| `bidcnt1` | 매수호가건수1 | Y | String | 10 |  |
| `offerrem1` | 매도호가잔량1 | Y | Number | 10 |  |
| `bidrem1` | 매수호가잔량1 | Y | Number | 10 |  |
| `offerho2` | 매도호가2 | Y | Number | 15.6 |  |
| `bidho2` | 매수호가2 | Y | Number | 15.6 |  |
| `offercnt2` | 매도호가건수2 | Y | String | 10 |  |
| `bidcnt2` | 매수호가건수2 | Y | String | 10 |  |
| `offerrem2` | 매도호가잔량2 | Y | Number | 10 |  |
| `bidrem2` | 매수호가잔량2 | Y | Number | 10 |  |
| `offerho3` | 매도호가3 | Y | Number | 15.6 |  |
| `bidho3` | 매수호가3 | Y | Number | 15.6 |  |
| `offercnt3` | 매도호가건수3 | Y | String | 10 |  |
| `bidcnt3` | 매수호가건수3 | Y | String | 10 |  |
| `offerrem3` | 매도호가잔량3 | Y | Number | 10 |  |
| `bidrem3` | 매수호가잔량3 | Y | Number | 10 |  |
| `offerho4` | 매도호가4 | Y | Number | 15.6 |  |
| `bidho4` | 매수호가4 | Y | Number | 15.6 |  |
| `offercnt4` | 매도호가건수4 | Y | String | 10 |  |
| `bidcnt4` | 매수호가건수4 | Y | String | 10 |  |
| `offerrem4` | 매도호가잔량4 | Y | Number | 10 |  |
| `bidrem4` | 매수호가잔량4 | Y | Number | 10 |  |
| `offerho5` | 매도호가5 | Y | Number | 15.6 |  |
| `bidho5` | 매수호가5 | Y | Number | 15.6 |  |
| `offercnt5` | 매도호가건수5 | Y | String | 10 |  |
| `bidcnt5` | 매수호가건수5 | Y | String | 10 |  |
| `offerrem5` | 매도호가잔량5 | Y | Number | 10 |  |
| `bidrem5` | 매수호가잔량5 | Y | Number | 10 |  |
| `offerho6` | 매도호가6 | Y | Number | 15.6 |  |
| `bidho6` | 매수호가6 | Y | Number | 15.6 |  |
| `offercnt6` | 매도호가건수6 | Y | String | 10 |  |
| `bidcnt6` | 매수호가건수6 | Y | String | 10 |  |
| `offerrem6` | 매도호가잔량6 | Y | Number | 10 |  |
| `bidrem6` | 매수호가잔량6 | Y | Number | 10 |  |
| `offerho7` | 매도호가7 | Y | Number | 15.6 |  |
| `bidho7` | 매수호가7 | Y | Number | 15.6 |  |
| `offercnt7` | 매도호가건수7 | Y | String | 10 |  |
| `bidcnt7` | 매수호가건수7 | Y | String | 10 |  |
| `offerrem7` | 매도호가잔량7 | Y | Number | 10 |  |
| `bidrem7` | 매수호가잔량7 | Y | Number | 10 |  |
| `offerho8` | 매도호가8 | Y | Number | 15.6 |  |
| `bidho8` | 매수호가8 | Y | Number | 15.6 |  |
| `offercnt8` | 매도호가건수8 | Y | String | 10 |  |
| `bidcnt8` | 매수호가건수8 | Y | String | 10 |  |
| `offerrem8` | 매도호가잔량8 | Y | Number | 10 |  |
| `bidrem8` | 매수호가잔량8 | Y | Number | 10 |  |
| `offerho9` | 매도호가9 | Y | Number | 15.6 |  |
| `bidho9` | 매수호가9 | Y | Number | 15.6 |  |
| `offercnt9` | 매도호가건수9 | Y | String | 10 |  |
| `bidcnt9` | 매수호가건수9 | Y | String | 10 |  |
| `offerrem9` | 매도호가잔량9 | Y | Number | 10 |  |
| `bidrem9` | 매수호가잔량9 | Y | Number | 10 |  |
| `offerho10` | 매도호가10 | Y | Number | 15.6 |  |
| `bidho10` | 매수호가10 | Y | Number | 15.6 |  |
| `offercnt10` | 매도호가건수10 | Y | String | 10 |  |
| `bidcnt10` | 매수호가건수10 | Y | String | 10 |  |
| `offerrem10` | 매도호가잔량10 | Y | Number | 10 |  |
| `bidrem10` | 매수호가잔량10 | Y | Number | 10 |  |
| `offercnt` | 매도호가건수합 | Y | String | 10 |  |
| `bidcnt` | 매수호가건수합 | Y | String | 10 |  |
| `offer` | 매도호가잔량합 | Y | Number | 10 |  |
| `bid` | 매수호가잔량합 | Y | Number | 10 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |

### g3190 · 해외주식 API 마스터 조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**g3190InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `natcode` | 국가구분 | Y | String | 2 |  |
| `exgubun` | 거래소구분 | Y | String | 1 |  |
| `readcnt` | 조회갯수 | Y | Number | 4 |  |
| `cts_value` | 연속구분 | Y | String | 16 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**g3190OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `natcode` | 국가구분 | Y | String | 2 |  |
| `exgubun` | 거래소구분 | Y | String | 1 |  |
| `cts_value` | 연속구분 | Y | String | 16 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `g3190OutBlock1` | g3190OutBlock1 | Y | Object |  |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `natcode` | 국가코드 | Y | String | 2 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `seccode` | 거래소종목코드 | Y | String | 18 |  |
| `korname` | 한글종목명 | Y | String | 64 |  |
| `engname` | 영문종목명 | Y | String | 64 |  |
| `currency` | 외환코드 | Y | String | 4 |  |
| `isin` | ISIN | Y | String | 12 |  |
| `floatpoint` | FLOATPOINT | Y | String | 1 |  |
| `indusury` | 업종코드 | Y | String | 4 |  |
| `share` | 상장주식수 | Y | Number | 16 |  |
| `marketcap` | 자본금 | Y | Number | 16 |  |
| `par` | 액면가 | Y | Number | 15.6 |  |
| `parcurr` | 액면가외환코드 | Y | String | 4 |  |
| `bidlotsize2` | 매수주문단위2 | Y | String | 8 |  |
| `asklotsize2` | 매도주문단위2 | Y | String | 8 |  |
| `clos` | 기준가 | Y | Number | 15.6 |  |
| `listed_date` | 상장일자 | Y | String | 8 |  |
| `expire_date` | 만기일자 | Y | String | 8 |  |
| `suspend` | 거래정지여부 | Y | String | 1 |  |
| `bymd` | 영업일자 | Y | String | 8 |  |
| `sellonly` | SELLONLY구분 | Y | String | 8 |  |
| `stamp` | 인지세여부 | Y | String | 1 |  |
| `ticktype` | TICKSIZETYPE | Y | String | 8 |  |
| `pcls` | 전일종가 | Y | Number | 15.6 |  |
| `vcmf` | VCM대상종목 | Y | String | 1 |  |
| `casf` | CAS대상종목 | Y | String | 1 |  |
| `posf` | POS대상종목 | Y | String | 1 |  |
| `point` | 소수점매매가능종목 | Y | String | 1 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |


## [해외주식] 실시간 시세 — `/websocket/overseas-stock` (7 TR)

### AS0 · 해외주식주문접수(미국)  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 8 |  |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `accno` | 계좌번호 | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `len` | 헤더길이 | Y | String | 6 |  |
| `gubun` | 헤더구분 | Y | String | 1 |  |
| `compress` | 압축구분 | Y | String | 1 |  |
| `encrypt` | 암호구분 | Y | String | 1 |  |
| `offset` | 공통시작지점 | Y | String | 3 |  |
| `trcode` | TRCODE | Y | String | 8 |  |
| `comid` | 이용사번호 | Y | String | 3 |  |
| `userid` | 사용자ID | Y | String | 16 |  |
| `media` | 접속매체 | Y | String | 2 |  |
| `ifid` | I/F일련번호 | Y | String | 3 |  |
| `seq` | 전문일련번호 | Y | String | 9 |  |
| `trid` | TR추적ID | Y | String | 16 |  |
| `pubip` | 공인IP | Y | String | 12 |  |
| `prvip` | 사설IP | Y | String | 12 |  |
| `pcbpno` | 처리지점번호 | Y | String | 3 |  |
| `bpno` | 지점번호 | Y | String | 3 |  |
| `termno` | 단말번호 | Y | String | 8 |  |
| `lang` | 언어구분 | Y | String | 1 |  |
| `proctm` | AP처리시간 | Y | String | 9 |  |
| `msgcode` | 메세지코드 | Y | String | 4 |  |
| `outgu` | 메세지출력구분 | Y | String | 1 |  |
| `compreq` | 압축요청구분 | Y | String | 1 |  |
| `funckey` | 기능키 | Y | String | 4 |  |
| `reqcnt` | 요청레코드개수 | Y | String | 4 |  |
| `filler` | 예비영역 | Y | String | 6 |  |
| `cont` | 연속구분 | Y | String | 1 |  |
| `contkey` | 연속키값 | Y | String | 18 |  |
| `varlen` | 가변시스템길이 | Y | String | 2 |  |
| `varhdlen` | 가변해더길이 | Y | String | 2 |  |
| `varmsglen` | 가변메시지길이 | Y | String | 2 |  |
| `trsrc` | 조회발원지 | Y | String | 1 |  |
| `eventid` | I/F이벤트ID | Y | String | 4 |  |
| `ifinfo` | I/F정보 | Y | String | 4 |  |
| `filler1` | 예비영역 | Y | String | 41 |  |
| `sOrdxctPtnCode` | 주문체결유형코드 | Y | String | 2 |  |
| `sOrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `sOrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `sOrgOrdNo` | 원주문번호 | Y | String | 10 |  |
| `sAcntNo` | 계좌번호 | Y | String | 20 |  |
| `sPwd` | 비밀번호 | Y | String | 8 |  |
| `sIsuNo` | 종목번호 | Y | String | 12 |  |
| `sShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `sIsuNm` | 종목명 | Y | String | 40 |  |
| `sOrdQty` | 주문수량 | Y | String | 16 |  |
| `sOrdPrc` | 주문가 | Y | String | 13 |  |
| `sOrdCndi` | 주문조건 | Y | String | 1 |  |
| `sOrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `sStrtgCode` | 전략코드 | Y | String | 6 |  |
| `sGrpId` | 그룹ID | Y | String | 20 |  |
| `sOrdSeqno` | 주문회차 | Y | String | 10 |  |
| `sCommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `sOrdNo` | 주문번호 | Y | String | 10 |  |
| `sOrdTime` | 주문시각 | Y | String | 9 |  |
| `sPrntOrdNo` | 모주문번호 | Y | String | 10 |  |
| `sOrgOrdUnercQty` | 원주문미체결수량 | Y | String | 16 |  |
| `sOrgOrdMdfyQty` | 원주문정정수량 | Y | String | 16 |  |
| `sOrgOrdCancQty` | 원주문취소수량 | Y | String | 16 |  |
| `sNmcpySndNo` | 비회원사송신번호 | Y | String | 10 |  |
| `sOrdAmt` | 주문금액 | Y | String | 16 |  |
| `sBnsTp` | 매매구분 | Y | String | 1 |  |
| `sMtiordSeqno` | 복수주문일련번호 | Y | String | 10 |  |
| `sOrdUserId` | 주문사원번호 | Y | String | 16 |  |
| `sSpotOrdQty` | 실물주문수량 | Y | String | 16 |  |
| `sRuseOrdQty` | 재사용주문수량 | Y | String | 16 |  |
| `sOrdMny` | 주문현금 | Y | String | 16 |  |
| `sOrdSubstAmt` | 주문대용금액 | Y | String | 16 |  |
| `sOrdRuseAmt` | 주문재사용금액 | Y | String | 16 |  |
| `sUseCmsnAmt` | 사용수수료 | Y | String | 16 |  |
| `sSecBalQty` | 잔고수량 | Y | String | 16 |  |
| `sSpotOrdAbleQty` | 실물주문가능수량 | Y | String | 16 |  |
| `sOrdAbleRuseQty` | 주문가능재사용수량 | Y | String | 16 |  |
| `sFlctQty` | 변동수량 | Y | String | 16 |  |
| `sSecBalQtyD2` | 잔고수량(D2) | Y | String | 16 |  |
| `sSellAbleQty` | 매도주문가능수량 | Y | String | 16 |  |
| `sUnercSellOrdQty` | 미체결매도주문수량 | Y | String | 16 |  |
| `sAvrPchsPrc` | 평균매입가 | Y | String | 13 |  |
| `sPchsAmt` | 매입금액 | Y | String | 16 |  |
| `sDeposit` | 예수금 | Y | String | 16 |  |
| `sSubstAmt` | 대용금 | Y | String | 16 |  |
| `sCsgnMnyMgn` | 위탁현금증거금액 | Y | String | 16 |  |
| `sCsgnSubstMgn` | 위탁대용증거금액 | Y | String | 16 |  |
| `sOrdAbleMny` | 주문가능현금 | Y | String | 16 |  |
| `sOrdAbleSubstAmt` | 주문가능대용금액 | Y | String | 16 |  |
| `sRuseAbleAmt` | 재사용가능금액 | Y | String | 16 |  |
| `sMgntrnCode` | 신용거래코드 | Y | String | 3 |  |

### AS1 · 해외주식주문체결(미국)  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 8 |  |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `accno` | 계좌번호 | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `len` | 헤더길이 | Y | String | 6 |  |
| `gubun` | 헤더구분 | Y | String | 1 |  |
| `compress` | 압축구분 | Y | String | 1 |  |
| `encrypt` | 암호구분 | Y | String | 1 |  |
| `offset` | 공통시작지점 | Y | String | 3 |  |
| `trcode` | TRCODE | Y | String | 8 |  |
| `comid` | 이용사번호 | Y | String | 3 |  |
| `userid` | 사용자ID | Y | String | 16 |  |
| `media` | 접속매체 | Y | String | 2 |  |
| `ifid` | I/F일련번호 | Y | String | 3 |  |
| `seq` | 전문일련번호 | Y | String | 9 |  |
| `trid` | TR추적ID | Y | String | 16 |  |
| `pubip` | 공인IP | Y | String | 12 |  |
| `prvip` | 사설IP | Y | String | 12 |  |
| `pcbpno` | 처리지점번호 | Y | String | 3 |  |
| `bpno` | 지점번호 | Y | String | 3 |  |
| `termno` | 단말번호 | Y | String | 8 |  |
| `lang` | 언어구분 | Y | String | 1 |  |
| `proctm` | AP처리시간 | Y | String | 9 |  |
| `msgcode` | 메세지코드 | Y | String | 4 |  |
| `outgu` | 메세지출력구분 | Y | String | 1 |  |
| `compreq` | 압축요청구분 | Y | String | 1 |  |
| `funckey` | 기능키 | Y | String | 4 |  |
| `reqcnt` | 요청레코드개수 | Y | String | 4 |  |
| `filler` | 예비영역 | Y | String | 6 |  |
| `cont` | 연속구분 | Y | String | 1 |  |
| `contkey` | 연속키값 | Y | String | 18 |  |
| `varlen` | 가변시스템길이 | Y | String | 2 |  |
| `varhdlen` | 가변해더길이 | Y | String | 2 |  |
| `varmsglen` | 가변메시지길이 | Y | String | 2 |  |
| `trsrc` | 조회발원지 | Y | String | 1 |  |
| `eventid` | I/F이벤트ID | Y | String | 4 |  |
| `ifinfo` | I/F정보 | Y | String | 4 |  |
| `filler1` | 예비영역 | Y | String | 41 |  |
| `sOrdxctPtnCode` | 주문체결유형코드 | Y | String | 2 |  |
| `sOrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `sOrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `sMgmtBrnNo` | 관리지점번호 | Y | String | 3 |  |
| `sAcntNo` | 계좌번호 | Y | String | 20 |  |
| `sAcntNm` | 계좌명 | Y | String | 40 |  |
| `sIsuNo` | 종목번호 | Y | String | 12 |  |
| `sIsuNm` | 종목명 | Y | String | 40 |  |
| `sOrdNo` | 주문번호 | Y | String | 10 |  |
| `sOrgOrdNo` | 원주문번호 | Y | String | 10 |  |
| `sExecNO` | 체결번호 | Y | String | 10 |  |
| `sAbrdExecId` | 해외체결ID | Y | String | 18 |  |
| `sOrdQty` | 주문수량 | Y | String | 16 |  |
| `sOrdPrc` | 주문가 | Y | String | 13 |  |
| `sExecQty` | 체결수량 | Y | String | 16 |  |
| `sExecPrc` | 체결가 | Y | String | 13 |  |
| `sMdfyCnfQty` | 정정확인수량 | Y | String | 16 |  |
| `sMdfyCnfPrc` | 정정확인가 | Y | String | 16 |  |
| `sCancCnfQty` | 취소확인수량 | Y | String | 16 |  |
| `sRjtQty` | 거부수량 | Y | String | 16 |  |
| `sOrdTrxPtnCode` | 주문처리유형코드 | Y | String | 4 |  |
| `sMtiordSeqno` | 복수주문일련번호 | Y | String | 10 |  |
| `sOrdCndi` | 주문조건 | Y | String | 1 |  |
| `sOrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `sShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `sOpDrtnNo` | 운용지시번호 | Y | String | 12 |  |
| `sUnercQty` | 미체결수량(주문) | Y | String | 16 |  |
| `sOrgOrdUnercQty` | 원주문미체결수량 | Y | String | 16 |  |
| `sOrgOrdMdfyQty` | 원주문정정수량 | Y | String | 16 |  |
| `sOrgOrdCancQty` | 원주문취소수량 | Y | String | 16 |  |
| `sOrdAvrExecPrc` | 주문평균체결가 | Y | String | 13 |  |
| `sOrdAmt` | 주문금액 | Y | String | 16 |  |
| `sStdIsuNo` | 표준종목번호 | Y | String | 12 |  |
| `sBnsTp` | 매매구분 | Y | String | 1 |  |
| `sCommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `sOrdAcntNo` | 주문계좌번호 | Y | String | 20 |  |
| `sAgrgtBrnNo` | 집계지점번호 | Y | String | 3 |  |
| `sRegMktCode` | 등록시장코드 | Y | String | 2 |  |
| `sMnyMgnRat` | 현금증거금률 | Y | String | 7 |  |
| `sSubstMgnRat` | 대용증거금률 | Y | String | 9 |  |
| `sMnyExecAmt` | 현금체결금액 | Y | String | 16 |  |
| `sSubstExecAmt` | 대용체결금액 | Y | String | 16 |  |
| `sCmsnAmtExecAmt` | 수수료체결금액 | Y | String | 16 |  |
| `sPrdayRuseExecVal` | 전일재사용체결금액 | Y | String | 16 |  |
| `sCrdayRuseExecVal` | 금일재사용체결금액 | Y | String | 16 |  |
| `sSpotExecQty` | 실물체결수량 | Y | String | 16 |  |
| `sStslExecQty` | 공매도체결수량 | Y | String | 16 |  |
| `sStrtgCode` | 전략코드 | Y | String | 6 |  |
| `sGrpId` | 그룹ID | Y | String | 20 |  |
| `sOrdSeqno` | 주문회차 | Y | String | 10 |  |
| `sOrdUserId` | 주문자ID | Y | String | 16 |  |
| `sExecTime` | 체결시각 | Y | String | 9 |  |
| `sRcptExecTime` | 거래소수신체결시각 | Y | String | 9 |  |
| `sRjtRsn` | 거부사유 | Y | String | 8 |  |
| `sSecBalQty` | 잔고수량 | Y | String | 16 |  |
| `sSpotOrdAbleQty` | 실물주문가능수량 | Y | String | 16 |  |
| `sOrdAbleRuseQty` | 주문가능재사용수량 | Y | String | 16 |  |
| `sFlctQty` | 변동수량 | Y | String | 16 |  |
| `sSecBalQtyD2` | 잔고수량(D2) | Y | String | 16 |  |
| `sSellAbleQty` | 매도주문가능수량 | Y | String | 16 |  |
| `sUnercSellOrdQty` | 미체결매도주문수량 | Y | String | 16 |  |
| `sAvrPchsPrc` | 평균매입가 | Y | String | 13 |  |
| `sPchsAmt` | 매입금액 | Y | String | 16 |  |
| `sDeposit` | 예수금 | Y | String | 16 |  |
| `sSubstAmt` | 대용금 | Y | String | 16 |  |
| `sCsgnMnyMgn` | 위탁현금증거금액 | Y | String | 16 |  |
| `sCsgnSubstMgn` | 위탁대용증거금액 | Y | String | 16 |  |
| `sOrdAbleMny` | 주문가능현금 | Y | String | 16 |  |
| `sOrdAbleSubstAmt` | 주문가능대용금액 | Y | String | 16 |  |
| `sRuseAbleAmt` | 재사용가능금액 | Y | String | 16 |  |
| `sMgntrnCode` | 신용거래코드 | Y | String | 3 |  |

### AS2 · 해외주식주문정정(미국)  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `accno` | 계좌번호 | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `len` | 헤더길이 | Y | String | 6 |  |
| `gubun` | 헤더구분 | Y | String | 1 |  |
| `compress` | 압축구분 | Y | String | 1 |  |
| `encrypt` | 암호구분 | Y | String | 1 |  |
| `offset` | 공통시작지점 | Y | String | 3 |  |
| `trcode` | TRCODE | Y | String | 8 |  |
| `comid` | 이용사번호 | Y | String | 3 |  |
| `userid` | 사용자ID | Y | String | 16 |  |
| `media` | 접속매체 | Y | String | 2 |  |
| `ifid` | I/F일련번호 | Y | String | 3 |  |
| `seq` | 전문일련번호 | Y | String | 9 |  |
| `trid` | TR추적ID | Y | String | 16 |  |
| `pubip` | 공인IP | Y | String | 12 |  |
| `prvip` | 사설IP | Y | String | 12 |  |
| `pcbpno` | 처리지점번호 | Y | String | 3 |  |
| `bpno` | 지점번호 | Y | String | 3 |  |
| `termno` | 단말번호 | Y | String | 8 |  |
| `lang` | 언어구분 | Y | String | 1 |  |
| `proctm` | AP처리시간 | Y | String | 9 |  |
| `msgcode` | 메세지코드 | Y | String | 4 |  |
| `outgu` | 메세지출력구분 | Y | String | 1 |  |
| `compreq` | 압축요청구분 | Y | String | 1 |  |
| `funckey` | 기능키 | Y | String | 4 |  |
| `reqcnt` | 요청레코드개수 | Y | String | 4 |  |
| `filler` | 예비영역 | Y | String | 6 |  |
| `cont` | 연속구분 | Y | String | 1 |  |
| `contkey` | 연속키값 | Y | String | 18 |  |
| `varlen` | 가변시스템길이 | Y | String | 2 |  |
| `varhdlen` | 가변해더길이 | Y | String | 2 |  |
| `varmsglen` | 가변메시지길이 | Y | String | 2 |  |
| `trsrc` | 조회발원지 | Y | String | 1 |  |
| `eventid` | I/F이벤트ID | Y | String | 4 |  |
| `ifinfo` | I/F정보 | Y | String | 4 |  |
| `filler1` | 예비영역 | Y | String | 41 |  |
| `sOrdxctPtnCode` | 주문체결유형코드 | Y | String | 2 |  |
| `sOrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `sOrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `sMgmtBrnNo` | 관리지점번호 | Y | String | 3 |  |
| `sAcntNo` | 계좌번호 | Y | String | 20 |  |
| `sAcntNm` | 계좌명 | Y | String | 40 |  |
| `sIsuNo` | 종목번호 | Y | String | 12 |  |
| `sIsuNm` | 종목명 | Y | String | 40 |  |
| `sOrdNo` | 주문번호 | Y | String | 10 |  |
| `sOrgOrdNo` | 원주문번호 | Y | String | 10 |  |
| `sExecNO` | 체결번호 | Y | String | 10 |  |
| `sAbrdExecId` | 해외체결ID | Y | String | 18 |  |
| `sOrdQty` | 주문수량 | Y | String | 16 |  |
| `sOrdPrc` | 주문가 | Y | String | 13 |  |
| `sExecQty` | 체결수량 | Y | String | 16 |  |
| `sExecPrc` | 체결가 | Y | String | 13 |  |
| `sMdfyCnfQty` | 정정확인수량 | Y | String | 16 |  |
| `sMdfyCnfPrc` | 정정확인가 | Y | String | 16 |  |
| `sCancCnfQty` | 취소확인수량 | Y | String | 16 |  |
| `sRjtQty` | 거부수량 | Y | String | 16 |  |
| `sOrdTrxPtnCode` | 주문처리유형코드 | Y | String | 4 |  |
| `sMtiordSeqno` | 복수주문일련번호 | Y | String | 10 |  |
| `sOrdCndi` | 주문조건 | Y | String | 1 |  |
| `sOrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `sShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `sOpDrtnNo` | 운용지시번호 | Y | String | 12 |  |
| `sUnercQty` | 미체결수량(주문) | Y | String | 16 |  |
| `sOrgOrdUnercQty` | 원주문미체결수량 | Y | String | 16 |  |
| `sOrgOrdMdfyQty` | 원주문정정수량 | Y | String | 16 |  |
| `sOrgOrdCancQty` | 원주문취소수량 | Y | String | 16 |  |
| `sOrdAvrExecPrc` | 주문평균체결가 | Y | String | 13 |  |
| `sOrdAmt` | 주문금액 | Y | String | 16 |  |
| `sStdIsuNo` | 표준종목번호 | Y | String | 12 |  |
| `sBnsTp` | 매매구분 | Y | String | 1 |  |
| `sCommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `sOrdAcntNo` | 주문계좌번호 | Y | String | 20 |  |
| `sAgrgtBrnNo` | 집계지점번호 | Y | String | 3 |  |
| `sRegMktCode` | 등록시장코드 | Y | String | 2 |  |
| `sMnyMgnRat` | 현금증거금률 | Y | String | 7 |  |
| `sSubstMgnRat` | 대용증거금률 | Y | String | 9 |  |
| `sMnyExecAmt` | 현금체결금액 | Y | String | 16 |  |
| `sSubstExecAmt` | 대용체결금액 | Y | String | 16 |  |
| `sCmsnAmtExecAmt` | 수수료체결금액 | Y | String | 16 |  |
| `sPrdayRuseExecVal` | 전일재사용체결금액 | Y | String | 16 |  |
| `sCrdayRuseExecVal` | 금일재사용체결금액 | Y | String | 16 |  |
| `sSpotExecQty` | 실물체결수량 | Y | String | 16 |  |
| `sStslExecQty` | 공매도체결수량 | Y | String | 16 |  |
| `sStrtgCode` | 전략코드 | Y | String | 6 |  |
| `sGrpId` | 그룹ID | Y | String | 20 |  |
| `sOrdSeqno` | 주문회차 | Y | String | 10 |  |
| `sOrdUserId` | 주문자ID | Y | String | 16 |  |
| `sExecTime` | 체결시각 | Y | String | 9 |  |
| `sRcptExecTime` | 거래소수신체결시각 | Y | String | 9 |  |
| `sRjtRsn` | 거부사유 | Y | String | 8 |  |
| `sSecBalQty` | 잔고수량 | Y | String | 16 |  |
| `sSpotOrdAbleQty` | 실물주문가능수량 | Y | String | 16 |  |
| `sOrdAbleRuseQty` | 주문가능재사용수량 | Y | String | 16 |  |
| `sFlctQty` | 변동수량 | Y | String | 16 |  |
| `sSecBalQtyD2` | 잔고수량(D2) | Y | String | 16 |  |
| `sSellAbleQty` | 매도주문가능수량 | Y | String | 16 |  |
| `sUnercSellOrdQty` | 미체결매도주문수량 | Y | String | 16 |  |
| `sAvrPchsPrc` | 평균매입가 | Y | String | 13 |  |
| `sPchsAmt` | 매입금액 | Y | String | 16 |  |
| `sDeposit` | 예수금 | Y | String | 16 |  |
| `sSubstAmt` | 대용금 | Y | String | 16 |  |
| `sCsgnMnyMgn` | 위탁현금증거금액 | Y | String | 16 |  |
| `sCsgnSubstMgn` | 위탁대용증거금액 | Y | String | 16 |  |
| `sOrdAbleMny` | 주문가능현금 | Y | String | 16 |  |
| `sOrdAbleSubstAmt` | 주문가능대용금액 | Y | String | 16 |  |
| `sRuseAbleAmt` | 재사용가능금액 | Y | String | 16 |  |
| `sMgntrnCode` | 신용거래코드 | Y | String | 3 |  |

### AS3 · 해외주식주문취소(미국)  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 8 |  |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `accno` | 계좌번호 | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `len` | 헤더길이 | Y | String | 6 |  |
| `gubun` | 헤더구분 | Y | String | 1 |  |
| `compress` | 압축구분 | Y | String | 1 |  |
| `encrypt` | 암호구분 | Y | String | 1 |  |
| `offset` | 공통시작지점 | Y | String | 3 |  |
| `trcode` | TRCODE | Y | String | 8 |  |
| `comid` | 이용사번호 | Y | String | 3 |  |
| `userid` | 사용자ID | Y | String | 16 |  |
| `media` | 접속매체 | Y | String | 2 |  |
| `ifid` | I/F일련번호 | Y | String | 3 |  |
| `seq` | 전문일련번호 | Y | String | 9 |  |
| `trid` | TR추적ID | Y | String | 16 |  |
| `pubip` | 공인IP | Y | String | 12 |  |
| `prvip` | 사설IP | Y | String | 12 |  |
| `pcbpno` | 처리지점번호 | Y | String | 3 |  |
| `bpno` | 지점번호 | Y | String | 3 |  |
| `termno` | 단말번호 | Y | String | 8 |  |
| `lang` | 언어구분 | Y | String | 1 |  |
| `proctm` | AP처리시간 | Y | String | 9 |  |
| `msgcode` | 메세지코드 | Y | String | 4 |  |
| `outgu` | 메세지출력구분 | Y | String | 1 |  |
| `compreq` | 압축요청구분 | Y | String | 1 |  |
| `funckey` | 기능키 | Y | String | 4 |  |
| `reqcnt` | 요청레코드개수 | Y | String | 4 |  |
| `filler` | 예비영역 | Y | String | 6 |  |
| `cont` | 연속구분 | Y | String | 1 |  |
| `contkey` | 연속키값 | Y | String | 18 |  |
| `varlen` | 가변시스템길이 | Y | String | 2 |  |
| `varhdlen` | 가변해더길이 | Y | String | 2 |  |
| `varmsglen` | 가변메시지길이 | Y | String | 2 |  |
| `trsrc` | 조회발원지 | Y | String | 1 |  |
| `eventid` | I/F이벤트ID | Y | String | 4 |  |
| `ifinfo` | I/F정보 | Y | String | 4 |  |
| `filler1` | 예비영역 | Y | String | 41 |  |
| `sOrdxctPtnCode` | 주문체결유형코드 | Y | String | 2 |  |
| `sOrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `sOrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `sMgmtBrnNo` | 관리지점번호 | Y | String | 3 |  |
| `sAcntNo` | 계좌번호 | Y | String | 20 |  |
| `sAcntNm` | 계좌명 | Y | String | 40 |  |
| `sIsuNo` | 종목번호 | Y | String | 12 |  |
| `sIsuNm` | 종목명 | Y | String | 40 |  |
| `sOrdNo` | 주문번호 | Y | String | 10 |  |
| `sOrgOrdNo` | 원주문번호 | Y | String | 10 |  |
| `sExecNO` | 체결번호 | Y | String | 10 |  |
| `sAbrdExecId` | 해외체결ID | Y | String | 18 |  |
| `sOrdQty` | 주문수량 | Y | String | 16 |  |
| `sOrdPrc` | 주문가 | Y | String | 13 |  |
| `sExecQty` | 체결수량 | Y | String | 16 |  |
| `sExecPrc` | 체결가 | Y | String | 13 |  |
| `sMdfyCnfQty` | 정정확인수량 | Y | String | 16 |  |
| `sMdfyCnfPrc` | 정정확인가 | Y | String | 16 |  |
| `sCancCnfQty` | 취소확인수량 | Y | String | 16 |  |
| `sRjtQty` | 거부수량 | Y | String | 16 |  |
| `sOrdTrxPtnCode` | 주문처리유형코드 | Y | String | 4 |  |
| `sMtiordSeqno` | 복수주문일련번호 | Y | String | 10 |  |
| `sOrdCndi` | 주문조건 | Y | String | 1 |  |
| `sOrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `sShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `sOpDrtnNo` | 운용지시번호 | Y | String | 12 |  |
| `sUnercQty` | 미체결수량(주문) | Y | String | 16 |  |
| `sOrgOrdUnercQty` | 원주문미체결수량 | Y | String | 16 |  |
| `sOrgOrdMdfyQty` | 원주문정정수량 | Y | String | 16 |  |
| `sOrgOrdCancQty` | 원주문취소수량 | Y | String | 16 |  |
| `sOrdAvrExecPrc` | 주문평균체결가 | Y | String | 13 |  |
| `sOrdAmt` | 주문금액 | Y | String | 16 |  |
| `sStdIsuNo` | 표준종목번호 | Y | String | 12 |  |
| `sBnsTp` | 매매구분 | Y | String | 1 |  |
| `sCommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `sOrdAcntNo` | 주문계좌번호 | Y | String | 20 |  |
| `sAgrgtBrnNo` | 집계지점번호 | Y | String | 3 |  |
| `sRegMktCode` | 등록시장코드 | Y | String | 2 |  |
| `sMnyMgnRat` | 현금증거금률 | Y | String | 7 |  |
| `sSubstMgnRat` | 대용증거금률 | Y | String | 9 |  |
| `sMnyExecAmt` | 현금체결금액 | Y | String | 16 |  |
| `sSubstExecAmt` | 대용체결금액 | Y | String | 16 |  |
| `sCmsnAmtExecAmt` | 수수료체결금액 | Y | String | 16 |  |
| `sPrdayRuseExecVal` | 전일재사용체결금액 | Y | String | 16 |  |
| `sCrdayRuseExecVal` | 금일재사용체결금액 | Y | String | 16 |  |
| `sSpotExecQty` | 실물체결수량 | Y | String | 16 |  |
| `sStslExecQty` | 공매도체결수량 | Y | String | 16 |  |
| `sStrtgCode` | 전략코드 | Y | String | 6 |  |
| `sGrpId` | 그룹ID | Y | String | 20 |  |
| `sOrdSeqno` | 주문회차 | Y | String | 10 |  |
| `sOrdUserId` | 주문자ID | Y | String | 16 |  |
| `sExecTime` | 체결시각 | Y | String | 9 |  |
| `sRcptExecTime` | 거래소수신체결시각 | Y | String | 9 |  |
| `sRjtRsn` | 거부사유 | Y | String | 8 |  |
| `sSecBalQty` | 잔고수량 | Y | String | 16 |  |
| `sSpotOrdAbleQty` | 실물주문가능수량 | Y | String | 16 |  |
| `sOrdAbleRuseQty` | 주문가능재사용수량 | Y | String | 16 |  |
| `sFlctQty` | 변동수량 | Y | String | 16 |  |
| `sSecBalQtyD2` | 잔고수량(D2) | Y | String | 16 |  |
| `sSellAbleQty` | 매도주문가능수량 | Y | String | 16 |  |
| `sUnercSellOrdQty` | 미체결매도주문수량 | Y | String | 16 |  |
| `sAvrPchsPrc` | 평균매입가 | Y | String | 13 |  |
| `sPchsAmt` | 매입금액 | Y | String | 16 |  |
| `sDeposit` | 예수금 | Y | String | 16 |  |
| `sSubstAmt` | 대용금 | Y | String | 16 |  |
| `sCsgnMnyMgn` | 위탁현금증거금액 | Y | String | 16 |  |
| `sCsgnSubstMgn` | 위탁대용증거금액 | Y | String | 16 |  |
| `sOrdAbleMny` | 주문가능현금 | Y | String | 16 |  |
| `sOrdAbleSubstAmt` | 주문가능대용금액 | Y | String | 16 |  |
| `sRuseAbleAmt` | 재사용가능금액 | Y | String | 16 |  |
| `sMgntrnCode` | 신용거래코드 | Y | String | 3 |  |

### AS4 · 해외주식주문거부(미국)  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_key` | 단축코드 | N | String | 8 |  |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `accno` | 계좌번호 | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `len` | 헤더길이 | Y | String | 6 |  |
| `gubun` | 헤더구분 | Y | String | 1 |  |
| `compress` | 압축구분 | Y | String | 1 |  |
| `encrypt` | 암호구분 | Y | String | 1 |  |
| `offset` | 공통시작지점 | Y | String | 3 |  |
| `trcode` | TRCODE | Y | String | 8 |  |
| `comid` | 이용사번호 | Y | String | 3 |  |
| `userid` | 사용자ID | Y | String | 16 |  |
| `media` | 접속매체 | Y | String | 2 |  |
| `ifid` | I/F일련번호 | Y | String | 3 |  |
| `seq` | 전문일련번호 | Y | String | 9 |  |
| `trid` | TR추적ID | Y | String | 16 |  |
| `pubip` | 공인IP | Y | String | 12 |  |
| `prvip` | 사설IP | Y | String | 12 |  |
| `pcbpno` | 처리지점번호 | Y | String | 3 |  |
| `bpno` | 지점번호 | Y | String | 3 |  |
| `termno` | 단말번호 | Y | String | 8 |  |
| `lang` | 언어구분 | Y | String | 1 |  |
| `proctm` | AP처리시간 | Y | String | 9 |  |
| `msgcode` | 메세지코드 | Y | String | 4 |  |
| `outgu` | 메세지출력구분 | Y | String | 1 |  |
| `compreq` | 압축요청구분 | Y | String | 1 |  |
| `funckey` | 기능키 | Y | String | 4 |  |
| `reqcnt` | 요청레코드개수 | Y | String | 4 |  |
| `filler` | 예비영역 | Y | String | 6 |  |
| `cont` | 연속구분 | Y | String | 1 |  |
| `contkey` | 연속키값 | Y | String | 18 |  |
| `varlen` | 가변시스템길이 | Y | String | 2 |  |
| `varhdlen` | 가변해더길이 | Y | String | 2 |  |
| `varmsglen` | 가변메시지길이 | Y | String | 2 |  |
| `trsrc` | 조회발원지 | Y | String | 1 |  |
| `eventid` | I/F이벤트ID | Y | String | 4 |  |
| `ifinfo` | I/F정보 | Y | String | 4 |  |
| `filler1` | 예비영역 | Y | String | 41 |  |
| `sOrdxctPtnCode` | 주문체결유형코드 | Y | String | 2 |  |
| `sOrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `sOrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `sMgmtBrnNo` | 관리지점번호 | Y | String | 3 |  |
| `sAcntNo` | 계좌번호 | Y | String | 20 |  |
| `sAcntNm` | 계좌명 | Y | String | 40 |  |
| `sIsuNo` | 종목번호 | Y | String | 12 |  |
| `sIsuNm` | 종목명 | Y | String | 40 |  |
| `sOrdNo` | 주문번호 | Y | String | 10 |  |
| `sOrgOrdNo` | 원주문번호 | Y | String | 10 |  |
| `sExecNO` | 체결번호 | Y | String | 10 |  |
| `sAbrdExecId` | 해외체결ID | Y | String | 18 |  |
| `sOrdQty` | 주문수량 | Y | String | 16 |  |
| `sOrdPrc` | 주문가 | Y | String | 13 |  |
| `sExecQty` | 체결수량 | Y | String | 16 |  |
| `sExecPrc` | 체결가 | Y | String | 13 |  |
| `sMdfyCnfQty` | 정정확인수량 | Y | String | 16 |  |
| `sMdfyCnfPrc` | 정정확인가 | Y | String | 16 |  |
| `sCancCnfQty` | 취소확인수량 | Y | String | 16 |  |
| `sRjtQty` | 거부수량 | Y | String | 16 |  |
| `sOrdTrxPtnCode` | 주문처리유형코드 | Y | String | 4 |  |
| `sMtiordSeqno` | 복수주문일련번호 | Y | String | 10 |  |
| `sOrdCndi` | 주문조건 | Y | String | 1 |  |
| `sOrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `sShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `sOpDrtnNo` | 운용지시번호 | Y | String | 12 |  |
| `sUnercQty` | 미체결수량(주문) | Y | String | 16 |  |
| `sOrgOrdUnercQty` | 원주문미체결수량 | Y | String | 16 |  |
| `sOrgOrdMdfyQty` | 원주문정정수량 | Y | String | 16 |  |
| `sOrgOrdCancQty` | 원주문취소수량 | Y | String | 16 |  |
| `sOrdAvrExecPrc` | 주문평균체결가 | Y | String | 13 |  |
| `sOrdAmt` | 주문금액 | Y | String | 16 |  |
| `sStdIsuNo` | 표준종목번호 | Y | String | 12 |  |
| `sBnsTp` | 매매구분 | Y | String | 1 |  |
| `sCommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `sOrdAcntNo` | 주문계좌번호 | Y | String | 20 |  |
| `sAgrgtBrnNo` | 집계지점번호 | Y | String | 3 |  |
| `sRegMktCode` | 등록시장코드 | Y | String | 2 |  |
| `sMnyMgnRat` | 현금증거금률 | Y | String | 7 |  |
| `sSubstMgnRat` | 대용증거금률 | Y | String | 9 |  |
| `sMnyExecAmt` | 현금체결금액 | Y | String | 16 |  |
| `sSubstExecAmt` | 대용체결금액 | Y | String | 16 |  |
| `sCmsnAmtExecAmt` | 수수료체결금액 | Y | String | 16 |  |
| `sPrdayRuseExecVal` | 전일재사용체결금액 | Y | String | 16 |  |
| `sCrdayRuseExecVal` | 금일재사용체결금액 | Y | String | 16 |  |
| `sSpotExecQty` | 실물체결수량 | Y | String | 16 |  |
| `sStslExecQty` | 공매도체결수량 | Y | String | 16 |  |
| `sStrtgCode` | 전략코드 | Y | String | 6 |  |
| `sGrpId` | 그룹ID | Y | String | 20 |  |
| `sOrdSeqno` | 주문회차 | Y | String | 10 |  |
| `sOrdUserId` | 주문자ID | Y | String | 16 |  |
| `sExecTime` | 체결시각 | Y | String | 9 |  |
| `sRcptExecTime` | 거래소수신체결시각 | Y | String | 9 |  |
| `sRjtRsn` | 거부사유 | Y | String | 8 |  |
| `sSecBalQty` | 잔고수량 | Y | String | 16 |  |
| `sSpotOrdAbleQty` | 실물주문가능수량 | Y | String | 16 |  |
| `sOrdAbleRuseQty` | 주문가능재사용수량 | Y | String | 16 |  |
| `sFlctQty` | 변동수량 | Y | String | 16 |  |
| `sSecBalQtyD2` | 잔고수량(D2) | Y | String | 16 |  |
| `sSellAbleQty` | 매도주문가능수량 | Y | String | 16 |  |
| `sUnercSellOrdQty` | 미체결매도주문수량 | Y | String | 16 |  |
| `sAvrPchsPrc` | 평균매입가 | Y | String | 13 |  |
| `sPchsAmt` | 매입금액 | Y | String | 16 |  |
| `sDeposit` | 예수금 | Y | String | 16 |  |
| `sSubstAmt` | 대용금 | Y | String | 16 |  |
| `sCsgnMnyMgn` | 위탁현금증거금액 | Y | String | 16 |  |

### GSH · 해외주식 호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 18 | Key 종목코드 + 남은 자릿수만큼 공백 / ex) '82TSLA ' / '82TSLA' + 공백 12자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `loctime` | 현지호가시간 | Y | String | 6 |  |
| `kortime` | 한국호가시간 | Y | String | 6 |  |
| `offerho1` | 매도호가1 | Y | String | 15.6 |  |
| `bidho1` | 매수호가1 | Y | String | 15.6 |  |
| `offerrem1` | 매도호가잔량1 | Y | String | 10 |  |
| `bidrem1` | 매수호가잔량1 | Y | String | 10 |  |
| `offerno1` | 매도호가건수1 | Y | String | 10 |  |
| `bidno1` | 매수호가건수1 | Y | String | 10 |  |
| `offerho2` | 매도호가2 | Y | String | 15.6 |  |
| `bidho2` | 매수호가2 | Y | String | 15.6 |  |
| `offerrem2` | 매도호가잔량2 | Y | String | 10 |  |
| `bidrem2` | 매수호가잔량2 | Y | String | 10 |  |
| `offerno2` | 매도호가건수2 | Y | String | 10 |  |
| `bidno2` | 매수호가건수2 | Y | String | 10 |  |
| `offerho3` | 매도호가3 | Y | String | 15.6 |  |
| `bidho3` | 매수호가3 | Y | String | 15.6 |  |
| `offerrem3` | 매도호가잔량3 | Y | String | 10 |  |
| `bidrem3` | 매수호가잔량3 | Y | String | 10 |  |
| `offerno3` | 매도호가건수3 | Y | String | 10 |  |
| `bidno3` | 매수호가건수3 | Y | String | 10 |  |
| `offerho4` | 매도호가4 | Y | String | 15.6 |  |
| `bidho4` | 매수호가4 | Y | String | 15.6 |  |
| `offerrem4` | 매도호가잔량4 | Y | String | 10 |  |
| `bidrem4` | 매수호가잔량4 | Y | String | 10 |  |
| `offerno4` | 매도호가건수4 | Y | String | 10 |  |
| `bidno4` | 매수호가건수4 | Y | String | 10 |  |
| `offerho5` | 매도호가5 | Y | String | 15.6 |  |
| `bidho5` | 매수호가5 | Y | String | 15.6 |  |
| `offerrem5` | 매도호가잔량5 | Y | String | 10 |  |
| `bidrem5` | 매수호가잔량5 | Y | String | 10 |  |
| `offerno5` | 매도호가건수5 | Y | String | 10 |  |
| `bidno5` | 매수호가건수5 | Y | String | 10 |  |
| `offerho6` | 매도호가6 | Y | String | 15.6 |  |
| `bidho6` | 매수호가6 | Y | String | 15.6 |  |
| `offerrem6` | 매도호가잔량6 | Y | String | 10 |  |
| `bidrem6` | 매수호가잔량6 | Y | String | 10 |  |
| `offerno6` | 매도호가건수6 | Y | String | 10 |  |
| `bidno6` | 매수호가건수6 | Y | String | 10 |  |
| `offerho7` | 매도호가7 | Y | String | 15.6 |  |
| `bidho7` | 매수호가7 | Y | String | 15.6 |  |
| `offerrem7` | 매도호가잔량7 | Y | String | 10 |  |
| `bidrem7` | 매수호가잔량7 | Y | String | 10 |  |
| `offerno7` | 매도호가건수7 | Y | String | 10 |  |
| `bidno7` | 매수호가건수7 | Y | String | 10 |  |
| `offerho8` | 매도호가8 | Y | String | 15.6 |  |
| `bidho8` | 매수호가8 | Y | String | 15.6 |  |
| `offerrem8` | 매도호가잔량8 | Y | String | 10 |  |
| `bidrem8` | 매수호가잔량8 | Y | String | 10 |  |
| `offerno8` | 매도호가건수8 | Y | String | 10 |  |
| `bidno8` | 매수호가건수8 | Y | String | 10 |  |
| `offerho9` | 매도호가9 | Y | String | 15.6 |  |
| `bidho9` | 매수호가9 | Y | String | 15.6 |  |
| `offerrem9` | 매도호가잔량9 | Y | String | 10 |  |
| `bidrem9` | 매수호가잔량9 | Y | String | 10 |  |
| `offerno9` | 매도호가건수9 | Y | String | 10 |  |
| `bidno9` | 매수호가건수9 | Y | String | 10 |  |
| `offerho10` | 매도호가10 | Y | String | 15.6 |  |
| `bidho10` | 매수호가10 | Y | String | 15.6 |  |
| `offerrem10` | 매도호가잔량10 | Y | String | 10 |  |
| `bidrem10` | 매수호가잔량10 | Y | String | 10 |  |
| `offerno10` | 매도호가건수10 | Y | String | 10 |  |
| `bidno10` | 매수호가건수10 | Y | String | 10 |  |
| `totoffercnt` | 매도호가총건수 | Y | String | 10 |  |
| `totbidcnt` | 매수호가총건수 | Y | String | 10 |  |
| `totofferrem` | 매도호가총수량 | Y | String | 10 |  |
| `totbidrem` | 매수호가총수량 | Y | String | 10 |  |

### GSC · 해외주식 체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 18 | Key 종목코드 + 18자리에서 남은 자릿수만큼 공백 / ex) '82TSLA ' / '82TSLA' + 공백 12자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `ovsdate` | 체결일자(현지) | Y | String | 8 |  |
| `kordate` | 체결일자(한국) | Y | String | 8 |  |
| `trdtm` | 체결시간(현지) | Y | String | 6 |  |
| `kortm` | 체결시간(한국) | Y | String | 6 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `price` | 체결가격 | Y | String | 15.6 |  |
| `diff` | 전일대비 | Y | String | 15.6 |  |
| `rate` | 등락율 | Y | String | 6.2 |  |
| `open` | 시가 | Y | String | 15.6 |  |
| `high` | 고가 | Y | String | 15.6 |  |
| `low` | 저가 | Y | String | 15.6 |  |
| `trdq` | 건별체결수량 | Y | String | 10 |  |
| `totq` | 누적체결수량 | Y | String | 15 |  |
| `cgubun` | 체결구분 | Y | String | 1 |  |
| `lSeq` | 초당시퀀스 | Y | String | 3 |  |
| `amount` | 누적거래대금 | Y | String | 16 |  |
| `high52p` | 52주고가 | Y | String | 15.6 |  |
| `low52p` | 52주저가 | Y | String | 15.6 |  |


## [주식] 기타 — `/stock/etc` (10 TR)

### CLNAQ00100 · 예탁담보융자가능종목현황조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CLNAQ00100InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `QryTp` | 조회구분 | Y | String | 1 | 0@전체, 1@가능, 2@불가능 |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `SecTpCode` | 유가증권구분 | Y | String | 1 | 0@전체, 3@거래소, 4@코스닥, 1@주식(거래소+코스닥) |
| `LoanIntrstGrdCode` | 대출이자등급코드 | Y | String | 2 | 00 |
| `LoanTp` | 대출구분 | Y | String | 1 | 1@예탁증권담보융자, 3@융자, 4@유통대주, 5@자기대주 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CLNAQ00100OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `QryTp` | 조회구분 | Y | String | 1 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `SecTpCode` | 유가증권구분 | Y | String | 1 |  |
| `LoanIntrstGrdCode` | 대출이자등급코드 | Y | String | 2 |  |
| `LoanTp` | 대출구분 | Y | String | 1 |  |

**CLNAQ00100OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `Parprc` | 액면가 | Y | Number | 13.2 |  |
| `PrdayCprc` | 전일종가 | Y | Number | 13.2 |  |
| `RatVal` | 비율값 | Y | Number | 19.8 |  |
| `SubstPrc` | 대용가 | Y | Number | 13.2 |  |
| `RegTpNm` | 등록구분 | Y | String | 20 |  |
| `SpotMgnLevyClssNm` | 현물증거금징수분류명 | Y | String | 40 |  |
| `FnoTrdStopRsnCnts` | 거래정지사유 | Y | String | 40 |  |
| `DgrsPtnNm` | 요주의유형명 | Y | String | 40 |  |
| `AcdPtnNm` | 사고유형 | Y | String | 40 |  |
| `MktTpNm` | 시장구분 | Y | String | 20 |  |
| `LmtVal` | 한도값 | Y | Number | 18 |  |
| `AcntLmtVal` | 계좌한도값 | Y | Number | 18 |  |
| `LoanGrdCode` | 대출등급코드 | Y | String | 2 |  |
| `LoanAmt` | 대출금액 | Y | Number | 16 |  |
| `LoanAbleRat` | 대출가능율 | Y | Number | 26.9 |  |
| `LoanIntrat1` | 대출이율1 | Y | Number | 14.4 |  |
| `RegPsnId` | 등록자ID | Y | String | 16 |  |
| `Rat01` | 비율값 | Y | Number | 19.8 |  |
| `Rat02` | 비율값 | Y | Number | 19.8 |  |

**CLNAQ00100OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `LrgMnyoutSumAmt` | 대출금합계금액 | Y | Number | 16 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1403 · 신규상장종목조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1403InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 0: 전체, 1:코스피, 2:코스닥 |
| `styymm` | 시작상장월 | Y | String | 6 | YYYYMM |
| `enyymm` | 종료상장월 | Y | String | 6 | YYYYMM |
| `idx` | IDX | Y | Number | 4 | 연속조회시 OutBlock의 동일필드 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1403OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1403OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `kmprice` | 공모가 | Y | Number | 8 |  |
| `date` | 등록일 | Y | String | 8 |  |
| `recprice` | 등록일기준가 | Y | Number | 8 |  |
| `kmdiff` | 기준가등락율 | Y | Number | 6.2 |  |
| `close` | 등록일종가 | Y | Number | 8 |  |
| `recdiff` | 등록일등락율 | Y | Number | 6.2 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1411 · 증거금율별종목조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1411InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 시장구분 | Y | String | 1 | 0:전체 1:코스피 2:코스닥 |
| `jongchk` | 위탁신용구분 | Y | String | 1 | 1:위탁 2:신용 |
| `jkrate` | 증거금율구분 | Y | String | 1 | 2:20% 3:30% 5:40% 1:100% |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1411OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `jkrate` | 위탁증거금율 | Y | Number | 3 |  |
| `sjkrate` | 신용증거금율 | Y | Number | 3 |  |
| `idx` | IDX | Y | Number | 4 |  |

**t1411OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `jkrate` | 위탁증거금율 | Y | Number | 3 |  |
| `sjkrate` | 신용증거금율 | Y | Number | 3 |  |
| `subprice` | 대용가 | Y | Number | 8 |  |
| `recprice` | 전일종가 | Y | Number | 8 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1638 · 종목별잔량/사전공시  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1638InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun1` | 구분 | Y | String | 1 | 1 : 코스피 / 2 : 코스닥 |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `gubun2` | 정렬 | Y | String | 1 | 1 : 시가총액비중 / 2 : 순매수잔량상위 / 3 : 순매수잔량하위 / 4 : 매수잔량 / 5 : 매수공시수량 / 6 : 매도잔량 / 7 : 매도공시수량 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1638OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `rank` | 순위 | Y | Number | 4 |  |
| `hname` | 한글명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `sigatotrt` | 시총비중 | Y | Number | 6.2 |  |
| `obuyvol` | 순매수잔량 | Y | Number | 12 |  |
| `buyrem` | 매수잔량 | Y | Number | 12 |  |
| `psgvolume` | 매수공시수량 | Y | Number | 12 |  |
| `sellrem` | 매도잔량 | Y | Number | 12 |  |
| `pdgvolume` | 매도공시수량 | Y | Number | 12 |  |
| `sigatot` | 시가총액 | Y | Number | 20 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1921 · 신용거래동향  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1921InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `gubun` | 융자대주구분 | Y | String | 1 | 1:융자 2:대주 |
| `date` | 날짜 | Y | String | 8 | 다음 조회시 사용 OutBlock의 date 필드를 입력함. |
| `idx` | IDX | Y | Number | 4 | 사용안함 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1921OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cnt` | CNT | Y | Number | 4 |  |
| `date` | 날짜 | Y | String | 8 |  |
| `idx` | IDX | Y | Number | 4 |  |

**t1921OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `mmdate` | 날짜 | Y | String | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `jchange` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `nvolume` | 신규 | Y | Number | 8 |  |
| `svolume` | 상환 | Y | Number | 8 |  |
| `jvolume` | 잔고 | Y | Number | 8 |  |
| `price` | 금액 | Y | Number | 8 |  |
| `change` | 대비 | Y | Number | 8 |  |
| `gyrate` | 공여율 | Y | Number | 6.2 |  |
| `jkrate` | 잔고율 | Y | Number | 6.2 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1926 · 종목별신용정보  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1926InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1926OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `ynvolume` | 융자신규수량 | Y | Number | 8 |  |
| `ysvolume` | 융자상환수량 | Y | Number | 8 |  |
| `yjvolume` | 융자잔고수량 | Y | Number | 8 |  |
| `yvchange` | 융자수량대비 | Y | Number | 8 |  |
| `ygrate` | 융자공여율 | Y | Number | 9.2 |  |
| `yjrate` | 융자잔고율 | Y | Number | 9.2 |  |
| `ynprice` | 융자신규금액 | Y | Number | 8 |  |
| `ysprice` | 융자상환금액 | Y | Number | 8 |  |
| `yjprice` | 융자잔고금액 | Y | Number | 8 |  |
| `yachange` | 융자금액대비 | Y | Number | 8 |  |
| `dnvolume` | 대주신규수량 | Y | Number | 8 |  |
| `dsvolume` | 대주상환수량 | Y | Number | 8 |  |
| `djvolume` | 대주잔고수량 | Y | Number | 8 |  |
| `dvchange` | 대주수량대비 | Y | Number | 8 |  |
| `dgrate` | 대주공여율 | Y | Number | 9.2 |  |
| `djrate` | 대주잔고율 | Y | Number | 9.2 |  |
| `dnprice` | 대주신규금액 | Y | Number | 8 |  |
| `dsprice` | 대주상환금액 | Y | Number | 8 |  |
| `djprice` | 대주잔고금액 | Y | Number | 8 |  |
| `dachange` | 대주금액대비 | Y | Number | 8 |  |
| `mmdate` | 결제일 | Y | String | 8 |  |
| `close` | 결제일종가 | Y | Number | 8 |  |
| `volume` | 결제일거래량 | Y | Number | 10 |  |
| `value` | 결제일거래대금 | Y | Number | 12 |  |
| `pr5days` | 주가5일증가율 | Y | Number | 9.2 |  |
| `pr20days` | 주가20일증가율 | Y | Number | 9.2 |  |
| `yj5days` | 융자5일증가율 | Y | Number | 9.2 |  |
| `yj20days` | 융자20일증가율 | Y | Number | 9.2 |  |
| `dj5days` | 대주5일증가율 | Y | Number | 9.2 |  |
| `dj20days` | 대주20일증가율 | Y | Number | 9.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1927 · 공매도일별추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1927InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `date` | 일자 | Y | String | 8 | 다음 조회시 사용. OutBlock의 date 필드 값을 입력함. |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `edate` | 종료일자 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1927OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자CTS | Y | String | 8 |  |

**t1927OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 일자 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `gm_vo` | 공매도수량 | Y | Number | 12 |  |
| `gm_va` | 공매도대금 | Y | Number | 12 |  |
| `gm_per` | 공매도거래비중 | Y | Number | 6.2 |  |
| `gm_avg` | 평균공매도단가 | Y | Number | 12 |  |
| `gm_vo_sum` | 누적공매도수량 | Y | Number | 12 |  |
| `gm_vo1` | 업틱룰적용공매도수량 | Y | Number | 12 |  |
| `gm_va1` | 업틱룰적용공매도대금 | Y | Number | 12 |  |
| `gm_vo2` | 업틱룰예외공매도수량 | Y | Number | 12 |  |
| `gm_va2` | 업틱룰예외공매도대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1941 · 종목별대차거래일간추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1941InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `edate` | 종료일자 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1941OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자 | Y | String | 8 |  |
| `price` | 종가 | Y | Number | 8 |  |
| `sign` | 대비구분 | Y | String | 1 |  |
| `change` | 대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `upvolume` | 당일체결 | Y | Number | 12 |  |
| `dnvolume` | 당일상환 | Y | Number | 12 |  |
| `tovolume` | 당일잔고 | Y | Number | 12 |  |
| `tovalue` | 잔고금액 | Y | Number | 12 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `tovoldif` | 대차증감 | Y | Number | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8430 · 주식종목조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8430InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분(0:전체1:코스피2:코스닥) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8430OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `etfgubun` | ETF구분(1:ETF) | Y | String | 1 |  |
| `uplmtprice` | 상한가 | Y | Number | 8 |  |
| `dnlmtprice` | 하한가 | Y | Number | 8 |  |
| `jnilclose` | 전일가 | Y | Number | 8 |  |
| `memedan` | 주문수량단위 | Y | String | 5 |  |
| `recprice` | 기준가 | Y | Number | 8 |  |
| `gubun` | 구분(1:코스피2:코스닥) | Y | String | 1 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8436 · 주식종목조회 API용  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8436InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분(0:전체1:코스피2:코스닥) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8436OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 20 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `etfgubun` | ETF구분(1:ETF2:ETN) | Y | String | 1 |  |
| `uplmtprice` | 상한가 | Y | Number | 8 |  |
| `dnlmtprice` | 하한가 | Y | Number | 8 |  |
| `jnilclose` | 전일가 | Y | Number | 8 |  |
| `memedan` | 주문수량단위 | Y | String | 5 |  |
| `recprice` | 기준가 | Y | Number | 8 |  |
| `gubun` | 구분(1:코스피2:코스닥) | Y | String | 1 |  |
| `bu12gubun` | 증권그룹 | Y | String | 2 |  |
| `spac_gubun` | 기업인수목적회사여부(Y/N) | Y | String | 1 |  |
| `filler` | filler(미사용) | Y | String | 32 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] 계좌 — `/stock/accno` (12 TR)

### CDPCQ04700 · 계좌 거래내역  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CDPCQ04700InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `QryTp` | 조회구분 | Y | String | 1 | 0@전체, 1@입출금, 2@입출고, 3@매매, 4@환전, 9@기타 |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `SrtNo` | 시작번호 | Y | Number | 10 |  |
| `PdptnCode` | 상품유형코드 | Y | String | 2 | 01 |
| `IsuLgclssCode` | 종목대분류코드 | Y | String | 2 | 00@전체, 01@주식, 02@채권, 04@펀드, 03@선물, 05@해외주식, 06@해외파생 |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CDPCQ04700OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `QryTp` | 조회구분 | Y | String | 1 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `SrtNo` | 시작번호 | Y | Number | 10 |  |
| `PdptnCode` | 상품유형코드 | Y | String | 2 |  |
| `IsuLgclssCode` | 종목대분류코드 | Y | String | 2 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |

**CDPCQ04700OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |

**CDPCQ04700OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `TrdDt` | 거래일자 | Y | String | 8 |  |
| `TrdNo` | 거래번호 | Y | Number | 10 |  |
| `TpCodeNm` | 구분코드명 | Y | String | 50 |  |
| `SmryNo` | 적요번호 | Y | String | 4 |  |
| `SmryNm` | 적요명 | Y | String | 40 |  |
| `CancTpNm` | 취소구분 | Y | String | 20 |  |
| `TrdQty` | 거래수량 | Y | Number | 16 |  |
| `Trtax` | 거래세 | Y | Number | 16 |  |
| `FcurrAdjstAmt` | 외화정산금액 | Y | Number | 25.4 |  |
| `AdjstAmt` | 정산금액 | Y | Number | 16 |  |
| `OvdSum` | 연체합 | Y | Number | 16 |  |
| `DpsBfbalAmt` | 예수금전잔금액 | Y | Number | 16 |  |
| `SellPldgRfundAmt` | 매도담보상환금 | Y | Number | 16 |  |
| `DpspdgLoanBfbalAmt` | 예탁담보대출전잔금액 | Y | Number | 16 |  |
| `TrdmdaNm` | 거래매체명 | Y | String | 40 |  |
| `OrgTrdNo` | 원거래번호 | Y | Number | 10 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `TrdUprc` | 거래단가 | Y | Number | 13.2 |  |
| `CmsnAmt` | 수수료 | Y | Number | 16 |  |
| `FcurrCmsnAmt` | 외화수수료금액 | Y | Number | 15.2 |  |
| `RfundDiffAmt` | 상환차이금액 | Y | Number | 16 |  |
| `RepayAmtSum` | 변제금합계 | Y | Number | 16 |  |
| `SecCrbalQty` | 유가증권금잔수량 | Y | Number | 16 |  |
| `CslLoanRfundIntrstAmt` | 매도대금담보대출상환이자금액 | Y | Number | 16 |  |
| `DpspdgLoanCrbalAmt` | 예탁담보대출금잔금액 | Y | Number | 16 |  |
| `TrxTime` | 처리시각 | Y | String | 9 |  |
| `Inouno` | 출납번호 | Y | Number | 10 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `TrdAmt` | 거래금액 | Y | Number | 16 |  |
| `ChckAmt` | 수표금액 | Y | Number | 16 |  |
| `TaxSumAmt` | 세금합계금액 | Y | Number | 16 |  |
| `FcurrTaxSumAmt` | 외화세금합계금액 | Y | Number | 26.6 |  |
| `IntrstUtlfee` | 이자이용료 | Y | Number | 16 |  |
| `MnyDvdAmt` | 배당금액 | Y | Number | 16 |  |
| `RcvblOcrAmt` | 미수발생금액 | Y | Number | 16 |  |
| `TrxBrnNo` | 처리지점번호 | Y | String | 3 |  |
| `TrxBrnNm` | 처리지점명 | Y | String | 40 |  |
| `DpspdgLoanAmt` | 예탁담보대출금액 | Y | Number | 16 |  |
| `DpspdgLoanRfundAmt` | 예탁담보대출상환금액 | Y | Number | 16 |  |
| `BasePrc` | 기준가 | Y | Number | 13.2 |  |
| `DpsCrbalAmt` | 예수금금잔금액 | Y | Number | 16 |  |
| `BoaAmt` | 과표 | Y | Number | 16 |  |
| `MnyoutAbleAmt` | 출금가능금액 | Y | Number | 16 |  |
| `BcrLoanOcrAmt` | 수익증권담보대출발생금 | Y | Number | 16 |  |
| `BcrLoanBfbalAmt` | 수익증권담보대출전잔금 | Y | Number | 16 |  |
| `BnsBasePrc` | 매매기준가 | Y | Number | 20.1 |  |
| `TaxchrBasePrc` | 과세기준가 | Y | Number | 20.1 |  |
| `TrdUnit` | 거래좌수 | Y | Number | 16 |  |
| `BalUnit` | 잔고좌수 | Y | Number | 16 |  |
| `EvrTax` | 제세금 | Y | Number | 16 |  |
| `EvalAmt` | 평가금액 | Y | Number | 16 |  |
| `BcrLoanRfundAmt` | 수익증권담보대출상환금 | Y | Number | 16 |  |
| `BcrLoanCrbalAmt` | 수익증권담보대출금잔금 | Y | Number | 16 |  |
| `AddMgnOcrTotamt` | 추가증거금발생총액 | Y | Number | 16 |  |
| `AddMnyMgnOcrAmt` | 추가현금증거금발생금액 | Y | Number | 16 |  |
| `AddMgnDfryTotamt` | 추가증거금납부총액 | Y | Number | 16 |  |
| `AddMnyMgnDfryAmt` | 추가현금증거금납부금액 | Y | Number | 16 |  |
| `BnsplAmt` | 매매손익금액 | Y | Number | 16 |  |
| `Ictax` | 소득세 | Y | Number | 16 |  |
| `Ihtax` | 주민세 | Y | Number | 16 |  |
| `LoanDt` | 대출일 | Y | String | 8 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `FcurrAmt` | 외화금액 | Y | Number | 24.4 |  |
| `FcurrTrdAmt` | 외화거래금액 | Y | Number | 24.4 |  |
| `FcurrDps` | 외화예수금 | Y | Number | 21.4 |  |
| `FcurrDpsBfbalAmt` | 외화예수금전잔금액 | Y | Number | 21.4 |  |
| `OppAcntNm` | 상대계좌명 | Y | String | 40 |  |
| `OppAcntNo` | 상대계좌번호 | Y | String | 20 |  |
| `LoanRfundAmt` | 대출상환금액 | Y | Number | 16 |  |
| `LoanIntrstAmt` | 대출이자금액 | Y | Number | 16 |  |
| `AskpsnNm` | 의뢰인명 | Y | String | 40 |  |
| `OrdDt` | 주문일자 | Y | String | 8 |  |
| `TrdXchrat` | 거래환율 | Y | Number | 15.4 |  |
| `RdctCmsn` | 감면수수료 | Y | Number | 21.4 |  |
| `FcurrStmpTx` | 외화인지세 | Y | Number | 21.4 |  |
| `FcurrElecfnTrtax` | 외화전자금융거래세 | Y | Number | 21.4 |  |
| `FcstckTrtax` | 외화증권거래세 | Y | Number | 21.4 |  |

**CDPCQ04700OutBlock4**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `PnlSumAmt` | 손익합계금액 | Y | Number | 16 |  |
| `CtrctAsm` | 약정누계 | Y | Number | 16 |  |
| `CmsnAmtSumAmt` | 수수료합계금액 | Y | Number | 16 |  |

**CDPCQ04700OutBlock5**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `MnyinAmt` | 입금금액 | Y | Number | 16 |  |
| `SecinAmt` | 입고금액 | Y | Number | 16 |  |
| `MnyoutAmt` | 출금금액 | Y | Number | 16 |  |
| `SecoutAmt` | 출고금액 | Y | Number | 16 |  |
| `DiffAmt` | 차이금액 | Y | Number | 16 |  |
| `DiffAmt0` | 차이금액0 | Y | Number | 16 |  |
| `SellQty` | 매도수량 | Y | Number | 16 |  |
| `SellAmt` | 매도금액 | Y | Number | 16 |  |
| `SellCmsn` | 매도수수료 | Y | Number | 16 |  |
| `EvrTax` | 제세금 | Y | Number | 19 |  |
| `FcurrSellAdjstAmt` | 외화매도정산금액 | Y | Number | 25.4 |  |
| `BuyQty` | 매수수량 | Y | Number | 16 |  |
| `BuyAmt` | 매수금액 | Y | Number | 16 |  |
| `BuyCmsn` | 매수수수료 | Y | Number | 16 |  |
| `ExecTax` | 체결세금 | Y | Number | 16 |  |
| `FcurrBuyAdjstAmt` | 외화매수정산금액 | Y | Number | 25.4 |  |

### CSPAQ00600 · 계좌별신용한도조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPAQ00600InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `LoanDtlClssCode` | 대출상세분류코드 | Y | String | 2 | 01@유통융자, 03@자기융자, 05@유통대주, 07@자기대주 |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdPrc` | 주문가 | Y | Number | 13.2 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 | 41@xingAPI |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPAQ00600OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `LoanDtlClssCode` | 대출상세분류코드 | Y | String | 2 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdPrc` | 주문가 | Y | Number | 13.2 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |

**CSPAQ00600OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `OrdPrc` | 주문가 | Y | Number | 13.2 |  |
| `SloanLmtAmt` | 대주한도 | Y | Number | 16 |  |
| `SloanAmtSum` | 대주금액합계 | Y | Number | 16 |  |
| `SloanNewAmt` | 대주신규금액 | Y | Number | 16 |  |
| `SloanRfundAmt` | 대주상환금액 | Y | Number | 16 |  |
| `MktcplMloanLmtAmt` | 유통융자한도금액 | Y | Number | 16 |  |
| `MktcplMloanAmtSum` | 유통융자금액합계 | Y | Number | 16 |  |
| `MktcplMloanNewAmt` | 유통융자신규금액 | Y | Number | 16 |  |
| `MktcplMloanRfundAmt` | 유통융자상환금액 | Y | Number | 16 |  |
| `SfaccMloanLmtAmt` | 자기융자한도금액 | Y | Number | 16 |  |
| `SfaccMloanAmtSum` | 자기융자금액합계 | Y | Number | 16 |  |
| `SfaccMloanNewAmt` | 자기융자신규금액 | Y | Number | 16 |  |
| `SfaccMloanRfundAmt` | 자기융자상환금액 | Y | Number | 16 |  |
| `BrnMktcplMloanLmtAmt` | 지점유통융자한도금액 | Y | Number | 16 |  |
| `BrnMktcplMloanNewAmt` | 지점유통융자신규금액 | Y | Number | 16 |  |
| `BrnMktcplMloanRfundAmt` | 지점유통융자상환금액 | Y | Number | 16 |  |
| `BrnMktcplMloanUseAmt` | 지점유통융자사용금액 | Y | Number | 16 |  |
| `BrnSfaccMloanLmtAmt` | 지점자기융자한도금액 | Y | Number | 16 |  |
| `BrnSfaccMloanNewAmt` | 지점자기융자신규금액 | Y | Number | 16 |  |
| `BrnSfaccMloanRfundAmt` | 지점자기융자상환금액 | Y | Number | 16 |  |
| `BrnSfaccMloanUseAmt` | 지점자기융자사용금액 | Y | Number | 16 |  |
| `FirmMloanLmtMgmtYn` | 이용사융자한도관리여부 | Y | String | 1 |  |
| `FirmCrdtIsuRestrcTp` | 이용사신용종목제한구분 | Y | String | 1 |  |
| `PldgMaintRat` | 담보유지비율 | Y | Number | 7.4 |  |
| `FirmNm` | 이용사명 | Y | String | 50 |  |
| `PldgRat` | 담보비율 | Y | Number | 7.4 |  |
| `DpsastSum` | 예탁자산합계 | Y | Number | 17 |  |
| `LmtChgAbleAmt` | 한도변경가능금액 | Y | Number | 16 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `RcvblUablOrdAbleQty` | 미수불가주문가능수량 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CSPAQ12200 · 현물계좌예수금 주문가능금액 총평가 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPAQ12200InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `BalCreTp` | 잔고생성구분 | Y | String | 1 | 0 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CSPAQ12200OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `MgmtBrnNo` | 관리지점번호 | Y | String | 3 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `BalCreTp` | 잔고생성구분 | Y | String | 1 |  |

**CSPAQ12200OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `BrnNm` | 지점명 | Y | String | 40 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `MnyoutAbleAmt` | 출금가능금액 | Y | Number | 16 |  |
| `SeOrdAbleAmt` | 거래소금액 | Y | Number | 16 |  |
| `KdqOrdAbleAmt` | 코스닥금액 | Y | Number | 16 |  |
| `BalEvalAmt` | 잔고평가금액 | Y | Number | 16 |  |
| `RcvblAmt` | 미수금액 | Y | Number | 16 |  |
| `DpsastTotamt` | 예탁자산총액 | Y | Number | 16 |  |
| `PnlRat` | 손익율 | Y | Number | 18.6 |  |
| `InvstOrgAmt` | 투자원금 | Y | Number | 20 |  |
| `InvstPlAmt` | 투자손익금액 | Y | Number | 16 |  |
| `CrdtPldgOrdAmt` | 신용담보주문금액 | Y | Number | 16 |  |
| `Dps` | 예수금 | Y | Number | 16 |  |
| `SubstAmt` | 대용금액 | Y | Number | 16 |  |
| `D1Dps` | D1예수금 | Y | Number | 16 |  |
| `D2Dps` | D2예수금 | Y | Number | 16 |  |
| `MnyrclAmt` | 현금미수금액 | Y | Number | 16 |  |
| `MgnMny` | 증거금현금 | Y | Number | 16 |  |
| `MgnSubst` | 증거금대용 | Y | Number | 16 |  |
| `ChckAmt` | 수표금액 | Y | Number | 16 |  |
| `SubstOrdAbleAmt` | 대용주문가능금액 | Y | Number | 16 |  |
| `MgnRat100pctOrdAbleAmt` | 증거금률100퍼센트주문가능금액 | Y | Number | 16 |  |
| `MgnRat35ordAbleAmt` | 증거금률35%주문가능금액 | Y | Number | 16 |  |
| `MgnRat50ordAbleAmt` | 증거금률50%주문가능금액 | Y | Number | 16 |  |
| `PrdaySellAdjstAmt` | 전일매도정산금액 | Y | Number | 16 |  |
| `PrdayBuyAdjstAmt` | 전일매수정산금액 | Y | Number | 16 |  |
| `CrdaySellAdjstAmt` | 금일매도정산금액 | Y | Number | 16 |  |
| `CrdayBuyAdjstAmt` | 금일매수정산금액 | Y | Number | 16 |  |
| `D1ovdRepayRqrdAmt` | D1연체변제소요금액 | Y | Number | 16 |  |
| `D2ovdRepayRqrdAmt` | D2연체변제소요금액 | Y | Number | 16 |  |
| `D1PrsmptWthdwAbleAmt` | D1추정인출가능금액 | Y | Number | 16 |  |
| `D2PrsmptWthdwAbleAmt` | D2추정인출가능금액 | Y | Number | 16 |  |
| `DpspdgLoanAmt` | 예탁담보대출금액 | Y | Number | 16 |  |
| `Imreq` | 신용설정보증금 | Y | Number | 16 |  |
| `MloanAmt` | 융자금액 | Y | Number | 16 |  |
| `ChgAfPldgRat` | 변경후담보비율 | Y | Number | 9.3 |  |
| `OrgPldgAmt` | 원담보금액 | Y | Number | 16 |  |
| `SubPldgAmt` | 부담보금액 | Y | Number | 16 |  |
| `RqrdPldgAmt` | 소요담보금액 | Y | Number | 16 |  |
| `OrgPdlckAmt` | 원담보부족금액 | Y | Number | 16 |  |
| `PdlckAmt` | 담보부족금액 | Y | Number | 16 |  |
| `AddPldgMny` | 추가담보현금 | Y | Number | 16 |  |
| `D1OrdAbleAmt` | D1주문가능금액 | Y | Number | 16 |  |
| `CrdtIntdltAmt` | 신용이자미납금액 | Y | Number | 16 |  |
| `EtclndAmt` | 기타대여금액 | Y | Number | 16 |  |
| `NtdayPrsmptCvrgAmt` | 익일추정반대매매금액 | Y | Number | 16 |  |
| `OrgPldgSumAmt` | 원담보합계금액 | Y | Number | 16 |  |
| `CrdtOrdAbleAmt` | 신용주문가능금액 | Y | Number | 16 |  |
| `SubPldgSumAmt` | 부담보합계금액 | Y | Number | 16 |  |
| `CrdtPldgAmtMny` | 신용담보금현금 | Y | Number | 16 |  |
| `CrdtPldgSubstAmt` | 신용담보대용금액 | Y | Number | 16 |  |
| `AddCrdtPldgMny` | 추가신용담보현금 | Y | Number | 16 |  |
| `CrdtPldgRuseAmt` | 신용담보재사용금액 | Y | Number | 16 |  |
| `AddCrdtPldgSubst` | 추가신용담보대용 | Y | Number | 16 |  |
| `CslLoanAmtdt1` | 매도대금담보대출금액 | Y | Number | 16 |  |
| `DpslRestrcAmt` | 처분제한금액 | Y | Number | 16 |  |
| `RcvblUablOrdAbleAmt` | 미수불가주문가능금액 | Y | Number | 16 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CSPAQ12300 · BEP단가조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPAQ12300InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `BalCreTp` | 잔고생성구분 | Y | String | 1 | 0:전체 1:현물 9:선물대용 |
| `CmsnAppTpCode` | 수수료적용구분 | Y | String | 1 | 0:평가시 수수료 미적용 1:평가시 수수료 적용 |
| `D2balBaseQryTp` | D2잔고기준조회구분 | Y | String | 1 | 0:전부조회 1:D2잔고 0이상만 조회 |
| `UprcTpCode` | 단가구분 | Y | String | 1 | 0:평균단가 1:BEP단가 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPAQ12300OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `BalCreTp` | 잔고생성구분 | Y | String | 1 |  |
| `CmsnAppTpCode` | 수수료적용구분 | Y | String | 1 |  |
| `D2balBaseQryTp` | D2잔고기준조회구분 | Y | String | 1 |  |
| `UprcTpCode` | 단가구분 | Y | String | 1 |  |

**CSPAQ12300OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `BrnNm` | 지점명 | Y | String | 40 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `MnyoutAbleAmt` | 출금가능금액 | Y | Number | 16 |  |
| `SeOrdAbleAmt` | 거래소금액 | Y | Number | 16 |  |
| `KdqOrdAbleAmt` | 코스닥금액 | Y | Number | 16 |  |
| `HtsOrdAbleAmt` | HTS주문가능금액 | Y | Number | 16 |  |
| `MgnRat100pctOrdAbleAmt` | 증거금률100퍼센트주문가능금액 | Y | Number | 16 |  |
| `BalEvalAmt` | 잔고평가금액 | Y | Number | 16 |  |
| `PchsAmt` | 매입금액 | Y | Number | 16 |  |
| `RcvblAmt` | 미수금액 | Y | Number | 16 |  |
| `PnlRat` | 손익율 | Y | Number | 18.6 |  |
| `InvstOrgAmt` | 투자원금 | Y | Number | 20 |  |
| `InvstPlAmt` | 투자손익금액 | Y | Number | 16 |  |
| `CrdtPldgOrdAmt` | 신용담보주문금액 | Y | Number | 16 |  |
| `Dps` | 예수금 | Y | Number | 16 |  |
| `D1Dps` | D1예수금 | Y | Number | 16 |  |
| `D2Dps` | D2예수금 | Y | Number | 16 |  |
| `OrdDt` | 주문일 | Y | String | 8 |  |
| `MnyMgn` | 현금증거금액 | Y | Number | 16 |  |
| `SubstMgn` | 대용증거금액 | Y | Number | 16 |  |
| `SubstAmt` | 대용금액 | Y | Number | 16 |  |
| `PrdayBuyExecAmt` | 전일매수체결금액 | Y | Number | 16 |  |
| `PrdaySellExecAmt` | 전일매도체결금액 | Y | Number | 16 |  |
| `CrdayBuyExecAmt` | 금일매수체결금액 | Y | Number | 16 |  |
| `CrdaySellExecAmt` | 금일매도체결금액 | Y | Number | 16 |  |
| `EvalPnlSum` | 평가손익합계 | Y | Number | 15 |  |
| `DpsastTotamt` | 예탁자산총액 | Y | Number | 16 |  |
| `Evrprc` | 제비용 | Y | Number | 19 |  |
| `RuseAmt` | 재사용금액 | Y | Number | 16 |  |
| `EtclndAmt` | 기타대여금액 | Y | Number | 16 |  |
| `PrcAdjstAmt` | 가정산금액 | Y | Number | 16 |  |
| `D1CmsnAmt` | D1수수료 | Y | Number | 16 |  |
| `D2CmsnAmt` | D2수수료 | Y | Number | 16 |  |
| `D1EvrTax` | D1제세금 | Y | Number | 16 |  |
| `D2EvrTax` | D2제세금 | Y | Number | 16 |  |
| `D1SettPrergAmt` | D1결제예정금액 | Y | Number | 16 |  |
| `D2SettPrergAmt` | D2결제예정금액 | Y | Number | 16 |  |
| `PrdayKseMnyMgn` | 전일KSE현금증거금 | Y | Number | 16 |  |
| `PrdayKseSubstMgn` | 전일KSE대용증거금 | Y | Number | 16 |  |
| `PrdayKseCrdtMnyMgn` | 전일KSE신용현금증거금 | Y | Number | 16 |  |
| `PrdayKseCrdtSubstMgn` | 전일KSE신용대용증거금 | Y | Number | 16 |  |
| `CrdayKseMnyMgn` | 금일KSE현금증거금 | Y | Number | 16 |  |
| `CrdayKseSubstMgn` | 금일KSE대용증거금 | Y | Number | 16 |  |
| `CrdayKseCrdtMnyMgn` | 금일KSE신용현금증거금 | Y | Number | 16 |  |
| `CrdayKseCrdtSubstMgn` | 금일KSE신용대용증거금 | Y | Number | 16 |  |
| `PrdayKdqMnyMgn` | 전일코스닥현금증거금 | Y | Number | 16 |  |
| `PrdayKdqSubstMgn` | 전일코스닥대용증거금 | Y | Number | 16 |  |
| `PrdayKdqCrdtMnyMgn` | 전일코스닥신용현금증거금 | Y | Number | 16 |  |
| `PrdayKdqCrdtSubstMgn` | 전일코스닥신용대용증거금 | Y | Number | 16 |  |
| `CrdayKdqMnyMgn` | 금일코스닥현금증거금 | Y | Number | 16 |  |
| `CrdayKdqSubstMgn` | 금일코스닥대용증거금 | Y | Number | 16 |  |
| `CrdayKdqCrdtMnyMgn` | 금일코스닥신용현금증거금 | Y | Number | 16 |  |
| `CrdayKdqCrdtSubstMgn` | 금일코스닥신용대용증거금 | Y | Number | 16 |  |
| `PrdayFrbrdMnyMgn` | 전일프리보드현금증거금 | Y | Number | 16 |  |
| `PrdayFrbrdSubstMgn` | 전일프리보드대용증거금 | Y | Number | 16 |  |
| `CrdayFrbrdMnyMgn` | 금일프리보드현금증거금 | Y | Number | 16 |  |
| `CrdayFrbrdSubstMgn` | 금일프리보드대용증거금 | Y | Number | 16 |  |
| `PrdayCrbmkMnyMgn` | 전일장외현금증거금 | Y | Number | 16 |  |
| `PrdayCrbmkSubstMgn` | 전일장외대용증거금 | Y | Number | 16 |  |
| `CrdayCrbmkMnyMgn` | 금일장외현금증거금 | Y | Number | 16 |  |
| `CrdayCrbmkSubstMgn` | 금일장외대용증거금 | Y | Number | 16 |  |
| `DpspdgQty` | 예탁담보수량 | Y | Number | 16 |  |
| `BuyAdjstAmtD2` | 매수정산금(D+2) | Y | Number | 16 |  |
| `SellAdjstAmtD2` | 매도정산금(D+2) | Y | Number | 16 |  |
| `RepayRqrdAmtD1` | 변제소요금(D+1) | Y | Number | 16 |  |
| `RepayRqrdAmtD2` | 변제소요금(D+2) | Y | Number | 16 |  |
| `LoanAmt` | 대출금액 | Y | Number | 16 |  |

**CSPAQ12300OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `SecBalPtnCode` | 유가증권잔고유형코드 | Y | String | 2 |  |
| `SecBalPtnNm` | 유가증권잔고유형명 | Y | String | 40 |  |
| `BalQty` | 잔고수량 | Y | Number | 16 |  |
| `BnsBaseBalQty` | 매매기준잔고수량 | Y | Number | 16 |  |
| `CrdayBuyExecQty` | 금일매수체결수량 | Y | Number | 16 |  |
| `CrdaySellExecQty` | 금일매도체결수량 | Y | Number | 16 |  |
| `SellPrc` | 매도가 | Y | Number | 21.4 |  |
| `BuyPrc` | 매수가 | Y | Number | 21.4 |  |
| `SellPnlAmt` | 매도손익금액 | Y | Number | 16 |  |
| `PnlRat` | 손익율 | Y | Number | 18.6 |  |
| `NowPrc` | 현재가 | Y | Number | 15.2 |  |
| `CrdtAmt` | 신용금액 | Y | Number | 16 |  |
| `DueDt` | 만기일 | Y | String | 8 |  |
| `PrdaySellExecPrc` | 전일매도체결가 | Y | Number | 13.2 |  |
| `PrdaySellQty` | 전일매도수량 | Y | Number | 16 |  |
| `PrdayBuyExecPrc` | 전일매수체결가 | Y | Number | 13.2 |  |
| `PrdayBuyQty` | 전일매수수량 | Y | Number | 16 |  |
| `LoanDt` | 대출일 | Y | String | 8 |  |
| `AvrUprc` | 평균단가 | Y | Number | 13.2 |  |
| `SellAbleQty` | 매도가능수량 | Y | Number | 16 |  |
| `SellOrdQty` | 매도주문수량 | Y | Number | 16 |  |
| `CrdayBuyExecAmt` | 금일매수체결금액 | Y | Number | 16 |  |
| `CrdaySellExecAmt` | 금일매도체결금액 | Y | Number | 16 |  |
| `PrdayBuyExecAmt` | 전일매수체결금액 | Y | Number | 16 |  |
| `PrdaySellExecAmt` | 전일매도체결금액 | Y | Number | 16 |  |
| `BalEvalAmt` | 잔고평가금액 | Y | Number | 16 |  |
| `EvalPnl` | 평가손익 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `SellUnercQty` | 매도미체결수량 | Y | Number | 16 |  |
| `SellUnsttQty` | 매도미결제수량 | Y | Number | 16 |  |
| `BuyUnercQty` | 매수미체결수량 | Y | Number | 16 |  |
| `BuyUnsttQty` | 매수미결제수량 | Y | Number | 16 |  |
| `UnsttQty` | 미결제수량 | Y | Number | 16 |  |
| `UnercQty` | 미체결수량 | Y | Number | 16 |  |
| `PrdayCprc` | 전일종가 | Y | Number | 15.2 |  |
| `PchsAmt` | 매입금액 | Y | Number | 16 |  |
| `RegMktCode` | 등록시장코드 | Y | String | 2 |  |
| `LoanDtlClssCode` | 대출상세분류코드 | Y | String | 2 |  |
| `DpspdgLoanQty` | 예탁담보대출수량 | Y | Number | 16 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CSPAQ13700 · 현물계좌 주문체결내역 조회(API)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPAQ13700InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 | 00.전체 / 10.거래소 / 20.코스닥 / 30.프리보드 |
| `BnsTpCode` | 매매구분 | Y | String | 1 | 0@전체 / 1@매도 / 2@매수 |
| `IsuNo` | 종목번호 | Y | String | 12 | 주식 : A+종목코드 / ELW : J+종목코드 |
| `ExecYn` | 체결여부 | Y | String | 1 | 0.전체 / 1.체결 / 3.미체결 |
| `OrdDt` | 주문일 | Y | String | 8 |  |
| `SrtOrdNo2` | 시작주문번호2 | Y | Number | 10 | 역순구분이 순 : 000000000 / 역순구분이 역순 : 999999999 |
| `BkseqTpCode` | 역순구분 | Y | String | 1 | 0.역순 / 1.정순 |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 | 00.전체 / 98.매도전체 / 99.매수전체 / 01.현금매도 / 02.현금매수 / 05.저축매도 / 06.저축매수 / 09.상품매도 / 10.상품매수 / 03.융자매도 / 04.융자매수 / 07.대주매도 / 08.대주매수 / 11.선물대용매도 / 13.현금매도(프) / 14.현금매수(프) / 17.대출 / 18.대출상환 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CSPAQ13700OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API 응답 Response Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `ExecYn` | 체결여부 | Y | String | 1 |  |
| `OrdDt` | 주문일 | Y | String | 8 |  |
| `SrtOrdNo2` | 시작주문번호2 | Y | Number | 10 |  |
| `BkseqTpCode` | 역순구분 | Y | String | 1 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |

**CSPAQ13700OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `SellExecAmt` | 매도체결금액 | Y | Number | 16 |  |
| `BuyExecAmt` | 매수체결금액 | Y | Number | 16 |  |
| `SellExecQty` | 매도체결수량 | Y | Number | 16 |  |
| `BuyExecQty` | 매수체결수량 | Y | Number | 16 |  |
| `SellOrdQty` | 매도주문수량 | Y | Number | 16 |  |
| `BuyOrdQty` | 매수주문수량 | Y | Number | 16 |  |

**CSPAQ13700OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `OrdDt` | 주문일 | Y | String | 8 |  |
| `MgmtBrnNo` | 관리지점번호 | Y | String | 3 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `BnsTpNm` | 매매구분 | Y | String | 10 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `OrdPtnNm` | 주문유형명 | Y | String | 40 |  |
| `OrdTrxPtnCode` | 주문처리유형코드 | Y | Number | 9 |  |
| `OrdTrxPtnNm` | 주문처리유형명 | Y | String | 50 |  |
| `MrcTpCode` | 정정취소구분 | Y | String | 1 |  |
| `MrcTpNm` | 정정취소구분명 | Y | String | 10 |  |
| `MrcQty` | 정정취소수량 | Y | Number | 16 |  |
| `MrcAbleQty` | 정정취소가능수량 | Y | Number | 16 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OrdPrc` | 주문가격 | Y | Number | 15.2 |  |
| `ExecQty` | 체결수량 | Y | Number | 16 |  |
| `ExecPrc` | 체결가 | Y | Number | 15.2 |  |
| `ExecTrxTime` | 체결처리시각 | Y | String | 9 |  |
| `LastExecTime` | 최종체결시각 | Y | String | 9 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `OrdprcPtnNm` | 호가유형명 | Y | String | 40 |  |
| `OrdCndiTpCode` | 주문조건구분 | Y | String | 1 |  |
| `AllExecQty` | 전체체결수량 | Y | Number | 16 |  |
| `RegCommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `CommdaNm` | 통신매체명 | Y | String | 40 |  |
| `MbrNo` | 회원번호 | Y | String | 3 |  |
| `RsvOrdYn` | 예약주문여부 | Y | String | 1 |  |
| `LoanDt` | 대출일 | Y | String | 8 |  |
| `OrdTime` | 주문시각 | Y | String | 9 |  |
| `OpDrtnNo` | 운용지시번호 | Y | String | 12 |  |
| `OdrrId` | 주문자ID | Y | String | 16 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CSPAQ22200 · 현물계좌예수금 주문가능금액 총평가2  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPAQ22200InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `BalCreTp` | 잔고생성구분 | Y | String | 1 | 0 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CSPAQ22200OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 | 1 |
| `MgmtBrnNo` | 관리지점번호 | Y | String | 3 | 현재 미사용 |
| `BalCreTp` | 잔고생성구분 | Y | String | 1 | 0:주식잔고 / 1:기타 / 2:재투자잔고 / 3:유통대주 / 4:자기융자 / 5:유통대주 / 6:자기대주 |

**CSPAQ22200OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `BrnNm` | 지점명 | Y | String | 40 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `SubstOrdAbleAmt` | 대용주문가능금액 | Y | Number | 16 |  |
| `SeOrdAbleAmt` | 거래소금액 | Y | Number | 16 |  |
| `KdqOrdAbleAmt` | 코스닥금액 | Y | Number | 16 |  |
| `CrdtPldgOrdAmt` | 신용담보주문금액 | Y | Number | 16 |  |
| `MgnRat100pctOrdAbleAmt` | 증거금률100퍼센트주문가능금액 | Y | Number | 16 |  |
| `MgnRat35ordAbleAmt` | 증거금률35%주문가능금액 | Y | Number | 16 |  |
| `MgnRat50ordAbleAmt` | 증거금률50%주문가능금액 | Y | Number | 16 |  |
| `CrdtOrdAbleAmt` | 신용주문가능금액 | Y | Number | 16 |  |
| `Dps` | 예수금 | Y | Number | 16 |  |
| `SubstAmt` | 대용금액 | Y | Number | 16 |  |
| `MgnMny` | 증거금현금 | Y | Number | 16 |  |
| `MgnSubst` | 증거금대용 | Y | Number | 16 |  |
| `D1Dps` | D1예수금 | Y | Number | 16 |  |
| `D2Dps` | D2예수금 | Y | Number | 16 |  |
| `RcvblAmt` | 미수금액 | Y | Number | 16 |  |
| `D1ovdRepayRqrdAmt` | D1연체변제소요금액 | Y | Number | 16 |  |
| `D2ovdRepayRqrdAmt` | D2연체변제소요금액 | Y | Number | 16 |  |
| `MloanAmt` | 융자금액 | Y | Number | 16 |  |
| `ChgAfPldgRat` | 변경후담보비율 | Y | Number | 9.3 |  |
| `RqrdPldgAmt` | 소요담보금액 | Y | Number | 16 |  |
| `PdlckAmt` | 담보부족금액 | Y | Number | 16 |  |
| `OrgPldgSumAmt` | 원담보합계금액 | Y | Number | 16 |  |
| `SubPldgSumAmt` | 부담보합계금액 | Y | Number | 16 |  |
| `CrdtPldgAmtMny` | 신용담보금현금 | Y | Number | 16 |  |
| `CrdtPldgSubstAmt` | 신용담보대용금액 | Y | Number | 16 |  |
| `Imreq` | 신용설정보증금 | Y | Number | 16 |  |
| `CrdtPldgRuseAmt` | 신용담보재사용금액 | Y | Number | 16 |  |
| `DpslRestrcAmt` | 처분제한금액 | Y | Number | 16 |  |
| `PrdaySellAdjstAmt` | 전일매도정산금액 | Y | Number | 16 |  |
| `PrdayBuyAdjstAmt` | 전일매수정산금액 | Y | Number | 16 |  |
| `CrdaySellAdjstAmt` | 금일매도정산금액 | Y | Number | 16 |  |
| `CrdayBuyAdjstAmt` | 금일매수정산금액 | Y | Number | 16 |  |
| `CslLoanAmtdt1` | 매도대금담보대출금액 | Y | Number | 16 |  |
| `RcvblUablOrdAbleAmt` | 미수불가주문가능금액 | Y | Number | 16 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CSPBQ00200 · 현물계좌증거금률별주문가능수량조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPBQ00200InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `BnsTpCode` | 매매구분 | Y | String | 1 | 1@매도, 2@매수 |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdPrc` | 주문가격 | Y | Number | 15.2 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPBQ00200OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdPrc` | 주문가격 | Y | Number | 15.2 |  |
| `RegCommdaCode` | 통신매체코드 | Y | String | 2 |  |

**CSPBQ00200OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `Dps` | 예수금 | Y | Number | 16 |  |
| `SubstAmt` | 대용금액 | Y | Number | 16 |  |
| `CrdtPldgRuseAmt` | 신용담보재사용금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `SubstOrdAbleAmt` | 대용주문가능금액 | Y | Number | 16 |  |
| `MnyMgn` | 현금증거금액 | Y | Number | 16 |  |
| `SubstMgn` | 대용증거금액 | Y | Number | 16 |  |
| `SeOrdAbleAmt` | 거래소금액 | Y | Number | 16 |  |
| `KdqOrdAbleAmt` | 코스닥금액 | Y | Number | 16 |  |
| `PrsmptDpsD1` | 추정예수금(D+1) | Y | Number | 16 |  |
| `PrsmptDpsD2` | 추정예수금(D+2) | Y | Number | 16 |  |
| `MnyoutAbleAmt` | 출금가능금액 | Y | Number | 16 |  |
| `RcvblAmt` | 미수금액 | Y | Number | 16 |  |
| `CmsnRat` | 수수료율 | Y | Number | 15.5 |  |
| `AddLevyAmt` | 추가징수금액 | Y | Number | 16 |  |
| `RuseObjAmt` | 재사용대상금액 | Y | Number | 16 |  |
| `MnyRuseObjAmt` | 현금재사용대상금액 | Y | Number | 16 |  |
| `FirmMgnRat` | 이용사증거금률 | Y | Number | 7.4 |  |
| `SubstRuseObjAmt` | 대용재사용대상금액 | Y | Number | 16 |  |
| `IsuMgnRat` | 종목증거금률 | Y | Number | 7.4 |  |
| `AcntMgnRat` | 계좌증거금률 | Y | Number | 7.4 |  |
| `TrdMgnrt` | 거래증거금률 | Y | Number | 7.4 |  |
| `Cmsn` | 수수료 | Y | Number | 16 |  |
| `MgnRat20pctOrdAbleAmt` | 증거금률20퍼센트주문가능금액 | Y | Number | 16 |  |
| `MgnRat20OrdAbleQty` | 증거금률100퍼센트현금주문가능수량 | Y | Number | 16 |  |
| `MgnRat30pctOrdAbleAmt` | 증거금률30퍼센트주문가능금액 | Y | Number | 16 |  |
| `MgnRat30OrdAbleQty` | 증거금률30퍼센트주문가능수량 | Y | Number | 16 |  |
| `MgnRat40pctOrdAbleAmt` | 증거금률40퍼센트주문가능금액 | Y | Number | 16 |  |
| `MgnRat40OrdAbleQty` | 증거금률40퍼센트주문가능수량 | Y | Number | 16 |  |
| `MgnRat100pctOrdAbleAmt` | 증거금률100퍼센트주문가능금액 | Y | Number | 16 |  |
| `MgnRat100OrdAbleQty` | 증거금률100퍼센트주문가능수량 | Y | Number | 16 |  |
| `MgnRat100MnyOrdAbleAmt` | 증거금률100퍼센트현금주문가능금액 | Y | Number | 16 |  |
| `MgnRat100MnyOrdAbleQty` | 증거금률100퍼센트현금주문가능수량 | Y | Number | 16 |  |
| `MgnRat20pctRuseAbleAmt` | 증거금률20퍼센트재사용가능금액 | Y | Number | 16 |  |
| `MgnRat30pctRuseAbleAmt` | 증거금률30퍼센트재사용가능금액 | Y | Number | 16 |  |
| `MgnRat40pctRuseAbleAmt` | 증거금률40퍼센트재사용가능금액 | Y | Number | 16 |  |
| `MgnRat100pctRuseAbleAmt` | 증거금률100퍼센트재사용가능금액 | Y | Number | 16 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### FOCCQ33600 · 주식계좌 기간별수익률 상세  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**FOCCQ33600InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `TermTp` | 기간구분 | Y | String | 1 | 1:일별, 2:주별, 3:월별 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**FOCCQ33600OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `TermTp` | 기간구분 | Y | String | 1 |  |

**FOCCQ33600OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `BnsctrAmt` | 매매약정금액 | Y | Number | 16 |  |
| `MnyinAmt` | 입금금액 | Y | Number | 16 |  |
| `MnyoutAmt` | 출금금액 | Y | Number | 16 |  |
| `InvstAvrbalPramt` | 투자원금평잔금액 | Y | Number | 16 |  |
| `InvstPlAmt` | 투자손익금액 | Y | Number | 16 |  |
| `InvstErnrat` | 투자수익률 | Y | Number | 9.2 |  |

**FOCCQ33600OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `BaseDt` | 기준일 | Y | String | 8 |  |
| `FdEvalAmt` | 기초평가금액 | Y | Number | 19 |  |
| `EotEvalAmt` | 기말평가금액 | Y | Number | 19 |  |
| `InvstAvrbalPramt` | 투자원금평잔금액 | Y | Number | 16 |  |
| `BnsctrAmt` | 매매약정금액 | Y | Number | 16 |  |
| `MnyinSecinAmt` | 입금고액 | Y | Number | 16 |  |
| `MnyoutSecoutAmt` | 출금고액 | Y | Number | 16 |  |
| `EvalPnlAmt` | 평가손익금액 | Y | Number | 16 |  |
| `TermErnrat` | 기간수익률 | Y | Number | 11.3 |  |
| `Idx` | 지수 | Y | Number | 13.2 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t0150 · 주식당일매매일지/수수료  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t0150InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_medosu` | CTS_매매구분 | Y | String | 1 | 연속조회시 OutBlock의 동일필드 입력 |
| `cts_expcode` | CTS_종목번호 | Y | String | 12 | 연속조회시 OutBlock의 동일필드 입력 |
| `cts_price` | CTS_단가 | Y | String | 9 | 연속조회시 OutBlock의 동일필드 입력 |
| `cts_middiv` | CTS_매체 | Y | String | 2 | 연속조회시 OutBlock의 동일필드 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t0150OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mdqty` | 매도수량 | Y | Number | 9 |  |
| `mdamt` | 매도약정금액 | Y | Number | 18 |  |
| `mdfee` | 매도수수료 | Y | Number | 18 |  |
| `mdtax` | 매도거래세 | Y | Number | 18 |  |
| `mdargtax` | 매도농특세 | Y | Number | 18 |  |
| `tmdtax` | 매도제비용합 | Y | Number | 18 |  |
| `mdadjamt` | 매도정산금액 | Y | Number | 18 |  |
| `msqty` | 매수수량 | Y | Number | 9 |  |
| `msamt` | 매수약정금액 | Y | Number | 18 |  |
| `msfee` | 매수수수료 | Y | Number | 18 |  |
| `tmstax` | 매수제비용합 | Y | Number | 18 |  |
| `msadjamt` | 매수정산금액 | Y | Number | 18 |  |
| `tqty` | 합계수량 | Y | Number | 9 |  |
| `tamt` | 합계약정금액 | Y | Number | 18 |  |
| `tfee` | 합계수수료 | Y | Number | 18 |  |
| `tottax` | 합계거래세 | Y | Number | 18 |  |
| `targtax` | 합계농특세 | Y | Number | 18 |  |
| `ttax` | 합계제비용합 | Y | Number | 18 |  |
| `tadjamt` | 합계정산금액 | Y | Number | 18 |  |
| `cts_medosu` | CTS_매매구분 | Y | String | 1 |  |
| `cts_expcode` | CTS_종목번호 | Y | String | 12 |  |
| `cts_price` | CTS_단가 | Y | String | 9 |  |
| `cts_middiv` | CTS_매체 | Y | String | 2 |  |

**t0150OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `medosu` | 매매구분 | Y | String | 10 |  |
| `expcode` | 종목번호 | Y | String | 12 |  |
| `qty` | 수량 | Y | Number | 9 |  |
| `price` | 단가 | Y | Number | 9 |  |
| `amt` | 약정금액 | Y | Number | 18 |  |
| `fee` | 수수료 | Y | Number | 18 |  |
| `tax` | 거래세 | Y | Number | 18 |  |
| `argtax` | 농특세 | Y | Number | 18 |  |
| `adjamt` | 정산금액 | Y | Number | 18 |  |
| `middiv` | 매체 | Y | String | 20 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t0151 · 주식당일매매일지/수수료(전일)  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t0151InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자 | Y | String | 8 |  |
| `cts_medosu` | CTS_매매구분 | Y | String | 1 | 연속조회시 OutBlock의 동일필드 입력 |
| `cts_expcode` | CTS_종목번호 | Y | String | 12 | 연속조회시 OutBlock의 동일필드 입력 |
| `cts_price` | CTS_단가 | Y | String | 9 | 연속조회시 OutBlock의 동일필드 입력 |
| `cts_middiv` | CTS_매체 | Y | String | 2 | 연속조회시 OutBlock의 동일필드 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t0151OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mdqty` | 매도수량 | Y | Number | 9 |  |
| `mdamt` | 매도약정금액 | Y | Number | 18 |  |
| `mdfee` | 매도수수료 | Y | Number | 18 |  |
| `mdtax` | 매도거래세 | Y | Number | 18 |  |
| `mdargtax` | 매도농특세 | Y | Number | 18 |  |
| `tmdtax` | 매도제비용합 | Y | Number | 18 |  |
| `mdadjamt` | 매도정산금액 | Y | Number | 18 |  |
| `msqty` | 매수수량 | Y | Number | 9 |  |
| `msamt` | 매수약정금액 | Y | Number | 18 |  |
| `msfee` | 매수수수료 | Y | Number | 18 |  |
| `tmstax` | 매수제비용합 | Y | Number | 18 |  |
| `msadjamt` | 매수정산금액 | Y | Number | 18 |  |
| `tqty` | 합계수량 | Y | Number | 9 |  |
| `tamt` | 합계약정금액 | Y | Number | 18 |  |
| `tfee` | 합계수수료 | Y | Number | 18 |  |
| `tottax` | 합계거래세 | Y | Number | 18 |  |
| `targtax` | 합계농특세 | Y | Number | 18 |  |
| `ttax` | 합계제비용합 | Y | Number | 18 |  |
| `tadjamt` | 합계정산금액 | Y | Number | 18 |  |
| `cts_medosu` | CTS_매매구분 | Y | String | 1 |  |
| `cts_expcode` | CTS_종목번호 | Y | String | 12 |  |
| `cts_price` | CTS_단가 | Y | String | 9 |  |
| `cts_middiv` | CTS_매체 | Y | String | 2 |  |

**t0151OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `medosu` | 매매구분 | Y | String | 10 |  |
| `expcode` | 종목번호 | Y | String | 12 |  |
| `qty` | 수량 | Y | Number | 9 |  |
| `price` | 단가 | Y | Number | 9 |  |
| `amt` | 약정금액 | Y | Number | 18 |  |
| `fee` | 수수료 | Y | Number | 18 |  |
| `tax` | 거래세 | Y | Number | 18 |  |
| `argtax` | 농특세 | Y | Number | 18 |  |
| `adjamt` | 정산금액 | Y | Number | 18 |  |
| `middiv` | 매체 | Y | String | 20 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t0424 · 주식잔고2  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t0424InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `prcgb` | 단가구분 | Y | String | 1 | 1 : 평균단가 / 2 : BEP단가 |
| `chegb` | 체결구분 | Y | String | 1 | 0 : 결제기준잔고 / 2 : 체결기준(잔고가 0이 아닌 종목만 조회) |
| `dangb` | 단일가구분 | Y | String | 1 | 0 : 정규장 / 1 : 시간외단일가 |
| `charge` | 제비용포함여부 | Y | String | 1 | 0 : 제비용미포함 / 1 : 제비용포함 |
| `cts_expcode` | CTS_종목번호 | Y | String | 22 | 연속조회시 OutBlock의 동일필드 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t0424OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `sunamt` | 추정순자산 | Y | Number | 18 |  |
| `dtsunik` | 실현손익 | Y | Number | 18 |  |
| `mamt` | 매입금액 | Y | Number | 18 |  |
| `sunamt1` | 추정D2예수금 | Y | Number | 18 |  |
| `cts_expcode` | CTS_종목번호 | Y | String | 22 |  |
| `tappamt` | 평가금액 | Y | Number | 18 |  |
| `tdtsunik` | 평가손익 | Y | Number | 18 |  |

**t0424OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `expcode` | 종목번호 | Y | String | 12 |  |
| `jangb` | 잔고구분 | Y | String | 10 |  |
| `janqty` | 잔고수량 | Y | Number | 18 |  |
| `mdposqt` | 매도가능수량 | Y | Number | 18 |  |
| `pamt` | 평균단가 | Y | Number | 18 |  |
| `mamt` | 매입금액 | Y | Number | 18 |  |
| `sinamt` | 대출금액 | Y | Number | 18 |  |
| `lastdt` | 만기일자 | Y | String | 8 |  |
| `msat` | 당일매수금액 | Y | Number | 18 |  |
| `mpms` | 당일매수단가 | Y | Number | 18 |  |
| `mdat` | 당일매도금액 | Y | Number | 18 |  |
| `mpmd` | 당일매도단가 | Y | Number | 18 |  |
| `jsat` | 전일매수금액 | Y | Number | 18 |  |
| `jpms` | 전일매수단가 | Y | Number | 18 |  |
| `jdat` | 전일매도금액 | Y | Number | 18 |  |
| `jpmd` | 전일매도단가 | Y | Number | 18 |  |
| `sysprocseq` | 처리순번 | Y | Number | 10 |  |
| `loandt` | 대출일자 | Y | String | 8 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `marketgb` | 시장구분 | Y | String | 1 | 1 : 주식 / 2 : 채권 |
| `jonggb` | 종목구분 | Y | String | 1 | '1':프리보드 / '2':코스닥 / '3':거래소 / 'Z':상장폐지 / ' ':비상장 / '8':코넥스 / '9':CMA&RP |
| `janrt` | 보유비중 | Y | Number | 10.2 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `appamt` | 평가금액 | Y | Number | 18 |  |
| `dtsunik` | 평가손익 | Y | Number | 18 |  |
| `sunikrt` | 수익율 | Y | Number | 10.2 |  |
| `fee` | 수수료 | Y | Number | 10 |  |
| `tax` | 제세금 | Y | Number | 10 |  |
| `sininter` | 신용이자 | Y | Number | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t0425 · 주식체결/미체결  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t0425InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `expcode` | 종목번호 | Y | String | 12 |  |
| `chegb` | 체결구분 | Y | String | 1 | 0;전체 / 1:체결 / 2:미체결 |
| `medosu` | 매매구분 | Y | String | 1 | 0:전체 / 1:매도 / 2:매수 |
| `sortgb` | 정렬순서 | Y | String | 1 | 1:주문번호 역순 / 2:주문번호 순 |
| `cts_ordno` | 주문번호 | Y | String | 10 | 연속조회시 OutBlock의 동일필드 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t0425OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tqty` | 총주문수량 | Y | Number | 18 |  |
| `tcheqty` | 총체결수량 | Y | Number | 18 |  |
| `tordrem` | 총미체결수량 | Y | Number | 18 |  |
| `cmss` | 추정수수료 | Y | Number | 18 |  |
| `tamt` | 총주문금액 | Y | Number | 18 |  |
| `tmdamt` | 총매도체결금액 | Y | Number | 18 |  |
| `tmsamt` | 총매수체결금액 | Y | Number | 18 |  |
| `tax` | 추정제세금 | Y | Number | 18 |  |
| `cts_ordno` | 주문번호 | Y | String | 10 |  |

**t0425OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `ordno` | 주문번호 | Y | Number | 10 |  |
| `expcode` | 종목번호 | Y | String | 12 |  |
| `medosu` | 구분 | Y | String | 10 |  |
| `qty` | 주문수량 | Y | Number | 9 |  |
| `price` | 주문가격 | Y | Number | 9 |  |
| `cheqty` | 체결수량 | Y | Number | 9 |  |
| `cheprice` | 체결가격 | Y | Number | 9 |  |
| `ordrem` | 미체결잔량 | Y | Number | 9 |  |
| `cfmqty` | 확인수량 | Y | Number | 9 |  |
| `status` | 상태 | Y | String | 20 |  |
| `orgordno` | 원주문번호 | Y | Number | 10 |  |
| `ordgb` | 유형 | Y | String | 20 |  |
| `ordtime` | 주문시간 | Y | String | 8 |  |
| `ordermtd` | 주문매체 | Y | String | 10 |  |
| `sysprocseq` | 처리순번 | Y | Number | 10 |  |
| `hogagb` | 호가유형 | Y | String | 2 |  |
| `price1` | 현재가 | Y | Number | 8 |  |
| `orggb` | 주문구분 | Y | String | 2 |  |
| `singb` | 신용구분 | Y | String | 2 |  |
| `loandt` | 대출일자 | Y | String | 8 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] 주문 — `/stock/order` (3 TR)

### CSPAT00601 · 현물주문  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPAT00601InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `IsuNo` | 종목번호 | Y | String | 12 | 주식/ETF : 종목코드 or A+종목코드(모의투자는 A+종목코드) / ELW : J+종목코드 / ETN : Q+종목코드 |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OrdPrc` | 주문가 | Y | Number | 13.2 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 | 1:매도, 2:매수 |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 | 00@지정가 / 03@시장가 / 05@조건부지정가 / 06@최유리지정가 / 07@최우선지정가 / 12@중간가 / 61@장개시전시간외종가 / 81@시간외종가 / 82@시간외단일가 |
| `MgntrnCode` | 신용거래코드 | Y | String | 3 | 000:보통 / 003:유통/자기융자신규 / 005:유통대주신규 / 007:자기대주신규 / 101:유통융자상환 / 103:자기융자상환 / 105:유통대주상환 / 107:자기대주상환 / 180:예탁담보대출상환(신용) |
| `LoanDt` | 대출일 | Y | String | 8 |  |
| `OrdCndiTpCode` | 주문조건구분 | Y | String | 1 | 0:없음,1:IOC,2:FOK |
| `MbrNo` | 회원사번호 | Y | String | 3 | KRX: KRX / NXT: NXT / 공백을 포함한 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CSPAT00601OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OrdPrc` | 주문가 | Y | Number | 13.2 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `PrgmOrdprcPtnCode` | 프로그램호가유형코드 | Y | String | 2 |  |
| `StslAbleYn` | 공매도가능여부 | Y | String | 1 |  |
| `StslOrdprcTpCode` | 공매도호가구분 | Y | String | 1 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `MgntrnCode` | 신용거래코드 | Y | String | 3 |  |
| `LoanDt` | 대출일 | Y | String | 8 |  |
| `MbrNo` | 회원번호 | Y | String | 3 |  |
| `OrdCndiTpCode` | 주문조건구분 | Y | String | 1 |  |
| `StrtgCode` | 전략코드 | Y | String | 6 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |
| `OrdSeqNo` | 주문회차 | Y | Number | 10 |  |
| `PtflNo` | 포트폴리오번호 | Y | Number | 10 |  |
| `BskNo` | 바스켓번호 | Y | Number | 10 |  |
| `TrchNo` | 트렌치번호 | Y | Number | 10 |  |
| `ItemNo` | 아이템번호 | Y | Number | 10 |  |
| `OpDrtnNo` | 운용지시번호 | Y | String | 12 |  |
| `LpYn` | 유동성공급자여부 | Y | String | 1 |  |
| `CvrgTpCode` | 반대매매구분 | Y | String | 1 |  |

**CSPAT00601OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `OrdTime` | 주문시각 | Y | String | 9 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `ShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `MgempNo` | 관리사원번호 | Y | String | 9 |  |
| `OrdAmt` | 주문금액 | Y | Number | 16 |  |
| `SpareOrdNo` | 예비주문번호 | Y | Number | 10 |  |
| `CvrgSeqno` | 반대매매일련번호 | Y | Number | 10 |  |
| `RsvOrdNo` | 예약주문번호 | Y | Number | 10 |  |
| `SpotOrdQty` | 실물주문수량 | Y | Number | 16 |  |
| `RuseOrdQty` | 재사용주문수량 | Y | Number | 16 |  |
| `MnyOrdAmt` | 현금주문금액 | Y | Number | 16 |  |
| `SubstOrdAmt` | 대용주문금액 | Y | Number | 16 |  |
| `RuseOrdAmt` | 재사용주문금액 | Y | Number | 16 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CSPAT00701 · 현물정정주문  (초당 3)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPAT00701InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `IsuNo` | 종목번호 | Y | String | 12 | 주식 : 종목코드 or A+종목코드(모의투자는 A+종목코드) / ELW : J+종목코드 / ETN : Q+종목코드 |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 | 00@지정가 / 03@시장가 / 05@조건부지정가 / 06@최유리지정가 / 07@최우선지정가 / 61@장개시전시간외종가 / 81@시간외종가 / 82@시간외단일가 |
| `OrdCndiTpCode` | 주문조건구분 | Y | String | 1 | 0:없음, 1:IOC, 2:FOK |
| `OrdPrc` | 주문가 | Y | Number | 13.2 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CSPAT00701OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 | 00@지정가 / 03@시장가 / 05@조건부지정가 / 06@최유리지정가 / 07@최우선지정가 / 12@중간가 / 61@장개시전시간외종가 / 81@시간외종가 / 82@시간외단일가 |
| `OrdCndiTpCode` | 주문조건구분 | Y | String | 1 |  |
| `OrdPrc` | 주문가 | Y | Number | 13.2 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `StrtgCode` | 전략코드 | Y | String | 6 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |
| `OrdSeqNo` | 주문회차 | Y | Number | 10 |  |
| `PtflNo` | 포트폴리오번호 | Y | Number | 10 |  |
| `BskNo` | 바스켓번호 | Y | Number | 10 |  |
| `TrchNo` | 트렌치번호 | Y | Number | 10 |  |
| `ItemNo` | 아이템번호 | Y | Number | 10 |  |

**CSPAT00701OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `PrntOrdNo` | 모주문번호 | Y | Number | 10 |  |
| `OrdTime` | 주문시각 | Y | String | 9 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `ShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `PrgmOrdprcPtnCode` | 프로그램호가유형코드 | Y | String | 2 |  |
| `StslOrdprcTpCode` | 공매도호가구분 | Y | String | 1 |  |
| `StslAbleYn` | 공매도가능여부 | Y | String | 1 |  |
| `MgntrnCode` | 신용거래코드 | Y | String | 3 |  |
| `LoanDt` | 대출일 | Y | String | 8 |  |
| `CvrgOrdTp` | 반대매매주문구분 | Y | String | 1 |  |
| `LpYn` | 유동성공급자여부 | Y | String | 1 |  |
| `MgempNo` | 관리사원번호 | Y | String | 9 |  |
| `OrdAmt` | 주문금액 | Y | Number | 16 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `SpareOrdNo` | 예비주문번호 | Y | Number | 10 |  |
| `CvrgSeqno` | 반대매매일련번호 | Y | Number | 10 |  |
| `RsvOrdNo` | 예약주문번호 | Y | Number | 10 |  |
| `MnyOrdAmt` | 현금주문금액 | Y | Number | 16 |  |
| `SubstOrdAmt` | 대용주문금액 | Y | Number | 16 |  |
| `RuseOrdAmt` | 재사용주문금액 | Y | Number | 16 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CSPAT00801 · 현물취소주문  (초당 3)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CSPAT00801InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `IsuNo` | 종목번호 | Y | String | 12 | 주식 : 종목코드 or A+종목코드(모의투자는 A+종목코드) / ELW : J+종목코드 / ETN : Q+종목코드 |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CSPAT00801OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |
| `StrtgCode` | 전략코드 | Y | String | 6 |  |
| `OrdSeqNo` | 주문회차 | Y | Number | 10 |  |
| `PtflNo` | 포트폴리오번호 | Y | Number | 10 |  |
| `BskNo` | 바스켓번호 | Y | Number | 10 |  |
| `TrchNo` | 트렌치번호 | Y | Number | 10 |  |
| `ItemNo` | 아이템번호 | Y | Number | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |

**CSPAT00801OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `PrntOrdNo` | 모주문번호 | Y | Number | 10 |  |
| `OrdTime` | 주문시각 | Y | String | 9 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `ShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `PrgmOrdprcPtnCode` | 프로그램호가유형코드 | Y | String | 2 |  |
| `StslOrdprcTpCode` | 공매도호가구분 | Y | String | 1 |  |
| `StslAbleYn` | 공매도가능여부 | Y | String | 1 |  |
| `MgntrnCode` | 신용거래코드 | Y | String | 3 |  |
| `LoanDt` | 대출일 | Y | String | 8 |  |
| `CvrgOrdTp` | 반대매매주문구분 | Y | String | 1 |  |
| `LpYn` | 유동성공급자여부 | Y | String | 1 |  |
| `MgempNo` | 관리사원번호 | Y | String | 9 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `SpareOrdNo` | 예비주문번호 | Y | Number | 10 |  |
| `CvrgSeqno` | 반대매매일련번호 | Y | Number | 10 |  |
| `RsvOrdNo` | 예약주문번호 | Y | Number | 10 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] 외인/기관 — `/stock/frgr-itt` (3 TR)

### t1702 · 외인기관종목별동향  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1702InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `fromdt` | 시작일자 | Y | String | 8 |  |
| `todt` | 종료일자 | Y | String | 8 | t1702OutBlock1.date <= t1702InBlock.todt |
| `volvalgb` | 금액수량구분(0:금액1:수량2:단가) | Y | String | 1 |  |
| `msmdgb` | 매수매도구분(0:순매수1:매수2:매도) | Y | String | 1 |  |
| `gubun` | 누적구분(0:일간1:누적) | Y | String | 1 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |

**t1702OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자 | Y | String | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `tjj0000` | 사모펀드 | Y | Number | 12 |  |
| `tjj0001` | 증권 | Y | Number | 12 |  |
| `tjj0002` | 보험 | Y | Number | 12 |  |
| `tjj0003` | 투신 | Y | Number | 12 |  |
| `tjj0004` | 은행 | Y | Number | 12 |  |
| `tjj0005` | 종금 | Y | Number | 12 |  |
| `tjj0006` | 기금 | Y | Number | 12 |  |
| `tjj0007` | 기타법인 | Y | Number | 12 |  |
| `tjj0008` | 개인 | Y | Number | 12 |  |
| `tjj0009` | 등록외국인 | Y | Number | 12 |  |
| `tjj0010` | 미등록외국인 | Y | Number | 12 |  |
| `tjj0011` | 국가외 | Y | Number | 12 |  |
| `tjj0018` | 기관 | Y | Number | 12 |  |
| `tjj0016` | 외인계(등록+미등록) | Y | Number | 12 |  |
| `amt0017` | 기타계(기타+국가) | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1716 · 외인기관종목별동향  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1716InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `gubun` | 구분(0:일간순매수1:기간누적순매수) | Y | String | 1 | 0:일간순매수 / 1:기간내누적순매수 |
| `fromdt` | 시작일자 | Y | String | 8 | YYYYMMDD |
| `todt` | 종료일자 | Y | String | 8 | YYYYMMDD |
| `prapp` | PR감산적용율 | Y | Number | 3 | 프로그램매매 감산 적용율 - %단위 |
| `prgubun` | PR적용구분(0:적용안함1:적용) | Y | String | 1 | 0:미적용 / 1:적용 |
| `orggubun` | 기관적용 | Y | String | 1 | 0:미적용 / 1:적용 |
| `frggubun` | 외인적용 | Y | String | 1 | 0:미적용 / 1:적용 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1716OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자 | Y | String | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `krx_0008` | 거래소_개인 | Y | Number | 12 |  |
| `krx_0018` | 거래소_기관 | Y | Number | 12 |  |
| `krx_0009` | 거래소_외국인 | Y | Number | 12 |  |
| `pgmvol` | 프로그램 | Y | Number | 12 |  |
| `fsc_listing` | 금감원_외인보유주식수 | Y | Number | 12 |  |
| `fsc_sjrate` | 금감원_소진율 | Y | Number | 6.2 |  |
| `fsc_0009` | 금감원_외국인 | Y | Number | 12 |  |
| `gm_volume` | 공매도수량 | Y | Number | 12 |  |
| `gm_value` | 공매도대금 | Y | Number | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1717 · 외인기관종목별동향  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1717InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `gubun` | 구분(0:일간순매수1:기간누적순매수) | Y | String | 1 |  |
| `fromdt` | 시작일자(일간조회일경우는space) | Y | String | 8 | OutBlock.date >= fromdt |
| `todt` | 종료일자 | Y | String | 8 | OutBlock.date <= todt |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1717OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자 | Y | String | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `tjj0000_vol` | 사모펀드(순매수량) | Y | Number | 12 |  |
| `tjj0001_vol` | 증권(순매수량) | Y | Number | 12 |  |
| `tjj0002_vol` | 보험(순매수량) | Y | Number | 12 |  |
| `tjj0003_vol` | 투신(순매수량) | Y | Number | 12 |  |
| `tjj0004_vol` | 은행(순매수량) | Y | Number | 12 |  |
| `tjj0005_vol` | 종금(순매수량) | Y | Number | 12 |  |
| `tjj0006_vol` | 기금(순매수량) | Y | Number | 12 |  |
| `tjj0007_vol` | 기타법인(순매수량) | Y | Number | 12 |  |
| `tjj0008_vol` | 개인(순매수량) | Y | Number | 12 |  |
| `tjj0009_vol` | 등록외국인(순매수량) | Y | Number | 12 |  |
| `tjj0010_vol` | 미등록외국인(순매수량) | Y | Number | 12 |  |
| `tjj0011_vol` | 국가외(순매수량) | Y | Number | 12 |  |
| `tjj0018_vol` | 기관(순매수량) | Y | Number | 12 |  |
| `tjj0016_vol` | 외인계(순매수량)(등록+미등록) | Y | Number | 12 |  |
| `tjj0017_vol` | 기타계(순매수량)(기타+국가) | Y | Number | 12 |  |
| `tjj0000_dan` | 사모펀드(단가) | Y | Number | 12 |  |
| `tjj0001_dan` | 증권(단가) | Y | Number | 12 |  |
| `tjj0002_dan` | 보험(단가) | Y | Number | 12 |  |
| `tjj0003_dan` | 투신(단가) | Y | Number | 12 |  |
| `tjj0004_dan` | 은행(단가) | Y | Number | 12 |  |
| `tjj0005_dan` | 종금(단가) | Y | Number | 12 |  |
| `tjj0006_dan` | 기금(단가) | Y | Number | 12 |  |
| `tjj0007_dan` | 기타법인(단가) | Y | Number | 12 |  |
| `tjj0008_dan` | 개인(단가) | Y | Number | 12 |  |
| `tjj0009_dan` | 등록외국인(단가) | Y | Number | 12 |  |
| `tjj0010_dan` | 미등록외국인(단가) | Y | Number | 12 |  |
| `tjj0011_dan` | 국가외(단가) | Y | Number | 12 |  |
| `tjj0018_dan` | 기관(단가) | Y | Number | 12 |  |
| `tjj0016_dan` | 외인계(단가)(등록+미등록) | Y | Number | 12 |  |
| `tjj0017_dan` | 기타계(단가)(기타+국가) | Y | Number | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [선물/옵션] 투자자 — `/futureoption/investor` (4 TR)

### t2541 · 상품선물투자자매매동향(실시간)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2541InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `eitem` | 상품ID | Y | String | 2 | 01@KTB 02@5TB 03@LKTB 04@USD 05@JPY 06@EUR 07@GOLD 08@LH 09@MGD |
| `market` | 시장구분 | Y | String | 1 | 0@선물 1@콜 2@풋 |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `gubun1` | 수량구분 | Y | String | 1 |  |
| `gubun2` | 전일분구분 | Y | String | 1 |  |
| `cts_time` | CTSTIME | Y | String | 8 |  |
| `cts_idx` | CTSIDX | Y | Number | 4 |  |
| `cnt` | 조회건수 | Y | Object | 4 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2541OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `eitem` | 상품ID | Y | String | 2 |  |
| `sgubun` | 시장구분 | Y | String | 1 |  |
| `cts_time` | CTSTIME | Y | String | 8 |  |
| `tjjcode_08` | 개인투자자코드 | Y | String | 4 |  |
| `ms_08` | 개인매수 | Y | Number | 12 |  |
| `md_08` | 개인매도 | Y | Number | 12 |  |
| `rate_08` | 개인증감 | Y | Number | 12 |  |
| `svolume_08` | 개인순매수 | Y | Number | 12 |  |
| `jjcode_17` | 외국인투자자코드 | Y | String | 4 |  |
| `ms_17` | 외국인매수 | Y | Number | 12 |  |
| `md_17` | 외국인매도 | Y | Number | 12 |  |
| `rate_17` | 외국인증감 | Y | Number | 12 |  |
| `svolume_17` | 외국인순매수 | Y | Number | 12 |  |
| `jjcode_18` | 기관계투자자코드 | Y | String | 4 |  |
| `ms_18` | 기관계매수 | Y | Number | 12 |  |
| `md_18` | 기관계매도 | Y | Number | 12 |  |
| `rate_18` | 기관계증감 | Y | Number | 12 |  |
| `svolume_18` | 기관계순매수 | Y | Number | 12 |  |
| `jjcode_01` | 증권투자자코드 | Y | String | 4 |  |
| `ms_01` | 증권매수 | Y | Number | 12 |  |
| `md_01` | 증권매도 | Y | Number | 12 |  |
| `rate_01` | 증권증감 | Y | Number | 12 |  |
| `svolume_01` | 증권순매수 | Y | Number | 12 |  |
| `jjcode_03` | 투신투자자코드 | Y | String | 4 |  |
| `ms_03` | 투신매수 | Y | Number | 12 |  |
| `md_03` | 투신매도 | Y | Number | 12 |  |
| `rate_03` | 투신증감 | Y | Number | 12 |  |
| `svolume_03` | 투신순매수 | Y | Number | 12 |  |
| `jjcode_04` | 은행투자자코드 | Y | String | 4 |  |
| `ms_04` | 은행매수 | Y | Number | 12 |  |
| `md_04` | 은행매도 | Y | Number | 12 |  |
| `rate_04` | 은행증감 | Y | Number | 12 |  |
| `svolume_04` | 은행순매수 | Y | Number | 12 |  |
| `jjcode_02` | 보험투자자코드 | Y | String | 4 |  |
| `ms_02` | 보험매수 | Y | Number | 12 |  |
| `md_02` | 보험매도 | Y | Number | 12 |  |
| `rate_02` | 보험증감 | Y | Number | 12 |  |
| `svolume_02` | 보험순매수 | Y | Number | 12 |  |
| `jjcode_05` | 종금투자자코드 | Y | String | 4 |  |
| `ms_05` | 종금매수 | Y | Number | 12 |  |
| `md_05` | 종금매도 | Y | Number | 12 |  |
| `rate_05` | 종금증감 | Y | Number | 12 |  |
| `svolume_05` | 종금순매수 | Y | Number | 12 |  |
| `jjcode_06` | 기금투자자코드 | Y | String | 4 |  |
| `ms_06` | 기금매수 | Y | Number | 12 |  |
| `md_06` | 기금매도 | Y | Number | 12 |  |
| `rate_06` | 기금증감 | Y | Number | 12 |  |
| `svolume_06` | 기금순매수 | Y | Number | 12 |  |
| `jjcode_07` | 기타투자자코드 | Y | String | 4 |  |
| `ms_07` | 기타매수 | Y | Number | 12 |  |
| `md_07` | 기타매도 | Y | Number | 12 |  |
| `rate_07` | 기타증감 | Y | Number | 12 |  |
| `svolume_07` | 기타순매수 | Y | Number | 12 |  |
| `jjcode_11` | 국가투자자코드 | Y | String | 4 |  |
| `ms_11` | 국가매수 | Y | Number | 12 |  |
| `md_11` | 국가매도 | Y | Number | 12 |  |
| `rate_11` | 국가증감 | Y | Number | 12 |  |
| `svolume_11` | 국가순매수 | Y | Number | 12 |  |
| `jjcode_00` | 사모펀드코드 | Y | String | 4 |  |
| `ms_00` | 사모펀드매수 | Y | Number | 12 |  |
| `md_00` | 사모펀드매도 | Y | Number | 12 |  |
| `rate_00` | 사모펀드증감 | Y | Number | 12 |  |
| `svolume_00` | 사모펀드순매수 | Y | Number | 12 |  |

**t2541OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 8 |  |
| `sv_08` | 개인순매수 | Y | Number | 12 |  |
| `sv_17` | 외국인순매수 | Y | Number | 12 |  |
| `sv_18` | 기관계순매수 | Y | Number | 12 |  |
| `sv_01` | 증권순매수 | Y | Number | 12 |  |
| `sv_03` | 투신순매수 | Y | Number | 12 |  |
| `sv_04` | 은행순매수 | Y | Number | 12 |  |
| `sv_02` | 보험순매수 | Y | Number | 12 |  |
| `sv_05` | 종금순매수 | Y | Number | 12 |  |
| `sv_06` | 기금순매수 | Y | Number | 12 |  |
| `sv_07` | 기타순매수 | Y | Number | 12 |  |
| `sv_11` | 국가순매수 | Y | Number | 12 |  |
| `sv_00` | 사모펀드순매수 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t2545 · 상품선물투자자매매동향(챠트용)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2545InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `eitem` | 상품ID | Y | String | 2 | 01@KTB 02@5TB 03@LKTB 04@USD 05@JPY 06@EUR 07@GOLD 08@LH 09@MGD |
| `sgubun` | 시장구분 | Y | String | 1 | 0@선물 1@콜 2@풋 |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `nmin` | N분 | Y | Object | 2 |  |
| `cnt` | 조회건수 | Y | Object | 3 |  |
| `bgubun` | 전일분 | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2545OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `eitem` | 상품ID | Y | String | 2 |  |
| `sgubun` | 시장구분 | Y | String | 1 |  |
| `indcode` | 개인투자자코드 | Y | String | 4 |  |
| `forcode` | 외국인투자자코드 | Y | String | 4 |  |
| `syscode` | 기관계투자자코드 | Y | String | 4 |  |
| `stocode` | 증권투자자코드 | Y | String | 4 |  |
| `invcode` | 투신투자자코드 | Y | String | 4 |  |
| `bancode` | 은행투자자코드 | Y | String | 4 |  |
| `inscode` | 보험투자자코드 | Y | String | 4 |  |
| `fincode` | 종금투자자코드 | Y | String | 4 |  |
| `moncode` | 기금투자자코드 | Y | String | 4 |  |
| `etccode` | 기타투자자코드 | Y | String | 4 |  |
| `natcode` | 국가투자자코드 | Y | String | 4 |  |
| `pefcode` | 사모펀드투자자코드 | Y | String | 4 |  |
| `jisucd` | 기준지수코드 | Y | String | 8 |  |
| `jisunm` | 기준지수명 | Y | String | 20 |  |

**t2545OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 일자 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `datetime` | 일자시간 | Y | String | 14 |  |
| `indmsvol` | 개인순매수거래량 | Y | Number | 8 |  |
| `indmsamt` | 개인순매수거래대금 | Y | Number | 12 |  |
| `formsvol` | 외국인순매수거래량 | Y | Number | 8 |  |
| `formsamt` | 외국인순매수거래대금 | Y | Number | 12 |  |
| `sysmsvol` | 기관계순매수거래량 | Y | Number | 8 |  |
| `sysmsamt` | 기관계순매수거래대금 | Y | Number | 12 |  |
| `stomsvol` | 증권순매수거래량 | Y | Number | 8 |  |
| `stomsamt` | 증권순매수거래대금 | Y | Number | 12 |  |
| `invmsvol` | 투신순매수거래량 | Y | Number | 8 |  |
| `invmsamt` | 투신순매수거래대금 | Y | Number | 12 |  |
| `banmsvol` | 은행순매수거래량 | Y | Number | 8 |  |
| `banmsamt` | 은행순매수거래대금 | Y | Number | 12 |  |
| `insmsvol` | 보험순매수거래량 | Y | Number | 8 |  |
| `insmsamt` | 보험순매수거래대금 | Y | Number | 12 |  |
| `finmsvol` | 종금순매수거래량 | Y | Number | 8 |  |
| `finmsamt` | 종금순매수거래대금 | Y | Number | 12 |  |
| `monmsvol` | 기금순매수거래량 | Y | Number | 8 |  |
| `monmsamt` | 기금순매수거래대금 | Y | Number | 12 |  |
| `etcmsvol` | 기타순매수거래량 | Y | Number | 8 |  |
| `etcmsamt` | 기타순매수거래대금 | Y | Number | 12 |  |
| `natmsvol` | 국가순매수거래량 | Y | Number | 8 |  |
| `natmsamt` | 국가순매수거래대금 | Y | Number | 12 |  |
| `pefmsvol` | 사모펀드순매수거래량 | Y | Number | 8 |  |
| `pefmsamt` | 사모펀드순매수거래대금 | Y | Number | 12 |  |
| `upclose` | 기준지수 | Y | Number | 6.2 |  |
| `upcvolume` | 기준체결거래량 | Y | Number | 8 |  |
| `upvolume` | 기준누적거래량 | Y | Number | 12 |  |
| `upvalue` | 기준거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8462 · KRX야간파생 투자자기간별(API용)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8462InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tm_rng` | 시간대(D/N/U) | Y | String | 1 |  |
| `fot_clsf_cd` | 선물옵션구분 | Y | String | 1 | F : 선물 / C : 콜옵션 / P : 풋옵션 / S : 스프레드 |
| `bsc_asts_id` | 기초자산코드 | Y | String | 3 | K2I : KP200선물/옵션 / MKI : 미니KP200선물/옵션 / KQI : 코스닥150선물/옵션 / WKM : 위클리옵션-월 / WKI : 위클리옵션-목 / BM3 : 국채3년선물 / BMA : 국채10년선물 / USD : 미국달러선물 |
| `gubun2` | 수치구분(1:수치2:누적) | Y | String | 1 |  |
| `gubun3` | 단위구분(1:일2:주3:월) | Y | String | 1 |  |
| `from_date` | 시작날짜 | Y | String | 8 |  |
| `to_date` | 종료날짜 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8462OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tm_rng` | 시간대(D/N/U) | Y | String | 1 |  |
| `fot_clsf_cd` | 선물옵션구분 | Y | String | 1 |  |
| `bsc_asts_id` | 기초자산코드 | Y | String | 3 |  |

**t8462OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `date` | 일자 | Y | String | 8 |  |
| `sv_08` | 개인수량 | Y | Number | 12 |  |
| `sv_17` | 외국인수량 | Y | Number | 12 |  |
| `sv_18` | 기관계수량 | Y | Number | 12 |  |
| `sv_01` | 증권수량 | Y | Number | 12 |  |
| `sv_03` | 투신수량 | Y | Number | 12 |  |
| `sv_04` | 은행수량 | Y | Number | 12 |  |
| `sv_02` | 보험수량 | Y | Number | 12 |  |
| `sv_05` | 종금수량 | Y | Number | 12 |  |
| `sv_06` | 기금수량 | Y | Number | 12 |  |
| `sv_07` | 기타수량 | Y | Number | 12 |  |
| `sv_15` | 선물수량 | Y | Number | 12 |  |
| `sv_00` | 사모펀드수량 | Y | Number | 12 |  |
| `sa_08` | 개인금액 | Y | Number | 12 |  |
| `sa_17` | 외국인금액 | Y | Number | 12 |  |
| `sa_18` | 기관계금액 | Y | Number | 12 |  |
| `sa_01` | 증권금액 | Y | Number | 12 |  |
| `sa_03` | 투신금액 | Y | Number | 12 |  |
| `sa_04` | 은행금액 | Y | Number | 12 |  |
| `sa_02` | 보험금액 | Y | Number | 12 |  |
| `sa_05` | 종금금액 | Y | Number | 12 |  |
| `sa_06` | 기금금액 | Y | Number | 12 |  |
| `sa_07` | 기타금액 | Y | Number | 12 |  |
| `sa_15` | 선물금액 | Y | Number | 12 |  |
| `sa_00` | 사모펀드금액 | Y | Number | 12 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |

### t8463 · KRX야간파생 투자자시간대별(API용)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8463InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tm_rng` | 시간대(D/N/U) | Y | String | 1 |  |
| `fot_clsf_cd` | 선물옵션구분 | Y | String | 1 | F : 선물 / C : 콜옵션 / P : 풋옵션 / S : 스프레드 |
| `bsc_asts_id` | 기초자산코드 | Y | String | 3 | K2I : KP200선물/옵션 / MKI : 미니KP200선물/옵션 / KQI : 코스닥150선물/옵션 / WKM : 위클리옵션-월 / WKI : 위클리옵션-목 / BM3 : 국채3년선물 / BMA : 국채10년선물 / USD : 미국달러선물 |
| `cnt` | 조회건수 | Y | Object | 3 |  |
| `bgubun` | 전일분 | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_

**t8463OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |
| `tm_rng` | 시간대(D/N/U) | Y | String | 1 |  |
| `fot_clsf_cd` | 선물옵션구분 | Y | String | 1 |  |
| `indcode` | 개인투자자코드 | Y | String | 4 |  |
| `forcode` | 외국인투자자코드 | Y | String | 4 |  |
| `syscode` | 기관계투자자코드 | Y | String | 4 |  |
| `stocode` | 증권투자자코드 | Y | String | 4 |  |
| `invcode` | 투신투자자코드 | Y | String | 4 |  |
| `bancode` | 은행투자자코드 | Y | String | 4 |  |
| `inscode` | 보험투자자코드 | Y | String | 4 |  |
| `fincode` | 종금투자자코드 | Y | String | 4 |  |
| `moncode` | 기금투자자코드 | Y | String | 4 |  |
| `etccode` | 기타투자자코드 | Y | String | 4 |  |
| `natcode` | 국가투자자코드 | Y | String | 4 |  |
| `pefcode` | 사모펀드투자자코드 | Y | String | 4 |  |

**t8463OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `datetime` | 일자시간 | Y | String | 14 |  |
| `bsc_asts_id` | 기초자산코드 | Y | String | 3 |  |
| `indmsvol` | 개인순매수거래량 | Y | Number | 8 |  |
| `indmsamt` | 개인순매수거래대금 | Y | Number | 12 |  |
| `formsvol` | 외국인순매수거래량 | Y | Number | 8 |  |
| `formsamt` | 외국인순매수거래대금 | Y | Number | 12 |  |
| `sysmsvol` | 기관계순매수거래량 | Y | Number | 8 |  |
| `sysmsamt` | 기관계순매수거래대금 | Y | Number | 12 |  |
| `stomsvol` | 증권순매수거래량 | Y | Number | 8 |  |
| `stomsamt` | 증권순매수거래대금 | Y | Number | 12 |  |
| `invmsvol` | 투신순매수거래량 | Y | Number | 8 |  |
| `invmsamt` | 투신순매수거래대금 | Y | Number | 12 |  |
| `banmsvol` | 은행순매수거래량 | Y | Number | 8 |  |
| `banmsamt` | 은행순매수거래대금 | Y | Number | 12 |  |
| `insmsvol` | 보험순매수거래량 | Y | Number | 8 |  |
| `insmsamt` | 보험순매수거래대금 | Y | Number | 12 |  |
| `finmsvol` | 종금순매수거래량 | Y | Number | 8 |  |
| `finmsamt` | 종금순매수거래대금 | Y | Number | 12 |  |
| `monmsvol` | 기금순매수거래량 | Y | Number | 8 |  |
| `monmsamt` | 기금순매수거래대금 | Y | Number | 12 |  |
| `etcmsvol` | 기타순매수거래량 | Y | Number | 8 |  |
| `etcmsamt` | 기타순매수거래대금 | Y | Number | 12 |  |
| `natmsvol` | 국가순매수거래량 | Y | Number | 8 |  |
| `natmsamt` | 국가순매수거래대금 | Y | Number | 12 |  |
| `pefmsvol` | 사모펀드순매수거래량 | Y | Number | 8 |  |
| `pefmsamt` | 사모펀드순매수거래대금 | Y | Number | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |


## [선물/옵션] 차트 — `/futureoption/chart` (5 TR)

### t2216 · 선물옵션틱분별체결조회차트  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t2216InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `focode` | 단축코드 | Y | String | 8 |  |
| `cgubun` | 챠트구분 | Y | String | 1 | T:틱차트 / B:분차트 |
| `bgubun` | 분구분 | Y | Object | 3 | 차트구분이 'B'일때만 체크 / 0: 30초 / 0초과 : n분 |
| `cnt` | 조회건수 | Y | Object | 3 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t2216OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `chetime` | 시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 9.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 9.2 |  |
| `open` | 시가 | Y | Number | 9.2 |  |
| `high` | 고가 | Y | Number | 9.2 |  |
| `low` | 저가 | Y | Number | 9.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `openyak` | 미결수량 | Y | Number | 8 |  |
| `openupdn` | 미결증감 | Y | Number | 8 |  |
| `cvolume` | 체결수량 | Y | Number | 8 |  |
| `s_mschecnt` | 매수순간체결건수 | Y | Number | 8 |  |
| `s_mdchecnt` | 매도순간체결건수 | Y | Number | 8 |  |
| `ss_mschecnt` | 순매수순간체결건수 | Y | Number | 8 |  |
| `s_mschevol` | 매수순간체결량 | Y | Number | 12 |  |
| `s_mdchevol` | 매도순간체결량 | Y | Number | 12 |  |
| `ss_mschevol` | 순매수순간체결량 | Y | Number | 12 |  |
| `chdegvol` | 체결강도(거래량) | Y | Number | 8.2 |  |
| `chdegcnt` | 체결강도(건수) | Y | Number | 8.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8464 · 선물옵션차트(틱/n틱)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8464InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `ncnt` | 단위(n틱) | Y | Number | 4 |  |
| `qrycnt` | 요청건수(최대-압축:2000비압축:500) | Y | Number | 4 | 요청건수 / / 압축모듈인 경우 최대 2000건까지 조회가능. / 비압축인 경우 최대 500건까지 조회가능 |
| `nday` | 조회영업일수(0:미사용1>=사용) | Y | String | 1 | 0:미사용 |
| `sdate` | 시작일자 | Y | String | 8 | 기본값 : Space / (edate(필수입력) 기준으로 qrycnt 만큼 조회) / / 조회구간을 설정하여 필터링 하고 싶은 경우 입력 |
| `stime` | 시작시간(현재미사용) | Y | String | 6 |  |
| `edate` | 종료일자 | Y | String | 8 | 처음조회기준일(LE) / 처음조회일 경우 이 값 기준으로 조회 / ("99999999" 혹은 '당일') |
| `etime` | 종료시간(현재미사용) | Y | String | 6 |  |
| `cts_date` | 연속일자 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_date 값으로 설정 |
| `cts_time` | 연속시간 | Y | String | 10 | N:비압축 |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 | N:비압축 모듈 / Y: 압 축 모듈 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8464OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `jisiga` | 전일시가 | Y | Number | 9.2 |  |
| `jihigh` | 전일고가 | Y | Number | 9.2 |  |
| `jilow` | 전일저가 | Y | Number | 9.2 |  |
| `jiclose` | 전일종가 | Y | Number | 9.2 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 9.2 |  |
| `dihigh` | 당일고가 | Y | Number | 9.2 |  |
| `dilow` | 당일저가 | Y | Number | 9.2 |  |
| `diclose` | 당일종가 | Y | Number | 9.2 |  |
| `highend` | 상한가 | Y | Number | 9.2 |  |
| `lowend` | 하한가 | Y | Number | 9.2 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**t8464OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 10 |  |
| `open` | 시가 | Y | Number | 9.2 |  |
| `high` | 고가 | Y | Number | 9.2 |  |
| `low` | 저가 | Y | Number | 9.2 |  |
| `close` | 종가 | Y | Number | 9.2 |  |
| `jdiff_vol` | 거래량 | Y | Number | 12 |  |
| `openyak` | 미결제약정 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8465 · 선물/옵션차트(N분)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8465InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `ncnt` | 단위(n분) | Y | Number | 4 | 0:30초 / 1: 1분 / 2: 2분 / ..... / n: n분 |
| `qrycnt` | 요청건수(최대-압축:2000비압축:500) | Y | Number | 4 | 요청건수 / / 압축모듈인 경우 최대 2000건까지 조회가능. / 비압축인 경우 최대 500건까지 조회가능 |
| `nday` | 조회영업일수(0:미사용1>=사용) | Y | String | 1 | 0:미사용 |
| `sdate` | 시작일자 | Y | String | 8 | 기본값 : Space / (edate(필수입력) 기준으로 qrycnt 만큼 조회) / / 조회구간을 설정하여 필터링 하고 싶은 경우 입력 |
| `stime` | 시작시간(현재미사용) | Y | String | 6 |  |
| `edate` | 종료일자 | Y | String | 8 | 처음조회기준일(LE) / 처음조회일 경우 이 값 기준으로 조회 / ("99999999" 혹은 '당일') |
| `etime` | 종료시간(현재미사용) | Y | String | 6 |  |
| `cts_date` | 연속일자 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_date 값으로 설정 |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 | N:비압축 모듈 / Y: 압 축 모듈 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8465OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `jisiga` | 전일시가 | Y | Number | 9.2 |  |
| `jihigh` | 전일고가 | Y | Number | 9.2 |  |
| `jilow` | 전일저가 | Y | Number | 9.2 |  |
| `jiclose` | 전일종가 | Y | Number | 9.2 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 9.2 |  |
| `dihigh` | 당일고가 | Y | Number | 9.2 |  |
| `dilow` | 당일저가 | Y | Number | 9.2 |  |
| `diclose` | 당일종가 | Y | Number | 9.2 |  |
| `highend` | 상한가 | Y | Number | 9.2 |  |
| `lowend` | 하한가 | Y | Number | 9.2 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**t8465OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 10 |  |
| `open` | 시가 | Y | Number | 9.2 |  |
| `high` | 고가 | Y | Number | 9.2 |  |
| `low` | 저가 | Y | Number | 9.2 |  |
| `close` | 종가 | Y | Number | 9.2 |  |
| `jdiff_vol` | 누적거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `openyak` | 미결제약정 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8466 · 선물/옵션차트(일주월)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8466InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `gubun` | 주기구분(2:일3:주4:월) | Y | String | 1 |  |
| `qrycnt` | 요청건수(최대-압축:2000비압축:500) | Y | Number | 4 | 요청건수 / / 압축모듈인 경우 최대 2000건까지 조회가능. / 비압축인 경우 최대 500건까지 조회가능 |
| `sdate` | 시작일자 | Y | String | 8 | 기본값 : Space / (edate(필수입력) 기준으로 qrycnt 만큼 조회) / / 조회구간을 설정하여 필터링 하고 싶은 경우 입력 |
| `edate` | 종료일자 | Y | String | 8 | 처음조회기준일(LE) / 처음조회일 경우 이 값 기준으로 조회 / ("99999999" 혹은 '당일') |
| `cts_date` | 연속일자 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_date 값으로 설정 |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 | N:비압축 모듈 / Y: 압 축 모듈 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8466OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `jisiga` | 전일시가 | Y | Number | 9.2 |  |
| `jihigh` | 전일고가 | Y | Number | 9.2 |  |
| `jilow` | 전일저가 | Y | Number | 9.2 |  |
| `jiclose` | 전일종가 | Y | Number | 9.2 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 9.2 |  |
| `dihigh` | 당일고가 | Y | Number | 9.2 |  |
| `dilow` | 당일저가 | Y | Number | 9.2 |  |
| `diclose` | 당일종가 | Y | Number | 9.2 |  |
| `highend` | 상한가 | Y | Number | 9.2 |  |
| `lowend` | 하한가 | Y | Number | 9.2 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**t8466OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 9.2 |  |
| `high` | 고가 | Y | Number | 9.2 |  |
| `low` | 저가 | Y | Number | 9.2 |  |
| `close` | 종가 | Y | Number | 9.2 |  |
| `jdiff_vol` | 누적거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `openyak` | 미결제약정 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8461 · KRX야간파생 틱분별조회(API용)  (초당 1)

_요청_

**t8461InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |
| `focode` | 단축코드 | Y | String | 8 |  |
| `cgubun` | 챠트구분 | Y | String | 1 | T:틱차트 / B:분차트 |
| `bgubun` | 분구분 | Y | Object | 3 | 차트구분이 'B'일때만 체크 / 0: 30초 / 0초과 : n분 |
| `cnt` | 조회건수 | Y | Object | 3 |  |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**t8461OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `chetime` | 시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 6.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 6.2 |  |
| `open` | 시가 | Y | Number | 6.2 |  |
| `high` | 고가 | Y | Number | 6.2 |  |
| `low` | 저가 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `cvolume` | 체결수량 | Y | Number | 8 |  |
| `s_mschecnt` | 매수순간체결건수 | Y | Number | 8 |  |
| `s_mdchecnt` | 매도순간체결건수 | Y | Number | 8 |  |
| `ss_mschecnt` | 순매수순간체결건수 | Y | Number | 8 |  |
| `s_mschevol` | 매수순간체결량 | Y | Number | 12 |  |
| `s_mdchevol` | 매도순간체결량 | Y | Number | 12 |  |
| `ss_mschevol` | 순매수순간체결량 | Y | Number | 12 |  |
| `chdegvol` | 체결강도(거래량) | Y | Number | 8.2 |  |
| `chdegcnt` | 체결강도(건수) | Y | Number | 8.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |


## [주식] 투자자 — `/stock/investor` (7 TR)

### t1601 · 투자자별종합  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1601InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun1` | 주식금액수량구분1 | Y | String | 1 | 1:수량 / 2:금액 |
| `gubun2` | 옵션금액수량구분2 | Y | String | 1 | 1:수량 / 2:금액 |
| `gubun3` | 금액단위 | Y | String | 1 | 사용안함 |
| `gubun4` | 선물금액수량구분4 | Y | String | 1 | 1:수량 / 2:금액 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1601OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tjjcode_08` | 개인투자자코드 | Y | String | 4 |  |
| `ms_08` | 개인매수 | Y | Number | 12 |  |
| `md_08` | 개인매도 | Y | Number | 12 |  |
| `rate_08` | 개인증감 | Y | Number | 12 |  |
| `svolume_08` | 개인순매수 | Y | Number | 12 |  |
| `jjcode_17` | 외국인투자자코드 | Y | String | 4 |  |
| `ms_17` | 외국인매수 | Y | Number | 12 |  |
| `md_17` | 외국인매도 | Y | Number | 12 |  |
| `rate_17` | 외국인증감 | Y | Number | 12 |  |
| `svolume_17` | 외국인순매수 | Y | Number | 12 |  |
| `jjcode_18` | 기관계투자자코드 | Y | String | 4 |  |
| `ms_18` | 기관계매수 | Y | Number | 12 |  |
| `md_18` | 기관계매도 | Y | Number | 12 |  |
| `rate_18` | 기관계증감 | Y | Number | 12 |  |
| `svolume_18` | 기관계순매수 | Y | Number | 12 |  |
| `jjcode_01` | 증권투자자코드 | Y | String | 4 |  |
| `ms_01` | 증권매수 | Y | Number | 12 |  |
| `md_01` | 증권매도 | Y | Number | 12 |  |
| `rate_01` | 증권증감 | Y | Number | 12 |  |
| `svolume_01` | 증권순매수 | Y | Number | 12 |  |
| `jjcode_03` | 투신투자자코드 | Y | String | 4 |  |
| `ms_03` | 투신매수 | Y | Number | 12 |  |
| `md_03` | 투신매도 | Y | Number | 12 |  |
| `rate_03` | 투신증감 | Y | Number | 12 |  |
| `svolume_03` | 투신순매수 | Y | Number | 12 |  |
| `jjcode_04` | 은행투자자코드 | Y | String | 4 |  |
| `ms_04` | 은행매수 | Y | Number | 12 |  |
| `md_04` | 은행매도 | Y | Number | 12 |  |
| `rate_04` | 은행증감 | Y | Number | 12 |  |
| `svolume_04` | 은행순매수 | Y | Number | 12 |  |
| `jjcode_02` | 보험투자자코드 | Y | String | 4 |  |
| `ms_02` | 보험매수 | Y | Number | 12 |  |
| `md_02` | 보험매도 | Y | Number | 12 |  |
| `rate_02` | 보험증감 | Y | Number | 12 |  |
| `svolume_02` | 보험순매수 | Y | Number | 12 |  |
| `jjcode_05` | 종금투자자코드 | Y | String | 4 |  |
| `ms_05` | 종금매수 | Y | Number | 12 |  |
| `md_05` | 종금매도 | Y | Number | 12 |  |
| `rate_05` | 종금증감 | Y | Number | 12 |  |
| `svolume_05` | 종금순매수 | Y | Number | 12 |  |
| `jjcode_06` | 기금투자자코드 | Y | String | 4 |  |
| `ms_06` | 기금매수 | Y | Number | 12 |  |
| `md_06` | 기금매도 | Y | Number | 12 |  |
| `rate_06` | 기금증감 | Y | Number | 12 |  |
| `svolume_06` | 기금순매수 | Y | Number | 12 |  |
| `jjcode_11` | 국가투자코드 | Y | String | 4 |  |
| `ms_11` | 국가매수 | Y | Number | 12 |  |
| `md_11` | 국가매도 | Y | Number | 12 |  |
| `rate_11` | 국가증감 | Y | Number | 12 |  |
| `svolume_11` | 국가순매수 | Y | Number | 12 |  |
| `jjcode_07` | 기타투자자코드 | Y | String | 4 |  |
| `ms_07` | 기타매수 | Y | Number | 12 |  |
| `md_07` | 기타매도 | Y | Number | 12 |  |
| `rate_07` | 기타증감 | Y | Number | 12 |  |
| `svolume_07` | 기타순매수 | Y | Number | 12 |  |
| `jjcode_00` | 사모펀드투자자코드 | Y | String | 4 |  |
| `ms_00` | 사모펀드매수 | Y | Number | 12 |  |
| `md_00` | 사모펀드매도 | Y | Number | 12 |  |
| `rate_00` | 사모펀드증감 | Y | Number | 12 |  |
| `svolume_00` | 사모펀드순매수 | Y | Number | 12 |  |

**t1601OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tjjcode_08` | 개인투자자코드 | Y | String | 4 |  |
| `ms_08` | 개인매수 | Y | Number | 12 |  |
| `md_08` | 개인매도 | Y | Number | 12 |  |
| `rate_08` | 개인증감 | Y | Number | 12 |  |
| `svolume_08` | 개인순매수 | Y | Number | 12 |  |
| `jjcode_17` | 외국인투자자코드 | Y | String | 4 |  |
| `ms_17` | 외국인매수 | Y | Number | 12 |  |
| `md_17` | 외국인매도 | Y | Number | 12 |  |
| `rate_17` | 외국인증감 | Y | Number | 12 |  |
| `svolume_17` | 외국인순매수 | Y | Number | 12 |  |
| `jjcode_18` | 기관계투자자코드 | Y | String | 4 |  |
| `ms_18` | 기관계매수 | Y | Number | 12 |  |
| `md_18` | 기관계매도 | Y | Number | 12 |  |
| `rate_18` | 기관계증감 | Y | Number | 12 |  |
| `svolume_18` | 기관계순매수 | Y | Number | 12 |  |
| `jjcode_01` | 증권투자자코드 | Y | String | 4 |  |
| `ms_01` | 증권매수 | Y | Number | 12 |  |
| `md_01` | 증권매도 | Y | Number | 12 |  |
| `rate_01` | 증권증감 | Y | Number | 12 |  |
| `svolume_01` | 증권순매수 | Y | Number | 12 |  |
| `jjcode_03` | 투신투자자코드 | Y | String | 4 |  |
| `ms_03` | 투신매수 | Y | Number | 12 |  |
| `md_03` | 투신매도 | Y | Number | 12 |  |
| `rate_03` | 투신증감 | Y | Number | 12 |  |
| `svolume_03` | 투신순매수 | Y | Number | 12 |  |
| `jjcode_04` | 은행투자자코드 | Y | String | 4 |  |
| `ms_04` | 은행매수 | Y | Number | 12 |  |
| `md_04` | 은행매도 | Y | Number | 12 |  |
| `rate_04` | 은행증감 | Y | Number | 12 |  |
| `svolume_04` | 은행순매수 | Y | Number | 12 |  |
| `jjcode_02` | 보험투자자코드 | Y | String | 4 |  |
| `ms_02` | 보험매수 | Y | Number | 12 |  |
| `md_02` | 보험매도 | Y | Number | 12 |  |
| `rate_02` | 보험증감 | Y | Number | 12 |  |
| `svolume_02` | 보험순매수 | Y | Number | 12 |  |
| `jjcode_05` | 종금투자자코드 | Y | String | 4 |  |
| `ms_05` | 종금매수 | Y | Number | 12 |  |
| `md_05` | 종금매도 | Y | Number | 12 |  |
| `rate_05` | 종금증감 | Y | Number | 12 |  |
| `svolume_05` | 종금순매수 | Y | Number | 12 |  |
| `jjcode_06` | 기금투자자코드 | Y | String | 4 |  |
| `ms_06` | 기금매수 | Y | Number | 12 |  |
| `md_06` | 기금매도 | Y | Number | 12 |  |
| `rate_06` | 기금증감 | Y | Number | 12 |  |
| `svolume_06` | 기금순매수 | Y | Number | 12 |  |
| `jjcode_11` | 국가투자코드 | Y | String | 4 |  |
| `ms_11` | 국가매수 | Y | Number | 12 |  |
| `md_11` | 국가매도 | Y | Number | 12 |  |
| `rate_11` | 국가증감 | Y | Number | 12 |  |
| `svolume_11` | 국가순매수 | Y | Number | 12 |  |
| `jjcode_07` | 기타투자자코드 | Y | String | 4 |  |
| `ms_07` | 기타매수 | Y | Number | 12 |  |
| `md_07` | 기타매도 | Y | Number | 12 |  |
| `rate_07` | 기타증감 | Y | Number | 12 |  |
| `svolume_07` | 기타순매수 | Y | Number | 12 |  |
| `jjcode_00` | 사모펀드투자자코드 | Y | String | 4 |  |
| `ms_00` | 사모펀드매수 | Y | Number | 12 |  |
| `md_00` | 사모펀드매도 | Y | Number | 12 |  |
| `rate_00` | 사모펀드증감 | Y | Number | 12 |  |
| `svolume_00` | 사모펀드순매수 | Y | Number | 12 |  |

**t1601OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tjjcode_08` | 개인투자자코드 | Y | String | 4 |  |
| `ms_08` | 개인매수 | Y | Number | 12 |  |
| `md_08` | 개인매도 | Y | Number | 12 |  |
| `rate_08` | 개인증감 | Y | Number | 12 |  |
| `svolume_08` | 개인순매수 | Y | Number | 12 |  |
| `jjcode_17` | 외국인투자자코드 | Y | String | 4 |  |
| `ms_17` | 외국인매수 | Y | Number | 12 |  |
| `md_17` | 외국인매도 | Y | Number | 12 |  |
| `rate_17` | 외국인증감 | Y | Number | 12 |  |
| `svolume_17` | 외국인순매수 | Y | Number | 12 |  |
| `jjcode_18` | 기관계투자자코드 | Y | String | 4 |  |
| `ms_18` | 기관계매수 | Y | Number | 12 |  |
| `md_18` | 기관계매도 | Y | Number | 12 |  |
| `rate_18` | 기관계증감 | Y | Number | 12 |  |
| `svolume_18` | 기관계순매수 | Y | Number | 12 |  |
| `jjcode_01` | 증권투자자코드 | Y | String | 4 |  |
| `ms_01` | 증권매수 | Y | Number | 12 |  |
| `md_01` | 증권매도 | Y | Number | 12 |  |
| `rate_01` | 증권증감 | Y | Number | 12 |  |
| `svolume_01` | 증권순매수 | Y | Number | 12 |  |
| `jjcode_03` | 투신투자자코드 | Y | String | 4 |  |
| `ms_03` | 투신매수 | Y | Number | 12 |  |
| `md_03` | 투신매도 | Y | Number | 12 |  |
| `rate_03` | 투신증감 | Y | Number | 12 |  |
| `svolume_03` | 투신순매수 | Y | Number | 12 |  |
| `jjcode_04` | 은행투자자코드 | Y | String | 4 |  |
| `ms_04` | 은행매수 | Y | Number | 12 |  |
| `md_04` | 은행매도 | Y | Number | 12 |  |
| `rate_04` | 은행증감 | Y | Number | 12 |  |
| `svolume_04` | 은행순매수 | Y | Number | 12 |  |
| `jjcode_02` | 보험투자자코드 | Y | String | 4 |  |
| `ms_02` | 보험매수 | Y | Number | 12 |  |
| `md_02` | 보험매도 | Y | Number | 12 |  |
| `rate_02` | 보험증감 | Y | Number | 12 |  |
| `svolume_02` | 보험순매수 | Y | Number | 12 |  |
| `jjcode_05` | 종금투자자코드 | Y | String | 4 |  |
| `ms_05` | 종금매수 | Y | Number | 12 |  |
| `md_05` | 종금매도 | Y | Number | 12 |  |
| `rate_05` | 종금증감 | Y | Number | 12 |  |
| `svolume_05` | 종금순매수 | Y | Number | 12 |  |
| `jjcode_06` | 기금투자자코드 | Y | String | 4 |  |
| `ms_06` | 기금매수 | Y | Number | 12 |  |
| `md_06` | 기금매도 | Y | Number | 12 |  |
| `rate_06` | 기금증감 | Y | Number | 12 |  |
| `svolume_06` | 기금순매수 | Y | Number | 12 |  |
| `jjcode_11` | 국가투자코드 | Y | String | 4 |  |
| `ms_11` | 국가매수 | Y | Number | 12 |  |
| `md_11` | 국가매도 | Y | Number | 12 |  |
| `rate_11` | 국가증감 | Y | Number | 12 |  |
| `svolume_11` | 국가순매수 | Y | Number | 12 |  |
| `jjcode_07` | 기타투자자코드 | Y | String | 4 |  |
| `ms_07` | 기타매수 | Y | Number | 12 |  |
| `md_07` | 기타매도 | Y | Number | 12 |  |
| `rate_07` | 기타증감 | Y | Number | 12 |  |
| `svolume_07` | 기타순매수 | Y | Number | 12 |  |
| `jjcode_00` | 사모펀드투자자코드 | Y | String | 4 |  |
| `ms_00` | 사모펀드매수 | Y | Number | 12 |  |
| `md_00` | 사모펀드매도 | Y | Number | 12 |  |
| `rate_00` | 사모펀드증감 | Y | Number | 12 |  |
| `svolume_00` | 사모펀드순매수 | Y | Number | 12 |  |

**t1601OutBlock4**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `tjjcode_08` | 개인투자자코드 | Y | String | 4 |  |
| `ms_08` | 개인매수 | Y | Number | 12 |  |
| `md_08` | 개인매도 | Y | Number | 12 |  |
| `rate_08` | 개인증감 | Y | Number | 12 |  |
| `svolume_08` | 개인순매수 | Y | Number | 12 |  |
| `jjcode_17` | 외국인투자자코드 | Y | String | 4 |  |
| `ms_17` | 외국인매수 | Y | Number | 12 |  |
| `md_17` | 외국인매도 | Y | Number | 12 |  |
| `rate_17` | 외국인증감 | Y | Number | 12 |  |
| `svolume_17` | 외국인순매수 | Y | Number | 12 |  |
| `jjcode_18` | 기관계투자자코드 | Y | String | 4 |  |
| `ms_18` | 기관계매수 | Y | Number | 12 |  |
| `md_18` | 기관계매도 | Y | Number | 12 |  |
| `rate_18` | 기관계증감 | Y | Number | 12 |  |
| `svolume_18` | 기관계순매수 | Y | Number | 12 |  |
| `jjcode_01` | 증권투자자코드 | Y | String | 4 |  |
| `ms_01` | 증권매수 | Y | Number | 12 |  |
| `md_01` | 증권매도 | Y | Number | 12 |  |
| `rate_01` | 증권증감 | Y | Number | 12 |  |
| `svolume_01` | 증권순매수 | Y | Number | 12 |  |
| `jjcode_03` | 투신투자자코드 | Y | String | 4 |  |
| `ms_03` | 투신매수 | Y | Number | 12 |  |
| `md_03` | 투신매도 | Y | Number | 12 |  |
| `rate_03` | 투신증감 | Y | Number | 12 |  |
| `svolume_03` | 투신순매수 | Y | Number | 12 |  |
| `jjcode_04` | 은행투자자코드 | Y | String | 4 |  |
| `ms_04` | 은행매수 | Y | Number | 12 |  |
| `md_04` | 은행매도 | Y | Number | 12 |  |
| `rate_04` | 은행증감 | Y | Number | 12 |  |
| `svolume_04` | 은행순매수 | Y | Number | 12 |  |
| `jjcode_02` | 보험투자자코드 | Y | String | 4 |  |
| `ms_02` | 보험매수 | Y | Number | 12 |  |
| `md_02` | 보험매도 | Y | Number | 12 |  |
| `rate_02` | 보험증감 | Y | Number | 12 |  |
| `svolume_02` | 보험순매수 | Y | Number | 12 |  |
| `jjcode_05` | 종금투자자코드 | Y | String | 4 |  |
| `ms_05` | 종금매수 | Y | Number | 12 |  |
| `md_05` | 종금매도 | Y | Number | 12 |  |
| `rate_05` | 종금증감 | Y | Number | 12 |  |
| `svolume_05` | 종금순매수 | Y | Number | 12 |  |
| `jjcode_06` | 기금투자자코드 | Y | String | 4 |  |
| `ms_06` | 기금매수 | Y | Number | 12 |  |
| `md_06` | 기금매도 | Y | Number | 12 |  |
| `rate_06` | 기금증감 | Y | Number | 12 |  |
| `svolume_06` | 기금순매수 | Y | Number | 12 |  |
| `jjcode_11` | 국가투자코드 | Y | String | 4 |  |
| `ms_11` | 국가매수 | Y | Number | 12 |  |
| `md_11` | 국가매도 | Y | Number | 12 |  |
| `rate_11` | 국가증감 | Y | Number | 12 |  |
| `svolume_11` | 국가순매수 | Y | Number | 12 |  |
| `jjcode_07` | 기타투자자코드 | Y | String | 4 |  |
| `ms_07` | 기타매수 | Y | Number | 12 |  |
| `md_07` | 기타매도 | Y | Number | 12 |  |
| `rate_07` | 기타증감 | Y | Number | 12 |  |
| `svolume_07` | 기타순매수 | Y | Number | 12 |  |
| `jjcode_00` | 사모펀드투자자코드 | Y | String | 4 |  |
| `ms_00` | 사모펀드매수 | Y | Number | 12 |  |
| `md_00` | 사모펀드매도 | Y | Number | 12 |  |
| `rate_00` | 사모펀드증감 | Y | Number | 12 |  |
| `svolume_00` | 사모펀드순매수 | Y | Number | 12 |  |

**t1601OutBlock5**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tjjcode_08` | 개인투자자코드 | Y | String | 4 |  |
| `ms_08` | 개인매수 | Y | Number | 12 |  |
| `md_08` | 개인매도 | Y | Number | 12 |  |
| `rate_08` | 개인증감 | Y | Number | 12 |  |
| `svolume_08` | 개인순매수 | Y | Number | 12 |  |
| `jjcode_17` | 외국인투자자코드 | Y | String | 4 |  |
| `ms_17` | 외국인매수 | Y | Number | 12 |  |
| `md_17` | 외국인매도 | Y | Number | 12 |  |
| `rate_17` | 외국인증감 | Y | Number | 12 |  |
| `svolume_17` | 외국인순매수 | Y | Number | 12 |  |
| `jjcode_18` | 기관계투자자코드 | Y | String | 4 |  |
| `ms_18` | 기관계매수 | Y | Number | 12 |  |
| `md_18` | 기관계매도 | Y | Number | 12 |  |
| `rate_18` | 기관계증감 | Y | Number | 12 |  |
| `svolume_18` | 기관계순매수 | Y | Number | 12 |  |
| `jjcode_01` | 증권투자자코드 | Y | String | 4 |  |
| `ms_01` | 증권매수 | Y | Number | 12 |  |
| `md_01` | 증권매도 | Y | Number | 12 |  |
| `rate_01` | 증권증감 | Y | Number | 12 |  |
| `svolume_01` | 증권순매수 | Y | Number | 12 |  |
| `jjcode_03` | 투신투자자코드 | Y | String | 4 |  |
| `ms_03` | 투신매수 | Y | Number | 12 |  |
| `md_03` | 투신매도 | Y | Number | 12 |  |
| `rate_03` | 투신증감 | Y | Number | 12 |  |
| `svolume_03` | 투신순매수 | Y | Number | 12 |  |
| `jjcode_04` | 은행투자자코드 | Y | String | 4 |  |
| `ms_04` | 은행매수 | Y | Number | 12 |  |
| `md_04` | 은행매도 | Y | Number | 12 |  |
| `rate_04` | 은행증감 | Y | Number | 12 |  |
| `svolume_04` | 은행순매수 | Y | Number | 12 |  |
| `jjcode_02` | 보험투자자코드 | Y | String | 4 |  |
| `ms_02` | 보험매수 | Y | Number | 12 |  |
| `md_02` | 보험매도 | Y | Number | 12 |  |
| `rate_02` | 보험증감 | Y | Number | 12 |  |
| `svolume_02` | 보험순매수 | Y | Number | 12 |  |
| `jjcode_05` | 종금투자자코드 | Y | String | 4 |  |
| `ms_05` | 종금매수 | Y | Number | 12 |  |
| `md_05` | 종금매도 | Y | Number | 12 |  |
| `rate_05` | 종금증감 | Y | Number | 12 |  |
| `svolume_05` | 종금순매수 | Y | Number | 12 |  |
| `jjcode_06` | 기금투자자코드 | Y | String | 4 |  |
| `ms_06` | 기금매수 | Y | Number | 12 |  |
| `md_06` | 기금매도 | Y | Number | 12 |  |
| `rate_06` | 기금증감 | Y | Number | 12 |  |
| `svolume_06` | 기금순매수 | Y | Number | 12 |  |
| `jjcode_11` | 국가투자코드 | Y | String | 4 |  |
| `ms_11` | 국가매수 | Y | Number | 12 |  |
| `md_11` | 국가매도 | Y | Number | 12 |  |
| `rate_11` | 국가증감 | Y | Number | 12 |  |
| `svolume_11` | 국가순매수 | Y | Number | 12 |  |
| `jjcode_07` | 기타투자자코드 | Y | String | 4 |  |
| `ms_07` | 기타매수 | Y | Number | 12 |  |
| `md_07` | 기타매도 | Y | Number | 12 |  |
| `rate_07` | 기타증감 | Y | Number | 12 |  |
| `svolume_07` | 기타순매수 | Y | Number | 12 |  |
| `jjcode_00` | 사모펀드투자자코드 | Y | String | 4 |  |
| `ms_00` | 사모펀드매수 | Y | Number | 12 |  |
| `md_00` | 사모펀드매도 | Y | Number | 12 |  |
| `rate_00` | 사모펀드증감 | Y | Number | 12 |  |
| `svolume_00` | 사모펀드순매수 | Y | Number | 12 |  |

**t1601OutBlock6**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tjjcode_08` | 개인투자자코드 | Y | String | 4 |  |
| `ms_08` | 개인매수 | Y | Number | 12 |  |
| `md_08` | 개인매도 | Y | Number | 12 |  |
| `rate_08` | 개인증감 | Y | Number | 12 |  |
| `svolume_08` | 개인순매수 | Y | Number | 12 |  |
| `jjcode_17` | 외국인투자자코드 | Y | String | 4 |  |
| `ms_17` | 외국인매수 | Y | Number | 12 |  |
| `md_17` | 외국인매도 | Y | Number | 12 |  |
| `rate_17` | 외국인증감 | Y | Number | 12 |  |
| `svolume_17` | 외국인순매수 | Y | Number | 12 |  |
| `jjcode_18` | 기관계투자자코드 | Y | String | 4 |  |
| `ms_18` | 기관계매수 | Y | Number | 12 |  |
| `md_18` | 기관계매도 | Y | Number | 12 |  |
| `rate_18` | 기관계증감 | Y | Number | 12 |  |
| `svolume_18` | 기관계순매수 | Y | Number | 12 |  |
| `jjcode_01` | 증권투자자코드 | Y | String | 4 |  |
| `ms_01` | 증권매수 | Y | Number | 12 |  |
| `md_01` | 증권매도 | Y | Number | 12 |  |
| `rate_01` | 증권증감 | Y | Number | 12 |  |
| `svolume_01` | 증권순매수 | Y | Number | 12 |  |
| `jjcode_03` | 투신투자자코드 | Y | String | 4 |  |
| `ms_03` | 투신매수 | Y | Number | 12 |  |
| `md_03` | 투신매도 | Y | Number | 12 |  |
| `rate_03` | 투신증감 | Y | Number | 12 |  |
| `svolume_03` | 투신순매수 | Y | Number | 12 |  |
| `jjcode_04` | 은행투자자코드 | Y | String | 4 |  |
| `ms_04` | 은행매수 | Y | Number | 12 |  |
| `md_04` | 은행매도 | Y | Number | 12 |  |
| `rate_04` | 은행증감 | Y | Number | 12 |  |
| `svolume_04` | 은행순매수 | Y | Number | 12 |  |
| `jjcode_02` | 보험투자자코드 | Y | String | 4 |  |
| `ms_02` | 보험매수 | Y | Number | 12 |  |
| `md_02` | 보험매도 | Y | Number | 12 |  |
| `rate_02` | 보험증감 | Y | Number | 12 |  |
| `svolume_02` | 보험순매수 | Y | Number | 12 |  |
| `jjcode_05` | 종금투자자코드 | Y | String | 4 |  |
| `ms_05` | 종금매수 | Y | Number | 12 |  |
| `md_05` | 종금매도 | Y | Number | 12 |  |
| `rate_05` | 종금증감 | Y | Number | 12 |  |
| `svolume_05` | 종금순매수 | Y | Number | 12 |  |
| `jjcode_06` | 기금투자자코드 | Y | String | 4 |  |
| `ms_06` | 기금매수 | Y | Number | 12 |  |
| `md_06` | 기금매도 | Y | Number | 12 |  |
| `rate_06` | 기금증감 | Y | Number | 12 |  |
| `svolume_06` | 기금순매수 | Y | Number | 12 |  |
| `jjcode_11` | 국가투자코드 | Y | String | 4 |  |
| `ms_11` | 국가매수 | Y | Number | 12 |  |
| `md_11` | 국가매도 | Y | Number | 12 |  |
| `rate_11` | 국가증감 | Y | Number | 12 |  |
| `svolume_11` | 국가순매수 | Y | Number | 12 |  |
| `jjcode_07` | 기타투자자코드 | Y | String | 4 |  |
| `ms_07` | 기타매수 | Y | Number | 12 |  |
| `md_07` | 기타매도 | Y | Number | 12 |  |
| `rate_07` | 기타증감 | Y | Number | 12 |  |
| `svolume_07` | 기타순매수 | Y | Number | 12 |  |
| `jjcode_00` | 사모펀드투자자코드 | Y | String | 4 |  |
| `ms_00` | 사모펀드매수 | Y | Number | 12 |  |
| `md_00` | 사모펀드매도 | Y | Number | 12 |  |
| `rate_00` | 사모펀드증감 | Y | Number | 12 |  |
| `svolume_00` | 사모펀드순매수 | Y | Number | 12 |  |

### t1602 · 시간대별투자자매매추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1602InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `market` | 시장구분 | Y | String | 1 | 1@코스피 / 2@KP200 / 3@코스닥 / 4@선물 / 5@콜옵션 / 6@풋옵션 / 7@ELW / 8@ETF |
| `upcode` | 업종코드 | Y | String | 3 | 001:코스피 / 101:KP200 / 301:코스닥 / 900:선 물 / 700:콜옵션 / 800:풋옵션 / 550:ELW / 560:ETF |
| `gubun1` | 수량구분 | Y | String | 1 | 1:수량 / 2:금액 |
| `gubun2` | 전일분구분 | Y | String | 1 | 0:금일 / 1:전일 |
| `cts_time` | CTSTIME | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `cts_idx` | CTSIDX | Y | Number | 4 | 사용안함 |
| `cnt` | 조회건수 | Y | Object | 4 |  |
| `gubun3` | 직전대비구분(C:직전대비) | Y | String | 1 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 / |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1602OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_time` | CTSTIME | Y | String | 8 |  |
| `tjjcode_08` | 개인투자자코드 | Y | String | 4 |  |
| `ms_08` | 개인매수 | Y | Number | 12 |  |
| `md_08` | 개인매도 | Y | Number | 12 |  |
| `rate_08` | 개인증감 | Y | Number | 12 |  |
| `svolume_08` | 개인순매수 | Y | Number | 12 |  |
| `jjcode_17` | 외국인투자자코드 | Y | String | 4 |  |
| `ms_17` | 외국인매수 | Y | Number | 12 |  |
| `md_17` | 외국인매도 | Y | Number | 12 |  |
| `rate_17` | 외국인증감 | Y | Number | 12 |  |
| `svolume_17` | 외국인순매수 | Y | Number | 12 |  |
| `jjcode_18` | 기관계투자자코드 | Y | String | 4 |  |
| `ms_18` | 기관계매수 | Y | Number | 12 |  |
| `md_18` | 기관계매도 | Y | Number | 12 |  |
| `rate_18` | 기관계증감 | Y | Number | 12 |  |
| `svolume_18` | 기관계순매수 | Y | Number | 12 |  |
| `jjcode_01` | 증권투자자코드 | Y | String | 4 |  |
| `ms_01` | 증권매수 | Y | Number | 12 |  |
| `md_01` | 증권매도 | Y | Number | 12 |  |
| `rate_01` | 증권증감 | Y | Number | 12 |  |
| `svolume_01` | 증권순매수 | Y | Number | 12 |  |
| `jjcode_03` | 투신투자자코드 | Y | String | 4 |  |
| `ms_03` | 투신매수 | Y | Number | 12 |  |
| `md_03` | 투신매도 | Y | Number | 12 |  |
| `rate_03` | 투신증감 | Y | Number | 12 |  |
| `svolume_03` | 투신순매수 | Y | Number | 12 |  |
| `jjcode_04` | 은행투자자코드 | Y | String | 4 |  |
| `ms_04` | 은행매수 | Y | Number | 12 |  |
| `md_04` | 은행매도 | Y | Number | 12 |  |
| `rate_04` | 은행증감 | Y | Number | 12 |  |
| `svolume_04` | 은행순매수 | Y | Number | 12 |  |
| `jjcode_02` | 보험투자자코드 | Y | String | 4 |  |
| `ms_02` | 보험매수 | Y | Number | 12 |  |
| `md_02` | 보험매도 | Y | Number | 12 |  |
| `rate_02` | 보험증감 | Y | Number | 12 |  |
| `svolume_02` | 보험순매수 | Y | Number | 12 |  |
| `jjcode_05` | 종금투자자코드 | Y | String | 4 |  |
| `ms_05` | 종금매수 | Y | Number | 12 |  |
| `md_05` | 종금매도 | Y | Number | 12 |  |
| `rate_05` | 종금증감 | Y | Number | 12 |  |
| `svolume_05` | 종금순매수 | Y | Number | 12 |  |
| `jjcode_06` | 기금투자자코드 | Y | String | 4 |  |
| `ms_06` | 기금매수 | Y | Number | 12 |  |
| `md_06` | 기금매도 | Y | Number | 12 |  |
| `rate_06` | 기금증감 | Y | Number | 12 |  |
| `svolume_06` | 기금순매수 | Y | Number | 12 |  |
| `jjcode_07` | 기타투자자코드 | Y | String | 4 |  |
| `ms_07` | 기타매수 | Y | Number | 12 |  |
| `md_07` | 기타매도 | Y | Number | 12 |  |
| `rate_07` | 기타증감 | Y | Number | 12 |  |
| `svolume_07` | 기타순매수 | Y | Number | 12 |  |
| `jjcode_11` | 국가투자자코드 | Y | String | 4 |  |
| `ms_11` | 국가매수 | Y | Number | 12 |  |
| `md_11` | 국가매도 | Y | Number | 12 |  |
| `rate_11` | 국가증감 | Y | Number | 12 |  |
| `svolume_11` | 국가순매수 | Y | Number | 12 |  |
| `jjcode_00` | 사모펀드코드 | Y | String | 4 |  |
| `ms_00` | 사모펀드매수 | Y | Number | 12 |  |
| `md_00` | 사모펀드매도 | Y | Number | 12 |  |
| `rate_00` | 사모펀드증감 | Y | Number | 12 |  |
| `svolume_00` | 사모펀드순매수 | Y | Number | 12 |  |
| `ex_upcode` | 거래소별업종코드 | Y | String | 4 |  |

**t1602OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 8 |  |
| `sv_08` | 개인순매수 | Y | Number | 12 |  |
| `sv_17` | 외국인순매수 | Y | Number | 12 |  |
| `sv_18` | 기관계순매수 | Y | Number | 12 |  |
| `sv_01` | 증권순매수 | Y | Number | 12 |  |
| `sv_03` | 투신순매수 | Y | Number | 12 |  |
| `sv_04` | 은행순매수 | Y | Number | 12 |  |
| `sv_02` | 보험순매수 | Y | Number | 12 |  |
| `sv_05` | 종금순매수 | Y | Number | 12 |  |
| `sv_06` | 기금순매수 | Y | Number | 12 |  |
| `sv_07` | 기타순매수 | Y | Number | 12 |  |
| `sv_11` | 국가순매수 | Y | Number | 12 |  |
| `sv_00` | 사모펀드순매수 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1603 · 시간대별투자자매매추이상세  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1603InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `market` | 시장구분 | Y | String | 1 | 1:코스피 / 2:코스닥 / 3:선물 / 4:콜옵션 / 5:풋옵션 / 6:ELW / 7:ETF |
| `gubun1` | 투자자구분 | Y | String | 1 | 1:개인 / 2:외인 / 3:기관계 / 4:증권 / 5:투신 / 6:은행 / 7:보험 / 8:종금 / 9:기금 / A:국가 / B:기타 / C:사모펀드 |
| `gubun2` | 전일분구분 | Y | String | 1 | 0:당일 / 1:전일 |
| `cts_time` | CTSTIME | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `cts_idx` | CTSIDX | Y | Number | 4 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_idx 값으로 설정 |
| `cnt` | 조회건수 | Y | Object | 3 | 020 |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1603OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_idx` | CTSIDX | Y | Number | 4 |  |
| `cts_time` | CTSTIME | Y | String | 8 |  |
| `ex_upcode` | 거래소별업종코드 | Y | String | 4 |  |

**t1603OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 8 |  |
| `tjjcode` | 투자자구분 | Y | String | 4 |  |
| `msvolume` | 매수수량 | Y | Number | 8 |  |
| `mdvolume` | 매도수량 | Y | Number | 8 |  |
| `msvalue` | 매수금액 | Y | Number | 12 |  |
| `mdvalue` | 매도금액 | Y | Number | 12 |  |
| `svolume` | 순매수수량 | Y | Number | 8 |  |
| `svalue` | 순매수금액 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1615 · 투자자매매종합1  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1615InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun1` | 주식구분 | Y | String | 1 | 1:수량 / 2:금액 |
| `gubun2` | 옵션구분 | Y | String | 1 | 1:수량 / 2:금액 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1615OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dwvolume` | 위탁매도수량 | Y | Number | 12 |  |
| `dwvalue` | 위탁매도금액 | Y | Number | 12 |  |
| `djvolume` | 자기매도수량 | Y | Number | 12 |  |
| `djvalue` | 자기매도금액 | Y | Number | 12 |  |
| `sum_volume` | 합계수량 | Y | Number | 12 |  |
| `sum_value` | 합계금액 | Y | Number | 12 |  |

**t1615OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 시장명 | Y | String | 20 |  |
| `sv_08` | 개인 | Y | Number | 12 |  |
| `sv_17` | 외국인 | Y | Number | 12 |  |
| `sv_18` | 기관계 | Y | Number | 12 |  |
| `sv_07` | 증권 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1617 · 투자자매매종합2  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1617InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun1` | 시장구분 | Y | String | 1 | 1:코스피 / 2:코스닥 / 3:선물 / 4:콜옵션 / 5:풋옵션 / 6:주식선물 / 7:변동성 / 8:M선물 / 9:M콜옵션 / 0:M풋옵션 |
| `gubun2` | 수량금액구분(1:수량2:금액) | Y | String | 1 |  |
| `gubun3` | 일자구분(1:시간대별2:일별) | Y | String | 1 |  |
| `cts_date` | CTSDATE(연속키값-일자) | Y | String | 8 |  |
| `cts_time` | CTSTIME(연속키값-시간) | Y | String | 8 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1617OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_date` | CTSDATE | Y | String | 8 |  |
| `cts_time` | CTSTIME | Y | String | 8 |  |
| `ms_08` | 개인매수 | Y | Number | 12 |  |
| `md_08` | 개인매도 | Y | Number | 12 |  |
| `sv_08` | 개인순매수 | Y | Number | 12 |  |
| `ms_17` | 외국인매수 | Y | Number | 12 |  |
| `md_17` | 외국인매도 | Y | Number | 12 |  |
| `sv_17` | 외국인순매수 | Y | Number | 12 |  |
| `ms_18` | 기관계매수 | Y | Number | 12 |  |
| `md_18` | 기관계매도 | Y | Number | 12 |  |
| `sv_18` | 기관계순매수 | Y | Number | 12 |  |
| `ms_01` | 증권매수 | Y | Number | 12 |  |
| `md_01` | 증권매도 | Y | Number | 12 |  |
| `sv_01` | 증권순매수 | Y | Number | 12 |  |

**t1617OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 8 |  |
| `sv_08` | 개인 | Y | Number | 12 |  |
| `sv_17` | 외국인 | Y | Number | 12 |  |
| `sv_18` | 기관계 | Y | Number | 12 |  |
| `sv_01` | 증권 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1621 · 업종별분별투자자매매동향(챠트용)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1621InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `nmin` | N분 | Y | Object | 2 |  |
| `cnt` | 조회건수 | Y | Object | 3 |  |
| `bgubun` | 전일분 | Y | String | 1 | 0:당일 / 1:전일 |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1621OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `indcode` | 개인투자자코드 | Y | String | 4 |  |
| `forcode` | 외국인투자자코드 | Y | String | 4 |  |
| `syscode` | 기관계투자자코드 | Y | String | 4 |  |
| `stocode` | 증권투자자코드 | Y | String | 4 |  |
| `invcode` | 투신투자자코드 | Y | String | 4 |  |
| `bancode` | 은행투자자코드 | Y | String | 4 |  |
| `inscode` | 보험투자자코드 | Y | String | 4 |  |
| `fincode` | 종금투자자코드 | Y | String | 4 |  |
| `moncode` | 기금투자자코드 | Y | String | 4 |  |
| `etccode` | 기타투자자코드 | Y | String | 4 |  |
| `natcode` | 국가투자자코드 | Y | String | 4 |  |
| `pefcode` | 사모펀드투자자코드 | Y | String | 4 |  |
| `jisucd` | 기준지수코드 | Y | String | 8 |  |
| `jisunm` | 기준지수명 | Y | String | 20 |  |
| `ex_upcode` | 거래소별업종코드 | Y | String | 4 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |

**t1621OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `datetime` | 일자시간 | Y | String | 14 |  |
| `indmsvol` | 개인순매수거래량 | Y | Number | 8 |  |
| `indmsamt` | 개인순매수거래대금 | Y | Number | 12 |  |
| `formsvol` | 외국인순매수거래량 | Y | Number | 8 |  |
| `formsamt` | 외국인순매수거래대금 | Y | Number | 12 |  |
| `sysmsvol` | 기관계순매수거래량 | Y | Number | 8 |  |
| `sysmsamt` | 기관계순매수거래대금 | Y | Number | 12 |  |
| `stomsvol` | 증권순매수거래량 | Y | Number | 8 |  |
| `stomsamt` | 증권순매수거래대금 | Y | Number | 12 |  |
| `invmsvol` | 투신순매수거래량 | Y | Number | 8 |  |
| `invmsamt` | 투신순매수거래대금 | Y | Number | 12 |  |
| `banmsvol` | 은행순매수거래량 | Y | Number | 8 |  |
| `banmsamt` | 은행순매수거래대금 | Y | Number | 12 |  |
| `insmsvol` | 보험순매수거래량 | Y | Number | 8 |  |
| `insmsamt` | 보험순매수거래대금 | Y | Number | 12 |  |
| `finmsvol` | 종금순매수거래량 | Y | Number | 8 |  |
| `finmsamt` | 종금순매수거래대금 | Y | Number | 12 |  |
| `monmsvol` | 기금순매수거래량 | Y | Number | 8 |  |
| `monmsamt` | 기금순매수거래대금 | Y | Number | 12 |  |
| `etcmsvol` | 기타순매수거래량 | Y | Number | 8 |  |
| `etcmsamt` | 기타순매수거래대금 | Y | Number | 12 |  |
| `natmsvol` | 국가순매수거래량 | Y | Number | 8 |  |
| `natmsamt` | 국가순매수거래대금 | Y | Number | 12 |  |
| `pefmsvol` | 사모펀드순매수거래량 | Y | Number | 8 |  |
| `pefmsamt` | 사모펀드순매수거래대금 | Y | Number | 12 |  |
| `upclose` | 기준지수 | Y | Number | 6.2 |  |
| `upcvolume` | 기준체결거래량 | Y | Number | 8 |  |
| `upvolume` | 기준누적거래량 | Y | Number | 12 |  |
| `upvalue` | 기준거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1664 · 투자자매매종합(챠트)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1664InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mgubun` | 시장구분 | Y | String | 1 | 1@코스피 / 2@코스닥 / 3@선 물 / 4@콜옵션 / 5@풋옵션 |
| `vagubun` | 금액수량구분 | Y | String | 1 | 1:수량 / 2:금액 |
| `bdgubun` | 시간일별구분 | Y | String | 1 | 1:시간별 / 2:일별 |
| `cnt` | 조회건수 | Y | Object | 3 |  |
| `exchgubun` | 거래소구분코드 | Y | String | 1 | K: KRX / N: NXT / U:통합 / 그외 입력값은 KRX로 처리 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1664OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dt` | 일자시간 | Y | String | 8 |  |
| `tjj01` | 증권순매수 | Y | Number | 12 |  |
| `tjj02` | 보험순매수 | Y | Number | 12 |  |
| `tjj03` | 투신순매수 | Y | Number | 12 |  |
| `tjj04` | 은행순매수 | Y | Number | 12 |  |
| `tjj05` | 종금순매수 | Y | Number | 12 |  |
| `tjj06` | 기금순매수 | Y | Number | 12 |  |
| `tjj07` | 기타순매수 | Y | Number | 12 |  |
| `tjj08` | 개인순매수 | Y | Number | 12 |  |
| `tjj17` | 외국인순매수 | Y | Number | 12 |  |
| `tjj18` | 기관순매수 | Y | Number | 12 |  |
| `cha` | 차익순매수 | Y | Number | 12 |  |
| `bicha` | 비차익순매수 | Y | Number | 12 |  |
| `totcha` | 종합순매수 | Y | Number | 12 |  |
| `basis` | 베이시스 | Y | Number | 6.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] ELW — `/stock/elw` (20 TR)

### t1950 · ELW현재가(시세)조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1950InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | ELW단축코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1950OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `value` | 누적거래대금 | Y | Number | 12 |  |
| `hname` | 한글명 | Y | String | 40 |  |
| `chetime` | 체결시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결량 | Y | Number | 10 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `recprice` | 기준가 | Y | Number | 8 |  |
| `avg` | 가중평균 | Y | Number | 8 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `jvolume` | 전일동시간거래량 | Y | Number | 12 |  |
| `jnilclose` | 전일종가 | Y | Number | 8 |  |
| `volumechg` | 거래량차 | Y | Number | 12 |  |
| `volumediff` | 거래량차등락율 | Y | Number | 6.2 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `odiff` | 시가등락율 | Y | Number | 6.2 |  |
| `opentime` | 시가시간 | Y | String | 6 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `hdiff` | 고가등락율 | Y | Number | 6.2 |  |
| `hightime` | 고가시간 | Y | String | 6 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `ldiff` | 저가등락율 | Y | Number | 6.2 |  |
| `lowtime` | 저가시간 | Y | String | 6 |  |
| `high52w` | 52최고가 | Y | Number | 8 |  |
| `high52wdiff` | 52최고가등락율 | Y | Number | 6.2 |  |
| `high52wdate` | 52최고가일 | Y | String | 8 |  |
| `low52w` | 52최저가 | Y | Number | 8 |  |
| `low52wdiff` | 52최저가등락율 | Y | Number | 6.2 |  |
| `low52wdate` | 52최저가일 | Y | String | 8 |  |
| `exhratio` | 소진율 | Y | Number | 6.2 |  |
| `listing` | 상장주식수(천) | Y | Number | 12 |  |
| `memedan` | 수량단위 | Y | String | 5 |  |
| `vol` | 회전율 | Y | Number | 6.2 |  |
| `parity` | 패리티 | Y | Number | 8.2 |  |
| `berate` | 손익분기 | Y | Number | 8.2 |  |
| `gearing` | 기어링 | Y | Number | 8.2 |  |
| `elwexec` | 행사가 | Y | Number | 8.2 |  |
| `issueprice` | 발행가 | Y | Number | 8 |  |
| `convrate` | 전환비율 | Y | Number | 12.4 |  |
| `lastdate` | 최종거래일 | Y | String | 8 |  |
| `capt` | 자본지지 | Y | Number | 8.2 |  |
| `egearing` | e.기어링 | Y | Number | 8.2 |  |
| `premium` | 프리미엄 | Y | Number | 8.2 |  |
| `spread` | 스프레드 | Y | Number | 6.2 |  |
| `espread` | 최대스프레드 | Y | Number | 6.2 |  |
| `theoryprice` | 이론가 | Y | Number | 10.2 |  |
| `impv` | 내재변동성 | Y | Number | 6.2 |  |
| `moneyness` | 상태 | Y | String | 1 |  |
| `delt` | 델타 | Y | Number | 8.6 |  |
| `gama` | 감마 | Y | Number | 8.6 |  |
| `vega` | 베가 | Y | Number | 13.6 |  |
| `ceta` | 쎄타 | Y | Number | 13.6 |  |
| `rhox` | 로 | Y | Number | 13.6 |  |
| `bjandatecnt` | 잔존일수 | Y | Number | 4 |  |
| `mmsdate` | 행사개시일 | Y | String | 8 |  |
| `mmedate` | 행사종료일 | Y | String | 8 |  |
| `payday` | 지급일 | Y | String | 8 |  |
| `listdate` | 발행일 | Y | String | 8 |  |
| `lpmem` | LP회원사 | Y | String | 20 |  |
| `lp_holdvol` | LP보유수량 | Y | Number | 12 |  |
| `bcode` | 기초자산코드 | Y | String | 6 |  |
| `bgubun` | 기초자산구분 | Y | String | 1 |  |
| `bprice` | 기초자산현재가 | Y | Number | 8 |  |
| `bsign` | 기초자산전일비구분 | Y | String | 1 |  |
| `bchange` | 기초자산전일비 | Y | Number | 8 |  |
| `bdiff` | 기초자산등락율 | Y | Number | 6.2 |  |
| `bvolume` | 기초자산거래량 | Y | Number | 12 |  |
| `info1` | 락구분 | Y | String | 10 |  |
| `info2` | 관리/급등구분 | Y | String | 10 |  |
| `info3` | 정지/연장구분 | Y | String | 10 |  |
| `info4` | 투자/불성실구분 | Y | String | 12 |  |
| `janginfo` | 장구분 | Y | String | 10 |  |
| `basketgb` | 바스켓구분 | Y | String | 1 |  |
| `basketcnt` | 바스켓갯수 | Y | Number | 3 |  |
| `elwtype` | ELW권리행사방식 | Y | String | 2 |  |
| `settletype` | ELW결제방법 | Y | String | 2 |  |
| `lpord` | LP사주문가능여부 | Y | String | 2 |  |
| `elwdetail` | 권리내용 | Y | String | 100 |  |
| `valuation` | 만기평가가격방식 | Y | String | 100 |  |

**t1950OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `bskcode` | 기초자산코드 | Y | String | 6 |  |
| `bskbno` | 기초자산비율 | Y | Number | 3 |  |
| `bskprice` | 기초자산현재가 | Y | Number | 8 |  |
| `bsksign` | 기초자산전일비구분 | Y | String | 1 |  |
| `bskchange` | 기초자산전일비 | Y | Number | 8 |  |
| `bskdiff` | 기초자산등락율 | Y | Number | 6.2 |  |
| `bskvolume` | 기초자산거래량 | Y | Number | 12 |  |
| `bskjnilclose` | 기초자산전일종가 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1951 · ELW시간대별체결조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1951InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `cvolume` | 특이거래량 | Y | Number | 12 | 체결량 > 특이체결량인 종목 |
| `starttime` | 시작시간 | Y | String | 4 |  |
| `endtime` | 종료시간 | Y | String | 4 |  |
| `cts_time` | 시간CTS | Y | String | 8 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1951OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_time` | 시간CTS | Y | String | 8 |  |

**t1951OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결수량 | Y | Number | 12 |  |
| `chdegree` | 체결강도 | Y | Number | 8.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `mdvolume` | 매도체결수량 | Y | Number | 12 |  |
| `mdchecnt` | 매도체결건수 | Y | Number | 8 |  |
| `msvolume` | 매수체결수량 | Y | Number | 12 |  |
| `mschecnt` | 매수체결건수 | Y | Number | 8 |  |
| `revolume` | 순체결량 | Y | Number | 12 |  |
| `rechecnt` | 순체결건수 | Y | Number | 8 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1954 · ELW일별주가  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1954InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `date` | 날짜 | Y | String | 8 | 사용안함 |
| `cnt` | 건수 | Y | Number | 3 | 조회개수 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1954OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 날짜 | Y | String | 8 |  |
| `bsjgubun` | 기초자산구분 | Y | String | 1 |  |
| `bscode` | 기초자산코드(현물) | Y | String | 6 |  |
| `bjcode` | 기초자산코드(지수) | Y | String | 3 |  |

**t1954OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `close` | 종가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `bsprice` | 기초자산(현물) | Y | Number | 8 |  |
| `bjprice` | 기초자산(지수) | Y | Number | 8.2 |  |
| `bsign` | 전일대비구분 | Y | String | 1 |  |
| `bschange` | 전일대비(현물) | Y | Number | 8 |  |
| `bjchange` | 전일대비(지수) | Y | Number | 8.2 |  |
| `bdiff` | 등락율 | Y | Number | 6.2 |  |
| `bvolume` | 기초자산거래량 | Y | Number | 12 |  |
| `parity` | 패리티 | Y | Number | 6.2 |  |
| `egearing` | e.기어링 | Y | Number | 6.2 |  |
| `premium` | 프리미엄 | Y | Number | 6.2 |  |
| `berate` | 손익분기 | Y | Number | 6.2 |  |
| `capt` | 자본지지 | Y | Number | 6.2 |  |
| `gearing` | 기어링 | Y | Number | 6.2 |  |
| `mness` | Moneyness | Y | String | 1 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1956 · ELW현재가(확정지급액)조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1956InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t1956OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `hname` | 한글명 | Y | String | 40 |  |
| `chetime` | 체결시간 | Y | String | 10 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결량 | Y | Number | 10 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `recprice` | 기준가 | Y | Number | 8 |  |
| `avg` | 가중평균 | Y | Number | 8 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `jvolume` | 전일동시간거래량 | Y | Number | 12 |  |
| `jnilclose` | 전일종가 | Y | Number | 8 |  |
| `volumechg` | 거래량차 | Y | Number | 12 |  |
| `volumediff` | 거래량차등락율 | Y | Number | 6.2 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `odiff` | 시가등락율 | Y | Number | 6.2 |  |
| `opentime` | 시가시간 | Y | String | 6 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `hdiff` | 고가등락율 | Y | Number | 6.2 |  |
| `hightime` | 고가시간 | Y | String | 6 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `ldiff` | 저가등락율 | Y | Number | 6.2 |  |
| `lowtime` | 저가시간 | Y | String | 6 |  |
| `high52w` | 52최고가 | Y | Number | 8 |  |
| `high52wdiff` | 52최고가등락율 | Y | Number | 6.2 |  |
| `high52wdate` | 52최고가일 | Y | String | 8 |  |
| `low52w` | 52최저가 | Y | Number | 8 |  |
| `low52wdiff` | 52최저가등락율 | Y | Number | 6.2 |  |
| `low52wdate` | 52최저가일 | Y | String | 8 |  |
| `exhratio` | 소진율 | Y | Number | 6.2 |  |
| `listing` | 상장주식수(천) | Y | Number | 12 |  |
| `memedan` | 수량단위 | Y | String | 5 |  |
| `vol` | 회전율 | Y | Number | 6.2 |  |
| `parity` | 패리티 | Y | Number | 8.2 |  |
| `berate` | 손익분기 | Y | Number | 8.2 |  |
| `gearing` | 기어링 | Y | Number | 8.2 |  |
| `elwexec` | 행사가 | Y | Number | 8.2 |  |
| `issueprice` | 발행가 | Y | Number | 8 |  |
| `convrate` | 전환비율 | Y | Number | 12.4 |  |
| `lastdate` | 최종거래일 | Y | String | 8 |  |
| `capt` | 자본지지 | Y | Number | 8.2 |  |
| `egearing` | e.기어링 | Y | Number | 8.2 |  |
| `premium` | 프리미엄 | Y | Number | 8.2 |  |
| `spread` | 스프레드 | Y | Number | 6.2 |  |
| `espread` | 최대스프레드 | Y | Number | 6.2 |  |
| `theoryprice` | 이론가 | Y | Number | 10.2 |  |
| `impv` | 내재변동성 | Y | Number | 6.2 |  |
| `moneyness` | 상태 | Y | String | 1 |  |
| `delt` | 델타 | Y | Number | 8.6 |  |
| `gama` | 감마 | Y | Number | 8.6 |  |
| `vega` | 베가 | Y | Number | 13.6 |  |
| `ceta` | 쎄타 | Y | Number | 13.6 |  |
| `rhox` | 로 | Y | Number | 13.6 |  |
| `bjandatecnt` | 잔존일수 | Y | Number | 4 |  |
| `mmsdate` | 행사개시일 | Y | String | 8 |  |
| `mmedate` | 행사종료일 | Y | String | 8 |  |
| `payday` | 지급일 | Y | String | 8 |  |
| `listdate` | 발행일 | Y | String | 8 |  |
| `lpmem` | LP회원사 | Y | String | 20 |  |
| `lp_holdvol` | LP보유수량 | Y | Number | 12 |  |
| `bcode` | 기초자산코드 | Y | String | 6 |  |
| `bgubun` | 기초자산구분 | Y | String | 1 |  |
| `bprice` | 기초자산현재가 | Y | Number | 8 |  |
| `bsign` | 기초자산전일비구분 | Y | String | 1 |  |
| `bchange` | 기초자산전일비 | Y | Number | 8 |  |
| `bdiff` | 기초자산등락율 | Y | Number | 6.2 |  |
| `bvolume` | 기초자산거래량 | Y | Number | 12 |  |
| `info1` | 락구분 | Y | String | 10 |  |
| `info2` | 관리/급등구분 | Y | String | 10 |  |
| `info3` | 정지/연장구분 | Y | String | 10 |  |
| `info4` | 투자/불성실구분 | Y | String | 12 |  |
| `janginfo` | 장구분 | Y | String | 10 |  |
| `basketgb` | 바스켓구분 | Y | String | 1 |  |
| `basketcnt` | 바스켓갯수 | Y | Number | 3 |  |
| `elwtype` | ELW권리행사방식 | Y | String | 2 |  |
| `settletype` | ELW결제방법 | Y | String | 2 |  |
| `lpord` | LP사주문가능여부 | Y | String | 2 |  |
| `elwdetail` | 권리내용 | Y | String | 100 |  |
| `valuation` | 만기평가가격방식 | Y | String | 100 |  |
| `givemoney` | 확정지급액 | Y | Number | 8.3 |  |
| `intrns_wth_p2` | 내재가치 | Y | Number | 6.2 | 2026.01.15 16시 이후 적용예정 |

**t1956OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `bskcode` | 기초자산코드 | Y | String | 6 |  |
| `bskbno` | 기초자산비율 | Y | Number | 3 |  |
| `bskprice` | 기초자산현재가 | Y | Number | 8 |  |
| `bsksign` | 기초자산전일비구분 | Y | String | 1 |  |
| `bskchange` | 기초자산전일비 | Y | Number | 8 |  |
| `bskdiff` | 기초자산등락율 | Y | Number | 6.2 |  |
| `bskvolume` | 기초자산거래량 | Y | Number | 12 |  |
| `bskjnilclose` | 기초자산전일종가 | Y | Number | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1958 · ELW종목비교  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1958InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode1` | 종목코드1 | Y | String | 6 |  |
| `shcode2` | 종목코드2 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1958OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 40 |  |
| `item1` | 기초자산 | Y | String | 12 |  |
| `issuernmk` | 발행사 | Y | String | 40 |  |
| `elwopt` | 콜풋구분 | Y | String | 2 |  |
| `elwtype` | 행사방식 | Y | String | 2 |  |
| `settletype` | 결제방법 | Y | String | 2 |  |
| `elwexec` | 행사가 | Y | Number | 8.2 |  |
| `convrate` | 전환비율 | Y | Number | 12.4 |  |
| `listing` | 발행수량 | Y | Number | 12 |  |
| `mmsdate` | 행사개시일 | Y | String | 8 |  |
| `lastdate` | 최종거래일 | Y | String | 8 |  |
| `nofdays` | 거래잔존일수 | Y | Number | 4 |  |
| `payday` | 지급일 | Y | String | 8 |  |
| `parity` | 패리티 | Y | Number | 6.2 |  |
| `premium` | 프리미엄 | Y | Number | 6.2 |  |
| `berate` | 손익분기 | Y | Number | 6.2 |  |
| `capt` | 자본지지 | Y | Number | 6.2 |  |
| `gearing` | 기어링 | Y | Number | 6.2 |  |
| `egearing` | e.기어링 | Y | Number | 6.2 |  |
| `price` | 가격 | Y | Number | 8 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |

**t1958OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 종목명 | Y | String | 40 |  |
| `item1` | 기초자산 | Y | String | 12 |  |
| `issuernmk` | 발행사 | Y | String | 40 |  |
| `elwopt` | 콜풋구분 | Y | String | 2 |  |
| `elwtype` | 행사방식 | Y | String | 2 |  |
| `settletype` | 결제방법 | Y | String | 2 |  |
| `elwexec` | 행사가 | Y | Number | 8.2 |  |
| `convrate` | 전환비율 | Y | Number | 12.4 |  |
| `listing` | 발행수량 | Y | Number | 12 |  |
| `mmsdate` | 행사개시일 | Y | String | 8 |  |
| `lastdate` | 최종거래일 | Y | String | 8 |  |
| `nofdays` | 거래잔존일수 | Y | Number | 4 |  |
| `payday` | 지급일 | Y | String | 8 |  |
| `parity` | 패리티 | Y | Number | 6.2 |  |
| `premium` | 프리미엄 | Y | Number | 6.2 |  |
| `berate` | 손익분기 | Y | Number | 6.2 |  |
| `capt` | 자본지지 | Y | Number | 6.2 |  |
| `gearing` | 기어링 | Y | Number | 6.2 |  |
| `egearing` | e.기어링 | Y | Number | 6.2 |  |
| `price` | 가격 | Y | Number | 8 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |

**t1958OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `hnamecmp` | 종목명비교 | Y | String | 6 |  |
| `item1cmp` | 기초자산비교 | Y | String | 6 |  |
| `issuernmkcmp` | 발행사비교 | Y | String | 6 |  |
| `elwoptcmp` | 콜풋구분비교 | Y | String | 6 |  |
| `elwtypecmp` | 행사방식비교 | Y | String | 6 |  |
| `settlecmp` | 결제방법비교 | Y | String | 6 |  |
| `elwexeccmp` | 행사가비교 | Y | Number | 8.2 |  |
| `convcmp` | 전환비율비교 | Y | Number | 12.4 |  |
| `listingcmp` | 발행수량비교 | Y | Number | 12 |  |
| `mmsdatecmp` | 행사개시일비교 | Y | String | 6 |  |
| `lastdatecmp` | 최종거래일비교 | Y | String | 6 |  |
| `nofdayscmp` | 거래잔존일수비교 | Y | String | 6 |  |
| `paydaycmp` | 지급일비교 | Y | String | 6 |  |
| `paritycmp` | 패리티비교 | Y | Number | 6.2 |  |
| `premiumcmp` | 프리미엄비교 | Y | Number | 6.2 |  |
| `beratecmp` | 손익분기비교 | Y | Number | 6.2 |  |
| `captcmp` | 자본지지비교 | Y | Number | 6.2 |  |
| `gearingcmp` | 기어링비교 | Y | Number | 6.2 |  |
| `egearingcmp` | e.기어링비교 | Y | Number | 6.2 |  |
| `pricecmp` | 가격비교 | Y | Number | 8 |  |
| `volumecmp` | 거래량비교 | Y | Number | 12 |  |
| `diffcmp` | 등락율비교 | Y | Number | 6.2 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1959 · LP대상종목정보조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1959InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1959OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `hname` | 종목명 | Y | String | 40 |  |
| `price` | 현재가 | Y | String | 12 |  |
| `sign` | 부호 | Y | String | 1 |  |
| `change` | 대비 | Y | String | 12 |  |
| `rate` | 등락율 | Y | Number | 5.2 |  |
| `volume` | 누적거래량 | Y | String | 12 |  |
| `value` | 누적거래대금 | Y | String | 12 |  |
| `lp_gb` | LP주문가능여부 | Y | String | 4 |  |
| `lp_mem_nm1` | LP회원사명1 | Y | String | 20 |  |
| `lp_mem_nm2` | LP회원사명2 | Y | String | 20 |  |
| `lp_mem_nm3` | LP회원사명3 | Y | String | 20 |  |
| `lp_mem_nm4` | LP회원사명4 | Y | String | 20 |  |
| `lp_mem_nm5` | LP회원사명5 | Y | String | 20 |  |
| `lp_min_qty` | LP최소호가수량 | Y | String | 10 |  |
| `lp_st_date` | LP시작일 | Y | String | 8 |  |
| `lp_end_date` | LP종료일 | Y | String | 8 |  |
| `lp_spread` | LP스프레드 | Y | Number | 5.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1960 · ELW등락율상위  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1960InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 상승하락(0:상승1:하락) | Y | String | 1 | 0:상승율 1:하락율 |
| `ggubun` | 권리유형구분(00:EX01:콜02:풋'':전체) | Y | String | 2 | @콜/풋/EX 01@콜 02@풋 00@EX |
| `itemcode` | 기초자산종목 | Y | String | 12 | 기초자산 종목코드 - 스페이스:전체 - basket:BASKET 기초자산 종목 - 종목코드(12자리 표준코드) |
| `lastdate` | 조회만기일 | Y | String | 8 | YYYYMM 스페이스:전체 |
| `exgubun` | 대상제외 | Y | String | 6 | 1번째Byte > '0' : 결제제외 - 현금결제 2번째Byte > '0' : 결제제외 - 실물결제 3번재Byte > '0' : 권리행사방식- 유럽형 제외 4번째Byte > '0' : 권리행사방식- 미국형 제외 5번째Byte 1 : 비표준형 제외 2 : 표준형 제외 3 : 비표준형, 표준형 제외 4 : 디지털형 제외 5 : 비표준형, 디지털형 제외 6 : 표준형, 디지털형 제외 7 : 비표준형, 표준형 디지털형 제외 6번째Byte > '0' : Basket종목 제외 |
| `sprice` | 시작가격 | Y | Number | 8 | 현재가 >= sprice |
| `eprice` | 종료가격 | Y | Number | 8 | 현재가 <= eprice |
| `volume` | 거래량 | Y | Number | 12 | 거래량 >= volume |
| `sjanday` | 잔존시작일수 | Y | Number | 8 | 잔존일수 >= sjanday |
| `ejanday` | 잔존종료일수 | Y | Number | 8 | 잔존일수 <= ejanday |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1960OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 |  |

**t1960OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 40 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `elwexec` | 행사가 | Y | Number | 10.2 |  |
| `convrate` | 전환비율 | Y | Number | 12.4 |  |
| `lastdate` | 만기일 | Y | String | 8 |  |
| `itemcode` | 기초자산종목코드 | Y | String | 12 |  |
| `itemshcode` | 기초자산단축코드 | Y | String | 9 |  |
| `itemname` | 기초자산종목명 | Y | String | 20 |  |
| `itemprice` | 기초자산현재가 | Y | String | 10 |  |
| `itemsign` | 기초자산대비구분 | Y | String | 1 |  |
| `itemchange` | 기초자산전일대비 | Y | String | 10 |  |
| `itemdiff` | 기초자산등락율 | Y | Number | 6.2 |  |
| `elwshcode` | ELW종목코드 | Y | String | 6 |  |
| `bepoint` | 손익분기점 | Y | Number | 12.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1961 · ELW거래량상위  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1961InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 당일전일(0:당일1:전일) | Y | String | 1 | 0:당일 1:전일 |
| `ggubun` | 권리유형구분(00:EX01:콜02:풋'':전체) | Y | String | 2 | @콜/풋/EX 01@콜 02@풋 00@EX |
| `itemcode` | 기초자산종목 | Y | String | 12 | 기초자산 표준코드(12자리) |
| `lastdate` | 조회만기일 | Y | String | 8 | YYYYMMDD |
| `exgubun` | 대상제외 | Y | String | 6 | 1번째Byte > '0' : 결제제외 - 현금결제 2번째Byte > '0' : 결제제외 - 실물결제 3번재Byte > '0' : 권리행사방식- 유럽형 제외 4번째Byte > '0' : 권리행사방식- 미국형 제외 5번째Byte 1 : 비표준형 제외 2 : 표준형 제외 3 : 비표준형, 표준형 제외 4 : 디지털형 제외 5 : 비표준형, 디지털형 제외 6 : 표준형, 디지털형 제외 7 : 비표준형, 표준형 디지털형 제외 6번째Byte > '0' : Basket종목 제외 |
| `sprice` | 시작가격 | Y | Number | 8 | 현재가 >= sprice |
| `eprice` | 종료가격 | Y | Number | 8 | 현재가 <= eprice |
| `volume` | 거래량 | Y | Number | 12 | 거래량 >= volume |
| `sjanday` | 잔존시작일수 | Y | Number | 8 | 잔존일수 >= sjanday |
| `ejanday` | 잔존종료일수 | Y | Number | 8 | 잔존일수 <= ejanday |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1961OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 | 연속조회키 연속 조회시 이 값을 InBlock의 idx 필드에 넣어준다. |

**t1961OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 40 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `elwexec` | 행사가 | Y | Number | 10.2 |  |
| `convrate` | 전환비율 | Y | Number | 12.4 |  |
| `lastdate` | 만기일 | Y | String | 8 |  |
| `itemcode` | 기초자산종목코드 | Y | String | 12 |  |
| `itemshcode` | 기초자산단축코드 | Y | String | 9 |  |
| `itemname` | 기초자산종목명 | Y | String | 20 |  |
| `itemprice` | 기초자산현재가 | Y | String | 10 |  |
| `itemsign` | 기초자산대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `itemchange` | 기초자산전일대비 | Y | String | 10 |  |
| `itemdiff` | 기초자산등락율 | Y | Number | 6.2 |  |
| `elwshcode` | ELW종목코드 | Y | String | 6 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1964 · ELW전광판  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1964InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `item` | 기초자산코드 | Y | String | 12 | 0:전체 basket:기초자산이 BASKET 종목 종목코드(12자리 표준코드) |
| `issuercd` | 발행사 | Y | String | 12 | 000000000000:전체 발행사코드(3자리) 002 신한금융투자 033 JP모간 004 대신 005 대우 048 SG 030 삼성 006 신영 012 우리투자증권 003 한국 017 현대 049 미래에셋 035 맥쿼리 024 동양 031 동부 056 하나대투 054 노무라 034 KB 투자 067 BNP 파리바 |
| `lastmonth` | 만기월물 | Y | String | 6 | 전체@000000 |
| `elwopt` | 콜풋구분 | Y | String | 1 | 전체@0 콜@1 풋@2 |
| `atmgubun` | 머니구분 | Y | String | 1 | 전체@0 ATM@1 ITM@2 OTM@3 |
| `elwtype` | 권리행사방식 | Y | String | 2 | 권리전체@00 유럽형@01 미국형@02 |
| `settletype` | 결제방법 | Y | String | 2 | 결제방법전체@00 현금결제@01 실물결제@02 |
| `elwexecgubun` | 행사기초자산구분 | Y | String | 1 | 행사가/기초자산가격 검색 적용 여부(1이면 적용) |
| `fromrat` | 시작비율 | Y | String | 5 | 행사가/기초자산가격 * 100 >= fromrat |
| `torat` | 종료비율 | Y | String | 5 | 행사가/기초자산가격 * 100 <= torat |
| `volume` | 거래량 | Y | String | 12 | 거래량 >= volume |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1964OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | ELW코드 | Y | String | 6 |  |
| `hname` | 종목명 | Y | String | 40 |  |
| `item1` | 기초자산코드 | Y | String | 6 |  |
| `itemnm` | 기초자산명 | Y | String | 20 |  |
| `issuernmk` | 발행사 | Y | String | 40 |  |
| `elwopt` | 콜풋구분 | Y | String | 4 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `elwexec` | 행사가 | Y | Number | 10.2 |  |
| `jandatecnt` | 잔존일수 | Y | Number | 8 |  |
| `convrate` | 전환비율 | Y | Number | 8.4 |  |
| `lastdate` | 최종거래일 | Y | String | 8 |  |
| `mmsdate` | 행사개시일 | Y | String | 8 |  |
| `payday` | 지급일 | Y | String | 8 |  |
| `listing` | 발행수량 | Y | Number | 8 |  |
| `atmgbnm` | 머니구분 | Y | String | 10 |  |
| `parity` | 패리티 | Y | Number | 6.2 |  |
| `preminum` | 프리미엄 | Y | Number | 10.2 |  |
| `spread` | 스프래드 | Y | Number | 3.2 |  |
| `berate` | 손익분기율 | Y | Number | 6.2 |  |
| `capt` | 자본지지율 | Y | Number | 6.2 |  |
| `gearing` | 기어링 | Y | Number | 6.2 |  |
| `egearing` | e기어링 | Y | Number | 6.2 |  |
| `itemprice` | 기초자산현재가 | Y | Number | 8 |  |
| `itemsign` | 기초자산전일대비구분 | Y | String | 1 |  |
| `itemchange` | 기초자산전일대비 | Y | Number | 8 |  |
| `itemdiff` | 기초자산등락율 | Y | Number | 6.2 |  |
| `itemvolume` | 기초자산거래량 | Y | Number | 12 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `theoryprice` | 이론가 | Y | Number | 10.2 |  |
| `lp_rate` | LP보유비율 | Y | Number | 5.2 |  |
| `impv` | 내재변동성 | Y | Number | 6.2 |  |
| `delta` | 델타 | Y | Number | 10.6 |  |
| `theta` | 쎄타 | Y | Number | 10.6 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1966 · ELW거래대금상위  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1966InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 당일전일(0:당일1:전일) | Y | String | 1 | 0:당일 1:전일 |
| `ggubun` | 권리유형구분(00:EX01:콜02:풋'':전체) | Y | String | 2 | @콜/풋/EX 01@콜 02@풋 00@EX |
| `itemcode` | 기초자산종목 | Y | String | 12 | 기초자산 표준코드(12자리) |
| `lastdate` | 조회만기일 | Y | String | 8 | YYYYMMDD |
| `exgubun` | 대상제외 | Y | String | 6 | 1번째Byte > '0' : 결제제외 - 현금결제 2번째Byte > '0' : 결제제외 - 실물결제 3번재Byte > '0' : 권리행사방식- 유럽형 제외 4번째Byte > '0' : 권리행사방식- 미국형 제외 5번째Byte 1 : 비표준형 제외 2 : 표준형 제외 3 : 비표준형, 표준형 제외 4 : 디지털형 제외 5 : 비표준형, 디지털형 제외 6 : 표준형, 디지털형 제외 7 : 비표준형, 표준형 디지털형 제외 6번째Byte > '0' : Basket종목 제외 |
| `sprice` | 시작가격 | Y | Number | 8 | 현재가 >= sprice |
| `eprice` | 종료가격 | Y | Number | 8 | 현재가 <= eprice |
| `volume` | 거래량 | Y | Number | 12 | 거래량 >= volume |
| `sjanday` | 잔존시작일수 | Y | Number | 8 | 잔존일수 >= sjanday |
| `ejanday` | 잔존종료일수 | Y | Number | 8 | 잔존일수 <= ejanday |
| `idx` | IDX | Y | Number | 4 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 idx 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1966OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `idx` | IDX | Y | Number | 4 | 연속조회키 연속 조회시 이 값을 InBlock의 idx 필드에 넣어준다. |

**t1966OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 한글명 | Y | String | 40 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `value` | 누적거래대금 | Y | Number | 12 |  |
| `jnilvalue` | 전일거래대금 | Y | Number | 12 |  |
| `elwexec` | 행사가 | Y | Number | 10.2 |  |
| `convrate` | 전환비율 | Y | Number | 12.4 |  |
| `lastdate` | 만기일 | Y | String | 8 |  |
| `itemcode` | 기초자산종목코드 | Y | String | 12 |  |
| `itemshcode` | 기초자산단축코드 | Y | String | 9 |  |
| `itemname` | 기초자산종목명 | Y | String | 20 |  |
| `itemprice` | 기초자산현재가 | Y | String | 10 |  |
| `itemsign` | 기초자산대비구분 | Y | String | 1 | 1:상한 2:상승 3:보합 4:하한 5:하락 |
| `itemchange` | 기초자산전일대비 | Y | String | 10 |  |
| `itemdiff` | 기초자산등락율 | Y | Number | 6.2 |  |
| `elwshcode` | ELW종목코드 | Y | String | 6 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1969 · ELW지표검색  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1969InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `chkitem` | 기초자산chk구분 | Y | String | 1 | 0:기초자산 검색 안함 1:기초자산 검색 |
| `cbitem` | 기초자산코드 | Y | String | 12 | 전체''@000000000000 basket:기초자산이 BASKET 종목 종목코드(12자리 표준코드) |
| `chkissuer` | 발행사chk구분 | Y | String | 1 | 0:발행사 검색 안함 1:발행사 검색 |
| `cbissuer` | 발행사 | Y | String | 12 | 전체''@000000000000 |
| `chkcallput` | 권리chk구분 | Y | String | 1 | 0:권리구분 검색 안함 1:권리구분 검색 |
| `cbcallput` | 권리(call:01.put:02) | Y | String | 2 | 전체@00 콜@01 풋@02 EX@03 |
| `chkexec` | 행사가chk구분 | Y | String | 1 | 0:행사가/기초자산 비교 검색 안함 1:행사가/기초자산 비교 검색 |
| `cbexec` | 행사가(>=:1.<=:2) | Y | String | 1 | >=@1 <=@2 |
| `chktype` | 행사방식chk구분 | Y | String | 1 | 0:행사방식 검색 안함 1:행사방식 검색 |
| `cbtype` | 행사방식 | Y | String | 2 | 전체@00 유럽형@01 미국형@02 기타@03 |
| `chksettle` | 결제방법chk구분 | Y | String | 1 | 0:결제방법 검색 안함 1:결제방법 검색 |
| `cbsettle` | 결제방법 | Y | String | 2 | 전체@00 현금결제@01 실물결제@02 현금+실물@03 |
| `chklast` | 만기chk구분 | Y | String | 1 | 0:만기월 검색 안함 1:만기월 검색 |
| `cblast` | 만기월별 | Y | String | 6 | 전체@000000 |
| `chkelwexec` | 행사가격chk구분 | Y | String | 1 | 0:행사가 검색 안함 1:행사가 검색 |
| `elwexecs` | 행사가이상 | Y | Number | 10.2 | 행사가 >= elwexecs |
| `elwexece` | 행사가이하 | Y | Number | 10.2 | 행사가 <= elwexece |
| `chkvolume` | 거래량chk구분 | Y | String | 1 | 0:거래량 검색 안함 1:거래량 검색 |
| `volumes` | 거래량이상 | Y | Number | 12 | 거래량 >= volumes |
| `volumee` | 거래량이하 | Y | Number | 12 | 거래량 <= volumee |
| `chkrate` | 등락율chk구분 | Y | String | 1 | 0:등락율 검색 안함 1:등락율 검색 |
| `rates` | 등락율이상 | Y | Number | 6.2 | 등락율 >= rates |
| `ratee` | 등락율이하 | Y | Number | 6.2 | 등락율 <= ratee |
| `chkpremium` | 프리미엄chk구분 | Y | String | 1 | 0:프리미엄 검색 안함 1:프리미엄 검색 |
| `premiums` | 프리미엄이상 | Y | Number | 6.2 | 프리미엄 >= premiums |
| `premiume` | 프리미엄이하 | Y | Number | 6.2 | 프리미엄 <= premiume |
| `chkparity` | 패리티chk구분 | Y | String | 1 | 0:패리티 검색 안함 1:패리티 검색 |
| `paritys` | 패리티이상 | Y | Number | 6.2 | 패리티 >= paritys |
| `paritye` | 패리티이하 | Y | Number | 6.2 | 패리티 <= paritye |
| `chkberate` | 손익분기chk구분 | Y | String | 1 | 0:손익분기 검색 안함 1:손익분기 검색 |
| `berates` | 손익분기이상 | Y | Number | 6.2 | 손익분기 >= berates |
| `beratee` | 손익분기이하 | Y | Number | 6.2 | 손익분기 <= beratee |
| `chkcapt` | 자본지지chk구분 | Y | String | 1 | 0:자본지지 검색 안함 1:자본지지 검색 |
| `capts` | 자본지지이상 | Y | Number | 6.2 | 자본지지 >= capts |
| `capte` | 자본지지이하 | Y | Number | 6.2 | 자본지지 <= capts |
| `chkegearing` | e.기어링chk구분 | Y | String | 1 | 0:e.기어링 검색 안함 1:e.기어링 검색 |
| `egearings` | e.기어링이상 | Y | Number | 6.2 | e.기어링 >= egearings |
| `egearinge` | e.기어링이하 | Y | Number | 6.2 | e.기어링 <= egearinge |
| `chkgearing` | 기어링chk구분 | Y | String | 1 | 0:기어링 검색 안함 1:기어링 검색 |
| `gearings` | 기어링이상 | Y | Number | 6.2 | 기어링 >= gearings |
| `gearinge` | 기어링이하 | Y | Number | 6.2 | 기어링 <= gearinge |
| `chkdelta` | 델타chk구분 | Y | String | 1 | 0:델타 검색 안함 1:델타 검색 |
| `deltas` | 델타이상 | Y | Number | 10.6 | 델타 >= deltas |
| `deltae` | 델타이하 | Y | Number | 10.6 | 델타 <= deltae |
| `chktheta` | 쎄타chk구분 | Y | String | 1 | 0:쎄타 검색 안함 1:쎄타 검색 |
| `thetas` | 쎄타이상 | Y | Number | 10.6 | 쎄타 >= thetas |
| `thetae` | 쎄타이하 | Y | Number | 10.6 | 쎄타 <= thetas |
| `chkduedate` | 최종거래일chk구분 | Y | String | 1 | 0:최종거래일 검색 안함 1:최종거래일 검색 |
| `duedates` | 최종거래일이상 | Y | String | 8 | YYYYMMDD 형식 최종거래일 >= duedates |
| `duedatee` | 최종거래일이하 | Y | String | 8 | YYYYMMDD 형식 최종거래일 <= duedatee |
| `onetickgubun` | LP갭1틱 | Y | String | 1 |  |
| `lp_liquidity` | LP유동성공급 | Y | String | 1 |  |
| `chklp_code` | LPchk구분 | Y | String | 1 |  |
| `lp_code` | LP회원사코드 | Y | String | 3 |  |
| `chkkoba` | 조기종료chk구분 | Y | String | 1 |  |
| `cbkoba` | 조기종료(0:전체1:KOBA2:KOBA제외) | Y | String | 1 | 전체@0 조기종료만@1 조기종료제외@2 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1969OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cnt` | 종목갯수 | Y | Number | 4 |  |

**t1969OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 종목명 | Y | String | 40 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `issuernmk` | 발행사 | Y | String | 40 |  |
| `itemcode` | 기초자산코드 | Y | String | 12 |  |
| `cpgubun` | 콜/풋구분 | Y | String | 2 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `elwexec` | 행사가 | Y | Number | 10.2 |  |
| `item` | 기초자산명 | Y | String | 20 |  |
| `bprice` | 기초자산가 | Y | Number | 10.2 |  |
| `bsign` | 기초전일대비구분 | Y | String | 1 |  |
| `bchange` | 기초전일대비 | Y | Number | 10.2 |  |
| `bdiff` | 기초등락율 | Y | Number | 6.2 |  |
| `premium` | 프리미엄 | Y | Number | 6.2 |  |
| `parity` | 패리티 | Y | Number | 6.2 |  |
| `berate` | 손익분기 | Y | Number | 6.2 |  |
| `capt` | 자본지지 | Y | Number | 6.2 |  |
| `egearing` | e.기어링 | Y | Number | 6.2 |  |
| `gearing` | 기어링 | Y | Number | 6.2 |  |
| `lastdate` | 최종거래일 | Y | String | 8 |  |
| `delta` | 델타 | Y | Number | 10.6 |  |
| `theta` | 쎄타 | Y | Number | 10.6 |  |
| `lpname` | LP회원사 | Y | String | 40 |  |
| `lphold` | LP보유율 | Y | Number | 6.2 |  |
| `bjandatecnt` | 잔존일수 | Y | Number | 4 |  |
| `convrate` | 전환비율 | Y | Number | 8.4 |  |
| `tickvalue` | 1틱환산 | Y | Number | 10.2 |  |
| `kasis` | 괴리율 | Y | Number | 6.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1971 · ELW현재가호가조회  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1971InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1971OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 한글명 | Y | String | 40 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `jnilclose` | 전일종가 | Y | Number | 8 |  |
| `offerho1` | 매도호가1 | Y | Number | 8 |  |
| `bidho1` | 매수호가1 | Y | Number | 8 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 12 |  |
| `lp_offerrem1` | LP매도호가수량1 | Y | Number | 12 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 12 |  |
| `lp_bidrem1` | LP매수호가수량1 | Y | Number | 12 |  |
| `preoffercha1` | 직전매도대비수량1 | Y | Number | 12 |  |
| `prebidcha1` | 직전매수대비수량1 | Y | Number | 12 |  |
| `offerho2` | 매도호가2 | Y | Number | 8 |  |
| `bidho2` | 매수호가2 | Y | Number | 8 |  |
| `offerrem2` | 매도호가수량2 | Y | Number | 12 |  |
| `lp_offerrem2` | LP매도호가수량2 | Y | Number | 12 |  |
| `bidrem2` | 매수호가수량2 | Y | Number | 12 |  |
| `lp_bidrem2` | LP매수호가수량2 | Y | Number | 12 |  |
| `preoffercha2` | 직전매도대비수량2 | Y | Number | 12 |  |
| `prebidcha2` | 직전매수대비수량2 | Y | Number | 12 |  |
| `offerho3` | 매도호가3 | Y | Number | 8 |  |
| `bidho3` | 매수호가3 | Y | Number | 8 |  |
| `offerrem3` | 매도호가수량3 | Y | Number | 12 |  |
| `lp_offerrem3` | LP매도호가수량3 | Y | Number | 12 |  |
| `bidrem3` | 매수호가수량3 | Y | Number | 12 |  |
| `lp_bidrem3` | LP매수호가수량3 | Y | Number | 12 |  |
| `preoffercha3` | 직전매도대비수량3 | Y | Number | 12 |  |
| `prebidcha3` | 직전매수대비수량3 | Y | Number | 12 |  |
| `offerho4` | 매도호가4 | Y | Number | 8 |  |
| `bidho4` | 매수호가4 | Y | Number | 8 |  |
| `offerrem4` | 매도호가수량4 | Y | Number | 12 |  |
| `lp_offerrem4` | LP매도호가수량4 | Y | Number | 12 |  |
| `bidrem4` | 매수호가수량4 | Y | Number | 12 |  |
| `lp_bidrem4` | LP매수호가수량4 | Y | Number | 12 |  |
| `preoffercha4` | 직전매도대비수량4 | Y | Number | 12 |  |
| `prebidcha4` | 직전매수대비수량4 | Y | Number | 12 |  |
| `offerho5` | 매도호가5 | Y | Number | 8 |  |
| `bidho5` | 매수호가5 | Y | Number | 8 |  |
| `offerrem5` | 매도호가수량5 | Y | Number | 12 |  |
| `lp_offerrem5` | LP매도호가수량5 | Y | Number | 12 |  |
| `bidrem5` | 매수호가수량5 | Y | Number | 12 |  |
| `lp_bidrem5` | LP매수호가수량5 | Y | Number | 12 |  |
| `preoffercha5` | 직전매도대비수량5 | Y | Number | 12 |  |
| `prebidcha5` | 직전매수대비수량5 | Y | Number | 12 |  |
| `offerho6` | 매도호가6 | Y | Number | 8 |  |
| `bidho6` | 매수호가6 | Y | Number | 8 |  |
| `offerrem6` | 매도호가수량6 | Y | Number | 12 |  |
| `lp_offerrem6` | LP매도호가수량6 | Y | Number | 12 |  |
| `bidrem6` | 매수호가수량6 | Y | Number | 12 |  |
| `lp_bidrem6` | LP매수호가수량6 | Y | Number | 12 |  |
| `preoffercha6` | 직전매도대비수량6 | Y | Number | 12 |  |
| `prebidcha6` | 직전매수대비수량6 | Y | Number | 12 |  |
| `offerho7` | 매도호가7 | Y | Number | 8 |  |
| `bidho7` | 매수호가7 | Y | Number | 8 |  |
| `offerrem7` | 매도호가수량7 | Y | Number | 12 |  |
| `lp_offerrem7` | LP매도호가수량7 | Y | Number | 12 |  |
| `bidrem7` | 매수호가수량7 | Y | Number | 12 |  |
| `lp_bidrem7` | LP매수호가수량7 | Y | Number | 12 |  |
| `preoffercha7` | 직전매도대비수량7 | Y | Number | 12 |  |
| `prebidcha7` | 직전매수대비수량7 | Y | Number | 12 |  |
| `offerho8` | 매도호가8 | Y | Number | 8 |  |
| `bidho8` | 매수호가8 | Y | Number | 8 |  |
| `offerrem8` | 매도호가수량8 | Y | Number | 12 |  |
| `lp_offerrem8` | LP매도호가수량8 | Y | Number | 12 |  |
| `bidrem8` | 매수호가수량8 | Y | Number | 12 |  |
| `lp_bidrem8` | LP매수호가수량8 | Y | Number | 12 |  |
| `preoffercha8` | 직전매도대비수량8 | Y | Number | 12 |  |
| `prebidcha8` | 직전매수대비수량8 | Y | Number | 12 |  |
| `offerho9` | 매도호가9 | Y | Number | 8 |  |
| `bidho9` | 매수호가9 | Y | Number | 8 |  |
| `offerrem9` | 매도호가수량9 | Y | Number | 12 |  |
| `lp_offerrem9` | LP매도호가수량9 | Y | Number | 12 |  |
| `bidrem9` | 매수호가수량9 | Y | Number | 12 |  |
| `lp_bidrem9` | LP매수호가수량9 | Y | Number | 12 |  |
| `preoffercha9` | 직전매도대비수량9 | Y | Number | 12 |  |
| `prebidcha9` | 직전매수대비수량9 | Y | Number | 12 |  |
| `offerho10` | 매도호가10 | Y | Number | 8 |  |
| `bidho10` | 매수호가10 | Y | Number | 8 |  |
| `offerrem10` | 매도호가수량10 | Y | Number | 12 |  |
| `lp_offerrem10` | LP매도호가수량10 | Y | Number | 12 |  |
| `bidrem10` | 매수호가수량10 | Y | Number | 12 |  |
| `lp_bidrem10` | LP매수호가수량10 | Y | Number | 12 |  |
| `preoffercha10` | 직전매도대비수량10 | Y | Number | 12 |  |
| `prebidcha10` | 직전매수대비수량10 | Y | Number | 12 |  |
| `offer` | 매도호가수량합 | Y | Number | 12 |  |
| `bid` | 매수호가수량합 | Y | Number | 12 |  |
| `preoffercha` | 직전매도대비수량합 | Y | Number | 12 |  |
| `prebidcha` | 직전매수대비수량합 | Y | Number | 12 |  |
| `hotime` | 수신시간 | Y | String | 8 |  |
| `yeprice` | 예상체결가격 | Y | Number | 8 |  |
| `yevolume` | 예상체결수량 | Y | Number | 12 |  |
| `yesign` | 예상체결전일구분 | Y | String | 1 |  |
| `yechange` | 예상체결전일대비 | Y | Number | 8 |  |
| `yediff` | 예상체결등락율 | Y | Number | 6.2 |  |
| `tmoffer` | 시간외매도잔량 | Y | Number | 12 |  |
| `tmbid` | 시간외매수잔량 | Y | Number | 12 |  |
| `ho_status` | 동시구분 | Y | String | 1 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `invidx` | ELW권리형태(1:표준2:디지털3:조기종료) | Y | String | 1 | 1:표준 / 2:디지털 / 3:조기종료 |
| `koba_stdprc` | KO베리어 | Y | Number | 12.2 |  |
| `koba_acc_rt` | KO접근도 | Y | Number | 12.2 |  |
| `koba_yn` | KO발생여부(Y/N) | Y | String | 1 | Y:Yes / N:No |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1972 · ELW현재가(거래원)조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1972InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1972OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 한글명 | Y | String | 40 |  |
| `expcode` | 표준코드 | Y | String | 12 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `offerno1` | 매도증권사코드1 | Y | String | 6 |  |
| `bidno1` | 매수증권사코드1 | Y | String | 6 |  |
| `dvol1` | 총매도수량1 | Y | Number | 12 |  |
| `svol1` | 총매수수량1 | Y | Number | 12 |  |
| `dcha1` | 매도증감1 | Y | Number | 12 |  |
| `scha1` | 매수증감1 | Y | Number | 12 |  |
| `ddiff1` | 매도비율1 | Y | Number | 6.2 |  |
| `sdiff1` | 매수비율1 | Y | Number | 6.2 |  |
| `offerno2` | 매도증권사코드2 | Y | String | 6 |  |
| `bidno2` | 매수증권사코드2 | Y | String | 6 |  |
| `dvol2` | 총매도수량2 | Y | Number | 12 |  |
| `svol2` | 총매수수량2 | Y | Number | 12 |  |
| `dcha2` | 매도증감2 | Y | Number | 12 |  |
| `scha2` | 매수증감2 | Y | Number | 12 |  |
| `ddiff2` | 매도비율2 | Y | Number | 6.2 |  |
| `sdiff2` | 매수비율2 | Y | Number | 6.2 |  |
| `offerno3` | 매도증권사코드3 | Y | String | 6 |  |
| `bidno3` | 매수증권사코드3 | Y | String | 6 |  |
| `dvol3` | 총매도수량3 | Y | Number | 12 |  |
| `svol3` | 총매수수량3 | Y | Number | 12 |  |
| `dcha3` | 매도증감3 | Y | Number | 12 |  |
| `scha3` | 매수증감3 | Y | Number | 12 |  |
| `ddiff3` | 매도비율3 | Y | Number | 6.2 |  |
| `sdiff3` | 매수비율3 | Y | Number | 6.2 |  |
| `offerno4` | 매도증권사코드4 | Y | String | 6 |  |
| `bidno4` | 매수증권사코드4 | Y | String | 6 |  |
| `dvol4` | 총매도수량4 | Y | Number | 12 |  |
| `svol4` | 총매수수량4 | Y | Number | 12 |  |
| `dcha4` | 매도증감4 | Y | Number | 12 |  |
| `scha4` | 매수증감4 | Y | Number | 12 |  |
| `ddiff4` | 매도비율4 | Y | Number | 6.2 |  |
| `sdiff4` | 매수비율4 | Y | Number | 6.2 |  |
| `offerno5` | 매도증권사코드5 | Y | String | 6 |  |
| `bidno5` | 매수증권사코드5 | Y | String | 6 |  |
| `dvol5` | 총매도수량5 | Y | Number | 12 |  |
| `svol5` | 총매수수량5 | Y | Number | 12 |  |
| `dcha5` | 매도증감5 | Y | Number | 12 |  |
| `scha5` | 매수증감5 | Y | Number | 12 |  |
| `ddiff5` | 매도비율5 | Y | Number | 6.2 |  |
| `sdiff5` | 매수비율5 | Y | Number | 6.2 |  |
| `fwdvl` | 외국계매도합계수량 | Y | Number | 12 |  |
| `fwsvl` | 외국계매수합계수량 | Y | Number | 12 |  |
| `ftradmdcha` | 외국계매도직전대비 | Y | Number | 12 |  |
| `ftradmscha` | 외국계매수직전대비 | Y | Number | 12 |  |
| `fwddiff` | 외국계매도합계비율 | Y | Number | 6.2 |  |
| `fwsdiff` | 외국계매수합계비율 | Y | Number | 6.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1973 · ELW시간대별예상체결조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1973InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `cts_time` | 시간CTS | Y | String | 8 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 cts_time 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1973OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_time` | 시간CTS | Y | String | 8 |  |

**t1973OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 8 |  |
| `yeprice` | 예상체결가격 | Y | Number | 8 |  |
| `yegubun` | 예상체결구분 | Y | String | 1 |  |
| `jnilysign` | 전일종가대비구분 | Y | String | 1 |  |
| `jnilychange` | 전일종가대비 | Y | Number | 8 |  |
| `yediff` | 예상체결등락율 | Y | Number | 6.2 |  |
| `yevolume` | 예상체결량 | Y | Number | 12 |  |
| `ymdvolume` | 예상매도체결량 | Y | Number | 12 |  |
| `ymsvolume` | 예상매수체결량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1974 · ELW기초자산동일종목  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1974InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1974OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cnt` | 종목갯수 | Y | Number | 4 |  |

**t1974OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `hname` | 종목명 | Y | String | 40 |  |
| `cpgubun` | 콜/풋구분 | Y | String | 2 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1988 · 기초자산리스트조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1988InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mkt_gb` | 시장구분(0:전체1:코스피2:코스닥) | Y | String | 1 | 0:전체 1:코스피 2:코스닥 |
| `chk_price` | 가격설정(0:전체1:조건설정) | Y | String | 1 |  |
| `from_price` | 가격1 | Y | String | 12 |  |
| `to_price` | 가격2 | Y | String | 12 |  |
| `chk_vol` | 거래량설정(0:전체1:조건설정) | Y | String | 1 |  |
| `from_vol` | 거래량1 | Y | String | 12 |  |
| `to_vol` | 거래량2 | Y | String | 12 |  |
| `chk_rate` | 등락율설정(0:전체1:조건설정) | Y | String | 1 |  |
| `from_rate` | 등락율1 | Y | Number | 5.2 |  |
| `to_rate` | 등락율2 | Y | Number | 5.2 |  |
| `chk_amt` | 거래대금설정(0:전체1:조건설정) | Y | String | 1 |  |
| `from_amt` | 거래대금1 | Y | String | 12 |  |
| `to_amt` | 거래대금2 | Y | String | 12 |  |
| `chk_up` | 양봉설정(0:전체1:조건설정) | Y | String | 1 |  |
| `chk_down` | 음봉설정(0:전체1:조건설정) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1988OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `ksp_cnt` | 코스피종목건수 | Y | String | 4 |  |
| `ksd_cnt` | 코스닥종목건수 | Y | String | 4 |  |

**t1988OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `expcode` | 표준코드 | Y | String | 12 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | String | 12 |  |
| `sign` | 부호 | Y | String | 1 |  |
| `change` | 대비 | Y | String | 12 |  |
| `rate` | 등락율 | Y | Number | 5.2 |  |
| `volume` | 누적거래량(주) | Y | String | 12 |  |
| `value` | 누적거래대금(백만) | Y | String | 12 |  |
| `mkt_gb` | 시장구분 | Y | String | 1 |  |
| `jvolume` | 전일동시간대거래량(주) | Y | String | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8431 · ELW종목조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8431InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dummy` | Dummy | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8431OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 40 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `uplmtprice` | 상한가 | Y | Number | 8 |  |
| `dnlmtprice` | 하한가 | Y | Number | 8 |  |
| `jnilclose` | 전일종가 | Y | Number | 8 |  |
| `recprice` | 기준가 | Y | Number | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t9905 · 기초자산리스트조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9905InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dummy` | DUMMY | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9905OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `expcode` | 표준코드 | Y | String | 12 |  |
| `hname` | 종목명 | Y | String | 20 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t9907 · 만기월조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9907InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dummy` | DUMMY | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9907OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `lastym` | 만기월 | Y | String | 6 |  |
| `lastnm` | 만기월명 | Y | String | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t9942 · ELW마스터조회API용  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9942InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dummy` | Dummy | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t9942OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 종목명 | Y | String | 40 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `expcode` | 확장코드 | Y | String | 12 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [주식] 섹터 — `/stock/sector` (5 TR)

### t1531 · 테마별종목  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1531InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tmname` | 테마명 | Y | String | 36 | t8425조회하여 확인 후 입력 |
| `tmcode` | 테마코드 | Y | String | 4 | t8425조회하여 확인 후 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1531OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tmname` | 테마명 | Y | String | 36 |  |
| `avgdiff` | 평균등락율 | Y | Number | 6.2 |  |
| `tmcode` | 테마코드 | Y | String | 4 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1532 · 종목별테마  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1532InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1532OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tmname` | 테마명 | Y | String | 36 |  |
| `avgdiff` | 평균등락율 | Y | Number | 6.2 |  |
| `tmcode` | 테마코드 | Y | String | 4 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1533 · 특이테마  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1533InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 구분 | Y | String | 1 | 1@상승율 상위 2@하락율 상위 3@거래증가율 상위 4@거래증가율 하위 5@상승종목비율 상위 6@상승종목비율 하위 7@기준대비 상승율 상위 8@기준대비 하락율 상위 |
| `chgdate` | 대비일자 | Y | Number | 2 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1533OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `bdate` | 일자 | Y | String | 8 |  |

**t1533OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tmname` | 테마명 | Y | String | 36 |  |
| `totcnt` | 전체 | Y | Number | 4 |  |
| `upcnt` | 상승 | Y | Number | 4 |  |
| `dncnt` | 하락 | Y | Number | 4 |  |
| `uprate` | 상승비율 | Y | Number | 6.2 |  |
| `diff_vol` | 거래증가율 | Y | Number | 10.2 |  |
| `avgdiff` | 평균등락율 | Y | Number | 6.2 |  |
| `chgdiff` | 대비등락율 | Y | Number | 6.2 |  |
| `tmcode` | 테마코드 | Y | String | 4 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1537 · 테마종목별시세조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1537InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tmcode` | 테마코드 | Y | String | 4 | t8425조회하여 확인 후 입력 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1537OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `upcnt` | 상승종목수 | Y | Number | 4 |  |
| `tmcnt` | 테마종목수 | Y | Number | 4 |  |
| `uprate` | 상승종목비율 | Y | Number | 4 |  |
| `tmname` | 테마명 | Y | String | 36 |  |

**t1537OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `jniltime` | 전일동시간 | Y | Number | 9.2 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `yeprice` | 예상체결가 | Y | Number | 8 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `value` | 누적거래대금(단위:백만) | Y | Number | 12 |  |
| `marketcap` | 시가총액(단위:백만) | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8425 · 전체테마  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8425InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `dummy` | Dummy | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8425OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tmname` | 테마명 | Y | String | 36 |  |
| `tmcode` | 테마코드 | Y | String | 4 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [선물/옵션] 계좌 — `/futureoption/accno` (13 TR)

### CFOAQ00600 · 선물옵션 계좌 주문체결내역 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOAQ00600InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `FnoClssCode` | 선물옵션분류코드 | Y | String | 2 | 00@전체 / 11@선물 / 12@옵션 |
| `PrdgrpCode` | 상품군코드 | Y | String | 2 | 00:전체 / 01:주가지수 / 02:개별주식 / 03:가공채권 / 04:통화 / 05:상품 / 06:금리 |
| `PrdtExecTpCode` | 체결구분 | Y | String | 1 | 0:전체 / 1:체결 / 2:미체결 |
| `StnlnSeqTp` | 정렬순서구분 | Y | String | 1 | 3:역순 / 4:정순 |
| `CommdaCode` | 통신매체코드 | Y | String | 2 | 99 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CFOAQ00600OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `FnoClssCode` | 선물옵션분류코드 | Y | String | 2 |  |
| `PrdgrpCode` | 상품군코드 | Y | String | 2 |  |
| `PrdtExecTpCode` | 체결구분 | Y | String | 1 |  |
| `StnlnSeqTp` | 정렬순서구분 | Y | String | 1 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |

**CFOAQ00600OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `FutsOrdQty` | 선물주문수량 | Y | Number | 16 |  |
| `FutsExecQty` | 선물체결수량 | Y | Number | 16 |  |
| `OptOrdQty` | 옵션주문수량 | Y | Number | 16 |  |
| `OptExecQty` | 옵션체결수량 | Y | Number | 16 |  |

**CFOAQ00600OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `OrdDt` | 주문일 | Y | String | 8 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `OrdTime` | 주문시각 | Y | String | 9 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `BnsTpNm` | 매매구분 | Y | String | 10 |  |
| `MrcTpNm` | 정정취소구분명 | Y | String | 10 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 |  |
| `FnoOrdprcPtnNm` | 선물옵션호가유형명 | Y | String | 40 |  |
| `OrdPrc` | 주문가 | Y | Number | 13.2 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OrdTpNm` | 주문구분명 | Y | String | 10 |  |
| `ExecTpNm` | 체결구분명 | Y | String | 10 |  |
| `ExecPrc` | 체결가 | Y | Number | 13.2 |  |
| `ExecQty` | 체결수량 | Y | Number | 16 |  |
| `CtrctTime` | 약정시각 | Y | String | 9 |  |
| `CtrctNo` | 약정번호 | Y | Number | 10 |  |
| `ExecNo` | 체결번호 | Y | Number | 10 |  |
| `BnsplAmt` | 매매손익금액 | Y | Number | 16 |  |
| `UnercQty` | 미체결수량 | Y | Number | 16 |  |
| `UserId` | 사용자ID | Y | String | 16 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `CommdaCodeNm` | 통신매체코드명 | Y | String | 40 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CFOAQ50600 · 선물옵션 계좌잔고 및 평가현황3  (초당 1)

_요청_

**CFOAQ50600InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `OrdDt` | 주문일 | Y | String | 8 |  |
| `BalEvalTp` | 잔고평가구분 | Y | String | 1 | 0@기본설정 / 1@이동평균법 / 2@선입선출법 |
| `FutsPrcEvalTp` | 선물가격평가구분 | Y | String | 1 | 1@당초가 / 2@전일종가 / |
| `LqdtQtyQryTp` | 청산수량조회구분 | Y | String | 1 | 1@청산수량산출 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOAQ50600OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `LqdtQtyQryTp` | 청산수량조회구분 | Y | String | 1 |  |
| `FutsPrcEvalTp` | 선물가격평가구분 | Y | String | 1 |  |
| `BalEvalTp` | 잔고평가구분 | Y | String | 1 |  |
| `OrdDt` | 주문일 | Y | String | 8 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |

**CFOAQ50600OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `EvalRat` | 평가비율 | Y | String | 7.2 |  |
| `BaseEvalAmt` | 기준평가금액 | Y | Number | 16 |  |
| `NetPnlAmt` | 순손익금액 | Y | Number | 16 |  |
| `TotPnlAmt` | 총손익금액 | Y | Number | 16 |  |
| `OptBnsAmt` | 옵션매매금액 | Y | Number | 16 |  |
| `FutsAdjstDfamt` | 선물정산차금 | Y | Number | 16 |  |
| `OptBnsplAmt` | 옵션매매손익금액 | Y | Number | 16 |  |
| `OptEvalAmt` | 옵션평가금액 | Y | Number | 16 |  |
| `OptEvalPnlAmt` | 옵션평가손익금액 | Y | Number | 16 |  |
| `FutsEvalPnlAmt` | 선물평가손익금액 | Y | Number | 16 |  |
| `RcvblOdpnt` | 미수연체료 | Y | Number | 16 |  |
| `RcvblAmt` | 미수금액 | Y | Number | 16 |  |
| `CmsnAmt` | 수수료 | Y | Number | 16 |  |
| `MnyAddMgn` | 현금추가증거금액 | Y | Number | 16 |  |
| `AddMgnTotamt` | 추가증거금총액 | Y | Number | 15 |  |
| `MnyMaintMgn` | 현금유지증거금액 | Y | Number | 16 |  |
| `MtmgnTotamt` | 유지증거금총액 | Y | Number | 15 |  |
| `MnyCsgnMgn` | 현금위탁증거금액 | Y | Number | 16 |  |
| `CsgnMgnTotamt` | 위탁증거금총액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `OrdAbleTotAmt` | 주문가능총금액 | Y | Number | 15 |  |
| `PsnOutAbleSubstAmt` | 인출가능대용금액 | Y | Number | 16 |  |
| `PsnOutAbleCurAmt` | 인출가능현금액 | Y | Number | 16 |  |
| `PsnOutAbleTotAmt` | 인출가능총금액 | Y | Number | 16 |  |
| `FcurrSubstAmt` | 외화대용금액 | Y | Number | 16 |  |
| `DpstgSubst` | 예탁대용 | Y | Number | 16 |  |
| `DpstgMny` | 예탁현금 | Y | Number | 16 |  |
| `DpsamtTotamt` | 예탁금총액 | Y | Number | 16 |  |
| `MnyEvalDpstgAmt` | 현금평가예탁금액 | Y | Number | 15 |  |
| `EvalDpsamtTotamt` | 평가예탁금총액 | Y | Number | 15 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `AcntEvalRat` | 계좌평가비율 | Y | String | 7.2 |  |

**CFOAQ50600OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `FnoIsuNo` | 선물옵션종목번호 | Y | Number | 12 |  |
| `BnsplAmt` | 매매손익금액 | Y | Number | 16 |  |
| `LqdtAbleQty` | 청산가능수량 | Y | Number | 16 |  |
| `EvalRat` | 평가비율 | Y | String | 7.2 |  |
| `EvalPnl` | 평가손익 | Y | Number | 16 |  |
| `EvalAmt` | 평가금액 | Y | Number | 16 |  |
| `FnoCmpPrc` | 선물옵션대비가 | Y | String | 27.8 |  |
| `PnlRat` | 손익율 | Y | String | 18.6 |  |
| `FnoNowPrc` | 선물옵션현재가 | Y | String | 27.8 |  |
| `FnoAvrPrc` | 평균가 | Y | String | 19.8 |  |
| `UnsttQty` | 미결제수량 | Y | Number | 16 |  |
| `BnsTpNm` | 매매구분 | Y | String | 10 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |

### CFOAQ10100 · 선물옵션 주문가능수량조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOAQ10100InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `QryTp` | 조회구분 | Y | String | 1 | 1@일반 / 2@금액 / 3@비율 |
| `OrdAmt` | 주문금액 | Y | Number | 16 |  |
| `RatVal` | 비율값 | Y | Number | 19.8 | 0 |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 | 1@매도 / 2@매수 |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 | 00@지정가 / 03@시장가 / 05@조건부지정가 / 06@최유리지정가 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CFOAQ10100OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `QryTp` | 조회구분 | Y | String | 1 |  |
| `OrdAmt` | 주문금액 | Y | Number | 16 |  |
| `RatVal` | 비율값 | Y | Number | 19.8 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 |  |

**CFOAQ10100OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `QryDt` | 조회일 | Y | String | 8 |  |
| `FnoNowPrc` | 선물옵션현재가 | Y | Number | 27.8 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `NewOrdAbleQty` | 신규주문가능수량 | Y | Number | 16 |  |
| `LqdtOrdAbleQty` | 청산주문가능수량 | Y | Number | 16 |  |
| `UsePreargMgn` | 사용예정증거금액 | Y | Number | 16 |  |
| `UsePreargMnyMgn` | 사용예정현금증거금액 | Y | Number | 16 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CFOBQ10500 · 선물옵션 계좌예탁금증거금조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOBQ10500InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CFOBQ10500OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |

**CFOBQ10500OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `DpsamtTotamt` | 예탁금총액 | Y | Number | 16 |  |
| `Dps` | 예수금 | Y | Number | 16 |  |
| `SubstAmt` | 대용금액 | Y | Number | 16 |  |
| `FilupDpsamtTotamt` | 충당예탁금총액 | Y | Number | 16 |  |
| `FilupDps` | 충당예수금 | Y | Number | 16 |  |
| `FutsPnlAmt` | 선물손익금액 | Y | Number | 16 |  |
| `WthdwAbleAmt` | 인출가능금액 | Y | Number | 16 |  |
| `PsnOutAbleCurAmt` | 인출가능현금액 | Y | Number | 16 |  |
| `PsnOutAbleSubstAmt` | 인출가능대용금액 | Y | Number | 16 |  |
| `Mgn` | 증거금액 | Y | Number | 16 |  |
| `MnyMgn` | 현금증거금액 | Y | Number | 16 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `AddMgn` | 추가증거금액 | Y | Number | 16 |  |
| `MnyAddMgn` | 현금추가증거금액 | Y | Number | 16 |  |
| `AmtPrdayChckInAmt` | 금전일수표입금액 | Y | Number | 16 |  |
| `FnoPrdaySubstSellAmt` | 선물옵션전일대용매도금액 | Y | Number | 16 |  |
| `FnoCrdaySubstSellAmt` | 선물옵션금일대용매도금액 | Y | Number | 16 |  |
| `FnoPrdayFdamt` | 선물옵션전일가입금액 | Y | Number | 16 |  |
| `FnoCrdayFdamt` | 선물옵션금일가입금액 | Y | Number | 16 |  |
| `FcurrSubstAmt` | 외화대용금액 | Y | Number | 16 |  |
| `FnoAcntAfmgnNm` | 선물옵션계좌사후증거금명 | Y | String | 20 |  |

**CFOBQ10500OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `PdGrpCodeNm` | 상품군코드명 | Y | String | 20 |  |
| `NetRiskMgn` | 순위험증거금액 | Y | Number | 16 |  |
| `PrcMgn` | 가격증거금액 | Y | Number | 16 |  |
| `SprdMgn` | 스프레드증거금액 | Y | Number | 16 |  |
| `PrcFlctMgn` | 가격변동증거금액 | Y | Number | 16 |  |
| `MinMgn` | 최소증거금액 | Y | Number | 16 |  |
| `OrdMgn` | 주문증거금액 | Y | Number | 16 |  |
| `OptNetBuyAmt` | 옵션순매수금액 | Y | Number | 16 |  |
| `CsgnMgn` | 위탁증거금액 | Y | Number | 16 |  |
| `MaintMgn` | 유지증거금액 | Y | Number | 16 |  |
| `FutsBuyExecAmt` | 선물매수체결금액 | Y | Number | 16 |  |
| `FutsSellExecAmt` | 선물매도체결금액 | Y | Number | 16 |  |
| `OptBuyExecAmt` | 옵션매수체결금액 | Y | Number | 16 |  |
| `OptSellExecAmt` | 옵션매도체결금액 | Y | Number | 16 |  |
| `FutsPnlAmt` | 선물손익금액 | Y | Number | 16 |  |
| `TotRiskCsgnMgn` | 총위험위탁증거금 | Y | Number | 16 |  |
| `UndCsgnMgn` | 인수도위탁증거금 | Y | Number | 16 |  |
| `MgnRdctAmt` | 증거금감면금액 | Y | Number | 16 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CFOEQ11100 · 선물옵션가정산예탁금상세  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOEQ11100InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `BnsDt` | 매매일 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CFOEQ11100OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `BnsDt` | 매매일 | Y | String | 8 |  |

**CFOEQ11100OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `OpnmkDpsamtTotamt` | 개장시예탁금총액 | Y | Number | 16 |  |
| `OpnmkDps` | 개장시예수금 | Y | Number | 16 |  |
| `OpnmkMnyrclAmt` | 개장시현금미수금 | Y | Number | 16 |  |
| `OpnmkSubstAmt` | 개장시대용금액 | Y | Number | 16 |  |
| `TotAmt` | 총금액 | Y | Number | 16 |  |
| `Dps` | 예수금 | Y | Number | 16 |  |
| `MnyrclAmt` | 현금미수금액 | Y | Number | 16 |  |
| `SubstDsgnAmt` | 대용지정금액 | Y | Number | 16 |  |
| `CsgnMgn` | 위탁증거금액 | Y | Number | 16 |  |
| `MnyCsgnMgn` | 현금위탁증거금액 | Y | Number | 16 |  |
| `MaintMgn` | 유지증거금액 | Y | Number | 16 |  |
| `MnyMaintMgn` | 현금유지증거금액 | Y | Number | 16 |  |
| `OutAbleAmt` | 출금가능총액 | Y | Number | 16 |  |
| `MnyoutAbleAmt` | 출금가능금액 | Y | Number | 16 |  |
| `SubstOutAbleAmt` | 출금가능대용 | Y | Number | 16 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `AddMgnOcrTpCode` | 추가증거금구분 | Y | String | 1 |  |
| `AddMgn` | 추가증거금액 | Y | Number | 16 |  |
| `MnyAddMgn` | 현금추가증거금액 | Y | Number | 16 |  |
| `NtdayTotAmt` | 익일예탁총액 | Y | Number | 16 |  |
| `NtdayDps` | 익일예탁현금 | Y | Number | 16 |  |
| `NtdayMnyrclAmt` | 익일미수금 | Y | Number | 16 |  |
| `NtdaySubstAmt` | 익일예탁대용 | Y | Number | 16 |  |
| `NtdayCsgnMgn` | 익일위탁증거금 | Y | Number | 16 |  |
| `NtdayMnyCsgnMgn` | 익일위탁증거금현금 | Y | Number | 16 |  |
| `NtdayMaintMgn` | 익일유지증거금 | Y | Number | 16 |  |
| `NtdayMnyMaintMgn` | 익일유지증거금현금 | Y | Number | 16 |  |
| `NtdayOutAbleAmt` | 익일인출가능금액 | Y | Number | 16 |  |
| `NtdayMnyoutAbleAmt` | 익일인출가능금액 | Y | Number | 16 |  |
| `NtdaySubstOutAbleAmt` | 익일인출가능대용 | Y | Number | 16 |  |
| `NtdayOrdAbleAmt` | 익일주문가능금액 | Y | Number | 16 |  |
| `NtdayMnyOrdAbleAmt` | 익일주문가능현금 | Y | Number | 16 |  |
| `NtdayAddMgnTp` | 익일추가증거금구분 | Y | String | 1 |  |
| `NtdayAddMgn` | 익일추가증거금 | Y | Number | 16 |  |
| `NtdayMnyAddMgn` | 익일추가증거금현금 | Y | Number | 16 |  |
| `NtdaySettAmt` | 익일결제금액 | Y | Number | 16 |  |
| `EvalDpsamtTotamt` | 평가예탁금총액 | Y | Number | 15 |  |
| `MnyEvalDpstgAmt` | 현금평가예탁금액 | Y | Number | 15 |  |
| `DpsamtUtlfeeGivPrergAmt` | 예탁금이용료지급예정금액 | Y | Number | 16 |  |
| `TaxAmt` | 세금 | Y | Number | 16 |  |
| `CsgnMgnrat` | 위탁증거금 비율 | Y | Number | 7.2 |  |
| `CsgnMnyMgnrat` | 위탁증거금현금비율 | Y | Number | 7.2 |  |
| `DpstgTotamtLackAmt` | 예탁총액부족금액(위탁증거금기준) | Y | Number | 16 |  |
| `DpstgMnyLackAmt` | 예탁현금부족금액(위탁증거금기준) | Y | Number | 16 |  |
| `RealInAmt` | 실입금액 | Y | Number | 16 |  |
| `InAmt` | 입금액 | Y | Number | 16 |  |
| `OutAmt` | 출금액 | Y | Number | 16 |  |
| `FutsAdjstDfamt` | 선물정산차금 | Y | Number | 16 |  |
| `FutsThdayDfamt` | 선물당일차금 | Y | Number | 16 |  |
| `FutsUpdtDfamt` | 선물갱신차금 | Y | Number | 16 |  |
| `FutsLastSettDfamt` | 선물최종결제차금 | Y | Number | 16 |  |
| `OptSettDfamt` | 옵션결제차금 | Y | Number | 16 |  |
| `OptBuyAmt` | 옵션매수금액 | Y | Number | 16 |  |
| `OptSellAmt` | 옵션매도금액 | Y | Number | 16 |  |
| `OptXrcDfamt` | 옵션행사차금 | Y | Number | 16 |  |
| `OptAsgnDfamt` | 옵션배정차금 | Y | Number | 16 |  |
| `RealGdsUndAmt` | 실물인수도금액 | Y | Number | 16 |  |
| `RealGdsUndAsgnAmt` | 실물인수도배정대금 | Y | Number | 16 |  |
| `RealGdsUndXrcAmt` | 실물인수도행사대금 | Y | Number | 16 |  |
| `CmsnAmt` | 수수료 | Y | Number | 16 |  |
| `FutsCmsn` | 선물수수료 | Y | Number | 16 |  |
| `OptCmsn` | 옵션수수료 | Y | Number | 16 |  |
| `FutsCtrctQty` | 선물약정수량 | Y | Number | 16 |  |
| `FutsCtrctAmt` | 선물약정금액 | Y | Number | 16 |  |
| `OptCtrctQty` | 옵션약정수량 | Y | Number | 16 |  |
| `OptCtrctAmt` | 옵션약정금액 | Y | Number | 16 |  |
| `FutsUnsttQty` | 선물미결제수량 | Y | Number | 16 |  |
| `FutsUnsttAmt` | 선물미결제금액 | Y | Number | 16 |  |
| `OptUnsttQty` | 옵션미결제수량 | Y | Number | 16 |  |
| `OptUnsttAmt` | 옵션미결제금액 | Y | Number | 16 |  |
| `FutsBuyUnsttQty` | 선물매수미결제수량 | Y | Number | 16 |  |
| `FutsBuyUnsttAmt` | 선물매수미결제금액 | Y | Number | 16 |  |
| `FutsSellUnsttQty` | 선물매도미결제수량 | Y | Number | 16 |  |
| `FutsSellUnsttAmt` | 선물매도미결제금액 | Y | Number | 16 |  |
| `OptBuyUnsttQty` | 옵션매수미결제수량 | Y | Number | 16 |  |
| `OptBuyUnsttAmt` | 옵션매수미결제금액 | Y | Number | 16 |  |
| `OptSellUnsttQty` | 옵션매도미결제수량 | Y | Number | 16 |  |
| `OptSellUnsttAmt` | 옵션매도미결제금액 | Y | Number | 16 |  |
| `FutsBuyctrQty` | 선물매수약정수량 | Y | Number | 16 |  |
| `FutsBuyctrAmt` | 선물매수약정금액 | Y | Number | 16 |  |
| `FutsSlctrQty` | 선물매도약정수량 | Y | Number | 16 |  |
| `FutsSlctrAmt` | 선물매도약정금액 | Y | Number | 16 |  |
| `OptBuyctrQty` | 옵션매수약정수량 | Y | Number | 16 |  |
| `OptBuyctrAmt` | 옵션매수약정금액 | Y | Number | 16 |  |
| `OptSlctrQty` | 옵션매도약정수량 | Y | Number | 16 |  |
| `OptSlctrAmt` | 옵션매도약정금액 | Y | Number | 16 |  |
| `FutsBnsplAmt` | 선물매매손익금액 | Y | Number | 16 |  |
| `OptBnsplAmt` | 옵션매매손익금액 | Y | Number | 16 |  |
| `FutsEvalPnlAmt` | 선물평가손익금액 | Y | Number | 16 |  |
| `OptEvalPnlAmt` | 옵션평가손익금액 | Y | Number | 16 |  |
| `FutsEvalAmt` | 선물평가금액 | Y | Number | 16 |  |
| `OptEvalAmt` | 옵션평가금액 | Y | Number | 16 |  |
| `MktEndAfMnyInAmt` | 장종료후현금입금금액 | Y | Number | 16 |  |
| `MktEndAfMnyOutAmt` | 장종료후현금출금금액 | Y | Number | 16 |  |
| `MktEndAfSubstDsgnAmt` | 장종료후대용지정금액 | Y | Number | 16 |  |
| `MktEndAfSubstAbndAmt` | 장종료후대용해지금액 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CFOEQ82600 · 선물옵션 일별 계좌손익내역  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOEQ82600InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `QryTp` | 조회구분 | Y | String | 1 | 1@일자별 / 2@월별 / 3@주간별 |
| `StnlnSeqTp` | 정렬순서구분 | Y | String | 1 | 1@순 / 2@역순 |
| `FnoBalEvalTpCode` | 선물옵션잔고평가구분코드 | Y | String | 1 | 0:계좌에 따라 다르며 기본적으로는 선입선출 / 1:이동평균 / 2:선입선출 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CFOEQ82600OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `QryTp` | 조회구분 | Y | String | 1 |  |
| `StnlnSeqTp` | 정렬순서구분 | Y | String | 1 |  |
| `FnoBalEvalTpCode` | 선물옵션잔고평가구분코드 | Y | String | 1 |  |

**CFOEQ82600OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `FutsAdjstDfamt` | 선물정산차금 | Y | Number | 16 |  |
| `OptBnsplAmt` | 옵션매매손익금액 | Y | Number | 16 |  |
| `FnoCmsnAmt` | 선물옵션수수료 | Y | Number | 16 |  |
| `PnlSumAmt` | 손익합계금액 | Y | Number | 16 |  |
| `MnyinSumAmt` | 입금합계금액 | Y | Number | 16 |  |
| `MnyoutSumAmt` | 출금합계금액 | Y | Number | 16 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |

**CFOEQ82600OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `QryDt` | 조회일 | Y | String | 8 |  |
| `DpstgTotamt` | 예탁총액 | Y | Number | 16 |  |
| `DpstgMny` | 예탁현금 | Y | Number | 16 |  |
| `FnoMgn` | 선물옵션증거금액 | Y | Number | 16 |  |
| `FutsPnlAmt` | 선물손익금액 | Y | Number | 16 |  |
| `OptBsnPnlAmt` | 옵션매매손익금액 | Y | Number | 16 |  |
| `OptEvalPnlAmt` | 옵션평가손익금액 | Y | Number | 16 |  |
| `CmsnAmt` | 수수료 | Y | Number | 16 |  |
| `SumAmt1` | 합계금액1 | Y | Number | 16 |  |
| `SumAmt2` | 합계금액 | Y | Number | 16 |  |
| `PnlSumAmt` | 손익합계금액 | Y | Number | 16 |  |
| `FutsBuyAmt` | 선물매수금액 | Y | Number | 16 |  |
| `FutsSellAmt` | 선물매도금액 | Y | Number | 16 |  |
| `OptBuyAmt` | 옵션매수금액 | Y | Number | 16 |  |
| `OptSellAmt` | 옵션매도금액 | Y | Number | 16 |  |
| `InAmt` | 입금액 | Y | Number | 16 |  |
| `OutAmt` | 출금액 | Y | Number | 16 |  |
| `EvalAmt` | 평가금액 | Y | Number | 16 |  |
| `AddupEvalAmt` | 합산평가금액 | Y | Number | 16 |  |
| `Amt2` | 금액2 | Y | Number | 16 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CFOFQ02400 · 계좌 미결제 약정현황(평균가)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOFQ02400InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RegMktCode` | 등록시장코드 | Y | String | 2 | 99@전체 / 40@KOSPI / 20@KOSDAQ / 10@KSE / 50@KOFEX |
| `BuyDt` | 매수일자 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CFOFQ02400OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `RegMktCode` | 등록시장코드 | Y | String | 2 |  |
| `BuyDt` | 매수일자 | Y | String | 8 |  |

**CFOFQ02400OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `FutsCtrctQty` | 선물약정수량 | Y | Number | 16 |  |
| `OptCtrctQty` | 옵션약정수량 | Y | Number | 16 |  |
| `CtrctQty` | 약정수량 | Y | Number | 16 |  |
| `FutsCtrctAmt` | 선물약정금액 | Y | Number | 16 |  |
| `FutsBuyctrAmt` | 선물매수약정금액 | Y | Number | 16 |  |
| `FutsSlctrAmt` | 선물매도약정금액 | Y | Number | 16 |  |
| `CalloptCtrctAmt` | 콜옵션약정금액 | Y | Number | 16 |  |
| `CallBuyAmt` | 콜매수금액 | Y | Number | 16 |  |
| `CallSellAmt` | 콜매도금액 | Y | Number | 16 |  |
| `PutoptCtrctAmt` | 풋옵션약정금액 | Y | Number | 16 |  |
| `PutBuyAmt` | 풋매수금액 | Y | Number | 16 |  |
| `PutSellAmt` | 풋매도금액 | Y | Number | 16 |  |
| `AllCtrctAmt` | 전체약정금액 | Y | Number | 16 |  |
| `BuyctrAsmAmt` | 매수약정누계금액 | Y | Number | 16 |  |
| `SlctrAsmAmt` | 매도약정누계금액 | Y | Number | 16 |  |
| `FutsPnlSum` | 선물손익합계 | Y | Number | 16 |  |
| `OptPnlSum` | 옵션손익합계 | Y | Number | 16 |  |
| `AllPnlSum` | 전체손익합계 | Y | Number | 16 |  |

**CFOFQ02400OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `FnoClssCode` | 선물옵션품목구분 | Y | String | 1 |  |
| `FutsSellQty` | 선물매도수량 | Y | Number | 16 |  |
| `FutsSellPnl` | 선물매도손익 | Y | Number | 16 |  |
| `FutsBuyQty` | 선물매수수량 | Y | Number | 16 |  |
| `FutsBuyPnl` | 선물매수손익 | Y | Number | 16 |  |
| `CallSellQty` | 콜매도수량 | Y | Number | 16 |  |
| `CallSellPnl` | 콜매도손익 | Y | Number | 16 |  |
| `CallBuyQty` | 콜매수수량 | Y | Number | 16 |  |
| `CallBuyPnl` | 콜매수손익 | Y | Number | 16 |  |
| `PutSellQty` | 풋매도수량 | Y | Number | 16 |  |
| `PutSellPnl` | 풋매도손익 | Y | Number | 16 |  |
| `PutBuyQty` | 풋매수수량 | Y | Number | 16 |  |
| `PutBuyPnl` | 풋매수손익 | Y | Number | 16 |  |

**CFOFQ02400OutBlock4**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `BnsTpNm` | 매매구분 | Y | String | 10 |  |
| `BalQty` | 잔고수량 | Y | Number | 16 |  |
| `FnoAvrPrc` | 평균가 | Y | Number | 19.8 |  |
| `BgnAmt` | 당초금액 | Y | Number | 16 |  |
| `ThdayLqdtQty` | 당일청산수량 | Y | Number | 16 |  |
| `Curprc` | 현재가 | Y | Number | 13.2 |  |
| `EvalAmt` | 평가금액 | Y | Number | 16 |  |
| `EvalPnlAmt` | 평가손익금액 | Y | Number | 16 |  |
| `EvalErnrat` | 평가수익률 | Y | Number | 12.6 |  |

### t0434 · 선물/옵션체결/미체결  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t0434InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `expcode` | 종목번호 | Y | String | 8 |  |
| `chegb` | 체결구분 | Y | String | 1 | 0;전체 / 1:체결 / 2:미체결 |
| `sortgb` | 정렬순서 | Y | String | 1 | 1:주문번호 역순 / 2:주문번호 순 / |
| `cts_ordno` | CTS_주문번호 | Y | String | 7 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_ordno 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t0434OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `cts_ordno` | CTS_주문번호 | Y | String | 7 | 연속조회키 / 연속 조회시 이 값을 InBlock의 cts_ordno 필드에 넣어준다. |

**t0434OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `ordno` | 주문번호 | Y | Number | 7 |  |
| `orgordno` | 원주문번호 | Y | Number | 7 |  |
| `medosu` | 구분 | Y | String | 10 |  |
| `ordgb` | 유형 | Y | String | 20 |  |
| `qty` | 주문수량 | Y | Number | 9 |  |
| `price` | 주문가격 | Y | Number | 9.2 |  |
| `cheqty` | 체결수량 | Y | Number | 9 |  |
| `cheprice` | 체결가격 | Y | Number | 9.2 |  |
| `ordrem` | 미체결잔량 | Y | Number | 9 |  |
| `status` | 상태 | Y | String | 10 |  |
| `ordtime` | 주문시간 | Y | String | 8 |  |
| `ordermtd` | 주문매체 | Y | String | 10 |  |
| `expcode` | 종목번호 | Y | String | 8 |  |
| `rtcode` | 사유코드 | Y | String | 3 |  |
| `sysprocseq` | 처리순번 | Y | Number | 10 |  |
| `hogatype` | 호가타입 | Y | String | 1 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t0441 · 선물/옵션잔고평가(이동평균)  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t0441InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_expcode` | CTS_종목번호 | Y | String | 8 |  |
| `cts_medocd` | CTS_매매구분 | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t0441OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tdtsunik` | 매매손익합계 | Y | Number | 18 |  |
| `cts_expcode` | CTS_종목번호 | Y | String | 8 |  |
| `cts_medocd` | CTS_매매구분 | Y | String | 1 |  |
| `tappamt` | 평가금액 | Y | Number | 18 |  |
| `tsunik` | 평가손익 | Y | Number | 18 |  |

**t0441OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `expcode` | 종목번호 | Y | String | 8 |  |
| `medosu` | 구분 | Y | String | 4 |  |
| `jqty` | 잔고수량 | Y | Number | 10 |  |
| `cqty` | 청산가능수량 | Y | Number | 10 |  |
| `pamt` | 평균단가 | Y | Number | 10.2 |  |
| `mamt` | 총매입금액 | Y | Number | 18 |  |
| `medocd` | 매매구분 | Y | String | 1 |  |
| `dtsunik` | 매매손익 | Y | Number | 18 |  |
| `sysprocseq` | 처리순번 | Y | Number | 10 |  |
| `price` | 현재가 | Y | Number | 9.2 |  |
| `appamt` | 평가금액 | Y | Number | 18 |  |
| `dtsunik1` | 평가손익 | Y | Number | 18 |  |
| `sunikrt` | 수익율 | Y | Number | 10.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CCENQ10100 · KRX야간파생 주문가능수량 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**CCENQ10100InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `QryTp` | 조회구분 | Y | String | 1 | 1:일반 / 2:금액 / 3:비율 |
| `OrdAmt` | 주문금액 | Y | Number | 16 | 조회구분이 2일경우만 사용, 그외 0 |
| `RatVal` | 비율값 | Y | Number | 19.8 | 조회구분이 3일경우만 사용, 그외 0 |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 | 1:매도 / 2:매수 |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 | 00:지정가 / 03:시장가 / 05:조건부지정가 / 06:최유리지정가 |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_

**CCENQ10100OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `QryTp` | 조회구분 | Y | String | 1 |  |
| `OrdAmt` | 주문금액 | Y | Number | 16 |  |
| `RatVal` | 비율값 | Y | Number | 19.8 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 |  |

**CCENQ10100OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `QryDt` | 조회일 | Y | String | 8 |  |
| `FnoNowPrc` | 선물옵션현재가 | Y | Number | 27.8 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `NewOrdAbleQty` | 신규주문가능수량 | Y | Number | 16 |  |
| `LqdtOrdAbleQty` | 청산주문가능수량 | Y | Number | 16 |  |
| `UsePreargMgn` | 사용예정증거금액 | Y | Number | 16 |  |
| `UsePreargMnyMgn` | 사용예정현금증거금액 | Y | Number | 16 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |

### CCENQ30100 · KRX야간파생 주문/체결내역 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**CCENQ30100InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `FnoClssCode` | 선물옵션분류코드 | Y | String | 2 | 00:전체 / 11:선물 / 12:옵션 |
| `PrdgrpCode` | 상품군코드 | Y | String | 2 | 00:전체 |
| `PrdtExecTpCode` | 체결구분 | Y | String | 1 | 0:전체,1:체결,2:미체결 |
| `StnlnSeqTp` | 정렬순서구분 | Y | String | 1 | 1 : 원주문번호역순 / 2 : 원주문번호순 / 3 : 주문번호역순 / 4 : 주문번호순 |
| `MktTpCode` | 시장구분코드 | Y | String | 1 | 0 : 야간장 |
| `CommdaCode` | 통신매체코드 | Y | String | 2 | 99 |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `FnoTrdPtnCode` | 선물옵션거래유형코드 | Y | String | 2 | 03 |
| `GrpId` | 그룹ID | Y | String | 20 | 미사용 |
| `UserId` | 사용자ID | Y | String | 16 | 미사용 |
| `SrtOrdNo2` | 시작주문번호2 | Y | Number | 10 | 0 |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**CCENQ30100OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `FnoClssCode` | 선물옵션분류코드 | Y | String | 2 |  |
| `PrdgrpCode` | 상품군코드 | Y | String | 2 |  |
| `PrdtExecTpCode` | 체결구분 | Y | String | 1 |  |
| `StnlnSeqTp` | 정렬순서구분 | Y | String | 1 |  |
| `MktTpCode` | 시장구분코드 | Y | String | 1 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `FnoTrdPtnCode` | 선물옵션거래유형코드 | Y | String | 2 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |
| `UserId` | 사용자ID | Y | String | 16 |  |
| `SrtOrdNo2` | 시작주문번호2 | Y | Number | 10 |  |

**CCENQ30100OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `FutsOrdQty` | 선물주문수량 | Y | Number | 16 |  |
| `FutsExecQty` | 선물체결수량 | Y | Number | 16 |  |
| `OptOrdQty` | 옵션주문수량 | Y | Number | 16 |  |
| `OptExecQty` | 옵션체결수량 | Y | Number | 16 |  |

**CCENQ30100OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `OrdDt` | 주문일 | Y | String | 8 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `OrdTime` | 주문시각 | Y | String | 9 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `BnsTpNm` | 매매구분 | Y | String | 10 |  |
| `MrcTpNm` | 정정취소구분명 | Y | String | 10 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 |  |
| `FnoOrdprcPtnNm` | 선물옵션호가유형명 | Y | String | 40 |  |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OrdTpNm` | 주문구분명 | Y | String | 10 |  |
| `ExecTpNm` | 체결구분명 | Y | String | 10 |  |
| `FnoExecPrc` | 선물옵션체결가 | Y | Number | 27 |  |
| `ExecQty` | 체결수량 | Y | Number | 16 |  |
| `CtrctTime` | 약정시각 | Y | String | 9 |  |
| `CtrctNo` | 약정번호 | Y | Number | 10 |  |
| `ExecNo` | 체결번호 | Y | Number | 10 |  |
| `BnsplAmt` | 매매손익금액 | Y | Number | 16 |  |
| `UnercQty` | 미체결수량 | Y | Number | 16 |  |
| `UserId` | 사용자ID | Y | String | 16 |  |
| `MktClssCodeNm` | 시장분류코드명 | Y | String | 40 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `CommdaCodeNm` | 통신매체코드명 | Y | String | 40 |  |
| `IpAddr` | IP주소 | Y | String | 16 |  |
| `TrdPtnTpNm` | 거래유형구분 | Y | String | 20 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |

### CCENQ90200 · KRX야간파생 잔고조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**CCENQ90200InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 | 1 |
| `BalEvalTp` | 잔고평가구분 | Y | String | 1 | 0:기본설정 / 1:이동평균법 / 2:선입선출법 |
| `FutsPrcEvalTp` | 선물가격평가구분 | Y | String | 1 | 1:당초가 / 2:전일종가 |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_

**CCENQ90200OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `BalEvalTp` | 잔고평가구분 | Y | String | 1 |  |
| `FutsPrcEvalTp` | 선물가격평가구분 | Y | String | 1 |  |

**CCENQ90200OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `RecCnt` | 레코드갯수 | Y | String | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `EvalDpsamtTotamt` | 평가예탁금총액 | Y | Number | 15 |  |
| `MnyEvalDpstgAmt` | 현금평가예탁금액 | Y | Number | 15 |  |
| `DpsamtTotamt` | 예탁금총액 | Y | Number | 16 |  |
| `DpstgMny` | 예탁현금 | Y | Number | 16 |  |
| `DpstgSubst` | 예탁대용 | Y | Number | 16 |  |
| `PsnOutAbleTotAmt` | 인출가능총금액 | Y | Number | 15 |  |
| `PsnOutAbleCurAmt` | 인출가능현금액 | Y | Number | 16 |  |
| `PsnOutAbleSubstAmt` | 인출가능대용금액 | N | Number | 16 |  |
| `OrdAbleTotAmt` | 주문가능총금액 | Y | Number | 15 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `CsgnMgnTotamt` | 위탁증거금총액 | Y | Number | 16 |  |
| `MnyCsgnMgn` | 현금위탁증거금액 | Y | Number | 16 |  |
| `MtmgnTotamt` | 유지증거금총액 | Y | Number | 15 |  |
| `MnyMaintMgn` | 현금유지증거금액 | Y | Number | 16 |  |
| `EvalAmtSum` | 평가금액합계 | Y | Number | 17 |  |
| `RcvblOdpnt` | 미수연체료 | Y | Number | 16 |  |
| `AddMgnTotamt` | 추가증거금총액 | Y | Number | 15 |  |
| `EvalPnlSum` | 평가손익합계 | Y | Number | 15 |  |
| `RcvblAmt` | 미수금액 | Y | Number | 16 |  |
| `MnyAddMgn` | 현금추가증거금액 | Y | Number | 16 |  |
| `FutsEvalPnlAmt` | 선물평가손익금액 | Y | Number | 16 |  |
| `OptEvalPnlAmt` | 옵션평가손익금액 | Y | Number | 16 |  |
| `OptEvalAmt` | 옵션평가금액 | Y | Number | 16 |  |

**CCENQ90200OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `BnsTpNm` | 매매구분 | Y | String | 10 |  |
| `UnsttQty` | 미결제수량 | Y | Number | 16 |  |
| `FnoAvrPrc` | 평균가 | Y | Number | 198 |  |
| `FnoNowPrc` | 선물옵션현재가 | Y | Number | 278 |  |
| `FnoCmpPrc` | 선물옵션대비가 | Y | Number | 278 |  |
| `EvalPnl` | 평가손익 | Y | Number | 16 |  |
| `PnlRat` | 손익율 | Y | Number | 186 |  |
| `FnoTrdUnitAmt` | 선물옵션거래단위금액 | Y | Number | 198 |  |
| `EvalAmt` | 평가금액 | Y | Number | 16 |  |
| `EvalRat` | 평가비율 | Y | Number | 72 |  |
| `BnsplAmt` | 매매손익금액 | Y | Number | 16 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |

### FOCCQ33700 · 선물옵션 기간별 계좌 수익률 현황  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**FOCCQ33700InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `QryTp` | 조회구분 | Y | String | 1 | 1.평균예탁자산기준 / 2.투입자산기준(기초자산+입출금액) / 3.투입자산기준(기초자산+입금액) |
| `BaseAmtTp` | 기준금액구분 | Y | String | 1 | 1@평균예탁자산기준 / 2@투입자산기준(기초자산+입출금액) / 3@투입자산기준(기초자산+입금액) |
| `QryTermTp` | 조회기간구분 | Y | String | 1 |  |
| `PnlCalcTpCode` | 손익산출구분코드 | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**FOCCQ33700OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `QrySrtDt` | 조회시작일 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일 | Y | String | 8 |  |
| `QryTp` | 조회구분 | Y | String | 1 |  |
| `BaseAmtTp` | 기준금액구분 | Y | String | 1 |  |
| `QryTermTp` | 조회기간구분 | Y | String | 1 |  |
| `PnlCalcTpCode` | 손익산출구분코드 | Y | String | 1 |  |

**FOCCQ33700OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `InAmt` | 입금액 | Y | Number | 16 |  |
| `OutAmt` | 출금액 | Y | Number | 16 |  |
| `FnoCtrctAmt` | 선물옵션약정금액 | Y | Number | 16 |  |
| `InvstPramtAvrbalAmt` | 투자원금평잔금액 | Y | Number | 16 |  |
| `FutsAdjstDfamt` | 선물정산차금 | Y | Number | 16 |  |
| `OptBsnPnlAmt` | 옵션매매손익금액 | Y | Number | 16 |  |
| `OptEvalPnlAmt` | 옵션평가손익금액 | Y | Number | 16 |  |
| `InvstPlAmt` | 투자손익금액 | Y | Number | 16 |  |
| `ErnRat` | 수익률 | Y | Number | 12.6 |  |

**FOCCQ33700OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `TrdDt` | 거래일 | Y | String | 8 |  |
| `FdDpsastAmt` | 기초예탁자산금액 | Y | Number | 16 |  |
| `EotDpsastAmt` | 기말예탁자산금액 | Y | Number | 16 |  |
| `InAmt` | 입금액 | Y | Number | 16 |  |
| `OutAmt` | 출금액 | Y | Number | 16 |  |
| `InvstAvrbalPramt` | 투자원금평잔금액 | Y | Number | 16 |  |
| `InvstPlAmt` | 투자손익금액 | Y | Number | 16 |  |
| `Ernrat` | 수익률 | Y | Number | 12.6 |  |
| `FnoCtrctAmt` | 선물옵션약정금액 | Y | Number | 16 |  |
| `Trnrat` | 회전율 | Y | Number | 12.6 |  |
| `FutsAdjstDfamt` | 선물정산차금 | Y | Number | 16 |  |
| `OptBsnPnlAmt` | 옵션매매손익금액 | Y | Number | 16 |  |
| `OptEvalPnlAmt` | 옵션평가손익금액 | Y | Number | 16 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [업종] 시세 — `/indtp/market-data` (5 TR)

### t1514 · 업종기간별추이  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1514InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `gubun1` | 구분1 | Y | String | 1 | 미사용항목임 - 스페이스설정 |
| `gubun2` | 구분2 | Y | String | 1 | 일@1 주@2 월@3 분 |
| `cts_date` | CTS_일자 | Y | String | 8 | 연속조회기준일(LT) - 연속조회일 경우 이 값 기준으로 조회(cont:1일때) (이전 조회한 t1514OutBlock.cts_date 값으로 설정) -처음조회시 스페이스설정. |
| `cnt` | 조회건수 | Y | Object | 4 |  |
| `rate_gbn` | 비중구분 | Y | String | 1 | 비중구분 - 1:거래량비중 - 2:거래대금비중 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1514OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_date` | CTS_일자 | Y | String | 8 | 연속조회키값(다음데이타가 있을 경우에 한해서 세팅 됨) 이 필드의 데이터를 다음 조회시 InBlock의 date 필드에 넣어준다. |

**t1514OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 일자 | Y | String | 8 |  |
| `jisu` | 지수 | Y | Number | 12.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 7.2 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `diff_vol` | 거래증가율 | Y | Number | 12.2 |  |
| `value1` | 거래대금1 | Y | Number | 12 |  |
| `high` | 상승 | Y | Number | 4 |  |
| `unchg` | 보합 | Y | Number | 4 |  |
| `low` | 하락 | Y | Number | 4 |  |
| `uprate` | 상승종목비율 | Y | Number | 6.2 |  |
| `frgsvolume` | 외인순매수 | Y | Number | 8 |  |
| `openjisu` | 시가 | Y | Number | 12.2 |  |
| `highjisu` | 고가 | Y | Number | 12.2 |  |
| `lowjisu` | 저가 | Y | Number | 12.2 |  |
| `value2` | 거래대금2 | Y | Number | 12 |  |
| `up` | 상한 | Y | Number | 4 |  |
| `down` | 하한 | Y | Number | 4 |  |
| `totjo` | 종목수 | Y | Number | 4 |  |
| `orgsvolume` | 기관순매수 | Y | Number | 8 |  |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `rate` | 거래비중 | Y | Number | 7.2 |  |
| `divrate` | 업종배당수익률 | Y | Number | 7.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8424 · 전체업종  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8424InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun1` | 구분1 | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8424OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hname` | 업종명 | Y | String | 20 |  |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1485 · 예상지수  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1485InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `upcode` | 업종코드 | Y | String | 3 | 코스피@001 코스닥@301 KRX100@501 KP200@101 SRI@515 코스닥프리미어@404 KRX 보험@516 KRX 운송@517 |
| `gubun` | 조회구분 | Y | String | 1 | 1:장전 2:장후 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1485OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `pricejisu` | 현재지수 | Y | Number | 10.2 |  |
| `sign` | 지수전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 10.2 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `yhighjo` | 상승종목수 | Y | Number | 4 |  |
| `yupjo` | 상한종목수 | Y | Number | 4 |  |
| `yunchgjo` | 보합종목수 | Y | Number | 4 |  |
| `ylowjo` | 하락종목수 | Y | Number | 4 |  |
| `ydownjo` | 하한종목수 | Y | Number | 4 |  |
| `ytrajo` | 거래형성수 | Y | Number | 4 |  |

**t1485OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `chetime` | 시간 | Y | String | 6 |  |
| `jisu` | 예상지수 | Y | Number | 10.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 10.2 |  |
| `volume` | 예상체결량 | Y | Number | 12 |  |
| `volcha` | 예상체결량직전대비 | Y | Number | 12 |  |
| `diff` | 예상등락율 | Y | Number | 6.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1511 · 업종현재가  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1511InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `upcode` | 업종코드 | Y | String | 3 | 코스피@001 / 코스피200@101 / KRX100@501 / 코스닥@301 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1511OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 업종구분 | Y | String | 1 |  |
| `hname` | 업종명 | Y | String | 20 |  |
| `pricejisu` | 현재지수 | Y | Number | 10.2 |  |
| `jniljisu` | 전일지수 | Y | Number | 10.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 10.2 |  |
| `diffjisu` | 지수등락율 | Y | Number | 6.2 |  |
| `jnilvolume` | 전일거래량 | Y | Number | 12 |  |
| `volume` | 당일거래량 | Y | Number | 12 |  |
| `volumechange` | 거래량전일대비 | Y | Number | 12 |  |
| `volumerate` | 거래량비율 | Y | Number | 6.2 |  |
| `jnilvalue` | 전일거래대금 | Y | Number | 12 |  |
| `value` | 당일거래대금 | Y | Number | 12 |  |
| `valuechange` | 거래대금전일대비 | Y | Number | 12 |  |
| `valuerate` | 거래대금비율 | Y | Number | 6.2 |  |
| `openjisu` | 시가지수 | Y | Number | 10.2 |  |
| `opendiff` | 시가등락율 | Y | Number | 6.2 |  |
| `opentime` | 시가시간 | Y | String | 6 |  |
| `highjisu` | 고가지수 | Y | Number | 10.2 |  |
| `highdiff` | 고가등락율 | Y | Number | 6.2 |  |
| `hightime` | 고가시간 | Y | String | 6 |  |
| `lowjisu` | 저가지수 | Y | Number | 10.2 |  |
| `lowdiff` | 저가등락율 | Y | Number | 6.2 |  |
| `lowtime` | 저가시간 | Y | String | 6 |  |
| `whjisu` | 52주최고지수 | Y | Number | 10.2 |  |
| `whchange` | 52주최고현재가대비 | Y | Number | 7.2 |  |
| `whjday` | 52주최고지수일자 | Y | String | 8 |  |
| `wljisu` | 52주최저지수 | Y | Number | 7.2 |  |
| `wlchange` | 52주최저현재가대비 | Y | Number | 7.2 |  |
| `wljday` | 52주최저지수일자 | Y | String | 8 |  |
| `yhjisu` | 연중최고지수 | Y | Number | 10.2 |  |
| `yhchange` | 연중최고현재가대비 | Y | Number | 7.2 |  |
| `yhjday` | 연중최고지수일자 | Y | String | 8 |  |
| `yljisu` | 연중최저지수 | Y | Number | 10.2 |  |
| `ylchange` | 연중최저현재가대비 | Y | Number | 7.2 |  |
| `yljday` | 연중최저지수일자 | Y | String | 8 |  |
| `firstjcode` | 첫번째지수코드 | Y | String | 3 |  |
| `firstjname` | 첫번째지수명 | Y | String | 20 |  |
| `firstjisu` | 첫번째지수 | Y | Number | 10.2 |  |
| `firsign` | 첫번째대비구분 | Y | String | 1 |  |
| `firchange` | 첫번째전일대비 | Y | Number | 10.2 |  |
| `firdiff` | 첫번째등락율 | Y | Number | 6.2 |  |
| `secondjcode` | 두번째지수코드 | Y | String | 3 |  |
| `secondjname` | 두번째지수명 | Y | String | 20 |  |
| `secondjisu` | 두번째지수 | Y | Number | 10.2 |  |
| `secsign` | 두번째대비구분 | Y | String | 1 |  |
| `secchange` | 두번째전일대비 | Y | Number | 10.2 |  |
| `secdiff` | 두번째등락율 | Y | Number | 6.2 |  |
| `thirdjcode` | 세번째지수코드 | Y | String | 3 |  |
| `thirdjname` | 세번째지수명 | Y | String | 20 |  |
| `thirdjisu` | 세번째지수 | Y | Number | 10.2 |  |
| `thrsign` | 세번째대비구분 | Y | String | 1 |  |
| `thrchange` | 세번째전일대비 | Y | Number | 10.2 |  |
| `thrdiff` | 세번째등락율 | Y | Number | 6.2 |  |
| `fourthjcode` | 네번째지수코드 | Y | String | 3 |  |
| `fourthjname` | 네번째지수명 | Y | String | 20 |  |
| `fourthjisu` | 네번째지수 | Y | Number | 10.2 |  |
| `forsign` | 네번째대비구분 | Y | String | 1 |  |
| `forchange` | 네번째전일대비 | Y | Number | 10.2 |  |
| `fordiff` | 네번째등락율 | Y | Number | 6.2 |  |
| `highjo` | 상승종목수 | Y | Number | 4 |  |
| `upjo` | 상한종목수 | Y | Number | 4 |  |
| `unchgjo` | 보합종목수 | Y | Number | 4 |  |
| `lowjo` | 하락종목수 | Y | Number | 4 |  |
| `downjo` | 하한종목수 | Y | Number | 4 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t1516 · 업종별종목시세  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1516InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `gubun` | 구분 | Y | String | 1 | 1:코스피업종 2:코스닥업종 3:섹터지수 |
| `shcode` | 종목코드 | Y | String | 6 | 처음 조회시는 Space 연속 조회시에 이전 조회한 OutBlock의 shcode 값으로 설정 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t1516OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `pricejisu` | 지수 | Y | Number | 12.2 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 7.2 |  |
| `jdiff` | 등락율 | Y | Number | 6.2 |  |

**t1516OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `hname` | 종목명 | Y | String | 20 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `sojinrate` | 소진율 | Y | Number | 6.2 |  |
| `beta` | 베타계수 | Y | Number | 6.5 |  |
| `perx` | PER | Y | Number | 8.2 |  |
| `frgsvolume` | 외인순매수 | Y | Number | 12 |  |
| `orgsvolume` | 기관순매수 | Y | Number | 12 |  |
| `diff_vol` | 거래증가율 | Y | Number | 10.2 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |
| `total` | 시가총액 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [해외선물] 차트 — `/overseas-futureoption/chart` (4 TR)

### o3103 · 해외선물차트 분봉 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3103InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 | ex) ADU13 |
| `ncnt` | N분주기 | Y | Number | 4 | ex) 0(30초), 1(1분), 30(30분), … |
| `readcnt` | 조회건수 | Y | Number | 4 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3103OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `timediff` | 시차 | Y | Number | 4 |  |
| `readcnt` | 조회건수 | Y | Number | 4 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 6 |  |

**o3103OutBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 현지시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `close` | 종가 | Y | Number | 15.9 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3108 · 해외선물차트(일주월) 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3108InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 16 | ex) ADU13 |
| `gubun` | 주기구분 | Y | String | 1 | ex) 0(일), 1(주), 2(월) |
| `qrycnt` | 요청건수 | Y | Number | 4 |  |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `edate` | 종료일자 | Y | String | 8 | ex) 조회당일 |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3108OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 16 |  |
| `jisiga` | 전일시가 | Y | Number | 15.9 |  |
| `jihigh` | 전일고가 | Y | Number | 15.9 |  |
| `jilow` | 전일저가 | Y | Number | 15.9 |  |
| `jiclose` | 존일종가 | Y | Number | 15.9 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 15.9 |  |
| `dihigh` | 당일고가 | Y | Number | 15.9 |  |
| `dilow` | 당일저가 | Y | Number | 15.9 |  |
| `diclose` | 당일종가 | Y | Number | 15.9 |  |
| `mk_stime` | 장시작시간 | Y | String | 6 |  |
| `mk_etime` | 장마감시간 | Y | String | 6 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**o3108OutBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `close` | 종가 | Y | Number | 15.9 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3117 · 해외선물 차트 NTick 체결 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3117InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `ncnt` | 단위 | Y | Number | 4 |  |
| `qrycnt` | 건수 | Y | Number | 4 |  |
| `cts_seq` | 순번CTS | Y | String | 10 |  |
| `cts_daygb` | 당일구분CTS | Y | String | 2 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3117OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |
| `cts_seq` | 순번CTS | Y | String | 10 |  |
| `cts_daygb` | 당일구분CTS | Y | String | 2 |  |

**o3117OutBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `close` | 종가 | Y | Number | 15.9 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3139 · 해외선물옵션차트용NTick(고정형)-API용  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3139InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mktgb` | 시장구분 | Y | String | 1 | ex) F(선물), O(옵션) |
| `shcode` | 단축코드 | Y | String | 16 | ex) 2ESF16_1915 |
| `ncnt` | 단위 | Y | Number | 4 |  |
| `qrycnt` | 건수 | Y | Number | 4 |  |
| `cts_seq` | 순번CTS | Y | String | 10 |  |
| `cts_daygb` | 당일구분CTS | Y | String | 2 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3139OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 16 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |
| `cts_seq` | 연속시간 | Y | String | 10 |  |
| `cts_daygb` | 연속당일구분 | Y | String | 2 |  |
| `last_count` | 마지막Tick건수 | Y | Number | 4 |  |

**o3139OutBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 15.8 |  |
| `high` | 고가 | Y | Number | 15.8 |  |
| `low` | 저가 | Y | Number | 15.8 |  |
| `close` | 종가 | Y | Number | 15.8 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [선물/옵션] 기타 — `/futureoption/etc` (1 TR)

### MMDAQ91200 · 파생상품증거금율조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**MMDAQ91200InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `IsuLgclssCode` | 종목대분류코드 | Y | String | 2 |  |
| `IsuMdclssCode` | 종목중분류코드 | Y | String | 2 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**MMDAQ91200OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `IsuLgclssCode` | 종목대분류코드 | Y | String | 2 |  |
| `IsuMdclssCode` | 종목중분류코드 | Y | String | 2 |  |

**MMDAQ91200OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `IsuSmclssCode` | 종목소분류코드 | Y | String | 3 |  |
| `IsuMdclssCode` | 종목중분류코드 | Y | String | 2 |  |
| `IsuLrgMdclssNm` | 종목대중분류명 | Y | String | 40 |  |
| `IsuLrgMidSmclssNm` | 종목대중소분류명 | Y | String | 40 |  |
| `ShtnHanglIsuNm` | 단축한글종목명 | Y | String | 40 |  |
| `CsgnMgnrt` | 위탁증거금율 | Y | Number | 26.9 |  |
| `MaintMgnrt` | 유지증거금율 | Y | Number | 26.9 |  |
| `MnyMgnrt` | 현금증거금율 | Y | Number | 26.9 |  |
| `RmndDays` | 잔여일수 | Y | Number | 6 |  |
| `OnePrcntrOrdMgn` | 1계약당주문증거금 | Y | Number | 17 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [해외선물] 계좌 — `/overseas-futureoption/accno` (7 TR)

### CIDBQ01400 · 해외선물 체결내역개별 조회(주문가능수량)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ01400InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `QryTpCode` | 조회구분코드 | Y | String | 1 | 1:신규 2:청산 3:총가능 |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 | 1:매도 2:매수 |
| `OvrsDrvtOrdPrc` | 해외파생주문가격 | Y | Number | 30.11 | 지정가 (시장가인경우 0) |
| `AbrdFutsOrdPtnCode` | 해외선물주문유형코드 | Y | String | 1 | 1: 시장가 2: 지정가 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ01400OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `QryTpCode` | 조회구분코드 | Y | String | 1 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 18 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `OvrsDrvtOrdPrc` | 해외파생주문가격 | Y | Number | 30.11 |  |
| `AbrdFutsOrdPtnCode` | 해외선물주문유형코드 | Y | String | 1 |  |

**CIDBQ01400OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CIDBQ01500 · 해외선물 미결제잔고내역 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ01500InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `AcntTpCode` | 계좌구분코드 | Y | String | 1 | 1:위탁 |
| `QryDt` | 조회일자 | Y | String | 8 |  |
| `BalTpCode` | 잔고구분코드 | Y | String | 1 | 1:합산 / 2:건별 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CIDBQ01500OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntTpCode` | 계좌구분코드 | Y | String | 1 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `FcmAcntNo` | FCM계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `QryDt` | 조회일자 | Y | String | 8 |  |
| `BalTpCode` | 잔고구분코드 | Y | String | 1 |  |

**CIDBQ01500OutBlock2(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `BaseDt` | 기준일자 | Y | String | 8 |  |
| `Dps` | 예수금 | Y | Number | 16 |  |
| `LpnlAmt` | 청산손익금액 | Y | Number | 19.2 |  |
| `FutsDueBfLpnlAmt` | 선물만기전청산손익금액 | Y | Number | 23.2 |  |
| `FutsDueBfCmsn` | 선물만기전수수료 | Y | Number | 23.2 |  |
| `CsgnMgn` | 위탁증거금액 | Y | Number | 16 |  |
| `MaintMgn` | 유지증거금 | Y | Number | 16 |  |
| `CtlmtAmt` | 신용한도금액 | Y | Number | 23.2 |  |
| `AddMgn` | 추가증거금액 | Y | Number | 16 |  |
| `MgnclRat` | 마진콜율 | Y | Number | 27.1 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `WthdwAbleAmt` | 인출가능금액 | Y | Number | 16 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `IsuNm` | 종목명 | Y | String | 50 |  |
| `CrcyCodeVal` | 통화코드값 | Y | String | 3 |  |
| `OvrsDrvtPrdtCode` | 해외파생상품코드 | Y | String | 10 |  |
| `OvrsDrvtOptTpCode` | 해외파생옵션구분코드 | Y | String | 1 |  |
| `DueDt` | 만기일자 | Y | String | 8 |  |
| `OvrsDrvtXrcPrc` | 해외파생행사가격 | Y | Number | 30.11 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `CmnCodeNm` | 공통코드명 | Y | String | 100 |  |
| `TpCodeNm` | 구분코드명 | Y | String | 50 |  |
| `BalQty` | 잔고수량 | Y | Number | 16 |  |
| `PchsPrc` | 매입가격 | Y | Number | 30.11 |  |
| `OvrsDrvtNowPrc` | 해외파생현재가 | Y | Number | 30.11 |  |
| `AbrdFutsEvalPnlAmt` | 해외선물평가손익금액 | Y | Number | 19.2 |  |
| `CsgnCmsn` | 위탁수수료 | Y | Number | 19.2 |  |
| `PosNo` | 포지션번호 | Y | String | 13 |  |
| `EufOneCmsnAmt` | 거래소비용1수수료금액 | Y | Number | 19.2 |  |
| `EufTwoCmsnAmt` | 거래소비용2수수료금액 | Y | Number | 19.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CIDBQ01800 · 해외선물 주문내역 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ01800InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `OrdDt` | 주문일자 | Y | String | 8 | YYYYMMDD 형식 |
| `ThdayTpCode` | 당일구분코드 | Y | String | 1 | SPACE |
| `OrdStatCode` | 주문상태코드 | Y | String | 1 | 0:전체 / 1:체결 / 2:미체결 |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 | 0:전체 / 1:매도 / 2:매수 |
| `QryTpCode` | 조회구분코드 | Y | String | 1 | 1:역순 / 2:정순 |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 | 00:전체 / 01:일반 / 02:Average / 03:Spread |
| `OvrsDrvtFnoTpCode` | 해외파생선물옵션구분코드 | Y | String | 1 | A:전체 / F:선물 / O:옵션 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ01800OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `OrdDt` | 주문일자 | Y | String | 8 |  |
| `ThdayTpCode` | 당일구분코드 | Y | String | 1 |  |
| `OrdStatCode` | 주문상태코드 | Y | String | 1 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `QryTpCode` | 조회구분코드 | Y | String | 1 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `OvrsDrvtFnoTpCode` | 해외파생선물옵션구분코드 | Y | String | 1 |  |

**CIDBQ01800OutBlock2(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `OvrsFutsOrdNo` | 해외선물주문번호 | Y | String | 10 |  |
| `OvrsFutsOrgOrdNo` | 해외선물원주문번호 | Y | String | 10 |  |
| `FcmOrdNo` | FCM주문번호 | Y | String | 15 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `IsuNm` | 종목명 | Y | String | 50 |  |
| `AbrdFutsXrcPrc` | 해외선물행사가격 | Y | Number | 30.11 |  |
| `FcmAcntNo` | FCM계좌번호 | Y | String | 20 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `BnsTpNm` | 매매구분명 | Y | String | 10 |  |
| `FutsOrdStatCode` | 선물주문상태코드 | Y | String | 1 |  |
| `TpCodeNm` | 구분코드명 | Y | String | 50 | 주문, 접수, 확인, 체결, 소멸, 거부 |
| `FutsOrdTpCode` | 선물주문구분코드 | Y | String | 1 |  |
| `TrdTpNm` | 거래구분명 | Y | String | 20 | 신규, 정정, 취소, 이관, 수관, 소멸, 장애 |
| `AbrdFutsOrdPtnCode` | 해외선물주문유형코드 | Y | String | 1 |  |
| `OrdPtnNm` | 주문유형명 | Y | String | 40 |  |
| `OrdPtnTermTpCode` | 주문유형기간구분코드 | Y | String | 2 |  |
| `CmnCodeNm` | 공통코드명 | Y | String | 100 |  |
| `AppSrtDt` | 적용시작일자 | Y | String | 8 |  |
| `AppEndDt` | 적용종료일자 | Y | String | 8 |  |
| `OvrsDrvtOrdPrc` | 해외파생주문가격 | Y | Number | 30.11 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OvrsDrvtExecIsuCode` | 해외파생체결종목코드 | Y | String | 30 |  |
| `ExecIsuNm` | 체결종목명 | Y | String | 50 |  |
| `ExecBnsTpCode` | 체결매매구분코드 | Y | String | 1 |  |
| `ExecBnsTpNm` | 체결매매구분명 | Y | String | 10 |  |
| `AbrdFutsExecPrc` | 해외선물체결가격 | Y | Number | 30.11 |  |
| `ExecQty` | 체결수량 | Y | Number | 16 |  |
| `OrdCndiPrc` | 주문조건가격 | Y | Number | 30.11 |  |
| `OvrsDrvtNowPrc` | 해외파생현재가 | Y | Number | 30.11 |  |
| `MdfyQty` | 정정수량 | Y | Number | 16 |  |
| `CancQty` | 취소수량 | Y | Number | 16 |  |
| `RjtQty` | 거부수량 | Y | Number | 13 |  |
| `CnfQty` | 확인수량 | Y | Number | 16 |  |
| `UnercQty` | 미체결수량 | Y | Number | 16 |  |
| `CvrgYn` | 반대매매여부 | Y | String | 1 |  |
| `RegTmnlNo` | 등록단말번호 | Y | String | 3 |  |
| `RegBrnNo` | 등록지점번호 | Y | String | 3 |  |
| `RegUserId` | 등록사용자ID | Y | String | 16 |  |
| `OrdDt` | 주문일자 | Y | String | 8 |  |
| `OrdTime` | 주문시각 | Y | String | 9 |  |
| `OvrsOptXrcRsvTpCode` | 해외옵션행사예약구분코드 | Y | String | 1 | 1:만기행사 |
| `OvrsDrvtOptTpCode` | 해외파생옵션구분코드 | Y | String | 1 |  |
| `SprdBaseIsuYn` | 스프레드기준종목여부 | Y | String | 1 |  |
| `OvrsFutsOrdDt` | 해외선물주문일자 | Y | String | 8 |  |
| `OvrsFutsOrdNo2` | 해외선물주문번호2 | Y | String | 10 |  |
| `OvrsFutsOrgOrdNo2` | 해외선물원주문번호2 | Y | String | 10 |  |
| `OvrsDrvtIsuCode2` | 해외파생종목코드2 | Y | String | 30 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CIDBQ02400 · 해외선물 주문체결내역 상세 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ02400InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `QrySrtDt` | 조회시작일자 | Y | String | 8 | YYYYMMDD 형식 / 과거조회시는 사용 / 당일조회시는 공백 |
| `QryEndDt` | 조회종료일자 | Y | String | 8 | YYYYMMDD 형식 / 과거조회시는 사용 / 당일조회시는 공백 |
| `ThdayTpCode` | 당일구분코드 | Y | String | 1 | 0:과거조회 / 1:당일조회 |
| `OrdStatCode` | 주문상태코드 | Y | String | 1 | 0:전체 / 1:체결 / 2:미체결 |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 | 0:전체 / 1:매도 / 2:매수 |
| `QryTpCode` | 조회구분코드 | Y | String | 1 | 1:역순 / 2:정순 |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 | 00:전체 / 01:일반 / 02:Average / 03:Spread |
| `OvrsDrvtFnoTpCode` | 해외파생선물옵션구분코드 | Y | String | 1 | A:전체 / F:선물 / O:옵션 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ02400OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `QrySrtDt` | 조회시작일자 | Y | String | 8 |  |
| `QryEndDt` | 조회종료일자 | Y | String | 8 |  |
| `ThdayTpCode` | 당일구분코드 | Y | String | 1 |  |
| `OrdStatCode` | 주문상태코드 | Y | String | 1 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `QryTpCode` | 조회구분코드 | Y | String | 1 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `OvrsDrvtFnoTpCode` | 해외파생선물옵션구분코드 | Y | String | 1 |  |

**CIDBQ02400OutBlock2(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `OrdDt` | 주문일자 | Y | String | 8 |  |
| `OvrsFutsOrdNo` | 해외선물주문번호 | Y | String | 10 |  |
| `OvrsFutsOrgOrdNo` | 해외선물원주문번호 | Y | String | 10 |  |
| `FcmOrdNo` | FCM주문번호 | Y | String | 15 |  |
| `ExecDt` | 체결일자 | Y | String | 8 |  |
| `OvrsFutsExecNo` | 해외선물체결번호 | Y | String | 10 |  |
| `FcmAcntNo` | FCM계좌번호 | Y | String | 20 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `IsuNm` | 종목명 | Y | String | 50 |  |
| `AbrdFutsXrcPrc` | 해외선물행사가격 | Y | Number | 30.11 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 | 0:전체 / 1:매도 / 2:매수 |
| `BnsTpNm` | 매매구분명 | Y | String | 10 |  |
| `FutsOrdStatCode` | 선물주문상태코드 | Y | String | 1 | 0:전체 / 1:체결 / 2:미체결 |
| `TpCodeNm` | 구분코드명 | Y | String | 50 | 신규, 정정, 취소, 이관, 수관, 소멸, 장애 |
| `FutsOrdTpCode` | 선물주문구분코드 | Y | String | 1 | 공백 |
| `TrdTpNm` | 거래구분명 | Y | String | 20 | 주문, 접수, 확인, 체결, 소멸, 거부 |
| `AbrdFutsOrdPtnCode` | 해외선물주문유형코드 | Y | String | 1 | 공백 |
| `OrdPtnNm` | 주문유형명 | Y | String | 40 | 시장가, 지정가, Stop Market, Stop Limit |
| `OrdPtnTermTpCode` | 주문유형기간구분코드 | Y | String | 2 | 공백 |
| `CmnCodeNm` | 공통코드명 | Y | String | 100 | 일반, Spread |
| `AppSrtDt` | 적용시작일자 | Y | String | 8 |  |
| `AppEndDt` | 적용종료일자 | Y | String | 8 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OvrsDrvtOrdPrc` | 해외파생주문가격 | Y | Number | 30.11 |  |
| `OvrsDrvtExecIsuCode` | 해외파생체결종목코드 | Y | String | 30 |  |
| `ExecIsuNm` | 체결종목명 | Y | String | 50 |  |
| `ExecBnsTpCode` | 체결매매구분코드 | Y | String | 1 |  |
| `ExecBnsTpNm` | 체결매매구분명 | Y | String | 10 |  |
| `ExecQty` | 체결수량 | Y | Number | 16 |  |
| `AbrdFutsExecPrc` | 해외선물체결가격 | Y | Number | 30.11 |  |
| `OrdCndiPrc` | 주문조건가격 | Y | Number | 30.11 |  |
| `OvrsDrvtNowPrc` | 해외파생현재가 | Y | Number | 30.11 |  |
| `UnercQty` | 미체결수량 | Y | Number | 16 |  |
| `TrxStatCode` | 처리상태코드 | Y | String | 2 |  |
| `TrxStatCodeNm` | 처리상태코드명 | Y | String | 40 | 체결, 체결취소 |
| `CsgnCmsn` | 위탁수수료 | Y | Number | 19.2 |  |
| `FcmCmsn` | FCM수수료 | Y | Number | 21.4 |  |
| `ThcoCmsn` | 당사수수료 | Y | Number | 19.2 |  |
| `MdaCode` | 매체코드 | Y | String | 2 | 00 창구 / 22 아이폰 / 23 안드로이드 / 41 API / 43 로보API / 85 HTS / 96 최종결제 / LP 로스컷 / SK CashCall / SO 조건주문 |
| `MdaCodeNm` | 매체코드명 | Y | String | 40 |  |
| `RegTmnlNo` | 등록단말번호 | Y | String | 3 |  |
| `RegUserId` | 등록사용자ID | Y | String | 16 |  |
| `OrdSndDttm` | 주문발송일시 | Y | String | 17 |  |
| `ExecDttm` | 체결일시 | Y | String | 17 |  |
| `EufOneCmsnAmt` | 거래소비용1수수료금액 | Y | Number | 19.2 |  |
| `EufTwoCmsnAmt` | 거래소비용2수수료금액 | Y | Number | 19.2 |  |
| `LchOneCmsnAmt` | 런던청산소1수수료금액 | Y | Number | 19.2 |  |
| `LchTwoCmsnAmt` | 런던청산소2수수료금액 | Y | Number | 19.2 |  |
| `TrdOneCmsnAmt` | 거래1수수료금액 | Y | Number | 19.2 |  |
| `TrdTwoCmsnAmt` | 거래2수수료금액 | Y | Number | 19.2 |  |
| `TrdThreeCmsnAmt` | 거래3수수료금액 | Y | Number | 19.2 |  |
| `StrmOneCmsnAmt` | 단기1수수료금액 | Y | Number | 19.2 |  |
| `StrmTwoCmsnAmt` | 단기2수수료금액 | Y | Number | 19.2 |  |
| `StrmThreeCmsnAmt` | 단기3수수료금액 | Y | Number | 19.2 |  |
| `TransOneCmsnAmt` | 전달1수수료금액 | Y | Number | 19.2 |  |
| `TransTwoCmsnAmt` | 전달2수수료금액 | Y | Number | 19.2 |  |
| `TransThreeCmsnAmt` | 전달3수수료금액 | Y | Number | 19.2 |  |
| `TransFourCmsnAmt` | 전달4수수료금액 | Y | Number | 19.2 |  |
| `OvrsOptXrcRsvTpCode` | 해외옵션행사예약구분코드 | Y | String | 1 | 1:만기행사 |
| `OvrsDrvtOptTpCode` | 해외파생옵션구분코드 | Y | String | 1 |  |
| `SprdBaseIsuYn` | 스프레드기준종목여부 | Y | String | 1 |  |
| `OvrsDrvtIsuCode2` | 해외파생종목코드2 | Y | String | 30 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CIDBQ03000 · 해외선물 예수금/잔고현황  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ03000InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `AcntTpCode` | 계좌구분코드 | Y | String | 1 | 1 : 위탁계좌 2 : 중개계좌 |
| `TrdDt` | 거래일자 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ03000OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntTpCode` | 계좌구분코드 | Y | String | 1 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `AcntPwd` | 계좌비밀번호 | Y | String | 8 |  |
| `TrdDt` | 거래일자 | Y | String | 8 |  |

**CIDBQ03000OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `TrdDt` | 거래일자 | Y | String | 8 |  |
| `CrcyObjCode` | 통화대상코드 | Y | String | 12 |  |
| `OvrsFutsDps` | 해외선물예수금 | Y | Number | 23.2 |  |
| `CustmMnyioAmt` | 고객입출금금액 | Y | Number | 19.2 |  |
| `AbrdFutsLqdtPnlAmt` | 해외선물청산손익금액 | Y | Number | 19.2 |  |
| `AbrdFutsCmsnAmt` | 해외선물수수료금액 | Y | Number | 19.2 |  |
| `PrexchDps` | 가환전예수금 | Y | Number | 19.2 |  |
| `EvalAssetAmt` | 평가자산금액 | Y | Number | 19.2 |  |
| `AbrdFutsCsgnMgn` | 해외선물위탁증거금액 | Y | Number | 19.2 |  |
| `AbrdFutsAddMgn` | 해외선물추가증거금액 | Y | Number | 19.2 |  |
| `AbrdFutsWthdwAbleAmt` | 해외선물인출가능금액 | Y | Number | 19.2 |  |
| `AbrdFutsOrdAbleAmt` | 해외선물주문가능금액 | Y | Number | 19.2 |  |
| `AbrdFutsEvalPnlAmt` | 해외선물평가손익금액 | Y | Number | 19.2 |  |
| `LastSettPnlAmt` | 최종결제손익금액 | Y | Number | 19.2 |  |
| `OvrsOptSettAmt` | 해외옵션결제금액 | Y | Number | 19.2 |  |
| `OvrsOptBalEvalAmt` | 해외옵션잔고평가금액 | Y | Number | 19.2 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CIDBQ05300 · 해외선물 예탁자산 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ05300InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `OvrsAcntTpCode` | 해외계좌구분코드 | Y | String | 1 | 1:위탁 |
| `CrcyCode` | 통화코드 | Y | String | 3 | ALL:전체 CAD:캐나다 달러 CHF:스위스 프랑 EUR:유럽연합 유로 GBP:영국 파운드 HKD:홍콩 달러 JPY:일본 엔 SGD:싱가포르 달러 USD:미국 달러 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBQ05300OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OvrsAcntTpCode` | 해외계좌구분코드 | Y | String | 1 |  |
| `FcmAcntNo` | FCM계좌번호 | Y | String | 20 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `AcntPwd` | 계좌비밀번호 | Y | String | 8 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |

**CIDBQ05300OutBlock2
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `OvrsFutsDps` | 해외선물예수금 | Y | Number | 23.2 |  |
| `AbrdFutsCsgnMgn` | 해외선물위탁증거금액 | Y | Number | 19.2 |  |
| `OvrsFutsSplmMgn` | 해외선물추가증거금 | Y | Number | 23.2 |  |
| `CustmLpnlAmt` | 고객청산손익금액 | Y | Number | 19.2 |  |
| `AbrdFutsEvalPnlAmt` | 해외선물평가손익금액 | Y | Number | 19.2 |  |
| `AbrdFutsCmsnAmt` | 해외선물수수료금액 | Y | Number | 19.2 |  |
| `AbrdFutsEvalDpstgTotAmt` | 해외선물평가예탁총금액 | Y | Number | 19.2 |  |
| `Xchrat` | 환율 | Y | Number | 15.4 |  |
| `FcurrRealMxchgAmt` | 외화실환전금액 | Y | Number | 19.2 |  |
| `AbrdFutsWthdwAbleAmt` | 해외선물인출가능금액 | Y | Number | 19.2 |  |
| `AbrdFutsOrdAbleAmt` | 해외선물주문가능금액 | Y | Number | 19.2 |  |
| `FutsDueNarrvLqdtPnlAmt` | 선물만기미도래청산손익금액 | Y | Number | 19.2 |  |
| `FutsDueNarrvCmsn` | 선물만기미도래수수료 | Y | Number | 19.2 |  |
| `AbrdFutsLqdtPnlAmt` | 해외선물청산손익금액 | Y | Number | 19.2 |  |
| `OvrsFutsDueCmsn` | 해외선물만기수수료 | Y | Number | 19.2 |  |
| `OvrsFutsOptBuyAmt` | 해외선물옵션매수금액 | Y | Number | 23.2 |  |
| `OvrsFutsOptSellAmt` | 해외선물옵션매도금액 | Y | Number | 23.2 |  |
| `OptBuyMktWrthAmt` | 옵션매수시장가치금액 | Y | Number | 19.2 |  |
| `OptSellMktWrthAmt` | 옵션매도시장가치금액 | Y | Number | 19.2 |  |

**CIDBQ05300OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OvrsFutsDps` | 해외선물예수금 | Y | Number | 23.2 |  |
| `AbrdFutsLqdtPnlAmt` | 해외선물청산손익금액 | Y | Number | 19.2 |  |
| `FutsDueNarrvLqdtPnlAmt` | 선물만기미도래청산손익금액 | Y | Number | 19.2 |  |
| `AbrdFutsEvalPnlAmt` | 해외선물평가손익금액 | Y | Number | 19.2 |  |
| `AbrdFutsEvalDpstgTotAmt` | 해외선물평가예탁총금액 | Y | Number | 19.2 |  |
| `CustmLpnlAmt` | 고객청산손익금액 | Y | Number | 19.2 |  |
| `OvrsFutsDueCmsn` | 해외선물만기수수료 | Y | Number | 19.2 |  |
| `FcurrRealMxchgAmt` | 외화실환전금액 | Y | Number | 19.2 |  |
| `AbrdFutsCmsnAmt` | 해외선물수수료금액 | Y | Number | 19.2 |  |
| `FutsDueNarrvCmsn` | 선물만기미도래수수료 | Y | Number | 19.2 |  |
| `AbrdFutsCsgnMgn` | 해외선물위탁증거금액 | Y | Number | 19.2 |  |
| `OvrsFutsMaintMgn` | 해외선물유지증거금 | Y | Number | 19.2 |  |
| `OvrsFutsOptBuyAmt` | 해외선물옵션매수금액 | Y | Number | 23.2 |  |
| `OvrsFutsOptSellAmt` | 해외선물옵션매도금액 | Y | Number | 23.2 |  |
| `CtlmtAmt` | 신용한도금액 | Y | Number | 23.2 |  |
| `OvrsFutsSplmMgn` | 해외선물추가증거금 | Y | Number | 23.2 |  |
| `MgnclRat` | 마진콜율 | Y | Number | 27.1 |  |
| `AbrdFutsOrdAbleAmt` | 해외선물주문가능금액 | Y | Number | 19.2 |  |
| `AbrdFutsWthdwAbleAmt` | 해외선물인출가능금액 | Y | Number | 19.2 |  |
| `OptBuyMktWrthAmt` | 옵션매수시장가치금액 | Y | Number | 19.2 |  |
| `OptSellMktWrthAmt` | 옵션매도시장가치금액 | Y | Number | 19.2 |  |
| `OvrsOptSettAmt` | 해외옵션결제금액 | Y | Number | 19.2 |  |
| `OvrsOptBalEvalAmt` | 해외옵션잔고평가금액 | Y | Number | 19.2 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CIDEQ00800 · 일자별 미결제 잔고내역  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDEQ00800InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `TrdDt` | 거래일자 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDEQ00800OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `AcntPwd` | 계좌비밀번호 | Y | String | 8 |  |
| `TrdDt` | 거래일자 | Y | String | 8 |  |

**CIDEQ00800OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `TrdDt` | 거래일자 | Y | String | 8 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `BnsTpNm` | 매매구분명 | Y | String | 10 |  |
| `BalQty` | 잔고수량 | Y | Number | 16 |  |
| `LqdtAbleQty` | 청산가능수량 | Y | Number | 16 |  |
| `PchsPrc` | 매입가격 | Y | Number | 30.11 |  |
| `OvrsDrvtNowPrc` | 해외파생현재가 | Y | Number | 30.11 |  |
| `AbrdFutsEvalPnlAmt` | 해외선물평가손익금액 | Y | Number | 19.2 |  |
| `CustmBalAmt` | 고객잔고금액 | Y | Number | 19.2 |  |
| `FcurrEvalAmt` | 외화평가금액 | Y | Number | 21.4 |  |
| `IsuNm` | 종목명 | Y | String | 50 |  |
| `CrcyCodeVal` | 통화코드값 | Y | String | 3 |  |
| `OvrsDrvtPrdtCode` | 해외파생상품코드 | Y | String | 10 |  |
| `DueDt` | 만기일자 | Y | String | 8 |  |
| `PrcntrAmt` | 계약당금액 | Y | Number | 19.2 |  |
| `FcurrEvalPnlAmt` | 외화평가손익금액 | Y | Number | 21.4 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [해외선물] 주문 — `/overseas-futureoption/order` (3 TR)

### CIDBT00100 · 해외선물 신규주문  (초당 5)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBT00100InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `OrdDt` | 주문일자 | Y | String | 8 | YYYYMMDD 형식 |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `FutsOrdTpCode` | 선물주문구분코드 | Y | String | 1 | 1:신규 |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 | 1:매도 / 2:매수 |
| `AbrdFutsOrdPtnCode` | 해외선물주문유형코드 | Y | String | 1 | 1:시장가 / 2:지정가 |
| `CrcyCode` | 통화코드 | Y | String | 3 | SPACE |
| `OvrsDrvtOrdPrc` | 해외파생주문가격 | Y | Number | 30.11 |  |
| `CndiOrdPrc` | 조건주문가격 | Y | Number | 30.11 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `PrdtCode` | 상품코드 | Y | String | 6 | SPACE |
| `DueYymm` | 만기년월 | Y | String | 6 | SPACE |
| `ExchCode` | 거래소코드 | Y | String | 10 | SPACE |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CIDBT00100OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdDt` | 주문일자 | Y | String | 8 |  |
| `BrnCode` | 지점코드 | Y | String | 7 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `FutsOrdTpCode` | 선물주문구분코드 | Y | String | 1 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `AbrdFutsOrdPtnCode` | 해외선물주문유형코드 | Y | String | 1 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `OvrsDrvtOrdPrc` | 해외파생주문가격 | Y | Number | 30.11 |  |
| `CndiOrdPrc` | 조건주문가격 | Y | Number | 30.11 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `PrdtCode` | 상품코드 | Y | String | 6 |  |
| `DueYymm` | 만기년월 | Y | String | 6 |  |
| `ExchCode` | 거래소코드 | Y | String | 10 |  |

**CIDBT00100OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `OvrsFutsOrdNo` | 해외선물주문번호 | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CIDBT00900 · 해외선물 정정주문  (초당 5)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBT00900InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `OrdDt` | 주문일자 | Y | String | 8 | YYYYMMDD 형식 |
| `OvrsFutsOrgOrdNo` | 해외선물원주문번호 | Y | String | 10 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `FutsOrdTpCode` | 선물주문구분코드 | Y | String | 1 | 2:정정 |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 | 1:매도 / 2:매수 |
| `FutsOrdPtnCode` | 선물주문유형코드 | Y | String | 1 | 2:지정가 |
| `CrcyCodeVal` | 통화코드값 | Y | String | 3 | SPACE |
| `OvrsDrvtOrdPrc` | 해외파생주문가격 | Y | Number | 30.11 |  |
| `CndiOrdPrc` | 조건주문가격 | Y | Number | 30.11 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OvrsDrvtPrdtCode` | 해외파생상품코드 | Y | String | 10 | SPACE |
| `DueYymm` | 만기년월 | Y | String | 6 | SPACE |
| `ExchCode` | 거래소코드 | Y | String | 10 | SPACE |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CIDBT00900OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdDt` | 주문일자 | Y | String | 8 |  |
| `RegBrnNo` | 등록지점번호 | Y | String | 3 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `OvrsFutsOrgOrdNo` | 해외선물원주문번호 | Y | String | 10 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `FutsOrdTpCode` | 선물주문구분코드 | Y | String | 1 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `FutsOrdPtnCode` | 선물주문유형코드 | Y | String | 1 |  |
| `CrcyCodeVal` | 통화코드값 | Y | String | 3 |  |
| `OvrsDrvtOrdPrc` | 해외파생주문가격 | Y | Number | 30.11 |  |
| `CndiOrdPrc` | 조건주문가격 | Y | Number | 30.11 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OvrsDrvtPrdtCode` | 해외파생상품코드 | Y | String | 10 |  |
| `DueYymm` | 만기년월 | Y | String | 6 |  |
| `ExchCode` | 거래소코드 | Y | String | 10 |  |

**CIDBT00900OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `OvrsFutsOrdNo` | 해외선물주문번호 | Y | String | 10 |  |
| `InnerMsgCnts` | 내부메시지내용 | Y | String | 80 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CIDBT01000 · 해외선물 취소주문  (초당 5)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CIDBT01000InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `OrdDt` | 주문일자 | Y | String | 8 | YYYYMMDD 형식 |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `OvrsFutsOrgOrdNo` | 해외선물원주문번호 | Y | String | 10 |  |
| `FutsOrdTpCode` | 선물주문구분코드 | Y | String | 1 | 3:취소 |
| `PrdtTpCode` | 상품구분코드 | Y | String | 2 | SPACE |
| `ExchCode` | 거래소코드 | Y | String | 10 | SPACE |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CIDBT01000OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdDt` | 주문일자 | Y | String | 8 |  |
| `BrnNo` | 지점번호 | Y | String | 3 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `IsuCodeVal` | 종목코드값 | Y | String | 30 |  |
| `OvrsFutsOrgOrdNo` | 해외선물원주문번호 | Y | String | 10 |  |
| `FutsOrdTpCode` | 선물주문구분코드 | Y | String | 1 |  |
| `PrdtTpCode` | 상품구분코드 | Y | String | 2 |  |
| `ExchCode` | 거래소코드 | Y | String | 10 |  |

**CIDBT01000OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `OvrsFutsOrdNo` | 해외선물주문번호 | Y | String | 10 |  |
| `InnerMsgCnts` | 내부메시지내용 | Y | String | 80 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [해외주식] 주문 — `/overseas-stock/order` (4 TR)

### COSAT00301 · 미국시장주문 API  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**COSAT00301InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 | 00001 |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 | 01 : 매도주문 / 02 : 매수주문 / 08 : 취소주문 |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 | 취소주문인 경우만 필수 입력 |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 | 81 : 뉴욕거래소 / 82 : NASDAQ |
| `IsuNo` | 종목번호 | Y | String | 12 | 단축종목코드 / ex.TSLA |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OvrsOrdPrc` | 해외주문가 | Y | Number | 28.7 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 | 00@지정가 / M1@LOO / M2@LOC / / 매도인경우 호가유형 확대 / 03@시장가 / M3@MOO / M4@MOC |
| `BrkTpCode` | 중개인구분코드 | Y | String | 2 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**COSAT00301OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OvrsOrdPrc` | 해외주문가 | Y | Number | 28.7 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `RegCommdaCode` | 등록통신매체코드 | Y | String | 2 |  |
| `BrkTpCode` | 중개인구분코드 | Y | String | 2 |  |

**COSAT00301OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |

### COSAT00311 · 미국시장정정주문 API  (초당 10)

_요청_

**COSAT00311InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 | 00001 |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 | 07@정정주문 |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 | 81@뉴욕거래소 / 82@NASDAQ |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 | 0 입력 |
| `OvrsOrdPrc` | 해외주문가 | Y | Number | 28.7 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `BrkTpCode` | 중개인구분코드 | Y | String | 2 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `COSAT00311OutBlock1` | COSAT00311OutBlock1 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `OrgOrdNo` | 원주문번호 | Y | Object | 10 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdQty` | 주문수량 | Y | Object | 16 |  |
| `OvrsOrdPrc` | 해외주문가 | Y | Object | 28.7 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `RegCommdaCode` | 등록통신매체코드 | Y | String | 2 |  |
| `BrkTpCode` | 중개인구분코드 | Y | String | 2 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `COSAT00311OutBlock2` | COSAT00311OutBlock2 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `OrdNo` | 주문번호 | Y | Object | 10 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |

### COSMT00300 · 해외증권 매도상환주문(미국)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `COSMT00300InBlock1` | COSMT00300InBlock1 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `OrgOrdNo` | 원주문번호 | Y | Object | 10 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdQty` | 주문수량 | Y | Object | 16 |  |
| `OvrsOrdPrc` | 해외주문가 | Y | Object | 28.7 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `BrkTpCode` | 중개인구분코드 | Y | String | 2 |  |
| `MgntrnCode` | 신용거래코드 | Y | String | 3 |  |
| `LoanDt` | 대출일자 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `LoanDtlClssCode` | 대출상세분류코드 | Y | String | 2 |  |
| `COSMT00300OutBlock1` | COSMT00300OutBlock1 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `OrgOrdNo` | 원주문번호 | Y | Object | 10 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `InptPwd` | 입력비밀번호 | Y | String | 8 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdQty` | 주문수량 | Y | Object | 16 |  |
| `OvrsOrdPrc` | 해외주문가 | Y | Object | 28.7 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `RegCommdaCode` | 등록통신매체코드 | Y | String | 2 |  |
| `BrkTpCode` | 중개인구분코드 | Y | String | 2 |  |
| `MgntrnCode` | 신용거래코드 | Y | String | 3 |  |
| `LoanDt` | 대출일자 | Y | String | 8 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `LoanDtlClssCode` | 대출상세분류코드 | Y | String | 2 |  |
| `COSMT00300OutBlock2` | COSMT00300OutBlock2 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `OrdNo` | 주문번호 | Y | Object | 10 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 40 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |

### COSAT00400 · 해외주식 예약주문 등록 및 취소  (초당 1)

> **정정 주석 — 2026-08-10 포털 라이브 수집 대조.** 아래 표는 2026-06-30 추출본 그대로 유지. 2026-08-10 포털 라이브 수집에서는 요청 `COSAT00400InBlock1`의 3개 필드에 코드값 설명이 확인됨 — `TrxTpCode` 처리구분코드: `0 : 등록 / 2 : 취소` · `OrdprcPtnCode` 호가유형코드: `00 : 지정가 / A2 : TWAP / A3 : VWAP` · `RsvOrdCndiCode` 예약주문조건코드: `00 : 일반예약주문 / 01 : 동일조건 반복예약주문 / 02 : 미체결수량 반복예약주문`. (응답 블록의 동명 필드는 원본에도 설명 없음.)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `COSAT00400InBlock1` | COSAT00400InBlock1 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `TrxTpCode` | 처리구분코드 | Y | String | 1 |  |
| `CntryCode` | 국가코드 | Y | String | 3 |  |
| `RsvOrdInptDt` | 예약주문입력일자 | Y | String | 8 |  |
| `RsvOrdNo` | 예약주문번호 | Y | Object | 10 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `FcurrMktCode` | 외화시장코드 | Y | String | 2 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdQty` | 주문수량 | Y | Object | 16 |  |
| `OvrsOrdPrc` | 해외주문가 | Y | Object | 28.7 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `RsvOrdSrtDt` | 예약주문시작일자 | Y | String | 8 |  |
| `RsvOrdEndDt` | 예약주문종료일자 | Y | String | 8 |  |
| `RsvOrdCndiCode` | 예약주문조건코드 | Y | String | 2 |  |
| `MgntrnCode` | 신용거래코드 | Y | String | 3 |  |
| `LoanDt` | 대출일자 | Y | String | 8 |  |
| `LoanDtlClssCode` | 대출상세분류코드 | Y | String | 2 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `COSAT00400OutBlock1` | COSAT00400OutBlock1 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `TrxTpCode` | 처리구분코드 | Y | String | 1 |  |
| `CntryCode` | 국가코드 | Y | String | 3 |  |
| `RsvOrdInptDt` | 예약주문입력일자 | Y | String | 8 |  |
| `RsvOrdNo` | 예약주문번호 | Y | Object | 10 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `FcurrMktCode` | 외화시장코드 | Y | String | 2 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `OrdQty` | 주문수량 | Y | Object | 16 |  |
| `OvrsOrdPrc` | 해외주문가 | Y | Object | 28.7 |  |
| `RegCommdaCode` | 등록통신매체코드 | Y | String | 2 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `RsvOrdSrtDt` | 예약주문시작일자 | Y | String | 8 |  |
| `RsvOrdEndDt` | 예약주문종료일자 | Y | String | 8 |  |
| `RsvOrdCndiCode` | 예약주문조건코드 | Y | String | 2 |  |
| `MgntrnCode` | 신용거래코드 | Y | String | 3 |  |
| `LoanDt` | 대출일자 | Y | String | 8 |  |
| `LoanDtlClssCode` | 대출상세분류코드 | Y | String | 2 |  |
| `COSAT00400OutBlock2` | COSAT00400OutBlock2 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `RsvOrdNo` | 예약주문번호 | Y | Object | 10 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |


## [업종] 차트 — `/indtp/chart` (3 TR)

### t8408 · 업종차트(틱/n틱)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8408InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 3 |  |
| `ncnt` | 단위(n틱) | Y | Number | 4 |  |
| `qrycnt` | 요청건수(최대-압축:2000비압축:500) | Y | Number | 4 | 요청건수 / 압축모듈인 경우 최대 2000건까지 조회가능. / 비압축인 경우 최대 500건까지 조회가능 |
| `nday` | 조회영업일수(0:미사용1>=사용) | Y | String | 1 | 0:미사용 |
| `sdate` | 시작일자 | Y | String | 8 | 기본값 : Space / (edate(필수입력) 기준으로 qrycnt 만큼 조회) / / 조회구간을 설정하여 필터링 하고 싶은 경우 입력 |
| `stime` | 시작시간(현재미사용) | Y | String | 6 |  |
| `edate` | 종료일자 | Y | String | 8 | 처음조회기준일(LE) / 처음조회일 경우 이 값 기준으로 조회 / ("99999999" 혹은 '당일') |
| `etime` | 종료시간(현재미사용) | Y | String | 6 |  |
| `cts_date` | 연속일자 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_date 값으로 설정 |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 | N:비압축 모듈 / Y: 압 축 모듈 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8408OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 3 |  |
| `jisiga` | 전일시가 | Y | Number | 10.2 |  |
| `jihigh` | 전일고가 | Y | Number | 10.2 |  |
| `jilow` | 전일저가 | Y | Number | 10.2 |  |
| `jiclose` | 전일종가 | Y | Number | 10.2 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 10.2 |  |
| `dihigh` | 당일고가 | Y | Number | 10.2 |  |
| `dilow` | 당일저가 | Y | Number | 10.2 |  |
| `diclose` | 당일종가 | Y | Number | 10.2 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**t8408OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 10.2 |  |
| `high` | 고가 | Y | Number | 10.2 |  |
| `low` | 저가 | Y | Number | 10.2 |  |
| `close` | 종가 | Y | Number | 10.2 |  |
| `jdiff_vol` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8409 · 업종차트(N분)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8409InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 3 |  |
| `ncnt` | 단위(n분) | Y | Number | 4 | 0:30초 / 1: 1분 / 2: 2분 / ..... / n: n분 |
| `qrycnt` | 요청건수(최대-압축:2000비압축:500) | Y | Number | 4 | 요청건수 / 압축모듈인 경우 최대 2000건까지 조회가능. / 비압축인 경우 최대 500건까지 조회가능 |
| `nday` | 조회영업일수(0:미사용1>=사용) | Y | String | 1 | 0:미사용 |
| `sdate` | 시작일자 | Y | String | 8 | 기본값 : Space / (edate(필수입력) 기준으로 qrycnt 만큼 조회) / / 조회구간을 설정하여 필터링 하고 싶은 경우 입력 |
| `stime` | 시작시간(현재미사용) | Y | String | 6 |  |
| `edate` | 종료일자 | Y | String | 8 | 처음조회기준일(LE) / 처음조회일 경우 이 값 기준으로 조회 / ("99999999" 혹은 '당일') |
| `etime` | 종료시간(현재미사용) | Y | String | 6 |  |
| `cts_date` | 연속일자 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_date 값으로 설정 |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 | N:비압축 모듈 / Y: 압 축 모듈 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8409OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 3 |  |
| `jisiga` | 전일시가 | Y | Number | 10.2 |  |
| `jihigh` | 전일고가 | Y | Number | 10.2 |  |
| `jilow` | 전일저가 | Y | Number | 10.2 |  |
| `jiclose` | 전일종가 | Y | Number | 10.2 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 10.2 |  |
| `dihigh` | 당일고가 | Y | Number | 10.2 |  |
| `dilow` | 당일저가 | Y | Number | 10.2 |  |
| `diclose` | 당일종가 | Y | Number | 10.2 |  |
| `disvalue` | 당일거래대금 | Y | Number | 12 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 10 |  |
| `s_time` | 업종시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 업종종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**t8409OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 10.2 |  |
| `high` | 고가 | Y | Number | 10.2 |  |
| `low` | 저가 | Y | Number | 10.2 |  |
| `close` | 종가 | Y | Number | 10.2 |  |
| `jdiff_vol` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### t8429 · 업종차트(일주월)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**t8429InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 3 |  |
| `gubun` | 주기구분(2:일3:주4:월) | Y | String | 1 |  |
| `qrycnt` | 요청건수(최대-압축:2000비압축:500) | Y | Number | 4 | 요청건수 / 압축모듈인 경우 최대 2000건까지 조회가능. / 비압축인 경우 최대 500건까지 조회가능 |
| `sdate` | 시작일자 | Y | String | 8 | 기본값 : Space / (edate(필수입력) 기준으로 qrycnt 만큼 조회) / / 조회구간을 설정하여 필터링 하고 싶은 경우 입력 |
| `edate` | 종료일자 | Y | String | 8 | 처음조회기준일(LE) / 처음조회일 경우 이 값 기준으로 조회 / ("99999999" 혹은 '당일') |
| `cts_date` | 연속일자 | Y | String | 8 | 처음 조회시는 Space / 연속 조회시에 이전 조회한 OutBlock의 cts_date 값으로 설정 |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 | N:비압축 모듈 / Y: 압 축 모듈 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**t8429OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `shcode` | 단축코드 | Y | String | 3 |  |
| `jisiga` | 전일시가 | Y | Number | 10.2 |  |
| `jihigh` | 전일고가 | Y | Number | 10.2 |  |
| `jilow` | 전일저가 | Y | Number | 10.2 |  |
| `jiclose` | 전일종가 | Y | Number | 10.2 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 10.2 |  |
| `dihigh` | 당일고가 | Y | Number | 10.2 |  |
| `dilow` | 당일저가 | Y | Number | 10.2 |  |
| `diclose` | 당일종가 | Y | Number | 10.2 |  |
| `disvalue` | 당일거래대금 | Y | Number | 12 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `s_time` | 업종시작시간 | Y | String | 6 |  |
| `e_time` | 업종종료시간 | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**t8429OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 10.2 |  |
| `high` | 고가 | Y | Number | 10.2 |  |
| `low` | 저가 | Y | Number | 10.2 |  |
| `close` | 종가 | Y | Number | 10.2 |  |
| `jdiff_vol` | 거래량 | Y | Number | 12 |  |
| `value` | 거래대금 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [해외선물] 시세 — `/overseas-futureoption/market-data` (14 TR)

### o3101 · 해외선물마스터조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3101InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 입력구분(예비) | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3101OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `Symbol` | 종목코드 | Y | String | 8 |  |
| `SymbolNm` | 종목명 | Y | String | 50 |  |
| `ApplDate` | 종목배치수신일(한국일자) | Y | String | 8 |  |
| `BscGdsCd` | 기초상품코드 | Y | String | 10 |  |
| `BscGdsNm` | 기초상품명 | Y | String | 40 |  |
| `ExchCd` | 거래소코드 | Y | String | 10 |  |
| `ExchNm` | 거래소명 | Y | String | 40 |  |
| `CrncyCd` | 기준통화코드 | Y | String | 3 |  |
| `NotaCd` | 진법구분코드 | Y | String | 3 |  |
| `UntPrc` | 호가단위가격 | Y | Number | 15.9 |  |
| `MnChgAmt` | 최소가격변동금액 | Y | Number | 15.9 |  |
| `RgltFctr` | 가격조정계수 | Y | Number | 15.10 |  |
| `CtrtPrAmt` | 계약당금액 | Y | Number | 15.2 |  |
| `GdsCd` | 상품구분코드 | Y | String | 3 |  |
| `LstngYr` | 월물(년) | Y | String | 4 |  |
| `LstngM` | 월물(월) | Y | String | 1 |  |
| `EcPrc` | 정산가격 | Y | Number | 15.9 |  |
| `DlStrtTm` | 거래시작시간 | Y | String | 6 |  |
| `DlEndTm` | 거래종료시간 | Y | String | 6 |  |
| `DlPsblCd` | 거래가능구분코드 | Y | String | 1 |  |
| `MgnCltCd` | 증거금징수구분코드 | Y | String | 1 |  |
| `OpngMgn` | 개시증거금 | Y | Number | 15.2 |  |
| `MntncMgn` | 유지증거금 | Y | Number | 15.2 |  |
| `OpngMgnR` | 개시증거금율 | Y | Number | 7.3 |  |
| `MntncMgnR` | 유지증거금율 | Y | Number | 7.3 |  |
| `DotGb` | 유효소수점자리수 | Y | Number | 2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3104 · 해외선물 일별체결 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3104InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 조회구분 | Y | String | 1 | 0:일별 1:주별 2:월별 |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `date` | 조회일자 | Y | String | 8 | YYYYMMDD |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3104OutBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `chedate` | 일자 | Y | String | 8 |  |
| `price` | 현재가 | Y | Number | 15.9 |  |
| `sign` | 대비구분 | Y | String | 1 |  |
| `change` | 대비 | Y | Number | 15.9 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `cgubun` | 체결구분 | Y | String | 1 |  |
| `volume` | 누적거래량 | Y | Number | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3105 · 해외선물 현재가(종목정보) 조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3105InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `symbol` | 종목심볼 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3105OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `Symbol` | 종목코드 | Y | String | 8 |  |
| `SymbolNm` | 종목명 | Y | String | 50 |  |
| `ApplDate` | 종목배치수신일 | Y | String | 8 |  |
| `BscGdsCd` | 기초상품코드 | Y | String | 10 |  |
| `BscGdsNm` | 기초상품명 | Y | String | 40 |  |
| `ExchCd` | 거래소코드 | Y | String | 10 |  |
| `ExchNm` | 거래소명 | Y | String | 40 |  |
| `EcCd` | 정산구분코드 | Y | String | 1 |  |
| `CrncyCd` | 기준통화코드 | Y | String | 3 |  |
| `NotaCd` | 진법구분코드 | Y | String | 3 |  |
| `UntPrc` | 호가단위가격 | Y | Number | 15.9 |  |
| `MnChgAmt` | 최소가격변동금액 | Y | Number | 15.9 |  |
| `RgltFctr` | 가격조정계수 | Y | Number | 15.10 |  |
| `CtrtPrAmt` | 계약당금액 | Y | Number | 15.2 |  |
| `LstngMCnt` | 상장개월수 | Y | Number | 2 |  |
| `GdsCd` | 상품구분코드 | Y | String | 3 |  |
| `MrktCd` | 시장구분코드 | Y | String | 3 |  |
| `EminiCd` | Emini구분코드 | Y | String | 1 |  |
| `LstngYr` | 상장년 | Y | String | 4 |  |
| `LstngM` | 상장월 | Y | String | 1 |  |
| `SeqNo` | 월물순서 | Y | Number | 5 |  |
| `LstngDt` | 상장일자 | Y | String | 8 |  |
| `MtrtDt` | 만기일자 | Y | String | 8 |  |
| `FnlDlDt` | 최종거래일 | Y | String | 8 |  |
| `FstTrsfrDt` | 최초인도통지일자 | Y | String | 8 |  |
| `EcPrc` | 정산가격 | Y | Number | 15.9 |  |
| `DlDt` | 거래시작일자(한국) | Y | String | 8 |  |
| `DlStrtTm` | 거래시작시간(한국) | Y | String | 6 |  |
| `DlEndTm` | 거래종료시간(한국) | Y | String | 6 |  |
| `OvsStrDay` | 거래시작일자(현지) | Y | String | 8 |  |
| `OvsStrTm` | 거래시작시간(현지) | Y | String | 6 |  |
| `OvsEndDay` | 거래종료일자(현지) | Y | String | 8 |  |
| `OvsEndTm` | 거래종료시간(현지) | Y | String | 6 |  |
| `DlPsblCd` | 거래가능구분코드 | Y | String | 1 |  |
| `MgnCltCd` | 증거금징수구분코드 | Y | String | 1 |  |
| `OpngMgn` | 개시증거금 | Y | Number | 15.2 |  |
| `MntncMgn` | 유지증거금 | Y | Number | 15.2 |  |
| `OpngMgnR` | 개시증거금율 | Y | Number | 7.3 |  |
| `MntncMgnR` | 유지증거금율 | Y | Number | 7.3 |  |
| `DotGb` | 유효소수점자리수 | Y | Number | 2 |  |
| `TimeDiff` | 시차 | Y | Number | 5 |  |
| `OvsDate` | 현지체결일자 | Y | String | 8 |  |
| `KorDate` | 한국체결일자 | Y | String | 8 |  |
| `TrdTm` | 현지체결시간 | Y | String | 6 |  |
| `RcvTm` | 한국체결시각 | Y | String | 6 |  |
| `TrdP` | 체결가격 | Y | Number | 15.9 |  |
| `TrdQ` | 체결수량 | Y | Number | 10 |  |
| `TotQ` | 누적거래량 | Y | Number | 15 |  |
| `TrdAmt` | 체결거래대금 | Y | Number | 15.2 |  |
| `TotAmt` | 누적거래대금 | Y | Number | 15.2 |  |
| `OpenP` | 시가 | Y | Number | 15.9 |  |
| `HighP` | 고가 | Y | Number | 15.9 |  |
| `LowP` | 저가 | Y | Number | 15.9 |  |
| `CloseP` | 전일종가 | Y | Number | 15.9 |  |
| `YdiffP` | 전일대비 | Y | Number | 15.9 |  |
| `YdiffSign` | 전일대비구분 | Y | String | 1 |  |
| `Cgubun` | 체결구분 | Y | String | 1 |  |
| `Diff` | 등락율 | Y | Number | 6.2 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3106 · 해외선물 현재가호가 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3106InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `symbol` | 종목심볼 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3106OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `symbol` | 종목코드 | Y | String | 8 |  |
| `symbolname` | 종목명 | Y | String | 50 |  |
| `price` | 현재가 | Y | Number | 15.9 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 15.9 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 10 |  |
| `jnilclose` | 전일종가 | Y | Number | 15.9 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `hotime` | 호가수신시간 | Y | String | 6 |  |
| `offerho1` | 매도호가1 | Y | Number | 15.9 |  |
| `bidho1` | 매수호가1 | Y | Number | 15.9 |  |
| `offercnt1` | 매도호가건수1 | Y | Number | 10 |  |
| `bidcnt1` | 매수호가건수1 | Y | Number | 10 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 10 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 10 |  |
| `offerho2` | 매도호가2 | Y | Number | 15.9 |  |
| `bidho2` | 매수호가2 | Y | Number | 15.9 |  |
| `offercnt2` | 매도호가건수2 | Y | Number | 10 |  |
| `bidcnt2` | 매수호가건수2 | Y | Number | 10 |  |
| `offerrem2` | 매도호가수량2 | Y | Number | 10 |  |
| `bidrem2` | 매수호가수량2 | Y | Number | 10 |  |
| `offerho3` | 매도호가3 | Y | Number | 15.9 |  |
| `bidho3` | 매수호가3 | Y | Number | 15.9 |  |
| `offercnt3` | 매도호가건수3 | Y | Number | 10 |  |
| `bidcnt3` | 매수호가건수3 | Y | Number | 10 |  |
| `offerrem3` | 매도호가수량3 | Y | Number | 10 |  |
| `bidrem3` | 매수호가수량3 | Y | Number | 10 |  |
| `offerho4` | 매도호가4 | Y | Number | 15.9 |  |
| `bidho4` | 매수호가4 | Y | Number | 15.9 |  |
| `offercnt4` | 매도호가건수4 | Y | Number | 10 |  |
| `bidcnt4` | 매수호가건수4 | Y | Number | 10 |  |
| `offerrem4` | 매도호가수량4 | Y | Number | 10 |  |
| `bidrem4` | 매수호가수량4 | Y | Number | 10 |  |
| `offerho5` | 매도호가5 | Y | Number | 15.9 |  |
| `bidho5` | 매수호가5 | Y | Number | 15.9 |  |
| `offercnt5` | 매도호가건수5 | Y | Number | 10 |  |
| `bidcnt5` | 매수호가건수5 | Y | Number | 10 |  |
| `offerrem5` | 매도호가수량5 | Y | Number | 10 |  |
| `bidrem5` | 매수호가수량5 | Y | Number | 10 |  |
| `offercnt` | 매도호가건수합 | Y | Number | 10 |  |
| `bidcnt` | 매수호가건수합 | Y | Number | 10 |  |
| `offer` | 매도호가수량합 | Y | Number | 10 |  |
| `bid` | 매수호가수량합 | Y | Number | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3107 · 해외선물 관심종목 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3107InBlock
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `symbol` | 종목심볼 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3107OutBlock
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `symbol` | 종목코드 | Y | String | 8 |  |
| `symbolname` | 종목명 | Y | String | 50 |  |
| `price` | 현재가 | Y | Number | 15.9 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 15.9 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 10 |  |
| `jnilclose` | 전일종가 | Y | Number | 15.9 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `offerho1` | 매도호가1 | Y | Number | 15.9 |  |
| `bidho1` | 매수호가1 | Y | Number | 15.9 |  |
| `offercnt1` | 매도호가건수1 | Y | Number | 10 |  |
| `bidcnt1` | 매수호가건수1 | Y | Number | 10 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 10 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 10 |  |
| `offercnt` | 매도호가건수합 | Y | Number | 10 |  |
| `bidcnt` | 매수호가건수합 | Y | Number | 10 |  |
| `offer` | 매도호가수량합 | Y | Number | 10 |  |
| `bid` | 매수호가수량합 | Y | Number | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3116 · 해외선물 시간대별(Tick)체결 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3116InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 조회구분 | Y | String | 1 | 0:당일 만 사용가능 |
| `shcode` | 단축코드 | Y | String | 8 |  |
| `readcnt` | 조회갯수 | Y | Number | 4 |  |
| `cts_seq` | 순번CTS | Y | Number | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3116OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_seq` | 순번CTS | Y | Number | 8 |  |

**o3116OutBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `ovsdate` | 현지일자 | Y | String | 8 |  |
| `ovstime` | 현지시간 | Y | String | 6 |  |
| `price` | 현재가 | Y | Number | 15.9 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 15.9 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결수량 | Y | Number | 10 |  |
| `volume` | 누적거래량 | Y | Number | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3121 · 해외선물옵션 마스터 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3121InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `MktGb` | 시장구분 | Y | String | 1 | ex) F(선물), O(옵션) |
| `BscGdsCd` | 옵션기초상품코드 | Y | String | 10 | ex) ['시장구분' 옵션의 경우] / 공란(옵션상품 목록), / O_ES(ES상품옵션종목 목록) |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**o3121OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `Symbol` | 종목코드 | Y | String | 16 |  |
| `SymbolNm` | 종목명 | Y | String | 50 |  |
| `ApplDate` | 종목배치수신일(한국일자) | Y | String | 8 |  |
| `BscGdsCd` | 기초상품코드 | Y | String | 10 | 시장구분 공란 시 옵션기초상품코드 받는 필드 |
| `BscGdsNm` | 기초상품명 | Y | String | 40 |  |
| `ExchCd` | 거래소코드 | Y | String | 10 |  |
| `ExchNm` | 거래소명 | Y | String | 40 |  |
| `CrncyCd` | 기준통화코드 | Y | String | 3 |  |
| `NotaCd` | 진법구분코드 | Y | String | 3 |  |
| `UntPrc` | 호가단위가격 | Y | Number | 15.9 |  |
| `MnChgAmt` | 최소가격변동금액 | Y | Number | 15.9 |  |
| `RgltFctr` | 가격조정계수 | Y | Number | 15.10 |  |
| `CtrtPrAmt` | 계약당금액 | Y | Number | 15.2 |  |
| `GdsCd` | 상품구분코드 | Y | String | 3 |  |
| `LstngYr` | 월물(년) | Y | String | 4 |  |
| `LstngM` | 월물(월) | Y | String | 1 |  |
| `EcPrc` | 정산가격 | Y | Number | 15.9 |  |
| `DlStrtTm` | 거래시작시간 | Y | String | 6 |  |
| `DlEndTm` | 거래종료시간 | Y | String | 6 |  |
| `DlPsblCd` | 거래가능구분코드 | Y | String | 1 |  |
| `MgnCltCd` | 증거금징수구분코드 | Y | String | 1 |  |
| `OpngMgn` | 개시증거금 | Y | Number | 15.2 |  |
| `MntncMgn` | 유지증거금 | Y | Number | 15.2 |  |
| `OpngMgnR` | 개시증거금율 | Y | Number | 7.3 |  |
| `MntncMgnR` | 유지증거금율 | Y | Number | 7.3 |  |
| `DotGb` | 유효소수점자리수 | Y | Number | 2 |  |
| `XrcPrc` | 옵션행사가 | Y | String | 15 |  |
| `FdasBasePrc` | 기초자산기준가격 | Y | String | 15 |  |
| `OptTpCode` | 옵션콜풋구분 | Y | String | 1 |  |
| `RgtXrcPtnCode` | 권리행사구분코드 | Y | String | 1 |  |
| `Moneyness` | ATM구분 | Y | String | 1 |  |
| `LastSettPtnCode` | 해외파생기초자산종목코드 | Y | String | 30 |  |
| `OptMinBaseOrcPrc` | 해외옵션최소기준호가 | Y | String | 15 |  |
| `OptMinOrcPrc` | 해외옵션최소호가 | Y | String | 15 |  |
| `ticktype` | ticktype | Y | String | 1 | 2026.01.31 적용예정 / / ** 틱 크기는 가격의 절댓값 기준으로 적용됩니다. / - ticktype = 0 / 10이하 0.05 / 10이상 0.25 / / - ticktype = 1 (NQ) / 5 이하 0.05 / 100 이하 0.25 / 500 이하 0.50 / 500 이상 1.00 / / - ticktype = 2 (ES) / 5이하 0.05 / 20 이하 0.10 / 100 이하 0.25 / 100 이상 0.50 |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3123 · 해외선물옵션 차트 분봉 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3123InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mktgb` | 시장구분 | Y | String | 1 | ex) F(선물), O(옵션) |
| `shcode` | 단축코드 | Y | String | 16 | ex) ADU13,2ESF16_1915 |
| `ncnt` | N분주기 | Y | Number | 4 | ex) 0(30초), 1(1분), 30(30분), … |
| `readcnt` | 조회건수 | Y | Number | 4 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3123OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 16 |  |
| `timediff` | 시차 | Y | Number | 4 |  |
| `readcnt` | 조회건수 | Y | Number | 4 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 6 |  |

**o3123OutBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 현지시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `close` | 종가 | Y | Number | 15.9 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3125 · 해외선물옵션 현재가(종목정보) 조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3125InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mktgb` | 시장구분 | Y | String | 1 | ex) F(선물), O(옵션) |
| `symbol` | 종목심볼 | Y | String | 16 | ex) 2ESF16_1915 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3125OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `Symbol` | 종목코드 | Y | String | 16 |  |
| `SymbolNm` | 종목명 | Y | String | 50 |  |
| `ApplDate` | 종목배치수신일 | Y | String | 8 |  |
| `BscGdsCd` | 기초상품코드 | Y | String | 10 |  |
| `BscGdsNm` | 기초상품명 | Y | String | 40 |  |
| `ExchCd` | 거래소코드 | Y | String | 10 |  |
| `ExchNm` | 거래소명 | Y | String | 40 |  |
| `EcCd` | 정산구분코드 | Y | String | 1 |  |
| `CrncyCd` | 기준통화코드 | Y | String | 3 |  |
| `NotaCd` | 진법구분코드 | Y | String | 3 |  |
| `UntPrc` | 호가단위가격 | Y | Number | 15.9 |  |
| `MnChgAmt` | 최소가격변동금액 | Y | Number | 15.9 |  |
| `RgltFctr` | 가격조정계수 | Y | Number | 15.10 |  |
| `CtrtPrAmt` | 계약당금액 | Y | Number | 15.2 |  |
| `LstngMCnt` | 상장개월수 | Y | Number | 2 |  |
| `GdsCd` | 상품구분코드 | Y | String | 3 |  |
| `MrktCd` | 시장구분코드 | Y | String | 3 |  |
| `EminiCd` | Emini구분코드 | Y | String | 1 |  |
| `LstngYr` | 상장년 | Y | String | 4 |  |
| `LstngM` | 상장월 | Y | String | 1 |  |
| `SeqNo` | 월물순서 | Y | Number | 5 |  |
| `LstngDt` | 상장일자 | Y | String | 8 |  |
| `MtrtDt` | 만기일자 | Y | String | 8 |  |
| `FnlDlDt` | 최종거래일 | Y | String | 8 |  |
| `FstTrsfrDt` | 최초인도통지일자 | Y | String | 8 |  |
| `EcPrc` | 정산가격 | Y | Number | 15.9 |  |
| `DlDt` | 거래시작일자(한국) | Y | String | 8 |  |
| `DlStrtTm` | 거래시작시간(한국) | Y | String | 6 |  |
| `DlEndTm` | 거래종료시간(한국) | Y | String | 6 |  |
| `OvsStrDay` | 거래시작일자(현지) | Y | String | 8 |  |
| `OvsStrTm` | 거래시작시간(현지) | Y | String | 6 |  |
| `OvsEndDay` | 거래종료일자(현지) | Y | String | 8 |  |
| `OvsEndTm` | 거래종료시간(현지) | Y | String | 6 |  |
| `DlPsblCd` | 거래가능구분코드 | Y | String | 1 |  |
| `MgnCltCd` | 증거금징수구분코드 | Y | String | 1 |  |
| `OpngMgn` | 개시증거금 | Y | Number | 15.2 |  |
| `MntncMgn` | 유지증거금 | Y | Number | 15.2 |  |
| `OpngMgnR` | 개시증거금율 | Y | Number | 7.3 |  |
| `MntncMgnR` | 유지증거금율 | Y | Number | 7.3 |  |
| `DotGb` | 유효소수점자리수 | Y | Number | 2 |  |
| `TimeDiff` | 시차 | Y | Number | 5 |  |
| `OvsDate` | 현지체결일자 | Y | String | 8 |  |
| `KorDate` | 한국체결일자 | Y | String | 8 |  |
| `TrdTm` | 현지체결시간 | Y | String | 6 |  |
| `RcvTm` | 한국체결시각 | Y | String | 6 |  |
| `TrdP` | 체결가격 | Y | Number | 15.9 |  |
| `TrdQ` | 체결수량 | Y | Number | 10 |  |
| `TotQ` | 누적거래량 | Y | Number | 15 |  |
| `TrdAmt` | 체결거래대금 | Y | Number | 15.2 |  |
| `TotAmt` | 누적거래대금 | Y | Number | 15.2 |  |
| `OpenP` | 시가 | Y | Number | 15.9 |  |
| `HighP` | 고가 | Y | Number | 15.9 |  |
| `LowP` | 저가 | Y | Number | 15.9 |  |
| `CloseP` | 전일종가 | Y | Number | 15.9 |  |
| `YdiffP` | 전일대비 | Y | Number | 15.9 |  |
| `YdiffSign` | 전일대비구분 | Y | String | 1 |  |
| `Cgubun` | 체결구분 | Y | String | 1 |  |
| `Diff` | 등락율 | Y | Number | 6.2 |  |
| `MinOrcPrc` | 최소호가 | Y | Number | 15.9 |  |
| `MinBaseOrcPrc` | 최소기준호가 | Y | Number | 15.9 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3126 · 해외선물옵션 현재가호가 조회  (초당 2)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3126InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mktgb` | 시장구분 | Y | String | 1 | ex) F(선물), O(옵션) |
| `symbol` | 종목심볼 | Y | String | 16 | ex) 2ESF16_1915 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3126OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `symbolname` | 종목명 | Y | String | 50 |  |
| `price` | 현재가 | Y | Number | 15.9 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 15.9 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 10 |  |
| `jnilclose` | 전일종가 | Y | Number | 15.9 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `hotime` | 호가수신시간 | Y | String | 6 |  |
| `offerho1` | 매도호가1 | Y | Number | 15.9 |  |
| `bidho1` | 매수호가1 | Y | Number | 15.9 |  |
| `offercnt1` | 매도호가건수1 | Y | Number | 10 |  |
| `bidcnt1` | 매수호가건수1 | Y | Number | 10 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 10 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 10 |  |
| `offerho2` | 매도호가2 | Y | Number | 15.9 |  |
| `bidho2` | 매수호가2 | Y | Number | 15.9 |  |
| `offercnt2` | 매도호가건수2 | Y | Number | 10 |  |
| `bidcnt2` | 매수호가건수2 | Y | Number | 10 |  |
| `offerrem2` | 매도호가수량2 | Y | Number | 10 |  |
| `bidrem2` | 매수호가수량2 | Y | Number | 10 |  |
| `offerho3` | 매도호가3 | Y | Number | 15.9 |  |
| `bidho3` | 매수호가3 | Y | Number | 15.9 |  |
| `offercnt3` | 매도호가건수3 | Y | Number | 10 |  |
| `bidcnt3` | 매수호가건수3 | Y | Number | 10 |  |
| `offerrem3` | 매도호가수량3 | Y | Number | 10 |  |
| `bidrem3` | 매수호가수량3 | Y | Number | 10 |  |
| `offerho4` | 매도호가4 | Y | Number | 15.9 |  |
| `bidho4` | 매수호가4 | Y | Number | 15.9 |  |
| `offercnt4` | 매도호가건수4 | Y | Number | 10 |  |
| `bidcnt4` | 매수호가건수4 | Y | Number | 10 |  |
| `offerrem4` | 매도호가수량4 | Y | Number | 10 |  |
| `bidrem4` | 매수호가수량4 | Y | Number | 10 |  |
| `offerho5` | 매도호가5 | Y | Number | 15.9 |  |
| `bidho5` | 매수호가5 | Y | Number | 15.9 |  |
| `offercnt5` | 매도호가건수5 | Y | Number | 10 |  |
| `bidcnt5` | 매수호가건수5 | Y | Number | 10 |  |
| `offerrem5` | 매도호가수량5 | Y | Number | 10 |  |
| `bidrem5` | 매수호가수량5 | Y | Number | 10 |  |
| `offercnt` | 매도호가건수합 | Y | Number | 10 |  |
| `bidcnt` | 매수호가건수합 | Y | Number | 10 |  |
| `offer` | 매도호가수량합 | Y | Number | 10 |  |
| `bid` | 매수호가수량합 | Y | Number | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3127 · 해외선물옵션 관심종목 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3127InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `nrec` | 건수 | Y | Number | 4 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |

**o3127InBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mktgb` | 기본입력 | Y | String | 1 | ex) F(선물), O(옵션) |
| `symbol` | 종목심볼 | Y | String | 16 | ex) 2ESF16_1915 |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3127OutBlock
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `symbolname` | 종목명 | Y | String | 50 |  |
| `price` | 현재가 | Y | Number | 15.9 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 15.9 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `volume` | 누적거래량 | Y | Number | 10 |  |
| `jnilclose` | 전일종가 | Y | Number | 15.9 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `offerho1` | 매도호가1 | Y | Number | 15.9 |  |
| `bidho1` | 매수호가1 | Y | Number | 15.9 |  |
| `offercnt1` | 매도호가건수1 | Y | Number | 10 |  |
| `bidcnt1` | 매수호가건수1 | Y | Number | 10 |  |
| `offerrem1` | 매도호가수량1 | Y | Number | 10 |  |
| `bidrem1` | 매수호가수량1 | Y | Number | 10 |  |
| `offercnt` | 매도호가건수합 | Y | Number | 10 |  |
| `bidcnt` | 매수호가건수합 | Y | Number | 10 |  |
| `offer` | 매도호가수량합 | Y | Number | 10 |  |
| `bid` | 매수호가수량합 | Y | Number | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3128 · 해외선물옵션 차트 일주월 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3128InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mktgb` | 시장구분 | Y | String | 1 | ex) F(선물), O(옵션) |
| `shcode` | 단축코드 | Y | String | 16 | ex) ADU13,2ESF16_1915 |
| `gubun` | 주기구분 | Y | String | 1 | ex) 0(일), 1(주), 2(월) |
| `qrycnt` | 요청건수 | Y | Number | 4 |  |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `edate` | 종료일자 | Y | String | 8 | ex) 조회당일 |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3128OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 16 |  |
| `jisiga` | 전일시가 | Y | Number | 15.9 |  |
| `jihigh` | 전일고가 | Y | Number | 15.9 |  |
| `jilow` | 전일저가 | Y | Number | 15.9 |  |
| `jiclose` | 존일종가 | Y | Number | 15.9 |  |
| `jivolume` | 전일거래량 | Y | Number | 12 |  |
| `disiga` | 당일시가 | Y | Number | 15.9 |  |
| `dihigh` | 당일고가 | Y | Number | 15.9 |  |
| `dilow` | 당일저가 | Y | Number | 15.9 |  |
| `diclose` | 당일종가 | Y | Number | 15.9 |  |
| `mk_stime` | 장시작시간 | Y | String | 6 |  |
| `mk_etime` | 장마감시간 | Y | String | 6 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |

**o3128OutBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `close` | 종가 | Y | Number | 15.9 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3136 · 해외선물옵션 시간대별 Tick 체결 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3136InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `gubun` | 조회구분 | Y | String | 1 | ex) 0(당일), 1(전일) |
| `mktgb` | 시장구분 | Y | String | 1 | ex) F(선물), O(옵션) |
| `shcode` | 단축코드 | Y | String | 16 | ex) 2ESF16_1915 |
| `readcnt` | 조회갯수 | Y | Number | 4 |  |
| `cts_seq` | 순번CTS | Y | Number | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3136OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `cts_seq` | 순번CTS | Y | Number | 8 |  |

**o3136OutBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `ovsdate` | 현지일자 | Y | String | 8 |  |
| `ovstime` | 현지시간 | Y | String | 6 |  |
| `price` | 현재가 | Y | Number | 15.9 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 15.9 |  |
| `diff` | 등락율 | Y | Number | 6.2 |  |
| `cvolume` | 체결수량 | Y | Number | 10 |  |
| `volume` | 누적거래량 | Y | Number | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### o3137 · 해외선물옵션 차트 NTick 체결 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3137InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `mktgb` | 시장구분 | Y | String | 1 | ex) F(선물), O(옵션) |
| `shcode` | 단축코드 | Y | String | 16 | ex) 2ESF16_1915 |
| `ncnt` | 단위 | Y | Number | 4 |  |
| `qrycnt` | 건수 | Y | Number | 4 |  |
| `cts_seq` | 순번CTS | Y | String | 10 |  |
| `cts_daygb` | 당일구분CTS | Y | String | 2 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**o3137OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `shcode` | 단축코드 | Y | String | 16 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |
| `cts_seq` | 연속시간 | Y | String | 10 |  |
| `cts_daygb` | 연속당일구분 | Y | String | 2 |  |

**o3137OutBlock1
(Occurs)**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 15.9 |  |
| `high` | 고가 | Y | Number | 15.9 |  |
| `low` | 저가 | Y | Number | 15.9 |  |
| `close` | 종가 | Y | Number | 15.9 |  |
| `volume` | 거래량 | Y | Number | 12 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |


## [선물/옵션] 주문 — `/futureoption/order` (7 TR)

### CFOAT00100 · 선물옵션 정상주문  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOAT00100InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 | 1@매도 / 2@매수 |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 | 00@지정가 / 03@시장가 / 05@조건부지정가 / 06@최유리지정가 / 10@지정가(IOC) / 20@지정가(FOK) / 13@시장가(IOC) / 23@시장가(FOK) / 16@최유리지정가(IOC) / 26@최유리지정가(FOK) |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOAT00100OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `FnoOrdPtnCode` | 선물옵션주문유형코드 | Y | String | 2 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 |  |
| `FnoTrdPtnCode` | 선물옵션거래유형코드 | Y | String | 2 |  |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `DscusBnsCmpltTime` | 협의매매완료시각 | Y | String | 9 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |
| `OrdSeqno` | 주문일련번호 | Y | Number | 10 |  |
| `PtflNo` | 포트폴리오번호 | Y | Number | 10 |  |
| `BskNo` | 바스켓번호 | Y | Number | 10 |  |
| `TrchNo` | 트렌치번호 | Y | Number | 10 |  |
| `ItemNo` | 항목번호 | Y | Number | 16 |  |
| `OpDrtnNo` | 운용지시번호 | Y | String | 12 |  |
| `MgempNo` | 관리사원번호 | Y | String | 9 |  |
| `FundId` | 펀드ID | Y | String | 12 |  |
| `FundOrdNo` | 펀드주문번호 | Y | Number | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |

**CFOAT00100OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `BrnNm` | 지점명 | Y | String | 40 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 50 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `OrdMgn` | 주문증거금 | Y | Number | 16 |  |
| `MnyOrdMgn` | 현금주문증거금 | Y | Number | 16 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CFOAT00200 · 선물옵션 정정주문  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOAT00200InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 | 00@지정가 / 03@시장가 / 05@조건부지정가 / 06@최유리지정가 / 10@지정가(IOC) / 20@지정가(FOK) / 13@시장가(IOC) / 23@시장가(FOK) / 16@최유리지정가(IOC) / 26@최유리지정가(FOK) |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `MdfyQty` | 정정수량 | Y | Number | 16 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CFOAT00200OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `FnoOrdPtnCode` | 선물옵션주문유형코드 | Y | String | 2 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 |  |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `MdfyQty` | 정정수량 | Y | Number | 16 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `DscusBnsCmpltTime` | 협의매매완료시각 | Y | String | 9 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |
| `OrdSeqno` | 주문일련번호 | Y | Number | 10 |  |
| `PtflNo` | 포트폴리오번호 | Y | Number | 10 |  |
| `BskNo` | 바스켓번호 | Y | Number | 10 |  |
| `TrchNo` | 트렌치번호 | Y | Number | 10 |  |
| `ItemNo` | 아이템번호 | Y | Number | 10 |  |
| `MgempNo` | 관리사원번호 | Y | String | 9 |  |
| `FundId` | 펀드ID | Y | String | 12 |  |
| `FundOrgOrdNo` | 펀드원주문번호 | Y | Number | 10 |  |
| `FundOrdNo` | 펀드주문번호 | Y | Number | 10 |  |

**CFOAT00200OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `BrnNm` | 지점명 | Y | String | 40 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 50 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `OrdMgn` | 주문증거금액 | Y | Number | 16 |  |
| `MnyOrdMgn` | 현금주문증거금액 | Y | Number | 16 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CFOAT00300 · 선물옵션 취소주문  (초당 10)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOAT00300InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `CancQty` | 취소수량 | Y | Number | 16 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CFOAT00300OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `FnoOrdPtnCode` | 선물옵션주문유형코드 | Y | String | 2 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `CancQty` | 취소수량 | Y | Number | 16 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `DscusBnsCmpltTime` | 협의매매완료시각 | Y | String | 9 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |
| `OrdSeqno` | 주문일련번호 | Y | Number | 10 |  |
| `PtflNo` | 포트폴리오번호 | Y | Number | 10 |  |
| `BskNo` | 바스켓번호 | Y | Number | 10 |  |
| `TrchNo` | 트렌치번호 | Y | Number | 10 |  |
| `ItemNo` | 아이템번호 | Y | Number | 10 |  |
| `MgempNo` | 관리사원번호 | Y | String | 9 |  |
| `FundId` | 펀드ID | Y | String | 12 |  |
| `FundOrgOrdNo` | 펀드원주문번호 | Y | Number | 10 |  |
| `FundOrdNo` | 펀드주문번호 | Y | Number | 10 |  |

**CFOAT00300OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `BrnNm` | 지점명 | Y | String | 40 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 50 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `OrdMgn` | 주문증거금액 | Y | Number | 16 |  |
| `MnyOrdMgn` | 현금주문증거금액 | Y | Number | 16 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CFOBQ10800 · 선물옵션 옵션매도시 주문증거금조회(옵션매도시 1계약당 주문증거금)  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**CFOBQ10800InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `SpclDtPtnCode` | 특별일자유형코드 | Y | String | 3 | 기본 공백, 단, 위클리옵션은 월요일 "MON" , 목요일 "THR" |
| `SettWklyCnt` | 결제주간수 | Y | String | 2 | 기본 공백, 단, 위클리옵션은 해당 주물 "W1", "W3", "W4" |
| `DueYymm` | 만기년월 | Y | String | 6 | 예)2023년 05월물 / 단, 위클리옵션은 공백 |
| `IsuSmclssCode` | 종목소분류코드 | Y | String | 3 | 501@코스피200 / 505@미니코스피200 / 506@코스닥150 / 509@위클리 ( 월, 목 무관 ) / 5AF@위클리 ( 월, 목 무관 ) |
| `IsuMdclssCode` | 종목중분류코드 | Y | String | 2 | 00@전체 / 01@주가지수 / 02@개별주식 / 03@가공채권 / 04@통화 / 05@상품 / 06@금리 / 10@FLEX |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth 토큰이 필요한 API 경우 발급한 Access Token을 설정하기 위한 Request Heaeder Parameter |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |
| `mac_address` | MAC 주소 | Y | String | 12 | 법인인 경우 필수 세팅 |

_응답_

**CFOBQ10800OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `SpclDtPtnCode` | 특별일자유형코드 | Y | String | 3 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `IsuMdclssCode` | 종목중분류코드 | Y | String | 2 |  |
| `IsuSmclssCode` | 종목소분류코드 | Y | String | 3 |  |
| `DueYymm` | 만기년월 | Y | String | 6 |  |
| `SettWklyCnt` | 결제주간수 | Y | String | 2 |  |

**CFOBQ10800OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 | LS증권 거래코드 |
| `ElwXrcPrc` | 행사가 | Y | Number | 13.2 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `HanglIsuNm1` | 한글종목명1 | Y | String | 40 |  |
| `TpNm1` | 구분명1 | Y | String | 40 |  |
| `UpOptRegulThrprc` | 상승옵션조정이론가 | Y | Number | 27.8 |  |
| `Thrprc1` | 이론가1 | Y | Number | 19.8 |  |
| `BasePrc1` | 기준가1 | Y | Number | 13.2 |  |
| `OrdMgn1` | 주문증거금액1 | Y | Number | 16 |  |
| `FnoIsuNo0` | 선물옵션종목번호0 | Y | String | 12 |  |
| `HanglIsuNm2` | 한글종목명2 | Y | String | 40 |  |
| `TpNm2` | 구분명2 | Y | String | 40 |  |
| `DownOptRegulThrprc` | 하락옵션조정이론가 | Y | Number | 27.8 |  |
| `Thrprc2` | 이론가2 | Y | Number | 19.8 |  |
| `BasePrc2` | 기준가2 | Y | Number | 13.2 |  |
| `OrdMgn2` | 주문증거금액2 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 | 연속거래 여부 / Y:연속○ / N:연속× |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 | 연속일 경우 그전에 내려온 연속키 값 올림 |

### CCENT00100 · KRX야간파생 위탁 신규 주문  (초당 5)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**CCENT00100InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 | 1:매도 / 2:매수 |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 | 00@지정가 / 03@시장가 / 05@조건부지정가 / 06@최유리지정가 / 10@지정가(IOC) / 20@지정가(FOK) / 13@시장가(IOC) / 23@시장가(FOK) / 16@최유리지정가(IOC) / 26@최유리지정가(FOK) |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_

**CCENT00100OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `BnsTpCode` | 매매구분 | Y | String | 1 |  |
| `FnoOrdPtnCode` | 선물옵션주문유형코드 | Y | String | 2 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 |  |
| `FnoTrdPtnCode` | 선물옵션거래유형코드 | Y | String | 2 |  |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `DscusBnsCmpltTime` | 협의매매완료시각 | Y | String | 9 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |
| `OrdSeqno` | 주문일련번호 | Y | Number | 10 |  |
| `PtflNo` | 포트폴리오번호 | Y | Number | 10 |  |
| `BskNo` | 바스켓번호 | Y | Number | 10 |  |
| `TrchNo` | 트렌치번호 | Y | Number | 10 |  |
| `ItemNo` | 항목번호 | Y | Number | 16 |  |
| `OpDrtnNo` | 운용지시번호 | Y | String | 12 |  |
| `MgempNo` | 관리사원번호 | Y | String | 9 |  |
| `FundId` | 펀드ID | Y | String | 12 |  |
| `FundOrdNo` | 펀드주문번호 | Y | Number | 10 |  |

**CCENT00100OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `BrnNm` | 지점명 | Y | String | 40 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 50 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `OrdMgn` | 주문증거금 | Y | Number | 16 |  |
| `MnyOrdMgn` | 현금주문증거금 | Y | Number | 16 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |

### CCENT00200 · KRX야간파생 위탁 정정 주문  (초당 5)

_요청_

**CCENT00200InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 | 00@지정가 / 03@시장가 / 05@조건부지정가 / 06@최유리지정가 / 10@지정가(IOC) / 20@지정가(FOK) / 13@시장가(IOC) / 23@시장가(FOK) / 16@최유리지정가(IOC) / 26@최유리지정가(FOK) |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `MdfyQty` | 정정수량 | Y | Number | 16 |  |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**CCENT00200OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `FnoOrdPtnCode` | 선물옵션주문유형코드 | Y | String | 2 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `FnoOrdprcPtnCode` | 선물옵션호가유형코드 | Y | String | 2 |  |
| `FnoOrdPrc` | 선물옵션주문가격 | Y | Number | 27.8 |  |
| `MdfyQty` | 정정수량 | Y | Number | 16 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `DscusBnsCmpltTime` | 협의매매완료시각 | Y | String | 9 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |
| `OrdSeqno` | 주문일련번호 | Y | Number | 10 |  |
| `PtflNo` | 포트폴리오번호 | Y | Number | 10 |  |
| `BskNo` | 바스켓번호 | Y | Number | 10 |  |
| `TrchNo` | 트렌치번호 | Y | Number | 10 |  |
| `ItemNo` | 아이템번호 | Y | Number | 10 |  |
| `MgempNo` | 관리사원번호 | Y | String | 9 |  |
| `FundId` | 펀드ID | Y | String | 12 |  |
| `FundOrgOrdNo` | 펀드원주문번호 | Y | Number | 10 |  |
| `FundOrdNo` | 펀드주문번호 | Y | Number | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |

**CCENT00200OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `BrnNm` | 지점명 | Y | String | 40 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 50 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `OrdMgn` | 주문증거금액 | Y | Number | 16 |  |
| `MnyOrdMgn` | 현금주문증거금액 | Y | Number | 16 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |

### CCENT00300 · KRX야간파생 위탁 취소 주문  (초당 5)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |

**CCENT00300InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `CancQty` | 취소수량 | Y | Number | 16 |  |
| `authorization` | 접근토큰 | Y | String | 1000 |  |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |
| `mac_address` | MAC 주소 | Y | String | 12 |  |

_응답_

**CCENT00300OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `FnoIsuNo` | 선물옵션종목번호 | Y | String | 12 |  |
| `FnoOrdPtnCode` | 선물옵션주문유형코드 | Y | String | 2 |  |
| `OrgOrdNo` | 원주문번호 | Y | Number | 10 |  |
| `CancQty` | 취소수량 | Y | Number | 16 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `DscusBnsCmpltTime` | 협의매매완료시각 | Y | String | 9 |  |
| `GrpId` | 그룹ID | Y | String | 20 |  |
| `OrdSeqno` | 주문일련번호 | Y | Number | 10 |  |
| `PtflNo` | 포트폴리오번호 | Y | Number | 10 |  |
| `BskNo` | 바스켓번호 | Y | Number | 10 |  |
| `TrchNo` | 트렌치번호 | Y | Number | 10 |  |
| `ItemNo` | 아이템번호 | Y | Number | 10 |  |
| `MgempNo` | 관리사원번호 | Y | String | 9 |  |
| `FundId` | 펀드ID | Y | String | 12 |  |
| `FundOrgOrdNo` | 펀드원주문번호 | Y | Number | 10 |  |
| `FundOrdNo` | 펀드주문번호 | Y | Number | 10 |  |

**CCENT00300OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 10 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `BrnNm` | 지점명 | Y | String | 40 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `IsuNm` | 종목명 | Y | String | 50 |  |
| `OrdAbleAmt` | 주문가능금액 | Y | Number | 16 |  |
| `MnyOrdAbleAmt` | 현금주문가능금액 | Y | Number | 16 |  |
| `OrdMgn` | 주문증거금액 | Y | Number | 16 |  |
| `MnyOrdMgn` | 현금주문증거금액 | Y | Number | 16 |  |
| `OrdAbleQty` | 주문가능수량 | Y | Number | 16 |  |
| `tr_cont` | 연속 거래 여부 | Y | String | 1 |  |
| `tr_cont_key` | 연속 거래 Key | Y | String | 18 |  |


## [주식] 실시간 시세 — `/websocket/stock` (65 TR)

### B7_ · ETF호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `lp_offerho1` | LP매도호가수량1 | Y | String | 	9 |  |
| `lp_bidho1` | LP매수호가수량1 | Y | String | 	9 |  |
| `lp_offerho2` | LP매도호가수량2 | Y | String | 	9 |  |
| `lp_bidho2` | LP매수호가수량2 | Y | String | 	9 |  |
| `lp_offerho3` | LP매도호가수량3 | Y | String | 	9 |  |
| `lp_bidho3` | LP매수호가수량3 | Y | String | 	9 |  |
| `lp_offerho4` | LP매도호가수량4 | Y | String | 	9 |  |
| `lp_bidho4` | LP매수호가수량4 | Y | String | 	9 |  |
| `lp_offerho5` | LP매도호가수량5 | Y | String | 	9 |  |
| `lp_bidho5` | LP매수호가수량5 | Y | String | 	9 |  |
| `lp_offerho6` | LP매도호가수량6 | Y | String | 	9 |  |
| `lp_bidho6` | LP매수호가수량6 | Y | String | 	9 |  |
| `lp_offerho7` | LP매도호가수량7 | Y | String | 	9 |  |
| `lp_bidho7` | LP매수호가수량7 | Y | String | 	9 |  |
| `lp_offerho8` | LP매도호가수량8 | Y | String | 	9 |  |
| `lp_bidho8` | LP매수호가수량8 | Y | String | 	9 |  |
| `lp_offerho9` | LP매도호가수량9 | Y | String | 	9 |  |
| `lp_bidho9` | LP매수호가수량9 | Y | String | 	9 |  |
| `lp_offerho10` | LP매도호가수량10 | Y | String | 	9 |  |
| `lp_bidho10` | LP매수호가수량10 | Y | String | 	9 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `offerho1` | 매도호가1 | Y | String | 	7 |  |
| `bidho1` | 매수호가1 | Y | String | 	7 |  |
| `offerrem1` | 매도호가잔량1 | Y | String | 	9 |  |
| `bidrem1` | 매수호가잔량1 | Y | String | 	9 |  |
| `offerho2` | 매도호가2 | Y | String | 	7 |  |
| `bidho2` | 매수호가2 | Y | String | 	7 |  |
| `offerrem2` | 매도호가잔량2 | Y | String | 	9 |  |
| `bidrem2` | 매수호가잔량2 | Y | String | 	9 |  |
| `offerho3` | 매도호가3 | Y | String | 	7 |  |
| `bidho3` | 매수호가3 | Y | String | 	7 |  |
| `offerrem3` | 매도호가잔량3 | Y | String | 	9 |  |
| `bidrem3` | 매수호가잔량3 | Y | String | 	9 |  |
| `offerho4` | 매도호가4 | Y | String | 	7 |  |
| `bidho4` | 매수호가4 | Y | String | 	7 |  |
| `offerrem4` | 매도호가잔량4 | Y | String | 	9 |  |
| `bidrem4` | 매수호가잔량4 | Y | String | 	9 |  |
| `offerho5` | 매도호가5 | Y | String | 	7 |  |
| `bidho5` | 매수호가5 | Y | String | 	7 |  |
| `offerrem5` | 매도호가잔량5 | Y | String | 	9 |  |
| `bidrem5` | 매수호가잔량5 | Y | String | 	9 |  |
| `offerho6` | 매도호가6 | Y | String | 	7 |  |
| `bidho6` | 매수호가6 | Y | String | 	7 |  |
| `offerrem6` | 매도호가잔량6 | Y | String | 	9 |  |
| `bidrem6` | 매수호가잔량6 | Y | String | 	9 |  |
| `offerho7` | 매도호가7 | Y | String | 	7 |  |
| `bidho7` | 매수호가7 | Y | String | 	7 |  |
| `offerrem7` | 매도호가잔량7 | Y | String | 	9 |  |
| `bidrem7` | 매수호가잔량7 | Y | String | 	9 |  |
| `offerho8` | 매도호가8 | Y | String | 	7 |  |
| `bidho8` | 매수호가8 | Y | String | 	7 |  |
| `offerrem8` | 매도호가잔량8 | Y | String | 	9 |  |
| `bidrem8` | 매수호가잔량8 | Y | String | 	9 |  |
| `offerho9` | 매도호가9 | Y | String | 	7 |  |
| `bidho9` | 매수호가9 | Y | String | 	7 |  |
| `offerrem9` | 매도호가잔량9 | Y | String | 	9 |  |
| `bidrem9` | 매수호가잔량9 | Y | String | 	9 |  |
| `offerho10` | 매도호가10 | Y | String | 	7 |  |
| `bidho10` | 매수호가10 | Y | String | 	7 |  |
| `offerrem10` | 매도호가잔량10 | Y | String | 	9 |  |
| `bidrem10` | 매수호가잔량10 | Y | String | 	9 |  |
| `totofferrem` | 총매도호가잔량 | Y | String | 	9 |  |
| `totbidrem` | 총매수호가잔량 | Y | String | 	9 |  |
| `donsigubun` | 동시호가구분 | Y | String | 	1 |  |
| `alloc_gubun` | 배분적용구분 | Y | String | 	1 |  |
| `midprice` | 중간가격 | Y | String | 8 |  |
| `offermidsumrem` | 매도중간가잔량합계수량 | Y | String | 9 |  |
| `bidmidsumrem` | 매수중간가잔량합계수량 | Y | String | 9 |  |

### DH1 · KOSPI시간외단일가호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `dan_hotime` | 시간외단일가호가시간 | Y | String | 6 |  |
| `dan_hstatus` | 시간외단일가장구분 | Y | String | 2 |  |
| `dan_offerho1` | 시간외단일가매도호가1 | Y | String | 8 |  |
| `dan_bidho1` | 시간외단일가매수호가1 | Y | String | 8 |  |
| `dan_offerrem1` | 시간외단일가매도호가잔량1 | Y | String | 12 |  |
| `dan_bidrem1` | 시간외단일가매수호가잔량1 | Y | String | 12 |  |
| `dan_preoffercha1` | 시간외단일가직전매도대비수량1 | Y | String | 12 |  |
| `dan_prebidcha1` | 시간외단일가직전매수대비수량1 | Y | String | 12 |  |
| `dan_offerho2` | 시간외단일가매도호가2 | Y | String | 8 |  |
| `dan_bidho2` | 시간외단일가매수호가2 | Y | String | 8 |  |
| `dan_offerrem2` | 시간외단일가매도호가잔량2 | Y | String | 12 |  |
| `dan_bidrem2` | 시간외단일가매수호가잔량2 | Y | String | 12 |  |
| `dan_preoffercha2` | 시간외단일가직전매도대비수량2 | Y | String | 12 |  |
| `dan_prebidcha2` | 시간외단일가직전매수대비수량2 | Y | String | 12 |  |
| `dan_offerho3` | 시간외단일가매도호가3 | Y | String | 8 |  |
| `dan_bidho3` | 시간외단일가매수호가3 | Y | String | 8 |  |
| `dan_offerrem3` | 시간외단일가매도호가잔량3 | Y | String | 12 |  |
| `dan_bidrem3` | 시간외단일가매수호가잔량3 | Y | String | 12 |  |
| `dan_preoffercha3` | 시간외단일가직전매도대비수량3 | Y | String | 12 |  |
| `dan_prebidcha3` | 시간외단일가직전매수대비수량3 | Y | String | 12 |  |
| `dan_offerho4` | 시간외단일가매도호가4 | Y | String | 8 |  |
| `dan_bidho4` | 시간외단일가매수호가4 | Y | String | 8 |  |
| `dan_offerrem4` | 시간외단일가매도호가잔량4 | Y | String | 12 |  |
| `dan_bidrem4` | 시간외단일가매수호가잔량4 | Y | String | 12 |  |
| `dan_preoffercha4` | 시간외단일가직전매도대비수량4 | Y | String | 12 |  |
| `dan_prebidcha4` | 시간외단일가직전매수대비수량4 | Y | String | 12 |  |
| `dan_offerho5` | 시간외단일가매도호가5 | Y | String | 8 |  |
| `dan_bidho5` | 시간외단일가매수호가5 | Y | String | 8 |  |
| `dan_offerrem5` | 시간외단일가매도호가잔량5 | Y | String | 12 |  |
| `dan_bidrem5` | 시간외단일가매수호가잔량5 | Y | String | 12 |  |
| `dan_preoffercha5` | 시간외단일가직전매도대비수량5 | Y | String | 12 |  |
| `dan_prebidcha5` | 시간외단일가직전매수대비수량5 | Y | String | 12 |  |
| `dan_totofferrem` | 시간외단일가총매도호가잔량 | Y | String | 12 |  |
| `dan_totbidrem` | 시간외단일가총매수호가잔량 | Y | String | 12 |  |
| `dan_preoffercha` | 시간외단일가직전매도호가총대비수량 | Y | String | 12 |  |
| `dan_prebidcha` | 시간외단일가직전매수호가총대비수량 | Y | String | 12 |  |
| `dan_yeprice` | 시간외단일가예상체결가격 | Y | String | 8 |  |
| `dan_yevolume` | 시간외단일가예상체결수량 | Y | String | 12 |  |
| `dan_preysign` | 시간외단일가예상가직전가대비구분 | Y | String | 1 |  |
| `dan_preychange` | 시간외단일가예상가직전가대비 | Y | String | 8 |  |
| `dan_jnilysign` | 시간외단일가예상가전일가대비구분 | Y | String | 1 |  |
| `dan_jnilychange` | 시간외단일가예상가전일가대비 | Y | String | 8 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `volume` | 누적거래량 | Y | String | 12 |  |

### DHA · KOSDAQ시간외단일가호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `dan_hotime` | 시간외단일가호가시간 | Y | String | 6 |  |
| `dan_hstatus` | 시간외단일가장구분 | Y | String | 2 |  |
| `dan_offerho1` | 시간외단일가매도호가1 | Y | String | 8 |  |
| `dan_bidho1` | 시간외단일가매수호가1 | Y | String | 8 |  |
| `dan_offerrem1` | 시간외단일가매도호가잔량1 | Y | String | 12 |  |
| `dan_bidrem1` | 시간외단일가매수호가잔량1 | Y | String | 12 |  |
| `dan_preoffercha1` | 시간외단일가직전매도대비수량1 | Y | String | 12 |  |
| `dan_prebidcha1` | 시간외단일가직전매수대비수량1 | Y | String | 12 |  |
| `dan_offerho2` | 시간외단일가매도호가2 | Y | String | 8 |  |
| `dan_bidho2` | 시간외단일가매수호가2 | Y | String | 8 |  |
| `dan_offerrem2` | 시간외단일가매도호가잔량2 | Y | String | 12 |  |
| `dan_bidrem2` | 시간외단일가매수호가잔량2 | Y | String | 12 |  |
| `dan_preoffercha2` | 시간외단일가직전매도대비수량2 | Y | String | 12 |  |
| `dan_prebidcha2` | 시간외단일가직전매수대비수량2 | Y | String | 12 |  |
| `dan_offerho3` | 시간외단일가매도호가3 | Y | String | 8 |  |
| `dan_bidho3` | 시간외단일가매수호가3 | Y | String | 8 |  |
| `dan_offerrem3` | 시간외단일가매도호가잔량3 | Y | String | 12 |  |
| `dan_bidrem3` | 시간외단일가매수호가잔량3 | Y | String | 12 |  |
| `dan_preoffercha3` | 시간외단일가직전매도대비수량3 | Y | String | 12 |  |
| `dan_prebidcha3` | 시간외단일가직전매수대비수량3 | Y | String | 12 |  |
| `dan_offerho4` | 시간외단일가매도호가4 | Y | String | 8 |  |
| `dan_bidho4` | 시간외단일가매수호가4 | Y | String | 8 |  |
| `dan_offerrem4` | 시간외단일가매도호가잔량4 | Y | String | 12 |  |
| `dan_bidrem4` | 시간외단일가매수호가잔량4 | Y | String | 12 |  |
| `dan_preoffercha4` | 시간외단일가직전매도대비수량4 | Y | String | 12 |  |
| `dan_prebidcha4` | 시간외단일가직전매수대비수량4 | Y | String | 12 |  |
| `dan_offerho5` | 시간외단일가매도호가5 | Y | String | 8 |  |
| `dan_bidho5` | 시간외단일가매수호가5 | Y | String | 8 |  |
| `dan_offerrem5` | 시간외단일가매도호가잔량5 | Y | String | 12 |  |
| `dan_bidrem5` | 시간외단일가매수호가잔량5 | Y | String | 12 |  |
| `dan_preoffercha5` | 시간외단일가직전매도대비수량5 | Y | String | 12 |  |
| `dan_prebidcha5` | 시간외단일가직전매수대비수량5 | Y | String | 12 |  |
| `dan_totofferrem` | 시간외단일가총매도호가잔량 | Y | String | 12 |  |
| `dan_totbidrem` | 시간외단일가총매수호가잔량 | Y | String | 12 |  |
| `dan_preoffercha` | 시간외단일가직전매도호가총대비수량 | Y | String | 12 |  |
| `dan_prebidcha` | 시간외단일가직전매수호가총대비수량 | Y | String | 12 |  |
| `dan_yeprice` | 시간외단일가예상체결가격 | Y | String | 8 |  |
| `dan_yevolume` | 시간외단일가예상체결수량 | Y | String | 12 |  |
| `dan_preysign` | 시간외단일가예상가직전가대비구분 | Y | String | 1 |  |
| `dan_preychange` | 시간외단일가예상가직전가대비 | Y | String | 8 |  |
| `dan_jnilysign` | 시간외단일가예상가전일가대비구분 | Y | String | 1 |  |
| `dan_jnilychange` | 시간외단일가예상가전일가대비 | Y | String | 8 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |
| `volume` | 누적거래량 | Y | String | 12 |  |

### DK3 · KOSDAQ시간외단일가체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `dan_chetime` | 시간외단일가체결시간 | Y | String | 	6 |  |
| `dan_sign` | 시간외단일가전일대비구분 | Y | String | 	1 |  |
| `dan_change` | 시간외단일가전일대비 | Y | String | 	8 |  |
| `dan_drate` | 시간외단일가등락율 | Y | String | 	6.2 |  |
| `dan_price` | 시간외단일가현재가 | Y | String | 	8 |  |
| `dan_opentime` | 시간외단일가시가시간 | Y | String | 	6 |  |
| `dan_open` | 시간외단일가시가 | Y | String | 	8 |  |
| `dan_hightime` | 시간외단일가고가시간 | Y | String | 	6 |  |
| `dan_high` | 시간외단일가고가 | Y | String | 	8 |  |
| `dan_lowtime` | 시간외단일가저가시간 | Y | String | 	6 |  |
| `dan_low` | 시간외단일가저가 | Y | String | 	8 |  |
| `dan_cgubun` | 시간외단일가체결구분 | Y | String | 	1 |  |
| `dan_cvolume` | 시간외단일가체결량 | Y | String | 	8 |  |
| `dan_volume` | 시간외단일가누적거래량 | Y | String | 	12 |  |
| `dan_value` | 시간외단일가누적거래대금 | Y | String | 	12 |  |
| `dan_mdvolume` | 시간외단일가매도누적체결량 | Y | String | 	12 |  |
| `dan_mdchecnt` | 시간외단일가매도누적체결건수 | Y | String | 	8 |  |
| `dan_msvolume` | 시간외단일가매수누적체결량 | Y | String | 	12 |  |
| `dan_mschecnt` | 시간외단일가매수누적체결건수 | Y | String | 	8 |  |
| `dan_prevolume` | 시간외단일가직전거래량 | Y | String | 	8 |  |
| `dan_precvolume` | 시간외단일가직전체결수량 | Y | String | 	8 |  |
| `dan_cpower` | 시간외단일가체결강도 | Y | String | 	9.2 |  |
| `dan_status` | 시간외단일가장정보 | Y | String | 	2 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### DS3 · KOSPI시간외단일가체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `dan_chetime` | 시간외단일가체결시간 | Y | String | 	6 |  |
| `dan_sign` | 시간외단일가전일대비구분 | Y | String | 	1 |  |
| `dan_change` | 시간외단일가전일대비 | Y | String | 	8 |  |
| `dan_drate` | 시간외단일가등락율 | Y | String | 	6.2 |  |
| `dan_price` | 시간외단일가현재가 | Y | String | 	8 |  |
| `dan_opentime` | 시간외단일가시가시간 | Y | String | 	6 |  |
| `dan_open` | 시간외단일가시가 | Y | String | 	8 |  |
| `dan_hightime` | 시간외단일가고가시간 | Y | String | 	6 |  |
| `dan_high` | 시간외단일가고가 | Y | String | 	8 |  |
| `dan_lowtime` | 시간외단일가저가시간 | Y | String | 	6 |  |
| `dan_low` | 시간외단일가저가 | Y | String | 	8 |  |
| `dan_cgubun` | 시간외단일가체결구분 | Y | String | 	1 |  |
| `dan_cvolume` | 시간외단일가체결량 | Y | String | 	8 |  |
| `dan_volume` | 시간외단일가누적거래량 | Y | String | 	12 |  |
| `dan_value` | 시간외단일가누적거래대금 | Y | String | 	12 |  |
| `dan_mdvolume` | 시간외단일가매도누적체결량 | Y | String | 	12 |  |
| `dan_mdchecnt` | 시간외단일가매도누적체결건수 | Y | String | 	8 |  |
| `dan_msvolume` | 시간외단일가매수누적체결량 | Y | String | 	12 |  |
| `dan_mschecnt` | 시간외단일가매수누적체결건수 | Y | String | 	8 |  |
| `dan_prevolume` | 시간외단일가직전거래량 | Y | String | 	8 |  |
| `dan_precvolume` | 시간외단일가직전체결수량 | Y | String | 	8 |  |
| `dan_cpower` | 시간외단일가체결강도 | Y | String | 	9.2 |  |
| `dan_status` | 시간외단일가장정보 | Y | String | 	2 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### DVI · 시간외단일가VI발동해제  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 6 | 단축코드 6자리 또는 전체종목 '000000' |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `vi_gubun` | 구분(0:해제 1:정적발동 2:동적발동 3:정적&동적) | Y | String | 	1 |  |
| `svi_recprice` | 정적VI발동기준가격 | Y | String | 	8 |  |
| `dvi_recprice` | 동적VI발동기준가격 | Y | String | 	8 |  |
| `vi_trgprice` | VI발동가격 | Y | String | 	8 |  |
| `shcode` | 단축코드(KEY) | Y | String | 	6 |  |
| `ref_shcode` | 참조코드(미사용) | Y | String | 	6 |  |
| `time` | 시간 | Y | String | 	6 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |

### H1_ · KOSPI호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `offerho1` | 매도호가1 | Y | String | 	7 |  |
| `bidho1` | 매수호가1 | Y | String | 	7 |  |
| `offerrem1` | 매도호가잔량1 | Y | String | 	9 |  |
| `bidrem1` | 매수호가잔량1 | Y | String | 	9 |  |
| `offerho2` | 매도호가2 | Y | String | 	7 |  |
| `bidho2` | 매수호가2 | Y | String | 	7 |  |
| `offerrem2` | 매도호가잔량2 | Y | String | 	9 |  |
| `bidrem2` | 매수호가잔량2 | Y | String | 	9 |  |
| `offerho3` | 매도호가3 | Y | String | 	7 |  |
| `bidho3` | 매수호가3 | Y | String | 	7 |  |
| `offerrem3` | 매도호가잔량3 | Y | String | 	9 |  |
| `bidrem3` | 매수호가잔량3 | Y | String | 	9 |  |
| `offerho4` | 매도호가4 | Y | String | 	7 |  |
| `bidho4` | 매수호가4 | Y | String | 	7 |  |
| `offerrem4` | 매도호가잔량4 | Y | String | 	9 |  |
| `bidrem4` | 매수호가잔량4 | Y | String | 	9 |  |
| `offerho5` | 매도호가5 | Y | String | 	7 |  |
| `bidho5` | 매수호가5 | Y | String | 	7 |  |
| `offerrem5` | 매도호가잔량5 | Y | String | 	9 |  |
| `bidrem5` | 매수호가잔량5 | Y | String | 	9 |  |
| `offerho6` | 매도호가6 | Y | String | 	7 |  |
| `bidho6` | 매수호가6 | Y | String | 	7 |  |
| `offerrem6` | 매도호가잔량6 | Y | String | 	9 |  |
| `bidrem6` | 매수호가잔량6 | Y | String | 	9 |  |
| `offerho7` | 매도호가7 | Y | String | 	7 |  |
| `bidho7` | 매수호가7 | Y | String | 	7 |  |
| `offerrem7` | 매도호가잔량7 | Y | String | 	9 |  |
| `bidrem7` | 매수호가잔량7 | Y | String | 	9 |  |
| `offerho8` | 매도호가8 | Y | String | 	7 |  |
| `bidho8` | 매수호가8 | Y | String | 	7 |  |
| `offerrem8` | 매도호가잔량8 | Y | String | 	9 |  |
| `bidrem8` | 매수호가잔량8 | Y | String | 	9 |  |
| `offerho9` | 매도호가9 | Y | String | 	7 |  |
| `bidho9` | 매수호가9 | Y | String | 	7 |  |
| `offerrem9` | 매도호가잔량9 | Y | String | 	9 |  |
| `bidrem9` | 매수호가잔량9 | Y | String | 	9 |  |
| `offerho10` | 매도호가10 | Y | String | 	7 |  |
| `bidho10` | 매수호가10 | Y | String | 	7 |  |
| `offerrem10` | 매도호가잔량10 | Y | String | 	9 |  |
| `bidrem10` | 매수호가잔량10 | Y | String | 	9 |  |
| `totofferrem` | 총매도호가잔량 | Y | String | 	9 |  |
| `totbidrem` | 총매수호가잔량 | Y | String | 	9 |  |
| `donsigubun` | 동시호가구분 | Y | String | 	1 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `alloc_gubun` | 배분적용구분 | Y | String | 	1 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `midprice` | 중간가격   | Y | String | 8 |  |
| `offermidsumrem` | 매도중간가잔량합계수량 | Y | String | 9 |  |
| `bidmidsumrem` | 매수중간가잔량합계수량 | Y | String | 9 |  |
| `midsumrem` | 중간가잔량합계수량 | Y | String | 9 |  |
| `midsumremgubun` | 중간가잔량구분 | Y | String | 1 | ' '없음 / '1'매도 / '2'매수 / |

### H2_ · KOSPI장전시간외호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `tmofferrem` | 시간외매도잔량 | Y | String | 	12 |  |
| `tmbidrem` | 시간외매수잔량 | Y | String | 	12 |  |
| `pretmoffercha` | 시간외매도수량직전대비 | Y | String | 	12 |  |
| `pretmbidcha` | 시간외매수수량직전대비 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### HA_ · KOSDAQ호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `offerho1` | 매도호가1 | Y | String | 	7 |  |
| `bidho1` | 매수호가1 | Y | String | 	7 |  |
| `offerrem1` | 매도호가잔량1 | Y | String | 	9 |  |
| `bidrem1` | 매수호가잔량1 | Y | String | 	9 |  |
| `offerho2` | 매도호가2 | Y | String | 	7 |  |
| `bidho2` | 매수호가2 | Y | String | 	7 |  |
| `offerrem2` | 매도호가잔량2 | Y | String | 	9 |  |
| `bidrem2` | 매수호가잔량2 | Y | String | 	9 |  |
| `offerho3` | 매도호가3 | Y | String | 	7 |  |
| `bidho3` | 매수호가3 | Y | String | 	7 |  |
| `offerrem3` | 매도호가잔량3 | Y | String | 	9 |  |
| `bidrem3` | 매수호가잔량3 | Y | String | 	9 |  |
| `offerho4` | 매도호가4 | Y | String | 	7 |  |
| `bidho4` | 매수호가4 | Y | String | 	7 |  |
| `offerrem4` | 매도호가잔량4 | Y | String | 	9 |  |
| `bidrem4` | 매수호가잔량4 | Y | String | 	9 |  |
| `offerho5` | 매도호가5 | Y | String | 	7 |  |
| `bidho5` | 매수호가5 | Y | String | 	7 |  |
| `offerrem5` | 매도호가잔량5 | Y | String | 	9 |  |
| `bidrem5` | 매수호가잔량5 | Y | String | 	9 |  |
| `offerho6` | 매도호가6 | Y | String | 	7 |  |
| `bidho6` | 매수호가6 | Y | String | 	7 |  |
| `offerrem6` | 매도호가잔량6 | Y | String | 	9 |  |
| `bidrem6` | 매수호가잔량6 | Y | String | 	9 |  |
| `offerho7` | 매도호가7 | Y | String | 	7 |  |
| `bidho7` | 매수호가7 | Y | String | 	7 |  |
| `offerrem7` | 매도호가잔량7 | Y | String | 	9 |  |
| `bidrem7` | 매수호가잔량7 | Y | String | 	9 |  |
| `offerho8` | 매도호가8 | Y | String | 	7 |  |
| `bidho8` | 매수호가8 | Y | String | 	7 |  |
| `offerrem8` | 매도호가잔량8 | Y | String | 	9 |  |
| `bidrem8` | 매수호가잔량8 | Y | String | 	9 |  |
| `offerho9` | 매도호가9 | Y | String | 	7 |  |
| `bidho9` | 매수호가9 | Y | String | 	7 |  |
| `offerrem9` | 매도호가잔량9 | Y | String | 	9 |  |
| `bidrem9` | 매수호가잔량9 | Y | String | 	9 |  |
| `offerho10` | 매도호가10 | Y | String | 	7 |  |
| `bidho10` | 매수호가10 | Y | String | 	7 |  |
| `offerrem10` | 매도호가잔량10 | Y | String | 	9 |  |
| `bidrem10` | 매수호가잔량10 | Y | String | 	9 |  |
| `totofferrem` | 총매도호가잔량 | Y | String | 	9 |  |
| `totbidrem` | 총매수호가잔량 | Y | String | 	9 |  |
| `donsigubun` | 동시호가구분 | Y | String | 	1 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `alloc_gubun` | 배분적용구분 | Y | String | 	1 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `midprice` | 중간가격  | Y | String | 8 |  |
| `offermidsumrem` | 매도중간가잔량합계수량 | Y | String | 9 |  |
| `bidmidsumrem` | 매수중간가잔량합계수량 | Y | String | 9 |  |
| `midsumrem` | 중간가잔량합계수량 | Y | String | 9 |  |
| `midsumremgubun` | 중간가잔량구분 | Y | String | 1 | ' '없음 / '1'매도 / '2'매수 |

### HB_ · KOSDAQ장전시간외호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `tmofferrem` | 시간외매도잔량 | Y | String | 	12 |  |
| `tmbidrem` | 시간외매수잔량 | Y | String | 	12 |  |
| `pretmoffercha` | 시간외매도수량직전대비 | Y | String | 	12 |  |
| `pretmbidcha` | 시간외매수수량직전대비 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### I5_ · 코스피ETF종목실시간NAV  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 	8 |  |
| `price` | 현재가 | Y | String | 	8 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	8 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `navdiff` | NAV대비 | Y | String | 	9.2 |  |
| `nav` | NAV | Y | String | 	9.2 |  |
| `navchange` | 전일대비 | Y | String | 	9.2 |  |
| `crate` | 추적오차 | Y | String | 	9.2 |  |
| `grate` | 괴리 | Y | String | 	9.2 |  |
| `jisu` | 지수 | Y | String | 	8.2 |  |
| `jichange` | 전일대비 | Y | String | 	8.2 |  |
| `jirate` | 전일대비율 | Y | String | 	8.2 |  |
| `shcode` | 단축코드 | Y | String | 6 |  |

### IJ_ · 지수  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 	6 |  |
| `jisu` | 지수 | Y | String | 	8.2 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일비 | Y | String | 	8.2 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `cvolume` | 체결량 | Y | String | 	8 |  |
| `volume` | 거래량 | Y | String | 	8 |  |
| `value` | 거래대금 | Y | String | 	8 |  |
| `upjo` | 상한종목수 | Y | String | 	4 |  |
| `highjo` | 상승종목수 | Y | String | 	4 |  |
| `unchgjo` | 보합종목수 | Y | String | 	4 |  |
| `lowjo` | 하락종목수 | Y | String | 	4 |  |
| `downjo` | 하한종목수 | Y | String | 	4 |  |
| `upjrate` | 상승종목비율 | Y | String | 	6.2 |  |
| `openjisu` | 시가지수 | Y | String | 	8.2 |  |
| `opentime` | 시가시간 | Y | String | 	6 |  |
| `highjisu` | 고가지수 | Y | String | 	8.2 |  |
| `hightime` | 고가시간 | Y | String | 	6 |  |
| `lowjisu` | 저가지수 | Y | String | 	8.2 |  |
| `lowtime` | 저가시간 | Y | String | 	6 |  |
| `frgsvolume` | 외인순매수수량 | Y | String | 	8 |  |
| `orgsvolume` | 기관순매수수량 | Y | String | 	8 |  |
| `frgsvalue` | 외인순매수금액 | Y | String | 	10 |  |
| `orgsvalue` | 기관순매수금액 | Y | String | 	10 |  |
| `upcode` | 업종코드 | Y | String | 	3 |  |

### K1_ · KOSPI거래원  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `offerno1` | 매도증권사코드1 | Y | String | 	3 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `bidno1` | 매수증권사코드1 | Y | String | 	3 |  |
| `offertrad1` | 매도회원사명1 | Y | String | 	6 |  |
| `bidtrad1` | 매수회원사명1 | Y | String | 	6 |  |
| `tradmdvol1` | 매도거래량1 | Y | String | 	10 |  |
| `tradmsvol1` | 매수거래량1 | Y | String | 	10 |  |
| `tradmdrate1` | 매도거래량비중1 | Y | String | 	6.2 |  |
| `tradmsrate1` | 매도거래량비중1 | Y | String | 	6.2 |  |
| `tradmdcha1` | 매도거래량직전대비1 | Y | String | 	10 |  |
| `tradmscha1` | 매수거래량직전대비1 | Y | String | 	10 |  |
| `offerno2` | 매도증권사코드2 | Y | String | 	3 |  |
| `bidno2` | 매수증권사코드2 | Y | String | 	3 |  |
| `offertrad2` | 매도회원사명2 | Y | String | 	6 |  |
| `bidtrad2` | 매수회원사명2 | Y | String | 	6 |  |
| `tradmdvol2` | 매도거래량2 | Y | String | 	10 |  |
| `tradmsvol2` | 매수거래량2 | Y | String | 	10 |  |
| `tradmdrate2` | 매도거래량비중2 | Y | String | 	6.2 |  |
| `tradmsrate2` | 매수거래량비중2 | Y | String | 	6.2 |  |
| `tradmdcha2` | 매도거래량직전대비2 | Y | String | 	10 |  |
| `tradmscha2` | 매수거래량직전대비2 | Y | String | 	10 |  |
| `offerno3` | 매도증권사코드3 | Y | String | 	3 |  |
| `bidno3` | 매수증권사코드3 | Y | String | 	3 |  |
| `offertrad3` | 매도회원사명3 | Y | String | 	6 |  |
| `bidtrad3` | 매수회원사명3 | Y | String | 	6 |  |
| `tradmdvol3` | 매도거래량3 | Y | String | 	10 |  |
| `tradmsvol3` | 매수거래량3 | Y | String | 	10 |  |
| `tradmdrate3` | 매도거래량비중3 | Y | String | 	6.2 |  |
| `tradmsrate3` | 매수거래량비중3 | Y | String | 	6.2 |  |
| `tradmdcha3` | 매도거래량직전대비3 | Y | String | 	10 |  |
| `tradmscha3` | 매수거래량직전대비3 | Y | String | 	10 |  |
| `offerno4` | 매도증권사코드4 | Y | String | 	3 |  |
| `bidno4` | 매수증권사코드4 | Y | String | 	3 |  |
| `offertrad4` | 매도회원사명4 | Y | String | 	6 |  |
| `bidtrad4` | 매수회원사명4 | Y | String | 	6 |  |
| `tradmdvol4` | 매도거래량4 | Y | String | 	10 |  |
| `tradmsvol4` | 매수거래량4 | Y | String | 	10 |  |
| `tradmdrate4` | 매도거래량비중4 | Y | String | 	6.2 |  |
| `tradmsrate4` | 매수거래량비중4 | Y | String | 	6.2 |  |
| `tradmdcha4` | 매도거래량직전대비4 | Y | String | 	10 |  |
| `tradmscha4` | 매수거래량직전대비4 | Y | String | 	10 |  |
| `offerno5` | 매도증권사코드5 | Y | String | 	3 |  |
| `bidno5` | 매수증권사코드5 | Y | String | 	3 |  |
| `offertrad5` | 매도회원사명5 | Y | String | 	6 |  |
| `bidtrad5` | 매수회원사명5 | Y | String | 	6 |  |
| `tradmdvol5` | 매도거래량5 | Y | String | 	10 |  |
| `tradmsvol5` | 매수거래량5 | Y | String | 	10 |  |
| `tradmdrate5` | 매도거래량비중5 | Y | String | 	6.2 |  |
| `tradmsrate5` | 매수거래량비중5 | Y | String | 	6.2 |  |
| `tradmdcha5` | 매도거래량직전대비5 | Y | String | 	10 |  |
| `tradmscha5` | 매수거래량직전대비5 | Y | String | 	10 |  |
| `ftradmdvol` | 외국계증권사매도합계 | Y | String | 	10 |  |
| `ftradmsvol` | 외국계증권사매수합계 | Y | String | 	10 |  |
| `ftradmdrate` | 외국계증권사매도거래량비중 | Y | String | 	6.2 |  |
| `ftradmsrate` | 외국계증권사매수거래량비중 | Y | String | 	6.2 |  |
| `ftradmdcha` | 외국계증권사매도거래량직전대비 | Y | String | 	10 |  |
| `ftradmscha` | 외국계증권사매수거래량직전대비 | Y | String | 	10 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `tradmdval1` | 매도거래대금1 | Y | String | 15 |  |
| `tradmsval1` | 매수거래대금1 | Y | String | 15 |  |
| `tradmdavg1` | 매도평균단가1 | Y | String | 7 |  |
| `tradmsavg1` | 매수평균단가1 | Y | String | 7 |  |
| `tradmdval2` | 매도거래대금2 | Y | String | 15 |  |
| `tradmsval2` | 매수거래대금2 | Y | String | 15 |  |
| `tradmdavg2` | 매도평균단가2 | Y | String | 7 |  |
| `tradmsavg2` | 매수평균단가2 | Y | String | 7 |  |
| `tradmdval3` | 매도거래대금3 | Y | String | 15 |  |
| `tradmsval3` | 매수거래대금3 | Y | String | 15 |  |
| `tradmdavg3` | 매도평균단가3 | Y | String | 7 |  |
| `tradmsavg3` | 매수평균단가3 | Y | String | 7 |  |
| `tradmdval4` | 매도거래대금4 | Y | String | 15 |  |
| `tradmsval4` | 매수거래대금4 | Y | String | 15 |  |
| `tradmdavg4` | 매도평균단가4 | Y | String | 7 |  |
| `tradmsavg4` | 매수평균단가4 | Y | String | 7 |  |
| `tradmdval5` | 매도거래대금5 | Y | String | 15 |  |
| `tradmsval5` | 매수거래대금5 | Y | String | 15 |  |
| `tradmdavg5` | 매도평균단가5 | Y | String | 7 |  |
| `tradmsavg5` | 매수평균단가5 | Y | String | 7 |  |
| `ftradmdval` | 외국계증권사매도거래대금 | Y | String | 15 |  |
| `ftradmsval` | 외국계증권사매수거래대금 | Y | String | 15 |  |
| `ftradmdavg` | 외국계증권사매도평균단가 | Y | String | 	7 |  |
| `ftradmsavg` | 외국계증권사매수평균단가 | Y | String | 	7 |  |

### K3_ · KOSDAQ체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `chetime` | 체결시간 | Y | String | 	6 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	8 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `price` | 현재가 | Y | String | 	8 |  |
| `opentime` | 시가시간 | Y | String | 	6 |  |
| `open` | 시가 | Y | String | 	8 |  |
| `hightime` | 고가시간 | Y | String | 	6 |  |
| `high` | 고가 | Y | String | 	8 |  |
| `lowtime` | 저가시간 | Y | String | 	6 |  |
| `low` | 저가 | Y | String | 	8 |  |
| `cgubun` | 체결구분 | Y | String | 	1 | + : 매수 / - : 매도 |
| `cvolume` | 체결량 | Y | String | 	8 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `value` | 누적거래대금 | Y | String | 	12 |  |
| `mdvolume` | 매도누적체결량 | Y | String | 	12 |  |
| `mdchecnt` | 매도누적체결건수 | Y | String | 	8 |  |
| `msvolume` | 매수누적체결량 | Y | String | 	12 |  |
| `mschecnt` | 매수누적체결건수 | Y | String | 	8 |  |
| `cpower` | 체결강도 | Y | String | 	9.2 |  |
| `w_avrg` | 가중평균가 | Y | String | 	8 |  |
| `offerho` | 매도호가 | Y | String | 	8 |  |
| `bidho` | 매수호가 | Y | String | 	8 |  |
| `status` | 장정보 | Y | String | 	2 |  |
| `jnilvolume` | 전일동시간대거래량 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |

### KH_ · KOSDAQ프로그램매매종목별  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `time` | 수신시간 | Y | String | 6 |  |
| `price` | 현재가 | Y | String | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | String | 8 |  |
| `volume` | 누적거래량 | Y | String | 10 |  |
| `drate` | 등락율 | Y | String | 6.2 |  |
| `cdhrem` | 차익매도호가 잔량 | Y | String | 12 |  |
| `cshrem` | 차익매수호가 잔량 | Y | String | 12 |  |
| `bdhrem` | 비차익매도호가 잔량 | Y | String | 12 |  |
| `bshrem` | 비차익매수호가 잔량 | Y | String | 12 |  |
| `cdhvolume` | 차익매도호가 수량 | Y | String | 12 |  |
| `cshvolume` | 차익매수호가 수량 | Y | String | 12 |  |
| `bdhvolume` | 비차익매도호가 수량 | Y | String | 12 |  |
| `bshvolume` | 비차익매수호가 수량 | Y | String | 12 |  |
| `dwcvolume` | 전체매도위탁체결수량 | Y | String | 12 |  |
| `swcvolume` | 전체매수위탁체결수량 | Y | String | 12 |  |
| `djcvolume` | 전체매도자기체결수량 | Y | String | 12 |  |
| `sjcvolume` | 전체매수자기체결수량 | Y | String | 12 |  |
| `tdvolume` | 전체매도체결수량 | Y | String | 12 |  |
| `tsvolume` | 전체매수체결수량 | Y | String | 12 |  |
| `tvol` | 전체순매수 수량 | Y | String | 12 |  |
| `dwcvalue` | 전체매도위탁체결금액 | Y | String | 15 |  |
| `swcvalue` | 전체매수위탁체결금액 | Y | String | 15 |  |
| `djcvalue` | 전체매도자기체결금액 | Y | String | 15 |  |
| `sjcvalue` | 전체매수자기체결금액 | Y | String | 15 |  |
| `tdvalue` | 전체매도체결금액 | Y | String | 15 |  |
| `tsvalue` | 전체매수체결금액 | Y | String | 15 |  |
| `tval` | 전체순매수 금액 | Y | String | 15 |  |
| `pdgvolume` | 매도 사전공시수량 | Y | String | 12 |  |
| `psgvolume` | 매수 사전공시수량 | Y | String | 12 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |

### KM_ · KOSDAQ프로그램매매전체집계  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `time` | 수신시간 | Y | String | 6 |  |
| `cdhrem` | 차익매도호가 잔량 | Y | String | 6 |  |
| `cshrem` | 차익매수호가 잔량 | Y | String | 6 |  |
| `bdhrem` | 비차익매도호가 잔량 | Y | String | 6 |  |
| `bshrem` | 비차익매수호가 잔량 | Y | String | 6 |  |
| `cdhvolume` | 차익매도호가 수량 | Y | String | 6 |  |
| `cshvolume` | 차익매수호가 수량 | Y | String | 6 |  |
| `bdhvolume` | 비차익매도호가 수량 | Y | String | 6 |  |
| `bshvolume` | 비차익매수호가 수량 | Y | String | 6 |  |
| `cdwvolume` | 차익매도위탁체결수량 | Y | String | 6 |  |
| `cdjvolume` | 차익매도자기체결수량 | Y | String | 6 |  |
| `cswvolume` | 차익매수위탁체결수량 | Y | String | 6 |  |
| `csjvolume` | 차익매수자기체결수량 | Y | String | 6 |  |
| `cwvol` | 차익위탁순매수 수량 | Y | String | 6 |  |
| `cjvol` | 차익자기순매수 수량 | Y | String | 6 |  |
| `bdwvolume` | 비차익매도위탁체결수량 | Y | String | 6 |  |
| `bdjvolume` | 비차익매도자기체결수량 | Y | String | 6 |  |
| `bswvolume` | 비차익매수위탁체결수량 | Y | String | 6 |  |
| `bsjvolume` | 비차익매수자기체결수량 | Y | String | 6 |  |
| `bwvol` | 비차익위탁순매수 수량 | Y | String | 6 |  |
| `bjvol` | 비차익자기순매수 수량 | Y | String | 6 |  |
| `dwvolume` | 전체매도위탁체결수량 | Y | String | 6 |  |
| `swvolume` | 전체매수위탁체결수량 | Y | String | 6 |  |
| `wvol` | 전체위탁순매수 수량 | Y | String | 6 |  |
| `djvolume` | 전체매도자기체결수량 | Y | String | 6 |  |
| `sjvolume` | 전체매수자기체결수량 | Y | String | 6 |  |
| `jvol` | 전체자기순매수 수량 | Y | String | 6 |  |
| `cdwvalue` | 차익매도위탁체결금액 | Y | String | 8 |  |
| `cdjvalue` | 차익매도자기체결금액 | Y | String | 8 |  |
| `cswvalue` | 차익매수위탁체결금액 | Y | String | 8 |  |
| `csjvalue` | 차익매수자기체결금액 | Y | String | 8 |  |
| `cwval` | 차익위탁순매수 금액 | Y | String | 8 |  |
| `cjval` | 차익자기순매수 금액 | Y | String | 8 |  |
| `bdwvalue` | 비차익매도위탁체결금액 | Y | String | 8 |  |
| `bdjvalue` | 비차익매도자기체결금액 | Y | String | 8 |  |
| `bswvalue` | 비차익매수위탁체결금액 | Y | String | 8 |  |
| `bsjvalue` | 비차익매수자기체결금액 | Y | String | 8 |  |
| `bwval` | 비차익위탁순매수 금액 | Y | String | 8 |  |
| `bjval` | 비차익자기순매수 금액 | Y | String | 8 |  |
| `dwvalue` | 전체매도위탁체결금액 | Y | String | 8 |  |
| `swvalue` | 전체매수위탁체결금액 | Y | String | 8 |  |
| `wval` | 전체위탁순매수 금액 | Y | String | 8 |  |
| `djvalue` | 전체매도자기체결금액 | Y | String | 8 |  |
| `sjvalue` | 전체매수자기체결금액 | Y | String | 8 |  |
| `jval` | 전체자기순매수 금액 | Y | String | 8 |  |
| `k50jisu` | KOSDAQ50 지수 | Y | String | 6.2 |  |
| `k50sign` | KOSDAQ50 전일대비구분 | Y | String | 1 |  |
| `change` | KOSDAQ50 전일대비 | Y | String | 6.2 |  |
| `k50basis` | KOSDAQ50 베이시스 | Y | String | 4.2 |  |
| `cdvolume` | 차익매도체결수량합계 | Y | String | 6 |  |
| `csvolume` | 차익매수체결수량합계 | Y | String | 6 |  |
| `cvol` | 차익순매수 수량합계 | Y | String | 6 |  |
| `bdvolume` | 비차익매도체결수량합계 | Y | String | 6 |  |
| `bsvolume` | 비차익매수체결수량합계 | Y | String | 6 |  |
| `bvol` | 비차익순매수 수량합계 | Y | String | 6 |  |
| `tdvolume` | 전체매도체결수량합계 | Y | String | 6 |  |
| `tsvolume` | 전체매수체결수량합계 | Y | String | 6 |  |
| `tvol` | 전체순매수 수량합계 | Y | String | 6 |  |
| `cdvalue` | 차익매도체결금액합계 | Y | String | 8 |  |
| `csvalue` | 차익매수체결금액합계 | Y | String | 8 |  |
| `cval` | 차익순매수 금액합계 | Y | String | 8 |  |
| `bdvalue` | 비차익매도체결금액합계 | Y | String | 8 |  |
| `bsvalue` | 비차익매수체결금액합계 | Y | String | 8 |  |
| `bval` | 비차익순매수 금액합계 | Y | String | 8 |  |
| `tdvalue` | 전체매도체결금액합계 | Y | String | 8 |  |
| `tsvalue` | 전체매수체결금액합계 | Y | String | 8 |  |
| `tval` | 전체순매수 금액합계 | Y | String | 8 |  |
| `p_cdvolcha` | 차익매도체결수량직전대비 | Y | String | 6 |  |
| `p_csvolcha` | 차익매수체결수량직전대비 | Y | String | 6 |  |
| `p_cvolcha` | 차익순매수 수량직전대비 | Y | String | 6 |  |
| `p_bdvolcha` | 비차익매도체결수량직전대비 | Y | String | 6 |  |
| `p_bsvolcha` | 비차익매수체결수량직전대비 | Y | String | 6 |  |
| `p_bvolcha` | 비차익순매수 수량직전대비 | Y | String | 6 |  |
| `p_tdvolcha` | 전체매도체결수량직전대비 | Y | String | 6 |  |
| `p_tsvolcha` | 전체매수체결수량직전대비 | Y | String | 6 |  |
| `p_tvolcha` | 전체순매수 수량직전대비 | Y | String | 6 |  |
| `p_cdvalcha` | 차익매도체결금액직전대비 | Y | String | 8 |  |
| `p_csvalcha` | 차익매수체결금액직전대비 | Y | String | 8 |  |
| `p_cvalcha` | 차익순매수 금액직전대비 | Y | String | 8 |  |
| `p_bdvalcha` | 비차익매도체결금액직전대비 | Y | String | 8 |  |
| `p_bsvalcha` | 비차익매수체결금액직전대비 | Y | String | 8 |  |
| `p_bvalcha` | 비차익순매수 금액직전대비 | Y | String | 8 |  |
| `p_tdvalcha` | 전체매도체결금액직전대비 | Y | String | 8 |  |
| `p_tsvalcha` | 전체매수체결금액직전대비 | Y | String | 8 |  |
| `p_tvalcha` | 전체순매수 금액직전대비 | Y | String | 8 |  |
| `gubun` | 구분값 | Y | String | 1 |  |

### KS_ · KOSDAQ우선호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `offerho` | 매도호가 | Y | String | 	8 |  |
| `bidho` | 매수호가 | Y | String | 	8 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### OK_ · KOSDAQ거래원  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `offerno1` | 매도증권사코드1 | Y | String | 	3 |  |
| `bidno1` | 매수증권사코드1 | Y | String | 	3 |  |
| `offertrad1` | 매도회원사명1 | Y | String | 	6 |  |
| `bidtrad1` | 매수회원사명1 | Y | String | 	6 |  |
| `tradmdvol1` | 매도거래량1 | Y | String | 	10 |  |
| `tradmsvol1` | 매수거래량1 | Y | String | 	10 |  |
| `tradmdrate1` | 매도거래량비중1 | Y | String | 	6.2 |  |
| `tradmsrate1` | 매도거래량비중1 | Y | String | 	6.2 |  |
| `tradmdcha1` | 매도거래량직전대비1 | Y | String | 	10 |  |
| `tradmscha1` | 매수거래량직전대비1 | Y | String | 	10 |  |
| `offerno2` | 매도증권사코드2 | Y | String | 	3 |  |
| `bidno2` | 매수증권사코드2 | Y | String | 	3 |  |
| `offertrad2` | 매도회원사명2 | Y | String | 	6 |  |
| `bidtrad2` | 매수회원사명2 | Y | String | 	6 |  |
| `tradmdvol2` | 매도거래량2 | Y | String | 	10 |  |
| `tradmsvol2` | 매수거래량2 | Y | String | 	10 |  |
| `tradmdrate2` | 매도거래량비중2 | Y | String | 	6.2 |  |
| `tradmsrate2` | 매수거래량비중2 | Y | String | 	6.2 |  |
| `tradmdcha2` | 매도거래량직전대비2 | Y | String | 	10 |  |
| `tradmscha2` | 매수거래량직전대비2 | Y | String | 	10 |  |
| `offerno3` | 매도증권사코드3 | Y | String | 	3 |  |
| `bidno3` | 매수증권사코드3 | Y | String | 	3 |  |
| `offertrad3` | 매도회원사명3 | Y | String | 	6 |  |
| `bidtrad3` | 매수회원사명3 | Y | String | 	6 |  |
| `tradmdvol3` | 매도거래량3 | Y | String | 	10 |  |
| `tradmsvol3` | 매수거래량3 | Y | String | 	10 |  |
| `tradmdrate3` | 매도거래량비중3 | Y | String | 	6.2 |  |
| `tradmsrate3` | 매수거래량비중3 | Y | String | 	6.2 |  |
| `tradmdcha3` | 매도거래량직전대비3 | Y | String | 	10 |  |
| `tradmscha3` | 매수거래량직전대비3 | Y | String | 	10 |  |
| `offerno4` | 매도증권사코드4 | Y | String | 	3 |  |
| `bidno4` | 매수증권사코드4 | Y | String | 	3 |  |
| `offertrad4` | 매도회원사명4 | Y | String | 	6 |  |
| `bidtrad4` | 매수회원사명4 | Y | String | 	6 |  |
| `tradmdvol4` | 매도거래량4 | Y | String | 	10 |  |
| `tradmsvol4` | 매수거래량4 | Y | String | 	10 |  |
| `tradmdrate4` | 매도거래량비중4 | Y | String | 	6.2 |  |
| `tradmsrate4` | 매수거래량비중4 | Y | String | 	6.2 |  |
| `tradmdcha4` | 매도거래량직전대비4 | Y | String | 	10 |  |
| `tradmscha4` | 매수거래량직전대비4 | Y | String | 	10 |  |
| `offerno5` | 매도증권사코드5 | Y | String | 	3 |  |
| `bidno5` | 매수증권사코드5 | Y | String | 	3 |  |
| `offertrad5` | 매도회원사명5 | Y | String | 	6 |  |
| `bidtrad5` | 매수회원사명5 | Y | String | 	6 |  |
| `tradmdvol5` | 매도거래량5 | Y | String | 	10 |  |
| `tradmsvol5` | 매수거래량5 | Y | String | 	10 |  |
| `tradmdrate5` | 매도거래량비중5 | Y | String | 	6.2 |  |
| `tradmsrate5` | 매수거래량비중5 | Y | String | 	6.2 |  |
| `tradmdcha5` | 매도거래량직전대비5 | Y | String | 	10 |  |
| `tradmscha5` | 매수거래량직전대비5 | Y | String | 	10 |  |
| `ftradmdvol` | 외국계증권사매도합계 | Y | String | 	10 |  |
| `ftradmsvol` | 외국계증권사매수합계 | Y | String | 	10 |  |
| `ftradmdrate` | 외국계증권사매도거래량비중 | Y | String | 	6.2 |  |
| `ftradmsrate` | 외국계증권사매수거래량비중 | Y | String | 	6.2 |  |
| `ftradmdcha` | 외국계증권사매도거래량직전대비 | Y | String | 	10 |  |
| `ftradmscha` | 외국계증권사매수거래량직전대비 | Y | String | 	10 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `tradmdval1` | 매도거래대금1 | Y | String | 15 |  |
| `tradmsval1` | 매수거래대금1 | Y | String | 15 |  |
| `tradmdavg1` | 매도평균단가1 | Y | String | 7 |  |
| `tradmsavg1` | 매수평균단가1 | Y | String | 7 |  |
| `tradmdval2` | 매도거래대금2 | Y | String | 15 |  |
| `tradmsval2` | 매수거래대금2 | Y | String | 15 |  |
| `tradmdavg2` | 매도평균단가2 | Y | String | 7 |  |
| `tradmsavg2` | 매수평균단가2 | Y | String | 7 |  |
| `tradmdval3` | 매도거래대금3 | Y | String | 15 |  |
| `tradmsval3` | 매수거래대금3 | Y | String | 15 |  |
| `tradmdavg3` | 매도평균단가3 | Y | String | 7 |  |
| `tradmsavg3` | 매수평균단가3 | Y | String | 7 |  |
| `tradmdval4` | 매도거래대금4 | Y | String | 15 |  |
| `tradmsval4` | 매수거래대금4 | Y | String | 15 |  |
| `tradmdavg4` | 매도평균단가4 | Y | String | 7 |  |
| `tradmsavg4` | 매수평균단가4 | Y | String | 7 |  |
| `tradmdval5` | 매도거래대금5 | Y | String | 15 |  |
| `tradmsval5` | 매수거래대금5 | Y | String | 15 |  |
| `tradmdavg5` | 매도평균단가5 | Y | String | 7 |  |
| `tradmsavg5` | 매수평균단가5 | Y | String | 7 |  |
| `ftradmdval` | 외국계증권사매도거래대금 | Y | String | 15 |  |
| `ftradmsval` | 외국계증권사매수거래대금 | Y | String | 15 |  |
| `ftradmdavg` | 외국계증권사매도평균단가 | Y | String | 7 |  |
| `ftradmsavg` | 외국계증권사매수평균단가 | Y | String | 7 |  |

### PH_ · KOSPI프로그램매매종목별  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `time` | 수신시간 | Y | String | 6 |  |
| `price` | 현재가 | Y | String | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | String | 8 |  |
| `volume` | 누적거래량 | Y | String | 10 |  |
| `drate` | 등락율 | Y | String | 6.2 |  |
| `cdhrem` | 차익매도호가 잔량 | Y | String | 12 |  |
| `cshrem` | 차익매수호가 잔량 | Y | String | 12 |  |
| `bdhrem` | 비차익매도호가 잔량 | Y | String | 12 |  |
| `bshrem` | 비차익매수호가 잔량 | Y | String | 12 |  |
| `cdhvolume` | 차익매도호가 수량 | Y | String | 12 |  |
| `cshvolume` | 차익매수호가 수량 | Y | String | 12 |  |
| `bdhvolume` | 비차익매도호가 수량 | Y | String | 12 |  |
| `bshvolume` | 비차익매수호가 수량 | Y | String | 12 |  |
| `dwcvolume` | 전체매도위탁체결수량 | Y | String | 12 |  |
| `swcvolume` | 전체매수위탁체결수량 | Y | String | 12 |  |
| `djcvolume` | 전체매도자기체결수량 | Y | String | 12 |  |
| `sjcvolume` | 전체매수자기체결수량 | Y | String | 12 |  |
| `tdvolume` | 전체매도체결수량 | Y | String | 12 |  |
| `tsvolume` | 전체매수체결수량 | Y | String | 12 |  |
| `tvol` | 전체순매수 수량 | Y | String | 12 |  |
| `dwcvalue` | 전체매도위탁체결금액 | Y | String | 15 |  |
| `swcvalue` | 전체매수위탁체결금액 | Y | String | 15 |  |
| `djcvalue` | 전체매도자기체결금액 | Y | String | 15 |  |
| `sjcvalue` | 전체매수자기체결금액 | Y | String | 15 |  |
| `tdvalue` | 전체매도체결금액 | Y | String | 15 |  |
| `tsvalue` | 전체매수체결금액 | Y | String | 15 |  |
| `tval` | 전체순매수 금액 | Y | String | 15 |  |
| `pdgvolume` | 매도 사전공시수량 | Y | String | 12 |  |
| `psgvolume` | 매수 사전공시수량 | Y | String | 12 |  |
| `shcode` | 종목코드 | Y | String | 6 |  |

### PM_ · KOSPI프로그램매매전체집계  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `time` | 수신시간 | Y | String | 6 |  |
| `cdhrem` | 차익매도호가잔량 | Y | String | 6 |  |
| `cshrem` | 차익매수호가잔량 | Y | String | 6 |  |
| `bdhrem` | 비차익매도호가잔량 | Y | String | 6 |  |
| `bshrem` | 비차익매수호가잔량 | Y | String | 6 |  |
| `cdhvolume` | 차익매도호가수량 | Y | String | 6 |  |
| `cshvolume` | 차익매수호가수량 | Y | String | 6 |  |
| `bdhvolume` | 비차익매도호가수량 | Y | String | 6 |  |
| `bshvolume` | 비차익매수호가수량 | Y | String | 6 |  |
| `cdwvolume` | 차익매도위탁체결수량 | Y | String | 6 |  |
| `cdjvolume` | 차익매도자기체결수량 | Y | String | 6 |  |
| `cswvolume` | 차익매수위탁체결수량 | Y | String | 6 |  |
| `csjvolume` | 차익매수자기체결수량 | Y | String | 6 |  |
| `cwvol` | 차익위탁순매수수량 | Y | String | 6 |  |
| `cjvol` | 차익자기순매수수량 | Y | String | 6 |  |
| `bdwvolume` | 비차익매도위탁체결수량 | Y | String | 6 |  |
| `bdjvolume` | 비차익매도자기체결수량 | Y | String | 6 |  |
| `bswvolume` | 비차익매수위탁체결수량 | Y | String | 6 |  |
| `bsjvolume` | 비차익매수자기체결수량 | Y | String | 6 |  |
| `bwvol` | 비차익위탁순매수수량 | Y | String | 6 |  |
| `bjvol` | 비차익자기순매수수량 | Y | String | 6 |  |
| `dwvolume` | 전체매도위탁체결수량 | Y | String | 6 |  |
| `swvolume` | 전체매수위탁체결수량 | Y | String | 6 |  |
| `wvol` | 전체위탁순매수수량 | Y | String | 6 |  |
| `djvolume` | 전체매도자기체결수량 | Y | String | 6 |  |
| `sjvolume` | 전체매수자기체결수량 | Y | String | 6 |  |
| `jvol` | 전체자기순매수수량 | Y | String | 6 |  |
| `cdwvalue` | 차익매도위탁체결금액 | Y | String | 8 |  |
| `cdjvalue` | 차익매도자기체결금액 | Y | String | 8 |  |
| `cswvalue` | 차익매수위탁체결금액 | Y | String | 8 |  |
| `csjvalue` | 차익매수자기체결금액 | Y | String | 8 |  |
| `cwval` | 차익위탁순매수금액 | Y | String | 8 |  |
| `cjval` | 차익자기순매수금액 | Y | String | 8 |  |
| `bdwvalue` | 비차익매도위탁체결금액 | Y | String | 8 |  |
| `bdjvalue` | 비차익매도자기체결금액 | Y | String | 8 |  |
| `bswvalue` | 비차익매수위탁체결금액 | Y | String | 8 |  |
| `bsjvalue` | 비차익매수자기체결금액 | Y | String | 8 |  |
| `bwval` | 비차익위탁순매수금액 | Y | String | 8 |  |
| `bjval` | 비차익자기순매수금액 | Y | String | 8 |  |
| `dwvalue` | 전체매도위탁체결금액 | Y | String | 8 |  |
| `swvalue` | 전체매수위탁체결금액 | Y | String | 8 |  |
| `wval` | 전체위탁순매수금액 | Y | String | 8 |  |
| `djvalue` | 전체매도자기체결금액 | Y | String | 8 |  |
| `sjvalue` | 전체매수자기체결금액 | Y | String | 8 |  |
| `jval` | 전체자기순매수금액 | Y | String | 8 |  |
| `k200jisu` | KOSPI200지수 | Y | String | 6.2 |  |
| `k200sign` | KOSPI200전일대비구분 | Y | String | 1 |  |
| `change` | KOSPI200전일대비 | Y | String | 6.2 |  |
| `k200basis` | KOSPI200베이시스 | Y | String | 4.2 |  |
| `cdvolume` | 차익매도체결수량합계 | Y | String | 6 |  |
| `csvolume` | 차익매수체결수량합계 | Y | String | 6 |  |
| `cvol` | 차익순매수수량합계 | Y | String | 6 |  |
| `bdvolume` | 비차익매도체결수량합계 | Y | String | 6 |  |
| `bsvolume` | 비차익매수체결수량합계 | Y | String | 6 |  |
| `bvol` | 비차익순매수수량합계 | Y | String | 6 |  |
| `tdvolume` | 전체매도체결수량합계 | Y | String | 6 |  |
| `tsvolume` | 전체매수체결수량합계 | Y | String | 6 |  |
| `tvol` | 전체순매수수량합계 | Y | String | 6 |  |
| `cdvalue` | 차익매도체결금액합계 | Y | String | 8 |  |
| `csvalue` | 차익매수체결금액합계 | Y | String | 8 |  |
| `cval` | 차익순매수금액합계 | Y | String | 8 |  |
| `bdvalue` | 비차익매도체결금액합계 | Y | String | 8 |  |
| `bsvalue` | 비차익매수체결금액합계 | Y | String | 8 |  |
| `bval` | 비차익순매수금액합계 | Y | String | 8 |  |
| `tdvalue` | 전체매도체결금액합계 | Y | String | 8 |  |
| `tsvalue` | 전체매수체결금액합계 | Y | String | 8 |  |
| `tval` | 전체순매수금액합계 | Y | String | 8 |  |
| `p_cdvolcha` | 차익매도체결수량직전대비 | Y | String | 6 |  |
| `p_csvolcha` | 차익매수체결수량직전대비 | Y | String | 6 |  |
| `p_cvolcha` | 차익순매수수량직전대비 | Y | String | 6 |  |
| `p_bdvolcha` | 비차익매도체결수량직전대비 | Y | String | 6 |  |
| `p_bsvolcha` | 비차익매수체결수량직전대비 | Y | String | 6 |  |
| `p_bvolcha` | 비차익순매수수량직전대비 | Y | String | 6 |  |
| `p_tdvolcha` | 전체매도체결수량직전대비 | Y | String | 6 |  |
| `p_tsvolcha` | 전체매수체결수량직전대비 | Y | String | 6 |  |
| `p_tvolcha` | 전체순매수수량직전대비 | Y | String | 6 |  |
| `p_cdvalcha` | 차익매도체결금액직전대비 | Y | String | 8 |  |
| `p_csvalcha` | 차익매수체결금액직전대비 | Y | String | 8 |  |
| `p_cvalcha` | 차익순매수금액직전대비 | Y | String | 8 |  |
| `p_bdvalcha` | 비차익매도체결금액직전대비 | Y | String | 8 |  |
| `p_bsvalcha` | 비차익매수체결금액직전대비 | Y | String | 8 |  |
| `p_bvalcha` | 비차익순매수금액직전대비 | Y | String | 8 |  |
| `p_tdvalcha` | 전체매도체결금액직전대비 | Y | String | 8 |  |
| `p_tsvalcha` | 전체매수체결금액직전대비 | Y | String | 8 |  |
| `p_tvalcha` | 전체순매수금액직전대비 | Y | String | 8 |  |
| `gubun` | 구분값 | Y | String | 1 |  |

### S2_ · KOSPI우선호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `offerho` | 매도호가 | Y | String | 	8 |  |
| `bidho` | 매수호가 | Y | String | 	8 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### S3_ · KOSPI체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `chetime` | 체결시간 | Y | String | 	6 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	8 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `price` | 현재가 | Y | String | 	8 |  |
| `opentime` | 시가시간 | Y | String | 	6 |  |
| `open` | 시가 | Y | String | 	8 |  |
| `hightime` | 고가시간 | Y | String | 	6 |  |
| `high` | 고가 | Y | String | 	8 |  |
| `lowtime` | 저가시간 | Y | String | 	6 |  |
| `low` | 저가 | Y | String | 	8 |  |
| `cgubun` | 체결구분 | Y | String | 	1 | + : 매수 / - : 매도 |
| `cvolume` | 체결량 | Y | String | 	8 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `value` | 누적거래대금 | Y | String | 	12 |  |
| `mdvolume` | 매도누적체결량 | Y | String | 	12 |  |
| `mdchecnt` | 매도누적체결건수 | Y | String | 	8 |  |
| `msvolume` | 매수누적체결량 | Y | String | 	12 |  |
| `mschecnt` | 매수누적체결건수 | Y | String | 	8 |  |
| `cpower` | 체결강도 | Y | String | 	9.2 |  |
| `w_avrg` | 가중평균가 | Y | String | 	8 |  |
| `offerho` | 매도호가 | Y | String | 	8 |  |
| `bidho` | 매수호가 | Y | String | 	8 |  |
| `status` | 장정보 | Y | String | 	2 |  |
| `jnilvolume` | 전일동시간대거래량 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |

### S4_ · KOSPI기세  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	8 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `price` | 현재가 | Y | String | 	8 |  |
| `opentime` | 시가시간 | Y | String | 	6 |  |
| `open` | 시가 | Y | String | 	8 |  |
| `hightime` | 고가시간 | Y | String | 	6 |  |
| `high` | 고가 | Y | String | 	8 |  |
| `lowtime` | 저가시간 | Y | String | 	6 |  |
| `low` | 저가 | Y | String | 	8 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### SC0 · 주식주문접수  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `accno` | Push키 | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `len` | 헤더길이 | Y | String | 6 |  |
| `gubun` | 헤더구분 | Y | String | 1 |  |
| `compress` | 압축구분 | Y | String | 1 |  |
| `encrypt` | 암호구분 | Y | String | 1 |  |
| `offset` | 공통시작지점 | Y | String | 3 |  |
| `trcode` | TRCODE | Y | String | 8 | SONAT000:신규주문 / SONAT001:정정주문 / SONAT002:취소주문 / SONAS100:체결확인 |
| `compid` | 이용사번호 | Y | String | 3 |  |
| `userid` | 사용자ID | Y | String | 16 |  |
| `media` | 접속매체 | Y | String | 2 |  |
| `ifid` | I/F일련번호 | Y | String | 3 |  |
| `seq` | 전문일련번호 | Y | String | 9 |  |
| `trid` | TR추적ID | Y | String | 16 |  |
| `pubip` | 공인IP | Y | String | 12 |  |
| `prvip` | 사설IP | Y | String | 12 |  |
| `pcbpno` | 처리지점번호 | Y | String | 3 |  |
| `bpno` | 지점번호 | Y | String | 3 |  |
| `termno` | 단말번호 | Y | String | 8 |  |
| `lang` | 언어구분 | Y | String | 1 |  |
| `proctm` | AP처리시간 | Y | String | 9 |  |
| `msgcode` | 메세지코드 | Y | String | 4 |  |
| `outgu` | 메세지출력구분 | Y | String | 1 |  |
| `compreq` | 압축요청구분 | Y | String | 1 |  |
| `funckey` | 기능키 | Y | String | 4 |  |
| `reqcnt` | 요청레코드개수 | Y | String | 4 |  |
| `filler` | 예비영역 | Y | String | 6 |  |
| `cont` | 연속구분 | Y | String | 1 |  |
| `contkey` | 연속키값 | Y | String | 18 |  |
| `varlen` | 가변시스템길이 | Y | String | 2 |  |
| `varhdlen` | 가변해더길이 | Y | String | 2 |  |
| `varmsglen` | 가변메시지길이 | Y | String | 2 |  |
| `trsrc` | 조회발원지 | Y | String | 1 |  |
| `eventid` | I/F이벤트ID | Y | String | 4 |  |
| `ifinfo` | I/F정보 | Y | String | 4 |  |
| `filler1` | 예비영역 | Y | String | 41 |  |
| `ordchegb` | 주문체결구분 | Y | String | 2 | 01:주문 / 02:정정 / 03:취소 / 11:체결 / 12:정정확인 / 13:취소확인 / 14:거부 / A1:접수중 / AC:접수완료 / |
| `marketgb` | 시장구분 | Y | String | 2 | 00:비상장 / 10:코스피 / 11:채권 / 19:장외시장 / 20:코스닥 / 23:코넥스 / 30:프리보드 / 61:동경거래소 / 62:JASDAQ / |
| `ordgb` | 주문구분 | Y | String | 2 | 01:현금매도 / 02:현금매수 / 03:신용매도 / 04:신용매수 / 05:저축매도 / 06:저축매수 / 07:상품매도(대차) / 09:상품매도 / 10:상품매수 / 11:선물대용매도(일반) / 12:선물대용매도(반대) / 13:현금매도(프) / 14:현금매수(프) / 15:현금매수(유가) / 16:현금매수(정리) / 17:상품매도(대차.프) / 19:상품매도(프) / 20:상품매수(프) / 30:장외매매 / |
| `orgordno` | 원주문번호 | Y | String | 10 |  |
| `accno1` | 계좌번호 | Y | String | 11 |  |
| `accno2` | 계좌번호 | Y | String | 9 |  |
| `passwd` | 비밀번호 | Y | String | 8 |  |
| `expcode` | 종목번호 | Y | String | 12 | 표준코드 12자리 / |
| `shtcode` | 단축종목번호 | Y | String | 9 | 주식은 단축코드 앞에 A포함 7자리 / ELW는 단촉코드 앞에 J포함 7자리 / |
| `hname` | 종목명 | Y | String | 40 |  |
| `ordqty` | 주문수량 | Y | String | 16 |  |
| `ordprice` | 주문가격 | Y | String | 13 |  |
| `hogagb` | 주문조건 | Y | String | 1 | 0:없음 / 1:IOC / 2:FOK / |
| `etfhogagb` | 호가유형코드 | Y | String | 2 | 00:지정가 / 03:시장가 / 05:조건부지정가 / 06:최유리지정가 / 07:최우선지정가 / 09:자사주 / 10:매입인도(일반) / 13:시장가 (IOC) / 16:최유리지정가 (IOC) / 18:사용안함 / 20:지정가(임의) / 23:시장가(임의) / 26:최유리지정가 (FOK) / 41:부분충족(프리보드) / 42:전량충족(프리보드) / 51:장중대량 / 52:장중바스켓 / 61:장개시전시간외 / 62:사용안함 / 63:경매매 / 66:장전시간외경쟁대량 / 67:장개시전시간외대량 / 68:장개시전시간외바스켓 / 69:장개시전시간외자사주 / 71:신고대량전장시가 / 72:사용안함 / 73:신고대량종가 / 76:장중경쟁대량 / 77:장중대량 / 78:장중바스켓 / 79:사용안함 / 80:매입인도(당일) / 81:시간외종가 / 82:시간외단일가 / 87:시간외대량 / 88:바스켓주문 / 89:시간외자사주 / 91:자사주스톡옵션 / A1:stop order |
| `pgmtype` | 프로그램호가구분 | Y | String | 2 | 00:일반 / 01:지수차익 / 02:지수비차익 / 03:주식차익 / 04:ETF차익(비차익제외) / 05:ETF설정(비차익제외) / 06:ETF차익(비차익) / 07:ETF설정(비차익) / 08:DR차익 / 09:ELW LP헷지 / 10:ETF LP헷지 / 11:주식옵션 LP헷지 / 12:장외파생상품헷지 / |
| `gmhogagb` | 공매도호가구분 | Y | String | 1 | 0:일반 / 1:차입주식매도 / 2:기타공매도 / |
| `gmhogayn` | 공매도가능여부 | Y | String | 1 | 0:일반 / 1:공매도 / |
| `singb` | 신용구분 | Y | String | 3 | 000:보통 / 001:유통융자신규 / 003:자기융자신규 / 005:유통대주신규 / 007:자기대주신규 / 011:미사용 / 070:매도대금담보융자신규 / 080:예탁주식담보융자신규 / 082:예탁채권담보융자신규 / 101:유통융자상환 / 103:자기융자상환 / 105:유통대주상환 / 107:자기대주상환 / 111:유통융자전액상환 / 113:자기융자전액상환 / 170:매도대금담보융자상환 / 180:예탁주식담보융자상환 / 182:예탁채권담보융자상환 / 188:담보대출전액상환 / 201:유통융자현금상환 / 203:자기융자현금상환 / 205:유통대주현물상환 / 207:자기대주현물상환 / 280:예탁주식담보융자현금상환 / 282:예탁채권담보융자현금상환 / 301:유통융자현금상환취소 / 303:자기융자현금상환취소 / 305:유통대주현물상환취소 / 307:자기대주현물상환취소 / |
| `loandt` | 대출일 | Y | String | 8 |  |
| `cvrgordtp` | 반대매매주문구분 | Y | String | 1 | 0:일반 / 1:자동반대매매 / 2:지점반대매매 / 3:예비주문에대한 본주문 |
| `strtgcode` | 전략코드 | Y | String | 6 |  |
| `groupid` | 그룹ID | Y | String | 20 |  |
| `ordseqno` | 주문회차 | Y | String | 10 |  |
| `prtno` | 포트폴리오번호 | Y | String | 10 |  |
| `basketno` | 바스켓번호 | Y | String | 10 |  |
| `trchno` | 트렌치번호 | Y | String | 10 |  |
| `itemno` | 아아템번호 | Y | String | 10 |  |
| `brwmgmyn` | 차입구분 | Y | String | 1 |  |
| `mbrno` | 회원사번호 | Y | String | 3 |  |
| `procgb` | 처리구분 | Y | String | 1 |  |
| `admbrchno` | 관리지점번호 | Y | String | 3 |  |
| `futaccno` | 선물계좌번호 | Y | String | 20 |  |
| `futmarketgb` | 선물상품구분 | Y | String | 1 |  |
| `tongsingb` | 통신매체구분 | Y | String | 2 |  |
| `lpgb` | 유동성공급자구분 | Y | String | 1 | 0:해당없음 / 1:유동성공급자 / |
| `dummy` | DUMMY | Y | String | 20 |  |
| `ordno` | 주문번호 | Y | String | 10 |  |
| `ordtm` | 주문시각 | Y | String | 9 |  |
| `prntordno` | 모주문번호 | Y | String | 10 |  |
| `mgempno` | 관리사원번호 | Y | String | 9 |  |
| `orgordundrqty` | 원주문미체결수량 | Y | String | 16 |  |
| `orgordmdfyqty` | 원주문정정수량 | Y | String | 16 |  |
| `ordordcancelqty` | 원주문취소수량 | Y | String | 16 |  |
| `nmcpysndno` | 비회원사송신번호 | Y | String | 10 |  |
| `ordamt` | 주문금액 | Y | String | 16 |  |
| `bnstp` | 매매구분 | Y | String | 1 | 1:매도 / 2:매수 / |
| `spareordno` | 예비주문번호 | Y | String | 10 |  |
| `cvrgseqno` | 반대매매일련번호 | Y | String | 10 |  |
| `rsvordno` | 예약주문번호 | Y | String | 10 |  |
| `mtordseqno` | 복수주문일련번호 | Y | String | 10 |  |
| `spareordqty` | 예비주문수량 | Y | String | 16 |  |
| `orduserid` | 주문사원번호 | Y | String | 16 |  |
| `spotordqty` | 실물주문수량 | Y | String | 16 |  |
| `ordruseqty` | 재사용주문수량 | Y | String | 16 |  |
| `mnyordamt` | 현금주문금액 | Y | String | 16 |  |
| `ordsubstamt` | 주문대용금액 | Y | String | 16 |  |
| `ruseordamt` | 재사용주문금액 | Y | String | 16 |  |
| `ordcmsnamt` | 수수료주문금액 | Y | String | 16 |  |
| `crdtuseamt` | 사용신용담보재사용금 | Y | String | 16 |  |
| `secbalqty` | 잔고수량 | Y | String | 16 | 실서버 데이터 미제공 필드 / |
| `spotordableqty` | 실물가능수량 | Y | String | 16 | 실서버 데이터 미제공 필드 / |
| `ordableruseqty` | 재사용가능수량(매도) | Y | String | 16 | 실서버 데이터 미제공 필드 / |
| `flctqty` | 변동수량 | Y | String | 16 |  |
| `secbalqtyd2` | 잔고수량(D2) | Y | String | 16 | 실서버 데이터 미제공 필드 / |
| `sellableqty` | 매도주문가능수량 | Y | String | 16 | 실서버 데이터 미제공 필드 / |
| `unercsellordqty` | 미체결매도주문수량 | Y | String | 16 | 실서버 데이터 미제공 필드 / |
| `avrpchsprc` | 평균매입가 | Y | String | 13 | 실서버 데이터 미제공 필드 / |
| `pchsamt` | 매입금액 | Y | String | 16 | 실서버 데이터 미제공 필드 / |
| `deposit` | 예수금 | Y | String | 16 |  |
| `substamt` | 대용금 | Y | String | 16 |  |
| `csgnmnymgn` | 위탁증거금현금 | Y | String | 16 |  |
| `csgnsubstmgn` | 위탁증거금대용 | Y | String | 16 |  |
| `crdtpldgruseamt` | 신용담보재사용금 | Y | String | 16 |  |
| `ordablemny` | 주문가능현금 | Y | String | 16 |  |
| `ordablesubstamt` | 주문가능대용 | Y | String | 16 |  |
| `ruseableamt` | 재사용가능금액 | Y | String | 16 |  |

### SC1 · 주식주문체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `grpId` |  그룹Id | Y | String | 20 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `trchno` | 트렌치번호 | Y | String | 10 |  |
| `trtzxLevytp` | 거래세징수구분 | Y | String | 1 |  |
| `ordtrxptncode` |  주문처리유형코드 | Y | String | 4 |  |
| `acntnm` | 계좌명 | Y | String | 40 |  |
| `trcode` | TRCODE | Y | String | 8 | SONAT000:신규주문 / SONAT001:정정주문 / SONAT002:취소주문 / SONAS100:체결확인 |
| `userid` | 사용자ID | Y | String | 16 |  |
| `agrgbrnno` | 집계지점번호 | Y | String | 3 |  |
| `regmktcode` | 등록시장코드 | Y | String | 2 |  |
| `len` | 헤더길이 | Y | String | 6 |  |
| `opdrtnno` | 운용지시번호 | Y | String | 12 |  |
| `orgordmdfyqty` | 원주문정정수량 | Y | String | 16 |  |
| `avrpchsprc` | 평균매입가 | Y | String | 13 | 실서버 데이터 미제공 필드 |
| `exectime` | 체결시각 | Y | String | 9 |  |
| `cont` | 연속구분 | Y | String | 1 |  |
| `mnymgnrat` | 현금증거금률 | Y | String | 7 |  |
| `mdfycnfqty` | 정정확인수량 | Y | String | 16 |  |
| `orgordcancqty` | 원주문취소수량 | Y | String | 16 |  |
| `compress` | 압축구분 | Y | String | 1 |  |
| `execprc` | 체결가격 | Y | String | 13 |  |
| `mdfycnfprc` | 정정확인가격 | Y | String | 16 |  |
| `unercsellordqty` | 미체결매도주문수량 | Y | String | 16 | 실서버 데이터 미제공 필드 |
| `cmsnamtexecamt` | 수수료체결금액 | Y | String | 16 |  |
| `ruseableamt` | 재사용가능금액 | Y | String | 16 |  |
| `gubun` | 헤더구분 | Y | String | 1 |  |
| `trid` | TR추적ID | Y | String | 16 |  |
| `flctqty` | 변동수량 | Y | String | 16 |  |
| `execno` | 체결번호 | Y | String | 10 |  |
| `lptp` | 유동성공급자구분 | Y | String | 1 |  |
| `varmsglen` | 가변메시지길이 | Y | String | 2 |  |
| `ordno` | 주문번호 | Y | String | 10 |  |
| `futsmkttp` | 선물시장구분 | Y | String | 1 |  |
| `crdtexecamt` | 신용체결금액 | Y | String | 16 |  |
| `deposit` | 예수금 | Y | String | 16 |  |
| `frgrunqno` | 외국인고유번호 | Y | String | 6 |  |
| `crdayruseexecval` | 금일재사용체결금액 | Y | String | 16 |  |
| `trsrc` | 조회발원지 | Y | String | 1 |  |
| `ordacntno` | 주문계좌번호 | Y | String | 20 |  |
| `reqcnt` | 요청레코드개수 | Y | String | 4 |  |
| `shtnIsuno` | 단축종목번호 | Y | String | 9 |  |
| `accno1` | 계좌번호 | Y | String | 11 |  |
| `strtgcode` | 전략코드 | Y | String | 6 |  |
| `ordseqno` | 주문회차 | Y | String | 10 |  |
| `Isunm` | 종목명 | Y | String | 40 |  |
| `ordablesubstamt` | 주문가능대용 | Y | String | 16 |  |
| `encrypt` | 암호구분 | Y | String | 1 |  |
| `Isuno` | 종목번호 | Y | String | 12 |  |
| `accno2` | 계좌번호 | Y | String | 9 |  |
| `contkey` | 연속키값 | Y | String | 18 |  |
| `Loandt` | 대출일 | Y | String | 8 |  |
| `seq` | 전문일련번호 | Y | String | 9 |  |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `varlen` | 가변시스템길이 | Y | String | 2 |  |
| `orduserId` | 주문자Id | Y | String | 16 |  |
| `mgmtbrnno` | 관리지점번호 | Y | String | 3 |  |
| `rjtqty` | 거부수량 | Y | String | 16 |  |
| `ordprcptncode` | 호가유형코드 | Y | String | 2 | 00:지정가 / 03:시장가 / 05:조건부지정가 / 06:최유리지정가 / 07:최우선지정가 / 09:자사주 / 10:매입인도(일반) / 13:시장가 (IOC) / 16:최유리지정가 (IOC) / 18:사용안함 / 20:지정가(임의) / 23:시장가(임의) / 26:최유리지정가 (FOK) / 41:부분충족(프리보드) / 42:전량충족(프리보드) / 51:장중대량 / 52:장중바스켓 / 61:장개시전시간외 / 62:사용안함 / 63:경매매 / 66:장전시간외경쟁대량 / 67:장개시전시간외대량 / 68:장개시전시간외바스켓 / 69:장개시전시간외자사주 / 71:신고대량전장시가 / 72:사용안함 / 73:신고대량종가 / 76:장중경쟁대량 / 77:장중대량 / 78:장중바스켓 / 79:사용안함 / 80:매입인도(당일) / 81:시간외종가 / 82:시간외단일가 / 87:시간외대량 / 88:바스켓주문 / 89:시간외자사주 / 91:자사주스톡옵션 / A1:stop order |
| `stdIsuno` | 표준종목번호 | Y | String | 12 |  |
| `pchsant` | 매입금액 | Y | String | 16 | 실서버 데이터 미제공 필드 |
| `filler` | 예비영역 | Y | String | 6 |  |
| `secbalqty` | 잔고수량 | Y | String | 16 | 실서버 데이터 미제공 필드 |
| `ordxctptncode` | 주문체결유형코드 | Y | String | 2 | 01:주문 / 02:정정 / 03:취소 / 11:체결 / 12 정정확인 / 13 취소확인 / 14 거부 |
| `canccnfqty` | 취소확인수량 | Y | String | 16 |  |
| `ordablemny` | 주문가능현금 | Y | String | 16 |  |
| `pubip` | 공인IP | Y | String | 12 |  |
| `prvip` | 사설IP | Y | String | 12 |  |
| `funckey` | 기능키 | Y | String | 4 |  |
| `accno` | 계좌번호 | Y | String | 11 |  |
| `compreq` | 압축요청구분 | Y | String | 1 |  |
| `crdtpldgruseamt` | 신용담보재사용금 | Y | String | 16 |  |
| `ordamt` | 주문금액 | Y | String | 16 |  |
| `termno` | 단말번호 | Y | String | 8 |  |
| `crdtpldgexecamt` | 신용담보체결금액 | Y | String | 16 |  |
| `ordcndi` | 주문조건 | Y | String | 1 |  |
| `rmndLoanamt` | 잔여대출금액 | Y | String | 16 | 실서버 데이터 미제공 필드 |
| `bpno` | 지점번호 | Y | String | 3 |  |
| `substamt` | 대용금 | Y | String | 16 |  |
| `mgempno` | 관리사원번호 | Y | String | 9 |  |
| `csgnsubstmgn` | 위탁증거금대용 | Y | String | 16 |  |
| `offset` | 공통시작지점 | Y | String | 3 |  |
| `rcptexectime` | 거래소수신체결시각 | Y | String | 9 |  |
| `sellableqty` | 매도주문가능수량 | Y | String | 16 | 실서버 데이터 미제공 필드 |
| `spotexecqty` | 실물체결수량 | Y | String | 16 |  |
| `varhdlen` | 가변해더길이 | Y | String | 2 |  |
| `substmgnrat` | 대용증거금률 | Y | String | 9 |  |
| `ordavrexecprc` | 주문평균체결가격 | Y | String | 13 |  |
| `itemno` | 아이템번호 | Y | String | 10 |  |
| `mgntrncode` | 신용거래코드 | Y | String | 3 | [신규] / 000 : 보통 / 001 : 유통융자신규 / 003 : 자기융자신규 / 005 : 유통대주신규 / 007 : 자기대주신규 / 080 : 예탁주식담보융자신규 / 082 : 예탁채권담보융자신규 / [상환] / 101 : 유통융자상환 / 103 : 자기융자상환 / 105 : 유통대주상환 / 107 : 자기대주상환 / 111 : 유통융자전액상환 / 113 : 자기융자전액상환 / 180 : 예탁주식담보융자상환 / 182 : 예탁채권담보융자상환 / 188 : 담보대출전액상환 |
| `nsavtrdqty` | 비저축체결수량 | Y | String | 16 |  |
| `ifinfo` | I/F정보 | Y | String | 4 |  |
| `ordableruseqty` | 재사용가능수량(매도) | Y | String | 16 | 실서버 데이터 미제공 필드 |
| `ptflno` | 포트폴리오번호 | Y | String | 10 |  |
| `secbalqtyd2` | 잔고수량(d2) | Y | String | 16 | 실서버 데이터 미제공 필드 |
| `brwmgmtYn` | 차입관리여부 | Y | String | 1 |  |
| `eventid` | I/F이벤트ID | Y | String | 4 |  |
| `csgnmnymgn` | 위탁증거금현금 | Y | String | 16 |  |
| `pcbpno` | 처리지점번호 | Y | String | 3 |  |
| `orgordno` | 원주문번호 | Y | String | 10 |  |
| `ifid` | I/F일련번호 | Y | String | 3 |  |
| `media` | 접속매체 | Y | String | 2 |  |
| `mtiordseqno` | 복수주문일련번호 | Y | String | 10 |  |
| `filler1` | 예비영역 | Y | String | 41 |  |
| `orgordunercqty` | 원주문미체결수량 | Y | String | 16 |  |
| `mbrnmbrno` | 회원/비회원사번호 | Y | String | 3 |  |
| `futsLnkbrnno` | 선물연계지점번호 | Y | String | 3 |  |
| `commdacode` | 통신매체코드 | Y | String | 2 |  |
| `stslexecqty` | 공매도체결수량 | Y | String | 16 |  |
| `proctm` | AP처리시간 | Y | String | 9 |  |
| `bfstdIsuno` | 전표준종목번호 | Y | String | 12 |  |
| `futsLnkacntno` | 선물연계계좌번호 | Y | String | 20 |  |
| `lang` | 언어구분 | Y | String | 1 |  |
| `unercqty` | 미체결수량(주문) | Y | String | 16 |  |
| `execqty` | 체결수량 | Y | String | 16 |  |
| `adduptp` | 수수료합산코드 | Y | String | 2 |  |
| `bskno` | 바스켓번호 | Y | String | 10 |  |
| `spotordableqty` | 실물가능수량 | Y | String | 16 | 실서버 데이터 미제공 필드 |
| `ubstexecamt` | 대용체결금액 | Y | String | 16 |  |
| `cvrgordtp` | 반대매매주문구분 | Y | String | 1 | 0:일반 / 1:자동반대매매 / 2:지점반대매매 / 3:예비주문에대한 본주문 |
| `ordqty` | 주문수량 | Y | String | 16 |  |
| `mnyexecamt` | 현금체결금액 | Y | String | 16 |  |
| `outgu` | 메세지출력구분 | Y | String | 1 |  |
| `msgcode` | 메세지코드 | Y | String | 4 |  |
| `ordtrdptncode` | 주문거래유형코드 | Y | String | 2 | 00: 위탁 / 01: 신용 / 04: 선물대용 |
| `ordmktcode` | 주문시장코드 | Y | String | 2 |  |
| `ordptncode` | 주문유형코드 | Y | String | 2 | 00 해당없음 / 01:현금매도 / 02:현금매수 / 03신용매도 / 04:신용매수 |
| `prdayruseexecval` | 전일재사용체결금액 | Y | String | 16 |  |
| `comid` | COM ID | Y | String | 3 |  |
| `bnstp` | 매매구분 | Y | String | 1 | 1:매도 / 2:매수 |
| `user` | 조작자ID | Y | String | 8 |  |
| `ordprc` | 주문가격 | Y | String | 13 |  |

### SC2 · 주식주문정정  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |

### SC3 · 주식주문취소  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |

### SC4 · 주식주문거부  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |

### SHC · 상/하한가근접진입  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `sijanggubun` | 거래소/코스닥구분 | Y | String | 	1 |  |
| `hname` | 종목명 | Y | String | 	20 |  |
| `price` | 현재가 | Y | String | 	8 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	8 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `volincrate` | 거래증가율 | Y | String | 	12.2 |  |
| `updnlmtprice` | 상/하한가 | Y | String | 	8 |  |
| `updnlmtdrate` | 상/하한가대비율 | Y | String | 	6.2 |  |
| `jnilvolume` | 전일거래량 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `gwangubun` | 관리구분 | Y | String | 	1 |  |
| `undergubun` | 이상급등구분 | Y | String | 	1 |  |
| `tgubun` | 투자유의구분 | Y | String | 	1 |  |
| `wgubun` | 우선주구분 | Y | String | 	1 |  |
| `dishonest` | 불성실구분 | Y | String | 	1 |  |
| `jkrate` | 증거금률 | Y | String | 	1 |  |
| `updnlmtdaycnt` | 상한가/하한가연속일수 | Y | String | 3 |  |

### SHD · 상/하한가근접이탈  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `sijanggubun` | 거래소/코스닥구분 | Y | String | 	1 |  |
| `hname` | 종목명 | Y | String | 	20 |  |
| `price` | 현재가 | Y | String | 	8 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	8 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `volincrate` | 거래증가율 | Y | String | 	12.2 |  |
| `updnlmtprice` | 상/하한가 | Y | String | 	8 |  |
| `updnlmtdrate` | 상/하한가대비율 | Y | String | 	6.2 |  |
| `jnilvolume` | 전일거래량 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `gwangubun` | 관리구분 | Y | String | 	1 |  |
| `undergubun` | 이상급등구분 | Y | String | 	1 |  |
| `tgubun` | 투자유의구분 | Y | String | 	1 |  |
| `wgubun` | 우선주구분 | Y | String | 	1 |  |
| `dishonest` | 불성실구분 | Y | String | 	1 |  |
| `jkrate` | 증거금률 | Y | String | 	1 |  |

### SHI · 상/하한가진입  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `sijanggubun` | 거래소/코스닥구분 | Y | String | 	1 |  |
| `hname` | 종목명 | Y | String | 	20 |  |
| `price` | 현재가 | Y | String | 	8 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	8 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `volincrate` | 거래증가율 | Y | String | 	12.2 |  |
| `totofferrem` | 매도호가총수량 | Y | String | 	12 |  |
| `totbidrem` | 매수호가총수량 | Y | String | 	12 |  |
| `updnlmtstime` | 상한가/하한가최종진입시간 | Y | String | 	6 |  |
| `updnlmtdaycnt` | 상한가/하한가연속일수 | Y | String | 	3 |  |
| `jnilvolume` | 전일거래량 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `gwangubun` | 관리구분 | Y | String | 	1 |  |
| `undergubun` | 이상급등구분 | Y | String | 	1 |  |
| `tgubun` | 투자유의구분 | Y | String | 	1 |  |
| `wgubun` | 우선주구분 | Y | String | 	1 |  |
| `dishonest` | 불성실구분 | Y | String | 	1 |  |
| `jkrate` | 증거금률 | Y | String | 	1 |  |

### SHO · 상/하한가이탈  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `sijanggubun` | 거래소/코스닥구분 | Y | String | 	1 |  |
| `hname` | 종목명 | Y | String | 	20 |  |
| `price` | 현재가 | Y | String | 	8 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	8 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `volincrate` | 거래증가율 | Y | String | 	12.2 |  |
| `updnlmtprice` | 상/하한가 | Y | String | 	8 |  |
| `updnlmtchange` | 상/하한가대비 | Y | String | 	8 |  |
| `updnlmtdrate` | 상/하한가대비율 | Y | String | 	6.2 |  |
| `jnilvolume` | 전일거래량 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `gwangubun` | 관리구분 | Y | String | 	1 |  |
| `undergubun` | 이상급등구분 | Y | String | 	1 |  |
| `tgubun` | 투자유의구분 | Y | String | 	1 |  |
| `wgubun` | 우선주구분 | Y | String | 	1 |  |
| `dishonest` | 불성실구분 | Y | String | 	1 |  |
| `jkrate` | 증거금률 | Y | String | 	1 |  |

### VI_ · VI발동해제  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 6 | 단축코드 6자리 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `vi_gubun` | 구분(0:해제1:정적발동2:동적발동3:정적&동적) | Y | String | 	1 |  |
| `svi_recprice` | 정적VI발동기준가격 | Y | String | 	8 |  |
| `dvi_recprice` | 동적VI발동기준가격 | Y | String | 	8 |  |
| `vi_trgprice` | VI발동가격 | Y | String | 	8 |  |
| `shcode` | 단축코드(KEY) | Y | String | 	6 |  |
| `ref_shcode` | 참조코드 | Y | String | 	6 |  |
| `time` | 시간 | Y | String | 	6 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |

### YJ_ · 예상지수  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 	6 |  |
| `jisu` | 예상지수 | Y | String | 	8.2 |  |
| `sign` | 예상전일대비구분 | Y | String | 	1 |  |
| `change` | 예상전일비 | Y | String | 	8.2 |  |
| `drate` | 예상등락율 | Y | String | 	6.2 |  |
| `cvolume` | 예상체결량 | Y | String | 	8 |  |
| `volume` | 누적거래량 | Y | String | 	8 |  |
| `value` | 예상거래대금 | Y | String | 	8 |  |
| `upcode` | 업종코드 | Y | String | 	3 |  |

### YK3 · KOSDAQ예상체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `yeprice` | 예상체결가격 | Y | String | 	8 |  |
| `yevolume` | 예상체결수량 | Y | String | 	12 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 	1 |  |
| `jnilchange` | 예상체결가전일종가대비 | Y | String | 	8 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | String | 	6.2 |  |
| `yofferho0` | 예상매도호가 | Y | String | 	8 |  |
| `ybidho0` | 예상매수호가 | Y | String | 	8 |  |
| `yofferrem0` | 예상매도호가수량 | Y | String | 	12 |  |
| `ybidrem0` | 예상매수호가수량 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |

### YS3 · KOSPI예상체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `yeprice` | 예상체결가격 | Y | String | 	8 |  |
| `yevolume` | 예상체결수량 | Y | String | 	12 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 	1 |  |
| `jnilchange` | 예상체결가전일종가대비 | Y | String | 	8 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | String | 	6.2 |  |
| `yofferho0` | 예상매도호가 | Y | String | 	8 |  |
| `ybidho0` | 예상매수호가 | Y | String | 	8 |  |
| `yofferrem0` | 예상매도호가수량 | Y | String | 	12 |  |
| `ybidrem0` | 예상매수호가수량 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |

### ESN · 뉴ELW투자지표민감도  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 	6 |  |
| `theoryprice` | 장중이론가 | Y | String | 	10.2 |  |
| `delt` | 델타 | Y | String | 	7.6 |  |
| `gama` | 감마 | Y | String | 	7.6 |  |
| `ceta` | 세타 | Y | String | 	12.6 |  |
| `vega` | 베가 | Y | String | 	12.6 |  |
| `rhox` | 로우 | Y | String | 	12.6 |  |
| `impv` | 내재변동성 | Y | String | 	5.2 |  |
| `egearing` | E.기어링 | Y | String | 	8.2 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `elwclose` | ELW현재가 | Y | String | 8 |  |
| `sign` | ELW전일대비구분 | Y | String | 1 |  |
| `change` | ELW전일대비 | Y | String | 8 |  |
| `date` | 일자 | Y | String | 8 |  |
| `tickvalue` | 틱환산 | Y | String | 10.2 |  |
| `lp_impv` | LP내재변동성 | Y | String | 	5.2 |  |

### h2_ · ELW장전시간외호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tmofferrem` | 시간외매도잔량 | Y | String | 	12 |  |
| `tmbidrem` | 시간외매수잔량 | Y | String | 	12 |  |
| `pretmoffercha` | 시간외매도수량직전대비 | Y | String | 	12 |  |
| `pretmbidcha` | 시간외매수수량직전대비 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### h3_ · ELW호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `offerho1` | 매도호가1 | Y | String | 	7 |  |
| `bidho1` | 매수호가1 | Y | String | 	7 |  |
| `offerrem1` | 매도호가잔량1 | Y | String | 	9 |  |
| `bidrem1` | 매수호가잔량1 | Y | String | 	9 |  |
| `lp_offerho1` | LP매도호가수량1 | Y | String | 	9 |  |
| `lp_bidho1` | LP매수호가수량1 | Y | String | 	9 |  |
| `offerho2` | 매도호가2 | Y | String | 	7 |  |
| `bidho2` | 매수호가2 | Y | String | 	7 |  |
| `offerrem2` | 매도호가잔량2 | Y | String | 	9 |  |
| `bidrem2` | 매수호가잔량2 | Y | String | 	9 |  |
| `lp_offerho2` | LP매도호가수량2 | Y | String | 	9 |  |
| `lp_bidho2` | LP매수호가수량2 | Y | String | 	9 |  |
| `offerho3` | 매도호가3 | Y | String | 	7 |  |
| `bidho3` | 매수호가3 | Y | String | 	7 |  |
| `offerrem3` | 매도호가잔량3 | Y | String | 	9 |  |
| `bidrem3` | 매수호가잔량3 | Y | String | 	9 |  |
| `lp_offerho3` | LP매도호가수량3 | Y | String | 	9 |  |
| `lp_bidho3` | LP매수호가수량3 | Y | String | 	9 |  |
| `offerho4` | 매도호가4 | Y | String | 	7 |  |
| `bidho4` | 매수호가4 | Y | String | 	7 |  |
| `offerrem4` | 매도호가잔량4 | Y | String | 	9 |  |
| `bidrem4` | 매수호가잔량4 | Y | String | 	9 |  |
| `lp_offerho4` | LP매도호가수량4 | Y | String | 	9 |  |
| `lp_bidho4` | LP매수호가수량4 | Y | String | 	9 |  |
| `offerho5` | 매도호가5 | Y | String | 	7 |  |
| `bidho5` | 매수호가5 | Y | String | 	7 |  |
| `offerrem5` | 매도호가잔량5 | Y | String | 	9 |  |
| `bidrem5` | 매수호가잔량5 | Y | String | 	9 |  |
| `lp_offerho5` | LP매도호가수량5 | Y | String | 	9 |  |
| `lp_bidho5` | LP매수호가수량5 | Y | String | 	9 |  |
| `offerho6` | 매도호가6 | Y | String | 	7 |  |
| `bidho6` | 매수호가6 | Y | String | 	7 |  |
| `offerrem6` | 매도호가잔량6 | Y | String | 	9 |  |
| `bidrem6` | 매수호가잔량6 | Y | String | 	9 |  |
| `lp_offerho6` | LP매도호가수량6 | Y | String | 	9 |  |
| `lp_bidho6` | LP매수호가수량6 | Y | String | 	9 |  |
| `offerho7` | 매도호가7 | Y | String | 	7 |  |
| `bidho7` | 매수호가7 | Y | String | 	7 |  |
| `offerrem7` | 매도호가잔량7 | Y | String | 	9 |  |
| `bidrem7` | 매수호가잔량7 | Y | String | 	9 |  |
| `lp_offerho7` | LP매도호가수량7 | Y | String | 	9 |  |
| `lp_bidho7` | LP매수호가수량7 | Y | String | 	9 |  |
| `offerho8` | 매도호가8 | Y | String | 	7 |  |
| `bidho8` | 매수호가8 | Y | String | 	7 |  |
| `offerrem8` | 매도호가잔량8 | Y | String | 	9 |  |
| `bidrem8` | 매수호가잔량8 | Y | String | 	9 |  |
| `lp_offerho8` | LP매도호가수량8 | Y | String | 	9 |  |
| `lp_bidho8` | LP매수호가수량8 | Y | String | 	9 |  |
| `offerho9` | 매도호가9 | Y | String | 	7 |  |
| `bidho9` | 매수호가9 | Y | String | 	7 |  |
| `offerrem9` | 매도호가잔량9 | Y | String | 	9 |  |
| `bidrem9` | 매수호가잔량9 | Y | String | 	9 |  |
| `lp_offerho9` | LP매도호가수량9 | Y | String | 	9 |  |
| `lp_bidho9` | LP매수호가수량9 | Y | String | 	9 |  |
| `offerho10` | 매도호가10 | Y | String | 	7 |  |
| `bidho10` | 매수호가10 | Y | String | 	7 |  |
| `offerrem10` | 매도호가잔량10 | Y | String | 	9 |  |
| `bidrem10` | 매수호가잔량10 | Y | String | 	9 |  |
| `lp_offerho10` | LP매도호가수량10 | Y | String | 	9 |  |
| `lp_bidho10` | LP매수호가수량10 | Y | String | 	9 |  |
| `totofferrem` | 총매도호가잔량 | Y | String | 	9 |  |
| `totbidrem` | 총매수호가잔량 | Y | String | 	9 |  |
| `donsigubun` | 동시호가구분 | Y | String | 	1 |  |
| `spread` | 스프레드 | Y | String | 	6.2 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### k1_ · ELW거래원  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `offerno1` | 매도증권사코드1 | Y | String | 	3 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `bidno1` | 매수증권사코드1 | Y | String | 	3 |  |
| `offertrad1` | 매도회원사명1 | Y | String | 	6 |  |
| `bidtrad1` | 매수회원사명1 | Y | String | 	6 |  |
| `tradmdvol1` | 매도거래량1 | Y | String | 	10 |  |
| `tradmsvol1` | 매수거래량1 | Y | String | 	10 |  |
| `tradmdrate1` | 매도거래량비중1 | Y | String | 	6.2 |  |
| `tradmsrate1` | 매도거래량비중1 | Y | String | 	6.2 |  |
| `tradmdcha1` | 매도거래량직전대비1 | Y | String | 	10 |  |
| `tradmscha1` | 매수거래량직전대비1 | Y | String | 	10 |  |
| `offerno2` | 매도증권사코드2 | Y | String | 	3 |  |
| `bidno2` | 매수증권사코드2 | Y | String | 	3 |  |
| `offertrad2` | 매도회원사명2 | Y | String | 	6 |  |
| `bidtrad2` | 매수회원사명2 | Y | String | 	6 |  |
| `tradmdvol2` | 매도거래량2 | Y | String | 	10 |  |
| `tradmsvol2` | 매수거래량2 | Y | String | 	10 |  |
| `tradmdrate2` | 매도거래량비중2 | Y | String | 	6.2 |  |
| `tradmsrate2` | 매수거래량비중2 | Y | String | 	6.2 |  |
| `tradmdcha2` | 매도거래량직전대비2 | Y | String | 	10 |  |
| `tradmscha2` | 매수거래량직전대비2 | Y | String | 	10 |  |
| `offerno3` | 매도증권사코드3 | Y | String | 	3 |  |
| `bidno3` | 매수증권사코드3 | Y | String | 	3 |  |
| `offertrad3` | 매도회원사명3 | Y | String | 	6 |  |
| `bidtrad3` | 매수회원사명3 | Y | String | 	6 |  |
| `tradmdvol3` | 매도거래량3 | Y | String | 	10 |  |
| `tradmsvol3` | 매수거래량3 | Y | String | 	10 |  |
| `tradmdrate3` | 매도거래량비중3 | Y | String | 	6.2 |  |
| `tradmsrate3` | 매수거래량비중3 | Y | String | 	6.2 |  |
| `tradmdcha3` | 매도거래량직전대비3 | Y | String | 	10 |  |
| `tradmscha3` | 매수거래량직전대비3 | Y | String | 	10 |  |
| `offerno4` | 매도증권사코드4 | Y | String | 	3 |  |
| `bidno4` | 매수증권사코드4 | Y | String | 	3 |  |
| `offertrad4` | 매도회원사명4 | Y | String | 	6 |  |
| `bidtrad4` | 매수회원사명4 | Y | String | 	6 |  |
| `tradmdvol4` | 매도거래량4 | Y | String | 	10 |  |
| `tradmsvol4` | 매수거래량4 | Y | String | 	10 |  |
| `tradmdrate4` | 매도거래량비중4 | Y | String | 	6.2 |  |
| `tradmsrate4` | 매수거래량비중4 | Y | String | 	6.2 |  |
| `tradmdcha4` | 매도거래량직전대비4 | Y | String | 	10 |  |
| `tradmscha4` | 매수거래량직전대비4 | Y | String | 	10 |  |
| `offerno5` | 매도증권사코드5 | Y | String | 	3 |  |
| `bidno5` | 매수증권사코드5 | Y | String | 	3 |  |
| `offertrad5` | 매도회원사명5 | Y | String | 	6 |  |
| `bidtrad5` | 매수회원사명5 | Y | String | 	6 |  |
| `tradmdvol5` | 매도거래량5 | Y | String | 	10 |  |
| `tradmsvol5` | 매수거래량5 | Y | String | 	10 |  |
| `tradmdrate5` | 매도거래량비중5 | Y | String | 	6.2 |  |
| `tradmsrate5` | 매수거래량비중5 | Y | String | 	6.2 |  |
| `tradmdcha5` | 매도거래량직전대비5 | Y | String | 	10 |  |
| `tradmscha5` | 매수거래량직전대비5 | Y | String | 	10 |  |
| `ftradmdvol` | 외국계증권사매도합계 | Y | String | 	10 |  |
| `ftradmsvol` | 외국계증권사매수합계 | Y | String | 	10 |  |
| `ftradmdrate` | 외국계증권사매도거래량비중 | Y | String | 	6.2 |  |
| `ftradmsrate` | 외국계증권사매수거래량비중 | Y | String | 	6.2 |  |
| `ftradmdcha` | 외국계증권사매도거래량직전대비 | Y | String | 	10 |  |
| `ftradmscha` | 외국계증권사매수거래량직전대비 | Y | String | 	10 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### s2_ · ELW우선호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `offerho` | 매도호가 | Y | String | 	8 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `bidho` | 매수호가 | Y | String | 	8 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### s3_ · ELW체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `chetime` | 체결시간 | Y | String | 	6 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	8 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `price` | 현재가 | Y | String | 	8 |  |
| `opentime` | 시가시간 | Y | String | 	6 |  |
| `open` | 시가 | Y | String | 	8 |  |
| `hightime` | 고가시간 | Y | String | 	6 |  |
| `high` | 고가 | Y | String | 	8 |  |
| `lowtime` | 저가시간 | Y | String | 	6 |  |
| `low` | 저가 | Y | String | 	8 |  |
| `cgubun` | 체결구분 | Y | String | 	1 |  |
| `cvolume` | 체결량 | Y | String | 	8 |  |
| `volume` | 누적거래량 | Y | String | 	12 |  |
| `value` | 누적거래대금 | Y | String | 	12 |  |
| `mdvolume` | 매도누적체결량 | Y | String | 	12 |  |
| `mdchecnt` | 매도누적체결건수 | Y | String | 	8 |  |
| `msvolume` | 매수누적체결량 | Y | String | 	12 |  |
| `mschecnt` | 매수누적체결건수 | Y | String | 	8 |  |
| `cpower` | 체결강도 | Y | String | 	9.2 |  |
| `w_avrg` | 가중평균가 | Y | String | 	8 |  |
| `offerho` | 매도호가 | Y | String | 	8 |  |
| `bidho` | 매수호가 | Y | String | 	8 |  |
| `status` | 장정보 | Y | String | 	2 |  |
| `jnilvolume` | 전일동시간대거래량 | Y | String | 	12 |  |
| `premium` | 프리미엄 | Y | String | 	8.2 |  |
| `moneyness` | ATM구분 | Y | String | 	1 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |
| `lpvolume` | LP보유수량 | Y | String | 	15 |  |

### s4_ · ELW기세  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `change` | 전일대비 | Y | String | 	8 |  |
| `drate` | 등락율 | Y | String | 	6.2 |  |
| `price` | 현재가 | Y | String | 	8 |  |
| `opentime` | 시가시간 | Y | String | 	6 |  |
| `open` | 시가 | Y | String | 	8 |  |
| `hightime` | 고가시간 | Y | String | 	6 |  |
| `high` | 고가 | Y | String | 	8 |  |
| `lowtime` | 저가시간 | Y | String | 	6 |  |
| `low` | 저가 | Y | String | 	8 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### Ys3 · ELW예상체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hotime` | 호가시간 | Y | String | 	6 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `yeprice` | 예상체결가격 | Y | String | 	8 |  |
| `yevolume` | 예상체결수량 | Y | String | 	12 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 	1 |  |
| `jnilchange` | 예상체결가전일종가대비 | Y | String | 	8 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | String | 	6.2 |  |
| `yofferho0` | 예상매도호가 | Y | String | 	8 |  |
| `ybidho0` | 예상매수호가 | Y | String | 	8 |  |
| `yofferrem0` | 예상매도호가수량 | Y | String | 	12 |  |
| `ybidrem0` | 예상매수호가수량 | Y | String | 	12 |  |
| `shcode` | 단축코드 | Y | String | 	6 |  |

### NS3 · (NXT)체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 10 | 단축코드 7자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `chetime` | 체결시간 | Y | String | 6 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `drate` | 등락율 | Y | Number | 6.2 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `opentime` | 시가시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `hightime` | 고가시간 | Y | Number | 8 |  |
| `lowtime` | 저가시간 | Y | String | 6 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `cgubun` | 체결구분 | Y | String | 1 |  |
| `cvolume` | 체결량 | Y | Number | 8 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `value` | 누적거래대금 | Y | Number | 12 |  |
| `mdvolume` | 매도누적체결량 | Y | Number | 12 |  |
| `mdchecnt` | 매도누적체결건수 | Y | Number | 8 |  |
| `msvolume` | 매수누적체결량 | Y | Number | 12 |  |
| `mschecnt` | 매수누적체결건수 | Y | Number | 8 |  |
| `cpower` | 체결강도 | Y | Number | 9.2 |  |
| `w_avrg` | 가중평균가 | Y | Number | 8 |  |
| `offerho` | 매도호가 | Y | Number | 8 |  |
| `bidho` | 매수호가 | Y | Number | 8 |  |
| `status` | 장정보 | Y | String | 2 |  |
| `jnilvolume` | 전일동시간대거래량 | Y | Number | 12 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### NH1 · (NXT)호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 10 | 단축코드 7자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `hotime` | 호가시간 | Y | String | 6 |  |
| `offerho1` | 매도호가1 | Y | Number | 7 |  |
| `bidho1` | 매수호가1 | Y | Number | 7 |  |
| `offerrem1` | 매도호가잔량1 | Y | Number | 9 |  |
| `bidrem1` | 매수호가잔량1 | Y | Number | 9 |  |
| `offerho2` | 매도호가2 | Y | Number | 7 |  |
| `bidho2` | 매수호가2 | Y | Number | 7 |  |
| `offerrem2` | 매도호가잔량2 | Y | Number | 9 |  |
| `bidrem2` | 매수호가잔량2 | Y | Number | 9 |  |
| `offerho3` | 매도호가3 | Y | Number | 7 |  |
| `bidho3` | 매수호가3 | Y | Number | 7 |  |
| `offerrem3` | 매도호가잔량3 | Y | Number | 9 |  |
| `bidrem3` | 매수호가잔량3 | Y | Number | 9 |  |
| `offerho4` | 매도호가4 | Y | Number | 7 |  |
| `bidho4` | 매수호가4 | Y | Number | 7 |  |
| `offerrem4` | 매도호가잔량4 | Y | Number | 9 |  |
| `bidrem4` | 매수호가잔량4 | Y | Number | 9 |  |
| `offerho5` | 매도호가5 | Y | Number | 7 |  |
| `bidho5` | 매수호가5 | Y | Number | 7 |  |
| `offerrem5` | 매도호가잔량5 | Y | Number | 9 |  |
| `bidrem5` | 매수호가잔량5 | Y | Number | 9 |  |
| `offerho6` | 매도호가6 | Y | Number | 7 |  |
| `bidho6` | 매수호가6 | Y | Number | 7 |  |
| `offerrem6` | 매도호가잔량6 | Y | Number | 9 |  |
| `bidrem6` | 매수호가잔량6 | Y | Number | 9 |  |
| `offerho7` | 매도호가7 | Y | Number | 7 |  |
| `bidho7` | 매수호가7 | Y | Number | 7 |  |
| `offerrem7` | 매도호가잔량7 | Y | Number | 9 |  |
| `bidrem7` | 매수호가잔량7 | Y | Number | 9 |  |
| `offerho8` | 매도호가8 | Y | Number | 7 |  |
| `bidho8` | 매수호가8 | Y | Number | 7 |  |
| `offerrem8` | 매도호가잔량8 | Y | Number | 9 |  |
| `bidrem8` | 매수호가잔량8 | Y | Number | 9 |  |
| `offerho9` | 매도호가9 | Y | Number | 7 |  |
| `bidho9` | 매수호가9 | Y | Number | 7 |  |
| `offerrem9` | 매도호가잔량9 | Y | Number | 9 |  |
| `bidrem9` | 매수호가잔량9 | Y | Number | 9 |  |
| `offerho10` | 매도호가10 | Y | Number | 7 |  |
| `bidho10` | 매수호가10 | Y | Number | 7 |  |
| `offerrem10` | 매도호가잔량10 | Y | Number | 9 |  |
| `bidrem10` | 매수호가잔량10 | Y | Number | 9 |  |
| `totofferrem` | 총매도호가잔량 | Y | Number | 9 |  |
| `totbidrem` | 총매수호가잔량 | Y | Number | 9 |  |
| `donsigubun` | 동시호가구분 | Y | String | 1 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `alloc_gubun` | 배분적용구분 | Y | String | 1 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `midprice` | 중간가격 | Y | Number | 8 |  |
| `offermidsumrem` | 매도중간가잔량합계수량 | Y | Number | 9 |  |
| `bidmidsumrem` | 매수중간가잔량합계수량 | Y | Number | 9 |  |
| `midsumrem` | 중간가잔량합계수량 | Y | Number | 9 |  |
| `midsumremgubun` | 중간가잔량구분(''없음'1'매도'2'매수) | Y | String | 1 | ''없음'1'매도'2'매수 |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### NS2 · (NXT)우선호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 10 | 단축코드 7자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `offerho` | 매도호가 | Y | Number | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `bidho` | 매수호가 | Y | Number | 8 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### NYS · (NXT)예상체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 110 | 단축코드 7자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hotime` | 호가시간 | Y | String | 6 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `yeprice` | 예상체결가격 | Y | Number | 8 |  |
| `yevolume` | 예상체결수량 | Y | Number | 12 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 1 |  |
| `jnilchange` | 예상체결가전일종가대비 | Y | Number | 8 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | Number | 6.2 |  |
| `yofferho0` | 예상매도호가 | Y | Number | 8 |  |
| `ybidho0` | 예상매수호가 | Y | Number | 8 |  |
| `yofferrem0` | 예상매도호가수량 | Y | Number | 12 |  |
| `ybidrem0` | 예상매수호가수량 | Y | Number | 12 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### NVI · (NXT)VI 발동 해제  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_key` | 단축코드 | N | String | 10 | 'N' + 단축코드 6자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `vi_gubun` | 구분 | Y | String | 1 | 0:해제1:정적발동2:동적발동3:정적&동적 |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `svi_recprice` | 정적VI발동기준가격 | Y | Number | 8 |  |
| `dvi_recprice` | 동적VI발동기준가격 | Y | Number | 8 |  |
| `vi_trgprice` | VI발동가격 | Y | Number | 8 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `ref_shcode` | 참조코드(미사용) | Y | String | 6 |  |
| `time` | 시간 | Y | String | 6 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### NK1 · (NXT)거래원  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | Y | String | 10 | 단축코드 7자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `offerno1` | 매도증권사코드1 | Y | String | 3 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `bidno1` | 매수증권사코드1 | Y | String | 3 |  |
| `offertrad1` | 매도회원사명1 | Y | String | 6 |  |
| `bidtrad1` | 매수회원사명1 | Y | String | 6 |  |
| `tradmdvol1` | 매도거래량1 | Y | Number | 10 |  |
| `tradmsvol1` | 매수거래량1 | Y | Number | 10 |  |
| `tradmdrate1` | 매도거래량비중1 | Y | Number | 6.2 |  |
| `tradmsrate1` | 매도거래량비중1 | Y | Number | 6.2 |  |
| `tradmdcha1` | 매도거래량직전대비1 | Y | Number | 10 |  |
| `tradmscha1` | 매수거래량직전대비1 | Y | Number | 10 |  |
| `offerno2` | 매도증권사코드2 | Y | String | 3 |  |
| `bidno2` | 매수증권사코드2 | Y | String | 3 |  |
| `offertrad2` | 매도회원사명2 | Y | String | 6 |  |
| `bidtrad2` | 매수회원사명2 | Y | String | 6 |  |
| `tradmdvol2` | 매도거래량2 | Y | Number | 10 |  |
| `tradmsvol2` | 매수거래량2 | Y | Number | 10 |  |
| `tradmdrate2` | 매도거래량비중2 | Y | Number | 6.2 |  |
| `tradmsrate2` | 매수거래량비중2 | Y | Number | 6.2 |  |
| `tradmdcha2` | 매도거래량직전대비2 | Y | Number | 10 |  |
| `tradmscha2` | 매수거래량직전대비2 | Y | Number | 10 |  |
| `offerno3` | 매도증권사코드3 | Y | String | 3 |  |
| `bidno3` | 매수증권사코드3 | Y | String | 3 |  |
| `offertrad3` | 매도회원사명3 | Y | String | 6 |  |
| `bidtrad3` | 매수회원사명3 | Y | String | 6 |  |
| `tradmdvol3` | 매도거래량3 | Y | Number | 10 |  |
| `tradmsvol3` | 매수거래량3 | Y | Number | 10 |  |
| `tradmdrate3` | 매도거래량비중3 | Y | Number | 6.2 |  |
| `tradmsrate3` | 매수거래량비중3 | Y | Number | 6.2 |  |
| `tradmdcha3` | 매도거래량직전대비3 | Y | Number | 10 |  |
| `tradmscha3` | 매수거래량직전대비3 | Y | Number | 10 |  |
| `offerno4` | 매도증권사코드4 | Y | String | 3 |  |
| `bidno4` | 매수증권사코드4 | Y | String | 3 |  |
| `offertrad4` | 매도회원사명4 | Y | String | 6 |  |
| `bidtrad4` | 매수회원사명4 | Y | String | 6 |  |
| `tradmdvol4` | 매도거래량4 | Y | Number | 10 |  |
| `tradmsvol4` | 매수거래량4 | Y | Number | 10 |  |
| `tradmdrate4` | 매도거래량비중4 | Y | Number | 6.2 |  |
| `tradmsrate4` | 매수거래량비중4 | Y | Number | 6.2 |  |
| `tradmdcha4` | 매도거래량직전대비4 | Y | Number | 10 |  |
| `tradmscha4` | 매수거래량직전대비4 | Y | Number | 10 |  |
| `offerno5` | 매도증권사코드5 | Y | String | 3 |  |
| `bidno5` | 매수증권사코드5 | Y | String | 3 |  |
| `offertrad5` | 매도회원사명5 | Y | String | 6 |  |
| `bidtrad5` | 매수회원사명5 | Y | String | 6 |  |
| `tradmdvol5` | 매도거래량5 | Y | Number | 10 |  |
| `tradmsvol5` | 매수거래량5 | Y | Number | 10 |  |
| `tradmdrate5` | 매도거래량비중5 | Y | Number | 6.2 |  |
| `tradmsrate5` | 매수거래량비중5 | Y | Number | 6.2 |  |
| `tradmdcha5` | 매도거래량직전대비5 | Y | Number | 10 |  |
| `tradmscha5` | 매수거래량직전대비5 | Y | Number | 10 |  |
| `ftradmdvol` | 외국계증권사매도합계 | Y | Number | 10 |  |
| `ftradmsvol` | 외국계증권사매수합계 | Y | Number | 10 |  |
| `ftradmdrate` | 외국계증권사매도거래량비중 | Y | Number | 6.2 |  |
| `ftradmsrate` | 외국계증권사매수거래량비중 | Y | Number | 6.2 |  |
| `ftradmdcha` | 외국계증권사매도거래량직전대비 | Y | Number | 10 |  |
| `ftradmscha` | 외국계증권사매수거래량직전대비 | Y | Number | 10 |  |
| `shcode` | 단축코드 | Y | Number | 9 |  |
| `tradmdval1` | 매도거래대금1 | Y | Number | 15 |  |
| `tradmsval1` | 매수거래대금1 | Y | Number | 15 |  |
| `tradmdavg1` | 매도평균단가1 | Y | Number | 7 |  |
| `tradmsavg1` | 매수평균단가1 | Y | Number | 7 |  |
| `tradmdval2` | 매도거래대금2 | Y | Number | 15 |  |
| `tradmsval2` | 매수거래대금2 | Y | Number | 15 |  |
| `tradmdavg2` | 매도평균단가2 | Y | Number | 7 |  |
| `tradmsavg2` | 매수평균단가2 | Y | Number | 7 |  |
| `tradmdval3` | 매도거래대금3 | Y | Number | 15 |  |
| `tradmsval3` | 매수거래대금3 | Y | Number | 15 |  |
| `tradmdavg3` | 매도평균단가3 | Y | Number | 7 |  |
| `tradmsavg3` | 매수평균단가3 | Y | Number | 7 |  |
| `tradmdval4` | 매도거래대금4 | Y | Number | 15 |  |
| `tradmsval4` | 매수거래대금4 | Y | Number | 15 |  |
| `tradmdavg4` | 매도평균단가4 | Y | Number | 7 |  |
| `tradmsavg4` | 매수평균단가4 | Y | Number | 7 |  |
| `tradmdval5` | 매도거래대금5 | Y | Number | 15 |  |
| `tradmsval5` | 매수거래대금5 | Y | Number | 15 |  |
| `tradmdavg5` | 매도평균단가5 | Y | Number | 7 |  |
| `tradmsavg5` | 매수평균단가5 | Y | Number | 7 |  |
| `ftradmdval` | 외국계증권사매도거래대금 | Y | Number | 15 |  |
| `ftradmsval` | 외국계증권사매수거래대금 | Y | Number | 15 |  |
| `ftradmdavg` | 외국계증권사매도평균단가 | Y | Number | 7 |  |
| `ftradmsavg` | 외국계증권사매수평균단가 | Y | Number | 7 |  |
| `time` | 수신시간 | Y | String | 6 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### NPH · (NXT)프로그램매매종목별  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | N | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | Y | String | 10 | 단축코드 7자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `time` | 수신시간 | Y | String | 6 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | Number | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `volume` | 누적거래량 | Y | Number | 10 |  |
| `drate` | 등락율 | Y | Number | 6.2 |  |
| `cdhrem` | 차익매도호가잔량 | Y | Number | 12 |  |
| `cshrem` | 차익매수호가잔량 | Y | Number | 12 |  |
| `bdhrem` | 비차익매도호가잔량 | Y | Number | 12 |  |
| `bshrem` | 비차익매수호가잔량 | Y | Number | 12 |  |
| `cdhvolume` | 차익매도호가수량 | Y | Number | 12 |  |
| `cshvolume` | 차익매수호가수량 | Y | Number | 12 |  |
| `bdhvolume` | 비차익매도호가수량 | Y | Number | 12 |  |
| `bshvolume` | 비차익매수호가수량 | Y | Number | 12 |  |
| `dwcvolume` | 전체매도위탁체결수량 | Y | Number | 12 |  |
| `swcvolume` | 전체매수위탁체결수량 | Y | Number | 12 |  |
| `djcvolume` | 전체매도자기체결수량 | Y | Number | 12 |  |
| `sjcvolume` | 전체매수자기체결수량 | Y | Number | 12 |  |
| `tdvolume` | 전체매도체결수량 | Y | Number | 12 |  |
| `tsvolume` | 전체매수체결수량 | Y | Number | 12 |  |
| `tvol` | 전체순매수수량 | Y | Number | 12 |  |
| `dwcvalue` | 전체매도위탁체결금액 | Y | Number | 15 |  |
| `swcvalue` | 전체매수위탁체결금액 | Y | Number | 15 |  |
| `djcvalue` | 전체매도자기체결금액 | Y | Number | 15 |  |
| `sjcvalue` | 전체매수자기체결금액 | Y | Number | 15 |  |
| `tdvalue` | 전체매도체결금액 | Y | Number | 15 |  |
| `tsvalue` | 전체매수체결금액 | Y | Number | 15 |  |
| `tval` | 전체순매수금액 | Y | Number | 15 |  |
| `pdgvolume` | 매도사전공시수량 | Y | Number | 12 |  |
| `psgvolume` | 매수사전공시수량 | Y | Number | 12 |  |
| `shcode` | 종목코드 | Y | Number | 12 |  |
| `ex_shcode` | 거래소별단축코드 | Y | Number | 10 |  |

### NPM · (NXT)프로그램매매전체집계  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 2 | 'N' + 구분값 / N0:코스피 / N1:코스닥 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `time` | 수신시간 | Y | String | 6 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `cdhrem` | 차익매도호가잔량 | Y | Number | 6 |  |
| `cshrem` | 차익매수호가잔량 | Y | Number | 6 |  |
| `bdhrem` | 비차익매도호가잔량 | Y | Number | 6 |  |
| `bshrem` | 비차익매수호가잔량 | Y | Number | 6 |  |
| `cdhvolume` | 차익매도호가수량 | Y | Number | 6 |  |
| `cshvolume` | 차익매수호가수량 | Y | Number | 6 |  |
| `bdhvolume` | 비차익매도호가수량 | Y | Number | 6 |  |
| `bshvolume` | 비차익매수호가수량 | Y | Number | 6 |  |
| `cdwvolume` | 차익매도위탁체결수량 | Y | Number | 6 |  |
| `cdjvolume` | 차익매도자기체결수량 | Y | Number | 6 |  |
| `cswvolume` | 차익매수위탁체결수량 | Y | Number | 6 |  |
| `csjvolume` | 차익매수자기체결수량 | Y | Number | 6 |  |
| `cwvol` | 차익위탁순매수수량 | Y | Number | 6 |  |
| `cjvol` | 차익자기순매수수량 | Y | Number | 6 |  |
| `bdwvolume` | 비차익매도위탁체결수량 | Y | Number | 6 |  |
| `bdjvolume` | 비차익매도자기체결수량 | Y | Number | 6 |  |
| `bswvolume` | 비차익매수위탁체결수량 | Y | Number | 6 |  |
| `bsjvolume` | 비차익매수자기체결수량 | Y | Number | 6 |  |
| `bwvol` | 비차익위탁순매수수량 | Y | Number | 6 |  |
| `bjvol` | 비차익자기순매수수량 | Y | Number | 6 |  |
| `dwvolume` | 전체매도위탁체결수량 | Y | Number | 6 |  |
| `swvolume` | 전체매수위탁체결수량 | Y | Number | 6 |  |
| `wvol` | 전체위탁순매수수량 | Y | Number | 6 |  |
| `djvolume` | 전체매도자기체결수량 | Y | Number | 6 |  |
| `sjvolume` | 전체매수자기체결수량 | Y | Number | 6 |  |
| `jvol` | 전체자기순매수수량 | Y | Number | 6 |  |
| `cdwvalue` | 차익매도위탁체결금액 | Y | Number | 8 |  |
| `cdjvalue` | 차익매도자기체결금액 | Y | Number | 8 |  |
| `cswvalue` | 차익매수위탁체결금액 | Y | Number | 8 |  |
| `csjvalue` | 차익매수자기체결금액 | Y | Number | 8 |  |
| `cwval` | 차익위탁순매수금액 | Y | Number | 8 |  |
| `cjval` | 차익자기순매수금액 | Y | Number | 8 |  |
| `bdwvalue` | 비차익매도위탁체결금액 | Y | Number | 8 |  |
| `bdjvalue` | 비차익매도자기체결금액 | Y | Number | 8 |  |
| `bswvalue` | 비차익매수위탁체결금액 | Y | Number | 8 |  |
| `bsjvalue` | 비차익매수자기체결금액 | Y | Number | 8 |  |
| `bwval` | 비차익위탁순매수금액 | Y | Number | 8 |  |
| `bjval` | 비차익자기순매수금액 | Y | Number | 8 |  |
| `dwvalue` | 전체매도위탁체결금액 | Y | Number | 8 |  |
| `swvalue` | 전체매수위탁체결금액 | Y | Number | 8 |  |
| `wval` | 전체위탁순매수금액 | Y | Number | 8 |  |
| `djvalue` | 전체매도자기체결금액 | Y | Number | 8 |  |
| `sjvalue` | 전체매수자기체결금액 | Y | Number | 8 |  |
| `jval` | 전체자기순매수금액 | Y | Number | 8 |  |
| `k200jisu` | KOSPI200지수 | Y | Number | 6.2 |  |
| `k200sign` | KOSPI200전일대비구분 | Y | String | 1 |  |
| `change` | KOSPI200전일대비 | Y | Number | 6.2 |  |
| `k200basis` | KOSPI200베이시스 | Y | Number | 4.2 |  |
| `cdvolume` | 차익매도체결수량합계 | Y | Number | 6 |  |
| `csvolume` | 차익매수체결수량합계 | Y | Number | 6 |  |
| `cvol` | 차익순매수수량합계 | Y | Number | 6 |  |
| `bdvolume` | 비차익매도체결수량합계 | Y | Number | 6 |  |
| `bsvolume` | 비차익매수체결수량합계 | Y | Number | 6 |  |
| `bvol` | 비차익순매수수량합계 | Y | Number | 6 |  |
| `tdvolume` | 전체매도체결수량합계 | Y | Number | 6 |  |
| `tsvolume` | 전체매수체결수량합계 | Y | Number | 6 |  |
| `tvol` | 전체순매수수량합계 | Y | Number | 6 |  |
| `cdvalue` | 차익매도체결금액합계 | Y | Number | 8 |  |
| `csvalue` | 차익매수체결금액합계 | Y | Number | 8 |  |
| `cval` | 차익순매수금액합계 | Y | Number | 8 |  |
| `bdvalue` | 비차익매도체결금액합계 | Y | Number | 8 |  |
| `bsvalue` | 비차익매수체결금액합계 | Y | Number | 8 |  |
| `bval` | 비차익순매수금액합계 | Y | Number | 8 |  |
| `tdvalue` | 전체매도체결금액합계 | Y | Number | 8 |  |
| `tsvalue` | 전체매수체결금액합계 | Y | Number | 8 |  |
| `tval` | 전체순매수금액합계 | Y | Number | 8 |  |
| `p_cdvolcha` | 차익매도체결수량직전대비 | Y | Number | 6 |  |
| `p_csvolcha` | 차익매수체결수량직전대비 | Y | Number | 6 |  |
| `p_cvolcha` | 차익순매수수량직전대비 | Y | Number | 6 |  |
| `p_bdvolcha` | 비차익매도체결수량직전대비 | Y | Number | 6 |  |
| `p_bsvolcha` | 비차익매수체결수량직전대비 | Y | Number | 6 |  |
| `p_bvolcha` | 비차익순매수수량직전대비 | Y | Number | 6 |  |
| `p_tdvolcha` | 전체매도체결수량직전대비 | Y | Number | 6 |  |
| `p_tsvolcha` | 전체매수체결수량직전대비 | Y | Number | 6 |  |
| `p_tvolcha` | 전체순매수수량직전대비 | Y | Number | 6 |  |
| `p_cdvalcha` | 차익매도체결금액직전대비 | Y | Number | 8 |  |
| `p_csvalcha` | 차익매수체결금액직전대비 | Y | Number | 8 |  |
| `p_cvalcha` | 차익순매수금액직전대비 | Y | Number | 8 |  |
| `p_bdvalcha` | 비차익매도체결금액직전대비 | Y | Number | 8 |  |
| `p_bsvalcha` | 비차익매수체결금액직전대비 | Y | Number | 8 |  |
| `p_bvalcha` | 비차익순매수금액직전대비 | Y | Number | 8 |  |
| `p_tdvalcha` | 전체매도체결금액직전대비 | Y | Number | 8 |  |
| `p_tsvalcha` | 전체매수체결금액직전대비 | Y | Number | 8 |  |
| `p_tvalcha` | 전체순매수금액직전대비 | Y | Number | 8 |  |
| `gubun` | 구분값 | Y | String | 1 |  |
| `ex_gubun` | 거래소별구분값 | Y | String | 2 |  |

### NBT · (NXT)시간대별투자자매매추이  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 4 | N + 업종코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tjjtime` | 수신시간 | Y | String | 8 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `tjjcode1` | 투자자코드1(개인) | Y | String | 4 |  |
| `msvolume1` | 매수거래량1 | Y | Number | 8 |  |
| `mdvolume1` | 매도거래량1 | Y | Number | 8 |  |
| `msvol1` | 거래량순매수1 | Y | Number | 8 |  |
| `msvalue1` | 매수거래대금1 | Y | Number | 6 |  |
| `mdvalue1` | 매도거래대금1 | Y | Number | 6 |  |
| `msval1` | 거래대금순매수1 | Y | Number | 6 |  |
| `tjjcode2` | 투자자코드2(외국인) | Y | String |  |  |
| `msvolume2` | 매수거래량2 | Y | Number | 8 |  |
| `mdvolume2` | 매도거래량2 | Y | Number | 8 |  |
| `msvol2` | 거래량순매수2 | Y | Number | 8 |  |
| `msvalue2` | 매수거래대금2 | Y | Number | 6 |  |
| `mdvalue2` | 매도거래대금2 | Y | Number | 6 |  |
| `msval2` | 거래대금순매수2 | Y | Number | 6 |  |
| `tjjcode3` | 투자자코드3(기관계) | Y | String | 4 |  |
| `msvolume3` | 매수거래량3 | Y | Number | 8 |  |
| `mdvolume3` | 매도거래량3 | Y | Number | 8 |  |
| `msvol3` | 거래량순매수3 | Y | Number | 8 |  |
| `msvalue3` | 매수거래대금3 | Y | Number | 6 |  |
| `mdvalue3` | 매도거래대금3 | Y | Number | 6 |  |
| `msval3` | 거래대금순매수3 | Y | Number | 6 |  |
| `tjjcode4` | 투자자코드4(증권) | Y | String | 4 |  |
| `msvolume4` | 매수거래량4 | Y | Number | 8 |  |
| `mdvolume4` | 매도거래량4 | Y | Number | 8 |  |
| `msvol4` | 거래량순매수4 | Y | Number | 8 |  |
| `msvalue4` | 매수거래대금4 | Y | Number | 6 |  |
| `mdvalue4` | 매도거래대금4 | Y | Number | 6 |  |
| `msval4` | 거래대금순매수4 | Y | Number | 6 |  |
| `tjjcode5` | 투자자코드5(투신) | Y | String | 4 |  |
| `msvolume5` | 매수거래량5 | Y | Number | 8 |  |
| `mdvolume5` | 매도거래량5 | Y | Number | 8 |  |
| `msvol5` | 거래량순매수5 | Y | Number | 8 |  |
| `msvalue5` | 매수거래대금5 | Y | Number | 6 |  |
| `mdvalue5` | 매도거래대금5 | Y | Number | 6 |  |
| `msval5` | 거래대금순매수5 | Y | Number | 6 |  |
| `tjjcode6` | 투자자코드6(은행) | Y | String | 4 |  |
| `msvolume6` | 매수거래량6 | Y | Number | 8 |  |
| `mdvolume6` | 매도거래량6 | Y | Number | 8 |  |
| `msvol6` | 거래량순매수6 | Y | Number | 8 |  |
| `msvalue6` | 매수거래대금6 | Y | Number | 6 |  |
| `mdvalue6` | 매도거래대금6 | Y | Number | 6 |  |
| `msval6` | 거래대금순매수6 | Y | Number | 6 |  |
| `tjjcode7` | 투자자코드7(보험) | Y | String | 4 |  |
| `msvolume7` | 매수거래량7 | Y | Number | 8 |  |
| `mdvolume7` | 매도거래량7 | Y | Number | 8 |  |
| `msvol7` | 거래량순매수7 | Y | Number | 8 |  |
| `msvalue7` | 매수거래대금7 | Y | Number | 6 |  |
| `mdvalue7` | 매도거래대금7 | Y | Number | 6 |  |
| `msval7` | 거래대금순매수7 | Y | Number | 6 |  |
| `tjjcode8` | 투자자코드8(종금) | Y | String | 4 |  |
| `msvolume8` | 매수거래량8 | Y | Number | 8 |  |
| `mdvolume8` | 매도거래량8 | Y | Number | 8 |  |
| `msvol8` | 거래량순매수8 | Y | Number | 8 |  |
| `msvalue8` | 매수거래대금8 | Y | Number | 6 |  |
| `mdvalue8` | 매도거래대금8 | Y | Number | 6 |  |
| `msval8` | 거래대금순매수8 | Y | Number | 6 |  |
| `tjjcode9` | 투자자코드9(기금) | Y | Number | 4 |  |
| `msvolume9` | 매수거래량9 | Y | Number | 8 |  |
| `mdvolume9` | 매도거래량9 | Y | Number | 8 |  |
| `msvol9` | 거래량순매수9 | Y | Number | 8 |  |
| `msvalue9` | 매수거래대금9 | Y | Number | 6 |  |
| `mdvalue9` | 매도거래대금9 | Y | Number | 6 |  |
| `msval9` | 거래대금순매수9 | Y | Number | 6 |  |
| `tjjcode10` | 투자자코드10(선물업자) | Y | String | 4 |  |
| `msvolume10` | 매수거래량10 | Y | Number | 8 |  |
| `mdvolume10` | 매도거래량10 | Y | Number | 8 |  |
| `msvol10` | 거래량순매수10 | Y | Number | 8 |  |
| `msvalue10` | 매수거래대금10 | Y | Number | 8 |  |
| `mdvalue10` | 매도거래대금10 | Y | Number | 6 |  |
| `msval10` | 거래대금순매수10 | Y | Number | 6 |  |
| `tjjcode11` | 투자자코드11(기타) | Y | String | 4 |  |
| `msvolume11` | 매수거래량11 | Y | Number | 8 |  |
| `mdvolume11` | 매도거래량11 | Y | Number | 8 |  |
| `msvol11` | 거래량순매수11 | Y | Number | 8 |  |
| `msvalue11` | 매수거래대금11 | Y | Number | 6 |  |
| `mdvalue11` | 매도거래대금11 | Y | Number | 6 |  |
| `msval11` | 거래대금순매수11 | Y | Number | 6 |  |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `tjjcode0` | 투자자코드0(사모펀드) | Y | String | 4 |  |
| `msvolume0` | 매수거래량0 | Y | Number | 8 |  |
| `mdvolume0` | 매도거래량0 | Y | Number | 8 |  |
| `msvol0` | 거래량순매수0 | Y | Number | 8 |  |
| `msvalue0` | 매수거래대금0 | Y | Number | 6 |  |
| `mdvalue0` | 매도거래대금0 | Y | Number | 6 |  |
| `msval0` | 거래대금순매수0 | Y | Number | 6 |  |
| `ex_upcode` | 거래소별업종코드 | Y | String | 4 |  |

### NBM · (NXT)업종별투자자별매매현황  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | Y | String | 4 | N + 업종코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tjjcode` | 투자자코드 | Y | String | 4 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `tjjtime` | 수신시간 | Y | String | 8 |  |
| `msvolume` | 매수거래량 | Y | Number | 8 |  |
| `mdvolume` | 매도거래량 | Y | Number | 8 |  |
| `msvol` | 거래량순매수 | Y | Number | 8 |  |
| `p_msvol` | 거래량순매수직전대비 | Y | Number | 8 |  |
| `msvalue` | 매수거래대금 | Y | Number | 6 |  |
| `매도거래대금` | 매도거래대금 | Y | Number | 6 |  |
| `msval` | 거래대금순매수 | Y | Number | 6 |  |
| `p_msval` | 거래대금순매수직전대비 | Y | Number | 6 |  |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `ex_upcode` | 거래소별업종코드 | Y | String | 4 |  |

### US3 · (통합)체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | Y | String | 10 | 단축코드 7자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `chetime` | 체결시간 | Y | String | 6 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `drate` | 등락율 | Y | Number | 6.2 |  |
| `price` | 현재가 | Y | Number | 8 |  |
| `opentime` | 시가시간 | Y | Number | 6 |  |
| `open` | 시가 | Y | Number | 8 |  |
| `hightime` | 고가시간 | Y | String | 6 |  |
| `high` | 고가 | Y | Number | 8 |  |
| `lowtime` | 저가시간 | Y | String | 6 |  |
| `low` | 저가 | Y | Number | 8 |  |
| `cgubun` | 체결구분 | Y | String | 1 | + : 매수 / - : 매도 |
| `cvolume` | 체결량 | Y | Number | 8 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `value` | 누적거래대금 | Y | Number | 12 |  |
| `mdvolume` | 매도누적체결량 | Y | Number | 12 |  |
| `mdchecnt` | 매도누적체결건수 | Y | Number | 8 |  |
| `msvolume` | 매수누적체결량 | Y | Number | 12 |  |
| `mschecnt` | 매수누적체결건수 | Y | Number | 8 |  |
| `cpower` | 체결강도 | Y | Number | 9.2 |  |
| `w_avrg` | 가중평균가 | Y | Number | 8 |  |
| `offerho` | 매도호가 | Y | Number | 8 |  |
| `bidho` | 매수호가 | Y | Number | 8 |  |
| `status` | 장정보 | Y | String | 2 |  |
| `jnilvolume` | 전일동시간대거래량 | Y | Number | 12 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `exchname` | 거래소명 | Y | String | 3 | KRX, NXT |
| `ex_shcode` | 거래소별단축코드 | Y | Number | 10 |  |

### UH1 · (통합)호가잔량  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 10 | 단축코드 7자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hotime` | 호가시간 | Y | String | 6 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `offerho1` | 매도호가1 | Y | Number | 7 |  |
| `bidho1` | 매수호가1 | Y | Number | 7 |  |
| `krx_offerrem1` | KRX매도호가잔량1 | Y | Number | 9 |  |
| `nxt_offerrem1` | NXT매도호가잔량1 | Y | Number | 9 |  |
| `unt_offerrem1` | 통합매도호가잔량1 | Y | Number | 9 |  |
| `krx_bidrem1` | KRX매수호가잔량1 | Y | Number | 9 |  |
| `nxt_bidrem1` | NXT매수호가잔량1 | Y | Number | 9 |  |
| `unt_bidrem1` | 통합매수호가잔량1 | Y | Number | 9 |  |
| `offerho2` | 매도호가2 | Y | Number | 7 |  |
| `bidho2` | 매수호가2 | Y | Number | 7 |  |
| `krx_offerrem2` | KRX매도호가잔량2 | Y | Number | 9 |  |
| `nxt_offerrem2` | NXT매도호가잔량2 | Y | Number | 9 |  |
| `unt_offerrem2` | 통합매도호가잔량2 | Y | Number | 9 |  |
| `krx_bidrem2` | KRX매수호가잔량2 | Y | Number | 9 |  |
| `nxt_bidrem2` | NXT매수호가잔량2 | Y | Number | 9 |  |
| `unt_bidrem2` | 통합매수호가잔량2 | Y | Number | 9 |  |
| `offerho3` | 매도호가3 | Y | Number | 7 |  |
| `bidho3` | 매수호가3 | Y | Number | 7 |  |
| `krx_offerrem3` | KRX매도호가잔량3 | Y | Number | 9 |  |
| `nxt_offerrem3` | NXT매도호가잔량3 | Y | Number | 9 |  |
| `unt_offerrem3` | 통합매도호가잔량3 | Y | Number | 9 |  |
| `krx_bidrem3` | KRX매수호가잔량3 | Y | Number | 9 |  |
| `nxt_bidrem3` | NXT매수호가잔량3 | Y | Number | 9 |  |
| `unt_bidrem3` | 통합매수호가잔량3 | Y | Number | 9 |  |
| `offerho4` | 매도호가4 | Y | Number | 7 |  |
| `bidho4` | 매수호가4 | Y | Number | 7 |  |
| `krx_offerrem4` | KRX매도호가잔량4 | Y | Number | 9 |  |
| `nxt_offerrem4` | NXT매도호가잔량4 | Y | Number | 9 |  |
| `unt_offerrem4` | 통합매도호가잔량4 | Y | Number | 9 |  |
| `krx_bidrem4` | KRX매수호가잔량4 | Y | Number | 9 |  |
| `nxt_bidrem4` | NXT매수호가잔량4 | Y | Number | 9 |  |
| `unt_bidrem4` | 통합매수호가잔량4 | Y | Number | 9 |  |
| `offerho5` | 매도호가5 | Y | Number | 7 |  |
| `bidho5` | 매수호가5 | Y | Number | 7 |  |
| `krx_offerrem5` | KRX매도호가잔량5 | Y | Number | 9 |  |
| `nxt_offerrem5` | NXT매도호가잔량5 | Y | Number | 9 |  |
| `unt_offerrem5` | 통합매도호가잔량5 | Y | Number | 9 |  |
| `krx_bidrem5` | KRX매수호가잔량5 | Y | Number | 9 |  |
| `nxt_bidrem5` | NXT매수호가잔량5 | Y | Number | 9 |  |
| `unt_bidrem5` | 통합매수호가잔량5 | Y | Number | 9 |  |
| `offerho6` | 매도호가6 | Y | Number | 7 |  |
| `bidho6` | 매수호가6 | Y | Number | 7 |  |
| `krx_offerrem6` | KRX매도호가잔량6 | Y | Number | 9 |  |
| `nxt_offerrem6` | NXT매도호가잔량6 | Y | Number | 9 |  |
| `unt_offerrem6` | 통합매도호가잔량6 | Y | Number | 9 |  |
| `krx_bidrem6` | KRX매수호가잔량6 | Y | Number | 9 |  |
| `nxt_bidrem6` | NXT매수호가잔량6 | Y | Number | 9 |  |
| `unt_bidrem6` | 통합매수호가잔량6 | Y | Number | 9 |  |
| `offerho7` | 매도호가7 | Y | Number | 7 |  |
| `bidho7` | 매수호가7 | Y | Number | 7 |  |
| `krx_offerrem7` | KRX매도호가잔량7 | Y | Number | 9 |  |
| `nxt_offerrem7` | NXT매도호가잔량7 | Y | Number | 9 |  |
| `unt_offerrem7` | 통합매도호가잔량7 | Y | Number | 9 |  |
| `krx_bidrem7` | KRX매수호가잔량7 | Y | Number | 9 |  |
| `nxt_bidrem7` | NXT매수호가잔량7 | Y | Number | 9 |  |
| `unt_bidrem7` | 통합매수호가잔량7 | Y | Number | 9 |  |
| `offerho8` | 매도호가8 | Y | Number | 7 |  |
| `bidho8` | 매수호가8 | Y | Number | 7 |  |
| `krx_offerrem8` | KRX매도호가잔량8 | Y | Number | 9 |  |
| `nxt_offerrem8` | NXT매도호가잔량8 | Y | Number | 9 |  |
| `unt_offerrem8` | 통합매도호가잔량8 | Y | Number | 9 |  |
| `krx_bidrem8` | KRX매수호가잔량8 | Y | Number | 9 |  |
| `nxt_bidrem8` | NXT매수호가잔량8 | Y | Number | 9 |  |
| `unt_bidrem8` | 통합매수호가잔량8 | Y | Number | 9 |  |
| `offerho9` | 매도호가9 | Y | Number | 7 |  |
| `bidho9` | 매수호가9 | Y | Number | 7 |  |
| `krx_offerrem9` | KRX매도호가잔량9 | Y | Number | 9 |  |
| `nxt_offerrem9` | NXT매도호가잔량9 | Y | Number | 9 |  |
| `unt_offerrem9` | 통합매도호가잔량9 | Y | Number | 9 |  |
| `krx_bidrem9` | KRX매수호가잔량9 | Y | Number | 9 |  |
| `nxt_bidrem9` | NXT매수호가잔량9 | Y | Number | 9 |  |
| `unt_bidrem9` | 통합매수호가잔량9 | Y | Number | 9 |  |
| `offerho10` | 매도호가10 | Y | Number | 7 |  |
| `bidho10` | 매수호가10 | Y | Number | 7 |  |
| `krx_offerrem10` | KRX매도호가잔량10 | Y | Number | 9 |  |
| `nxt_offerrem10` | NXT매도호가잔량10 | Y | Number | 9 |  |
| `unt_offerrem10` | 통합매도호가잔량10 | Y | Number | 9 |  |
| `krx_bidrem10` | KRX매수호가잔량10 | Y | Number | 9 |  |
| `nxt_bidrem10` | NXT매수호가잔량10 | Y | Number | 9 |  |
| `unt_bidrem10` | 통합매수호가잔량10 | Y | Number | 9 |  |
| `krx_totofferrem` | KRX총매도호가잔량 | Y | Number | 9 |  |
| `nxt_totofferrem` | NXT총매도호가잔량 | Y | Number | 9 |  |
| `unt_totofferrem` | 통합총매도호가잔량 | Y | Number | 9 |  |
| `krx_totbidrem` | KRX총매수호가잔량 | Y | Number | 9 |  |
| `nxt_totbidrem` | NXT총매수호가잔량 | Y | Number | 9 |  |
| `unt_totbidrem` | 통합총매수호가잔량 | Y | Number | 9 |  |
| `krx_donsigubun` | KRX동시호가구분 | Y | String | 1 |  |
| `nxt_donsigubun` | NXT동시호가구분 | Y | String | 1 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `alloc_gubun` | 배분적용구분 | Y | String | 1 |  |
| `volume` | 누적거래량 | Y | Number | 12 |  |
| `krx_midprice` | KRX중간가격 | Y | Number | 8 |  |
| `krx_offermidsumrem` | KRX매도중간가잔량합계수량 | Y | Number | 9 |  |
| `krx_bidmidsumrem` | KRX매수중간가잔량합계수량 | Y | Number | 9 |  |
| `nxt_midprice` | NXT중간가격 | Y | Number | 8 |  |
| `nxt_offermidsumrem` | NXT매도중간가잔량합계수량 | Y | Number | 9 |  |
| `nxt_bidmidsumrem` | NXT매수중간가잔량합계수량 | Y | Number | 9 |  |
| `krx_midsumrem` | KRX중간가잔량합계수량 | Y | Number | 9 |  |
| `krx_midsumremgubun` | KRX중간가잔량구분(''없음'1'매도'2'매수) | Y | Number | 1 |  |
| `nxt_midsumrem` | NXT중간가잔량합계수량 | Y | Number | 9 |  |
| `nxt_midsumremgubun` | NXT중간가잔량구분(''없음'1'매도'2'매수) | Y | String | 1 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### US2 · (통합)우선호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_key` | 단축코드 | N | String | 10 | 단축코드 7자리 + 공백 3자리 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `offerho` | 매도호가 | Y | Number | 8 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `bidho` | 매수호가 | Y | Number | 8 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### UYS · (통합)예상체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | Y | String | 10 | 단축코드 7자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `hotime` | 호가시간 | Y | String | 6 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `yeprice` | 예상체결가격 | Y | Number | 8 |  |
| `yevolume` | 예상체결수량 | Y | Number | 12 |  |
| `jnilysign` | 예상체결가전일종가대비구분 | Y | String | 1 |  |
| `jnilchange` | 예상체결가전일종가대비 | Y | Number | 8 |  |
| `jnilydrate` | 예상체결가전일종가등락율 | Y | Number | 6.2 |  |
| `yofferho0` | 예상매도호가 | Y | Number | 8 |  |
| `ybidho0` | 예상매수호가 | Y | Number | 8 |  |
| `yofferrem0` | 예상매도호가수량 | Y | Number | 12 |  |
| `ybidrem0` | 예상매수호가수량 | Y | Number | 12 |  |
| `shcode` | 단축코드 | Y | Number | 9 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### UPH · (통합)프로그램매매종목별  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 10 | 단축코드 7자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `time` | 수신시간 | Y | String | 6 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `price` | 현재가 | Y | Number | 8 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `change` | 전일대비 | Y | Number | 8 |  |
| `volume` | 누적거래량 | Y | Number | 10 |  |
| `drate` | 등락율 | Y | Number | 6.2 |  |
| `cdhrem` | 차익매도호가잔량 | Y | Number | 12 |  |
| `cshrem` | 차익매수호가잔량 | Y | Number | 12 |  |
| `bdhrem` | 비차익매도호가잔량 | Y | Number | 12 |  |
| `bshrem` | 비차익매수호가잔량 | Y | Number | 12 |  |
| `cdhvolume` | 차익매도호가수량 | Y | Number | 12 |  |
| `cshvolume` | 차익매수호가수량 | Y | Number | 12 |  |
| `bdhvolume` | 비차익매도호가수량 | Y | Number | 12 |  |
| `bshvolume` | 비차익매수호가수량 | Y | Number | 12 |  |
| `dwcvolume` | 전체매도위탁체결수량 | Y | Number | 12 |  |
| `swcvolume` | 전체매수위탁체결수량 | Y | Number | 12 |  |
| `djcvolume` | 전체매도자기체결수량 | Y | Number | 12 |  |
| `sjcvolume` | 전체매수자기체결수량 | Y | Number | 12 |  |
| `tdvolume` | 전체매도체결수량 | Y | Number | 12 |  |
| `tsvolume` | 전체매수체결수량 | Y | Number | 12 |  |
| `tvol` | 전체순매수수량 | Y | Number | 12 |  |
| `dwcvalue` | 전체매도위탁체결금액 | Y | Number | 15 |  |
| `swcvalue` | 전체매수위탁체결금액 | Y | Number | 15 |  |
| `djcvalue` | 전체매도자기체결금액 | Y | Number | 15 |  |
| `sjcvalue` | 전체매수자기체결금액 | Y | Number | 15 |  |
| `tdvalue` | 전체매도체결금액 | Y | Number | 15 |  |
| `tsvalue` | 전체매수체결금액 | Y | Number | 15 |  |
| `tval` | 전체순매수금액 | Y | Number | 15 |  |
| `pdgvolume` | 매도사전공시수량 | Y | Number | 12 |  |
| `psgvolume` | 매수사전공시수량 | Y | Number | 12 |  |
| `shcode` | 종목코드 | Y | String | 9 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### UK1 · (통합)거래원  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | Y | String | 10 | 단축코드 7자리 + 공백 3자리 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `offerno1` | 매도증권사코드1 | Y | String | 3 |  |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `bidno1` | 매수증권사코드1 | Y | String | 3 |  |
| `offertrad1` | 매도회원사명1 | Y | String | 6 |  |
| `bidtrad1` | 매수회원사명1 | Y | String | 6 |  |
| `tradmdvol1` | 매도거래량1 | Y | Number | 10 |  |
| `tradmsvol1` | 매수거래량1 | Y | Number | 10 |  |
| `tradmdrate1` | 매도거래량비중1 | Y | Number | 6.2 |  |
| `tradmsrate1` | 매수거래량비중1 | Y | Number | 6.2 |  |
| `tradmdcha1` | 매도거래량직전대비1 | Y | Number | 10 |  |
| `tradmscha1` | 매수거래량직전대비1 | Y | Number | 10 |  |
| `offerno2` | 매도증권사코드2 | Y | String | 3 |  |
| `bidno2` | 매수증권사코드2 | Y | String | 3 |  |
| `offertrad2` | 매도회원사명2 | Y | String | 6 |  |
| `bidtrad2` | 매수회원사명2 | Y | String | 6 |  |
| `tradmdvol2` | 매도거래량2 | Y | Number | 10 |  |
| `tradmsvol2` | 매수거래량2 | Y | Number | 10 |  |
| `tradmdrate2` | 매도거래량비중2 | Y | Number | 6.2 |  |
| `tradmsrate2` | 매수거래량비중2 | Y | Number | 6.2 |  |
| `tradmdcha2` | 매도거래량직전대비2 | Y | Number | 10 |  |
| `tradmscha2` | 매수거래량직전대비2 | Y | Number | 10 |  |
| `offerno3` | 매도증권사코드3 | Y | String | 3 |  |
| `bidno3` | 매수증권사코드3 | Y | String | 3 |  |
| `offertrad3` | 매도회원사명3 | Y | String | 6 |  |
| `bidtrad3` | 매수회원사명3 | Y | String | 6 |  |
| `tradmdvol3` | 매도거래량3 | Y | Number | 10 |  |
| `tradmsvol3` | 매수거래량3 | Y | Number | 10 |  |
| `tradmdrate3` | 매도거래량비중3 | Y | Number | 6.2 |  |
| `tradmsrate3` | 매수거래량비중3 | Y | Number | 6.2 |  |
| `tradmdcha3` | 매도거래량직전대비3 | Y | Number | 10 |  |
| `tradmscha3` | 매수거래량직전대비3 | Y | Number | 10 |  |
| `offerno4` | 매도증권사코드4 | Y | String | 3 |  |
| `bidno4` | 매수증권사코드4 | Y | String | 3 |  |
| `offertrad4` | 매도회원사명4 | Y | String | 6 |  |
| `bidtrad4` | 매수회원사명4 | Y | String | 6 |  |
| `tradmdvol4` | 매도거래량4 | Y | Number | 10 |  |
| `tradmsvol4` | 매수거래량4 | Y | Number | 10 |  |
| `tradmdrate4` | 매도거래량비중4 | Y | Number | 6.2 |  |
| `tradmsrate4` | 매수거래량비중4 | Y | Number | 6.2 |  |
| `tradmdcha4` | 매도거래량직전대비4 | Y | Number | 10 |  |
| `tradmscha4` | 매수거래량직전대비4 | Y | Number | 10 |  |
| `offerno5` | 매도증권사코드5 | Y | String | 3 |  |
| `bidno5` | 매수증권사코드5 | Y | String | 3 |  |
| `offertrad5` | 매도회원사명5 | Y | String | 6 |  |
| `bidtrad5` | 매수회원사명5 | Y | String | 6 |  |
| `tradmdvol5` | 매도거래량5 | Y | Number | 10 |  |
| `tradmsvol5` | 매수거래량5 | Y | Number | 10 |  |
| `tradmdrate5` | 매도거래량비중5 | Y | Number | 6.2 |  |
| `tradmsrate5` | 매수거래량비중5 | Y | Number | 6.2 |  |
| `tradmdcha5` | 매도거래량직전대비5 | Y | Number | 10 |  |
| `tradmscha5` | 매수거래량직전대비5 | Y | Number | 10 |  |
| `ftradmdvol` | 외국계증권사매도합계 | Y | String | 10 |  |
| `ftradmsvol` | 외국계증권사매수합계 | Y | String | 10 |  |
| `ftradmdrate` | 외국계증권사매도거래량비중 | Y | Number | 6.2 |  |
| `ftradmsrate` | 외국계증권사매수거래량비중 | Y | Number | 6.2 |  |
| `ftradmdcha` | 외국계증권사매도거래량직전대비 | Y | String | 10 |  |
| `ftradmscha` | 외국계증권사매수거래량직전대비 | Y | String | 10 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `tradmdval1` | 매도거래대금1 | Y | Number | 15 |  |
| `tradmsval1` | 매수거래대금1 | Y | Number | 15 |  |
| `tradmdavg1` | 매도평균단가1 | Y | Number | 7 |  |
| `tradmsavg1` | 매수평균단가1 | Y | Number | 7 |  |
| `tradmdval2` | 매도거래대금2 | Y | Number | 15 |  |
| `tradmsval2` | 매수거래대금2 | Y | Number | 15 |  |
| `tradmdavg2` | 매도평균단가2 | Y | Number | 7 |  |
| `tradmsavg2` | 매수평균단가2 | Y | Number | 7 |  |
| `tradmdval3` | 매도거래대금3 | Y | Number | 15 |  |
| `tradmsval3` | 매수거래대금3 | Y | Number | 15 |  |
| `tradmdavg3` | 매도평균단가3 | Y | Number | 7 |  |
| `tradmsavg3` | 매수평균단가3 | Y | Number | 7 |  |
| `tradmdval4` | 매도거래대금4 | Y | Number | 15 |  |
| `tradmsval4` | 매수거래대금4 | Y | Number | 15 |  |
| `tradmdavg4` | 매도평균단가4 | Y | Number | 7 |  |
| `tradmsavg4` | 매수평균단가4 | Y | Number | 7 |  |
| `tradmdval5` | 매도거래대금5 | Y | Number | 15 |  |
| `tradmsval5` | 매수거래대금5 | Y | Number | 15 |  |
| `tradmdavg5` | 매도평균단가5 | Y | Number | 7 |  |
| `tradmsavg5` | 매수평균단가5 | Y | Number | 7 |  |
| `ftradmdval` | 외국계증권사매도거래대금 | Y | Number | 15 |  |
| `ftradmsval` | 외국계증권사매수거래대금 | Y | Number | 15 |  |
| `ftradmdavg` | 외국계증권사매도평균단가 | Y | Number | 7 |  |
| `ftradmsavg` | 외국계증권사매수평균단가 | Y | Number | 7 |  |
| `time` | 수신시간 | Y | String | 6 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### UBT · (통합)시간대별투자자매매추이  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 4 | U + 업종코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tjjtime` | 수신시간 | Y | String | 8 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tjjcode1` | 투자자코드1(개인) | Y | String | 4 |  |
| `msvolume1` | 매수거래량1 | Y | Number | 8 |  |
| `mdvolume1` | 매도거래량1 | Y | Number | 8 |  |
| `msvol1` | 거래량순매수1 | Y | Number | 8 |  |
| `msvalue1` | 매수거래대금1 | Y | Number | 6 |  |
| `mdvalue1` | 매도거래대금1 | Y | Number | 6 |  |
| `msval1` | 거래대금순매수1 | Y | Number | 6 |  |
| `tjjcode2` | 투자자코드2(외국인) | Y | String | 4 |  |
| `msvolume2` | 매수거래량2 | Y | Number | 8 |  |
| `mdvolume2` | 매도거래량2 | Y | Number | 8 |  |
| `msvol2` | 거래량순매수2 | Y | Number | 8 |  |
| `msvalue2` | 매수거래대금2 | Y | Number | 6 |  |
| `mdvalue2` | 매도거래대금2 | Y | Number | 6 |  |
| `msval2` | 거래대금순매수2 | Y | Number | 6 |  |
| `tjjcode3` | 투자자코드3(기관계) | Y | String | 4 |  |
| `msvolume3` | 매수거래량3 | Y | Number | 8 |  |
| `mdvolume3` | 매도거래량3 | Y | Number | 8 |  |
| `msvol3` | 거래량순매수3 | Y | Number | 8 |  |
| `msvalue3` | 매수거래대금3 | Y | Number | 6 |  |
| `mdvalue3` | 매도거래대금3 | Y | Number | 6 |  |
| `msval3` | 거래대금순매수3 | Y | Number |  |  |
| `tjjcode4` | 투자자코드4(증권) | Y | String | 4 |  |
| `msvolume4` | 매수거래량4 | Y | Number | 8 |  |
| `mdvolume4` | 매도거래량4 | Y | Number | 8 |  |
| `msvol4` | 거래량순매수4 | Y | Number | 8 |  |
| `msvalue4` | 매수거래대금4 | Y | Number | 6 |  |
| `mdvalue4` | 매도거래대금4 | Y | Number | 6 |  |
| `msval4` | 거래대금순매수4 | Y | Number | 6 |  |
| `tjjcode5` | 투자자코드5(투신) | Y | String | 4 |  |
| `msvolume5` | 매수거래량5 | Y | Number | 8 |  |
| `mdvolume5` | 매도거래량5 | Y | Number | 8 |  |
| `msvol5` | 거래량순매수5 | Y | Number | 8 |  |
| `msvalue5` | 매수거래대금5 | Y | Number | 6 |  |
| `mdvalue5` | 매도거래대금5 | Y | Number | 6 |  |
| `msval5` | 거래대금순매수5 | Y | Number | 6 |  |
| `tjjcode6` | 투자자코드6(은행) | Y | String | 4 |  |
| `msvolume6` | 매수거래량6 | Y | Number | 8 |  |
| `mdvolume6` | 매도거래량6 | Y | Number | 8 |  |
| `msvol6` | 거래량순매수6 | Y | Number | 8 |  |
| `msvalue6` | 매수거래대금6 | Y | Number | 6 |  |
| `mdvalue6` | 매도거래대금6 | Y | Number | 6 |  |
| `msval6` | 거래대금순매수6 | Y | Number | 6 |  |
| `tjjcode7` | 투자자코드7(보험) | Y | String | 4 |  |
| `msvolume7` | 매수거래량7 | Y | Number | 8 |  |
| `mdvolume7` | 매도거래량7 | Y | Number | 8 |  |
| `msvol7` | 거래량순매수7 | Y | Number | 8 |  |
| `msvalue7` | 매수거래대금7 | Y | Number | 6 |  |
| `mdvalue7` | 매도거래대금7 | Y | Number | 6 |  |
| `msval7` | 거래대금순매수7 | Y | Number | 6 |  |
| `tjjcode8` | 투자자코드8(종금) | Y | String | 4 |  |
| `msvolume8` | 매수거래량8 | Y | Number | 8 |  |
| `mdvolume8` | 매도거래량8 | Y | Number | 8 |  |
| `msvol8` | 거래량순매수8 | Y | Number | 8 |  |
| `msvalue8` | 매수거래대금8 | Y | Number | 6 |  |
| `mdvalue8` | 매도거래대금8 | Y | Number | 6 |  |
| `msval8` | 거래대금순매수8 | Y | Number | 6 |  |
| `tjjcode9` | 투자자코드9(기금) | Y | String | 4 |  |
| `msvolume9` | 매수거래량9 | Y | Number | 8 |  |
| `mdvolume9` | 매도거래량9 | Y | Number | 8 |  |
| `msvol9` | 거래량순매수9 | Y | Number | 8 |  |
| `msvalue9` | 매수거래대금9 | Y | Number | 6 |  |
| `mdvalue9` | 매도거래대금9 | Y | Number | 6 |  |
| `msval9` | 거래대금순매수9 | Y | Number | 6 |  |
| `tjjcode10` | 투자자코드10(선물업자) | Y | String | 4 |  |
| `msvolume10` | 매수거래량10 | Y | Number | 8 |  |
| `mdvolume10` | 매도거래량10 | Y | Number | 8 |  |
| `msvol10` | 거래량순매수10 | Y | Number | 8 |  |
| `msvalue10` | 매수거래대금10 | Y | Number | 6 |  |
| `mdvalue10` | 매도거래대금10 | Y | Number | 6 |  |
| `msval10` | 거래대금순매수10 | Y | Number | 6 |  |
| `tjjcode11` | 투자자코드11(기타) | Y | String | 4 |  |
| `msvolume11` | 매수거래량11 | Y | Number | 8 |  |
| `mdvolume11` | 매도거래량11 | Y | Number | 8 |  |
| `msvol11` | 거래량순매수11 | Y | Number | 8 |  |
| `msvalue11` | 매수거래대금11 | Y | Number | 6 |  |
| `mdvalue11` | 매도거래대금11 | Y | Number | 6 |  |
| `msval11` | 거래대금순매수11 | Y | Number | 6 |  |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `tjjcode0` | 투자자코드0(사모펀드) | Y | String | 4 |  |
| `msvolume0` | 매수거래량0 | Y | String | 8 |  |
| `mdvolume0` | 매도거래량0 | Y | Number | 8 |  |
| `msvol0` | 거래량순매수0 | Y | Number | 8 |  |
| `msvalue0` | 매수거래대금0 | Y | Number | 6 |  |
| `mdvalue0` | 매도거래대금0 | Y | Number | 6 |  |
| `msval0` | 거래대금순매수0 | Y | Number | 6 |  |
| `ex_upcode` | 거래소별업종코드 | Y | String | 4 |  |

### UBM · (통합) 업종별투자자별매매현황  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 4 | U + 업종코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tjjcode` | 투자자코드 | Y | String | 4 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tjjtime` | 수신시간 | Y | String | 8 |  |
| `msvolume` | 매수거래량 | Y | Number | 8 |  |
| `mdvolume` | 매도거래량 | Y | Number | 8 |  |
| `msvol` | 거래량순매수 | Y | Number | 8 |  |
| `p_msvol` | 거래량순매수직전대비 | Y | Number | 8 |  |
| `msvalue` | 매수거래대금 | Y | Number | 6 |  |
| `mdvalue` | 매도거래대금 | Y | Number | 6 |  |
| `msval` | 거래대금순매수 | Y | Number | 6 |  |
| `p_msval` | 거래대금순매수직전대비 | Y | Number | 6 |  |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `ex_upcode` | 거래소별업종코드 | Y | String | 4 |  |

### UPM · (통합)프로그램매매전체집계  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | N | String | 2 | 'U' + 구분값 / U0:코스피 / U1:코스닥 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `time` | 수신시간 | Y | String | 6 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `cdhrem` | 차익매도호가잔량 | Y | Number | 6 |  |
| `cshrem` | 차익매수호가잔량 | Y | Number | 6 |  |
| `bdhrem` | 비차익매도호가잔량 | Y | Number | 6 |  |
| `bshrem` | 비차익매수호가잔량 | Y | Number | 6 |  |
| `cdhvolume` | 차익매도호가수량 | Y | Number | 6 |  |
| `cshvolume` | 차익매수호가수량 | Y | Number | 6 |  |
| `bdhvolume` | 비차익매도호가수량 | Y | Number | 6 |  |
| `bshvolume` | 비차익매수호가수량 | Y | Number | 6 |  |
| `cdwvolume` | 차익매도위탁체결수량 | Y | Number | 6 |  |
| `cdjvolume` | 차익매도자기체결수량 | Y | Number | 6 |  |
| `cswvolume` | 차익매수위탁체결수량 | Y | Number | 6 |  |
| `csjvolume` | 차익매수자기체결수량 | Y | Number | 6 |  |
| `cwvol` | 차익위탁순매수수량 | Y | Number | 6 |  |
| `cjvol` | 차익자기순매수수량 | Y | Number | 6 |  |
| `bdwvolume` | 비차익매도위탁체결수량 | Y | Number | 6 |  |
| `bdjvolume` | 비차익매도자기체결수량 | Y | Number | 6 |  |
| `bswvolume` | 비차익매수위탁체결수량 | Y | Number | 6 |  |
| `bsjvolume` | 비차익매수자기체결수량 | Y | Number | 6 |  |
| `bwvol` | 비차익위탁순매수수량 | Y | Number | 6 |  |
| `bjvol` | 비차익자기순매수수량 | Y | Number | 6 |  |
| `dwvolume` | 전체매도위탁체결수량 | Y | Number | 6 |  |
| `swvolume` | 전체매수위탁체결수량 | Y | Number | 6 |  |
| `전체매도자기체결수량` | 전체위탁순매수수량 | Y | Number | 6 |  |
| `sjvolume` | 전체매수자기체결수량 | Y | Number | 6 |  |
| `jvol` | 전체자기순매수수량 | Y | Number | 6 |  |
| `cdwvalue` | 차익매도위탁체결금액 | Y | Number | 8 |  |
| `cdjvalue` | 차익매도자기체결금액 | Y | Number | 8 |  |
| `cswvalue` | 차익매수위탁체결금액 | Y | Number | 8 |  |
| `csjvalue` | 차익매수자기체결금액 | Y | Number | 8 |  |
| `cwval` | 차익위탁순매수금액 | Y | Number | 8 |  |
| `cjval` | 차익자기순매수금액 | Y | Number | 8 |  |
| `bdwvalue` | 비차익매도위탁체결금액 | Y | Number | 8 |  |
| `bdjvalue` | 비차익매도자기체결금액 | Y | Number | 8 |  |
| `bswvalue` | 비차익매수위탁체결금액 | Y | Number | 8 |  |
| `bsjvalue` | 비차익매수자기체결금액 | Y | Number | 8 |  |
| `bwval` | 비차익위탁순매수금액 | Y | Number | 8 |  |
| `bjval` | 비차익자기순매수금액 | Y | Number | 8 |  |
| `dwvalue` | 전체매도위탁체결금액 | Y | Number | 8 |  |
| `swvalue` | 전체매수위탁체결금액 | Y | Number | 8 |  |
| `wval` | 전체위탁순매수금액 | Y | Number | 8 |  |
| `djvalue` | 전체매도자기체결금액 | Y | Number | 8 |  |
| `sjvalue` | 전체매수자기체결금액 | Y | Number | 8 |  |
| `jval` | 전체자기순매수금액 | Y | Number | 8 |  |
| `k200jisu` | KOSPI200지수 | Y | Number | 6.2 |  |
| `k200sign` | KOSPI200전일대비구분 | Y | String | 1 |  |
| `change` | KOSPI200전일대비 | Y | Number | 4.2 |  |
| `k200basis` | KOSPI200베이시스 | Y | Number | 4.2 |  |
| `cdvolume` | 차익매도체결수량합계 | Y | Number | 6 |  |
| `csvolume` | 차익매수체결수량합계 | Y | Number | 6 |  |
| `cvol` | 차익순매수수량합계 | Y | Number | 6 |  |
| `bdvolume` | 비차익매도체결수량합계 | Y | Number | 6 |  |
| `bsvolume` | 비차익매수체결수량합계 | Y | Number | 6 |  |
| `bvol` | 비차익순매수수량합계 | Y | Number | 6 |  |
| `tdvolume` | 전체매도체결수량합계 | Y | Number | 6 |  |
| `tsvolume` | 전체매수체결수량합계 | Y | Number | 6 |  |
| `tvol` | 전체순매수수량합계 | Y | Number | 6 |  |
| `cdvalue` | 차익매도체결금액합계 | Y | Number | 8 |  |
| `csvalue` | 차익매수체결금액합계 | Y | Number | 8 |  |
| `cval` | 차익순매수금액합계 | Y | Number | 8 |  |
| `bdvalue` | 비차익매도체결금액합계 | Y | Number | 8 |  |
| `bsvalue` | 비차익매수체결금액합계 | Y | Number | 8 |  |
| `bval` | 비차익순매수금액합계 | Y | Number | 8 |  |
| `tdvalue` | 전체매도체결금액합계 | Y | Number | 8 |  |
| `tsvalue` | 전체매수체결금액합계 | Y | Number | 8 |  |
| `tval` | 전체순매수금액합계 | Y | Number | 8 |  |
| `p_cdvolcha` | 차익매도체결수량직전대비 | Y | Number | 6 |  |
| `p_csvolcha` | 차익매수체결수량직전대비 | Y | Number | 6 |  |
| `p_cvolcha` | 차익순매수수량직전대비 | Y | Number | 6 |  |
| `p_bdvolcha` | 비차익매도체결수량직전대비 | Y | Number | 6 |  |
| `p_bsvolcha` | 비차익매수체결수량직전대비 | Y | Number | 6 |  |
| `p_bvolcha` | 비차익순매수수량직전대비 | Y | Number | 6 |  |
| `p_tdvolcha` | 전체매도체결수량직전대비 | Y | Number | 6 |  |
| `p_tsvolcha` | 전체매수체결수량직전대비 | Y | Number | 6 |  |
| `p_tvolcha` | 전체순매수수량직전대비 | Y | Number | 6 |  |
| `p_cdvalcha` | 차익매도체결금액직전대비 | Y | Number | 8 |  |
| `p_csvalcha` | 차익매수체결금액직전대비 | Y | Number | 8 |  |
| `p_cvalcha` | 차익순매수금액직전대비 | Y | Number | 8 |  |
| `p_bdvalcha` | 비차익매도체결금액직전대비 | Y | Number | 8 |  |
| `p_bsvalcha` | 비차익매수체결금액직전대비 | Y | Number | 8 |  |
| `p_bvalcha` | 비차익순매수금액직전대비 | Y | Number | 8 |  |
| `p_tdvalcha` | 전체매도체결금액직전대비 | Y | Number | 8 |  |
| `p_tsvalcha` | 전체매수체결금액직전대비 | Y | Number | 8 |  |
| `p_tvalcha` | 전체순매수금액직전대비 | Y | Number | 8 |  |
| `gubun` | 구분값 | Y | String | 1 |  |
| `ex_gubun` | 거래소별구분값 | Y | String | 2 |  |

### UVI · (통합)VI발동해제  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 단축코드 | Y | String | 10 | 'U' + 단축코드 6자리 + 공백 3자리 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `krx_vi_gubun` | KRXVI구분 (0:해제1:정적발동2:동적발동3:정적&동적) | Y | String | 1 | 0:해제1:정적발동2:동적발동3:정적&동적 |
| `tr_cd` | 거래CD | Y | String | 3 | LS증권 거래코드 |
| `krx_svi_recprice` | KRX정적VI발동기준가격 | Y | Number | 8 |  |
| `krx_dvi_recprice` | KRX동적VI발동기준가격 | Y | Number | 8 |  |
| `krx_vi_trgprice` | KRXVI발동가격 | Y | Number | 8 |  |
| `krx_time` | KRX시간 | Y | String | 6 |  |
| `nxt_vi_gubun` | NXTVI구분(0:해제1:정적발동2:동적발동3:정적&동적) | Y | String |  | 0:해제1:정적발동2:동적발동3:정적&동적 |
| `nxt_svi_recprice` | NXT정적VI발동기준가격 | Y | Number | 8 |  |
| `nxt_dvi_recprice` | NXT동적VI발동기준가격 | Y | Number | 8 |  |
| `nxt_vi_trgprice` | NXTVI발동가격 | Y | Number | 8 |  |
| `nxt_time` | NXT시간 | Y | String | 6 |  |
| `shcode` | 단축코드 | Y | String | 9 |  |
| `ref_shcode` | 참조코드(미사용) | Y | String | 6 |  |
| `exchname` | 거래소명 | Y | String | 3 |  |
| `ex_shcode` | 거래소별단축코드 | Y | String | 10 |  |

### AFR · API사용자조건검색실시간  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_key` | 사용자구분키 | N | String | 11 | t1860 TR의 t1860OutBlock. sAlertNum (실시간키) |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `gsCode` | 종목코드 | Y | String | 9 |  |
| `gshname` | 종목명 | Y | String | 40 |  |
| `gsPrice` | 현재가 | Y | String | 8 |  |
| `gsSign` | 전일대비구분 | Y | String | 1 |  |
| `gsChange` | 전일대비 | Y | String | 8 |  |
| `gsChgRate` | 등락율 | Y | String | 6 |  |
| `gsVolume` | 거래량 | Y | String | 9 |  |
| `gsJobFlag` | 종목상태 | Y | String | 1 | N:진입 R:재진입 O:이탈 |


## [해외선물] 실시간 시세 — `/websocket/overseas-futureoption` (7 TR)

### OVC · 해외선물 체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `symbol` | 종목코드 | Y | String | 8 |  |
| `ovsdate` | 체결일자(현지) | Y | String | 8 |  |
| `kordate` | 체결일자(한국) | Y | String | 8 |  |
| `trdtm` | 체결시간(현지) | Y | String | 6 |  |
| `kortm` | 체결시간(한국) | Y | String | 6 |  |
| `curpr` | 체결가격 | Y | String | 15.9 |  |
| `ydiffpr` | 전일대비 | Y | String | 15.9 |  |
| `ydiffSign` | 전일대비기호 | Y | String | 1 |  |
| `open` | 시가 | Y | String | 15.9 |  |
| `high` | 고가 | Y | String | 15.9 |  |
| `low` | 저가 | Y | String | 15.9 |  |
| `chgrate` | 등락율 | Y | String | 6.2 |  |
| `trdq` | 건별체결수량 | Y | String | 10 |  |
| `totq` | 누적체결수량 | Y | String | 15 |  |
| `cgubun` | 체결구분 | Y | String | 1 |  |
| `mdvolume` | 매도누적체결수량 | Y | String | 15 |  |
| `msvolume` | 매수누적체결수량 | Y | String | 15 |  |
| `ovsmkend` | 장마감일 | Y | String | 8 |  |

### OVH · 해외선물 호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `symbol` | 종목코드 | Y | String | 8 |  |
| `hotime` | 호가시간 | Y | String | 6 |  |
| `offerho1` | 매도호가 1 | Y | String | 15.9 |  |
| `bidho1` | 매수호가 1 | Y | String | 15.9 |  |
| `offerrem1` | 매도호가 잔량 1 | Y | String | 10 |  |
| `bidrem1` | 매수호가 잔량 1 | Y | String | 10 |  |
| `offerno1` | 매도호가 건수 1 | Y | String | 10 |  |
| `bidno1` | 매수호가 건수 1 | Y | String | 10 |  |
| `offerho2` | 매도호가 2 | Y | String | 15.9 |  |
| `bidho2` | 매수호가 2 | Y | String | 15.9 |  |
| `offerrem2` | 매도호가 잔량 2 | Y | String | 10 |  |
| `bidrem2` | 매수호가 잔량 2 | Y | String | 10 |  |
| `offerno2` | 매도호가 건수 2 | Y | String | 10 |  |
| `bidno2` | 매수호가 건수 2 | Y | String | 10 |  |
| `offerho3` | 매도호가 3 | Y | String | 15.9 |  |
| `bidho3` | 매수호가 3 | Y | String | 15.9 |  |
| `offerrem3` | 매도호가 잔량 3 | Y | String | 10 |  |
| `bidrem3` | 매수호가 잔량 3 | Y | String | 10 |  |
| `offerno3` | 매도호가 건수 3 | Y | String | 10 |  |
| `bidno3` | 매수호가 건수 3 | Y | String | 10 |  |
| `offerho4` | 매도호가 4 | Y | String | 15.9 |  |
| `bidho4` | 매수호가 4 | Y | String | 15.9 |  |
| `offerrem4` | 매도호가 잔량 4 | Y | String | 10 |  |
| `bidrem4` | 매수호가 잔량 4 | Y | String | 10 |  |
| `offerno4` | 매도호가 건수 4 | Y | String | 10 |  |
| `bidno4` | 매수호가 건수 4 | Y | String | 10 |  |
| `offerho5` | 매도호가 5 | Y | String | 15.9 |  |
| `bidho5` | 매수호가 5 | Y | String | 15.9 |  |
| `offerrem5` | 매도호가 잔량 5 | Y | String | 10 |  |
| `bidrem5` | 매수호가 잔량 5 | Y | String | 10 |  |
| `offerno5` | 매도호가 건수 5 | Y | String | 10 |  |
| `bidno5` | 매수호가 건수 5 | Y | String | 10 |  |
| `totoffercnt` | 매도호가총건수 | Y | String | 10 |  |
| `totbidcnt` | 매수호가총건수 | Y | String | 10 |  |
| `totofferrem` | 매도호가총수량 | Y | String | 10 |  |
| `totbidrem` | 매수호가총수량 | Y | String | 10 |  |

### WOC · 해외옵션 체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `ovsdate` | 체결일자(현지) | Y | String | 8 |  |
| `kordate` | 체결일자(한국) | Y | String | 8 |  |
| `trdtm` | 체결시간(현지) | Y | String | 6 |  |
| `kortm` | 체결시간(한국) | Y | String | 6 |  |
| `curpr` | 체결가격 | Y | String | 15.9 |  |
| `ydiffpr` | 전일대비 | Y | String | 15.9 |  |
| `ydiffSign` | 전일대비기호 | Y | String | 1 |  |
| `open` | 시가 | Y | String | 15.9 |  |
| `high` | 고가 | Y | String | 15.9 |  |
| `low` | 저가 | Y | String | 15.9 |  |
| `chgrate` | 등락율 | Y | String | 6.2 |  |
| `trdq` | 건별체결수량 | Y | String | 10 |  |
| `totq` | 누적체결수량 | Y | String | 15 |  |
| `cgubun` | 체결구분 | Y | String | 1 |  |
| `mdvolume` | 매도누적체결수량 | Y | String | 15 |  |
| `msvolume` | 매수누적체결수량 | Y | String | 15 |  |
| `ovsmkend` | 장마감일 | Y | String | 8 |  |

### WOH · 해외옵션 호가  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `hotime` | 호가시간 | Y | String | 6 |  |
| `offerho1` | 매도호가 1 | Y | String | 15.9 |  |
| `bidho1` | 매수호가 1 | Y | String | 15.9 |  |
| `offerrem1` | 매도호가 잔량 1 | Y | String | 10 |  |
| `bidrem1` | 매수호가 잔량 1 | Y | String | 10 |  |
| `offerno1` | 매도호가 건수 1 | Y | String | 10 |  |
| `bidno1` | 매수호가 건수 1 | Y | String | 10 |  |
| `offerho2` | 매도호가 2 | Y | String | 15.9 |  |
| `bidho2` | 매수호가 2 | Y | String | 15.9 |  |
| `offerrem2` | 매도호가 잔량 2 | Y | String | 10 |  |
| `bidrem2` | 매수호가 잔량 2 | Y | String | 10 |  |
| `offerno2` | 매도호가 건수 2 | Y | String | 10 |  |
| `bidno2` | 매수호가 건수 2 | Y | String | 10 |  |
| `offerho3` | 매도호가 3 | Y | String | 15.9 |  |
| `bidho3` | 매수호가 3 | Y | String | 15.9 |  |
| `offerrem3` | 매도호가 잔량 3 | Y | String | 10 |  |
| `bidrem3` | 매수호가 잔량 3 | Y | String | 10 |  |
| `offerno3` | 매도호가 건수 3 | Y | String | 10 |  |
| `bidno3` | 매수호가 건수 3 | Y | String | 10 |  |
| `offerho4` | 매도호가 4 | Y | String | 15.9 |  |
| `bidho4` | 매수호가 4 | Y | String | 15.9 |  |
| `offerrem4` | 매도호가 잔량 4 | Y | String | 10 |  |
| `bidrem4` | 매수호가 잔량 4 | Y | String | 10 |  |
| `offerno4` | 매도호가 건수 4 | Y | String | 10 |  |
| `bidno4` | 매수호가 건수 4 | Y | String | 10 |  |
| `offerho5` | 매도호가 5 | Y | String | 15.9 |  |
| `bidho5` | 매수호가 5 | Y | String | 15.9 |  |
| `offerrem5` | 매도호가 잔량 5 | Y | String | 10 |  |
| `bidrem5` | 매수호가 잔량 5 | Y | String | 10 |  |
| `offerno5` | 매도호가 건수 5 | Y | String | 10 |  |
| `bidno5` | 매수호가 건수 5 | Y | String | 10 |  |
| `totoffercnt` | 매도호가총건수 | Y | String | 10 |  |
| `totbidcnt` | 매수호가총건수 | Y | String | 10 |  |
| `totofferrem` | 매도호가총수량 | Y | String | 10 |  |
| `totbidrem` | 매수호가총수량 | Y | String | 10 |  |

### TC1 · 해외선물 주문접수  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `key` | KEY | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `svc_id` | 서비스ID | Y | String | 4 | HO01:주문ACK / HO04:주문Pending |
| `ordr_dt` | 주문일자 | Y | String | 8 |  |
| `brn_cd` | 지점번호 | Y | String | 3 |  |
| `ordr_no` | 주문번호 | Y | String | 10 |  |
| `orgn_ordr_no` | 원주문번호 | Y | String | 10 |  |
| `mthr_ordr_no` | 모주문번호 | Y | String | 10 |  |
| `ac_no` | 계좌번호 | Y | String | 11 |  |
| `is_cd` | 종목코드 | Y | String | 30 |  |
| `s_b_ccd` | 매도매수유형 | Y | String | 1 | 1:매도 / 2:매수 |
| `ordr_ccd` | 정정취소유형 | Y | String | 1 | 1:신규 / 2:정정 / 3:취소 |
| `ordr_typ_cd` | 주문유형코드 | Y | String | 1 | 1:시장가 / 2:지정가 / 3:Stop Market / 4:Stop Limit |
| `ordr_typ_prd_ccd` | 주문기간코드 | Y | String | 2 | 01:일반 / 02:Average / 03:Spread |
| `ordr_aplc_strt_dt` | 주문적용시작일자 | Y | String | 8 |  |
| `ordr_aplc_end_dt` | 주문적용종료일자 | Y | String | 8 |  |
| `ordr_prc` | 주문가격 | Y | String | 18.11 |  |
| `cndt_ordr_prc` | 주문조건가격 | Y | String | 18.11 |  |
| `ordr_q` | 주문수량 | Y | String | 12 |  |
| `ordr_tm` | 주문시간 | Y | String | 9 |  |
| `userid` | 사용자ID | Y | String | 8 |  |
| `xrc_rsv_tp_code` | 행사예약구분코드 | Y | String | 1 | 1: 옵션행사예약 / 0: 옵션행사예약아님 |

### TC2 · 해외선물 주문응답  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `key` | KEY | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `svc_id` | 서비스ID | Y | String | 4 | HO02:확인 / HO03:거부 |
| `ordr_dt` | 주문일자 | Y | String | 8 |  |
| `brn_cd` | 지점번호 | Y | String | 3 |  |
| `ordr_no` | 주문번호 | Y | String | 10 |  |
| `orgn_ordr_no` | 원주문번호 | Y | String | 10 |  |
| `mthr_ordr_no` | 모주문번호 | Y | String | 10 |  |
| `ac_no` | 계좌번호 | Y | String | 11 |  |
| `is_cd` | 종목코드 | Y | String | 30 |  |
| `s_b_ccd` | 매도매수유형 | Y | String | 1 | 1:매도 / 2:매수 |
| `ordr_ccd` | 정정취소유형 | Y | String | 1 | 1:신규 / 2:정정 / 3:취소 |
| `ordr_typ_cd` | 주문유형코드 | Y | String | 1 | 1:시장가 / 2:지정가 / 3:Stop Market / 4:Stop Limit |
| `ordr_typ_prd_ccd` | 주문기간코드 | Y | String | 2 | 01:일반 / 02:Average / 03:Spread |
| `ordr_aplc_strt_dt` | 주문적용시작일자 | Y | String | 8 |  |
| `ordr_aplc_end_dt` | 주문적용종료일자 | Y | String | 8 |  |
| `ordr_prc` | 주문가격 | Y | String | 18.11 |  |
| `cndt_ordr_prc` | 주문조건가격 | Y | String | 18.11 |  |
| `ordr_q` | 주문수량 | Y | String | 12 |  |
| `ordr_tm` | 주문시간 | Y | String | 9 |  |
| `cnfr_q` | 호가확인수량 | Y | String | 12 |  |
| `rfsl_cd` | 호가거부사유코드 | Y | String | 4 |  |
| `text` | 호가거부사유코드명 | Y | String | 80 |  |
| `userid` | 사용자ID | Y | String | 8 |  |

### TC3 · 해외선물 주문체결  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `lineseq` | 라인일련번호 | Y | String | 10 |  |
| `key` | KEY | Y | String | 11 |  |
| `user` | 조작자ID | Y | String | 8 |  |
| `svc_id` | 서비스ID | Y | String | 4 | CH01 |
| `ordr_dt` | 주문일자 | Y | String | 8 |  |
| `brn_cd` | 지점번호 | Y | String | 3 |  |
| `ordr_no` | 주문번호 | Y | String | 10 |  |
| `orgn_ordr_no` | 원주문번호 | Y | String | 10 |  |
| `mthr_ordr_no` | 모주문번호 | Y | String | 10 |  |
| `ac_no` | 계좌번호 | Y | String | 11 |  |
| `is_cd` | 종목코드 | Y | String | 30 |  |
| `s_b_ccd` | 매도매수유형 | Y | String | 1 | 1:매도 / 2:매수 |
| `ordr_ccd` | 정정취소유형 | Y | String | 1 | 1:신규 / 2:정정 / 3:취소 |
| `ccls_q` | 체결수량 | Y | String | 15 |  |
| `ccls_prc` | 체결가격 | Y | String | 18.11 |  |
| `ccls_no` | 체결번호 | Y | String | 10 |  |
| `ccls_tm` | 체결시간 | Y | String | 9 |  |
| `avg_byng_uprc` | 매입평균단가 | Y | String | 18.11 |  |
| `byug_amt` | 매입금액 | Y | String | 25.8 |  |
| `clr_pl_amt` | 청산손익 | Y | String | 19.2 |  |
| `ent_fee` | 위탁수수료 | Y | String | 19.2 |  |
| `fcm_fee` | 매입잔고수량 | Y | String | 19 |  |
| `userid` | 사용자ID | Y | String | 8 |  |
| `now_prc` | 현재가격 | Y | String | 18.11 |  |
| `crncy_cd` | 통화코드 | Y | String | 3 |  |
| `mtrt_dt` | 만기일자 | Y | String | 8 |  |
| `ord_prdt_tp_code` | 주문상품구분코드 | Y | String | 1 |  |
| `exec_prdt_tp_code` | 주문상품구분코드 | Y | String | 1 |  |
| `sprd_base_isu_yn` | 스프레드종목여부 | Y | String | 1 |  |
| `ccls_dt` | 체결일자 | Y | String | 8 |  |
| `filler2` | FILLER2 | Y | String | 30 |  |
| `sprd_is_cd` | 스프레드종목코드 | Y | String | 30 |  |
| `lme_prdt_ccd` | LME상품유형 | Y | String | 1 | 1:LME(월물상품) / 2:LME(3M상품) / 0:LME외 |
| `lme_sprd_prc` | LME스프레드가격 | Y | String | 18.11 |  |
| `last_now_prc` | 최종현재가격 | Y | String | 18.11 |  |
| `bf_mtrt_dt` | 이전만기일자 | Y | String | 8 |  |
| `clr_q` | 청산수량 | Y | String | 15 |  |


## [실시간 시세 투자정보] 투자정보 — `/websocket/investinfo` (3 TR)

### BMT · 시간대별투자자매매추이  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 3 | 001 : 코스피 / 101 : KP200 / 301 : 코스닥 / 550 : ELW / 560 : ETF / 600 : 주식선물 / 700 : 콜옵션 / 800 : 풋옵션 / 900 : 선물 / 940 : 미니KP200선물 / 941 : 미니KP200옵션-콜 / 942 : 미니KP200옵션-풋 / 946 : 코스피200위클리-콜 / 947 : 코스피200위클리-풋 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tjjtime` | 수신시간 | Y | String | 8 |  |
| `tjjcode1` | 투자자코드1(개인) | Y | String | 4 |  |
| `msvolume1` | 매수거래량1 | Y | String | 8 |  |
| `mdvolume1` | 매도거래량1 | Y | String | 8 |  |
| `msvol1` | 거래량순매수1 | Y | String | 8 |  |
| `msvalue1` | 매수거래대금1 | Y | String | 6 |  |
| `mdvalue1` | 매도거래대금1 | Y | String | 6 |  |
| `msval1` | 거래대금순매수1 | Y | String | 6 |  |
| `tjjcode2` | 투자자코드2(외국인) | Y | String | 4 |  |
| `msvolume2` | 매수거래량2 | Y | String | 8 |  |
| `mdvolume2` | 매도거래량2 | Y | String | 8 |  |
| `msvol2` | 거래량순매수2 | Y | String | 8 |  |
| `msvalue2` | 매수거래대금2 | Y | String | 6 |  |
| `mdvalue2` | 매도거래대금2 | Y | String | 6 |  |
| `msval2` | 거래대금순매수2 | Y | String | 6 |  |
| `tjjcode3` | 투자자코드3(기관계) | Y | String | 4 |  |
| `msvolume3` | 매수거래량3 | Y | String | 8 |  |
| `mdvolume3` | 매도거래량3 | Y | String | 8 |  |
| `msvol3` | 거래량순매수3 | Y | String | 8 |  |
| `msvalue3` | 매수거래대금3 | Y | String | 6 |  |
| `mdvalue3` | 매도거래대금3 | Y | String | 6 |  |
| `msval3` | 거래대금순매수3 | Y | String | 6 |  |
| `tjjcode4` | 투자자코드4(증권) | Y | String | 4 |  |
| `msvolume4` | 매수거래량4 | Y | String | 8 |  |
| `mdvolume4` | 매도거래량4 | Y | String | 8 |  |
| `msvol4` | 거래량순매수4 | Y | String | 8 |  |
| `msvalue4` | 매수거래대금4 | Y | String | 6 |  |
| `mdvalue4` | 매도거래대금4 | Y | String | 6 |  |
| `msval4` | 거래대금순매수4 | Y | String | 6 |  |
| `tjjcode5` | 투자자코드5(투신) | Y | String | 4 |  |
| `msvolume5` | 매수거래량5 | Y | String | 8 |  |
| `mdvolume5` | 매도거래량5 | Y | String | 8 |  |
| `msvol5` | 거래량순매수5 | Y | String | 8 |  |
| `msvalue5` | 매수거래대금5 | Y | String | 6 |  |
| `mdvalue5` | 매도거래대금5 | Y | String | 6 |  |
| `msval5` | 거래대금순매수5 | Y | String | 6 |  |
| `tjjcode6` | 투자자코드6(은행) | Y | String | 4 |  |
| `msvolume6` | 매수거래량6 | Y | String | 8 |  |
| `mdvolume6` | 매도거래량6 | Y | String | 8 |  |
| `msvol6` | 거래량순매수6 | Y | String | 8 |  |
| `msvalue6` | 매수거래대금6 | Y | String | 6 |  |
| `mdvalue6` | 매도거래대금6 | Y | String | 6 |  |
| `msval6` | 거래대금순매수6 | Y | String | 6 |  |
| `tjjcode7` | 투자자코드7(보험) | Y | String | 4 |  |
| `msvolume7` | 매수거래량7 | Y | String | 8 |  |
| `mdvolume7` | 매도거래량7 | Y | String | 8 |  |
| `msvol7` | 거래량순매수7 | Y | String | 8 |  |
| `msvalue7` | 매수거래대금7 | Y | String | 6 |  |
| `mdvalue7` | 매도거래대금7 | Y | String | 6 |  |
| `msval7` | 거래대금순매수7 | Y | String | 6 |  |
| `tjjcode8` | 투자자코드8(종금) | Y | String | 4 |  |
| `msvolume8` | 매수거래량8 | Y | String | 8 |  |
| `mdvolume8` | 매도거래량8 | Y | String | 8 |  |
| `msvol8` | 거래량순매수8 | Y | String | 8 |  |
| `msvalue8` | 매수거래대금8 | Y | String | 6 |  |
| `mdvalue8` | 매도거래대금8 | Y | String | 6 |  |
| `msval8` | 거래대금순매수8 | Y | String | 6 |  |
| `tjjcode9` | 투자자코드9(기금) | Y | String | 4 |  |
| `msvolume9` | 매수거래량9 | Y | String | 8 |  |
| `mdvolume9` | 매도거래량9 | Y | String | 8 |  |
| `msvol9` | 거래량순매수9 | Y | String | 8 |  |
| `msvalue9` | 매수거래대금9 | Y | String | 6 |  |
| `mdvalue9` | 매도거래대금9 | Y | String | 6 |  |
| `msval9` | 거래대금순매수9 | Y | String | 6 |  |
| `tjjcode10` | 투자자코드10(선물업자) | Y | String | 4 |  |
| `msvolume10` | 매수거래량10 | Y | String | 8 |  |
| `mdvolume10` | 매도거래량10 | Y | String | 8 |  |
| `msvol10` | 거래량순매수10 | Y | String | 8 |  |
| `msvalue10` | 매수거래대금10 | Y | String | 6 |  |
| `mdvalue10` | 매도거래대금10 | Y | String | 6 |  |
| `msval10` | 거래대금순매수10 | Y | String | 6 |  |
| `tjjcode11` | 투자자코드11(기타) | Y | String | 4 |  |
| `msvolume11` | 매수거래량11 | Y | String | 8 |  |
| `mdvolume11` | 매도거래량11 | Y | String | 8 |  |
| `msvol11` | 거래량순매수11 | Y | String | 8 |  |
| `msvalue11` | 매수거래대금11 | Y | String | 6 |  |
| `mdvalue11` | 매도거래대금11 | Y | String | 6 |  |
| `msval11` | 거래대금순매수11 | Y | String | 6 |  |
| `upcode` | 업종코드 | Y | String | 3 |  |
| `tjjcode0` | 투자자코드0(사모펀드) | Y | String | 4 |  |
| `msvolume0` | 매수거래량0 | Y | String | 8 |  |
| `mdvolume0` | 매도거래량0 | Y | String | 8 |  |
| `msvol0` | 거래량순매수0 | Y | String | 8 |  |
| `msvalue0` | 매수거래대금0 | Y | String | 6 |  |
| `mdvalue0` | 매도거래대금0 | Y | String | 6 |  |
| `msval0` | 거래대금순매수0 | Y | String | 6 |  |

### CUR · 현물정보USD실시간  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `time` | 전송시간 | Y | String | 	6 |  |
| `offer` | 매도호가 | Y | String | 	7.2 |  |
| `bid` | 매수호가 | Y | String | 	7.2 |  |
| `open` | 시가 | Y | String | 	7.2 |  |
| `high` | 고가 | Y | String | 	7.2 |  |
| `low` | 저가 | Y | String | 	7.2 |  |
| `price` | 체결가 | Y | String | 	7.2 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	7.2 |  |
| `drate` | 등락율 | Y | String | 	7.2 |  |
| `ctime` | 데이타발생시간 | Y | String | 	6 |  |
| `base_id` | 기초자산ID | Y | String | 	6 |  |

### MK2 · US지수  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 심볼코드 | N | String | 16 | DJI@DJI : 다우산업 / NAS@IXIC : 나스닥 종합 / SPI@SPX : S&P 500 / USI@SOXX : 필라델피아 반도체 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `date` | 일자 | Y | String | 	8 |  |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `time` | 시간 | Y | String | 	6 |  |
| `kodate` | 한국일자 | Y | String | 	8 |  |
| `kotime` | 한국시간 | Y | String | 	6 |  |
| `open` | 시가 | Y | String | 	9.2 |  |
| `high` | 고가 | Y | String | 	9.2 |  |
| `low` | 저가 | Y | String | 	9.2 |  |
| `price` | 현재가 | Y | String | 	9.2 |  |
| `sign` | 전일대비구분 | Y | String | 	1 |  |
| `change` | 전일대비 | Y | String | 	9.2 |  |
| `uprate` | 등락율 | Y | String | 	9.2 |  |
| `bidho` | 매수호가 | Y | String | 	9.2 |  |
| `bidrem` | 매수잔량 | Y | String | 	9 |  |
| `offerho` | 매도호가 | Y | String | 	9.2 |  |
| `offerrem` | 매도잔량 | Y | String | 	9 |  |
| `volume` | 누적거래량 | Y | String | 	12.0 |  |
| `xsymbol` | 심벌 | Y | String | 	16 |  |
| `cvolume` | 체결거래량 | Y | String | 	8.0 |  |


## [해외주식] 계좌 — `/overseas-stock/accno` (4 TR)

### COSAQ00102 · 해외주식 계좌주문체결내역조회 API  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `COSAQ00102InBlock1` | COSAQ00102InBlock1 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 | 00001 |
| `QryTpCode` | 조회구분코드 | Y | String | 1 | 1@계좌별 |
| `BkseqTpCode` | 역순구분코드 | Y | String | 1 | 1@역순 / 2@정순 |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 | 81@뉴욕거래소 / 82@NASDAQ |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 | 0@전체 / 1@매도 / 2@매수 |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `SrtOrdNo` | 시작주문번호 | Y | Object | 10 | 역순인경우 999999999 / 정순인 경우 0 |
| `OrdDt` | 주문일자 | Y | String | 8 |  |
| `ExecYn` | 체결여부 | Y | String | 1 | 0@전체 / 1@체결 / 2@미체결 |
| `CrcyCode` | 통화코드 | Y | String | 3 | 000@전체 / USD@미국 |
| `ThdayBnsAppYn` | 당일매매적용여부 | Y | String | 1 | 0@미적용 / 1@적용 |
| `LoanBalHldYn` | 대출잔고보유여부 | Y | String | 1 | 0@ 전체 / 1@ 대출잔고만 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `COSAQ00102OutBlock1` | COSAQ00102OutBlock1 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `QryTpCode` | 조회구분코드 | Y | String | 1 |  |
| `BkseqTpCode` | 역순구분코드 | Y | String | 1 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `SrtOrdNo` | 시작주문번호 | Y | Object | 10 |  |
| `OrdDt` | 주문일자 | Y | String | 8 |  |
| `ExecYn` | 체결여부 | Y | String | 1 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `ThdayBnsAppYn` | 당일매매적용여부 | Y | String | 1 |  |
| `LoanBalHldYn` | 대출잔고보유여부 | Y | String | 1 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `COSAQ00102OutBlock2` | COSAQ00102OutBlock2 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `JpnMktHanglIsuNm` | 일본시장한글종목명 | Y | String | 100 |  |
| `MgmtBrnNm` | 관리지점명 | Y | String | 40 |  |
| `SellExecFcurrAmt` | 매도체결외화금액 | Y | Object | 21.4 |  |
| `SellExecQty` | 매도체결수량 | Y | Object | 16 |  |
| `BuyExecFcurrAmt` | 매수체결외화금액 | Y | Object | 21.4 |  |
| `BuyExecQty` | 매수체결수량 | Y | Object | 16 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `COSAQ00102OutBlock3` | COSAQ00102OutBlock3 | Y | Object |  |  |
| `MgmtBrnNo` | 관리지점번호 | Y | String | 3 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `ExecTime` | 체결시각 | Y | String | 9 |  |
| `OrdTime` | 주문시각 | Y | String | 9 |  |
| `OrdNo` | 주문번호 | Y | Object | 10 |  |
| `OrgOrdNo` | 원주문번호 | Y | Object | 10 |  |
| `ShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `OrdTrxPtnNm` | 주문처리유형명 | Y | String | 50 |  |
| `OrdTrxPtnCode` | 주문처리유형코드 | Y | Object | 9 |  |
| `MrcAbleQty` | 정정취소가능수량 | Y | Object | 16 |  |
| `OrdQty` | 주문수량 | Y | Object | 16 |  |
| `OvrsOrdPrc` | 해외주문가 | Y | Object | 22.7 |  |
| `ExecQty` | 체결수량 | Y | Object | 16 |  |
| `OvrsExecPrc` | 해외체결가 | Y | Object | 28.7 |  |
| `OrdprcPtnCode` | 호가유형코드 | Y | String | 2 |  |
| `OrdprcPtnNm` | 호가유형명 | Y | String | 40 |  |
| `OrdPtnNm` | 주문유형명 | Y | String | 40 |  |
| `OrdPtnCode` | 주문유형코드 | Y | String | 2 |  |
| `MrcTpCode` | 정정취소구분코드 | Y | String | 1 |  |
| `MrcTpNm` | 정정취소구분명 | Y | String | 10 |  |
| `AllExecQty` | 전체체결수량 | Y | Object | 16 |  |
| `CommdaCode` | 통신매체코드 | Y | String | 2 |  |
| `OrdMktCode` | 주문시장코드 | Y | String | 2 |  |
| `MktNm` | 시장명 | Y | String | 40 |  |
| `CommdaNm` | 통신매체명 | Y | String | 40 |  |
| `JpnMktHanglIsuNm` | 일본시장한글종목명 | Y | String | 100 |  |
| `UnercQty` | 미체결수량 | Y | Object | 16 |  |
| `CnfQty` | 확인수량 | Y | Object | 16 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `RegMktCode` | 등록시장코드 | Y | String | 2 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `BrkTpCode` | 중개인구분코드 | Y | String | 2 |  |
| `OppBrkNm` | 상대중개인명 | Y | String | 40 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `LoanDt` | 대출일자 | Y | String | 8 |  |
| `LoanAmt` | 대출금액 | Y | Object | 16 |  |

### COSAQ01400 · 예약주문 처리결과 조회  (초당 1)

_요청_

**COSAQ01400InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `QryTpCode` | 조회구분코드 | Y | String | 1 |  |
| `CntryCode` | 국가코드 | Y | String | 3 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `SrtDt` | 시작일자 | Y | String | 8 |  |
| `EndDt` | 종료일자 | Y | String | 8 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `RsvOrdCndiCode` | 예약주문조건코드 | Y | String | 2 |  |
| `RsvOrdStatCode` | 예약주문상태코드 | Y | String | 1 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**COSAQ01400OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `QryTpCode` | 조회구분코드 | Y | String | 1 |  |
| `CntryCode` | 국가코드 | Y | String | 3 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `SrtDt` | 시작일자 | Y | String | 8 |  |
| `EndDt` | 종료일자 | Y | String | 8 |  |
| `BnsTpCode` | 매매구분코드 | Y | String | 1 |  |
| `RsvOrdCndiCode` | 예약주문조건코드 | Y | String | 2 |  |
| `RsvOrdStatCode` | 예약주문상태코드 | Y | String | 1 |  |

**COSAQ01400OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `AcntNm` | 계좌명 | Y | String | 40 |  |
| `OrdDt` | 주문일자 | Y | String | 8 |  |
| `OrdNo` | 주문번호 | Y | Number | 10 |  |
| `RsvOrdInptDt` | 예약주문입력일자 | Y | String | 8 |  |
| `RsvOrdNo` | 예약주문번호 | Y | Number | 10 |  |
| `ShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `JpnMktHanglIsuNm` | 일본시장한글종목명 | Y | String | 100 |  |
| `OrdQty` | 주문수량 | Y | Number | 16 |  |
| `OrdprcPtnNm` | 호가유형명 | Y | String | 40 |  |
| `OvrsOrdPrc` | 해외주문가 | Y | Object | 28.7 |  |
| `BnsTpNm` | 매매구분명 | Y | String | 10 |  |
| `ExecQty` | 체결수량 | Y | Number | 16 |  |
| `UnercQty` | 미체결수량 | Y | Number | 16 |  |
| `TotExecQty` | 총체결수량 | Y | Number | 16 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `RsvOrdStatCode` | 예약주문상태코드 | Y | String | 1 |  |
| `MktTpNm` | 시장구분명 | Y | String | 20 |  |
| `ErrCnts` | 오류내용 | Y | String | 100 |  |
| `LoanDt` | 대출일자 | Y | String | 8 |  |
| `MgntrnCode` | 신용거래코드 | Y | String | 3 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |

### COSOQ00201 · 해외주식 종합잔고평가 API  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `COSOQ00201InBlock1` | COSOQ00201InBlock1 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 | 00001 |
| `BaseDt` | 기준일자 | Y | String | 8 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 | ALL@전체 / USD@미국 |
| `AstkBalTpCode` | 해외증권잔고구분코드 | Y | String | 2 | 00 전체 / 10 일반 / 20 소수점 |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `COSOQ00201OutBlock1` | COSOQ00201OutBlock1 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `BaseDt` | 기준일자 | Y | String | 8 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `AstkBalTpCode` | 해외증권잔고구분코드 | Y | String | 2 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `COSOQ00201OutBlock2` | COSOQ00201OutBlock2 | Y | Object |  |  |
| `RecCnt` | 레코드갯수 | Y | Object | 5 |  |
| `ErnRat` | 수익율 | Y | Object | 18.6 |  |
| `DpsConvEvalAmt` | 예수금환산평가금액 | Y | Object | 16 |  |
| `StkConvEvalAmt` | 주식환산평가금액 | Y | Object | 16 |  |
| `DpsastConvEvalAmt` | 예탁자산환산평가금액 | Y | Object | 16 |  |
| `WonEvalSumAmt` | 원화평가합계금액 | Y | Object | 16 |  |
| `ConvEvalPnlAmt` | 환산평가손익금액 | Y | Object | 16 |  |
| `WonDpsBalAmt` | 원화예수금잔고금액 | Y | Object | 16 |  |
| `D2EstiDps` | D2추정예수금 | Y | Object | 16 |  |
| `LoanAmt` | 대출금액 | Y | Object | 16 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `COSOQ00201OutBlock3` | COSOQ00201OutBlock3 | Y | Object |  |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `FcurrDps` | 외화예수금 | Y | Object | 21.4 |  |
| `FcurrEvalAmt` | 외화평가금액 | Y | Object | 21.4 |  |
| `FcurrEvalPnlAmt` | 외화평가손익금액 | Y | Object | 21.4 |  |
| `PnlRat` | 손익율 | Y | Object | 18.6 |  |
| `BaseXchrat` | 기준환율 | Y | Object | 15.4 |  |
| `DpsConvEvalAmt` | 예수금환산평가금액 | Y | Object | 16 |  |
| `PchsAmt` | 매입금액 | Y | Object | 16 |  |
| `StkConvEvalAmt` | 주식환산평가금액 | Y | Object | 16 |  |
| `ConvEvalPnlAmt` | 환산평가손익금액 | Y | Object | 16 |  |
| `FcurrBuyAmt` | 외화매수금액 | Y | Object | 21.4 |  |
| `FcurrOrdAbleAmt` | 외화주문가능금액 | Y | Object | 19.2 |  |
| `LoanAmt` | 대출금액 | Y | Object | 16 |  |
| `COSOQ00201OutBlock4` | COSOQ00201OutBlock4 | Y | Object |  |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `ShtnIsuNo` | 단축종목번호 | Y | String | 9 |  |
| `IsuNo` | 종목번호 | Y | String | 12 |  |
| `JpnMktHanglIsuNm` | 일본시장한글종목명 | Y | String | 100 |  |
| `AstkBalTpCode` | 해외증권잔고구분코드 | Y | String | 2 |  |
| `AstkBalTpCodeNm` | 해외증권잔고구분코드명 | Y | String | 40 |  |
| `AstkBalQty` | 해외증권잔고수량 | Y | Object | 28.6 |  |
| `AstkSellAbleQty` | 해외증권매도가능수량 | Y | Object | 28.6 |  |
| `FcstckUprc` | 외화증권단가 | Y | Object | 24.4 |  |
| `FcurrBuyAmt` | 외화매수금액 | Y | Object | 21.4 |  |
| `FcstckMktIsuCode` | 외화증권시장종목코드 | Y | String | 18 |  |
| `OvrsScrtsCurpri` | 해외증권시세 | Y | Object | 28.7 |  |
| `FcurrEvalAmt` | 외화평가금액 | Y | Object | 21.4 |  |
| `FcurrEvalPnlAmt` | 외화평가손익금액 | Y | Object | 21.4 |  |
| `PnlRat` | 손익율 | Y | Object | 18.6 |  |
| `BaseXchrat` | 기준환율 | Y | Object | 15.4 |  |
| `PchsAmt` | 매입금액 | Y | Object | 16 |  |
| `DpsConvEvalAmt` | 예수금환산평가금액 | Y | Object | 16 |  |
| `StkConvEvalAmt` | 주식환산평가금액 | Y | Object | 16 |  |
| `ConvEvalPnlAmt` | 환산평가손익금액 | Y | Object | 16 |  |
| `AstkSettQty` | 해외증권결제수량 | Y | Object | 28.6 |  |
| `MktTpNm` | 시장구분명 | Y | String | 20 |  |
| `FcurrMktCode` | 외화시장코드 | Y | String | 2 |  |
| `LoanDt` | 대출일자 | Y | String | 8 |  |
| `LoanDtlClssCode` | 대출상세분류코드 | Y | String | 2 |  |
| `LoanAmt` | 대출금액 | Y | Object | 16 |  |
| `DueDt` | 만기일자 | Y | String | 8 |  |
| `AstkBasePrc` | 해외증권기준가격 | Y | Object | 28.6 |  |

### COSOQ02701 · 해외주식 예수금 조회 API  (초당 1)

_요청_

**COSOQ02701InBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**COSOQ02701OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `AcntNo` | 계좌번호 | Y | String | 20 |  |
| `Pwd` | 비밀번호 | Y | String | 8 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |

**COSOQ02701OutBlock2**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `FcurrBuyAdjstAmt1` | 외화매수정산금1 | Y | Number | 17.4 |  |
| `FcurrBuyAdjstAmt2` | 외화매수정산금2 | Y | Number | 17.4 |  |
| `FcurrBuyAdjstAmt3` | 외화매수정산금3 | Y | Number | 17.4 |  |
| `FcurrBuyAdjstAmt4` | 외화매수정산금4 | Y | Number | 17.4 |  |
| `FcurrSellAdjstAmt1` | 외화매도정산금1 | Y | Number | 17.4 |  |
| `FcurrSellAdjstAmt2` | 외화매도정산금2 | Y | Number | 17.4 |  |
| `FcurrSellAdjstAmt3` | 외화매도정산금3 | Y | Number | 17.4 |  |
| `FcurrSellAdjstAmt4` | 외화매도정산금4 | Y | Number | 17.4 |  |
| `PrsmptFcurrDps1` | 추정외화예수금1 | Y | Number | 17.4 |  |
| `PrsmptFcurrDps2` | 추정외화예수금2 | Y | Number | 17.4 |  |
| `PrsmptFcurrDps3` | 추정외화예수금3 | Y | Number | 17.4 |  |
| `PrsmptFcurrDps4` | 추정외화예수금4 | Y | Number | 17.4 |  |
| `PrsmptMxchgAbleAmt1` | 추정환전가능금1 | Y | Number | 17.4 |  |
| `PrsmptMxchgAbleAmt2` | 추정환전가능금2 | Y | Number | 17.4 |  |
| `PrsmptMxchgAbleAmt3` | 추정환전가능금3 | Y | Number | 17.4 |  |
| `PrsmptMxchgAbleAmt4` | 추정환전가능금4 | Y | Number | 17.4 |  |

**COSOQ02701OutBlock3**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `CntryNm` | 국가명 | Y | String | 40 |  |
| `CrcyCode` | 통화코드 | Y | String | 3 |  |
| `T4FcurrDps` | T4외화예수금 | Y | Number | 21.4 |  |
| `FcurrDps` | 외화예수금 | Y | Number | 17.4 |  |
| `FcurrOrdAbleAmt` | 외화주문가능금액 | Y | Number | 17.4 |  |
| `PrexchOrdAbleAmt` | 가환전주문가능금액 | Y | Number | 21.4 |  |
| `FcurrOrdAmt` | 외화주문금액 | Y | Number | 24.4 |  |
| `FcurrPldgAmt` | 외화담보금액 | Y | Number | 17.4 |  |
| `ExecRuseFcurrAmt` | 체결재사용외화금액 | Y | Number | 17.4 |  |
| `FcurrMxchgAbleAmt` | 외화환전가능금 | Y | Number | 17.4 |  |
| `BaseXchrat` | 기준환율 | Y | Number | 15.4 |  |

**COSOQ02701OutBlock4**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `WonDpsBalAmt` | 원화예수금잔고금액 | Y | Number | 16 |  |
| `MnyoutAbleAmt` | 출금가능금액 | Y | Number | 16 |  |
| `WonPrexchAbleAmt` | 원화가환전가능금액 | Y | Number | 16 |  |
| `OvrsMgn` | 해외증거금 | Y | Number | 17 |  |
| `RecCnt` | 레코드갯수 | Y | Number | 5 |  |
| `NrfCode` | 내외국인코드 | Y | String | 2 |  |


## [해외주식] 차트 — `/overseas-stock/chart` (4 TR)

### g3103 · 해외주식 API 일주월 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `g3103InBlock` | g3103InBlock | Y | Object |  |  |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `gubun` | 주기구분 | Y | String | 1 |  |
| `date` | 조회일자 | Y | String | 8 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `g3103OutBlock` | g3103OutBlock | Y | Object |  |  |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `gubun` | 주기구분 | Y | String | 1 |  |
| `date` | 조회일자 | Y | String | 8 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `g3103OutBlock1` | g3103OutBlock1 | Y | Object |  |  |
| `chedate` | 영업일자 | Y | String | 8 |  |
| `price` | 현재가 | Y | Object | 15.6 |  |
| `sign` | 전일대비구분 | Y | String | 1 |  |
| `diff` | 전일대비 | Y | Object | 15.6 |  |
| `rate` | 등락률 | Y | Object | 6.2 |  |
| `volume` | 누적거래량 | Y | Object | 16 |  |
| `open` | 시가 | Y | Object | 15.6 |  |
| `high` | 고가 | Y | Object | 15.6 |  |
| `low` | 저가 | Y | Object | 15.6 |  |
| `floatpoint` | 소숫점자릿수 | Y | String | 1 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |

### g3202 · 해외주식 API 차트NTICK 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `g3202InBlock` | g3202InBlock | Y | Object |  |  |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `ncnt` | 단위(n틱) | Y | Object | 4 |  |
| `qrycnt` | 요청건수(최대-압축:2000비압축:5 | Y | Object | 4 |  |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 |  |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `edate` | 종료일자 | Y | String | 8 |  |
| `cts_seq` | 연속시퀀스 | Y | Object | 17 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `g3202OutBlock` | g3202OutBlock | Y | Object |  |  |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `cts_seq` | 연속시퀀스 | Y | Object | 17 |  |
| `rec_count` | 레코드카운트 | Y | Object | 7 |  |
| `preopen` | 전일시가 | Y | Object | 15.8 |  |
| `prehigh` | 전일고가 | Y | Object | 15.8 |  |
| `prelow` | 전일저가 | Y | Object | 15.8 |  |
| `preclose` | 전일종가 | Y | Object | 15.8 |  |
| `prevolume` | 전일거래량 | Y | Object | 16 |  |
| `open` | 당일시가 | Y | Object | 15.8 |  |
| `high` | 당일고가 | Y | Object | 15.8 |  |
| `low` | 당일저가 | Y | Object | 15.8 |  |
| `close` | 당일종가 | Y | Object | 15.8 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `last_count` | 마지막Tick건수 | Y | String | 4 |  |
| `timediff` | 시차 | Y | String | 4 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `prtt_rate` | 수정비율 | Y | Object | 6.2 |  |
| `g3202OutBlock1` | g3202OutBlock1 | Y | Object |  |  |
| `date` | 날짜 | Y | String | 8 |  |
| `loctime` | 현지시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Object | 15.8 |  |
| `high` | 고가 | Y | Object | 15.8 |  |
| `low` | 저가 | Y | Object | 15.8 |  |
| `close` | 종가 | Y | Object | 15.8 |  |
| `exevol` | 체결량 | Y | Object | 16 |  |
| `jongchk` | 수정구분 | Y | Object | 13 |  |
| `pricechk` | 수정주가반영항목 | Y | Object | 13 |  |
| `sign` | 종가등락구분(1:상한2:상승3:보합 | Y | String | 1 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |

### g3203 · 해외주식 API 차트NMIN 조회  (초당 1)

_요청_

**g3203InBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `ncnt` | 단위(n분) | Y | Number | 4 |  |
| `qrycnt` | 요청건수(최대-압축:2000비압축:5 | Y | Number | 4 |  |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 |  |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `edate` | 종료일자 | Y | String | 8 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |

**g3203OutBlock**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_time` | 연속시간 | Y | String | 6 |  |
| `rec_count` | 레코드카운트 | Y | Number | 7 |  |
| `preopen` | 전일시가 | Y | Number | 15.8 |  |
| `prehigh` | 전일고가 | Y | Number | 15.8 |  |
| `prelow` | 전일저가 | Y | Number | 15.8 |  |
| `preclose` | 전일종가 | Y | Number | 15.8 |  |
| `prevolume` | 전일거래량 | Y | Number | 16 |  |
| `open` | 당일시가 | Y | Number | 15.8 |  |
| `high` | 당일고가 | Y | Number | 15.8 |  |
| `low` | 당일저가 | Y | Number | 15.8 |  |
| `close` | 당일종가 | Y | Number | 15.8 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `timediff` | 시차 | Y | String | 4 |  |

**g3203OutBlock1**

| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `date` | 날짜 | Y | String | 8 |  |
| `loctime` | 현지시간 | Y | String | 6 |  |
| `open` | 시가 | Y | Number | 15.8 |  |
| `high` | 고가 | Y | Number | 15.8 |  |
| `low` | 저가 | Y | Number | 15.8 |  |
| `close` | 종가 | Y | Number | 15.8 |  |
| `exevol` | 체결량 | Y | Number | 16 |  |
| `amount` | 거래대금 | Y | Number | 16 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |

### g3204 · 해외주식 API 차트일주월년별 조회  (초당 1)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `g3204InBlock` | g3204InBlock | Y | Object |  |  |
| `sujung` | 수정주가여부(Y:적용N:비적용) | Y | String | 1 |  |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `gubun` | 주기구분(5:년) | Y | String | 1 |  |
| `qrycnt` | 요청건수(최대-압축:2000비압축:5 | Y | Object | 4 |  |
| `comp_yn` | 압축여부(Y:압축N:비압축) | Y | String | 1 |  |
| `sdate` | 시작일자 | Y | String | 8 |  |
| `edate` | 종료일자 | Y | String | 8 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_info` | 연속정보 | Y | String | 6 |  |
| `authorization` | 접근토큰 | Y | String | 1000 | OAuth토큰이필요한API경우발급한AccessToken을설정하기위한RequestHeaederParameter |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |
| `mac_address` | MAC주소 | Y | String | 12 | 법인인경우필수세팅 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `content-type` | 컨텐츠타입 | Y | String | 100 | LS증권 제공 API를 호출하기 위한 Request Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `tr_cd` | 거래CD | Y | String | 10 | LS증권거래코드 |
| `g3204OutBlock` | g3204OutBlock | Y | Object |  |  |
| `delaygb` | 지연구분 | Y | String | 1 |  |
| `keysymbol` | KEY종목코드 | Y | String | 18 |  |
| `exchcd` | 거래소코드 | Y | String | 2 |  |
| `symbol` | 종목코드 | Y | String | 16 |  |
| `cts_date` | 연속일자 | Y | String | 8 |  |
| `cts_info` | 연속정보 | Y | String | 6 |  |
| `rec_count` | 레코드카운트 | Y | Object | 7 |  |
| `preopen` | 전일시가 | Y | Object | 15.8 |  |
| `prehigh` | 전일고가 | Y | Object | 15.8 |  |
| `prelow` | 전일저가 | Y | Object | 15.8 |  |
| `preclose` | 전일종가 | Y | Object | 15.8 |  |
| `prevolume` | 전일거래량 | Y | Object | 16 |  |
| `open` | 당일시가 | Y | Object | 15.8 |  |
| `high` | 당일고가 | Y | Object | 15.8 |  |
| `low` | 당일저가 | Y | Object | 15.8 |  |
| `close` | 당일종가 | Y | Object | 15.8 |  |
| `uplimit` | 상한가 | Y | Object | 15.8 |  |
| `dnlimit` | 하한가 | Y | Object | 15.8 |  |
| `s_time` | 장시작시간(HHMMSS) | Y | String | 6 |  |
| `e_time` | 장종료시간(HHMMSS) | Y | String | 6 |  |
| `dshmin` | 동시호가처리시간(MM:분) | Y | String | 2 |  |
| `tr_cont` | 연속거래여부 | Y | String | 1 | 연속거래여부Y:연속○N:연속× |
| `g3204OutBlock1` | g3204OutBlock1 | Y | Object |  |  |
| `date` | 날짜 | Y | String | 8 |  |
| `open` | 시가 | Y | Object | 15.8 |  |
| `high` | 고가 | Y | Object | 15.8 |  |
| `low` | 저가 | Y | Object | 15.8 |  |
| `close` | 종가 | Y | Object | 15.8 |  |
| `volume` | 거래량 | Y | Object | 16 |  |
| `amount` | 거래대금 | Y | Object | 16 |  |
| `jongchk` | 수정구분 | Y | Object | 13 |  |
| `prtt_rate` | 수정비율 | Y | Object | 6.2 |  |
| `pricechk` | 수정주가반영항목 | Y | Object | 13 |  |
| `ratevalue` | 수정비율반영거래대금 | Y | Object | 12 |  |
| `sign` | 종가등락구분(1:상한2:상승3:보합 | Y | String | 1 |  |
| `tr_cont_key` | 연속거래Key | Y | String | 18 | 연속일경우그전에내려온연속키값올림 |


## 접근토큰 발급 — `/oauth2/token` (1 TR)

### token · 접근토큰 발급  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `grant_type` | 권한부여  Type | Y | String | 100 | "client_credentials" 고정 |
| `content-type` | 컨텐츠타입 | Y | String | 100 | OAuth2 호출 Request Body 데이터 포맷으로 "application/x-www-form-urlencoded 설정" |
| `appkey` | 고객 앱Key | Y | String | 36 | 포탈에서 발급된 고객의 앱Key |
| `appsecretkey` | 고객 앱 비밀Key | Y | String | 36 | 포탈에서 발급된 고객의 앱 비밀Key |
| `scope` | scope | Y | String | 256 | "oob" 고정 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `access_token` | 접근토큰 | Y | String | 1000 | G/W 에서 발급하는 접근토큰 |
| `content-type` | 컨텐츠타입 | Y | String | 100 | OAuth2 응답 Response Body 데이터 포맷으로 "application/json; charset=utf-8 설정" |
| `expire_in` | 접근토큰 유효기간 | Y | String | 10 | 유효기간(초) |
| `scope` | scope | Y | String | 256 | "oob" 고정 |
| `token_type` | 토큰 유형 | Y | String | 256 | Bearer |


## [기타] 실시간 시세 — `/websocket/etc` (2 TR)

### JIF · 장운영정보  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `jangubun` | 장구분 | Y | String | 	1 | 1:코스피 / 2:코스닥 / 5:선물/옵션 / 6:NXT전용 / 8:KRX야간파생 / 9:미국주식 / A:중국주식오전 / B:중국주식오후 / C:홍콩주식오전 / D:홍콩주식오후 / E:일본주식오전 / F:일본주식오후 |
| `jstatus` | 장상태 | Y | String | 	2 | 공통사용 / 11:장전동시호가개시 / 21:장시작 / 22:장개시10초전 / 23:장개시1분전 / 24:장개시5분전 / 25:장개시10분전 / 31:장후동시호가개시 / 41:장마감 / 42:장마감10초전 / 43:장마감1분전 / 44:장마감5분전 / 51:시간외종가매매개시 / 52:시간외종가매매종료,시간외단일가매매개시 / 53:사용안함 / 54:시간외단일가매매종료 / 55:프리마켓 개시 / A2:프리마켓 장개시,10초전 / A3:프리마켓 장개시,1분전 / A4:프리마켓 장개시,5분전 / A5:프리마켓 장개시,10분전 / 56:에프터마켓 개시 / B2:에프터마켓 장개시,10초전 / B3:에프터마켓 장개시,1분전 / B4:에프터마켓 장개시,5분전 / B5:에프터마켓 장개시,10분전 / 57:프리마켓 마감 / C2:프리마켓 장마감,10초전 / C3:프리마켓 장마감,1분전 / C4:프리마켓 장마감,5분전 / 58:에프터마켓 마감 / D2:에프터마켓 장마감,10초전 / D3:에프터마켓 장마감,1분전 / D4:에프터마켓 장마감,5분전 / KOSPI / KOSDAQ (jangubun 1,2 인 경우) / 61:서킷브레이크1단계발동 / 62:서킷브레이크1단계해제,호가접수개시 / 63:서킷브레이크1단계,동시호가종료 / 64:사이드카 매도발동 / 65:사이드카 매도해제 / 66:사이드카 매수발동 / 67:사이드카 매수해제 / 68:서킷브레이크2단계발동 / 69:서킷브레이크3단계발동,당일 장종료 / 70:서킷브레이크2단계해제,호가접수개시 / 71:서킷브레이크2단계,동시호가종료 / 선물/옵션 (jangubun 5인 경우) / 61:코스피관련파생상품,당일 장종료 / 62:서킷브레이크 해제,호가접수개시 / 63:서킷브레이크, 장중동시마감 / 70:2단계상한가,5분 후 확대 예정 / 71:2단계하한가,5분 후 확대 예정 / 72:3단계상한가,5분 후 확대 예정 / 73:3단계하한가,5분 후 확대 예정 / 74:2단계상한가,확대 적용 / 75:2단계하한가,확대 적용 / 76:3단계상한가,확대 적용 / 77:3단계하한가,확대 적용 |

### NWS · 실시간뉴스제목패킷  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 8 | 단축코드 6자리 또는 8자리 (단건, 연속), (계좌등록/해제 일 경우 필수값 아님) |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `date` | 날짜 | Y | String | 8 |  |
| `time` | 시간 | Y | String | 6 |  |
| `id` | 뉴스구분자 | Y | String | 2 |  |
| `realkey` | 키값 | Y | String | 	24 |  |
| `title` | 제목 | Y | String | 	300 |  |
| `code` | 단축종목코드 | Y | String | 	240 |  |
| `bodysize` | BODY길이 | Y | String | 	8 |  |


## [업종] 실시간 시세 — `/websocket/indtp` (1 TR)

### BM_ · 업종별투자자별매매현황  (초당 -)

_요청_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `token` | 접근토큰 | Y | String | 1000 | Access Token을 설정하기 위한 Header Parameter |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tr_type` | 거래 Type | Y | String | 1 | 1: 계좌등록, 2: 계좌해제, 3: 실시간 시세 등록, 4: 실시간 시세 해제 |
| `tr_key` | 단축코드 | N | String | 3 | 001 : 코스피 / 101 : KP200 / 301 : 코스닥 / 550 : ELW / 560 : ETF / 600 : 주식선물 / 700 : 콜옵션 / 800 : 풋옵션 / 900 : 선물 / 940 : 미니KP200선물 / 941 : 미니KP200옵션-콜 / 942 : 미니KP200옵션-풋 / 946 : 코스피200위클리-콜 / 947 : 코스피200위클리-풋 |

_응답_
| 필드 | 한글명 | 필수 | 타입 | 길이 | 설명/코드 |
| --- | --- | :--: | --- | ---: | --- |
| `tr_cd` | 거래 CD | Y | String | 3 | LS증권 거래코드 |
| `tjjcode` | 투자자코드 | Y | String | 4 | 001:코스피 / 101:KP200 / 301:코스닥 / 900:선 물 / 700:콜옵션 / 800:풋옵션 / 550:ELW / 560:ETF |
| `tjjtime` | 수신시간 | Y | String | 8 |  |
| `msvolume` | 매수거래량 | Y | String | 8 |  |
| `mdvolume` | 매도거래량 | Y | String | 8 |  |
| `msvol` | 거래량순매수 | Y | String | 8 |  |
| `p_msvol` | 거래량순매수직전대비 | Y | String | 8 |  |
| `msvalue` | 매수거래대금 | Y | String | 6 |  |
| `mdvalue` | 매도거래대금 | Y | String | 6 |  |
| `msval` | 거래대금순매수 | Y | String | 6 |  |
| `p_msval` | 거래대금순매수직전대비 | Y | String | 6 |  |
| `upcode` | 업종코드 | Y | String | 3 |  |
