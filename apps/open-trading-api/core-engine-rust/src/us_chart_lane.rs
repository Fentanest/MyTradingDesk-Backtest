//! Task-local chart validation context. Physical requests use the coordinator's
//! existing broker lane; chart validation has no separate token budget.
tokio::task_local! { pub(crate) static VALIDATION: bool; }
pub(crate) fn validation() -> bool {
    VALIDATION.try_with(|v| *v).unwrap_or(false)
}
