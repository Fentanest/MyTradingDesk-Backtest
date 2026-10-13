# M1-A isolated ledger runner

This directory belongs only to the M1-A measurement job. The dispatcher accepts
synthetic inputs below a unique `/tmp/m1-measure.*` root, rejects symlinks and
worktree/operational data paths, and records skipped or censored cells instead
of treating them as zero-cost successes.

The full workflow is the command sequence in
`docs/jobs/todo/m1-series-ledger-memory-plan-20260907.md` §10.3. Run `preflight`
first. Large generation, archive builds, and matrices start only when both the
fixed cgroup readback and a network namespace whose authoritative
`/proc/net/dev` contains only `lo` and whose `/proc/net/route` has no data rows
pass.  `/sys/class/net` is recorded only as auxiliary evidence because this
host denies a fresh sysfs mount and an inherited sysfs can show host devices. If
namespace creation is unavailable, the fixed fallback permits only the 1 MB
pure-file generator/inventory regressions under RLIMIT.

Archive compilation is outside the measured workload and uses its separately
approved envelope: `MemoryHigh=3 GiB`, `MemoryMax=4 GiB`, `CPUQuota=400%`,
`CARGO_BUILD_JOBS=4`, and at most 3600 seconds per revision / 90 minutes across
the three revisions. It is nevertheless charged to the same four-hour clock,
which starts before the preflight probes. No generator, build, validation,
measurement, or trace child starts after that deadline; bounded teardown and
summary overrun are reported separately. Measurement and trace children remain
fixed at 2 GiB, one CPU, and zero swap.

The Rust file is copied only into a SHA-verified `git archive`. It measures the
existing monolithic projection and WAL paths; it is not a production repair.
These filesystem-only cases have no injectable actual transport boundary. A
self-test-only deny counter and literal zero are both rejected as transport
evidence, so transport remains `null/unmeasured` and semantic tool validation
fails. The current comparison revision (`2c62fccb`) must complete
ledger/history/joint attempts before either historical revision starts. A
failed 100 MB lane is persisted and blocks that lane's larger, sequential, and
contention expansion.

Every planned process run has an explicit `(revision, matrix, size, case,
repetition)` status. Missing identities, unavailable required history/joint
seams, missing measurement `/proc` fields, unmeasured transport, or incomplete
semantic tool validation are instrumentation failures (grade 3), not resource
limits (grade 2). Immutable-source audit summarization writes corrected
aggregates to a separate `/tmp/m1-measure.*` root outside the source tree and
never edits official raw evidence. Equal or descendant output paths are refused
before any file or directory is created. Trace checks the absolute remaining
budget again after fixture verification and immediately before its guarded
child launch.
