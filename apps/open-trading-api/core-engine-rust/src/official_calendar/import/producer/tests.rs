use super::*;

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
    let root = std::env::temp_dir().join(format!("calimp-refresh-{}-{}",std::process::id(),Utc::now().timestamp_nanos_opt().unwrap()));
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
    server.join().unwrap(); fs::remove_dir_all(root).unwrap();
}
