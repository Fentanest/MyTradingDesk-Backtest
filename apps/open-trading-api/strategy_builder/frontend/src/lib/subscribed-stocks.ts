import {
  normalizeDomesticStockCode,
  normalizeDomesticStockCodeWithPrefix,
} from "@/lib/domestic-stock-code";

export interface CandleData {
  date: string;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
  /** 진행 중(미확정) 봉. 코어엔진 `/api/candles`가 봉마다 실어 주는 표식으로,
   *  오늘 일봉이나 아직 끝나지 않은 주/월/연봉이 여기 해당한다. 확정봉만 필요한
   *  계산은 이 플래그가 true인 봉을 제외해야 한다. 없으면(레거시 경로) 확정으로 본다. */
  unsettled?: boolean;
}

export interface OrderbookLevel {
  bidPrice: number;
  bidQty: number;
  askPrice: number;
  askQty: number;
}

export interface InvestorFlowRow {
  label: string;
  netBuy: number;
  share: number;
}

export interface NewsHeadline {
  time: string;
  source: string;
  title: string;
  sentiment?: "positive" | "neutral" | "negative";
  url?: string | null;
}

export interface EventItem {
  date: string;
  title: string;
  status: "예정" | "체크" | "완료";
}

export interface PositionSummary {
  shares: number;
  avgPrice: number;
  weight: number;
  targetPrice: number;
  stopPrice: number;
  unrealizedPnL: number;
  unrealizedPnLPct: number;
}

export interface SubscribedStock {
  code: string;
  name: string;
  market: "KOSPI" | "KOSDAQ";
  sector: string;
  price: number;
  changeValue: number;
  changePct: number;
  volume: number;
  turnover: number;
  marketCap: number;
  foreignOwnership: number;
  per: number;
  pbr: number;
  roe: number;
  eps: number;
  bps: number;
  dividendYield: number;
  week52High: number;
  week52Low: number;
  beta: number;
  shortRatio: number;
  creditRatio: number;
  consensus: number;
  tags: string[];
  thesis: string[];
  risks: string[];
  headlines: NewsHeadline[];
  events: EventItem[];
  investorFlows: InvestorFlowRow[];
  orderbook: OrderbookLevel[];
  position: PositionSummary;
  candles: CandleData[];
}

export interface WatchlistEntrySeed {
  code: string;
  name: string;
  exchange: "kospi" | "kosdaq";
  exchange_name: string;
}

export interface SubscribedStockIndustryGroup {
  key: string;
  label: string;
  order: number;
}

interface BaseStockSeed {
  code: string;
  name: string;
  market: "KOSPI" | "KOSDAQ";
  sector: string;
  price: number;
  changePct: number;
  marketCapTrillion: number;
  tags: string[];
}

