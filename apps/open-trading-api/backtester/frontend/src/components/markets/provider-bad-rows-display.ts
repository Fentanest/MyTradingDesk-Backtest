/** 오류 봉 표시 전용 도우미. CSS·컴포넌트 import 없이 단위 시험에서도 쓴다. */
import type { PublicItem } from "@/lib/api/provider-bad-rows";

export const FIELD_LABEL: Record<string, string> = {
  open: "시가", high: "고가", low: "저가", close: "종가", volume: "거래량",
  // KIS 원문 필드 이름(예: stck_oprc)은 표시용으로만 한국어 이름에 매핑한다. 원문 JSON은 그대로 둔다.
  stck_oprc: "시가", stck_hgpr: "고가", stck_lwpr: "저가", stck_clpr: "종가", stck_prpr: "현재가",
  acml_vol: "거래량", cntg_vol: "거래량",
};
export const KIND_LABEL: Record<string, string> = {
  nonpositive_timestamp: "시각 오류", timestamp_not_strictly_increasing: "시각 순서 오류", nonfinite_price: "가격 숫자 아님", nonpositive_price: "가격 0 이하",
  nonfinite_volume: "거래량 숫자 아님", negative_volume: "거래량 음수", ohlc_outside_range: "고가·저가 범위 위반",
};
export const fmt = (v: number | null) => v === null ? "해석 불가" : v.toLocaleString("ko-KR", { maximumFractionDigits: 6 });
const kindText = (k: string) => KIND_LABEL[k] ?? "기타 오류";

/** Human summary such as `고가 504가 시가 4,700보다 낮음`. Only describes what the typed fields prove. */
export function problemText(item: PublicItem): string {
  const p = item.parsed_ohlcv;
  if (item.violation_kinds.includes("ohlc_outside_range") && p.high !== null && p.open !== null && p.close !== null && p.low !== null) {
    const others = [["시가", p.open], ["종가", p.close], ["저가", p.low]] as const;
    const top = others.reduce((a, b) => b[1] > a[1] ? b : a);
    if (p.high < top[1]) return `고가 ${fmt(p.high)}가 ${top[0]} ${fmt(top[1])}보다 낮음`;
    const lows = [["시가", p.open], ["종가", p.close], ["고가", p.high]] as const;
    const bottom = lows.reduce((a, b) => b[1] < a[1] ? b : a);
    if (p.low > bottom[1]) return `저가 ${fmt(p.low)}가 ${bottom[0]} ${fmt(bottom[1])}보다 높음`;
  }
  const fields = item.problem_fields.map(f => FIELD_LABEL[f] ?? FIELD_LABEL[f.toLowerCase()] ?? f).join("·");
  return [item.violation_kinds.map(kindText).join(", "), fields && `(${fields})`].filter(Boolean).join(" ");
}
