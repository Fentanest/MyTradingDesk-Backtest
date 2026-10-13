"use client";

/**
 * 지수·업종 워크벤치. 6개 대표 지수의 배치 시세와 선택 업종만 조회하며,
 * 당일 분봉/기간봉·캔들/라인·SMA·거래량·수평선·다중 오버레이를 한 상태 경계에서
 * 관리한다. 폴링은 숨김 탭에서 중지하고 실패 시 마지막 성공값을 보존한다.
 * 국내 카드는 LS t1511 현재값을, 차트는 store 계열을 사용하며 live quote가
 * 실패한 stale을 라이브로 세지 않는다. 당일 전체 구간 권위가 없는 현재 DTO는
 * 당일 부재로 표시하고 저장 분봉은 명시적 저장일 보기에서만 그린다. 브라우저
 * 오늘·순차 시각 조립과 해외 월봉→연봉 OHLCV 합성은 기각한다.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  CandlestickChart,
  Check,
  Eye,
  EyeOff,
  LineChart,
  Minus,
  MousePointer2,
  Plus,
  RotateCcw,
  Search,
  Trash2,
} from "@/generated/frontend-shared/ui/icons";
import { categoricalColor } from "@/generated/frontend-shared/design/tokens";
import { deskDirClass } from "@/lib/markets/shared/desk-format";
import { DeskResizable } from "@/components/markets/shared/DeskResizable";
import { marketDate } from "@/lib/boards/index-series";
import { useAuth } from "@/hooks/useAuth";
import { useIndicesChartConfig } from "@/hooks/markets/useIndicesChartConfig";
import { BoardShell } from "@/components/board/BoardShell";
import { useDsTheme } from "@/components/board/use-ds-theme";
import {
  IndicesWorkbenchChart,
  buildOverlayPoints,
  type IndicesRangePreset,
  type OverlaySeries,
} from "./IndicesWorkbenchChart";
import {
  DAILY_CACHE_MS,
  MAJOR_INDICES,
  OVERSEAS_TILE_REFRESH_MS,
  SECTOR_GROUPS,
  SECTOR_REFRESH_MS,
  TILE_REFRESH_MS,
  fetchCachedIndexSeries,
  fetchDomesticTile,
  fetchOverseasTile,
  fetchSectorRows,
  fetchSectorSeries,
  type IndexChartPoint,
  type IndexDef,
  type IndexTimeframe,
  type SectorRow,
  type TileSnapshot,
} from "@/lib/boards/indices-data";

/* ── 포맷터 ────────────────────────────────────────────────────────────── */

