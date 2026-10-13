/** 투자자 집계 · 국민연금 보드 목업. 구조는 실제 페이지를 따르고 값만 가짜다. */

function seeded(seed0: number) {
  let seed = seed0;
  return () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
}

const NAMES: [string, string][] = [
  ["000660", "SK하이닉스"], ["005930", "삼성전자"], ["042700", "한미반도체"],
  ["373220", "LG에너지솔루션"], ["000270", "기아"], ["035420", "NAVER"],
  ["207940", "삼성바이오로직스"], ["105560", "KB금융"], ["005380", "현대차"],
  ["068270", "셀트리온"], ["012330", "현대모비스"], ["051910", "LG화학"],
  ["006400", "삼성SDI"], ["035720", "카카오"], ["028260", "삼성물산"],
  ["066570", "LG전자"], ["003670", "포스코퓨처엠"], ["096770", "SK이노베이션"],
];

/** 0440 은 코스피/코스닥/코스피200 전체 종목이라 행이 많다. */
const WIDE_NAMES: [string, string][] = Array.from({ length: 120 }, (_, i) => {
  const [c, n] = NAMES[i % NAMES.length];
  return i < NAMES.length ? [c, n] : [String(100000 + i * 37).slice(0, 6), `${n} ${Math.floor(i / NAMES.length) + 1}`];
});

function makeAggRows(seed: number, sign: 1 | -1) {
  const rnd = seeded(seed);
  return WIDE_NAMES.map(([code, name]) => ({
    code, name,
    price: Math.round((30_000 + rnd() * 1_600_000) / 100) * 100,
    rate: Number(((rnd() - 0.5) * 12).toFixed(2)),
    foreign: Math.round(sign * rnd() * 1_800_000),
    institution: Math.round(sign * rnd() * 900_000),
    prevDiff: Math.round((rnd() - 0.5) * 40_000),
    volume: Math.round(200_000 + rnd() * 9_000_000),
    cumVolume: Math.round(2_000_000 + rnd() * 40_000_000),
    netAmount: Math.round(sign * rnd() * 82_000),
  })).sort((a, b) => (sign > 0 ? b.foreign - a.foreign : a.foreign - b.foreign));
}

export const AGG_0440 = {
	순매수상위: makeAggRows(4401, 1),
	순매도상위: makeAggRows(4402, -1),
};

/** 0441 기관 구분 — 실제 페이지와 동일한 7종. */
export const AGG_0441_COLUMNS = [
  "기관계", "투신", "연기금", "보험/기타금융", "은행", "국가지방", "기타",
];

function make0441(seed: number, sign: 1 | -1) {
  const rnd = seeded(seed);
  return WIDE_NAMES.slice(0, 30).map(([code, name]) => {
    const inst = Math.round(sign * rnd() * 620_000);
    const part = (w: number) => Math.round(inst * w + (rnd() - 0.5) * 12_000);
    return {
      code, name,
      values: [inst, part(0.24), part(0.38), part(0.09), part(0.06), part(0.03), part(0.02)],
    };
  });
}

export const AGG_0441 = { 순매수상위: make0441(4411, 1), 순매도상위: make0441(4412, -1) };

/** 조회 범위 — 실제 페이지의 코스피 전체 / 코스닥 전체 / 코스피200. */
export const AGG_SCOPES = ["코스피 전체", "코스닥 전체", "코스피200"] as const;
/** 기준 — 수량 / 금액. */
export const AGG_BASIS = ["수량", "금액"] as const;

/** 시장 전체 순매수(억원) 폴백 — 실응답(FHPTJ04040000) 주체 구성과 동일하게
 * 개인+외국인+기관계+기타 = 0, 기관계 = 세부 7종 합이 되도록 값을 맞췄다.
 * sub: 기관계 세부 주체(카드에서 한 단계 낮춰 그린다). */
export const AGG_INVESTOR_TOTALS: { label: string; value: number; sub?: boolean }[] = [
  { label: "개인", value: 8_120 },
  { label: "외국인", value: -12_180 },
  { label: "기관계", value: 3_940 },
  { label: "금융투자", value: -1_210, sub: true },
  { label: "투자신탁", value: -880, sub: true },
  { label: "사모펀드", value: 640, sub: true },
  { label: "은행", value: -160, sub: true },
  { label: "보험", value: 310, sub: true },
  { label: "종금", value: 1_120, sub: true },
  { label: "연기금", value: 4_120, sub: true },
  { label: "기타", value: 120 },
];

const npsRnd = seeded(20260729);
export const NPS_HOLDINGS = WIDE_NAMES.slice(0, 64).map(([code, name]) => {
  const shares = Math.round(1_000_000 + npsRnd() * 60_000_000);
  const stake = Number((5 + npsRnd() * 6).toFixed(2));
  const deltaShares = Math.round((npsRnd() - 0.5) * 2_400_000);
  const price = Math.round((20_000 + npsRnd() * 900_000) / 100) * 100;
  return {
    code, name, shares, stake, deltaShares,
    deltaStake: Number(((npsRnd() - 0.5) * 0.9).toFixed(2)),
    price,
    rate: Number(((npsRnd() - 0.5) * 10).toFixed(2)),
    value: `${(npsRnd() * 12 + 0.4).toFixed(1)}조`,
    weight: Number((npsRnd() * 9 + 0.3).toFixed(1)),
    purpose: npsRnd() > 0.85 ? "경영참가" : "단순투자",
    reportKind: npsRnd() > 0.7 ? "변동보고" : "신규보고",
    reportedAt: "2026-07-24",
    firstReportedAt: "2019-01-02",
  };
});

/** 메타 카드 — "보유 종목수"는 실제 렌더 행수(NPS_HOLDINGS.length)에서 파생한다.
 * 예전엔 "18"로 하드코딩돼 64행 렌더와 어긋났다. */
export const NPS_META = [
  { label: "데이터 기준일", value: "2026-07-28" },
  { label: "데이터 시작일", value: "2019-01-02" },
  { label: "가장 최근 변동일", value: "2026-07-24" },
  { label: "대량보유 기준", value: "5% 이상" },
  { label: "근사 평가총액", value: "142조 8,400억" },
  { label: "보유 종목수", value: `${NPS_HOLDINGS.length}` },
];

/** 브리핑도 실제처럼 여러 건 — 5건짜리로는 "브리핑"이 안 된다. */
const briefRnd = seeded(9911);
export const NPS_BRIEFING_FULL = WIDE_NAMES.slice(0, 24).map(([code, name], i) => ({
  date: `07-${String(28 - (i % 20)).padStart(2, "0")}`,
  code, name,
  reason: briefRnd() > 0.8 ? "목적변경" : "단순 취득/처분",
  deltaStake: Number(((briefRnd() - 0.5) * 1.4).toFixed(2)),
  deltaShares: Math.round((briefRnd() - 0.5) * 3_200_000),
  stake: Number((5 + briefRnd() * 6).toFixed(2)),
  reportKind: briefRnd() > 0.6 ? "변동보고" : "신규보고",
}));
