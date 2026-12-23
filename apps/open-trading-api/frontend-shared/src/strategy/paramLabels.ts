// Korean labels + short hints for indicator parameter names, shown as the sub-title of
// each input in the node editor so the user knows what to enter. Many param names are
// shared across indicators (period, fast, slow, ...), so a single dictionary covers
// most; unknown names fall back to a humanized form.

export interface ParamLabel {
  label: string;
  hint?: string;
}

export const PARAM_LABELS_KO: Record<string, ParamLabel> = {
  period: { label: "기간", hint: "지표 계산에 쓸 봉 개수" },
  fast: { label: "빠른 기간", hint: "단기(빠른) 이동평균 봉 수" },
  slow: { label: "느린 기간", hint: "장기(느린) 이동평균 봉 수" },
  signal: { label: "시그널 기간", hint: "시그널선 평활 봉 수" },
  signal_period: { label: "시그널 기간", hint: "시그널선 평활 봉 수" },
  ema_period: { label: "EMA 기간", hint: "지수이동평균 봉 수" },
  wma: { label: "WMA 기간", hint: "가중이동평균 봉 수" },
  trend_period: { label: "추세 기간", hint: "추세 판단용 이동평균 봉 수" },
  rsi_period: { label: "RSI 기간", hint: "RSI 계산 봉 수(보통 14)" },
  stoch_period: { label: "스토캐스틱 기간", hint: "스토캐스틱 %K 계산 봉 수" },
  k_period: { label: "%K 기간", hint: "스토캐스틱 %K 봉 수" },
  d_period: { label: "%D 기간", hint: "%K를 평활하는 시그널 봉 수" },
  atr_period: { label: "ATR 기간", hint: "변동성(ATR) 계산 봉 수" },
  atr_long_period: { label: "장기 ATR 기간", hint: "장기 변동성 비교용 ATR 봉 수" },
  multiplier: { label: "배수", hint: "ATR/밴드 폭 배수" },
  std: { label: "표준편차 배수", hint: "볼린저 밴드 σ 배수(보통 2)" },
  sigma: { label: "가우시안 폭 (σ)", hint: "ALMA 가우시안 가중치 분포 폭 (기본 6)" },
  width: { label: "폭", hint: "밴드/채널 폭" },
  scale: { label: "스케일", hint: "값 배율" },
  lookback_bars: { label: "되돌아볼 봉 수(N)", hint: "최고·최저가를 찾을 직전 봉 개수. 예: 20=최근 20봉" },
  offset_bars: { label: "오프셋 봉", hint: "기준에서 뺄 최근 봉 수. 1=형성 중 현재봉 제외(=직전 N봉만)" },
  offset: { label: "가중 중심 (offset)", hint: "ALMA 최근값 치우침 정도 (0~1, 기본 0.85)" },
  window_bars: { label: "윈도우 봉 수", hint: "계산 구간 봉 수" },
  baseline_window_bars: { label: "기준 윈도우 봉 수", hint: "비교 기준 구간 봉 수" },
  group_bars: { label: "묶음 봉 수", hint: "상위 타임프레임으로 묶을 봉 수" },
  sum_period: { label: "합산 기간", hint: "누적 합산 봉 수" },
  up_period: { label: "상승 기간", hint: "상승 계산 봉 수" },
  down_period: { label: "하락 기간", hint: "하락 계산 봉 수" },
  short_period: { label: "단기 기간", hint: "단기 비교 봉 수" },
  long_period: { label: "장기 기간", hint: "장기 비교 봉 수" },
  short_roc: { label: "단기 ROC 기간", hint: "단기 변화율 봉 수" },
  long_roc: { label: "장기 ROC 기간", hint: "장기 변화율 봉 수" },
  roc1: { label: "ROC 기간 1", hint: "변화율 구간 1(가장 짧음)" },
  roc2: { label: "ROC 기간 2", hint: "변화율 구간 2" },
  roc3: { label: "ROC 기간 3", hint: "변화율 구간 3" },
  roc4: { label: "ROC 기간 4", hint: "변화율 구간 4(가장 김)" },
  period1: { label: "기간 1", hint: "구간 1 봉 수" },
  period2: { label: "기간 2", hint: "구간 2 봉 수" },
  period3: { label: "기간 3", hint: "구간 3 봉 수" },
  cycle: { label: "사이클", hint: "사이클 봉 수" },
  slope_lookback: { label: "기울기 구간", hint: "기울기를 잴 봉 수" },
  regime_lookback: { label: "레짐 구간", hint: "레짐(국면) 판정 봉 수" },
  bull_floor: { label: "강세 기준선", hint: "강세 레짐으로 보는 RSI 하한" },
  bear_ceiling: { label: "약세 상한선", hint: "약세 레짐으로 보는 RSI 상한" },
  overheat_rsi: { label: "과열 RSI", hint: "과열 청산으로 보는 RSI 기준" },
  pivot_span: { label: "피벗 폭", hint: "고/저점 판정 좌우 봉 수" },
  left_bars: { label: "좌측 봉 수", hint: "피벗 왼쪽 비교 봉 수" },
  right_bars: { label: "우측 봉 수", hint: "피벗 오른쪽 비교 봉 수" },
  tenkan: { label: "전환선 기간", hint: "일목 전환선(보통 9)" },
  kijun: { label: "기준선 기간", hint: "일목 기준선(보통 26)" },
  senkou_b: { label: "선행스팬B 기간", hint: "일목 선행스팬B(보통 52)" },
  af_start: { label: "가속계수 시작", hint: "Parabolic SAR 시작 AF(보통 0.02)" },
  af_step: { label: "가속계수 증가", hint: "SAR 가속 증가폭(보통 0.02)" },
  af_max: { label: "가속계수 최대", hint: "SAR 가속 상한(보통 0.2)" },
  volume_period: { label: "거래량 기간", hint: "거래량 평균 봉 수" },
  volume_factor: { label: "평활 계수 (v-factor)", hint: "T3 이동평균 반응 속도 계수 (0~1, 기본 0.7)" },
  min_volume_ratio: { label: "최소 거래량 비율", hint: "통과 최소 거래량 배수" },
  min_atr_ratio: { label: "최소 ATR 비율", hint: "통과 최소 변동성 비율" },
  min_score: { label: "최소 점수", hint: "레짐 통과 최소 점수" },
  threshold_ratio: { label: "임계 비율", hint: "판정 임계 비율" },
  direction: { label: "방향", hint: "상승/하락 방향" },
  anchor_side: { label: "기준 방향", hint: "고가/저가 등 기준 쪽" },
  anchor_percent: { label: "기준 퍼센트", hint: "기준값 대비 퍼센트" },
  opening_bars: { label: "시초 봉 수", hint: "장 시작 후 N봉(오프닝 레인지)" },
  base_trail_pct: { label: "기본 트레일 %", hint: "일반 구간 트레일링 폭(%)" },
  bull_trail_pct: { label: "강세 트레일 %", hint: "강추세 구간 트레일링 폭(%)" },
  pullback_pct: { label: "되돌림 %", hint: "고점 대비 청산 되돌림(%)" },
  rebound_pct: { label: "반등 %", hint: "재진입용 반등 기준(%)" },
  breakout_pct: { label: "돌파 상승 %", hint: "직전 최고가 대비 이 %만큼 위에서 진입(예: 1=직전고가+1%)" },
  force_exit_at_hhmm: { label: "강제 청산 시각", hint: "HH:MM, 이 시각에 청산" },
  allow_entry_after_hhmm: { label: "진입 허용 시작", hint: "HH:MM 이후 진입 허용" },
  allow_entry_before_hhmm: { label: "진입 허용 종료", hint: "HH:MM 이전까지 진입 허용" },
  allow_overnight: { label: "오버나잇 허용", hint: "1=익일 보유 허용, 0=당일 청산" },
  other_side_mode: { label: "반대편 극값 기준", hint: "고점·저점 반대편 밴드 계산 방식" },
  other_side_ratio: { label: "반대편 극값 비율", hint: "반대편 고저점 대비 비율" },
  other_side_percent: { label: "반대편 극값 퍼센트", hint: "반대편 고저점 대비 퍼센트(%)" },
  source: { label: "기준 가격", hint: "지표 계산에 쓸 가격 필드 (예: 종가)" },
  smooth_k: { label: "%K 평활 기간", hint: "스토캐스틱 %K 평활 봉 수" },
  fast_period: { label: "단기 이평 기간", hint: "단기 이동평균 봉 수" },
  slow_period: { label: "장기 이평 기간", hint: "장기 이동평균 봉 수" },
};

/** Humanize an unknown param name (snake_case -> spaced) as a last resort. */
export function humanizeParamName(name: string): string {
  return name.replace(/_/g, " ");
}

export function paramLabelKo(name: string): ParamLabel {
  return PARAM_LABELS_KO[name] ?? { label: humanizeParamName(name) };
}
