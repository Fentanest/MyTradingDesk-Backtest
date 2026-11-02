"""Static ownership and fail-closed contracts for the N1 dual ledgers.

The gateway may collect exact calendar evidence, but only core-engine projects
the canonical calendar and series-date ledgers. Product reads consume that
projection without a broker call. Reconcile caps retain the last good snapshot;
weakening a cap into partial publication is forbidden.
"""

from pathlib import Path

import yaml


ROOT = Path(__file__).resolve().parents[2]
GO_CALENDAR = ROOT / "apps/open-trading-api/api-gateway-go/handlers/market_calendar.go"
RUST_LEDGER = ROOT / "apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs"


def test_market_freshness_reads_the_canonical_ledger_without_toss_or_provider_io():
    calendar = GO_CALENDAR.read_text(encoding="utf-8")

    assert '"market-ledger.json"' in calendar
    assert "readMarketLedger" in calendar
    # P1: the WTS index-freshness reader (market_index_freshness.go) was
    # unreachable and is deleted; no gateway code may hold a Toss client.
    assert not (ROOT / "apps/open-trading-api/api-gateway-go/handlers/market_index_freshness.go").exists()
    assert not (ROOT / "apps/open-trading-api/api-gateway-go/toss").exists()


def test_core_owns_three_state_calendar_and_five_state_series_contracts():
    source = RUST_LEDGER.read_text(encoding="utf-8")

    for state in ("ConfirmedOpen", "ConfirmedClosed", "Unverified"):
        assert state in source
    for state in ("Complete", "NoTrade", "Partial", "Retry", "Terminal"):
        assert state in source
    for field in (
        "attempt_count",
        "next_retry_at",
        "last_error_class",
        "listing_start_proof",
        "listing_end_proof",
        "eligibility_start_proof",
        "eligibility_end_proof",
        "proof_id",
        "request_hash",
    ):
        assert f"pub {field}:" in source
    assert "RECENT_CALENDAR_DAYS: i64 = 30" in source
    assert "no_trade_proved_by_daily" in source
    # N14-A: seed and provider facts enter one accumulator independently. A
    # literal sequential-merge expression no longer proves this ownership rule;
    # the N14-A runtime suite covers conflicts, LS zero, and all permutations.
    for evidence in ("ls_us_spx_dji_intersection", "us_exact_date_provider",
                     "accumulator.extend(entries.into_values())", "accumulator.finalize()"):
        assert evidence in source
    assert "ls_zero" in source


def test_reconcile_caps_and_last_good_retention_are_explicit_in_compose():
    source = RUST_LEDGER.read_text(encoding="utf-8")
    compose = yaml.safe_load((ROOT / "docker-compose.yml").read_text(encoding="utf-8"))
    environment = compose["services"]["core-engine"]["environment"]

    for key in (
        "N1_RECONCILE_MAX_SERIES",
        "N1_RECONCILE_MAX_BYTES",
        "N1_RECONCILE_MAX_ENTRIES",
        "N1_RECONCILE_MAX_WALL_SECONDS",
    ):
        assert key in environment
        assert key in source
    assert "last_good_retained: true" in source
    publication_at = source.index("DurableReplace::new(&series_ledger_path(root))")
    commit_at = source.index("publication.commit()", publication_at)
    entry_cap_at = source.index("reconcile entry cap exceeded", publication_at, commit_at)
    assert publication_at < entry_cap_at < commit_at

# M2 exact caller boundary ownership. Each named function is selected explicitly;
# source discovery may not generate its own allowlist or treat no match as PASS.
# Mutating helpers acquire a typed permit, or borrow their caller's typed permit,
# before quarantine/proof/staging/CSV work. Rust compilation checks propagation.
M2_GUARDED = {
    "candle_store.rs": {
        "merge_write_from_source": "validate_or_quarantine(",
        "replace_write": "file_lock(",
        "write_candles_with_permit": "validate_or_quarantine(",
        "migrate_legacy_layout": "create_dir_all(",
    },
    "us_candle_store.rs": {
        "merge_write_source": "validate_or_quarantine(",
        "load_progress_checked": "COMPLETION_LEDGER_IO.lock()",
    },
    "candle_ingestion.rs": {
        "merge_write": "validate_or_quarantine(",
        "stage_page_and_commit": "validate_or_quarantine(",
        # ingest_one delegates to the clock-injected implementation. The proof
        # write and its runtime admission both live in that implementation.
        "ingest_one_with_clock": "persist_provider_proof(",
    },
    "candle_wal.rs": {
        "commit_steps": "create_parent(",
        "recover_file": "records(",
        "commit_new": "ensure_new_wal_ready(",
        "recover_new_wal": "file_lock(",
        "new_projection_from_wal": "crate::series_ledger_store::writer::redo_wal_summary(",
    },
    "series_ledger_store/writer.rs": {"with_projection_input": "prepare_existing("},
    # Explicit read-only dependencies, not additional mutation owners.
    "candle_wal/startup.rs": {},
    "candle_audit.rs": {},
    "candle_audit/quarantine.rs": {},
    "candle_wal/frames.rs": {},
    "data_integrity_ledger.rs": {
        "apply_wal_image": "SERIES_WRITE_LOCK",
        "reconcile_series_under_lease": "SERIES_WRITE_LOCK",
    },
}


