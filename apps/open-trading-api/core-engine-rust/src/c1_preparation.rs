//! N16-C1 observation contracts shared by control, persistence and evaluation.
//! Existing indicator dispatch, graph execution and N2 slot ownership remain the
//! computation owners; these helpers only make availability and resource limits
//! explicit at their existing call boundaries.
// The strict IJ_ wire consumer is staged for contract validation only. Calling
// it from strategy evaluation remains forbidden until the threshold follow-up.
#[allow(dead_code)]
pub(crate) mod index_observation;
pub(crate) mod observation;
pub(crate) mod observation_core;
pub(crate) mod preparation;
pub(crate) mod requirements;
#[cfg(test)]
mod tests;
