# D14 검수 관찰 보완 — lookback 1의 첫 준비 시점

대상은 main `4d540e19`에 병합된 MACD divergence의 정확한 `lookback_bars=1` 수리다. 기본 fast12/slow26/signal9/pivot_span3을 기준으로 한다. 아래 index는 0부터 센다.

| 엔진 | 수리 전 L=1 | 수리 뒤 정확한 L=1 |
|---|---|---|
| Native | lookback<2를 거절해 전 구간 값 없음 | index0~24는 값 없음, index25부터 bull/bear=0 |
| LEAN | L을2로 올려 첫 준비 index26(27번째 봉) | 첫 준비 index25(26번째 봉), bull/bear=0 |

따라서 **LEAN의 L=1 첫 준비도 index26→25로 한 봉 빨라진다.** 이 결과 영향을 Native의 영구 미준비 해소와 별도로 기록한다. `==0` 조건은 LEAN에서 한 봉 먼저 참이 될 수 있고, Native에서는 준비 뒤부터 참이 될 수 있다. L=1에는 두 pivot이 없어 `>0` 다이버전스 신호는 나지 않는다. 준비 전 값을0으로 내보내지는 않는다.

공용 요구식에서 E=max(fast,slow)−1=25다. L1은 max(2×span+1,L+E)=max(7,26)=26봉으로 첫 준비 index25이며, 종전 LEAN의 상향된 L2는27봉/index26이었다. 독립 검수는 L1/L2·하락 양성·2S+1 경계를 대조했고 L≥2 값 불변을 확인했다.

정본 입력과 값 표는 [MACD C1 계약](../../../contracts/strategy/macd-divergence-c1.json)에 있다. 이 보완은 문서만 바꾸며 지표·생성기·검증기·화면 메타를 변경하지 않는다. 화면 lookback 최소4와 엔진 최소1의 별도 제한은 그대로 남는다.

서명: Codx
