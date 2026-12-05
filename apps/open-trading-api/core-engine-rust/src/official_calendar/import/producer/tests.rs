use super::*;

/// Waits for in-progress work (blocking fsync/CPU under host load) without failing on
/// elapsed time. `hard` is only a deadlock guard chosen below the product wait it must
/// distinguish from (reqwest 30s timeout, 5 minute interval); exceeding `soft` is a
/// non-blocking latency record via `test_latency` (2026-11-04 decision), never a failure.
async fn bounded<T>(
    label: &str,
    soft: std::time::Duration,
    hard: std::time::Duration,
    work: impl std::future::Future<Output = T>,
) -> T {
    let started = std::time::Instant::now();
    let out = tokio::time::timeout(hard, work)
        .await
        .unwrap_or_else(|_| panic!("{label}: no progress within deadlock guard {hard:?}"));
    crate::test_latency::record_latency_budget(
        "official_calendar::import::producer::tests",
        label,
        started.elapsed().as_millis(),
        soft.as_millis(),
    );
    out
}

#[tokio::test(start_paused = true)]
async fn every_completed_attempt_waits_five_minutes_without_retry_limit() {
    let mut completed = timestamp(&json!("2026-10-18T21:29:00Z")).unwrap();
    for ok in std::iter::repeat_n(false,16).chain([true,false,true]) {
        let next = next_fetch(completed);
        let start = tokio::time::Instant::now();
        tokio::time::sleep((next-completed).to_std().unwrap()).await;
        assert_eq!(start.elapsed(),std::time::Duration::from_secs(300));
        // Simulate attempt completion after variable transfer/verification time.
        completed = next + chrono::Duration::seconds(if ok {2} else {30});
    }
}

