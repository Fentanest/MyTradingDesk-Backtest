# N16-C1 runtime/compatibility implementation report — 2026-09-19 / Codx

The policy-independent N16-C1 runtime, compatibility, registry, persistence/CAS, observation-cap, and rollback-preparation work assigned to this candidate is implemented. Index-dependent branches remain explicitly unavailable because the canonical index-anchor decision is still pending; no anchor policy was inferred.

## Baseline and ownership

- Worktree: `/home/<user>/projects/mytradingdesk-worktrees/c1_chain-20260919`
- Detached baseline: `d2b51ebbc1f9f9a81cc39ff1a4bd5683bb53c2fa`
- Inherited N13 Stage3 staged candidate: 52 files, preserved byte-for-byte as a staged binary diff with SHA256 `129937df3d07b31902c7ec72188812ba07a94ec130d79f6935ab45623e362841` before and after this work.
- N16-C1 product delta: 14 tracked files modified plus 21 untracked product/fixture files. A deterministic digest of `git diff --binary` plus the sorted untracked product-file content hashes, excluding this report, is `e7155ef19838164f313ef12156e11066c49f7f1bff96fb21db0484e796f48406`.
- No commit, push, deployment, production-data read, broker call, or order operation was performed.

## Implemented behavior

- The gateway realtime status route has an explicit, bounded observation opt-in. It accepts only the exact selector contract, groups at 20 symbols, uses a request-wide two-second timeout, caps each upstream body at 1 MiB, rejects redirects and invalid feed URLs, preserves batch provenance, and leaves the ordinary status path independent of the observation feed.
- A0 responses create anchors only from one unambiguous valid trade record. Quote/ACK/filler, truncation, generation ambiguity, duplicate registrations, future timestamps, and index symbols do not establish an anchor.
- `WatchBotJobRuntime` now persists optional observation context, fixed anchors, and source identities. Disabled-to-enabled activation and explicit start issue a UUIDv4-shaped epoch in the same durable workspace transition. Repeat start, run-now, and config requirement changes retain the epoch; requirement changes refresh the deterministic revision and preserve fixed anchors.
- Enabled legacy jobs receive one `legacy_migration` context during raw-preserving hydration; disabled legacy jobs remain without a context. The delta writer hashes and updates recovered raw JSON, preserves unknown fields, verifies readback, and restores the in-memory workspace when durable publication fails.
- First-trade acceptance runs under the manager owner lock and job revision CAS, then completes durable save/readback before the evaluation snapshot can use it. Ordinary evaluation replacement preserves control-owned context, anchors, and source metadata.
- The fixed registry covers builder 106, DSL 103, and aliases 38. Q1 divergence and Q2 `bars_since` use the checked AST path, retain typed unknown/no-hit distinctions, and apply the 100,000-row cap before additional history work.
- Legacy staged evaluation and graph evaluation consume only the observed post-anchor prefix. Missing/gapped/generation-invalid/cap-limited inputs remain typed unavailable. Dependent entry and state-write paths are blocked before graph state passes, while independent protection and constant branches remain active.
- Anchor capacity is enforced at 2,048 identities and on the exact combined anchor/source serialization at 512 KiB. Rejected new inputs do not evict or re-anchor accepted inputs.

## Changed files

- Gateway: `apps/open-trading-api/api-gateway-go/handlers/{market_redis.go,market_observation.go,market_observation_test.go}`.
- Contract fixtures: all eight JSON files under `apps/open-trading-api/contracts/fixtures/c1-preparation-v1/`.
- C1 registry/observation preparation: `apps/open-trading-api/core-engine-rust/src/c1_preparation.rs` and `src/c1_preparation/{feed,lifecycle,observation,requirements,tests}.rs`.
- Graph and strategy: `src/graph_runtime/{expression.rs,interpreter.rs,expression/c1_checked.rs,interpreter/c1_observation.rs}`, `src/strategy.rs`, and `src/strategy/observation.rs`.
- Watch-bot runtime and persistence: `src/watch_bot.rs`, `src/watch_bot/{control,cycle,evaluation,gateway,manager_api,model,persistence,workspace}.rs`, plus new `src/watch_bot/{observation,observation_inputs}.rs`.
- Registration: `apps/open-trading-api/core-engine-rust/src/main.rs`.
- Evidence: this report.

## Focused verification

| Check | Result |
|---|---|
| `go test -list 'TestObservationStatus|TestOrdinaryRealtimeStatus' ./handlers` | Selected 5 tests. |
| `go test ./handlers -run 'TestObservationStatus|TestOrdinaryRealtimeStatus' -count=1` | PASS, 5/5. |
| `cargo check --locked` | PASS, production target clean. |
| `cargo test --locked c1_ -- --list` | Selected 25 tests: 24 C1 tests and one existing `ls_sc1` name matched by the substring. |
| `cargo test --locked c1_ -- --nocapture` | PASS, 25 passed, 0 failed, 1,045 filtered on the final source. |
| `cargo test --locked strategy::observation::tests -- --nocapture` | PASS, 2/2. |
| `cargo test --locked watch_bot::observation_inputs::tests -- --nocapture` | PASS, 3/3. |
| `cargo test --locked failed_durable_commit_restores_in_memory_workspace -- --nocapture` | PASS, 1/1. |
| `cargo test --locked incremental_workspace_commit_keeps_base_and_reloads_logical_state -- --nocapture` | PASS, 1/1. |
| `cargo build --locked` | PASS. Local production binary `target/debug/core-engine-rust`, 370,228,048 bytes, SHA256 `298d587b040d9c4456a6fe3fe7f403afa5a70ef07154490dd2eab0d738c00511`; Rust/Cargo 1.95.0. |
| Formatting/fixture checks | `rustfmt --check` on the added C1 Rust files, `gofmt -d` on the gateway files, and JSON decoding of all eight fixtures passed. |

Rust test compilation reports one inherited warning at `src/store_routes/today_tests.rs:487` for unused variable `s`; this candidate did not modify that file. One early exploratory command used an incomplete `--exact` test path and selected zero tests. It was not counted; the corrected full-path persistence test selected and passed one test.

No repository-wide/full validation was run. Browser/UI validation, Docker/image validation, and deployment gates were not run.

## Rollback preparation and remaining gates

The local production binary above is a concrete candidate artifact with a fixed SHA, and the focused suites exercise raw old/new persistence, legacy migration, delta/readback, epoch/anchor CAS, unavailable entry gating, and independent protection. It is not an approved rollback target: this worktree has no immutable reviewed commit or container image, and the operational old/new binary rollback exercise and runbook gate remain with integration/deployment ownership.

The remaining input or policy blockers are:

1. The user must select the index-anchor contract recorded in `n16c1-index-anchor-decision-20260913.md`. Until then, index/benchmark-dependent branches return typed `UnsupportedRequirement` and cannot mutate state or open a position.
2. Official positive provenance for equity D/W/M/Y sources and positive whole-session window authority are not available in the inherited source contract. Branches requiring those authorities remain unavailable rather than borrowing base-timeframe history or inventing session boundaries.
3. A reviewed immutable revision/image and the deployment environment are required for the actual rollback qualification and rollout gate. The local binary hash is preparation evidence only.

React/UI work was not part of this assigned runtime/compatibility bundle, so no React source or browser flow was changed or claimed as verified.
