//! Pure shared read contract, also compiled by the standalone historical harness.
pub(crate) fn require_visible(_root: &str, _asset: &str, _symbol: &str) -> std::result::Result<(), String> {
    Ok(())
}