#[tokio::test]
async fn refresh_failure_without_ledger_then_publication_revocation_and_recovery() {
    use std::io::{Read,Write};
    let root_dir = crate::test_temp::TestTempDir::new("calimp-refresh");
    let root = root_dir.to_path_buf();
    let v:Value=serde_json::from_slice(&fs::read(calendar_contract::contract_dir()
        .join("fixtures/market-calendar/import-reader-v1.json")).unwrap()).unwrap();
    let source:Value=serde_json::from_str(text(&v["files"]["state.json"])).unwrap();
    let prefix=format!("bundles/{}/",text(&source["current"]["bundle"]));
    let mut m:Value=serde_json::from_str(text(&v["files"][format!("{prefix}manifest.json")])).unwrap();
    for s in m["scopes"].as_array_mut().unwrap() { s["last_checked_at"]=json!(Utc::now()-chrono::Duration::hours(1)); }
    let files:Vec<Vec<u8>>=arr(&m["files"]).iter().map(|f| text(&v["files"][format!("{prefix}{}",text(&f["path"]))]).as_bytes().to_vec()).collect();
    let raw=serde_json::to_vec(&m).unwrap();
    let mut held=m.clone(); held["scopes"][0]["validity"]=json!("held");
    let mut replies=vec![(503,b"offline".to_vec())];
    replies.push((200,raw.clone())); replies.extend(files.iter().cloned().map(|b|(200,b)));
    replies.push((200,serde_json::to_vec(&held).unwrap())); replies.extend(files.iter().map(|_|(200,b"corrupt".to_vec())));
    replies.push((200,raw)); replies.extend(files.iter().cloned().map(|b|(200,b)));
    let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base=format!("http://{}/",listener.local_addr().unwrap());
    let server=std::thread::spawn(move || {
        for (status,body) in replies {
            let (mut stream,_)=listener.accept().unwrap();
            let mut request=vec![]; let mut chunk=[0u8;1024];
            while !request.windows(4).any(|w|w==b"\r\n\r\n") {
                let n=stream.read(&mut chunk).unwrap(); assert!(n>0);request.extend_from_slice(&chunk[..n]);
            }
            write!(stream,"HTTP/1.1 {status} Response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    assert!(refresh_from(&root,&base).await.is_err());
    let failed=super::super::super::readiness(&root);
    assert_eq!(failed["publication_status"],"unpublished");
    assert_eq!(failed["last_attempt"]["ok"],false);
    assert!(failed["last_error"].as_str().is_some_and(|s|!s.is_empty()));
    println!("first failure diagnostics: {failed}");
    refresh_from(&root,&base).await.unwrap();
    let state=json_file(root.join(STORE).join("state.json")).unwrap();
    let ledger_bytes=fs::read(root.join("shared/market-calendar/market-ledger.json")).unwrap();
    assert!(!root.join(FREEZE).exists());
    assert!(refresh_from(&root,&base).await.is_err());
    let failed=json_file(root.join(STORE).join("state.json")).unwrap();
    assert_eq!(failed["current"],state["current"]);
    assert_eq!(fs::read(root.join("shared/market-calendar/market-ledger.json")).unwrap(),ledger_bytes);
    let diagnostic=diagnostics(&root,Utc::now());
    assert_eq!(diagnostic["bundle_status"],"validated");
    assert_eq!(diagnostic["last_error"],"import year hash/schema");
    assert!(arr(&diagnostic["sources"]).iter().any(|s|s["validity"]=="held" && s["freshness"]=="unverified"));
    let warned=diagnostics(&root,Utc::now()+chrono::Duration::hours(49));
    assert!(arr(&warned["sources"]).iter().any(|s|s["freshness"]=="warning"));
    let expired=diagnostics(&root,Utc::now()+chrono::Duration::days(8));
    assert!(arr(&expired["sources"]).iter().any(|s|s["freshness"]=="expired"));
    // A new invocation reads persisted state, then releases the hold only on success.
    refresh_from(&root,&base).await.unwrap();
    let recovered=json_file(root.join(STORE).join("state.json")).unwrap();
    assert_eq!(recovered["current"],state["current"]);
    assert!(diagnostics(&root,Utc::now())["last_error"].is_null());
    assert_eq!(diagnostics(&root,Utc::now())["last_attempt"]["ok"],true);
    println!("recovery diagnostics: {}",super::super::super::readiness(&root));
    server.join().unwrap(); fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn shutdown_cancels_producer_download_and_interval() {
    use std::time::Duration;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let tag = crate::candle_wal::tx_id();
    let root_dir = crate::test_temp::TestTempDir::new(&format!("calimp-stop-download-{tag}"));
    let root = root_dir.to_path_buf();
    let key = root.to_str().unwrap();
    let task = tokio::spawn({
        let base = base.clone();
        let key = key.to_owned();
        async move { run(key, &base).await }
    });
    let (connection, _) = bounded("download accept", Duration::from_secs(2), Duration::from_secs(20), listener.accept())
        .await.unwrap();
    gate::begin_shutdown(key);
    // Without cancellation the attempt would end only at the 30s reqwest timeout.
    bounded("download shutdown", Duration::from_secs(1), Duration::from_secs(20), task).await.unwrap();
    assert!(!root.join(STORE).exists());
    assert!(!root.join("shared/market-calendar/market-ledger.json").exists());
    drop(connection);

    // An immediate HTTP failure completes the attempt and enters the wait.
    let root_dir = crate::test_temp::TestTempDir::new(&format!("calimp-stop-interval-{tag}"));
    let root = root_dir.to_path_buf();
    let key = root.to_str().unwrap();
    let task = tokio::spawn({
        let key = key.to_owned();
        async move { run(key, &base).await }
    });
    let (mut connection, _) = bounded("interval accept", Duration::from_secs(2), Duration::from_secs(20), listener.accept())
        .await.unwrap();
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut request = [0; 1024];
    assert!(connection.read(&mut request).await.unwrap() > 0);
    connection.write_all(b"HTTP/1.1 503 Offline\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
    bounded("failed attempt state", Duration::from_secs(2), Duration::from_secs(20), async {
        while !root.join(STORE).join("state.json").exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }).await;
    assert!(!task.is_finished());
    gate::begin_shutdown(key);
    // Without cancellation the task would sleep the 5 minute interval.
    bounded("interval shutdown", Duration::from_secs(1), Duration::from_secs(60), task).await.unwrap();
    assert!(!root.join("shared/market-calendar/market-ledger.json").exists());
    fs::remove_dir_all(&root).unwrap();
}

struct PublicationPause {
    root: std::path::PathBuf,
    entered: tokio::sync::oneshot::Sender<()>,
    release: std::sync::mpsc::Receiver<()>,
}

static PUBLICATION_PAUSE: std::sync::Mutex<Option<PublicationPause>> =
    std::sync::Mutex::new(None);

pub(super) fn pause_before_ledger_publication(root: &Path) {
    let pause = {
        let mut pending = PUBLICATION_PAUSE.lock().unwrap();
        pending.as_ref().is_some_and(|p| p.root == root).then(|| pending.take().unwrap())
    };
    if let Some(pause) = pause {
        pause.entered.send(()).unwrap();
        pause.release.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
    }
}

#[tokio::test]
async fn shutdown_drains_admitted_calendar_install_and_publishes_both_files() {
    use std::time::Duration;

    let root_dir = crate::test_temp::TestTempDir::new("calimp-stop-install");
    let root = root_dir.to_path_buf();
    let fixture = json_file(calendar_contract::contract_dir()
        .join("fixtures/market-calendar/import-reader-v1.json")).unwrap();
    let original: Value = serde_json::from_str(text(&fixture["files"]["state.json"])).unwrap();
    let prefix = format!("bundles/{}/", text(&original["current"]["bundle"]));
    let raw = text(&fixture["files"][format!("{prefix}manifest.json")]).as_bytes().to_vec();
    let manifest = manifest(&raw).unwrap();
    let mut files: BTreeMap<String, Vec<u8>> = arr(&manifest["files"]).iter().map(|file| {
        let path = text(&file["path"]);
        (path.to_owned(), text(&fixture["files"][format!("{prefix}{path}")]).as_bytes().to_vec())
    }).collect();
    files.insert("manifest.json".into(), raw);
    let app = axum::Router::new().route("/:name", axum::routing::get(
        move |axum::extract::Path(name): axum::extract::Path<String>| {
            let body = files.get(&name).cloned();
            async move { body.ok_or(axum::http::StatusCode::NOT_FOUND) }
        },
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
    let key = root.to_str().unwrap();
    let (entered, running) = tokio::sync::oneshot::channel();
    let (release, go) = std::sync::mpsc::channel();
    *PUBLICATION_PAUSE.lock().unwrap() = Some(PublicationPause {
        root: root.clone(),
        entered,
        release: go,
    });
    let task = tokio::spawn({
        let key = key.to_owned();
        async move { run(key, &base).await }
    });
    bounded("install reaches publication", Duration::from_secs(2), Duration::from_secs(60), running).await.unwrap();
    gate::begin_shutdown(key);
    let drain = gate::wait_for_writers_drained(key, Duration::from_secs(60));
    tokio::pin!(drain);
    assert!(tokio::time::timeout(Duration::from_millis(25), &mut drain).await.is_err());
    let state = json_file(root.join(STORE).join("state.json")).unwrap();
    assert_eq!(state["current"]["bundle"], original["current"]["bundle"]);
    assert!(!root.join("shared/market-calendar/market-ledger.json").exists());
    release.send(()).unwrap();
    drain.await.unwrap();
    bounded("install shutdown", Duration::from_secs(1), Duration::from_secs(60), task).await.unwrap();
    let ledger = ledger::read_market_calendar_inputs(key).unwrap();
    assert_eq!(state["last_attempt"]["ok"], true);
    assert!(!ledger.entries.is_empty());
    assert!(Bundle::load(&root).is_ok());
    server.abort();
    fs::remove_dir_all(&root).unwrap();
}
