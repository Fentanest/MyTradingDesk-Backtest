# LS증권 OPEN API 전체 카탈로그 (A–Z)

> LS apiservice 카탈로그(`/api/apis/public/`)에서 2026-10-03 재수집. **41개 그룹 · 379개 TR 코드** (REST 34 그룹 + WebSocket 7 그룹, 2026-10-03 신규 `g3111`·`g3112`·`g3116`·`g3117` 추가 반영). 엔드포인트는 `https://openapi.ls-sec.co.kr:8080`(REST) / `wss://openapi.ls-sec.co.kr:9443/websocket`(실시간). 요청은 `{tr_cd}InBlock`, 응답은 `{tr_cd}OutBlock`/`OutBlock1`. TR별 필드 상세는 apiservice 가이드(`/api/apis/guide/tr/property/`) 참고.


## 주식

### [주식] ELW — `/stock/elw` (REST/POST, 20 TR)
ELW 시세 및  종목별정보를 호출하여 ELW 상세정보를 확인할 수 있습니다.
`t9905`, `t9907`, `t1950`, `t1951`, `t1954`, `t1956`, `t1958`, `t1959`, `t1960`, `t1961`, `t1964`, `t1966`, `t1971`, `t1972`, `t1973`, `t1974`, `t9942`, `t8431`, `t1969`, `t1988`

### [주식] ETF — `/stock/etf` (REST/POST, 5 TR)
ETF 시세 및 종목별정보를 확인할 수 있습니다.
`t1901`, `t1902`, `t1903`, `t1904`, `t1906`

### [주식] 거래원 — `/stock/exchange` (REST/POST, 3 TR)
종목별 거래 회원사를 호출하여 거래원을 확인할 수 있습니다.
`t1752`, `t1764`, `t1771`

### [주식] 계좌 — `/stock/accno` (REST/POST, 12 TR)
계좌별 거래내역 및 잔고 등 계좌에 관련된 서비스를 확인할 수 있습니다.
`CSPAQ00600`, `CSPAQ12200`, `CSPAQ12300`, `CSPAQ13700`, `CSPAQ22200`, `FOCCQ33600`, `CDPCQ04700`, `CSPBQ00200`, `t0425`, `t0424`, `t0150`, `t0151`

### [주식] 기타 — `/stock/etc` (REST/POST, 10 TR)
신용잔고 및 신규상장종목 등 종목별 기타정보를 확인할 수 있는 서비스입니다.
`t1411`, `t1926`, `t1921`, `t1927`, `t1941`, `t8430`, `t8436`, `t1403`, `t1638`, `CLNAQ00100`

### [주식] 상위종목 — `/stock/high-item` (REST/POST, 9 TR)
거래대금 및 등락율 등 항목별 상위데이터를 확인할 수 있는 서비스입니다.
`t1463`, `t1489`, `t1482`, `t1481`, `t1492`, `t1441`, `t1466`, `t1452`, `t1444`

### [주식] 섹터 — `/stock/sector` (REST/POST, 5 TR)
섹터별 종목조회 및 시세를 확인할 수 있는 서비스입니다.
`t1531`, `t8425`, `t1533`, `t1532`, `t1537`

### [주식] 시세 — `/stock/market-data` (REST/POST, 25 TR)
개별종목 현재가 및 기간별 시세 등 종목별 시세를 확인할 수 있습니다.
`t1101`, `t1102`, `t1104`, `t1105`, `t1301`, `t1302`, `t1305`, `t1308`, `t1404`, `t1405`, `t1410`, `t1422`, `t1427`, `t1442`, `t1449`, `t1471`, `t1486`, `t1488`, `t8407`, `t9945`, `t1310`, `t1109`, `t1475`, `t8450`, `t8454`

### [주식] 외인/기관 — `/stock/frgr-itt` (REST/POST, 3 TR)
종목별 외인/기관 거래현황을 추정할 수 있는 서비스입니다.(실시간정보 아님)
`t1702`, `t1717`, `t1716`

### [주식] 종목검색 — `/stock/item-search` (REST/POST, 8 TR)
구분값을 넣어 종목을 검색할 수 있는 서비스입니다.
`t1866`, `t1859`, `t1860`, `t1809`, `t1825`, `t1826`, `t1856`, `t1852`

### [주식] 주문 — `/stock/order` (REST/POST, 3 TR)
주문과 관련된 서비스를 확인할 수 있습니다.
`CSPAT00601`, `CSPAT00701`, `CSPAT00801`

### [주식] 차트 — `/stock/chart` (REST/POST, 9 TR)
개별종목 시세차트 및 기간별투자자매매 차트를 확인할 수 있는 서비스입니다.
`t8411`, `t8412`, `t8413`, `t1665`, `t8410`, `t4201`, `t8451`, `t8452`, `t8453`

### [주식] 투자자 — `/stock/investor` (REST/POST, 7 TR)
투자자별 매매추이를 확인할 수 있는 서비스를 호출하여 이용가능합니다.
`t1601`, `t1602`, `t1603`, `t1615`, `t1617`, `t1621`, `t1664`