def _m2_function(source, name):
    import re
    marker = re.search(r"\bfn " + re.escape(name) + r"(?:<[^\n]*>)?\(", source)
    assert marker, f"missing function: {name}"
    # Stop at the next top-level function declaration; nested closures stay in
    # scope. The required admission and first mutation must both be selected.
    following = re.search(r"\n(?:pub(?:\([^\n]*\))? )?(?:async )?fn ", source[marker.end():])
    end = marker.end() + following.start() if following else len(source)
    return source[marker.start():end]


def _m2_check_boundaries(sources):
    selected = 0
    for filename, functions in M2_GUARDED.items():
        assert filename in sources, f"missing source: {filename}"
        for name, mutation in functions.items():
            function = _m2_function(sources[filename], name)
            assert mutation in function, f"no mutation selected: {filename}:{name}"
            boundary = function.index(mutation)
            admission = [function.find(token) for token in (
                "series_ledger_store::runtime_write(", "series_ledger_store::legacy_write(",
                "series_ledger_store::runtime_write_after_contention(",
                "permit.check_coordinate(", "lease.check_root(",
            )]
            if (filename, name) == ("candle_wal.rs", "recover_new_wal"):
                admission.append(function.find("validate_recovery_scope(root, &c, permit, &path)?;"))
            assert any(0 <= at < boundary for at in admission), f"unguarded mutation: {filename}:{name}"
            selected += 1
    # The original 13 plus v2 commit, startup redo, shared redo and hot writer.
    assert selected == 17, selected
    _m2_check_new_wal_redo(sources)
    return selected


def _m2_read_only(code):
    for forbidden in (
        "records(", "isolate(", "append(", "apply_wal_rows(", "apply_wal_image(", "redo_wal_rows(",
        "redo_wal_summary(", "with_projection_input(", "with_wal_projection(", "with_wal_image_projection(", "redo_new_coordinate(", "terminalize_new_projection(", "immutable(", "remove_file(", "set_len(", "fs::write(", "write_all(", "write_synced(", "set_projection_pending(",
    ):
        # decode_records is pure and deliberately shares the frame decoder.
        assert forbidden not in code.replace("decode_records(", "decode_frames("), forbidden


