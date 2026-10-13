from __future__ import annotations


def build_indicator_alias_strategy_payload() -> dict[str, object]:
    return {
        "id": "alias-test",
        "indicators": [
            {"id": "max.", "params": {"period": 20}},
            {"id": "lowest", "params": {"period": 10}},
        ],
        "entry": {"logic": "AND", "conditions": []},
        "exit": {"logic": "OR", "conditions": []},
    }
