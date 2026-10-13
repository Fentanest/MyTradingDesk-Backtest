from validation.assert_intraday_validation_report import build_assertion


def test_assertion_requires_passed_by_default():
    summary = {
        "overall_status": "planned",
        "backtest": {"overall_status": "planned", "total": 2},
    }

    result = build_assertion(
        summary,
        allow_partial=False,
        allow_planned=False,
        require_backtest=True,
    )

    assert result["passed"] is False
    assert "overall_status=planned" in result["issues"]


def test_assertion_can_allow_planned_results():
    summary = {
        "overall_status": "planned",
        "backtest": {"overall_status": "planned", "total": 2},
    }

    result = build_assertion(
        summary,
        allow_partial=False,
        allow_planned=True,
        require_backtest=True,
    )

    assert result["passed"] is True
    assert result["issues"] == []


def test_assertion_flags_missing_required_backtest_runs():
    summary = {
        "overall_status": "passed",
        "backtest": {"overall_status": "missing", "total": 0},
    }
    result = build_assertion(
        summary,
        allow_partial=False,
        allow_planned=False,
        require_backtest=True,
    )
    assert result["passed"] is False
    assert "backtest runs missing" in result["issues"]
    assert "backtest summary missing" in result["issues"]