def _m2_check_new_wal_redo(sources):
    import re
    source = sources["candle_wal.rs"]
    # Exact call arguments prove acquisition/borrowing, not just the presence of
    # a permit-looking token somewhere before a mutation in the same function.
    compact = lambda text: re.sub(r"\s+", "", text)
    assert "recover(root,RecoveryContext::Runtime)" in compact(_m2_function(source, "recover_all"))
    assert "recover(root,RecoveryContext::Startup)" in compact(_m2_function(source, "recover_startup"))
    startup = _m2_function(source, "recover")
    stages = (
        "let result = crate::candle_store::period_reset::recover_all(root);",
        "result?;",
        "let result = crate::candle_trash::recover_started(root);",
        "result?;",
        "let result = recover_wals(root, None, context);",
    )
    offset = 0
    for token in stages:
        at = startup.find(token, offset)
        assert at >= 0, f"missing or out-of-order startup stage: {token}"
        offset = at + len(token)
    admitted = _m2_function(source, "recover_wals")
    assert "returnrecover_new_wal(root,&owner.try_new_write()?,selected,context);" in compact(admitted)
    recovery = _m2_function(source, "recover_new_wal")
    assert "permit: &NewWritePermit" in recovery
    assert "match recover_new_coordinate(root, &c, permit, &path) {" in recovery
    assert "context==RecoveryContext::Startup&&startup::settled(root,&c,permit,&path)?" in compact(recovery)
    assert recovery.index("validate_recovery_scope(") < recovery.index("lock.try_lock()") < recovery.index("startup::settled(") < recovery.index("recover_new_coordinate(")
    _m2_read_only(sources["candle_audit.rs"])
    audit = sources["candle_audit.rs"]
    assert "None," in _m2_function(audit, "inspect")
    assert "Some(context)" in _m2_function(audit, "inspect_and_record")
    assert "_csv: tokio::sync::OwnedMutexGuard<()>" in audit
    assert "lease: &'a AuditLease" in audit
    publisher = sources["candle_audit/quarantine.rs"]
    assert "impl AuditFenceGuard<'_>" in publisher
    publication = _m2_function(publisher, "record")
    assert "self," in publication
    assert publication.index("checked(") < publication.index(".atomic_write(")
    assert "AtomicMode::CreateOnly" in publication
    assert publication.index(".atomic_write(") < publication.index('Some("audit_evidence_conflict")')
    assert 'Some("audit_marker_durability_unknown")' in publication
    assert "block_startup_writes(" in publication

    classification = sources["candle_wal/startup.rs"]
    _m2_read_only(classification)
    settled = _m2_function(classification, "settled_inner")
    assert "permit: &NewWritePermit" in settled
    assert settled.count("permit.check_coordinate(Path::new(root), c)?;") == 2
    assert settled.index("permit.check_coordinate(") < settled.index("current_recovery_view(permit)") < settled.rindex("permit.check_coordinate(")
    assert "transaction(observed, view)" in settled
    transaction = _m2_function(classification, "transaction")
    assert "frames::Frames::open(path, view)" in transaction
    assert "decode_transaction(frames)" in transaction
    transaction_decoder = _m2_function(classification, "decode_transaction")
    assert "frames.next()" in transaction_decoder and "frames.complete" in transaction_decoder
    frames = sources["candle_wal/frames.rs"].split("\n#[cfg(test)]", 1)[0]
    _m2_read_only(frames)
    assert "reader.read_exact(&mut bytes[HEADER..])?;" in frames
    assert "decode_records(&bytes)?" in frames
    scope = _m2_function(source, "validate_recovery_scope")
    assert "permit.check_coordinate(Path::new(root), c)?;" in scope
    assert "fresh.metadata_entry(c)" in re.sub(r"\s+", "", scope)
    assert 'wal.with_extension("coordinate")' in scope
    classified = _m2_function(source, "recover_new_coordinate")
    assert "new_projection_from_wal(root, c, fresh, wal, Some(permit))" in classified
    assert "current_recovery_view(permit)" in classified
    refresh = _m2_function(source, "current_recovery_view")
    assert "permit.view().active() == Some(&active)" in refresh and "handle.try_read_view()" in refresh
    assert classified.count("validate_recovery_scope(root, c, permit, wal)?;") == 2
    assert classified.index("validate_recovery_scope(") < classified.index("new_projection_from_wal(") < classified.rindex("validate_recovery_scope(")
    access = _m2_function(source, "ensure_new_wal_ready")
    assert "permit: &NewWritePermit" in access
    assert "recover_new_coordinate(root, coordinate, permit, &wal)?;" in access
    commit = _m2_function(source, "commit_new")
    assert "permit: &NewWritePermit" in commit
    assert "ensure_new_wal_ready(permit, root, &c)?;" in commit

    observer = _m2_function(source, "new_projection")
    assert "new_projection_from_wal(root, c, view, &wal_path(root, c), None)" in observer
    _m2_read_only(observer)
    shared = _m2_function(source, "new_projection_from_wal")
    assert "redo: Option<&NewWritePermit>" in shared
    assert "observed != wal_path(root, c)" in shared
    assert "startup::transaction(observed, view)?" in shared
    new_start = shared.index("if view.metadata_entry(c)?.is_none() {")
    new_end = shared.index("    let coordinate = view.coordinate(c)?;", new_start)
    new_branch = shared[new_start:new_end]
    # The replacement PREPARE recovery still requires the borrowed write
    # permit. Readers return before either ABORT or COMMIT can mutate the WAL.
    assert "if !committed && (!replace_image || redo.is_none()) {" in shared
    prepare_gate = shared.index("if !committed && (!replace_image || redo.is_none()) {")
    prepare_exit = shared.index("return Ok(ProjectionCheck::MissingOrStaleReceipt);", prepare_gate)
    abort_start = shared.index("    if !committed && old_sha.as_deref()")
    abort_end = shared.index("    if actual_sha != new_sha {", abort_start)
    commit_start = shared.index("    if !committed {", abort_end)
    assert prepare_gate < prepare_exit < abort_start < abort_end < commit_start < new_start
    abort = shared[abort_start:abort_end]
    assert "crate::candle_authority::verify(root, c, &mut staged, None)?;" in abort and "&Record::Abort { tx_id }" in abort
    assert abort.index("crate::candle_authority::verify(") < abort.index("append(") < abort.index("fs::remove_file(temp)?;")
    assert "&Record::Commit" in shared[commit_start:new_start]
    _m2_read_only(shared[:abort_start])
    _m2_read_only(shared[abort_end:commit_start])
    assert "let Some(permit) = redo.filter(|_| !applied) else {" in new_branch
    assert new_branch.index("return Ok(ProjectionCheck::MissingOrStaleReceipt)") < new_branch.index("writer::redo_new_coordinate(") < new_branch.index("terminalize_new_projection(")
    assert shared.index("if !committed") < shared.index("crate::candle_authority::verify(") < new_start
    _m2_read_only(new_branch[:new_branch.index("let commit =")])
    gate_start = shared.index("let Some(permit) = redo.filter(|_| !applied) else {", new_end)
    gate_end = shared.index("    };", gate_start) + len("    };")
    gate = shared[gate_start:gate_end]
    assert "if !applied" in gate and "ProjectionCheck::MissingOrStaleReceipt" in gate and "status" in gate
    assert "append(" not in gate
    # Both None (readers) and already-APPLIED transactions exit before writes.
    _m2_read_only(shared[new_end:gate_start])
    redo = shared[shared.index(gate) + len(gate):]
    ordered = (
        "permit.check_coordinate(Path::new(root), c)?;",
        "crate::series_ledger_store::writer::redo_wal_summary(",
        "terminalize_new_projection(root, c, observed, &tx_id, row_count, permit)?;",
    )
    offset = 0
    for token in ordered:
        at = redo.find(token, offset)
        assert at >= 0, f"missing or out-of-order redo step: {token}"
        offset = at + len(token)
    assert "redo_wal_summary(root,c,&summary,&tx_id,&new_sha,permit,&calendar,replace_image,)?" in re.sub(r"\s+", "", redo)
    terminal = _m2_function(source, "terminalize_new_projection")
    assert "permit: &NewWritePermit" in terminal
    tokens = ("permit.check_coordinate(", "fresh.coordinate(c)", 'sync_file_chain("ACTIVE.json"', "crate::candle_provenance::immutable(", "append(", "&Record::Applied")
    offset = 0
    for token in tokens:
        at = terminal.find(token, offset)
        assert at >= 0, f"missing or out-of-order terminal step: {token}"
        offset = at + len(token)
    writer = sources["series_ledger_store/writer.rs"]
    publication = _m2_function(writer, "with_projection_input")
    assert publication.index("intent::persist(") < publication.index("before_publish()?") < publication.index("prepared.publish(")
    for name, callee, arguments in (
        ("redo_wal_summary", "with_projection_input", "replace_image, data_root, coordinate, ProjectionInput::Summary(summary), None, tx_id, new_sha, permit, Some(calendar), || Ok(()),"),
        ("with_wal_image_projection", "with_projection_input", "replace_image, data_root, coordinate, ProjectionInput::Rows(rows), error, tx_id, new_sha, permit, calendar, before_publish"),
        ("apply_wal_rows_inner", "with_wal_projection", "data_root, coordinate, rows, error, tx_id, new_sha, permit, calendar, || Ok(()),"),
    ):
        wrapper = _m2_function(writer, name)
        assert "permit: &NewWritePermit" in wrapper
        compact = re.sub(r"\s+", "", wrapper)
        assert re.sub(r"\s+", "", f"{callee}({arguments})") in compact