const baseStocks: BaseStockSeed[] = [
  { code: "A000660", name: "SK하이닉스", market: "KOSPI", sector: "반도체", price: 193400, changePct: 3.18, marketCapTrillion: 140.9, tags: ["HBM", "AI 메모리", "외국인"] },
  { code: "A005930", name: "삼성전자", market: "KOSPI", sector: "반도체", price: 80300, changePct: 1.24, marketCapTrillion: 479.4, tags: ["파운드리", "메모리", "배당"] },
  { code: "A373220", name: "LG에너지솔루션", market: "KOSPI", sector: "2차전지", price: 343500, changePct: -0.86, marketCapTrillion: 80.4, tags: ["셀 메이커", "IRA", "수주"] },
  { code: "A005380", name: "현대차", market: "KOSPI", sector: "자동차", price: 261500, changePct: 1.77, marketCapTrillion: 54.7, tags: ["SUV", "북미", "배당"] },
  { code: "A000270", name: "기아", market: "KOSPI", sector: "자동차", price: 122600, changePct: 0.93, marketCapTrillion: 48.4, tags: ["EV", "PBV", "환율"] },
  { code: "A005490", name: "POSCO홀딩스", market: "KOSPI", sector: "철강", price: 387500, changePct: -1.12, marketCapTrillion: 32.9, tags: ["리튬", "철강", "배당"] },
  { code: "A035420", name: "NAVER", market: "KOSPI", sector: "인터넷", price: 217000, changePct: 2.11, marketCapTrillion: 34.8, tags: ["광고", "커머스", "AI"] },
  { code: "A035720", name: "카카오", market: "KOSPI", sector: "인터넷", price: 49150, changePct: -0.74, marketCapTrillion: 21.9, tags: ["모빌리티", "콘텐츠", "광고"] },
  { code: "A207940", name: "삼성바이오로직스", market: "KOSPI", sector: "바이오", price: 903000, changePct: 1.56, marketCapTrillion: 64.3, tags: ["CDMO", "수주", "바이오"] },
  { code: "A068270", name: "셀트리온", market: "KOSPI", sector: "바이오", price: 187400, changePct: 0.68, marketCapTrillion: 41.7, tags: ["바이오시밀러", "미국", "합병"] },
  { code: "A051910", name: "LG화학", market: "KOSPI", sector: "화학", price: 335000, changePct: -1.41, marketCapTrillion: 23.6, tags: ["양극재", "석화", "배터리"] },
  { code: "A006400", name: "삼성SDI", market: "KOSPI", sector: "2차전지", price: 368500, changePct: 0.45, marketCapTrillion: 25.3, tags: ["원통형", "ESS", "배터리"] },
  { code: "A012450", name: "한화에어로스페이스", market: "KOSPI", sector: "방산", price: 306500, changePct: 4.02, marketCapTrillion: 15.7, tags: ["K-방산", "엔진", "수출"] },
  { code: "A267260", name: "HD현대일렉트릭", market: "KOSPI", sector: "전력기기", price: 347000, changePct: 2.48, marketCapTrillion: 12.5, tags: ["변압기", "북미 전력망", "증설"] },
  { code: "A034020", name: "두산에너빌리티", market: "KOSPI", sector: "원전", price: 21300, changePct: 1.83, marketCapTrillion: 13.8, tags: ["원전", "가스터빈", "SMR"] },
  { code: "A010120", name: "LS ELECTRIC", market: "KOSPI", sector: "전력기기", price: 226500, changePct: 2.61, marketCapTrillion: 6.8, tags: ["배전", "데이터센터", "전력"] },
  { code: "A010130", name: "고려아연", market: "KOSPI", sector: "비철금속", price: 522000, changePct: -0.39, marketCapTrillion: 10.8, tags: ["아연", "니켈", "리사이클"] },
  { code: "A003490", name: "대한항공", market: "KOSPI", sector: "항공", price: 23250, changePct: 0.72, marketCapTrillion: 8.6, tags: ["여객", "화물", "유가"] },
  { code: "A090430", name: "아모레퍼시픽", market: "KOSPI", sector: "화장품", price: 152400, changePct: -1.07, marketCapTrillion: 8.9, tags: ["중국", "면세", "리오프닝"] },
  { code: "A028260", name: "삼성물산", market: "KOSPI", sector: "지주", price: 168700, changePct: 0.91, marketCapTrillion: 31.2, tags: ["지배구조", "건설", "상사"] },
  { code: "A030200", name: "KT", market: "KOSPI", sector: "통신", price: 44100, changePct: 0.34, marketCapTrillion: 11.4, tags: ["5G", "클라우드", "배당"] },
  { code: "A017670", name: "SK텔레콤", market: "KOSPI", sector: "통신", price: 53800, changePct: 0.57, marketCapTrillion: 11.8, tags: ["AI DC", "통신", "배당"] },
  { code: "A015760", name: "한국전력", market: "KOSPI", sector: "유틸리티", price: 24500, changePct: -0.12, marketCapTrillion: 15.7, tags: ["전기요금", "원가", "정책"] },
  { code: "A329180", name: "HD현대중공업", market: "KOSPI", sector: "조선", price: 191200, changePct: 3.12, marketCapTrillion: 17.1, tags: ["LNG선", "엔진", "수주"] },
  { code: "A352820", name: "하이브", market: "KOSPI", sector: "엔터", price: 236500, changePct: -0.61, marketCapTrillion: 9.8, tags: ["투어", "플랫폼", "아티스트"] },
  { code: "A035900", name: "JYP Ent.", market: "KOSDAQ", sector: "엔터", price: 72900, changePct: 1.44, marketCapTrillion: 2.6, tags: ["앨범", "투어", "신인"] },
  { code: "A247540", name: "에코프로비엠", market: "KOSDAQ", sector: "2차전지", price: 202500, changePct: -1.85, marketCapTrillion: 19.7, tags: ["양극재", "유럽", "가동률"] },
  { code: "A086520", name: "에코프로", market: "KOSDAQ", sector: "2차전지", price: 112800, changePct: -0.94, marketCapTrillion: 15.0, tags: ["지주", "전구체", "양극재"] },
  { code: "A196170", name: "알테오젠", market: "KOSDAQ", sector: "바이오", price: 287500, changePct: 4.26, marketCapTrillion: 15.3, tags: ["ADC", "플랫폼", "기술이전"] },
  { code: "A028300", name: "HLB", market: "KOSDAQ", sector: "바이오", price: 72500, changePct: -2.21, marketCapTrillion: 9.4, tags: ["신약", "FDA", "임상"] },
  { code: "A263750", name: "펄어비스", market: "KOSDAQ", sector: "게임", price: 45500, changePct: 1.12, marketCapTrillion: 2.9, tags: ["붉은사막", "콘솔", "출시"] },
  { code: "A259960", name: "크래프톤", market: "KOSPI", sector: "게임", price: 273000, changePct: 2.04, marketCapTrillion: 13.2, tags: ["PUBG", "현금흐름", "IP"] },
  { code: "A012330", name: "현대모비스", market: "KOSPI", sector: "자동차부품", price: 244000, changePct: 1.08, marketCapTrillion: 22.7, tags: ["전동화", "AS", "모듈"] },
  { code: "A009150", name: "삼성전기", market: "KOSPI", sector: "IT부품", price: 154300, changePct: 1.62, marketCapTrillion: 11.6, tags: ["MLCC", "카메라", "AI 서버"] },
  { code: "A323410", name: "카카오뱅크", market: "KOSPI", sector: "은행", price: 25450, changePct: -0.52, marketCapTrillion: 12.1, tags: ["플랫폼", "대출", "건전성"] },
  { code: "A066570", name: "LG전자", market: "KOSPI", sector: "가전", price: 107500, changePct: 0.87, marketCapTrillion: 17.6, tags: ["가전", "전장", "B2B"] },
  { code: "A010950", name: "S-Oil", market: "KOSPI", sector: "정유", price: 69800, changePct: -0.48, marketCapTrillion: 7.8, tags: ["정제마진", "유가", "배당"] },
  { code: "A042700", name: "한미반도체", market: "KOSPI", sector: "반도체장비", price: 146800, changePct: 3.57, marketCapTrillion: 14.1, tags: ["TC본더", "HBM", "증설"] },
  { code: "A079550", name: "LIG넥스원", market: "KOSPI", sector: "방산", price: 241500, changePct: 2.88, marketCapTrillion: 5.3, tags: ["유도무기", "중동", "수주"] },
  { code: "A064350", name: "현대로템", market: "KOSPI", sector: "방산", price: 48600, changePct: 2.31, marketCapTrillion: 5.3, tags: ["K2 전차", "철도", "수출"] },
];

