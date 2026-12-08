# Official calendar v1 — C1 producer contract

In this backtesting repository, calendar evidence is for schedule display and diagnostics only. Missing, unverified, closed, expired or revoked calendar dates do not reject provider candles, WAL projection, period aggregation, historical reads or backtests. Calendar closure and minute-grid evidence do not certify candle completeness. Received valid provider candles remain usable; no price or official calendar fact is inferred from an empty display slot.

Scope: KRX/NXT **published schedules**, not observed trading, candle completeness,
settlement, symbol eligibility or permission to submit orders. US and physical
candle labels/CSV are unchanged. C2 records Go/Rust schedule authority and official cutover;
this producer does not change global `is_confirmed`, legacy projection or C.

## Files and canonical bytes

The producer writes one `official-calendar.json`, using the existing immutable
`calendar-raw/<sha256>.json` store and fsync + atomic rename. The suffix `.json`
is historical: a source can be HTML, PDF, an image or an attachment. Transport
OTP, CSRF, cookies and scripts are excluded before persistence. The manifest
explicitly labels this representation; it is not a wire-response byte hash.
PDFs and other binary attachments are preserved byte-for-byte. Sanitization
removes scripts, CSRF/token input/meta tags and URL session IDs, never law or
notice sentences. Semantic notice identity retains all body text, image URLs
and attachment identities. Attached bytes have independent hashes.

All JSON identities use UTF-8, keys sorted lexicographically, no insignificant
spaces, unescaped non-ASCII, and **one LF**. No floats occur in this contract.
`generation_sha256` hashes the document with that field absent. `catalog_sha256`
hashes canonical catalog bytes. `proof_sha256` hashes the entire entry with
only `proof.proof_sha256` absent; `schedule_revision` hashes the windows array.
`request_sha256` hashes `{method,url,body}` with semantic, non-secret parameters.
No OTP is included, even hashed. Raw hashes hash the preserved bytes as-is.
`contract_sha256`, `schedule_contract_sha256`, `schema_sha256` bind the exact
candle slot, domestic session and official wire schema file bytes respectively.
`producer_revision` is IMAGE_REVISION in the packaged image; `source-checkout`
explicitly means no deployment revision has been asserted.

`source-manifest.json` lists every packaged asset with path, hash, official URL,
request identity, collection time, last review time, scope and parser. Catalog
extractions are reviewed facts bound to those immutable sources. Runtime can
replace only strictly parsed KRX annual rows or published KASI year tables;
other semantic changes require source review. Runtime additions never silently
replace the packaged reviewed catalog. The whole runtime catalog is embedded
in the generation so a consumer never joins files from different generations.

## Reader algorithm (Python reference: scripts/official_calendar.py)

1. Stable-read one generation. Check schema, canonical generation hash and all
   three contract hashes against the consumer's supported files. Deployment
   revision/cutover binding remains C2's separate mandatory check.
2. Check every source raw hash, semantic hash, request hash and identity. Static
   source semantics and catalog facts must equal the installed reviewed bundle.
   A KRX annual record must use the official POST, the entry's exact year,
   gridTp KRX and pagePath. Replay `holidays`: nonempty <=100 rows, valid unique
   weekday dates in that year, matching date/weekday fields, named holidays,
   required Jan 1 if weekday, exactly one year-end row.
3. For dynamic NXT annual data, require both KASI `calendarData?search_year=Y`
   and `almanac?search_year=Y`, exact selected year, a published year heading
   and official gazette link, and a unique national holiday table with Jan 1,
   Dec 25 and 15..40 distinct dates. Expand only ranges actually in that table.
   Bind the applicable law edition(s); never import KRX annual dates. Recompute
   the extracted date array. A future preliminary calendar without publication
   is insufficient. Historical annuals stay preserved on collection failure.
4. Recompute per-entry state, source IDs, windows, effective rule ID, proof hash
   and date/schedule coverage using the embedded catalog. Python `validate`
   rebuilds all entries. Go/Rust may validate a requested entry plus coverage
   claims, using the same fixed catalog and source rules. JSON booleans and kind
   strings alone do not establish authority. Missing/damaged raw is quarantined to its recorded venue/range/axis; those
   entries rebuild as unknown, while independent source chains remain usable.
   An invalid generation envelope itself fails closed.