### [주식] 투자정보 — `/stock/investinfo` (REST/POST, 8 TR)
투자정보에 대한 서비스로 종목별 정보를 확인할 수 있습니다.
`t3102`, `t3202`, `t3341`, `t3401`, `t3521`, `t3320`, `t3518`, `t8428`

### [주식] 프로그램 — `/stock/program` (REST/POST, 7 TR)
프로그램매매 추이에  관한 정보를 확인할 수 있습니다.
`t1631`, `t1632`, `t1633`, `t1640`, `t1662`, `t1636`, `t1637`

### [주식] 실시간 시세 — `/websocket/stock` (WebSocket/POST, 64 TR)
주식 주문현황 및 시세, 투자정보를  실시간으로 확인할 수 있습니다.
`H2_`, `I5_`, `K1_`, `PM_`, `S2_`, `S3_`, `S4_`, `YS3`, `PH_`, `DH1`, `DS3`, `HA_`, `HB_`, `K3_`, `KM_`, `KS_`, `OK_`, `YK3`, `KH_`, `B7_`, `DHA`, `DK3`, `SC0`, `SC1`, `SC2`, `SC3`, `SC4`, `IJ_`, `SHC`, `SHD`, `SHI`, `SHO`, `YJ_`, `VI_`, `DVI`, `ESN`, `h2_4ELW`, `h3_4ELW`, `s2_4ELW`, `s3_4ELW`, `s4_ELW`, `k1_4ELW`, `Ys3_4ELW`, `AFR`, `NS3`, `NH1`, `NS2`, `NYS`, `NVI`, `NK1`, `NPH`, `NPM`, `NBT`, `NBM`, `US3`, `UH1`, `US2`, `UYS`, `UK1`, `UPH`, `UBT`, `UBM`, `UPM`, `UVI`


## 업종

### [업종] 시세 — `/indtp/market-data` (REST/POST, 5 TR)
업종별 시세 및 기간별 추이를 확인할 수 있는 서비스입니다.
`t1511`, `t1516`, `t1485`, `t8424`, `t1514`

### [업종] 차트 — `/indtp/chart` (REST/POST, 3 TR)
업종 기간별 차트를 확인할 수 있는 서비스입니다.
`t8408`(틱/n틱), `t8409`(분), `t8429`(일/주/월) — **2026-06-29 자릿수 확대 교체**(구 `t8417`/`t8418`/`t8419` 폐지, `t4203` 삭제).

### [업종] 실시간 시세 — `/websocket/indtp` (WebSocket/POST, 1 TR)
업종 관련 정보를 실시간으로 확인할 수 있습니다.
`BM_`


## 선물/옵션

### [선물/옵션] 계좌 — `/futureoption/accno` (REST/POST, 13 TR)
주간/야간 선물옵션 계좌별 거래내역 및 잔고 등 계좌에 관련된 서비스를 확인할 수 있습니다.
`CFOAQ50600`, `CFOAQ00600`, `CFOBQ10500`, `CFOEQ82600`, `CFOFQ02400`, `FOCCQ33700`, `CFOAQ10100`, `t0434`, `t0441`, `CFOEQ11100`, `CCENQ10100`, `CCENQ30100`, `CCENQ90200`

### [선물/옵션] 기타 — `/futureoption/etc` (REST/POST, 1 TR)
파생증거금율에 대해 확인할 수 있습니다.
`MMDAQ91200`

### [선물/옵션] 시세 — `/futureoption/market-data` (REST/POST, 37 TR)
주간/야간 선물옵션 종목별 시세 및 미결제약정 등시세관련 데이터를 확인할 수 있습니다.
`t2101`, `t2105`, `t2106`, `t2201`, `t2203`, `t2210`, `t2301`, `t2405`, `t2421`, `t8401`, `t8402`, `t8403`, `t8404`, `t8405`, `t8406`, `t9943`, `t9944`, `t8426`, `t8427`, `t8432`, `t8433`, `t8434`, `t8435`, `t8455`, `t8456`, `t8457`, `t8458`, `t8459`, `t8460`, `t2111`, `t2112`, `t2212`, `t2214`, `t2407`, `t2424`, `t8467`, `t2522`

### [선물/옵션] 주문 — `/futureoption/order` (REST/POST, 7 TR)
주간/야간 선물옵션 주문서비스를 확인할 수 있습니다
`CFOAT00100`, `CFOAT00200`, `CFOAT00300`, `CFOBQ10800`, `CCENT00100`, `CCENT00200`, `CCENT00300`

### [선물/옵션] 차트 — `/futureoption/chart` (REST/POST, 9 TR)
주간/야간 선물옵션 기간별 차트를 확인할 수 있습니다.
`t8414`, `t8415`, `t8416`, `t2209`, `t8461`, `t2216`, `t8464`, `t8465`, `t8466`