const newsSources = ["연합", "매경", "한경", "블룸버그", "IR"];
const newsAngles = [
  "수급 회복",
  "실적 기대",
  "밸류체인 점검",
  "외국인 매수",
  "증설 모멘텀",
  "정책 수혜",
];
const syntheticSectors = ["반도체", "인터넷", "바이오", "2차전지", "자동차", "방산", "전력기기", "게임", "화학", "플랫폼"];
const syntheticTagGroups = [
  ["실적 모멘텀", "기관 수급", "관심종목"],
  ["AI", "수출", "단기 탄력"],
  ["밸류", "리레이팅", "테마"],
  ["실적 시즌", "외국인", "돌파 시도"],
  ["성장주", "업황 회복", "회전율"],
];

function noise(seed: number) {
  const raw = Math.sin(seed * 12.9898 + seed * 78.233) * 43758.5453;
  return raw - Math.floor(raw);
}

function symbolHash(value: string) {
  let hash = 0;
  for (let index = 0; index < value.length; index += 1) {
    hash = (hash * 31 + value.charCodeAt(index)) >>> 0;
  }
  return hash;
}

function roundPrice(value: number) {
  return Math.max(100, Math.round(value / 10) * 10);
}

function getTickSize(price: number) {
  if (price < 2000) return 1;
  if (price < 5000) return 5;
  if (price < 20000) return 10;
  if (price < 50000) return 50;
  if (price < 200000) return 100;
  if (price < 500000) return 500;
  return 1000;
}