def test_m2_actual_callers_acquire_or_borrow_before_mutation():
    base = RUST_LEDGER.parent
    sources = {name: (base / name).read_text() for name in M2_GUARDED}
    assert _m2_check_boundaries(sources) == 17
    wrapper = _m2_function(sources["candle_ingestion.rs"], "ingest_one")
    assert "ingest_one_with_clock(state, request, Utc::now).await" in wrapper
    main = (base / "main.rs").read_text()
    state = (base / "state.rs").read_text()
    assert "Extension(ledger_startup)" in main
    assert state.index("Startup::acquire") < state.index("candle_wal::recover_startup")


def test_m2_boundary_scanner_rejects_zero_selection():
    import pytest
    with pytest.raises(AssertionError, match="missing source"):
        _m2_check_boundaries({})


def test_m2_boundary_scanner_rejects_a_real_unguarded_write():
    import pytest
    base = RUST_LEDGER.parent
    sources = {name: (base / name).read_text() for name in M2_GUARDED}
    original = sources["candle_store.rs"]
    body = _m2_function(original, "merge_write_from_source")
    altered = body.replace("crate::series_ledger_store::runtime_write(data_root)?", "rogue_unchecked_permit()")
    assert altered != body
    sources["candle_store.rs"] = original.replace(body, altered, 1)
    with pytest.raises(AssertionError, match="unguarded mutation: candle_store.rs:merge_write_from_source"):
        _m2_check_boundaries(sources)


