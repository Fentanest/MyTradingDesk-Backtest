//! Cross-sectional (횡단면) ranking primitives for value/quant screens
//! (개선계획 테마 E §1.5 Layer 2). Pure + unit-tested.
//!
//! Per-symbol fundamentals only let a strategy say "ROE > 10%". Cross-sectional
//! screens ("top-decile ROE", "cheapest 20% by PER") need the whole universe's
//! values together. The watch-bot computes these over the working set and injects
//! the result back into each symbol's fundamentals map under derived keys
//! (`roe_pct`, `roe_rank`, `roe_z`), so the existing `fund.*` operand path then
//! resolves `fund.roe_pct > 90` with no new operand type — composing Magic
//! Formula / Piotroski-style screens out of the primitives the desk already has.

/// Percentile rank (0–100) of each value among the finite values. Uses the
/// mid-rank convention (`(below + 0.5*equal) / n * 100`) so ties share a fair
/// percentile. `None`/non-finite entries map to `None` (excluded from the base).
pub fn percentile_ranks(values: &[Option<f64>]) -> Vec<Option<f64>> {
    let finite: Vec<f64> = values
        .iter()
        .filter_map(|v| v.filter(|x| x.is_finite()))
        .collect();
    let n = finite.len();
    if n == 0 {
        return vec![None; values.len()];
    }
    values
        .iter()
        .map(|entry| {
            let v = (*entry).filter(|x| x.is_finite())?;
            let below = finite.iter().filter(|&&x| x < v).count() as f64;
            let equal = finite.iter().filter(|&&x| x == v).count() as f64;
            Some(((below + 0.5 * equal) / n as f64) * 100.0)
        })
        .collect()
}

/// Z-score of each finite value vs the population mean/stddev. `None` when fewer
/// than two finite values or zero variance.
pub fn zscores(values: &[Option<f64>]) -> Vec<Option<f64>> {
    let finite: Vec<f64> = values
        .iter()
        .filter_map(|v| v.filter(|x| x.is_finite()))
        .collect();
    if finite.len() < 2 {
        return vec![None; values.len()];
    }
    let mean = finite.iter().sum::<f64>() / finite.len() as f64;
    let var = finite.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / finite.len() as f64;
    let std = var.sqrt();
    if std <= f64::EPSILON {
        return vec![None; values.len()];
    }
    values
        .iter()
        .map(|entry| (*entry).filter(|x| x.is_finite()).map(|v| (v - mean) / std))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(v: &[f64]) -> Vec<Option<f64>> {
        v.iter().map(|x| Some(*x)).collect()
    }

    #[test]
    fn percentile_ranks_rank_within_universe() {
        // [10,20,30,40] → mid-rank percentiles 12.5/37.5/62.5/87.5.
        let p = percentile_ranks(&some(&[10.0, 20.0, 30.0, 40.0]));
        assert_eq!(p[0], Some(12.5));
        assert_eq!(p[3], Some(87.5));
        // Top value is in the top decile-ish; a `> 80` screen would pick only it.
        assert!(p[3].unwrap() > 80.0 && p[2].unwrap() < 80.0);
    }

    #[test]
    fn percentile_handles_missing_and_ties() {
        let p = percentile_ranks(&[Some(5.0), None, Some(5.0), Some(9.0)]);
        // n=3 finite. The two 5.0 tie at (0 below + 0.5*2)/3*100 = 33.33.
        assert!((p[0].unwrap() - 33.3333).abs() < 1e-3);
        assert_eq!(p[1], None);
        assert!((p[3].unwrap() - 83.3333).abs() < 1e-3);
    }

    #[test]
    fn zscores_standardize_and_guard_edge_cases() {
        let z = zscores(&some(&[1.0, 2.0, 3.0]));
        // mean 2, std sqrt(2/3); middle value → 0.
        assert!((z[1].unwrap()).abs() < 1e-9);
        assert!(z[0].unwrap() < 0.0 && z[2].unwrap() > 0.0);
        // Zero variance / too few → None.
        assert_eq!(zscores(&some(&[5.0, 5.0])), vec![None, None]);
        assert_eq!(zscores(&some(&[5.0])), vec![None]);
    }
}
