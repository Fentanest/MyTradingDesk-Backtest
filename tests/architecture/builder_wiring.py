from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[2]
FE = ROOT / "apps" / "open-trading-api" / "strategy_builder" / "frontend" / "src"


def read(relative: str) -> str:
    return (FE / relative).read_text(encoding="utf-8")


def test_builder_new_board_keeps_real_state_and_removes_draft_surface():
    formal_route = read("app/builder/page.tsx")
    workspace = read("components/board/builder/BuilderWorkspacePage.tsx")
    indicator = read("components/board/builder/editors/IndicatorSelector.tsx")
    condition = read("components/board/builder/editors/ConditionBuilder.tsx")
    risk = read("components/board/builder/editors/RiskManager.tsx")

    assert "BuilderWorkspacePage" in formal_route
    assert "useStrategyBuilder" in workspace
    assert "useLocalStrategies" in workspace
    assert "parseYamlToBuilderState" in workspace
    assert "PreviewPanel" in workspace
    assert 'href="/backtest"' in workspace
    assert "백테스트 실행" not in workspace
    assert "BuilderState" in workspace
    assert "ALL_INDICATORS.length" in indicator
    assert "조합 프리미티브" in indicator
    assert "현재 구성에 보완하면 좋은 지표군" in indicator
    assert "handleAddIndicator(indicator)" in indicator
    assert 'aria-label="조건 논리 연산자"' in condition
    assert "onReorderConditions" in condition
    assert "draggable" in condition
    assert "stageAction" in condition
    for contract in (
        "positionSizing",
        "stopLoss",
        "takeProfit",
        "trailingStop",
        "breakEven",
        "entryWindow",
        "timeStop",
        "profitProtect",
        "regimeGuard",
        "maxDailyBuysPerSymbol",
    ):
        assert contract in risk
    # 계약 1.2: 적응형 청산 카드는 삭제(RISK_LEGACY_KEY_REMOVED), 수익 보호 안내 문구 고정.
    assert "adaptiveExit" not in risk
    assert "보호선 아래 완성봉 종가가 나오면 남은 물량을 팝니다 — 체결가는 보장하지 않습니다" in risk

    assert not (FE / "components" / "builder" / "ConditionBuilder.tsx").exists()
    assert not (FE / "app" / "builder" / "wiki" / "page.tsx").exists()
    assert not (FE / "app" / "design-preview").exists()


def test_graph_trigger_contract_is_identical_in_rust_and_visible_builder_ui():
    expected = [
        ("bar_close", "봉 마감"),
        ("quote_tick", "실시간 시세 갱신"),
        ("session_open", "세션 시작"),
        ("session_close", "세션 종료"),
        ("order_fill", "주문 체결"),
        ("position_closed", "포지션 전량 청산"),
    ]
    rust = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "core-engine-rust"
        / "src"
        / "graph_runtime"
        / "model.rs"
    ).read_text(encoding="utf-8")
    frontend = read("lib/builder/runtimeSupport.ts")
    selector = read(
        "components/board/builder/editors/EvaluationTriggerSelector.tsx"
    )

    rust_block = re.search(
        r"WATCH_BOT_GRAPH_TRIGGERS:\s*\[&str;\s*6\]\s*=\s*\[(.*?)\];",
        rust,
        re.S,
    )
    assert rust_block is not None
    rust_values = re.findall(r'"([a-z_]+)"', rust_block.group(1))
    frontend_values = re.findall(r'value:\s*"([a-z_]+)"', frontend)
    frontend_contract = re.findall(
        r'value:\s*"([a-z_]+)"\s*,\s*label:\s*"([^"]+)"', frontend
    )
    assert rust_values == [value for value, _ in expected]
    assert frontend_values == [value for value, _ in expected]
    assert frontend_contract == expected
    assert "GRAPH_TRIGGER_DEFINITIONS.map" in selector
    assert "라이브 전용" in selector


def test_fill_event_condition_sources_are_visible_and_execute_in_stage_builder():
    condition = read("components/board/builder/editors/ConditionBuilder.tsx")
    serializer = read("lib/builder/yamlSerializer.ts")
    rust_model = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "core-engine-rust"
        / "src"
        / "graph_runtime"
        / "model.rs"
    ).read_text(encoding="utf-8")
    rust_runtime = (
        ROOT
        / "apps"
        / "open-trading-api"
        / "core-engine-rust"
        / "src"
        / "graph_runtime"
        / "interpreter.rs"
    ).read_text(encoding="utf-8")

    for field in ("side", "fill_qty", "fill_price", "order_id"):
        assert f'value: "{field}"' in condition
    assert 'eventFieldsEnabled={eventFieldsEnabled}' in read(
        "components/board/builder/BuilderWorkspacePage.tsx"
    )
    assert '`event.${left.eventField || "side"}`' in serializer
    assert 'Value::String("event".to_string())' in rust_model
    assert 'state.get(&format!("event.{field}"))' in rust_runtime