def test_m2_boundary_scanner_rejects_unguarded_ingestion_proof():
    import pytest
    base = RUST_LEDGER.parent
    sources = {name: (base / name).read_text() for name in M2_GUARDED}
    original = sources["candle_ingestion.rs"]
    body = _m2_function(original, "ingest_one_with_clock")
    altered = body.replace(
        "crate::series_ledger_store::runtime_write(&state.data_root)?",
        "rogue_unchecked_permit()",
        1,
    )
    assert altered != body
    sources["candle_ingestion.rs"] = original.replace(body, altered, 1)
    with pytest.raises(AssertionError, match="unguarded mutation: candle_ingestion.rs:ingest_one_with_clock"):
        _m2_check_boundaries(sources)


def test_m2_boundary_scanner_rejects_unguarded_redo():
    import pytest
    base = RUST_LEDGER.parent
    sources = {name: (base / name).read_text() for name in M2_GUARDED}
    original = sources["candle_wal.rs"]
    for name, before, after in (
        ("recover_wals", "&owner.try_new_write()?", "&rogue_unchecked_permit()"),
        ("commit_new", "permit.check_coordinate(Path::new(root), &c)?;", ""),
        ("recover_new_wal", "validate_recovery_scope(root, &c, permit, &path)?;", ""),
        ("validate_recovery_scope", "permit.check_coordinate(Path::new(root), c)?;", ""),
        ("recover_new_coordinate", "Some(permit)", "None"),
        ("ensure_new_wal_ready", "recover_new_coordinate(root, coordinate, permit, &wal)?;", "ProjectionCheck::Satisfied;"),
        ("new_projection", "None", "Some(rogue_unchecked_permit())"),
        ("new_projection_from_wal", "permit.check_coordinate(Path::new(root), c)?;", ""),
        ("new_projection_from_wal", "!replace_image || redo.is_none()", "!replace_image"),
        ("new_projection_from_wal", "return Ok(if !applied", "append(observed, &rogue_record())?; return Ok(if !applied"),
    ):
        body = _m2_function(original, name)
        altered = body.replace(before, after, 1)
        assert altered != body, name
        sources["candle_wal.rs"] = original.replace(body, altered, 1)
        with pytest.raises(AssertionError):
            _m2_check_boundaries(sources)


    audit_sources = {name: (base / name).read_text() for name in M2_GUARDED}
    audit_sources["candle_audit.rs"] += "\nfn rogue_audit() { set_projection_pending(c, None); }\n"
    with pytest.raises(AssertionError):
        _m2_check_boundaries(audit_sources)

    guarded = {name: (base / name).read_text() for name in M2_GUARDED}
    original = guarded["candle_audit/quarantine.rs"]
    altered = original.replace("impl AuditFenceGuard<'_>", "impl UnguardedAudit", 1)
    assert altered != original
    guarded["candle_audit/quarantine.rs"] = altered
    with pytest.raises(AssertionError):
        _m2_check_boundaries(guarded)


