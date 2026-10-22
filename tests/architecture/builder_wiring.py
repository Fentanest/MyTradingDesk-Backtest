from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[2]


def test_graph_trigger_contract_keeps_the_rust_trigger_list():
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

    rust_block = re.search(
        r"WATCH_BOT_GRAPH_TRIGGERS:\s*\[&str;\s*6\]\s*=\s*\[(.*?)\];",
        rust,
        re.S,
    )
    assert rust_block is not None
    rust_values = re.findall(r'"([a-z_]+)"', rust_block.group(1))
    assert rust_values == [value for value, _ in expected]


def test_fill_event_condition_sources_execute_in_the_rust_graph_runtime():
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

    assert 'Value::String("event".to_string())' in rust_model
    assert 'state.get(&format!("event.{field}"))' in rust_runtime
