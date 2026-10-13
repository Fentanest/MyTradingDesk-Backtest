"use client";

/**
 * 위성 보드 공용 라이브 fetch 훅 + 표시 헬퍼.
 *
 * 규약(이 훅을 쓰는 4개 보드 — 구독 설정·투자자 집계·국민연금·TradingAgents — 공통):
 * - GET 전용 — 여기서는 어떤 변이 요청도 하지 않는다.
 * - 마지막 성공 응답을 유지한다. 재조회/실패 중에도 표를 비우지 않는다(깜빡임 금지).
 * - unmount 가드 + 요청 seq 가드 — 늦게 도착한 응답이 새 상태를 덮어쓰지 않는다.
 * - `key` 가 바뀌면(조회 파라미터 변경) 즉시 재조회한다.
 * - `intervalMs`(성공 후) / `retryMs`(실패 후)로 폴링·재시도를 선언한다.
 * - 숨김 탭 가드: 예약된 폴/재시도가 깨어난 시점에 `document.visibilityState === "hidden"`
 *   이면 요청을 건너뛰고, visibilitychange 복귀 시 즉시 1회 갱신한다 — 4개 보드
 *   전부에 공통 적용된다(indices 프리뷰가 쓰는 패턴과 동일).
 */

import { useCallback, useEffect, useRef, useState } from "react";

export interface LiveBoardState<T> {
  /** 마지막으로 성공한 응답 — 실패해도 이전 성공분을 유지한다. null 이면 한 번도 성공 못함(목업 폴백). */
  data: T | null;
  /** 마지막 요청의 성공 여부 — data 를 유지 중이어도 연결 상태를 구분한다. */
  ok: boolean;
  loading: boolean;
  /** 마지막 성공 시각 — 상태 칩의 "HH:MM:SS 동기화" 표기용. */
  syncedAt: Date | null;
  error: string | null;
  /**
   * 수동 새로고침 — 예약된 폴링을 취소하고 즉시 재조회한다.
   *
   * **재조회가 끝나야 resolve** 하고 이번 회차의 응답을 그대로 돌려준다
   * (성공 시 T, 실패·무효화 시 null). 저장 직후 재조회처럼 "서버 기준값이
   * 돌아온 다음에 다음 편집을 받아야 하는" 호출자는 반드시 await 할 것 —
   * 기다리지 않으면 다음 편집이 저장 전 목록을 base 로 잡아 직전 저장을
   * 되돌린다(전량 치환 POST 라 그 stale base 가 그대로 서버에 기록된다).
   */
  refresh: () => Promise<T | null>;
}