function formatDateLabel(daysBack: number) {
  const date = new Date(Date.UTC(2026, 4, 15));
  let skipped = 0;
  while (skipped < daysBack) {
    date.setUTCDate(date.getUTCDate() - 1);
    const day = date.getUTCDay();
    if (day !== 0 && day !== 6) {
      skipped += 1;
    }
  }
  const month = `${date.getUTCMonth() + 1}`.padStart(2, "0");
  const day = `${date.getUTCDate()}`.padStart(2, "0");
  return `${month}.${day}`;
}

function buildCandles(referencePrice: number, index: number, changePct: number) {
  const candles: CandleData[] = [];
  const sessions = 260;
  let close = referencePrice * (0.8 + noise(index + 1) * 0.18);
  let volumeBase = 400000 + index * 45000;

  for (let cursor = 0; cursor < sessions; cursor += 1) {
    const drift = ((cursor / sessions) - 0.45) * referencePrice * 0.0023 * Math.sign(changePct || 1);
    const swing = (noise((index + 1) * 100 + cursor) - 0.5) * referencePrice * 0.03;
    const open = close;
    close = Math.max(referencePrice * 0.48, open + drift + swing * 0.28);
    const high = Math.max(open, close) * (1 + 0.004 + noise(index * 7 + cursor) * 0.018);
    const low = Math.min(open, close) * (1 - 0.004 - noise(index * 11 + cursor) * 0.015);
    const volume = Math.max(
      100000,
      Math.round(volumeBase * (0.8 + noise(index * 13 + cursor) * 0.9) * (1 + Math.abs(changePct) * 0.06)),
    );

    candles.push({
      date: formatDateLabel(sessions - cursor - 1),
      open: roundPrice(open),
      high: roundPrice(high),
      low: roundPrice(low),
      close: roundPrice(close),
      volume,
    });

    volumeBase *= 0.998 + noise(index * 17 + cursor) * 0.006;
  }

  const lastClose = candles.at(-1)?.close ?? referencePrice;
  const ratio = referencePrice / lastClose;

  for (const candle of candles) {
    candle.open = roundPrice(candle.open * ratio);
    candle.high = roundPrice(candle.high * ratio);
    candle.low = roundPrice(candle.low * ratio);
    candle.close = roundPrice(candle.close * ratio);
  }

  const lastIndex = candles.length - 1;
  const previousClose = referencePrice / (1 + changePct / 100);
  const latestVolume = Math.round((candles[lastIndex]?.volume ?? volumeBase) * (1.1 + Math.abs(changePct) * 0.08));

  candles[lastIndex - 1].close = roundPrice(previousClose);
  candles[lastIndex - 1].high = Math.max(candles[lastIndex - 1].high, candles[lastIndex - 1].close);
  candles[lastIndex - 1].low = Math.min(candles[lastIndex - 1].low, candles[lastIndex - 1].close);

  candles[lastIndex] = {
    ...candles[lastIndex],
    open: roundPrice(previousClose * (1 - changePct / 340)),
    high: roundPrice(referencePrice * (1 + 0.006 + Math.abs(changePct) * 0.002)),
    low: roundPrice(referencePrice * (1 - 0.008 - Math.abs(changePct) * 0.0016)),
    close: roundPrice(referencePrice),
    volume: latestVolume,
  };

  return candles;
}

function buildOrderbook(price: number, index: number) {
  const tick = getTickSize(price);
  return Array.from({ length: 8 }, (_, level) => {
    const distance = tick * (level + 1);
    return {
      bidPrice: price - distance,
      askPrice: price + distance,
      bidQty: Math.round((11 - level) * (1200 + noise(index * 19 + level) * 2200)),
      askQty: Math.round((11 - level) * (1100 + noise(index * 23 + level) * 2100)),
    };
  }).reverse();
}

function buildInvestorFlows(index: number) {
  const labels = ["외국인", "기관", "개인", "연기금", "투신"];
  return labels.map((label, rowIndex) => {
    const netBuy = Math.round((noise(index * 31 + rowIndex) - 0.42) * 18000) * 1000000;
    return {
      label,
      netBuy,
      share: Number((8 + noise(index * 37 + rowIndex) * 24).toFixed(1)),
    };
  });
}

