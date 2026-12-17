/** 수집 현황 화면의 표시 전용 변환. 내부 식별자를 사람이 읽는 말로 바꾸고 원본 값은 바꾸지 않는다. */
import { statusTimestamp } from "../display";

/** `kr-equity-2026-11-02-1793617800003` → `국장 11/02 수집`. 읽을 수 없으면 일반 이름을 쓴다. */
export function campaignLabel(id: unknown): string {
  if (typeof id !== "string") return "수집 기록";
  const match = /^(kr|us)[-_][a-z0-9_]+?-(\d{4})-(\d{2})-(\d{2})(?:-|$)/i.exec(id);
  if (!match) return "수집 기록";
  return `${match[1].toLowerCase() === "kr" ? "국장" : "미장"} ${match[3]}/${match[4]} 수집`;
}

/** KST 기준 짧은 시각 `11/02 22:04`. 시각이 없으면 대체 문구. */
export function shortTime(value: unknown, fallback = "기록 없음"): string {
  const full = statusTimestamp(value, "");
  const match = /^\d{4}-(\d{2})-(\d{2}) (\d{2}:\d{2}):\d{2} KST$/.exec(full);
  return match ? `${match[1]}/${match[2]} ${match[3]}` : fallback;
}

/** `2026-11-02` → `11/02`. 형식이 다르면 원문. */
export function shortDate(value: unknown, fallback = "—"): string {
  if (typeof value !== "string" || !value) return fallback;
  const match = /^\d{4}-(\d{2})-(\d{2})$/.exec(value);
  return match ? `${match[1]}/${match[2]}` : value;
}

/** 증권사별 시도 횟수를 한 줄로. */
export function attemptsText(attempts: unknown, owner?: unknown): string {
  const a = (attempts ?? {}) as Record<string, unknown>;
  const ls = `LS 증권 ${String(a.ls ?? "—")}회`;
  if ((owner === "us_incremental" || owner === "us_period_incremental") && a.kis === 0) return ls;
  return `${ls} · 한국투자 ${String(a.kis ?? "—")}회`;
}


/** Machine bucket prefixes are redundant beside the period column. */
export function bucketLabel(value: unknown): string {
  return typeof value === "string" ? value.replace(/^(D|W|M|Y):/, "") : "구간 미확인";
}
const usIndexNames = new Map([
  ["SPI@SPX", "S&P 500"],
  ["NAS@IXIC", "NASDAQ Composite"],
  ["DJI@DJI", "Dow Jones Industrial Average"],
]);

export function indexName(asset: unknown, code: string): string {
  if (!String(asset).includes("index")) return "";
  if (asset === "index_us") return usIndexNames.get(code) ?? "지수명 미확인";
  return ({ "001": "코스피 지수", "0001": "코스피 지수", "301": "코스닥 지수", "1001": "코스닥 지수", "101": "코스피200 지수", "2001": "코스피200 지수" } as Record<string,string>)[code] ?? "지수명 미확인";
}

/** Native campaign errors are distinct from historical U10 candidate failures. */
const nativeFailureReasons: Record<string, string> = {
    basis_mismatch: "기존 봉과 새 공급자 봉의 가격 기준이 달라 저장을 보류했습니다.",
    generation_busy: "다른 저장 처리가 진행 중이어서 다음 시도를 기다립니다.",
    storage_pending: "저장소가 점유 중이어서 받은 자료의 저장을 잠시 보류했습니다.",
    provider_transient: "공급자 응답을 받지 못해 다시 수집해야 합니다.",
    provider_response_invalid: "공급자가 필요한 봉 자료를 보내지 않았습니다.",
    provider_empty: "증권사 응답에 수집할 봉이 없었습니다.",
    nonpositive_price: "공급된 봉에 0 이하 가격이 있어 저장하지 않았습니다.",
    supply_unavailable: "증권사가 해당 구간의 봉을 제공하지 않습니다.",
    retry_exhausted: "이번 수집에서 허용된 재시도 횟수를 모두 사용했습니다.",
    provider_global: "증권사 연결 또는 응답 오류로 수집을 중단했습니다.",
    credential_unavailable: "수집에 사용할 증권사 인증 정보를 확인하지 못했습니다.",
    recovery_conflict: "저장 기록이 서로 일치하지 않아 복구를 보류했습니다.",
    fallback_unsupported: "이전 수집 기록에서 보충 조회가 지원되지 않아 해당 봉을 받지 못했습니다.",
    missing_terminal: "이번 수집 시도가 끝났으며 해당 봉을 받지 못했습니다.",
    integrity_rejected: "봉의 가격·거래량이 저장 조건에 맞지 않아 저장하지 않았습니다.",
    label_unverified: "봉의 시각 기준을 확인하지 못해 저장을 보류했습니다.",
    target_removed: "현재 수집 대상에서 빠져 수집을 중단했습니다.",
    boundary_wait_calendar: "공식 거래일·기간 닫힘을 확인할 수 없어 기다립니다.",
    period_missing: "조회한 범위에 필요한 기간봉이 없습니다.",
    collectors_paused_or_maintenance: "수집 일시 정지 또는 점검 중입니다.",
    core_engine_shutting_down: "서버가 종료 중입니다.",
};

export function nativeFailureReason(value: unknown): string {
  if (value === null || value === "") return "기록된 수집 오류가 없습니다.";
  return typeof value !== "string" ? "수집 오류 기록을 확인하지 못했습니다." : nativeFailureReasons[value] ?? "수집을 마치지 못했습니다. 상세 원인은 기록되지 않았습니다.";
}

/** BT #161: failed manual runs also use the #150 reimport link contract. */
export function basisReimportHref(item: { venue: string; period: string; symbol: string }): string {
  const query = new URLSearchParams({ venue: item.venue, period: item.period, code: item.symbol });
  return `/markets/candle-reimport?${query.toString()}`;
}