5. Admit published schedules within validated date/schedule coverage. Fetch age
   does not invalidate evidence: return `as_of` (minimum successful verification
   of actual dependent sources), `age_seconds`, `stale`, `degraded` and failures.
   Python `decision` accepts the matching generation's refresh status; consumers
   must join it to expose network failures, without treating status as authority.
   86400 seconds is a stale display threshold only, never an admission gate.
   Future verification timestamps remain invalid. Missing years, changed relevant
   sources, conflicts and integrity failures still withhold affected evidence.
   A clock window is usable only if the date is admissible and the window exists.
   Closed dates require no clock. Date-only opens cannot authorize a minute grid
   or session. These are schedule diagnostics, not candle admission requirements.

Dates are YYYYMMDD, time zone Asia/Seoul; clock windows are half-open wall-clock
HH:MM:SS intervals. NXT windows describe the existing continuous candle axis:
pre, main and after_execution, excluding closing-price orders. Explicit special
windows are complete replacements for that axis (omitted pre means suppressed).
Candle emission/auction attribution is still the candle-slot contract, not
inferred from a calendar window. KRX ordinary clocks use their effective rule
editions; known unresolved special clocks withhold only the affected dates.

## States and precedence

- Annual/date-specific explicit facts: `confirmed_closed`/`confirmed_open`,
  `official_explicit_v1`, `evidence_scope=published_schedule`. Even future
  confirmed entries certify publication, not execution or stored candles.
- General rules: `rule_projected_open`/`rule_projected_closed`,
  `official_schedule_v1`. These never become confirmed as time passes.
- Without sufficient evidence: `unverified`, null proof, no windows, reason.
  Pre-launch NXT is `not_launched`, not evidence of an operating venue's closure.

An ordinary date needs its effective venue rule, year-specific exceptions and
known relevant exceptions. Notice-list completeness is monitoring metadata, not
a prerequisite for ordinary dates. Ordinary time additionally needs its own
applicable historical time edition. Explicit closure is independent of those
ordinary prerequisites. Explicit open versus independently evidenced closure,
or two incompatible explicit notices, produces `official_conflict`.

`coverage.<venue>.date` and `.schedule` are disjoint contiguous **supported
ranges**, not blanket year promises. They describe stored evidence; age alone
does not remove those ranges. Use the proof timestamp to display data age. The `review_pending`
array describes known gaps; runtime source conflicts also appear in `failures`.
No combined date/schedule boolean weakens existing consumers.

## Refresh and failure

The archiver refreshes before its transaction walk. The existing daily daemon
refreshes on entering wait/retry and every 1800 seconds thereafter. These are
code paths, not an installed or currently running operating service.

NXT list acquisition verifies total, unique IDs, termination and a first-page
recheck, then preserves each body and attachment. Rules' list pages are also
monitored. Only reviewed semantics and the annual parsers above auto-admit.
General new notices, incomplete searches and list/schema acquisition failures
are auxiliary monitor failures, not loss of rule/annual evidence. Changed known
sources revoke their actual dependency ranges: notice 31 affects 2025-12-31 and
2026-01-02, not the intervening ordinary dates. Failures carry `scopes` with date
or schedule axes. Empty scopes/`kind=monitor` never revoke coverage. Uninterpreted
calendar-relevant new titles/bodies are quarantined on explicit full dates;
ambiguous effective changes retain `related_change_effective_range_unresolved`
and the smallest identified year range, or the retained forward horizon when no
effective date is available. No new clock is inferred. Changed public responses
are preserved as `candidate_raw_sha256`. Rule-list titles are monitored as well
as IDs. Pending source review remains visible until the installed source/catalog
is reviewed; unrelated successful fetches cannot clear it.

Timeout/DNS/5xx/429 retain last-good source bytes and generation, also after 24h.
Attempts are recorded in `official-calendar-status.json`, with actual last
attempt and each source's last successful verification, venue and failure state.
Top-level `last_success` preserves the last wholly successful refresh. A wholly
failed fetch cannot alter the generation or renew its clock. The bootstrap
uses preserved verification timestamps, never a startup success timestamp.
Partial success publishes only actual successes. Semantic failures in base
annual inputs (including HTTP 200 empty/wrong-year/schema changes) quarantine
the affected year while retaining last-good raw. Auxiliary monitor failures are
reported separately. Unpublished future years never erase retained current
coverage. Attempts cover current KST year + next year plus retained years.
No retry bypasses source/hash/semantic review.

NXT independently applies Article 4 of each applicable preserved rule edition.
December 31 moves to the preceding trading day when it is a public holiday or
Saturday (Sunday is a public holiday); other holidays and explicit closures are
skipped. This uses NXT's own annual holidays/notices, never KRX's table. KASI
`**` dates explicitly marked “국경일이지만 공휴일 아님” are excluded (2025-07-17).

## Fixed scope and outstanding source evidence

