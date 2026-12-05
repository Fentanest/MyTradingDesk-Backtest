use super::*;

/// Invoked by loopback_test.py in an isolated process with a scrubbed HTTP
/// environment. The production SEC endpoints cannot be selected here.
#[tokio::test]
#[ignore = "run by sec_sync/loopback_test.py"]
async fn loopback_worker() {
    let root = PathBuf::from(env::var_os("B33B_TEST_ROOT").unwrap());
    let files = Url::parse(&env::var("B33B_TEST_URL").unwrap()).unwrap();
    assert_eq!(files.scheme(), "http");
    assert_eq!(files.host_str(), Some("127.0.0.1"));
    match sync_from(&root, &root, &files).await {
        Ok(outcome) => println!("{}", outcome.diagnostic()),
        Err(error) => println!("sec_cik_sync error: {error:#}"),
    }
}
