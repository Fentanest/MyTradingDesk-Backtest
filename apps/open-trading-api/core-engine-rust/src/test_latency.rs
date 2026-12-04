//! Non-blocking latency-budget record for tests (user decision 2026-11-04).
//!
//! A wall-clock latency cap must not fail a test: under host load it measures the
//! scheduler, not the product. An overrun is written straight to stderr — bypassing
//! libtest's output capture, which hides output of passing tests — so it stays visible
//! in the validation log. Logical assertions stay blocking in the tests themselves.

use std::io::Write;

pub(crate) fn record_latency_budget(test: &str, metric: &str, measured_ms: u128, budget_ms: u128) {
    if measured_ms > budget_ms {
        let _ = writeln!(
            std::io::stderr(),
            "LATENCY-BUDGET-EXCEEDED (non-blocking) test={test} metric={metric} measured_ms={measured_ms} budget_ms={budget_ms}"
        );
    }
}
