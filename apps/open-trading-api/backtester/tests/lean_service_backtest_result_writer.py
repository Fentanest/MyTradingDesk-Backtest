from __future__ import annotations

import json
from pathlib import Path


def write_fake_algorithm_payload(output_dir: Path, payload: dict[str, object]) -> None:
    output_dir.mkdir(parents=True, exist_ok=True)
    output_dir.joinpath("Algorithm.json").write_text(json.dumps(payload), encoding="utf-8")
