use tokio::sync::{Mutex, MutexGuard};

static KR: Mutex<()> = Mutex::const_new(());
static US: Mutex<()> = Mutex::const_new(());

pub(crate) async fn kr() -> MutexGuard<'static, ()> {
    let guard = KR.lock().await;
    assert!(!crate::candle_store::update_is_running());
    guard
}

pub(crate) async fn us() -> MutexGuard<'static, ()> {
    let guard = US.lock().await;
    assert!(!crate::us_candle_store::update_is_running());
    guard
}
