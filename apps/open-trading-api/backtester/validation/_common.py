"""Shared JSON, summary-path, strategy-id, status and CLI helpers for validation scripts."""

from __future__ import annotations

import json
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Any


def load_json(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def load_manifest(path: Path) -> dict[str, Any]:
    return load_json(path)


def normalize_base_url(base_url: str) -> str:
    return base_url.rstrip("/")


def build_curl_command(url: str, payload: dict[str, Any]) -> str:
    return (
        "curl -sS -X POST "
        f"'{url}' "
        "-H 'Content-Type: application/json' "
        f"--data '{json.dumps(payload, ensure_ascii=False)}'"
    )


def load_matrix(path: Path) -> dict[str, Any]:
    with path.open("r", encoding="utf-8") as handle:
        return json.load(handle)


def write_json(path: Path, payload: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def write_json_cli(
    payload: dict[str, Any],
    *,
    output: str = "-",
    pretty: bool = False,
) -> None:
    text = json.dumps(payload, ensure_ascii=False, indent=2 if pretty else None)
    if output == "-":
        print(text)
    else:
        path = Path(output)
        path.write_text(text + ("\n" if not text.endswith("\n") else ""), encoding="utf-8")


def write_dashboard_markdown(output_path: Path, markdown: str) -> Path:
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(markdown, encoding="utf-8")
    return output_path


def run_dashboard_markdown_cli(
    *,
    flag: str,
    description: str,
    renderer: Callable[[Path], str],
    argv: Sequence[str] | None = None,
) -> int:
    import argparse

    parser = argparse.ArgumentParser(description=description)
    parser.add_argument(flag, required=True, help="Directory containing dashboard inputs")
    parser.add_argument(
        "--output",
        help="Optional markdown output path; defaults to <directory>/DASHBOARD.md",
    )
    args = parser.parse_args(argv)
    target = Path(getattr(args, flag[2:].replace("-", "_"))).resolve()
    output_path = Path(args.output).resolve() if args.output else target / "DASHBOARD.md"
    write_dashboard_markdown(output_path, renderer(target))
    return 0


def resolve_summary_path(path: Path, *, report_dir_only: bool = False) -> Path:
    if report_dir_only or path.is_dir():
        return path / "summary.json"
    return path


def resolve_summary_argument(
    *,
    summary_path: str | None,
    report_dir: str | None,
) -> Path:
    if summary_path:
        return Path(summary_path)
    if report_dir:
        return resolve_summary_path(Path(report_dir), report_dir_only=True)
    raise ValueError("summary_path or report_dir is required")


def collect_strategy_ids(manifest: dict[str, Any]) -> list[str]:
    ids: list[str] = []
    seen: set[str] = set()
    for key in ("backtest_smoke_runs", "watchbot_invariant_runs"):
        for run in manifest.get(key, []):
            strategy_id = str(run.get("strategy_id") or "").strip()
            if strategy_id and strategy_id not in seen:
                seen.add(strategy_id)
                ids.append(strategy_id)
    return ids


_STATUS_LABELS = {
    "passed": "PASS",
    "failed": "FAIL",
    "partial": "PARTIAL",
    "planned": "PLANNED",
}


def render_status(value: Any) -> str:
    normalized = str(value or "").strip().lower()
    if normalized in _STATUS_LABELS:
        return _STATUS_LABELS[normalized]
    if normalized in {"", "missing"}:
        return "-"
    return str(value)


def _render_status_core(
    value: Any,
    *,
    empty_value: str | None,
    fallback_unknown: bool,
) -> str:
    if value is True:
        return "PASS"
    if value is False:
        return "FAIL"
    normalized = str(value or "").strip().lower()
    if normalized in {"passed", "true"}:
        return "PASS"
    if normalized in {"failed", "false"}:
        return "FAIL"
    if normalized in _STATUS_LABELS:
        return _STATUS_LABELS[normalized]
    if empty_value is not None and normalized in {"", "none", "null"}:
        return empty_value
    return "UNKNOWN" if fallback_unknown else str(value)


def render_status_emoji(value: Any) -> str:
    # Preserve a failed boolean gate; ``False or ""`` would otherwise render it
    # as UNKNOWN in the human-readable report.
    return _render_status_core(value, empty_value=None, fallback_unknown=True)


def render_report_status(value: Any) -> str:
    # ``False or ""`` collapses to the empty string, so handle booleans before
    # normalizing string-valued statuses.
    return _render_status_core(value, empty_value="-", fallback_unknown=False)


def count_statuses(entries: list[dict[str, Any]], key: str = "overall_status") -> dict[str, int]:
    counts: dict[str, int] = {}
    for entry in entries:
        status = entry[key]
        counts[status] = counts.get(status, 0) + 1
    return counts
