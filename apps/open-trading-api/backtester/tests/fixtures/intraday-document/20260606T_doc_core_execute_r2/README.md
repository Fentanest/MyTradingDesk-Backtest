# Intraday document execution snapshot

`summary.json` is the complete `/summary` object extracted from the tracked
`validation/baselines/20260606T_doc_core_execute_r2.json`, serialized as UTF-8
JSON with two-space indentation and a trailing newline. No values were changed.
The original ignored report was `validation/reports/20260606T_doc_core_execute_r2/summary.json`.

These document tests compare historical executed evidence with the document,
templates, matrix, baseline, and comparison. They must run without operational
reports; skipping them would remove the executed-evidence assertions. This
fixture records that historical execution, rather than a new execution.

Source baseline SHA-256: `dec0a0f5d30236bb2a8764eb0a1f8db8a368fb104b384002ddd1fd88d36c50dc`

Fixture SHA-256: `f1a48ca6e07d355b55569be576901a2609229c4c587778b3e61257131e651cdb`
