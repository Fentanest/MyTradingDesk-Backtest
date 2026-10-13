from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TESTS_DIR = Path(__file__).resolve().parent

DOCUMENT_SECTION_23_REQUIREMENT_ANCHORS = {
    "실시간 미완성 봉이 아니라 `완성된 직전 봉` 기준으로 신호를 계산해야 한다.": {
        "document_anchors": {
            "test_intraday_document_watchbot_execution_coverage.py",
            "completed bar only evaluation",
        },
        "source_checks": {
            "test_intraday_document_watchbot_execution_coverage.py": {
                "completed bar only evaluation",
            },
        },
    },
    "수수료/세금/슬리피지를 백테스트와 워치봇에서 같은 의미로 반영해야 한다.": {
        "document_anchors": {
            "test_intraday_execution_manifest.py",
            "test_watchbot_invariant_runner.py",
        },
        "source_checks": {
            "test_intraday_execution_manifest.py": {
                'assert case["backtest_costs"]["commission_rate"] == case["execution_costs_pct"]["commission_rate_pct"] / 100.0',
                'assert case["backtest_costs"]["tax_rate"] == case["execution_costs_pct"]["tax_rate_pct"] / 100.0',
                'assert case["backtest_costs"]["slippage"] == case["execution_costs_pct"]["slippage_rate_pct"] / 100.0',
            },
        },
    },
    "단순 RSI/스토캐스틱 과열 매도로 슈퍼사이클 구간을 너무 일찍 놓치지 않도록 해야 한다.": {
        "document_anchors": {
            "test_intraday_document_watchbot_execution_coverage.py",
            "plain take-profit remains inhibited after adaptive trail activation",
            "test_intraday_document_missing_feature_gap_coverage.py",
            "supercycle_regime",
        },
        "source_checks": {
            "test_intraday_document_watchbot_execution_coverage.py": {
                "plain take-profit remains inhibited after adaptive trail activation",
            },
            "test_intraday_document_missing_feature_gap_coverage.py": {
                '"4.4_exit_override_and_regime_switch": {"adaptive_exit", "supercycle_regime"}',
            },
        },
    },
    "과열 구간에서는 고정 익절보다 추세 추종형 청산으로 스위칭할 수 있어야 한다.": {
        "document_anchors": {
            "test_intraday_document_watchbot_execution_coverage.py",
            "plain take-profit remains inhibited after adaptive trail activation",
            "test_intraday_document_missing_feature_gap_coverage.py",
            "adaptive_exit",
        },
        "source_checks": {
            "test_intraday_document_watchbot_execution_coverage.py": {
                "plain take-profit remains inhibited after adaptive trail activation",
            },
            "test_intraday_document_missing_feature_gap_coverage.py": {
                '"4.4_exit_override_and_regime_switch": {"adaptive_exit", "supercycle_regime"}',
            },
        },
    },
    "15분봉 진입 시 일봉 필터 같은 상위 타임프레임 필터를 걸 수 있어야 한다.": {
        "document_anchors": {
            "test_intraday_document_missing_feature_gap_coverage.py",
            "higher_tf_rsi_regime",
        },
        "source_checks": {
            "test_intraday_document_missing_feature_gap_coverage.py": {
                '"4.5_mtf_filter": {"higher_tf_rsi_regime"}',
            },
        },
    },
    "특정 시각 이후 신규 진입 금지, 장 종료 전 강제 청산 같은 시간 규칙이 필요하다.": {
        "document_anchors": {
            "test_intraday_document_watchbot_execution_coverage.py",
            "time_window_guard mirrors watchbot time window",
            "test_intraday_execution_manifest.py",
            "time_window_guard",
        },
        "source_checks": {
            "test_intraday_document_watchbot_execution_coverage.py": {
                "time_window_guard mirrors watchbot time window",
                "allow_overnight false requires force_exit_at_hhmm",
            },
            "test_intraday_execution_manifest.py": {
                'if "time_window_guard" in indicators:',
                'assert time_window.get("allow_entry_after_hhmm")',
                'assert time_window.get("allow_entry_before_hhmm")',
            },
        },
    },
}


def test_document_section_23_common_operational_requirements_remain_mapped_to_proof_anchors() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    failures: list[str] = []

    for requirement_text, config in DOCUMENT_SECTION_23_REQUIREMENT_ANCHORS.items():
        if requirement_text not in document_text:
            failures.append(f"document missing section 2.3 requirement text: {requirement_text}")
        for anchor in sorted(config["document_anchors"]):
            if anchor not in document_text:
                failures.append(
                    f"document missing section 2.3 proof anchor for requirement {requirement_text}: {anchor}"
                )

        for file_name, expected_strings in config["source_checks"].items():
            path = TESTS_DIR / file_name
            if not path.exists():
                failures.append(f"missing proof anchor test file: {file_name}")
                continue
            text = path.read_text(encoding="utf-8")
            for expected in sorted(expected_strings):
                if expected not in text:
                    failures.append(
                        f"{file_name}: missing proof string for requirement {requirement_text}: {expected}"
                    )

    assert not failures, "\n".join(failures)
