//! Prometheus KIS outbound metrics facade (formats `origin=\"{}\"` labels via
//! [`crate::observability_core`]).

#[allow(unused_imports)]
pub use crate::observability_core::{record_call, render};

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn rendered_kis_metrics_keep_execution_and_market_data_origins_separate() {
        record_call(
            "market_data",
            "prod",
            "GET",
            "domestic_stock",
            "FHKST01010100",
            200,
            Some("0"),
            Duration::from_millis(10),
        );
        record_call(
            "execution",
            "prod",
            "POST",
            "domestic_stock",
            "TTTC0802U",
            200,
            Some("0"),
            Duration::from_millis(10),
        );
        let output = render();
        assert!(output.contains("origin=\"market_data\""));
        assert!(output.contains("origin=\"execution\""));
    }
}
