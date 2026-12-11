//! L9: 캠페인 레그 순서(확정→폴백→미해석)·재개·배치 등록·낡은 map·거래소 불일치 회귀.
use super::*;
use crate::us_ticker_identity::coords::{self, identity_dir, PendingSymbolRegistration};
use crate::us_ticker_identity::identity_map::ConflictState;
use crate::us_ticker_identity::IdentityMapStore;
use chrono::Utc;

fn tmp_root(tag: &str) -> crate::test_temp::TestTempDir {
    crate::test_temp::TestTempDir::new(&format!("l9-campaign-{tag}"))
}

fn usym(symbol: &str, exchange: &str, key: Option<&str>) -> UsSymbol {
    UsSymbol {
        symbol: symbol.into(),
        exchcd: if exchange == "NYS" { "81" } else { "82" }.into(),
        exchange: exchange.into(),
        active: false,
        source: vec!["test".into()],
        security_key: key.map(str::to_owned),
        extra: BTreeMap::new(),
    }
}

fn write_manifest(root: &str, entries: &[(&str, &str)]) {
    let rows: Vec<serde_json::Value> = entries
        .iter()
        .map(|(symbol, exchange)| {
            serde_json::json!({
                "symbol": symbol,
                "exchcd": if *exchange == "NYS" { "81" } else { "82" },
                "exchange": exchange,
                "active": false,
                "source": ["test"],
            })
        })
        .collect();
    let path = manifest_path(root);
    crate::backfill_util::create_parent(&path).unwrap();
    std::fs::write(path, serde_json::to_vec(&rows).unwrap()).unwrap();
}

fn bars() -> Vec<Candle> {
    (1..=3)
        .map(|ordinal| {
            let date = NaiveDate::from_yo_opt(2026, ordinal).unwrap();
            let ts = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
            Candle::new(ts, 100.0, 101.0, 99.0, 100.0, 1.0)
        })
        .collect()
}

#[test]
fn campaign_order_is_confirmed_then_fallback_then_unresolved() {
    let daily = vec![
        usym("ZZZ", "NAS", Some("fb__exch-NAS__sym-ZZZ__g-001")),
        usym("AAA", "NYS", None),
        usym("MMM", "NYS", Some("cik-0000000002__sym-MMM__g-001")),
    ];
    let minute = vec![
        usym("BBB", "NAS", Some("cik-0000000001__sym-BBB__g-001")),
        usym("CCC", "NAS", Some("fb__exch-NAS__sym-CCC__g-001")),
    ];
    let ordered = campaign_symbol_order(daily, minute, true);
    let keys: Vec<&str> = ordered
        .iter()
        .map(|symbol| symbol.security_key.as_deref().unwrap_or(&symbol.symbol))
        .collect();
    assert_eq!(
        keys,
        vec![
            "cik-0000000001__sym-BBB__g-001",
            "cik-0000000002__sym-MMM__g-001",
            "fb__exch-NAS__sym-CCC__g-001",
            "fb__exch-NAS__sym-ZZZ__g-001",
            "AAA",
        ],
        "확정(cik) → 폴백(fb) → 미해석(티커) 묶음 순, 묶음 안은 키 순"
    );
    // D/W/M/Y 는 symbols 순서를 그대로 쓰고, 첫 레그가 확정 종목이어야 한다.
    for period in ["D", "W", "M", "Y"] {
        let first = &ordered[0];
        assert!(scope_key_of(first, true).starts_with("cik-"), "{period}");
    }
    assert!(minute_leg_order_key("cik-1", "1m") < minute_leg_order_key("fb__exch-NAS__sym-x", "1m"));
    assert!(
        minute_leg_order_key("fb__exch-NAS__sym-x", "1m")
            < minute_leg_order_key("AAA", "1m")
    );
}