const fmtIndex = (v: number) =>
  v.toLocaleString("ko-KR", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
const fmtSignedIndex = (v: number) =>
  `${v > 0 ? "+" : v < 0 ? "-" : ""}${fmtIndex(Math.abs(v))}`;
const fmtPct = (v: number) => `${v > 0 ? "+" : ""}${v.toFixed(2)}%`;
const fmtCount = (v: number) => v.toLocaleString("ko-KR");

function fmtTime(ts: number): string {
  return new Intl.DateTimeFormat("ko-KR", { timeZone: "Asia/Seoul", hour: "2-digit", minute: "2-digit", second: "2-digit", hourCycle: "h23" }).format(new Date(ts));
}
const fmtDate = (date: string | undefined) => date?.replace(/(\d{4})(\d{2})(\d{2})/, "$1-$2-$3") ?? "—";

/* ── 상태 타입 ─────────────────────────────────────────────────────────── */

type DataState = "live" | "stored" | "stale" | "unavailable";
type TileView = { snap: TileSnapshot | null; source: DataState; context?: string; requestError?: string };
type DailyEntry = { points: IndexChartPoint[]; source: DataState };
type SeriesEntry = {
  context?: string;
  reason?: string;
  label: string;
  region: "domestic" | "overseas";
  points: IndexChartPoint[];
  source: DataState;
};

function tileChartSource(tile: TileView | undefined): DataState {
  if (tile?.snap?.chartError) return "unavailable";
  const freshness = tile?.snap?.chartFreshness;
  if (freshness === "stale" || freshness === "unavailable") return freshness;
  if (tile?.requestError) return "stale";
  return tile?.snap?.points.length ? "stored" : "unavailable";
}

function tileSeries(definition: IndexDef, tile: TileView | undefined): SeriesEntry {
  const source = tileChartSource(tile);
  return {
    label: definition.label, region: definition.region, source,
    points: source === "unavailable" ? [] : tile?.snap?.points ?? [],
    reason: tile?.requestError ?? tile?.snap?.chartError ?? tile?.snap?.chartStaleReason,
  };
}

const TIMEFRAMES: { value: IndexTimeframe; label: string }[] = [
  { value: "intraday", label: "당일" },
  { value: "D", label: "일" },
  { value: "W", label: "주" },
  { value: "M", label: "월" },
  { value: "Y", label: "년" },
];
const RANGES: IndicesRangePreset[] = [
  "1D",
  "5D",
  "1M",
  "3M",
  "6M",
  "YTD",
  "1Y",
  "5Y",
  "ALL",
];

function unavailableTiles(): Record<string, TileView> {
  return Object.fromEntries(
    MAJOR_INDICES.map((def) => [
      def.id,
      { snap: null, source: "unavailable" as const },
    ]),
  );
}

/* ── 페이지 ────────────────────────────────────────────────────────────── */

export function IndicesWorkbenchPage() {
  const [theme, toggleTheme] = useDsTheme();
  const { mode } = useAuth();

  const [activeKey, setActiveKey] = useState("major:kospi");
  const [mobileToolsOpen, setMobileToolsOpen] = useState(false);
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(
    () => new Set(["major:kospi", "major:kosdaq"]),
  );
  const [timeframe, setTimeframe] = useState<IndexTimeframe>("intraday");
  const [showStored, setShowStored] = useState(false);
  const modeKey = mode || "prod";
  const viewContext = `${modeKey}:${timeframe}`;
  const [query, setQuery] = useState("");
  const [seriesView, setSeriesView] = useState<Record<string, SeriesEntry>>({});
  const {
    normalize,
    setNormalize,
    chartType,
    setChartType,
    indicators,
    setIndicators,
    rangePreset,
    setRangePreset,
    tool,
    setTool,
    rightPanelVisible,
    setRightPanelVisible,
    isExpanded,
    setIsExpanded,
    clearDrawingsToken,
    setClearDrawingsToken,
    resetViewToken,
    setResetViewToken,
    drawingCount,
    setDrawingCount,
  } = useIndicesChartConfig();

  const [tiles, setTiles] = useState<Record<string, TileView>>(unavailableTiles);
  const currentTiles = useMemo(() => Object.fromEntries(Object.entries(tiles).filter(([, tile]) => tile.context === modeKey)), [tiles, modeKey]);
  const currentSeries = useMemo(() => Object.fromEntries(Object.entries(seriesView).filter(([, entry]) => entry.context === viewContext)), [seriesView, viewContext]);
  const [sync, setSync] = useState<{ at: number | null; live: number }>({
    at: null,
    live: 0,
  });
  const liveTileIdsRef = useRef(new Set<string>());
  const [sectorTab, setSectorTab] = useState<string>(SECTOR_GROUPS[0].id);
  const [sectors, setSectors] = useState<{
    context?: string;
    groupId: string;
    rows: SectorRow[];
    source: DataState;
    at: number | null;
    detailPriceStatus: "available" | "unimplemented" | null;
  }>(() => ({
    groupId: SECTOR_GROUPS[0].id,
    rows: [],
    source: "unavailable",
    at: null,
    detailPriceStatus: null,
  }));

  const currentSectors = useMemo(() => sectors.context === modeKey && sectors.groupId === sectorTab ? sectors : { ...sectors, rows: [], source: "unavailable" as const, at: null, detailPriceStatus: null }, [sectors, modeKey, sectorTab]);

  useEffect(() => {
    if (!isExpanded) return;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    document.body.classList.add("ds-indices-expanded-open");
    return () => {
      document.body.style.overflow = previousOverflow;
      document.body.classList.remove("ds-indices-expanded-open");
    };
  }, [isExpanded]);

  const activeMajor = activeKey.startsWith("major:")
    ? (MAJOR_INDICES.find(
        (definition) => definition.id === activeKey.slice(6),
      ) ?? null)
    : null;

  /* 일봉 로더 — 지수당 1년치 1회 + 5분 캐시. 동시 요청은 promise 캐시로 합쳐
     타일 폴백과 차트가 같은 호출을 공유한다(실패 결과도 TTL 캐시해 재시도 폭주 방지). */
  const dailyCacheRef = useRef(
    new Map<string, { at: number; promise: Promise<DailyEntry> }>(),
  );
  const seriesCacheRef = useRef(
    new Map<string, { at: number; promise: Promise<IndexChartPoint[]> }>(),
  );
  const loadDaily = useCallback(
    (def: IndexDef): Promise<DailyEntry> => {
      const key = `${modeKey}:${def.id}`;
      const hit = dailyCacheRef.current.get(key);
      if (hit && Date.now() - hit.at < DAILY_CACHE_MS) return hit.promise;
      const promise = (async (): Promise<DailyEntry> => {
        try {
          const points = await fetchCachedIndexSeries(def, "D", mode);
          if (points.length === 0) throw new Error("빈 일봉 응답");
          return { points, source: "live" };
        } catch {
          return { points: [], source: "unavailable" };
        }
      })();
      dailyCacheRef.current.set(key, { at: Date.now(), promise });
      return promise;
    },
    [mode, modeKey],
  );

  useEffect(() => {
    liveTileIdsRef.current.clear();
    setSync({ at: null, live: 0 });
  }, [mode]);

  const applyTileResults = useCallback(
    (
      definitions: IndexDef[],
      results: PromiseSettledResult<TileSnapshot>[],
    ) => {
      results.forEach((result, index) => {
        if (
          result.status === "fulfilled" &&
          result.value.quoteSource !== "stored" &&
          result.value.freshness !== "stale" &&
          result.value.freshness !== "unavailable"
        ) {
          liveTileIdsRef.current.add(definitions[index].id);
        } else {
          liveTileIdsRef.current.delete(definitions[index].id);
        }
      });
      setTiles((prevTiles) => {
        const next = { ...prevTiles };
        results.forEach((result, index) => {
          const def = definitions[index];
          if (result.status === "fulfilled") {
            next[def.id] = {
              snap: result.value,
              context: modeKey,
              source:
                result.value.freshness === "stale"
                  ? "stale"
                  : result.value.freshness === "unavailable"
                    ? "unavailable"
                    : result.value.quoteSource === "stored" ? "stored" : "live",
            };
          } else if (next[def.id]?.snap && next[def.id].context === modeKey) {
            next[def.id] = { ...next[def.id], source: "stale", requestError: String(result.reason?.message ?? result.reason) };
          } else {
            next[def.id] = { snap: null, source: "unavailable", context: modeKey, requestError: String(result.reason?.message ?? result.reason) };
          }
        });
        return next;
      });
      setSync({ at: Date.now(), live: liveTileIdsRef.current.size });
    },
    [modeKey],
  );

  /* 1. 국내 대표 지수 — 3종 LS t1511 root quote를 15초마다 조회한다.
     게이트웨이의 같은 길이 캐시가 동시 렌더를 합치고, store는 spark/chart만 낸다. */
  useEffect(() => {
    const definitions = MAJOR_INDICES.filter(
      (definition) => definition.region === "domestic",
    );
    let cancelled = false;
    let request = 0;
    const load = async () => {
      const generation = ++request;
      const results = await Promise.allSettled(
        definitions.map((definition) => fetchDomesticTile(definition, mode)),
      );
      if (!cancelled && generation === request) applyTileResults(definitions, results);
    };
    void load();
    const timer = window.setInterval(() => {
      if (document.visibilityState !== "hidden") void load();
    }, TILE_REFRESH_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [mode, applyTileResults]);

  /* 2. 해외 대표 지수 — 3종을 60초마다 조회한다. 분봉이 장외로 비면 일봉
     캐시로만 보완해 15초 국내 폴이 해외 KIS 요청을 다시 일으키지 않게 한다. */
  useEffect(() => {
    const definitions = MAJOR_INDICES.filter(
      (definition) => definition.region === "overseas",
    );
    let cancelled = false;
    let request = 0;
    const load = async () => {
      const generation = ++request;
      const results = await Promise.allSettled(
        definitions.map(async (def): Promise<TileSnapshot> => {
          try {
            return await fetchOverseasTile(def, mode);
          } catch (error) {
            const daily = await loadDaily(def);
            if (daily.source === "unavailable" || daily.points.length === 0) {
              throw new Error("해외 지수 폴백 실패");
            }
            const last = daily.points[daily.points.length - 1];
            const prev = daily.points[daily.points.length - 2] ?? last;
            return {
              price: last.value,
              change: last.value - prev.value,
              changePct:
                prev.value !== 0
                  ? ((last.value - prev.value) / prev.value) * 100
                  : 0,
              quoteSource: "stored",
              dataAsOf: marketDate(last.timestamp, "UTC"),
              chartDataAsOf: undefined,
              chartError: `저장 분봉 조회 실패 · ${error instanceof Error ? error.message : String(error)}`,
              chartStaleReason: "저장 분봉 없음 · 기간봉 보기에서 확인",
              spark: [],
              points: [],
            };
          }
        }),
      );
      if (!cancelled && generation === request) applyTileResults(definitions, results);
    };
    void load();
    const timer = window.setInterval(() => {
      if (document.visibilityState !== "hidden") void load();
    }, OVERSEAS_TILE_REFRESH_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [mode, loadDaily, applyTileResults]);

  /* 3. 업종 시세 — 활성 탭 1건만 60초 폴. */
  useEffect(() => {
    const group =
      SECTOR_GROUPS.find((g) => g.id === sectorTab) ?? SECTOR_GROUPS[0];
    let cancelled = false;
    let request = 0;
    const load = async () => {
      const generation = ++request;
      try {
        const result = await fetchSectorRows(group, mode);
        if (!cancelled && generation === request)
          setSectors({
            context: modeKey,
            groupId: group.id,
            rows: result.rows,
            source: "live",
            at: Date.now(),
            detailPriceStatus: result.detailPriceStatus,
          });
      } catch {
        if (cancelled || generation !== request) return;
        setSectors((prev) =>
          // 같은 탭의 이전 성공값은 stale로 명시해 보존한다.
          prev.context === modeKey && prev.groupId === group.id && prev.rows.length > 0
            ? { ...prev, source: "stale" }
            : {
                context: modeKey,
            groupId: group.id,
                rows: [],
                source: "unavailable",
                at: Date.now(),
                detailPriceStatus: null,
              },
        );
      }
    };
    void load();
    const timer = window.setInterval(() => {
      if (document.visibilityState !== "hidden") void load();
    }, SECTOR_REFRESH_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [sectorTab, mode, modeKey]);

  /* 4. 선택된 대표 지수·업종의 차트 데이터. 대표 지수 당일분은 위 타일 배치
     응답을 재사용하고, 업종과 기간봉만 선택 계열 단위로 캐시 조회한다. */
  const visibleKeys = useMemo(
    () =>
      [activeKey, ...selectedKeys].filter(
        (key, index, all) => all.indexOf(key) === index,
      ),
    [activeKey, selectedKeys],
  );
  const visibleSignature = visibleKeys.join("|");

  useEffect(() => {
    let cancelled = false;
    let request = 0;
    const targets = visibleKeys.filter(
      (key) => timeframe !== "intraday" || key.startsWith("sector:"),
    );
    const load = async (force = false) => {
      const generation = ++request;
      const results = await Promise.allSettled(
        targets.map(async (key) => {
          const cacheKey = `${modeKey}:${timeframe}:${key}`;
          const cached = seriesCacheRef.current.get(cacheKey);
          const maxAge =
            timeframe === "intraday" ? TILE_REFRESH_MS : DAILY_CACHE_MS;
          let promise = cached?.promise;
          if (force || !cached || Date.now() - cached.at >= maxAge) {
            if (key.startsWith("major:")) {
              const definition = MAJOR_INDICES.find(
                (item) => item.id === key.slice(6),
              );
              if (!definition) throw new Error("알 수 없는 지수입니다.");
              promise = fetchCachedIndexSeries(definition, timeframe, mode, { force });
            } else {
              const [, , code] = key.split(":");
              if (!code) throw new Error("알 수 없는 업종입니다.");
              promise = fetchSectorSeries(code, timeframe, mode);
            }
            seriesCacheRef.current.set(cacheKey, { at: Date.now(), promise });
          }
          if (!promise) throw new Error("차트 요청을 준비하지 못했습니다.");
          const points = await promise;
          if (points.length === 0) throw new Error("차트 응답이 비어 있습니다.");
          const definition = key.startsWith("major:")
            ? MAJOR_INDICES.find((item) => item.id === key.slice(6))
            : null;
          const row = key.startsWith("sector:")
            ? currentSectors.rows.find((item) => item.code === key.split(":")[2])
            : null;
          return [
            key,
            {
              label:
                definition?.label ?? row?.name ?? key.split(":").at(-1) ?? key,
              region: definition?.region ?? "domestic",
              points,
              context: viewContext,
              source: "stored",
            } satisfies SeriesEntry,
          ] as const;
        }),
      );
      if (cancelled || generation !== request) return;
      setSeriesView((previous) => {
        const next = { ...previous };
        results.forEach((result, index) => {
          if (result.status === "fulfilled") {
            next[result.value[0]] = result.value[1];
            return;
          }
          const key = targets[index];
          const existing = next[key];
          if (existing?.points.length && existing.context === viewContext) {
            next[key] = { ...existing, source: "stale", reason: String(result.reason?.message ?? result.reason) };
          } else {
            const definition = key.startsWith("major:")
              ? MAJOR_INDICES.find((item) => item.id === key.slice(6))
              : null;
            next[key] = {
              label: definition?.label ?? key.split(":").at(-1) ?? key,
              region: definition?.region ?? "domestic",
              points: [],
              context: viewContext,
              source: "unavailable",
              reason: String(result.reason?.message ?? result.reason),
            };
          }
        });
        return next;
      });
    };
    void load();
    if (
      timeframe !== "intraday" ||
      !targets.some((key) => key.startsWith("sector:"))
    ) {
      return () => {
        cancelled = true;
      };
    }
    const timer = window.setInterval(() => {
      if (document.visibilityState !== "hidden") void load(true);
    }, TILE_REFRESH_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [mode, modeKey, viewContext, timeframe, visibleSignature, currentSectors.rows, visibleKeys]);

  const overlaySeries: OverlaySeries[] = useMemo(() => {
    if (timeframe === "intraday" && !showStored) return [];
    return visibleKeys.flatMap((key, index) => {
      const definition = key.startsWith("major:")
        ? MAJOR_INDICES.find((item) => item.id === key.slice(6))
        : null;
      const entry =
        definition && timeframe === "intraday"
          ? tileSeries(definition, currentTiles[definition.id])
          : currentSeries[key];
      if (!entry || entry.points.length === 0 || entry.source === "unavailable") return [];
      return [
        {
          key,
          label: entry.label,
          color: categoricalColor(
            theme,
            definition?.paletteIdx ?? (9 + index) % 12,
          ),
          points: buildOverlayPoints(
            entry.points.map((point) => ({
              time: point.timestamp,
              value: point.value,
              open: point.open,
              high: point.high,
              low: point.low,
              close: point.close,
              volume: point.volume,
              label: point.label,
            })),
          ),
        } satisfies OverlaySeries,
      ];
    });
  }, [timeframe, currentSeries, theme, currentTiles, visibleKeys, showStored]);

  const chartSource: DataState =
    overlaySeries.length === 0
      ? "unavailable"
      : visibleKeys.some((key) => {
            const definition = key.startsWith("major:")
              ? MAJOR_INDICES.find((item) => item.id === key.slice(6))
              : null;
            return definition && timeframe === "intraday"
              ? tileChartSource(currentTiles[definition.id]) !== "stored"
              : currentSeries[key]?.source !== "stored";
          })
        ? "stale"
        : "stored";

  const activeSectorCode = activeKey.startsWith("sector:")
    ? activeKey.split(":")[2]
    : null;
  const activeSector = activeSectorCode
    ? (currentSectors.rows.find((row) => row.code === activeSectorCode) ?? null)
    : null;
  // Intraday stays empty until the whole session is proven; say why and offer
  // the stored day in place (2026-09-21 user decision: keep empty + reason + CTA).
  const intradayEmpty = timeframe === "intraday" && !showStored;
  const intradayTile = intradayEmpty && activeMajor ? currentTiles[activeMajor.id] : undefined;
  const intradayEmptyReason = intradayTile?.requestError ?? intradayTile?.snap?.chartError ?? intradayTile?.snap?.chartStaleReason;
  const activeEntry = timeframe === "intraday" && !showStored ? undefined :
    activeMajor && timeframe === "intraday"
      ? tileSeries(activeMajor, currentTiles[activeMajor.id])
      : currentSeries[activeKey];
  const activeMarket = activeMajor?.region === "overseas" ? "us" : "kr";
  const activePrice = activeMajor
    ? (currentTiles[activeMajor.id]?.snap?.price ?? null)
    : (activeSector?.price ?? activeEntry?.points.at(-1)?.value ?? null);
  const activeChange = activeMajor
    ? (currentTiles[activeMajor.id]?.snap?.change ?? null)
    : (activeSector?.change ?? null);
  const activeChangePct = activeMajor
    ? (currentTiles[activeMajor.id]?.snap?.changePct ?? null)
    : (activeSector?.changePct ?? null);
  const activeFirst = activeEntry?.points.find((point) =>
    Number.isFinite(point.value),
  );
  const activeLast = activeEntry?.points.at(-1);
  const activeRangeReturn =
    activeFirst && activeLast && activeFirst.value !== 0
      ? (activeLast.value / activeFirst.value - 1) * 100
      : null;

  const toggleOverlay = (key: string, label?: string) => {
    if (label && key.startsWith("sector:")) {
      setSeriesView((previous) => ({
        ...previous,
        [key]: previous[key] ?? {
          label,
          region: "domestic",
          points: [],
          source: "live",
        },
      }));
    }
    setSelectedKeys((previous) => {
      const next = new Set(previous);
      if (next.has(key)) next.delete(key);
      // 활성 계열은 선택 집합 밖이어도 항상 포함되므로 선택 9 + 활성 1로 제한한다.
      else if (next.size < 9) next.add(key);
      return next;
    });
  };

  const toggleIndicator = (key: keyof typeof indicators) => {
    setIndicators((previous) => ({ ...previous, [key]: !previous[key] }));
  };

  /* ── 상단바 상태 칩 — 실패를 정적 숫자로 채우지 않고 unavailable로 고지 ── */

  const status =
    sync.at === null || sync.live === 0 ? (
      <span className="ds-badge ds-badge--muted">
        <span className="ds-dot ds-dot--idle" />
        데이터 unavailable
      </span>
    ) : (
      <span className="ds-badge ds-badge--muted">
        <span
          className={`ds-dot ${sync.live === MAJOR_INDICES.filter(d => d.region === "domestic").length ? "ds-dot--live" : "ds-dot--warn"}`}
        />
        {sync.live === MAJOR_INDICES.filter(d => d.region === "domestic").length
          ? `실데이터 · ${fmtTime(sync.at)}`
          : `실시간 시세 ${sync.live}/3 · ${fmtTime(sync.at)}`}
      </span>
    );

  const activeGroup =
    SECTOR_GROUPS.find((g) => g.id === sectorTab) ?? SECTOR_GROUPS[0];

  // 실데이터의 output2 업종 행에는 상승/하락 종목수 필드가 없다(output1 요약에만
  // 있음) — 값이 실제로 있을 때(목업 등)만 열을 그린다.
  const hasIssueCounts = currentSectors.rows.some((row) => row.issuesUp !== null);

  return (
    <BoardShell
      title="지수"
      subtitle="국내 3대 지수 · 미 3대 지수 · LS 업종 catalog"
      active="/markets/indices"
      theme={theme}
      onToggleTheme={toggleTheme}
      status={status}
    >
      {/* 미장 타일은 자체 data-market 스코프에서 상승 초록/하락 빨강을 사용한다. */}
      <div className="ds-grid-3">
        {MAJOR_INDICES.map((def) => {
          const tile = currentTiles[def.id] ?? { snap: null, source: "unavailable" as const };
          const color = categoricalColor(theme, def.paletteIdx);
          const key = `major:${def.id}`;
          const active = key === activeKey;
          const snap = tile.snap;
          const spark = snap?.spark ?? [];
          const sparkMin = Math.min(...spark);
          const sparkMax = Math.max(...spark);
          const sparkSpan = sparkMax - sparkMin || 1;
          return (
            <button
              key={def.id}
              data-market={def.region === "overseas" ? "us" : "kr"}
              onClick={() => setActiveKey(key)}
              aria-pressed={active}
              className="ds-card ds-card--link"
              style={{
                font: "inherit",
                textAlign: "left",
                cursor: "pointer",
                width: "100%",
                borderColor: active ? "var(--ds-primary)" : undefined,
                boxShadow: active ? "var(--ds-elev-1)" : undefined,
              }}
            >
              <div
                className="ds-row"
                style={{ justifyContent: "space-between", marginBottom: 4 }}
              >
                <span className="ds-row" style={{ gap: 6 }}>
                  {/* 계열 색 스와치 — 아래 비교 차트 범례와 같은 색 */}
                  <span
                    style={{
                      width: 8,
                      height: 8,
                      borderRadius: 2,
                      background: color,
                      flex: "none",
                    }}
                  />
                  <span className="ds-prose-title">{def.label}</span>
                  <span
                    className="ds-data-sm"
                    style={{ color: "var(--ds-ink-muted)" }}
                  >
                    {def.subtitle}
                  </span>
                </span>
                <span className="ds-badge ds-badge--muted">
                  {def.region === "domestic" ? "국내" : "미국"}
                  {tile.source === "stale"
                    ? " · 지연"
                    : tile.source === "unavailable"
                      ? " · unavailable"
                      : tile.source === "stored" ? " · 저장값" : ""}
                </span>
              </div>
              {snap?.dataAsOf ? (
                <div className="ds-data-sm" style={{ color: "var(--ds-ink-muted)" }}>
                  마지막 저장일 {fmtDate(snap.dataAsOf)} · 저장 종가
                </div>
              ) : null}
              {snap?.chartDataAsOf && <div className="ds-data-sm" style={{ color: "var(--ds-ink-muted)" }}>차트 마지막 저장일 {fmtDate(snap.chartDataAsOf)}</div>}
              <div className="ds-stat">
                <span className="ds-stat-value">
                  {snap ? fmtIndex(snap.price) : "—"}
                </span>
                {snap ? (
                  <span
                    className={`ds-data-md ${deskDirClass(snap.change)}`}
                  >
                    {fmtSignedIndex(snap.change)} ({fmtPct(snap.changePct)})
                  </span>
                ) : null}
              </div>
              {spark.length >= 2 && (
                <svg
                  viewBox="0 0 100 32"
                  preserveAspectRatio="none"
                  style={{
                    width: "100%",
                    height: 36,
                    display: "block",
                    marginTop: 6,
                  }}
                >
                  <polyline
                    points={spark
                      .map(
                        (v, i) =>
                          `${(i / (spark.length - 1)) * 100},${30 - ((v - sparkMin) / sparkSpan) * 28}`,
                      )
                      .join(" ")}
                    fill="none"
                    stroke={color}
                    strokeWidth="1.5"
                    vectorEffect="non-scaling-stroke"
                  />
                </svg>
              )}
            </button>
          );
        })}
      </div>

      <div
        className={`ds-card ds-card--flush ds-indices-chart-shell ${isExpanded ? "is-expanded" : ""}`}
        data-market={activeMarket}
      >
        <div
          className="ds-card-head"
          style={{ padding: "var(--ds-space-sm)", flexWrap: "wrap", gap: 8 }}
        >
          <div className="ds-row" style={{ minWidth: 220 }}>
            <strong className="ds-prose-title">
              {activeEntry?.label ??
                activeMajor?.label ??
                activeSector?.name ??
                "지수 워크벤치"}
            </strong>
            <span className={`ds-data-md ${deskDirClass(activeChange ?? 0)}`}>
              {activePrice !== null ? fmtIndex(activePrice) : "—"}
              {activeChange !== null
                ? ` · ${fmtSignedIndex(activeChange)} (${fmtPct(activeChangePct ?? 0)})`
                : ""}
            </span>
            <span className="ds-badge ds-badge--muted">
              {timeframe === "intraday" && !showStored ? "당일 데이터 없음" : chartSource === "stored"
                ? "저장 데이터"
                : chartSource === "stale"
                  ? "지연 데이터"
                  : "데이터 unavailable"}
            </span>
          </div>
          <div className="ds-row ds-indices-toolbar" style={{ marginLeft: "auto" }}>
            <div
              className="ds-row ds-indices-primary-tools"
              style={{ flexWrap: "wrap" }}
            >
              <button
                className="ds-icon-btn"
                onClick={() => setRightPanelVisible((value) => !value)}
                title="지수·업종 목록"
              >
                {rightPanelVisible ? (
                  <Eye className="ds-icon ds-icon--sm" />
                ) : (
                  <EyeOff className="ds-icon ds-icon--sm" />
                )}
              </button>
              {TIMEFRAMES.map((option) => (
                <button
                  key={option.value}
                  onClick={() => setTimeframe(option.value)}
                  className={`ds-btn ds-btn--sm ${timeframe === option.value ? "ds-btn--primary" : "ds-btn--utility"}`}
                >
                  {option.label}
                </button>
              ))}
              {timeframe === "intraday" && showStored && <button type="button" className="ds-btn ds-btn--sm ds-btn--primary" aria-pressed={showStored} onClick={() => setShowStored(false)}>당일 보기</button>}
              <button
                className={`ds-icon-btn ${chartType === "candles" ? "ds-icon-btn--active" : ""}`}
                onClick={() => setChartType("candles")}
                title="캔들"
              >
                <CandlestickChart className="ds-icon ds-icon--sm" />
              </button>
              <button
                className={`ds-icon-btn ${chartType === "line" ? "ds-icon-btn--active" : ""}`}
                onClick={() => setChartType("line")}
                title="라인"
              >
                <LineChart className="ds-icon ds-icon--sm" />
              </button>
              <button
                className={`ds-btn ds-btn--sm ${normalize ? "ds-btn--primary" : "ds-btn--utility"}`}
                onClick={() => setNormalize((value) => !value)}
              >
                추세 비교 %
              </button>
              <button
                className="ds-btn ds-btn--sm ds-btn--utility"
                onClick={() => setIsExpanded((value) => !value)}
              >
                {isExpanded ? "축소" : "확대"}
              </button>
            </div>
            <button
              className={`ds-btn ds-btn--sm ${mobileToolsOpen ? "ds-btn--primary" : "ds-btn--utility"} ds-indices-tools-toggle`}
              type="button"
              aria-expanded={mobileToolsOpen}
              aria-controls="indices-secondary-tools"
              onClick={() => setMobileToolsOpen((value) => !value)}
            >
              도구
            </button>
          </div>
        </div>

        <div
          id="indices-secondary-tools"
          className={`ds-row ds-indices-secondary-tools ${mobileToolsOpen ? "is-open" : ""}`}
          style={{
            padding: "0 var(--ds-space-sm) var(--ds-space-sm)",
            flexWrap: "wrap",
            alignItems: "flex-start",
          }}
        >
          <div className="ds-row" style={{ flexWrap: "wrap", flex: 1 }}>
            {(
              [
                ["ma20", "SMA 20"],
                ["ma50", "SMA 50"],
                ["ma100", "SMA 100"],
                ["ma200", "SMA 200"],
                ["volume", "거래량"],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                onClick={() => toggleIndicator(key)}
                className={`ds-btn ds-btn--sm ${indicators[key] ? "ds-btn--primary" : "ds-btn--utility"}`}
              >
                {indicators[key] && <Check className="ds-icon ds-icon--sm" />}
                {label}
              </button>
            ))}
          </div>
          <div className="ds-row">
            <button
              className={`ds-icon-btn ${tool === "cursor" ? "ds-icon-btn--active" : ""}`}
              onClick={() => setTool("cursor")}
              title="커서"
            >
              <MousePointer2 className="ds-icon ds-icon--sm" />
            </button>
            <button
              className={`ds-icon-btn ${tool === "horizontal-line" ? "ds-icon-btn--active" : ""}`}
              onClick={() => setTool("horizontal-line")}
              title="수평선"
            >
              <Minus className="ds-icon ds-icon--sm" />
            </button>
            <button
              className="ds-icon-btn"
              onClick={() => setResetViewToken((value) => value + 1)}
              title="화면 맞춤"
            >
              <RotateCcw className="ds-icon ds-icon--sm" />
            </button>
            <button
              className="ds-icon-btn"
              onClick={() => setClearDrawingsToken((value) => value + 1)}
              disabled={drawingCount === 0}
              title="수평선 삭제"
            >
              <Trash2 className="ds-icon ds-icon--sm" />
            </button>
          </div>
        </div>

        <div
          className={`ds-indices-workbench-grid ${rightPanelVisible ? "has-panel" : ""}`}
          style={{
            minHeight: 0,
          }}
        >
          <div style={{ minWidth: 0 }}>
            <div className="ds-row" style={{ alignItems: "center", gap: 8, padding: 8, flexWrap: "wrap" }}>
              <div role="status" data-testid="indices-data-state" className="ds-data-sm" style={{ minWidth: 0 }}>
                {intradayEmpty ? "당일 데이터 없음 · 당일 전체 구간이 확인되지 않았습니다." :
                  activeEntry?.points.length ? `마지막 저장일 ${fmtDate(marketDate(activeEntry.points.at(-1)!.timestamp, timeframe === "intraday" ? (activeMarket === "us" ? "America/New_York" : "Asia/Seoul") : "UTC"))} · 캔들스토어 · ${timeframe === "intraday" ? (activeMarket === "us" ? "ET" : "KST") : "UTC 날짜"}` : "저장 데이터 없음"}
                {intradayEmpty
                  ? `${intradayEmptyReason ? ` · 사유: ${intradayEmptyReason}` : ""}${intradayTile?.snap?.chartDataAsOf ? ` · 저장된 마지막 분봉 ${fmtDate(intradayTile.snap.chartDataAsOf)}` : ""}`
                  : activeEntry?.reason ? ` · ${activeEntry.reason}` : ""}
              </div>
              {intradayEmpty && <button type="button" className="ds-btn ds-btn--sm ds-btn--utility" aria-pressed={false} onClick={() => setShowStored(true)}>마지막 저장일 보기</button>}
            </div>
            <IndicesWorkbenchChart
              series={overlaySeries}
              primaryKey={activeKey}
              market={activeMarket}
              chartType={chartType}
              indicators={indicators}
              tool={tool}
              rangePreset={rangePreset}
              normalize={normalize}
              showDate={timeframe !== "intraday"}
              clearDrawingsToken={clearDrawingsToken}
              resetViewToken={resetViewToken}
              renderHeight={isExpanded ? 650 : 520}
              onToolChange={setTool}
              onDrawingsChange={setDrawingCount}
            />
            <div
              className="ds-row"
              style={{
                padding: 8,
                overflowX: "auto",
                background: "var(--ds-surface-sunken)",
              }}
            >
              {RANGES.map((item) => (
                <button
                  key={item}
                  onClick={() => setRangePreset(item)}
                  className={`ds-btn ds-btn--sm ${rangePreset === item ? "ds-btn--primary" : "ds-btn--utility"}`}
                >
                  {item === "ALL" ? "전체" : item}
                </button>
              ))}
              <span
                className="ds-data-sm"
                style={{ marginLeft: "auto", color: "var(--ds-ink-muted)" }}
              >
                표시 수익{" "}
                {activeRangeReturn === null ? "—" : fmtPct(activeRangeReturn)} ·
                오버레이 {overlaySeries.length}/10
              </span>
            </div>
          </div>

          {rightPanelVisible && (
            <aside
              className="ds-indices-side-panel"
              style={{
                minWidth: 0,
              }}
            >
              <div className="ds-row" style={{ padding: 8 }}>
                <Search className="ds-icon ds-icon--sm" />
                <input
                  className="ds-input"
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  placeholder="지수·업종 검색"
                  style={{ flex: 1 }}
                />
              </div>
              <div
                className="ds-table-scroll"
                style={{ maxHeight: isExpanded ? 650 : 520 }}
              >
                {MAJOR_INDICES.filter((definition) =>
                  `${definition.label} ${definition.code}`
                    .toLowerCase()
                    .includes(query.trim().toLowerCase()),
                ).map((definition) => {
                  const key = `major:${definition.id}`;
                  const tile = currentTiles[definition.id] ?? { snap: null, source: "unavailable" as const };
                  return (
                    <div
                      key={key}
                      data-market={
                        definition.region === "overseas" ? "us" : "kr"
                      }
                      role="button"
                      tabIndex={0}
                      className="ds-row"
                      onClick={() => setActiveKey(key)}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" || event.key === " ")
                          setActiveKey(key);
                      }}
                      style={{
                        width: "100%",
                        padding: "8px 10px",
                        border: 0,
                        borderLeft:
                          activeKey === key
                            ? "2px solid var(--ds-primary)"
                            : "2px solid transparent",
                        background:
                          activeKey === key
                            ? "var(--ds-primary-soft)"
                            : "transparent",
                        color: "inherit",
                        font: "inherit",
                        cursor: "pointer",
                        textAlign: "left",
                      }}
                    >
                      <button
                        type="button"
                        aria-label={`${definition.label} 비교선 ${selectedKeys.has(key) ? "제거" : "추가"}`}
                        onClick={(event) => {
                          event.stopPropagation();
                          toggleOverlay(key);
                        }}
                        className="ds-icon-btn"
                        style={{ width: 24, height: 24 }}
                      >
                        {selectedKeys.has(key) ? (
                          <Check className="ds-icon ds-icon--sm" />
                        ) : (
                          <Plus className="ds-icon ds-icon--sm" />
                        )}
                      </button>
                      <span style={{ flex: 1, fontWeight: 650 }}>
                        {definition.label}
                        <span
                          className="ds-data-sm"
                          style={{
                            display: "block",
                            color: "var(--ds-ink-muted)",
                          }}
                        >
                          {definition.code}
                        </span>
                      </span>
                      <span
                        className={`ds-data-md ds-t-right ${deskDirClass(tile.snap?.change ?? 0)}`}
                      >
                        {tile.snap ? fmtIndex(tile.snap.price) : "—"}
                        <span style={{ display: "block" }}>
                          {tile.snap
                            ? fmtPct(tile.snap.changePct)
                            : "unavailable"}
                        </span>
                      </span>
                    </div>
                  );
                })}
                {currentSectors.rows
                  .filter((row) =>
                    `${row.name} ${row.code}`
                      .toLowerCase()
                      .includes(query.trim().toLowerCase()),
                  )
                  .map((row) => {
                    const key = `sector:${sectorTab}:${row.code}`;
                    return (
                      <div
                        key={key}
                        role="button"
                        tabIndex={0}
                        className="ds-row"
                        onClick={() => setActiveKey(key)}
                        onKeyDown={(event) => {
                          if (event.key === "Enter" || event.key === " ")
                            setActiveKey(key);
                        }}
                        style={{
                          width: "100%",
                          padding: "8px 10px",
                          border: 0,
                          borderLeft:
                            activeKey === key
                              ? "2px solid var(--ds-primary)"
                              : "2px solid transparent",
                          background:
                            activeKey === key
                              ? "var(--ds-primary-soft)"
                              : "transparent",
                          color: "inherit",
                          font: "inherit",
                          cursor: "pointer",
                          textAlign: "left",
                        }}
                      >
                        <button
                          type="button"
                          aria-label={`${row.name} 비교선 ${selectedKeys.has(key) ? "제거" : "추가"}`}
                          onClick={(event) => {
                            event.stopPropagation();
                            toggleOverlay(key, row.name);
                          }}
                          className="ds-icon-btn"
                          style={{ width: 24, height: 24 }}
                        >
                          {selectedKeys.has(key) ? (
                            <Check className="ds-icon ds-icon--sm" />
                          ) : (
                            <Plus className="ds-icon ds-icon--sm" />
                          )}
                        </button>
                        <span style={{ flex: 1, fontWeight: 650 }}>
                          {row.name}
                          <span
                            className="ds-data-sm"
                            style={{
                              display: "block",
                              color: "var(--ds-ink-muted)",
                            }}
                          >
                            {activeGroup.label} · {row.code}
                          </span>
                        </span>
                        <span
                          className={`ds-data-md ds-t-right ${deskDirClass(row.changePct ?? 0)}`}
                        >
                          {fmtIndex(row.price)}
                          <span style={{ display: "block" }}>
                            {row.changePct === null
                              ? "—"
                              : fmtPct(row.changePct)}
                          </span>
                        </span>
                      </div>
                    );
                  })}
              </div>
            </aside>
          )}
        </div>
      </div>

      {/* 실등록 IJ_ store 검증 전에는 catalog만 확인하고 가격 행을 만들지 않는다. */}
      <DeskResizable
        storageKey="preview-indices-sectors"
        initial={480}
        min={220}
      >
        <div
          className="ds-card ds-card--flush"
          style={{ display: "flex", flexDirection: "column" }}
        >
          <div
            className="ds-card-head"
            style={{
              padding: "var(--ds-space-xs) var(--ds-space-md)",
              flexWrap: "wrap",
            }}
          >
            <div className="ds-row">
              <span className="ds-data-lg" style={{ fontWeight: 600 }}>
                업종 시세
              </span>
              <span className="ds-badge ds-badge--muted">
                {currentSectors.detailPriceStatus === "unimplemented"
                  ? `catalog 확인${currentSectors.at !== null ? ` · ${fmtTime(currentSectors.at)}` : ""}`
                  : currentSectors.source === "live"
                    ? `실데이터${currentSectors.at !== null ? ` · ${fmtTime(currentSectors.at)}` : ""}`
                  : currentSectors.source === "stale"
                    ? "지연 데이터"
                    : "데이터 unavailable"}
              </span>
              <span
                className="ds-data-sm"
                style={{ color: "var(--ds-ink-muted)" }}
              >
                60초 갱신
                {" · 상세 업종은 IJ_ store 검증 전 미지원"}
              </span>
            </div>
            <div className="ds-row" style={{ flexWrap: "wrap" }}>
              {SECTOR_GROUPS.map((g) => (
                <button
                  key={g.id}
                  onClick={() => setSectorTab(g.id)}
                  className={`ds-btn ds-btn--sm ${sectorTab === g.id ? "ds-btn--primary" : "ds-btn--utility"}`}
                >
                  {g.label}
                </button>
              ))}
            </div>
          </div>
          <div className="ds-table-scroll" style={{ flex: 1, minHeight: 0 }}>
            <table className="ds-table">
              <thead>
                <tr>
                  <th>업종명</th>
                  <th className="ds-t-right">현재가</th>
                  <th className="ds-t-right">전일대비</th>
                  <th className="ds-t-right">등락률</th>
                  <th className="ds-t-right">거래량</th>
                  {hasIssueCounts && (
                    <th className="ds-t-right">상승/보합/하락</th>
                  )}
                </tr>
              </thead>
              <tbody>
                {currentSectors.rows.length === 0 ? (
                  <tr>
                    <td colSpan={hasIssueCounts ? 6 : 5}>
                      {currentSectors.detailPriceStatus === "unimplemented"
                        ? "업종 세부 시세 미구현"
                        : "이 업종 그룹의 LS 데이터가 unavailable입니다."}
                    </td>
                  </tr>
                ) : null}
                {currentSectors.rows.map((row) => (
                  <tr key={row.code}>
                    <td>
                      <span style={{ fontWeight: 600 }}>{row.name}</span>
                      <span
                        className="ds-data-sm"
                        style={{ color: "var(--ds-ink-muted)", marginLeft: 6 }}
                      >
                        {activeGroup.label} · {row.code}
                      </span>
                    </td>
                    <td className="ds-t-right">{fmtIndex(row.price)}</td>
                    <td
                      className={`ds-t-right ${deskDirClass(row.change ?? 0)}`}
                    >
                      {row.change !== null ? fmtSignedIndex(row.change) : "—"}
                    </td>
                    <td
                      className={`ds-t-right ${deskDirClass(row.changePct ?? 0)}`}
                      style={{ fontWeight: 600 }}
                    >
                      {row.changePct !== null ? fmtPct(row.changePct) : "—"}
                    </td>
                    <td className="ds-t-right">
                      {row.volume !== null ? fmtCount(row.volume) : "—"}
                    </td>
                    {hasIssueCounts && (
                      <td
                        className="ds-t-right ds-data-sm"
                        style={{ color: "var(--ds-ink-muted)" }}
                      >
                        <span className="ds-up">{row.issuesUp ?? "—"}</span>
                        {" / "}
                        {row.issuesFlat ?? "—"}
                        {" / "}
                        <span className="ds-down">{row.issuesDown ?? "—"}</span>
                      </td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </DeskResizable>
    </BoardShell>
  );
}

export default IndicesWorkbenchPage;