### [선물/옵션] 투자자 — `/futureoption/investor` (REST/POST, 4 TR)
상품선물 투자자별 데이터를 확인할 수 있습니다.
`t2541`, `t8462`, `t8463`, `t2545`

### [선물/옵션] 실시간 시세 — `/websocket/futureoption` (WebSocket/POST, 31 TR)
선물옵션 주문현황 및 시세, 투자정보를 실시간으로 확인할 수 있습니다.
`FC0`, `FH0`, `OC0`, `OH0`, `OMG`, `FD0`, `OD0`, `FX0`, `OX0`, `O01`, `H01`, `JC0`, `JH0`, `C01`, `YFC`, `YJC`, `YOC`, `YC3`, `JD0`, `CD0`, `JX0`, `DC0`, `DH0`, `O02`, `C02`, `H02`, `DD0`, `DX0`, `DYC`, `DBM`, `DBT`


## 해외주식

### [해외주식] 계좌 — `/overseas-stock/accno` (REST/POST, 4 TR)
해외주식 계좌별 거래내역 및 잔고 등 계좌에 관련된 서비스를 확인할 수 있습니다.
`COSAQ00102`, `COSAQ01400`, `COSOQ00201`, `COSOQ02701`

### [해외주식] 시세 — `/overseas-stock/market-data` (REST/POST, 9 TR)
해외주식 종목별 시세 및 차트 등 시세관련 데이터를 확인할 수 있습니다.
`g3101`, `g3102`, `g3104`, `g3106`, `g3190`, `g3111`, `g3112`, `g3116`, `g3117`

### [해외주식] 주문 — `/overseas-stock/order` (REST/POST, 4 TR)
해외주식 주문서비스를 확인할 수 있습니다
`COSAT00301`, `COSAT00311`, `COSAT00400`, `COSMT00300`

### [해외주식] 차트 — `/overseas-stock/chart` (REST/POST, 4 TR)
해외주식 기간별 차트를 확인할 수 있습니다.
`g3103`, `g3202`, `g3203`, `g3204`

### [해외주식] 실시간 시세 — `/websocket/overseas-stock` (WebSocket/POST, 7 TR)
해외주식 주문현황 및 시세정보를  실시간으로 확인할 수 있습니다.
`AS0`, `AS1`, `AS2`, `AS3`, `AS4`, `GSC`, `GSH`


## 해외선물

### [해외선물] 계좌 — `/overseas-futureoption/accno` (REST/POST, 7 TR)
해외선물옵션 계좌별 거래내역 및 잔고 등 계좌에 관련된 서비스를 확인할 수 있습니다.
`CIDBQ01400`, `CIDBQ01500`, `CIDBQ01800`, `CIDBQ05300`, `CIDBQ03000`, `CIDEQ00800`, `CIDBQ02400`

### [해외선물] 시세 — `/overseas-futureoption/market-data` (REST/POST, 14 TR)
해외선물옵션 종목별 시세 및 차트 등
시세관련 데이터를 확인할 수 있습니다.
`o3101`, `o3104`, `o3105`, `o3106`, `o3107`, `o3116`, `o3121`, `o3123`, `o3125`, `o3126`, `o3127`, `o3128`, `o3136`, `o3137`

### [해외선물] 주문 — `/overseas-futureoption/order` (REST/POST, 3 TR)
해외선물옵션 주문서비스를 확인할 수 있습니다
`CIDBT00100`, `CIDBT00900`, `CIDBT01000`

### [해외선물] 차트 — `/overseas-futureoption/chart` (REST/POST, 4 TR)
해외선물옵션 기간별 차트를 확인할 수 있습니다.
`o3103`, `o3108`, `o3117`, `o3139`

### [해외선물] 실시간 시세 — `/websocket/overseas-futureoption` (WebSocket/POST, 7 TR)
해외선물옵션 주문현황 및 시세정보를  실시간으로 확인할 수 있습니다.
`OVC`, `OVH`, `WOC`, `WOH`, `TC1`, `TC2`, `TC3`


## 기타

### [기타] 시간조회 — `/etc/time-search` (REST/POST, 1 TR)
현재 시간조회가 가능합니다.
`t0167`

### [기타] 실시간 시세 — `/websocket/etc` (WebSocket/POST, 2 TR)
장운영정보  등 기타 정보를 실시간으로 확인할 수 있습니다.
`JIF`, `NWS`


## 실시간 시세 투자정보

### [실시간 시세 투자정보] 투자정보 — `/websocket/investinfo` (WebSocket/POST, 3 TR)
투자정보를  실시간으로 확인할 수 있습니다.
`BMT`, `MK2`, `CUR`


## 기타(인증)

### 접근토큰 발급 — `/oauth2/token` (REST/POST, 0 TR)
본인을 인증하는 확인 절차로, 접근 토큰을 부여받아 오픈 API  활용이 가능합니다.

### 접근토큰 폐기 — `/oauth2/revoke` (REST/POST, 0 TR)
발급받은 접근토큰을 더 이상  활용하지 않을 때 사용합니다.
