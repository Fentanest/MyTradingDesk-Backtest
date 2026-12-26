"use client";

import { useId, useState } from "react";
import { X } from "@/generated/frontend-shared/ui/icons";
import { candlePeriodLabel } from "@/lib/api/ingestion-observability";
import { capacityRows, formatDurationHours, summarizeCapacityProjection, type CapacityProjection, type Market, type TargetView } from "@/lib/api/collection-targets";
import { CapacityProjectionCard } from "./CapacityProjectionCard";
import { ConfirmDialog } from "./ConfirmDialog";
import { ModalDialog } from "./ModalDialog";

function DailyTimeSummary({ projection }: { projection: CapacityProjection }) {
  const summary = summarizeCapacityProjection(projection);
  const rows = capacityRows(projection).keys;
  const one = rows.find(row => row.keys === 1) ?? rows[0];
  const dailySeconds = one?.daily?.estimated_seconds ?? 0;
  const dailyPct = Math.min(100, Math.max(0, one?.daily?.pct_of_window ?? 0));
  const minuteMin = one?.minute?.min_seconds ?? 0;
  const minuteMax = one?.minute?.max_seconds ?? 0;
  const minutePct = Math.min(100, Math.max(0, one?.minute?.max_pct_of_window ?? 0));
  return (
    <div className="mr-progress-rows" aria-label="하루 수집 시간 요약">
      <div className="mr-progress-row">
        <span>일봉</span>
        <progress className="mr-progress" max={100} value={dailyPct} aria-label={`일봉 하루 수집 시간 ${dailyPct}%`} />
        <span>{formatDurationHours(dailySeconds)}</span>
        <span className="mr-caption">{dailyPct}%</span>
      </div>
      <div className="mr-progress-row">
        <span>분봉</span>
        <progress className="mr-progress" max={100} value={minutePct} aria-label={`분봉 하루 수집 시간 최대 ${minutePct}%`} />
        <span>{formatDurationHours(minuteMin)} ~ {formatDurationHours(minuteMax)}</span>
        <span className="mr-caption">{summary?.severity === "ok" ? "5시간 안에 끝나요" : summary?.severity === "warn" ? "증권사 API 키가 2개면 가능해요" : "시간 안에 못 끝나요"}</span>
      </div>
    </div>
  );
}

