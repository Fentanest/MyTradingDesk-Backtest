from collections import defaultdict
from pathlib import Path
import re


BACKTESTER_ROOT = Path(__file__).resolve().parents[1]
TEMPLATES_DIR = BACKTESTER_ROOT / "templates_experimental"


def test_intraday_template_metadata_names_are_unique() -> None:
    name_to_ids: dict[str, list[str]] = defaultdict(list)

    for path in sorted(TEMPLATES_DIR.glob("*.kis.yaml")):
        if not path.name.endswith(("_3m.kis.yaml", "_15m.kis.yaml")):
            continue

        text = path.read_text(encoding="utf-8")
        template_id_match = re.search(r"^\s*id:\s*([a-z0-9_]+(?:3m|15m))\s*$", text, re.M)
        name_match = re.search(r'^\s*name:\s*"([^"]+)"\s*$', text, re.M)
        if not template_id_match or not name_match:
            continue

        name_to_ids[name_match.group(1)].append(template_id_match.group(1))

    duplicates = {
        name: sorted(template_ids)
        for name, template_ids in sorted(name_to_ids.items())
        if len(template_ids) > 1
    }

    assert not duplicates, "\n".join(
        f"{name} -> {template_ids}" for name, template_ids in duplicates.items()
    )