function buildHeadlines(seed: BaseStockSeed, index: number) {
  return Array.from({ length: 8 }, (_, itemIndex) => {
    const hour = 8 + Math.floor(itemIndex / 2) * 2;
    const source = newsSources[(index + itemIndex) % newsSources.length];
    const angle = newsAngles[(index + itemIndex) % newsAngles.length];
    const sentimentSeed = noise(index * 41 + itemIndex);
    return {
      time: `${`${hour}`.padStart(2, "0")}:${itemIndex % 2 === 0 ? "10" : "40"}`,
      source,
      title: `${seed.name}, ${angle} 반영되며 ${seed.sector} 업종 내 비교우위 부각`,
      sentiment: sentimentSeed > 0.64 ? "positive" : sentimentSeed < 0.28 ? "negative" : "neutral",
      url: null,
    } satisfies NewsHeadline;
  });
}

function buildEvents(seed: BaseStockSeed, index: number) {
  const upcomingMonth = `${(index % 6) + 5}`.padStart(2, "0");
  return [
    { date: `${upcomingMonth}.19`, title: "실적 업데이트", status: "예정" },
    { date: `${upcomingMonth}.24`, title: "수급 체크포인트", status: "체크" },
    { date: `${upcomingMonth}.30`, title: `${seed.sector} 업종 일정`, status: "완료" },
  ] satisfies EventItem[];
}

function buildThesis(seed: BaseStockSeed, index: number) {
  return [
    `${seed.sector} 업종 내 이익 추정치 개선 속도가 상위권입니다.`,
    `${seed.tags[0]} 중심 모멘텀이 유지되면 밸류에이션 재평가 여지가 있습니다.`,
    `최근 20거래일 기준 거래대금 회복이 확인돼 추세 지속 여부를 보기 좋습니다.`,
    `기관/외국인 수급이 같은 방향으로 붙을 때 탄력이 커지는 패턴입니다.`,
  ].slice(0, 3 + (index % 2));
}

function buildRisks(seed: BaseStockSeed, index: number) {
  return [
    `${seed.tags.at(-1) ?? seed.sector} 관련 기대가 이미 일부 선반영돼 단기 변동성이 큽니다.`,
    `실적 발표 전후로 거래량이 급변할 수 있어 기준 손절가 관리가 필요합니다.`,
    `업종 전반 센티먼트 약화 시 개별 종목 강세가 오래 유지되지 않을 수 있습니다.`,
  ].slice(0, 2 + (index % 2));
}

function buildPosition(price: number, changePct: number, index: number): PositionSummary {
  const shares = 8 + (index % 7) * 3;
  const avgPrice = roundPrice(price * (0.93 + noise(index * 43) * 0.08));
  const unrealizedPnL = (price - avgPrice) * shares;
  return {
    shares,
    avgPrice,
    weight: Number((1.6 + noise(index * 47) * 5.4).toFixed(1)),
    targetPrice: roundPrice(price * (1.06 + Math.abs(changePct) * 0.01)),
    stopPrice: roundPrice(price * (0.94 - Math.abs(changePct) * 0.004)),
    unrealizedPnL,
    unrealizedPnLPct: Number((((price - avgPrice) / avgPrice) * 100).toFixed(2)),
  };
}

function buildSubscribedStock(seed: BaseStockSeed, index: number): SubscribedStock {
  const changeValue = seed.price - seed.price / (1 + seed.changePct / 100);
  const volume = Math.round((900000 + index * 110000) * (1 + Math.abs(seed.changePct) * 0.14));
  const turnover = seed.price * volume;
  const marketCap = Math.round(seed.marketCapTrillion * 1_000_000_000_000);
  const per = Number.NaN;
  const pbr = Number.NaN;
  const roe = Number.NaN;
  const dividendYield = Number.NaN;
  const foreignOwnership = Number.NaN;
  const beta = Number.NaN;
  const shortRatio = Number((0.1 + noise(index * 79) * 3.2).toFixed(2));
  const creditRatio = Number.NaN;
  const eps = Number.NaN;
  const bps = Number.NaN;
  const week52High = roundPrice(seed.price * (1.08 + noise(index * 89) * 0.24));
  const week52Low = roundPrice(seed.price * (0.62 + noise(index * 97) * 0.16));
  const candles = buildCandles(seed.price, index, seed.changePct);
  const consensus = Number((3.1 + noise(index * 101) * 1.7).toFixed(1));

  return {
    code: seed.code,
    name: seed.name,
    market: seed.market,
    sector: seed.sector,
    price: seed.price,
    changeValue: Number(changeValue.toFixed(0)),
    changePct: seed.changePct,
    volume,
    turnover,
    marketCap,
    foreignOwnership,
    per,
    pbr,
    roe,
    eps,
    bps,
    dividendYield,
    week52High,
    week52Low,
    beta,
    shortRatio,
    creditRatio,
    consensus,
    tags: seed.tags,
    thesis: buildThesis(seed, index),
    risks: buildRisks(seed, index),
    headlines: buildHeadlines(seed, index),
    events: buildEvents(seed, index),
    investorFlows: buildInvestorFlows(index),
    orderbook: buildOrderbook(seed.price, index),
    position: buildPosition(seed.price, seed.changePct, index),
    candles,
  };
}