export function useLiveBoard<T>({
  load,
  key = "",
  intervalMs = null,
  retryMs = null,
}: {
  /** 실데이터 fetch. 응답이 비정상이면 throw 해서 폴백/재시도 경로로 보낸다. */
  load: () => Promise<T>;
  /** 조회 파라미터 직렬화 — 바뀌면 즉시 재조회(이전 데이터는 유지). */
  key?: string;
  /** 성공 후 다음 조회까지 ms. null 이면 폴링 없음. 함수면 최신 응답 기준으로 결정(예: NPS building 20s). */
  intervalMs?: number | null | ((latest: T) => number | null);
  /** 실패 후 재시도까지 ms. null 이면 재시도 없음. */
  retryMs?: number | null;
}): LiveBoardState<T> {
  const [data, setData] = useState<T | null>(null);
  const [ok, setOk] = useState(false);
  const [loading, setLoading] = useState(true);
  const [syncedAt, setSyncedAt] = useState<Date | null>(null);
  const [error, setError] = useState<string | null>(null);

  /*
   * 폴링 체인은 `run` 하나가 자기 자신을 계속 예약하는 구조라 deps 가 `[]` 다.
   * 그래서 최신 함수/옵션은 ref 로 건네야 stale closure 를 잡지 않는다.
   * 대입 시점이 **렌더가 아니라 커밋 이후**인 게 중요하다 — 렌더 중 ref 를
   * 건드리면 버려질 렌더(동시성 모드의 중단/재시도)의 값이 그대로 남는다.
   * `run` 은 렌더 중에 불리지 않고 마운트 이펙트·타이머·핸들러에서만 불리므로,
   * 이펙트 순서상 아래 동기화가 항상 먼저 끝난다.
   */
  const loadRef = useRef(load);
  const intervalRef = useRef(intervalMs);
  const retryRef = useRef(retryMs);

  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** 숨김 탭이라 건너뛴 폴이 있는지 — visibilitychange 복귀 시 즉시 1회 갱신용. */
  const skippedHiddenRef = useRef(false);
  const seqRef = useRef(0);
  const aliveRef = useRef(true);
  /**
   * 다음 회차를 예약할 때 `run` 을 직접 부르면 자기 선언 안에서 자기를 참조하게
   * 되어(TDZ) 예약 타이머가 **첫 회차의 클로저에 영구히 고정**된다. 지금은 deps
   * 가 `[]` 라 실제로 같은 함수지만, deps 가 늘어나는 순간 타이머만 옛 함수를
   * 계속 쓰는 조용한 버그가 된다. 참조를 ref 한 겹 뒤로 미뤄 항상 최신을 부른다.
   */
  const runRef = useRef<(() => Promise<T | null>) | null>(null);

  // 이번 회차 응답을 반환한다 — 호출자가 await 로 "재조회 완료"를 기다리고
  // 서버 기준값을 바로 쓸 수 있게 한다. 무효화(unmount/후속 요청)·실패는 null.
  const run = useCallback(async (): Promise<T | null> => {
    const seq = ++seqRef.current;
    if (timerRef.current) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    skippedHiddenRef.current = false; // 어떤 경로로든 재조회가 시작되면 밀린 폴은 소멸
    setLoading(true);
    let delay: number | null = null;
    let latest: T | null = null;
    try {
      const res = await loadRef.current();
      if (!aliveRef.current || seq !== seqRef.current) return null;
      setData(res);
      setOk(true);
      setSyncedAt(new Date());
      setError(null);
      latest = res;
      const iv = intervalRef.current;
      delay = typeof iv === "function" ? iv(res) : iv;
    } catch (e) {
      if (!aliveRef.current || seq !== seqRef.current) return null;
      setOk(false);
      setError(e instanceof Error ? e.message : String(e));
      delay = retryRef.current;
    }
    setLoading(false);
    if (delay !== null && delay > 0) {
      timerRef.current = setTimeout(() => {
        // 숨김 탭 가드(4개 보드 공통): 백그라운드 탭에서는 폴/재시도를 쏘지 않고
        // 표시만 밀어둔다 — 복귀 시 아래 visibilitychange 리스너가 즉시 1회 돌린다.
        if (document.visibilityState === "hidden") {
          skippedHiddenRef.current = true;
          return;
        }
        void runRef.current?.();
      }, delay);
    }
    return latest;
  }, []);

  // 최신 참조 동기화 — 아래 마운트/재조회 이펙트보다 **먼저** 선언해야 한다.
  useEffect(() => {
    runRef.current = run;
    loadRef.current = load;
    intervalRef.current = intervalMs;
    retryRef.current = retryMs;
  });

  // 숨김 탭에서 건너뛴 폴을 화면 복귀 시 즉시 1회 실행 — 위 setTimeout 가드와 한 쌍이다.
  // run 이 시작되면 skippedHiddenRef 를 지우므로 수동 새로고침과 중복 실행되지 않는다.
  useEffect(() => {
    const onVisibility = () => {
      if (document.visibilityState !== "hidden" && skippedHiddenRef.current) {
        skippedHiddenRef.current = false;
        void runRef.current?.();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);

  useEffect(() => {
    aliveRef.current = true;
    /*
     * `run` 은 시작하자마자 `setLoading(true)` 를 부르므로 규칙이 지적하는 "이펙트 안
     * 동기 setState" 가 맞다. 다만 규칙이 막으려는 캐스케이드 렌더가 여기선 실제로
     * 생기지 않는다 — 첫 마운트는 `loading` 초기값이 이미 `true` 라 React 가 같은
     * 값으로 bail out 하고, 렌더가 한 번 더 도는 건 `key` 가 바뀐 재조회뿐이다.
     * 그건 새로고침 버튼을 잠그고 "재시도 중" 표기를 띄우려고 **의도한** 전이다
     * (소비자 4곳이 `loading` 을 그 용도로 읽는다).
     *
     * 우회안들은 전부 결함을 없애는 게 아니라 정적 분석에서 이 호출을 감출 뿐이라 뺐다.
     * - `runRef.current?.()` 한 겹: callee 가 property load 라 규칙이 못 따라갈 뿐,
     *   실행 경로·렌더 횟수는 동일하다. 근거 없는 disable 보다 오히려 후임자를 속인다.
     * - 마이크로태스크/`setTimeout(0)` 지연: 렌더 횟수는 그대로 한 tick 뒤로 밀 뿐이고,
     *   `run` 이 `aliveRef` 를 첫 await 뒤에야 보므로 언마운트 후 깨어난 예약이 불필요한
     *   GET 을 한 번 더 쏘는 경합만 새로 만든다. 첫 조회 시점도 페인트 뒤로 밀린다.
     * - `setLoading(true)` 제거: 폴링·수동 재조회 중 버튼이 안 잠기는 동작 회귀다.
     * - 렌더 중 key 조정: 상태·콜백이 늘고 `refresh` 신원이 `run` 과 갈라진다.
     *   watchlist 저장 직후 `await refresh()` 가 서버 기준값을 돌려주는 계약(위 주석)이
     *   전량 치환 POST 의 안전장치라 여기서 흔들 이유가 없다.
     */
    // eslint-disable-next-line react-hooks/set-state-in-effect -- 위 사유: 캐스케이드 없는 의도된 1회 전이
    void run();
    return () => {
      aliveRef.current = false;
      seqRef.current += 1; // 진행 중이던 응답 무효화
      if (timerRef.current) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };
  }, [key, run]);

  return { data, ok, loading, syncedAt, error, refresh: run };
}

/** 상태 칩용 "HH:MM:SS". */
export function formatSyncTime(at: Date | null): string {
  if (!at) return "--:--:--";
  return at.toLocaleTimeString("ko-KR", {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });
}

/** "20260731" / "2026-07-31" → "2026-07-31". 형식이 다르면 원문 유지. */
export function formatYmd(v: string | null | undefined): string {
  if (!v) return "—";
  if (/^\d{8}$/.test(v)) return `${v.slice(0, 4)}-${v.slice(4, 6)}-${v.slice(6, 8)}`;
  return v;
}

/** "20260731" → "07-31" (브리핑 접수일 열처럼 짧게). */
export function formatMmDd(v: string | null | undefined): string {
  if (!v) return "—";
  if (/^\d{8}$/.test(v)) return `${v.slice(4, 6)}-${v.slice(6, 8)}`;
  return v;
}

/** 원화 근사 표기: 228_949_237_376_860 → "228조 9,492억", 7.2e11 → "7,200억". */
export function formatKrwApprox(v: number | null | undefined): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return "—";
  const abs = Math.abs(v);
  const sign = v < 0 ? "-" : "";
  if (abs >= 1e12) {
    const jo = Math.floor(abs / 1e12);
    const eok = Math.round((abs % 1e12) / 1e8);
    return eok > 0
      ? `${sign}${jo.toLocaleString("ko-KR")}조 ${eok.toLocaleString("ko-KR")}억`
      : `${sign}${jo.toLocaleString("ko-KR")}조`;
  }
  return `${sign}${Math.round(abs / 1e8).toLocaleString("ko-KR")}억`;
}