def test_m2_boundary_scanner_rejects_old_or_unborrowed_recovery_call():
    import pytest
    base = RUST_LEDGER.parent
    sources = {name: (base / name).read_text() for name in M2_GUARDED}
    original = sources["candle_wal.rs"]
    call = "match recover_new_coordinate(root, &c, permit, &path) {"
    for replacement in (
        "recover_new_coordinate(root, &c, permit, &path)?;",
        "match recover_new_coordinate(root, &c, &owner.try_new_write()?, &path) {",
        "match recover_new_coordinate(root, &c, &path) {",
    ):
        altered = original.replace(call, replacement, 1)
        assert altered != original, replacement
        sources["candle_wal.rs"] = altered
        with pytest.raises(AssertionError):
            _m2_check_boundaries(sources)


def test_m2_startup_classifier_rejects_mutation_and_missing_admission():
    import pytest
    base = RUST_LEDGER.parent
    sources = {name: (base / name).read_text() for name in M2_GUARDED}
    path = "candle_wal/startup.rs"
    original = sources[path]
    body = _m2_function(original, "settled_inner")
    guard = "permit.check_coordinate(Path::new(root), c)?;"
    for replacement in ("", "append(observed, &rogue_record())?; " + guard):
        altered = body.replace(guard, replacement, 1)
        assert altered != body
        sources[path] = original.replace(body, altered, 1)
        with pytest.raises(AssertionError):
            _m2_check_boundaries(sources)

# Repo-wide executable ownership, independent of the current caller directory.
# M1's two matching files below are frozen historical measurement code, not
# production consumers. Other M1 files are not exempted by a directory wildcard.
M2_RAW_ACCESS_OWNERS = {
    "apps/open-trading-api/core-engine-rust/src/candle_audit/release_tests.rs": "BT-AUDIT-R cfg(test) isolated recover_startup post-release consumer fixture (Codx)",
    "apps/open-trading-api/core-engine-rust/src/candle_audit/tests.rs": "BT-BOOT-AUDIT-B cfg(test) durable marker/restart consumer fixture (Codx)",
    "apps/open-trading-api/core-engine-rust/src/candle_store/period_reset_tests.rs": "U28-D isolated reset/WAL restart fixtures (Codx)",
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/cal0h_periods.rs": "U28-D first KIS page WAL commit and full-floor restart fixture (Codx)",
    "apps/open-trading-api/core-engine-rust/src/ingestion_coordinates_u28a_tests.rs": "U28-A cfg(test) isolated holiday-label legacy/v2 WAL replay and coverage fixture (Codx); retire with fixture",
    "apps/open-trading-api/core-engine-rust/src/us_ticker_identity/migration/tests.rs": "TR-1 cfg(test) synthetic legacy/v2 direct-commit refusal and WAL filtering regression (Codx); retire with fixture",
    "apps/open-trading-api/core-engine-rust/src/us_candle_store/cal0i_tests.rs": "CAL-0i cfg(test) synthetic eligibility/WAL regression fixture (Codx)",
    "apps/open-trading-api/core-engine-rust/src/candle_store/update_checkpoint_tests/mk2.rs": "MK-2 cfg(test) synthetic WAL/checkpoint crash regression owner (Codx); retire with fixture",
    "apps/open-trading-api/core-engine-rust/src/ingestion_coordinates_wf2_tests.rs": "WF-2 synthetic APPLIED/receipt coverage regression only",
    "tests/architecture/n1_data_ledger_contracts.py": "scanner negative control contains a literal unowned reader",
    "apps/open-trading-api/core-engine-rust/src/candle_due.rs": "old eligibility-only cfg(test) fixture",
    "apps/open-trading-api/core-engine-rust/src/data_integrity_ledger.rs": "old N1 writer and explicit test permit",
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/paths.rs": "single physical namespace owner",
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/tests.rs": "synthetic actual caller regressions",
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/inc_wal_tests.rs": "INC-WAL-1 synthetic receipt/redo actual caller regressions",
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/boot_fast_tests.rs": "BT-BOOT-FAST: synthetic proof/redo/performance fixtures only",
    "apps/open-trading-api/core-engine-rust/src/series_ledger_store/boot_fast_startup_tests.rs": "BT-BOOT-FAST: synthetic startup/runtime separation fixtures only",
    "apps/open-trading-api/core-engine-rust/src/state.rs": "owner precedes startup recovery",
    "apps/open-trading-api/core-engine-rust/src/us_candle_update/c0_tests.rs": "C0 denominator fixture",
    "apps/open-trading-api/core-engine-rust/src/us_candle_store.rs": "admitted US writer",
    "apps/open-trading-api/core-engine-rust/src/candle_wal.rs": "WAL authority and cfg(test) projection checks",
    "apps/open-trading-api/core-engine-rust/src/candle_store.rs": "admitted KR writer",
    "apps/open-trading-api/core-engine-rust/src/candle_store/kis_reimport.rs": "P5F2 admitted KR reimport Replace writer",
    "apps/open-trading-api/core-engine-rust/src/candle_store/kis_reimport/operator.rs": "P5F3 maintenance admission and post-WAL state settlement",
    "apps/open-trading-api/core-engine-rust/src/candle_store/kis_reimport/tests.rs": "P5F2 synthetic replacement projection/recovery fixtures",
    "apps/open-trading-api/core-engine-rust/src/candle_provenance.rs": "cfg(test) fsync proof fixture",
    "apps/open-trading-api/core-engine-rust/src/candle_ingestion.rs": "admitted non-equity/staging writer",
    # 851b9589 / N15-R2: release when the synthetic display-only storage
    # refusal regression no longer calls the WAL commit/merge entry points.
    "apps/open-trading-api/core-engine-rust/src/n15_display_storage_tests.rs": "N15-R2 storage defense owner: isolated display-only WAL refusal regression",
    "scripts/m1-ledger-bench/m1_bench.rs": "frozen M1 historical benchmark",
    "scripts/m1-ledger-bench/m1b_probe.rs": "frozen M1 historical probe",
    "scripts/test-m2-ledger-gates.py": "owner M2: isolated gate harness copy/export destination; no product ledger access",
}