- KRX 2025/2026/2027 explicit annual closures are independently admitted.
  Historical 2023/2025/2026 KOSPI/KOSDAQ law editions and 2026-09-14 20:00
  clauses were obtained via public CSRF-protected read-only POST. No backdating.
  Keyword notice queries yielded 191 closure hits and 37 time hits; they are
  **not a complete equity notice corpus**; that limitation is auxiliary metadata.
  Ordinary KRX weekdays/weekends and clocks are admitted from rules + annuals.
  KRX 2025/2026 first opening days, 2025/2026 exam days and 2027 first opening
  day retain date authority but no verified special clocks in this bundle.
  NXT notices identify exam-date research scope only, never KRX clock authority.
- NXT launch/explicit holidays/special days, independent KASI 2025/2026/2027
  annuals and law editions are bound. Time rules apply from 2025-09-09,
  2026-08-12 and 2026-09-14 respectively. 2025-03-05..2025-09-08 remains
  date-only because the earlier time edition has not been recovered.
- 2026-11-19 and 2027's first open day have unknown special clocks. No inferred
  one-hour shift. Source updates do not confer candle completeness.
- KASA's 2027 PDF attachment returned HTML despite same-session/referrer retry;
  it is excluded. The independent KASI date table plus year-specific published
  almanac/gazette link succeeded; no KRX-to-NXT substitution was needed.

`parity.json` fixes canonical hashing and representative expected decisions.
The referenced assets and catalog let Go/Rust rebuild identical inputs without
Python at runtime. Validation is offline; no broker, key, preview or live order.

— Codx

## CALIMP P2 reader extension (2026-10-19)

The C1 envelope and revision binding above remain unchanged and supported until
P3. P2 does not enable a producer, fetch data at startup, or overwrite any ledger.
A schema-3 market ledger may explicitly carry these additional proof kinds in
`proof.kind` and `proof.official.entry.kind`:

- `market-calendar-import-v1`: `official.generation_sha256` is the SHA-256 of
  the external manifest bytes. `official.entry` contains `kind`, `projection`
  (the P1 converter row, without its time-varying `freshness`) and
  `last_valid_checked_at`. `proof_id` hashes that material as sorted, compact
  UTF-8 JSON **without LF**, matching the P1 source-row canonicalization.
  The reader loads `shared/market-calendar/import/state.json` and its immutable
  `bundles/<manifest-sha256>/{manifest.json,calendar-YYYY.json}`. It verifies
  the manifest identity, every declared file hash, the exact file inventory,
  generation, source row hashes and the entire recomputed projection. The Rust
  conversion and Python P1 use `fixtures/market-calendar/import-reader-v1.json`;
  regenerate using `scripts/tests/generate_market_calendar_reader_fixture.py`.
- `market-calendar-frozen-v1`: generation is `content_sha256` of
  `shared/market-calendar/frozen-history.json` with that field absent (same
  compact/no-LF canonicalization). Its records include the original replayed
  entry, date/state, resolved minute windows and resolved settlement close.
  A null resolution retains the original unavailable result. The archive binds
  migration time, original binding bytes/hash, source ledger hash and slot
  contract hash. It is limited to dates **before 20260101**, does not expire,
  and does not require C1 raw or live binding after migration.

These records use `source=official:<kind>` and the existing private in-memory
admission marker. Deserialization alone never grants authority. A missing or
changed bundle, bad hash, changed projection or absent frozen proof makes the
referencing date unverified; independent C1 or frozen/import rows still replay.
New NXT proofs supply their own authority instead of requiring a C1 cutover.
The old C1 producer and binding paths are untouched; a mixed ledger does not
make an unproven legacy NXT date admissible.

Conversion normalizes NXT after→after_execution, trims KRX regular to the
closing auction start, and sorts by time before comparing the effective-date
session contract. Ordinary dates supplement optional contract windows. Special
KR dates use only published windows. US NYSE/Nasdaq must agree; only an excluded
`held` scope with reason `<venue>-<year>-annual` permits using the published
peer. Early close at 13:00 ET preserves contract premarket and 13:00–17:00 after;
daytime stays unverified, not known-closed. Slot emission stays contract-owned.

Import freshness is re-evaluated on admission and at replay-cache expiry.
Use the installed valid scope's own `last_checked_at`, capped by download time;
never trust another scope's generation time or extend age on a redownload.
Pending held/stale downgrades revoke the affected scope even when download
failed. After P3-F1, the 48-hour warning and seven-day expiry apply only to
**today and future dates**, using Asia/Seoul for KR and America/New_York for US.
Past dates within the P3-F2 horizon below keep the last verified external value
without an age deadline;
held/stale still revokes them. The replay cache also expires at local midnight
so an expired today's row is reconsidered when it becomes past. This clock
is distinct from the retained C1 24-hour warning-only rule. Readiness exposes
new-proof row counts, unverified counts and warnings; date API health retains
proof kind and failure reason. W/M/Y provider candles are stored and used
without calendar closure or final-trading-date proof.

