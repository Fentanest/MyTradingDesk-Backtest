"""Shared broker/API spec index verification core (WTS/BT byte 0-diff)."""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections.abc import Callable, Iterable
from pathlib import Path
from typing import Any

from .utils import ContractError, require, sha256_bytes


def section_body(document: str, heading: str) -> str:
    heading_match = re.search(
        rf"^{re.escape(heading)}\s*$", document, flags=re.MULTILINE
    )
    require(heading_match is not None, f"인덱스 구획 누락: {heading}")
    level = len(heading) - len(heading.lstrip("#"))
    next_heading = re.search(
        rf"^#{{1,{level}}}\s+",
        document[heading_match.end() :],
        flags=re.MULTILINE,
    )
    end = (
        len(document)
        if next_heading is None
        else heading_match.end() + next_heading.start()
    )
    return document[heading_match.end() : end]


def verify_fixed_files(
    broker_root: Path,
    expected_files: frozenset[str],
    classified_files: dict[str, Iterable[str]],
    row_contracts: dict[str, Any],
) -> None:
    actual_files = frozenset(
        path.name for path in broker_root.iterdir() if path.is_file()
    )
    missing = sorted(expected_files - actual_files)
    unexpected = sorted(actual_files - expected_files)
    require(not missing, f"broker-apis 허용목록 파일 누락: {missing}")
    require(not unexpected, f"broker-apis 허용목록 밖 파일: {unexpected}")

    classified = [name for names in classified_files.values() for name in names]
    require(
        len(classified) == len(set(classified)), "분류 허용목록에 중복 파일이 있습니다"
    )
    require(
        set(classified) == expected_files - {"README.md"},
        "분류 허용목록과 파일 허용목록이 일치하지 않습니다",
    )
    require(
        set(row_contracts) == set(classified),
        "행 계약과 분류 허용목록이 일치하지 않습니다",
    )


def verify_index_rows(
    index: str,
    classified_files: dict[str, Iterable[str]],
    row_contracts: dict[str, Any],
    portals: Iterable[tuple[str, str, str]],
    *,
    portal_table_heading: str = "## 브로커 원본 포털",
) -> None:
    portals = tuple(portals)
    for heading, filenames in classified_files.items():
        section = section_body(index, heading)
        for filename in filenames:
            link = f"[`{filename}`](./{filename})"
            require(link in section, f"{heading} 분류에 파일 링크 누락: {filename}")
            row = next((line for line in section.splitlines() if link in line), "")
            require(row.startswith("|"), f"인덱스 표 행이 아닙니다: {filename}")
            urls, compared_at = row_contracts[filename]
            for url in urls:
                require(url in row, f"{filename} 원본 URL 누락: {url}")
            require(compared_at in row, f"{filename} 최종 대조일 누락: {compared_at}")

    for broker, url, _compared_at in portals:
        require(broker in index and url in index, f"브로커 원본 포털 누락: {broker}")
    portal_table = section_body(index, portal_table_heading)
    for broker, _url, compared_at in portals:
        row = next(
            (line for line in portal_table.splitlines() if line.startswith(f"| {broker} |")),
            "",
        )
        require(compared_at in row, f"브로커 최종 대조일 누락: {broker}")


def verify_frozen_pairs(
    broker_root: Path, frozen_pairs: Iterable[tuple[str, str]]
) -> None:
    for korean_name, english_name in frozen_pairs:
        korean = (broker_root / korean_name).read_text(encoding="utf-8-sig")
        english = (broker_root / english_name).read_text(encoding="utf-8-sig")
        require(
            "동결 영문판:" in "\n".join(korean.splitlines()[:8]),
            f"ko 동결 링크 누락: {korean_name}",
        )
        require(f"](./{english_name})" in korean, f"ko→en 상호링크 누락: {korean_name}")
        require(
            "Frozen English edition (2026-06-04)"
            in "\n".join(english.splitlines()[:10]),
            f"영문 동결 배너 누락: {english_name}",
        )
        require(
            f"](./{korean_name})" in english, f"en→ko 상호링크 누락: {english_name}"
        )

    canonical = "./4-broker-detailed-comparison-ko.md"
    for filename in (
        "toss-vs-kiwoom-ls-kis-comparison-ko.md",
        "kiwoom-vs-kis-detailed-capability-comparison-ko.md",
        "kiwoom-vs-kis-detailed-capability-comparison.md",
    ):
        content = (broker_root / filename).read_text(encoding="utf-8-sig")
        require(
            canonical in "\n".join(content.splitlines()[:12]),
            f"비교 정본 배너 누락: {filename}",
        )


def verify_local_links(broker_root: Path) -> None:
    for document_path in broker_root.glob("*.md"):
        document = document_path.read_text(encoding="utf-8-sig")
        for target in re.findall(r"\]\(\./([^\s)#]+)(?:#[^)]+)?\)", document):
            require(
                (broker_root / target).is_file(),
                f"깨진 broker-apis 상호링크: {document_path.name} -> {target}",
            )


def verify_toss_snapshot(
    broker_root: Path,
    index: str,
    *,
    expected_version: str,
    expected_path_count: int,
    expected_schema_count: int,
    expected_sha256: str,
    source_urls: Iterable[str],
) -> None:
    snapshot_path = broker_root / "toss_openapi.json"
    raw = snapshot_path.read_bytes()
    snapshot = json.loads(raw)
    require(snapshot.get("openapi") == "3.1.0", "Toss snapshot OpenAPI 버전 불일치")
    require(
        snapshot.get("info", {}).get("version") == expected_version,
        "Toss snapshot 버전 불일치",
    )
    require(
        len(snapshot.get("paths", {})) == expected_path_count,
        "Toss snapshot 경로 수 불일치",
    )
    require(
        len(snapshot.get("components", {}).get("schemas", {}))
        == expected_schema_count,
        "Toss snapshot schema 수 불일치",
    )
    digest = sha256_bytes(raw)
    require(
        digest == expected_sha256,
        f"Toss snapshot SHA-256 불일치: {digest}",
    )
    for source_url in source_urls:
        require(source_url in index, f"Toss LLM 원본 포인터 흡수 누락: {source_url}")


def run_check(
    index_path: Path,
    expected_files: frozenset[str],
    classified_files: dict[str, Iterable[str]],
    verifiers: tuple[
        Callable[[], None],
        Callable[[str], None],
        Callable[[], None],
        Callable[[], None],
        Callable[[str], None],
    ],
) -> None:
    verify_fixed, verify_rows, verify_frozen, verify_links, verify_toss = verifiers
    verify_fixed()
    index = index_path.read_text(encoding="utf-8-sig")
    verify_rows(index)
    verify_frozen()
    verify_links()
    verify_toss(index)
    counts = ", ".join(
        f"{heading.lstrip('# ')} {len(tuple(files))}"
        for heading, files in classified_files.items()
    )
    print(f"broker API 명세 인덱스 통과: {len(expected_files)} files ({counts})")


def run_cli(description: str | None, check_fn: Callable[[], None]) -> int:
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument(
        "--check", action="store_true", help="고정 허용목록과 인덱스를 검증"
    )
    args = parser.parse_args()
    if not args.check:
        parser.error("--check가 필요합니다")
    try:
        check_fn()
    except (ContractError, OSError, json.JSONDecodeError) as exc:
        print(f"broker API 명세 인덱스 실패: {exc}", file=sys.stderr)
        return 1
    return 0