#[test]
fn reordering_resume_visits_exactly_the_unfinished_legs() {
    // 순서 변경 전(ASCII) 완료 키. 완료 원장 키는 `us:{ticker}:{period}` 로 주문과 무관하다.
    let completed: HashSet<String> = ["us:AAA:D".to_string()].into_iter().collect();
    let old_order = ["AAA:D", "BBB:D", "cik-1:D"];
    let new_order = ["cik-1:D", "BBB:D", "AAA:D"];
    let visited: Vec<&str> = new_order
        .iter()
        .copied()
        .filter(|leg| !completed.contains(&format!("us:{leg}")))
        .collect();
    assert_eq!(visited, vec!["cik-1:D", "BBB:D"], "끝난 레그 재수집 0");
    let all: HashSet<&str> = old_order.into_iter().collect();
    let remaining: HashSet<&str> = all
        .into_iter()
        .filter(|leg| !completed.contains(&format!("us:{leg}")))
        .collect();
    assert_eq!(
        visited.iter().copied().collect::<HashSet<_>>(),
        remaining,
        "남은 레그 누락 0"
    );

    // 순서 변경 전 형식(`TICKER:period`)의 분봉 커서로 회전해도 레그가 사라지지 않는다.
    let mut minute = vec![("AAA", "1m"), ("BBB", "1m"), ("CCC", "1m")];
    rotate_after(
        &mut minute,
        |(symbol, period)| minute_leg_order_key(symbol, period),
        "AAA:1m",
    );
    assert_eq!(minute.len(), 3);
    assert_eq!(
        minute.iter().copied().collect::<HashSet<_>>().len(),
        3,
        "회전은 순열일 뿐이다"
    );
}

#[test]
fn batch_registration_publishes_once_and_keeps_issued_keys() {
    let dir = tmp_root("batch");
    let root = dir.as_str().to_owned();
    coords::initialize_by_id_layout(&root, "generation-1").unwrap();
    let store = IdentityMapStore::new(&identity_dir(&root));
    let before = store.load().unwrap().revision();

    let symbols = ["AAAB", "AAOG", "AAPR"];
    let pending: Vec<PendingSymbolRegistration> = symbols
        .iter()
        .map(|symbol| PendingSymbolRegistration {
            symbol,
            exchange: "NAS",
        })
        .collect();
    let outcomes = coords::register_or_observe_symbols(&root, &pending, Utc::now()).unwrap();
    let keys: Vec<_> = outcomes.into_iter().map(|outcome| outcome.unwrap()).collect();
    assert_eq!(keys.len(), 3);
    assert_eq!(
        store.load().unwrap().revision(),
        before + 1,
        "N개 등록이 잠금·publish 1회"
    );
    assert!(keys.iter().all(|key| key.as_str().starts_with("fb__exch-NAS__")));

    // 같은 종목을 다시 관측하면 발급 키를 그대로 재사용하고 revision 을 올리지 않는다.
    let outcomes = coords::register_or_observe_symbols(&root, &pending, Utc::now()).unwrap();
    let again: Vec<_> = outcomes.into_iter().map(|outcome| outcome.unwrap()).collect();
    assert_eq!(again, keys);
    assert_eq!(store.load().unwrap().revision(), before + 1);

    // 충돌 후보는 fail-closed 로 남고 목록에 사유를 돌려준다(부분 publish 없음).
    store
        .update(&keys[0], |record| {
            record.conflict_state = ConflictState::OverlappingAliasConflict;
            Ok(())
        })
        .unwrap();
    let revision = store.load().unwrap().revision();
    let conflicted = [PendingSymbolRegistration {
        symbol: "AAAB",
        exchange: "NAS",
    }];
    let outcomes = coords::register_or_observe_symbols(&root, &conflicted, Utc::now()).unwrap();
    assert!(
        outcomes[0].as_ref().unwrap_err().contains("ambiguous"),
        "{:?}",
        outcomes[0]
    );
    assert_eq!(store.load().unwrap().revision(), revision);
}

#[test]
fn writer_uses_new_map_after_external_conflict_mark() {
    let dir = tmp_root("stale");
    let root = dir.as_str().to_owned();
    coords::initialize_by_id_layout(&root, "generation-1").unwrap();
    let record =
        coords::register_or_observe_symbol(&root, "FOO", "NAS", None, None, None, Utc::now())
            .unwrap();
    let key = record.security_key().clone();
    let store = IdentityMapStore::new(&identity_dir(&root));
    store.load().unwrap(); // 프로세스 캐시를 채운다.
    let bars = bars();
    assert!(writer_coordinate(&root, "D", "FOO", None, Some("NAS"), &bars).is_ok());

    // 다른 주체가 충돌 표시로 교체한 상황을 재현한다.
    store
        .update(&key, |record| {
            record.conflict_state = ConflictState::OverlappingAliasConflict;
            Ok(())
        })
        .unwrap();
    let error = writer_coordinate(&root, "D", "FOO", None, Some("NAS"), &bars).unwrap_err();
    assert!(
        format!("{error:#}").contains("overlapping_alias_conflict"),
        "{error:#}"
    );
}

