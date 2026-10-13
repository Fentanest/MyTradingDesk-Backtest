from pathlib import Path


TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates"


def _strategy_id_for_template(path: Path) -> str | None:
    in_strategy = False

    for raw_line in path.read_text(encoding="utf-8").splitlines():
        stripped = raw_line.strip()

        if stripped == "strategy:":
            in_strategy = True
            continue

        if not in_strategy:
            continue

        if raw_line and not raw_line.startswith("  "):
            break

        if stripped.startswith("id:"):
            return stripped.split(":", 1)[1].strip().strip("\"'")

    return None


def test_template_filename_matches_strategy_id() -> None:
    mismatches: list[str] = []

    for path in sorted(TEMPLATES_DIR.glob("*.kis.yaml")):
        strategy_id = _strategy_id_for_template(path)
        expected = path.name.removesuffix(".kis.yaml")

        if strategy_id is None:
            mismatches.append(f"{path.name} -> missing strategy.id")
            continue

        if strategy_id != expected:
            mismatches.append(f"{path.name} -> strategy.id={strategy_id}")

    assert not mismatches, "\n".join(mismatches)