The offline migration command is:
`core-engine-rust --freeze-calendar-history INPUT_DATA_ROOT NEW_OUTPUT_DIRECTORY`.
It enters before service startup, never loads credentials, requires a new
output directory outside the input root, and writes `frozen-history.json` plus
`market-calendar-ledger.json` there. It checks input stability before output.
Installing those files is a separately authorized P3 operation, not this tool's
responsibility. Existing unavailable historical states remain unavailable.

— Codx

## CALIMP P3 producer (2026-10-19)

The core integrity worker owns public import and ledger publication. It fetches at startup and repeats five minutes after each completed attempt, including failures. New installations publish validated public import rows without requiring a frozen archive, a C1 ledger or a historical binding. Only an absent frozen file is optional; a present invalid archive remains an error. Existing historical official rows still require their validated frozen records, and existing non-official US/index history before 20260101 is retained with its original evidence. No empty archive or synthetic binding is created. The old C1/rule reconciliation and gateway/Python automatic collectors remain stopped. Both Go and Rust independently replay external bytes and projections; import NXT authority does not need C1 binding.
Same-manifest re-downloads preserve the proof's `downloaded_at`. Latest scope
revocations are published before fetching year files, even on subsequent failure.
Each file is atomically replaced; readers withhold mismatched generations during
publication/crash recovery. The next successful scheduled/startup import repairs that gap.
Readiness counts the entire mixed ledger so import rows cannot hide invalid C1
rows. Rollback and slot-contract rebinding follow `docs/deployment-runbook.md`.
— Codx

P3-F1 preserves previously verified past rows when a new bundle omits their year
or row. Readers revalidate the original manifest/files and entire original proof,
while applying current scope revocations; omitted future dates remain unverified.
An omitted scope does not release a previously observed held/stale signal. Cleanup
keeps all state/ledger references (including retained history) and the newest
three received bundles. Cleanup errors do not undo publication.

— Codx

P3-F2 limits past-date retention to the market-local last valid scope confirmation
day + 7 calendar days (Asia/Seoul for KR, America/New_York for US), with original
proof replay and current held/stale revocations still required. A published
unknown does not become verified merely by becoming past.

The upstream public format is `public/v1/manifest.json` plus the declared `calendar-YYYY.json` arrays, mechanically exported from the producer's internal JSONL publication. Public v1 does not carry judges or prompt metadata. The consumer validates the supported public envelope, exact inventory, byte hashes, generation, scope authority and recomputed row projections; internal judge metadata is not a new runtime admission requirement. Unsupported or missing dates remain unverified. The existing import cutoff is 20260101; publishing earlier years requires a separately reviewed consumer extension as well as producer evidence. Diagnostic sources and refresh results never grant date or session authority.

Refresh failures preserve the previous `current` and ledger while recording latest
revocations and attempt diagnostics. Even without a ledger, diagnostics expose
`last_attempt`, `last_error` and `publication_status=unpublished`.

— Codx

## Public v2 acceptance (2026-12-08)

The upstream public path moves to `public/v2/`. Consumers accept both
`schema_version: 1` (retained P3-F1 bundles, revalidated from their own stored
bytes) and `schema_version: 2` (library rules plus cross-check). Only the
integer versions `1` and `2` are supported; `0`, `3`, non-integer numbers and
strings are rejected as an import manifest schema error. Rust and Go accept the
same pair; Python uses an exact `int` check so `True == 1` cannot smuggle a
boolean version.

A v2 row omits `sources`. Its manifest omits `evidence_generation`,
`unpublished`, `unpublished_evidence`, `annual_evidence` and
`source_manifest_sha256`, and adds `library_versions`, `cross_check` and
`scopes[].basis` (`historical_seed` / `library_rules`). `basis` becomes the
row's `source_grades` as before. When `unpublished`/`unpublished_evidence` are
absent, a US `held` scope still fails closed (`unverified`); it cannot borrow the
published peer.

Replay proof stays unchanged: hash the immutable bundle manifest, files and row
bytes, recompute the projection, map `scope.basis` to `source_grades`, and apply
the `pending_downgrades`/`held`/`stale` revocation rules exactly as for v1.

— Codx
