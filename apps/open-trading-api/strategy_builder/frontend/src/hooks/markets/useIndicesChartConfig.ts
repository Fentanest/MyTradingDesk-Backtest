"use client";

import { useState } from "react";
import {
  type IndicesChartTool,
  type IndicesChartType,
  type IndicesIndicatorConfig,
  type IndicesRangePreset,
} from "@/components/board/indices/IndicesWorkbenchChart";

const DEFAULT_INDICATORS: IndicesIndicatorConfig = {
  ma20: true,
  ma50: true,
  ma100: true,
  ma200: true,
  volume: true,
};

/**
 * Pure chart/toolbar UI configuration for the indices desk. None of these
 * setters are referenced inside effects, so grouping them here keeps the page's
 * direct useState count down without any `exhaustive-deps` impact. `timeframe`
 * deliberately stays in the page since it drives the data-fetch effects.
 */
export function useIndicesChartConfig() {
  const [normalize, setNormalize] = useState(false);
  const [chartType, setChartType] = useState<IndicesChartType>("candles");
  const [indicators, setIndicators] =
    useState<IndicesIndicatorConfig>(DEFAULT_INDICATORS);
  const [rangePreset, setRangePreset] = useState<IndicesRangePreset>("1Y");
  const [tool, setTool] = useState<IndicesChartTool>("cursor");
  const [showIndicatorsPanel, setShowIndicatorsPanel] = useState(false);
  const [showSettingsPanel, setShowSettingsPanel] = useState(false);
  const [rightPanelVisible, setRightPanelVisible] = useState(true);
  const [isExpanded, setIsExpanded] = useState(false);
  const [clearDrawingsToken, setClearDrawingsToken] = useState(0);
  const [resetViewToken, setResetViewToken] = useState(0);
  const [drawingCount, setDrawingCount] = useState(0);

  return {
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
    showIndicatorsPanel,
    setShowIndicatorsPanel,
    showSettingsPanel,
    setShowSettingsPanel,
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
  };
}
