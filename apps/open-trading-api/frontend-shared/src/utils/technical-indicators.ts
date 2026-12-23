export type OhlcPoint = {
  high: number;
  low: number;
  close: number;
};

export function movingAverage(values: number[], period: number) {
  const series: Array<number | null> = [];
  let windowSum = 0;
  for (let index = 0; index < values.length; index += 1) {
    windowSum += values[index];
    if (index >= period) {
      windowSum -= values[index - period];
    }
    if (index >= period - 1) {
      series.push(windowSum / period);
    } else {
      series.push(null);
    }
  }
  return series;
}

export function exponentialMovingAverage(
  values: number[],
  period: number,
): Array<number | null> {
  const series: Array<number | null> = Array.from(
    { length: values.length },
    () => null,
  );
  if (period <= 0 || period > values.length) return series;
  const multiplier = 2 / (period + 1);
  let seed = 0;
  for (let index = 0; index < period; index += 1) seed += values[index];
  let prev = seed / period;
  series[period - 1] = prev;
  for (let index = period; index < values.length; index += 1) {
    prev = values[index] * multiplier + prev * (1 - multiplier);
    series[index] = prev;
  }
  return series;
}

export function computeRsiSeries(values: number[], period = 14) {
  const series: Array<number | null> = Array.from(
    { length: values.length },
    () => null,
  );
  if (values.length <= period) return series;

  let gain = 0;
  let loss = 0;
  for (let index = 1; index <= period; index += 1) {
    const delta = values[index] - values[index - 1];
    if (delta >= 0) {
      gain += delta;
    } else {
      loss += Math.abs(delta);
    }
  }

  let avgGain = gain / period;
  let avgLoss = loss / period;
  series[period] = avgLoss === 0 ? 100 : 100 - 100 / (1 + avgGain / avgLoss);

  for (let index = period + 1; index < values.length; index += 1) {
    const delta = values[index] - values[index - 1];
    const currentGain = delta > 0 ? delta : 0;
    const currentLoss = delta < 0 ? Math.abs(delta) : 0;
    avgGain = (avgGain * (period - 1) + currentGain) / period;
    avgLoss = (avgLoss * (period - 1) + currentLoss) / period;
    if (avgLoss === 0) {
      series[index] = 100;
    } else {
      const relativeStrength = avgGain / avgLoss;
      series[index] = 100 - 100 / (1 + relativeStrength);
    }
  }

  return series;
}

export function computeBollingerSeries(
  values: number[],
  period: number,
  multiplier: number,
) {
  const mid = movingAverage(values, period);
  const upper: Array<number | null> = [];
  const lower: Array<number | null> = [];

  for (let index = 0; index < values.length; index += 1) {
    if (index < period - 1) {
      upper.push(null);
      lower.push(null);
      continue;
    }
    const slice = values.slice(index - period + 1, index + 1);
    const average = mid[index] ?? 0;
    const variance =
      slice.reduce((sum, value) => sum + (value - average) ** 2, 0) /
      slice.length;
    const deviation = Math.sqrt(variance);
    upper.push(average + deviation * multiplier);
    lower.push(average - deviation * multiplier);
  }

  return { mid, upper, lower };
}

export function computeMacdSeries(
  values: number[],
  fast = 12,
  slow = 26,
  signalPeriod = 9,
) {
  const emaFast = exponentialMovingAverage(values, fast);
  const emaSlow = exponentialMovingAverage(values, slow);
  const line: Array<number | null> = values.map((_, index) => {
    const f = emaFast[index];
    const l = emaSlow[index];
    return f !== null && l !== null ? f - l : null;
  });
  const signal: Array<number | null> = values.map(() => null);
  const start = line.findIndex((value) => value !== null);
  if (start >= 0) {
    const tail = line.slice(start) as number[];
    exponentialMovingAverage(tail, signalPeriod).forEach((value, offset) => {
      signal[start + offset] = value;
    });
  }
  const histogram: Array<number | null> = line.map((value, index) => {
    const s = signal[index];
    return value !== null && s !== null ? value - s : null;
  });
  return { line, signal, histogram };
}

export function computeStochasticSeries<T extends OhlcPoint>(
  points: T[],
  period: number,
  signalPeriod: number,
) {
  const k: Array<number | null> = [];
  for (let index = 0; index < points.length; index += 1) {
    if (index < period - 1) {
      k.push(null);
      continue;
    }
    const slice = points.slice(index - period + 1, index + 1);
    const low = Math.min(...slice.map((point) => point.low));
    const high = Math.max(...slice.map((point) => point.high));
    if (high === low) {
      k.push(50);
      continue;
    }
    k.push(((points[index].close - low) / (high - low)) * 100);
  }

  const d: Array<number | null> = [];
  for (let index = 0; index < k.length; index += 1) {
    if (index < period - 1 + signalPeriod - 1) {
      d.push(null);
      continue;
    }
    const slice = k
      .slice(index - signalPeriod + 1, index + 1)
      .filter((value): value is number => value !== null);
    d.push(slice.reduce((sum, value) => sum + value, 0) / slice.length);
  }

  return { k, d };
}

export function computeAtrSeries<T extends OhlcPoint>(
  points: T[],
  period: number,
) {
  const ranges = points.map((point, index) => {
    if (index === 0) return point.high - point.low;
    return Math.max(
      point.high - point.low,
      Math.abs(point.high - points[index - 1].close),
      Math.abs(point.low - points[index - 1].close),
    );
  });
  const series: Array<number | null> = ranges.map(() => null);
  if (period <= 0 || period > ranges.length) return series;
  let prev = 0;
  for (let index = 0; index < period; index += 1) prev += ranges[index];
  prev /= period;
  series[period - 1] = prev;
  for (let index = period; index < ranges.length; index += 1) {
    prev = (prev * (period - 1) + ranges[index]) / period;
    series[index] = prev;
  }
  return series;
}

export function latestDefinedNumber(
  series: Array<number | null> | number[],
): number {
  for (let index = series.length - 1; index >= 0; index -= 1) {
    const value = series[index];
    if (typeof value === "number" && Number.isFinite(value)) {
      return value;
    }
  }
  return 0;
}

export function sparklinePath(
  values: number[],
  width = 120,
  height = 44,
) {
  if (values.length === 0) return "";
  const min = Math.min(...values);
  const max = Math.max(...values);
  const range = Math.max(max - min, 1e-6);
  return values
    .map((value, index) => {
      const x =
        values.length === 1 ? width / 2 : (index / (values.length - 1)) * width;
      const y = height - ((value - min) / range) * height;
      return `${index === 0 ? "M" : "L"} ${x.toFixed(2)} ${y.toFixed(2)}`;
    })
    .join(" ");
}