export function MinuteCapacityDrawer({
  open,
  market,
  targets,
  projection,
  policyBlocked,
  busy,
  periods,
  onPeriodsChange,
  overrideCount,
  onClose,
  onSetDefault,
  onBulkAll,
  onSetPeriods,
}: {
  open: boolean;
  market: Market;
  targets: TargetView | null;
  projection?: CapacityProjection | null;
  policyBlocked: boolean;
  busy: boolean;
  periods: string[];
  onPeriodsChange: (periods: string[]) => void;
  overrideCount: number;
  onClose: () => void;
  onSetDefault: (enabled: boolean) => void;
  onBulkAll: (enabled: boolean) => void;
  onSetPeriods: (periods: string[]) => void;
}) {
  const titleId = useId();
  const [pendingBulk, setPendingBulk] = useState<boolean | null>(null);
  const minuteDefault = targets?.minute_collection_default ?? targets?.targets.minute_collection_default;
  const savedPeriods = targets?.minute_periods ?? targets?.targets.minute_periods ?? [];
  const unchanged = periods.length === savedPeriods.length && periods.every(period => savedPeriods.includes(period));
  const supportedPeriods = targets?.minute_supported_periods ?? [];

  const handleClose = () => {
    if (!busy) onClose();
  };

  return (
    <>
      <ModalDialog open={open} onClose={handleClose} dismissible={!busy} labelledBy={titleId} variant="drawer">
        <div className="mr-drawer-head">
          <h2 id={titleId}>분봉·용량 설정</h2>
          <button type="button" className="ds-icon-btn" aria-label="분봉·용량 설정 닫기" disabled={busy} onClick={handleClose}>
            <X className="ds-icon ds-icon--sm" />
          </button>
        </div>

        <section className="ds-stack">
          <h3 className="mr-visually-compact">새로 받는 종목의 분봉</h3>
          <div className="ds-segment" role="radiogroup" aria-label="새로 받는 종목의 분봉 기본값">
            <button
              type="button"
              role="radio"
              aria-checked={minuteDefault === true}
              className={minuteDefault === true ? "is-active" : undefined}
              disabled={policyBlocked || busy}
              onClick={() => { if (minuteDefault !== true) onSetDefault(true); }}
            >
              분봉도 받기
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={minuteDefault === false}
              className={minuteDefault === false ? "is-active" : undefined}
              disabled={policyBlocked || busy}
              onClick={() => { if (minuteDefault !== false) onSetDefault(false); }}
            >
              일봉만
            </button>
          </div>
          {minuteDefault === undefined ? <p className="mr-inline-note">기본값을 확인하고 있어요.</p> : null}
        </section>

        <section className="mr-option-card">
          <h3>모든 종목에 한꺼번에 적용</h3>
          <div className="mr-inline-controls">
            <button
              type="button"
              className="ds-btn ds-btn--secondary ds-btn--sm"
              disabled={policyBlocked || busy}
              onClick={() => setPendingBulk(true)}
            >
              전부 분봉 받기
            </button>
            <button
              type="button"
              className="ds-btn ds-btn--secondary ds-btn--sm"
              disabled={policyBlocked || busy}
              onClick={() => setPendingBulk(false)}
            >
              전부 일봉만
            </button>
          </div>
          <p>종목별로 따로 정한 설정 {overrideCount}개가 초기화될 수 있어요.</p>
        </section>

        {market === "us" && supportedPeriods.length > 0 ? (
          <fieldset className="mr-fieldset">
            <legend>받을 분봉 주기</legend>
            <div className="mr-inline-controls">
              {supportedPeriods.map(period => (
                <label key={period} className="mr-check-label">
                  <input
                    type="checkbox"
                    checked={periods.includes(period)}
                    disabled={policyBlocked || busy}
                    onChange={event => onPeriodsChange(event.target.checked ? [...periods, period] : periods.filter(item => item !== period))}
                  />
                  {" "}{candlePeriodLabel(period)}
                </label>
              ))}
              <button
                type="button"
                className="ds-btn ds-btn--secondary ds-btn--sm"
                disabled={policyBlocked || busy || periods.length === 0 || unchanged}
                onClick={() => onSetPeriods(periods)}
              >
                저장
              </button>
            </div>
            {periods.length === 0 ? <p className="mr-inline-note">받을 주기를 하나 이상 선택하세요.</p> : null}
          </fieldset>
        ) : null}

        <section className="ds-stack">
          <h3 className="mr-visually-compact">하루 수집 시간 <span className="mr-caption">(대략적인 예상)</span></h3>
          {projection ? <DailyTimeSummary projection={projection} /> : <p className="mr-inline-note">용량 정보를 확인하고 있어요.</p>}
          <details className="mr-details">
            <summary>자세한 계산 보기</summary>
            <div className="mr-details-body">
              <CapacityProjectionCard market={market} projection={projection} scenario={targets?.call_budget_scenario} />
            </div>
          </details>
        </section>

        {market === "kr" ? (
          <p className="mr-inline-note">한국투자증권 1분봉을 수집해 3·5·15·60분 등으로 조립합니다 (한국거래소·넥스트레이드).</p>
        ) : null}
      </ModalDialog>

      <ConfirmDialog
        open={open && pendingBulk !== null}
        title="모든 종목의 분봉 설정을 바꿀까요?"
        description={`모든 종목에 ${pendingBulk ? "분봉 받기" : "일봉만"}를 한꺼번에 적용합니다. 종목별로 따로 정한 ${overrideCount}개 설정이 사라집니다.`}
        confirmLabel={pendingBulk ? "전부 분봉 받기" : "전부 일봉만"}
        cancelLabel="취소"
        busy={busy}
        onCancel={() => setPendingBulk(null)}
        onConfirm={() => {
          const enabled = pendingBulk === true;
          setPendingBulk(null);
          onBulkAll(enabled);
        }}
      />
    </>
  );
}