function buildSyntheticSeed(entry: WatchlistEntrySeed): BaseStockSeed {
  const code = normalizeDomesticStockCode(entry.code);
  const hash = symbolHash(`${code}:${entry.name}:${entry.exchange}`);
  const market = entry.exchange === "kosdaq" ? "KOSDAQ" : "KOSPI";
  const sector = syntheticSectors[hash % syntheticSectors.length];
  const tags = syntheticTagGroups[hash % syntheticTagGroups.length];
  const price = roundPrice(9000 + Math.round(noise(hash + 11) * 380000));
  const changePct = Number((((noise(hash + 29) - 0.5) * 7.2)).toFixed(2));
  const marketCapTrillion = Number((0.9 + noise(hash + 47) * 42).toFixed(1));

  return {
    code: normalizeDomesticStockCodeWithPrefix(code),
    name: entry.name,
    market,
    sector,
    price,
    changePct,
    marketCapTrillion,
    tags,
  };
}

export const SUBSCRIBED_STOCKS: SubscribedStock[] = baseStocks.map((seed, index) => {
  return buildSubscribedStock(seed, index);
});

export const DEFAULT_WATCHLIST_ENTRIES: WatchlistEntrySeed[] = baseStocks.map((seed) => ({
  code: seed.code,
  name: seed.name,
  exchange: seed.market === "KOSDAQ" ? "kosdaq" : "kospi",
  exchange_name: seed.market,
}));

const subscribedStockMap = new Map(SUBSCRIBED_STOCKS.map((stock) => [stock.code, stock]));

export function buildSubscribedStockFromEntry(entry: WatchlistEntrySeed, index: number): SubscribedStock {
  const normalizedCode = normalizeDomesticStockCodeWithPrefix(entry.code);
  const existing = subscribedStockMap.get(normalizedCode);
  if (existing) {
    return existing;
  }
  return buildSubscribedStock(buildSyntheticSeed({
    ...entry,
    code: normalizedCode,
  }), index);
}

export function getSubscribedStockIndustryGroup(sector: string): SubscribedStockIndustryGroup {
  const normalized = sector.trim();

  if (normalized === "반도체" || normalized === "반도체장비" || normalized === "IT부품") {
    return { key: "semiconductor", label: "반도체", order: 0 };
  }
  if (normalized === "2차전지" || normalized === "화학" || normalized === "비철금속") {
    return { key: "battery", label: "2차전지", order: 1 };
  }
  if (normalized === "자동차" || normalized === "자동차부품") {
    return { key: "auto", label: "자동차", order: 2 };
  }
  if (normalized === "철강") {
    return { key: "steel", label: "철강", order: 3 };
  }
  if (normalized === "바이오") {
    return { key: "bio", label: "바이오", order: 4 };
  }
  if (normalized === "인터넷" || normalized === "게임" || normalized === "엔터") {
    return { key: "platform-content", label: "플랫폼·콘텐츠", order: 5 };
  }
  if (normalized === "방산" || normalized === "조선" || normalized === "항공") {
    return { key: "industrial", label: "산업재", order: 6 };
  }
  if (normalized === "전력기기" || normalized === "원전" || normalized === "유틸리티" || normalized === "정유") {
    return { key: "energy", label: "전력·에너지", order: 7 };
  }
  if (normalized === "은행" || normalized === "통신" || normalized === "지주") {
    return { key: "finance-defensive", label: "금융·통신", order: 8 };
  }
  if (normalized === "가전" || normalized === "화장품") {
    return { key: "consumer", label: "소비재", order: 9 };
  }

  return {
    key: normalized || "other",
    label: normalized || "기타",
    order: 10,
  };
}
