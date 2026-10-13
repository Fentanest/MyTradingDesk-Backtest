# CAL-0b weekday regression input

Retained from the read-only 2026-09-27 CAL-0b production snapshot. `source-manifest.json`
records hashes of the supplied originals. The three CSVs contain only 2026-09-04 through
2026-09-23 (14 provider_official rows each); values and row provenance are unchanged.
`market-ledger-before.json` retains only that KRX interval. The projection retains KRX
2026-09-06 through 2026-09-23; its horizon and content revision are recomputed after slicing.
Entry proofs and source bytes are unchanged. The three new content-addressed raw files
are indivisible proof inputs; remaining raw dependencies reuse `../nxt-calendar/calendar-raw`.

The Rust `data_integrity_ledger::cal0_weekday_tests` module installs these into an isolated
root and runs the complete reconcile publisher and readers. It supplies empty US index
seeds solely to satisfy the unrelated reconcile input contract, with no provider cache or
NXT cutover. It checks intersection-only confirmation, missing/invalid input, weekend
non-opening, historical boundary rejection and live/settlement rule grades. Early/late
clocks are explicitly synthetic perturbations, not September exchange notices.

The candle-store CAL-0b test feeds the retained date set through a loopback provider fixture
and the real request/merge code. An explicit clock keeps its 30-day request stable.
No test contacts a broker or opens production storage.