#[test]
fn exchange_mismatch_resolves_like_reads_and_is_recorded() {
    let dir = tmp_root("exchange");
    let root = dir.as_str().to_owned();
    coords::initialize_by_id_layout(&root, "generation-1").unwrap();
    let catalog = coords::register_or_observe_symbol(
        &root, "ACCS", "NYS", Some("0000843006"), None, None, Utc::now(),
    )
    .unwrap();
    let accs_key = catalog.security_key().clone();
    // 같은 심볼 두 생애가 동시에 유효하면 여전히 fail-closed 다.
    coords::register_or_observe_symbol(
        &root, "TWO", "NAS", Some("0000000001"), None, None, Utc::now(),
    )
    .unwrap();
    coords::register_or_observe_symbol(
        &root, "TWO", "NAS", Some("0000000002"), None, None, Utc::now(),
    )
    .unwrap();
    write_manifest(&root, &[("ACCS", "AMS"), ("TWO", "NAS"), ("NEWX", "NAS")]);
    crate::collection_targets::ensure_migrated(&root).unwrap();

    let universe = target_universe(&root).unwrap();
    let accs = universe.iter().find(|symbol| symbol.symbol == "ACCS").unwrap();
    assert_eq!(
        accs.security_key.as_deref(),
        Some(accs_key.as_str()),
        "카탈로그 AMS·map NYS 여도 읽기와 같이 cik 키로 해석"
    );
    let newx = universe.iter().find(|symbol| symbol.symbol == "NEWX").unwrap();
    assert_eq!(
        newx.security_key.as_deref(),
        Some("fb__exch-NAS__sym-NEWX__g-001"),
        "map 에 없으면 카탈로그 거래소로 fb__ 등록"
    );

    // 쓰기도 같은 키로 해석되고, 겹치는 두 생애는 계속 거부된다.
    let bars = bars();
    let write = writer_coordinate(&root, "D", "ACCS", None, Some("AMS"), &bars).unwrap();
    assert_eq!(
        write.security_key.as_deref(),
        Some(accs_key.as_str())
    );
    let error = writer_coordinate(&root, "D", "TWO", None, Some("NAS"), &bars).unwrap_err();
    assert!(
        format!("{error:#}").contains("overlapping_alias_conflict")
            || format!("{error:#}").contains("ambiguous"),
        "{error:#}"
    );

    let path = identity_dir(&root).join("exchange-mismatch-diagnostics.json");
    let doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(doc["schema_version"], 1);
    assert!(doc["total"].as_u64().unwrap() >= 1);
    let item = doc["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["symbol"] == "ACCS")
        .expect("ACCS 거래소 불일치 진단");
    assert_eq!(item["catalog_exchange"], "AMS");
    assert_eq!(item["identity_exchange"], "NYS");
    assert_eq!(item["security_key"], accs_key.as_str());
    assert!(doc["unresolved"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["symbol"] == "TWO"));
}

/// Contract (BT #60 N5): a by-id layout whose `identity-map.json` is absent is
/// unreadable, so even a zero-row filter fails closed instead of "nothing to
/// exclude". Callers must never treat an empty batch as proof the map exists.
#[test]
fn by_id_layout_without_identity_map_fails_closed_even_for_empty_rows() {
    let dir = tmp_root("map-absent");
    let root = dir.as_str().to_owned();
    coords::initialize_by_id_layout(&root, "generation-1").unwrap();
    coords::register_or_observe_symbol(&root, "FOO", "NAS", None, None, None, Utc::now()).unwrap();
    let coordinate = writer_coordinate(&root, "D", "FOO", None, Some("NAS"), &bars())
        .unwrap()
        .coordinate;
    assert!(crate::us_ticker_identity::filter(&root, &coordinate, &[]).is_ok());

    std::fs::remove_file(identity_dir(&root).join("identity-map.json")).unwrap();
    assert!(crate::us_ticker_identity::CoordinateGate::prepare(&root, &coordinate).is_err());
    assert!(crate::us_ticker_identity::filter(&root, &coordinate, &[]).is_err());
}
