import { formatDegradation } from "@/lib/api/backtest-optimization";
import type { WalkForwardSummary } from "@/types/backtest";

function score(value: number | null): string {
  return typeof value === "number" && Number.isFinite(value) ? value.toFixed(3) : "-";
}

export function WalkForwardTable({ summary, paramLabel }: {
  summary: WalkForwardSummary;
  paramLabel: (name: string) => string;
}) {
  return (
    <div className="ds-card ds-stack" data-testid="walk-forward-result">
      <strong>워크포워드 결과 ({summary.mode === "rolling" ? "롤링" : "앵커드"} · {summary.folds.length}개 폴드)</strong>
      <p className="ds-data-sm">
        목적함수 {summary.objective} · 검증 구간만 이어 붙인 수익률 {summary.oos_return_pct.toFixed(2)}% ·
        평균 열화율 {formatDegradation(summary.mean_degradation_ratio)}
      </p>
      <div style={{ overflowX: "auto" }}>
        <table className="ds-table">
          <thead>
            <tr>
              <th>폴드</th><th>학습 구간</th><th>검증 구간</th><th>선정 설정</th>
              <th>학습 점수</th><th>검증 점수</th><th>학습 수익률</th><th>검증 수익률</th><th>열화율</th>
            </tr>
          </thead>
          <tbody>
            {summary.folds.map(fold => (
              <tr key={fold.fold_index}>
                <td>{fold.fold_index}</td>
                <td>{fold.train_start}~{fold.train_end}</td>
                <td>{fold.oos_start}~{fold.oos_end}</td>
                <td>{Object.entries(fold.selected_params).map(([name, value]) => `${paramLabel(name)}: ${value}`).join(" · ") || "-"}</td>
                <td>{score(fold.is_score)}</td>
                <td>{score(fold.oos_score)}</td>
                <td>{fold.is_return_pct.toFixed(2)}%</td>
                <td>{fold.oos_return_pct.toFixed(2)}%</td>
                <td>{formatDegradation(fold.degradation_ratio)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="ds-caption">
        폴드마다 학습 구간 자료만으로 모든 후보를 평가해 하나를 고르고, 그 설정을 이후 검증 구간에서만 평가했습니다.
        열화율 = (학습 점수 − 검증 점수) ÷ |학습 점수|.
      </p>
    </div>
  );
}
