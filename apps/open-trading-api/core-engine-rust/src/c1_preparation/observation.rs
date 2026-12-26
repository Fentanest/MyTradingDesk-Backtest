//! C1 consumer facts. Capture labels are diagnostic, not loss-free proof.
//! Anchors never move on reconnect/expiry; metadata absence is not explicit loss.

#[allow(unused_imports)]
pub use super::observation_core::{canonical, digest, source_key, Anchor, SourceIdentity};
#[cfg(test)]
pub use super::observation_core::{
    aggregate_grid, capture_fact, eligible, first_trade_ns, lookup_key, requirements_revision,
    session_values, Observation,
};
