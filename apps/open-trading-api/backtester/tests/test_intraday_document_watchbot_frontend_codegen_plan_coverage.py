from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
DOCUMENT_PATH = (
    REPO_ROOT
    / "docs/implementation-plan-20260605-intraday-strategy-watchbot-signal-pack.md"
)
TESTS_DIR = Path(__file__).resolve().parent

DOCUMENT_SECTION_8_TO_10_ANCHORS = {
    "## 8.1 완료 봉 기준 실행 잠금": {
        "document_anchors": {
            "test_intraday_document_watchbot_execution_coverage.py",
            "completed bar only evaluation",
            "no duplicate same-bar order",
        },
        "source_checks": {
            "test_intraday_document_watchbot_execution_coverage.py": {
                "completed bar only evaluation",
                "no duplicate same-bar order",
            },
        },
    },
    "## 8.2 시간 규칙 추가": {
        "document_anchors": {
            "test_intraday_document_watchbot_execution_coverage.py",
            "time_window_guard mirrors watchbot time window",
            "allow_overnight false requires force_exit_at_hhmm",
        },
        "source_checks": {
            "test_intraday_document_watchbot_execution_coverage.py": {
                "time_window_guard mirrors watchbot time window",
                "allow_overnight false requires force_exit_at_hhmm",
            },
        },
    },
    "## 8.3 상위 타임프레임 필터 추가": {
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
    "## 8.4 추세 추종형 청산 상태 저장": {
        "document_anchors": {
            "test_intraday_document_watchbot_execution_coverage.py",
            "adaptive trail state is persisted",
            "regime state is persisted",
        },
        "source_checks": {
            "test_intraday_document_watchbot_execution_coverage.py": {
                "adaptive trail state is persisted",
                "regime state is persisted",
            },
        },
    },
    "## 9.1 Indicator Catalog 추가": {
        "document_anchors": {
            "test_intraday_document_core_coverage.py",
            "DOC_CORE_INDICATOR_IDS",
            "test_intraday_document_primitive_plan_coverage.py",
        },
        "source_checks": {
            "test_intraday_document_core_coverage.py": {
                "DOC_CORE_INDICATOR_IDS",
                "range_compression",
            },
            "test_intraday_document_primitive_plan_coverage.py": {
                "volume_ratio",
                "opening_range",
            },
        },
    },
    "## 9.2 Risk UI 확장": {
        "document_anchors": {
            "test_intraday_document_core_coverage.py",
            "timeStop",
            "entryWindow",
            "adaptiveExit",
            "regimeGuard",
            "test_intraday_document_builder_yaml_coverage.py",
            "extended_risk_round_trip",
        },
        "source_checks": {
            "test_intraday_document_core_coverage.py": {
                "timeStop",
                "entryWindow",
                "adaptiveExit",
                "regimeGuard",
            },
            "test_intraday_document_builder_yaml_coverage.py": {
                "extended_risk_round_trip",
            },
        },
    },
    "## 9.3 Preset 전략 추가": {
        "document_anchors": {
            "test_intraday_document_template_design_mapping.py",
            "test_intraday_document_core_surface_coverage.py",
        },
        "source_checks": {
            "test_intraday_document_template_design_mapping.py": {
                "bb_volume_breakout_3m",
                "orb_supercycle_trail_15m",
            },
            "test_intraday_document_core_surface_coverage.py": {
                "DOC_CORE_PRESET_IDS",
            },
        },
    },
    "### 10.1 Rust 전략 엔진": {
        "document_anchors": {
            "test_intraday_document_primitive_plan_coverage.py",
            "test_intraday_document_missing_feature_gap_coverage.py",
        },
        "source_checks": {
            "test_intraday_document_primitive_plan_coverage.py": {
                "runtime/codegen paths",
                "macd_divergence",
            },
            "test_intraday_document_missing_feature_gap_coverage.py": {
                "runtime/codegen anchors",
            },
        },
    },
    "### 10.2 Lean / Backtester codegen": {
        "document_anchors": {
            "test_intraday_document_primitive_plan_coverage.py",
            "test_intraday_document_missing_feature_gap_coverage.py",
        },
        "source_checks": {
            "test_intraday_document_primitive_plan_coverage.py": {
                "catalog paths",
            },
            "test_intraday_document_missing_feature_gap_coverage.py": {
                "catalog/shared builder anchors",
            },
        },
    },
}


def test_document_sections_8_to_10_remain_mapped_to_watchbot_frontend_and_codegen_proof_anchors() -> None:
    document_text = DOCUMENT_PATH.read_text(encoding="utf-8")
    failures: list[str] = []

    for section_heading, config in DOCUMENT_SECTION_8_TO_10_ANCHORS.items():
        if section_heading not in document_text:
            failures.append(f"document missing section heading: {section_heading}")

        for anchor in sorted(config["document_anchors"]):
            if anchor not in document_text:
                failures.append(f"{section_heading}: missing proof anchor in document: {anchor}")

        for file_name, expected_strings in config["source_checks"].items():
            source = (TESTS_DIR / file_name).read_text(encoding="utf-8")
            for expected in sorted(expected_strings):
                if expected not in source:
                    failures.append(f"{file_name}: missing proof token for {section_heading}: {expected}")

    assert not failures, "\n".join(failures)
