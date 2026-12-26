#!/usr/bin/env bash
# D577 R2-OBJ-03: byte-for-byte 0-diff parity gate for shared Rust modules.
#
# Usage: scripts/check-rust-0diff-parity.sh <sibling-root> [--ref <git-ref>]
#
# Without --ref, compare the local working tree against the sibling checkout.
# With --ref, read the sibling path list and contents with `git ls-tree` and
# `git show` only. A missing sibling root or an unresolvable --ref is a
# graceful skip (exit 0); any missing file or byte difference fails.
set -u

usage() {
    echo "usage: $0 <sibling-root> [--ref <git-ref>]" >&2
}

if [ "$#" -lt 1 ]; then
    usage
    exit 2
fi

SIBLING_ROOT="$1"
shift
SIBLING_REF=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --ref)
            if [ "$#" -lt 2 ]; then
                usage
                exit 2
            fi
            SIBLING_REF="$2"
            shift 2
            ;;
        *)
            echo "unknown argument: $1" >&2
            usage
            exit 2
            ;;
    esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [ ! -d "${SIBLING_ROOT}" ]; then
    echo "skip: sibling repository root not found: ${SIBLING_ROOT}" >&2
    exit 0
fi

USE_REF=0
if [ -n "${SIBLING_REF}" ]; then
    if ! git -C "${SIBLING_ROOT}" rev-parse --verify --quiet "${SIBLING_REF}^{commit}" >/dev/null 2>&1; then
        echo "skip: --ref '${SIBLING_REF}' cannot be resolved in sibling repository: ${SIBLING_ROOT}" >&2
        exit 0
    fi
    USE_REF=1
fi

CORE="apps/open-trading-api/core-engine-rust"
PATHS=(
    # D576 0-diff core-engine-rust files (including net_egress.rs added in W1/W2).
    "${CORE}/src/candlestick.rs"
    "${CORE}/src/candlestick/multi_bar.rs"
    "${CORE}/src/candlestick/three_bar.rs"
    "${CORE}/src/candlestick/two_bar.rs"
    "${CORE}/src/graph_runtime/candlestick_u10b_tests.rs"
    "${CORE}/src/graph_runtime/candlestick_u10c_tests.rs"
    "${CORE}/src/graph_runtime/candlestick_u10d_tests.rs"
    "${CORE}/src/graph_runtime/candlestick_u10e_tests.rs"
    "${CORE}/src/graph_runtime/momentum_tests.rs"
    "${CORE}/src/graph_runtime/protection.rs"
    "${CORE}/src/graph_runtime/s2_tests.rs"
    "${CORE}/src/graph_runtime/selected_tests.rs"
    "${CORE}/src/graph_runtime/u2_tests.rs"
    "${CORE}/src/indicators_ma.rs"
    "${CORE}/src/indicators_momentum.rs"
    "${CORE}/src/indicators_selected.rs"
    "${CORE}/src/intraday_evidence.rs"
    "${CORE}/src/intraday_json.rs"
    "${CORE}/src/net_egress.rs"
    "${CORE}/src/param_resolution.rs"
    "${CORE}/src/provider_finality.rs"
    "${CORE}/src/strategy/observation.rs"
    # D576 0-diff Rust tool sources.
    "apps/open-trading-api/tools/n10p_native60_resolver/examples/n10p_measurement.rs"
    "apps/open-trading-api/tools/n10p_native60_resolver/src/lib.rs"
    "apps/open-trading-api/tools/n160a-preparation/rust/src/main.rs"
    # D577 Wave 3 (RUST-050..062) newly promoted 0-diff modules.
    "${CORE}/src/official_calendar_core.rs"
    "${CORE}/src/calendar_types.rs"
    "${CORE}/src/candle_time.rs"
    "${CORE}/src/domestic_session_contract.rs"
    "${CORE}/src/session_display_candle.rs"
    "${CORE}/src/strategy_runtime_types.rs"
    "${CORE}/src/us_minute_core.rs"
    "${CORE}/src/session_authority_core.rs"
    # D578 CP-3 Wave B (RUST-001..004) newly promoted 0-diff modules.
    "${CORE}/src/ls_rest_parser_core.rs"
    "${CORE}/src/ls_overseas_chart_core.rs"
    "${CORE}/src/us_session_core.rs"
    "${CORE}/src/session_eval_core.rs"
    "${CORE}/src/calendar_contract_core.rs"
    # D578 CP-3 Wave B (RUST-005..008) newly promoted 0-diff modules.
    "${CORE}/src/candle_expectations_core.rs"
    "${CORE}/src/indicator_context.rs"
    "${CORE}/src/master_parser_core.rs"
    "${CORE}/src/observability_core.rs"
    # D578 CP-3 Wave B (RUST-009..011) newly promoted 0-diff modules.
    "${CORE}/src/c1_preparation/observation_core.rs"
    "${CORE}/src/tail_offsets_core.rs"
    "${CORE}/src/candle_cache_budget.rs"
    "${CORE}/src/intraday_generation_core.rs"
    "${CORE}/src/series_fetch_core.rs"
)

FAILURES=0
for rel in "${PATHS[@]}"; do
    LOCAL="${ROOT}/${rel}"
    if [ ! -f "${LOCAL}" ]; then
        echo "missing local file: ${rel}" >&2
        FAILURES=$((FAILURES + 1))
        continue
    fi
    if [ "${USE_REF}" -eq 1 ]; then
        if [ -z "$(git -C "${SIBLING_ROOT}" ls-tree "${SIBLING_REF}" -- "${rel}")" ]; then
            echo "missing in sibling@${SIBLING_REF}: ${rel}" >&2
            FAILURES=$((FAILURES + 1))
            continue
        fi
        if ! git -C "${SIBLING_ROOT}" show "${SIBLING_REF}:${rel}" | cmp -s - "${LOCAL}"; then
            echo "diff: ${rel} (local vs ${SIBLING_ROOT}@${SIBLING_REF})" >&2
            FAILURES=$((FAILURES + 1))
        fi
    else
        OTHER="${SIBLING_ROOT}/${rel}"
        if [ ! -f "${OTHER}" ]; then
            echo "missing in sibling: ${rel}" >&2
            FAILURES=$((FAILURES + 1))
            continue
        fi
        if ! cmp -s "${LOCAL}" "${OTHER}"; then
            echo "diff: ${rel}" >&2
            FAILURES=$((FAILURES + 1))
        fi
    fi
done

if [ "${FAILURES}" -ne 0 ]; then
    echo "rust 0-diff parity failed: ${FAILURES} file(s)" >&2
    exit 1
fi
if [ "${USE_REF}" -eq 1 ]; then
    echo "rust 0-diff parity OK: ${#PATHS[@]} files (sibling ${SIBLING_ROOT}@${SIBLING_REF})"
else
    echo "rust 0-diff parity OK: ${#PATHS[@]} files (sibling ${SIBLING_ROOT})"
fi
exit 0