def _m2_check_repo_sources(sources):
    import re
    pattern = re.compile(r"series-date-ledger\.json|candle_wal::(?:merge(?:_runtime)?|commit|recover_coordinate|recover_coordinates|recover_all|recover_startup)\(")
    matched = {path for path, source in sources.items() if pattern.search(source)}
    assert matched, "no executable ownership selected"
    assert matched == set(M2_RAW_ACCESS_OWNERS), {
        "unowned": sorted(matched - set(M2_RAW_ACCESS_OWNERS)),
        "stale_allowance": sorted(set(M2_RAW_ACCESS_OWNERS) - matched),
    }
    return matched


def _m2_repo_sources():
    import subprocess
    paths = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"],
        cwd=ROOT,
    ).decode().split("\0")
    extensions = {".rs", ".py", ".go", ".ts", ".tsx", ".js", ".mjs", ".sh"}
    return {path: (ROOT / path).read_text(errors="replace")
            for path in set(paths) if Path(path).suffix in extensions and (ROOT / path).is_file()}


def test_m2_repo_wide_raw_access_has_exact_owners():
    # Exact synthetic owners include INC-WAL-1 and MK-2; no directory exemption.
    assert len(_m2_check_repo_sources(_m2_repo_sources())) == 31


def test_m2_repo_scanner_rejects_zero_and_new_unowned_consumer():
    import pytest
    with pytest.raises(AssertionError, match="no executable ownership selected"):
        _m2_check_repo_sources({})
    sources = _m2_repo_sources()
    sources["unexpected/new-reader.py"] = 'open("candle-ingestion/series-date-ledger.json")'
    with pytest.raises(AssertionError, match="unexpected/new-reader.py"):
        _m2_check_repo_sources(sources)


def test_wf2_raw_access_and_scope_admission_are_not_production_exemptions():
    import pytest
    sources = _m2_repo_sources()
    path = "apps/open-trading-api/core-engine-rust/src/ingestion_coordinates.rs"
    sources[path] += '\nfn unexpected() { candle_wal::recover_all("fixture"); }\n'
    with pytest.raises(AssertionError, match="ingestion_coordinates.rs"):
        _m2_check_repo_sources(sources)
    base = ROOT / "apps/open-trading-api/core-engine-rust/src"
    guarded = {name: (base / name).read_text() for name in M2_GUARDED}
    original = guarded["candle_wal.rs"]
    body = _m2_function(original, "commit_steps")
    altered = body.replace(
        "permit.check_coordinate(Path::new(root), &coordinate(root, path)?)?;",
        "validate_recovery_scope(root, &c, permit, &wal)?;",
    )
    assert altered != body
    guarded["candle_wal.rs"] = original.replace(body, altered, 1)
    with pytest.raises(AssertionError, match="unguarded mutation: candle_wal.rs:commit_steps"):
        _m2_check_boundaries(guarded)
