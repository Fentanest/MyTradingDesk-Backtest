# Official calendar v1 — C1 producer contract

Scope: KRX/NXT **published schedules**, not observed trading, candle completeness,
settlement, symbol eligibility or permission to submit orders. US and physical
candle labels/CSV are unchanged. C2 owns Go/Rust admission and official cutover;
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
5. At **every read**, enforce freshness for current/future dates: last complete
   dependent-source verification must be no more than 86400 seconds old, and
   cannot be in the future. A date strictly earlier than that verification's
   Asia/Seoul date is historical and does not expire because of fetch failure.
   Explicit pending/conflict/hash errors still revoke historical affected dates.
   A clock window is usable only if the date is admissible and its window is
   present. Closed dates require no clock. Date-only opens cannot authorize a
   minute grid, a session, or period closure.

Dates are YYYYMMDD, time zone Asia/Seoul; clock windows are half-open wall-clock
HH:MM:SS intervals. NXT windows describe the existing continuous candle axis:
pre, main and after_execution, excluding closing-price orders. Explicit special
windows are complete replacements for that axis (omitted pre means suppressed).
Candle emission/auction attribution is still the candle-slot contract, not
inferred from a calendar window. KRX clocks are retained as source facts but
not admitted until its complete notice coverage is established.

## States and precedence

- Annual/date-specific explicit facts: `confirmed_closed`/`confirmed_open`,
  `official_explicit_v1`, `evidence_scope=published_schedule`. Even future
  confirmed entries certify publication, not execution or stored candles.
- General rules: `rule_projected_open`/`rule_projected_closed`,
  `official_schedule_v1`. These never become confirmed as time passes.
- Without sufficient evidence: `unverified`, null proof, no windows, reason.
  Pre-launch NXT is `not_launched`, not evidence of an operating venue's closure.

An ordinary date needs its effective venue rule, year-specific exceptions and
complete reviewed notice corpus. Ordinary time additionally needs its own
applicable historical time edition. Explicit closure is independent of those
ordinary prerequisites. Explicit open versus independently evidenced closure,
or two incompatible explicit notices, produces `official_conflict`.

`coverage.<venue>.date` and `.schedule` are disjoint contiguous **supported
ranges**, not blanket year promises. They describe stored evidence, before
read-time expiry; use the proof timestamp for admission. The `review_pending`
array describes known gaps; runtime source conflicts also appear in `failures`.
No combined date/schedule boolean weakens existing consumers.

## Refresh and failure

The archiver refreshes before its transaction walk. The existing daily daemon
refreshes on entering wait/retry and every 1800 seconds thereafter. These are
code paths, not an installed or currently running operating service.

NXT list acquisition verifies total, unique IDs, termination and a first-page
recheck, then preserves each body and attachment. Rules' list pages are also
monitored. Only reviewed semantics and the annual parsers above auto-admit.
New/unknown notices do not imply normal hours. Known changed notice 31 isolates
its declared dates; an unknown new notice quarantines from the previous complete
verification date through the retained horizon. Rule semantic changes quarantine
the applicable range. Independent venues/years remain usable.

Timeout/DNS/5xx/429 retain last-good source bytes and generation. Attempts are
recorded in `official-calendar-status.json`, with actual last attempt and each
source's last successful verification. A wholly failed fetch cannot alter the
generation or renew its clock. The bootstrap generation uses the latest preserved verification time, not a
new startup success timestamp. Partial success publishes only actual successes;
its unchanged dependent timestamps still expire. Semantic failures (including
HTTP 200 empty/wrong-year/schema changes) publish a generation quarantining the
affected range, retaining last-good raw. A future unpublished year never erases
a retained current year. New years are current KST year + next year plus retained
years, not a deployment-time year constant. No retry bypasses semantic review.

## Fixed scope and outstanding source evidence

- KRX 2025/2026/2027 explicit annual closures are independently admitted.
  Historical 2023/2025/2026 KOSPI/KOSDAQ law editions and 2026-09-14 20:00
  clauses were obtained via public CSRF-protected read-only POST. No backdating.
  Keyword notice queries yielded 191 closure hits and 37 time hits; they are
  **not a complete equity notice corpus**, so ordinary KRX remains unknown.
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
