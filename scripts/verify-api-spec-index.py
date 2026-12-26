#!/usr/bin/env python3
"""Verify the broker-api index against a fixed API evidence-file contract.

Track 3 keeps ``docs/broker-apis`` as a curated evidence set. The expected
files and classifications are hard-coded: deriving the allowlist from a glob
was rejected because a stray file would then approve itself. Context-service
routes are WTS-only and deliberately excluded from this repository.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
BROKER_ROOT = REPO_ROOT / "docs/broker-apis"
INDEX_PATH = BROKER_ROOT / "README.md"

# File-level allowlist. Do not replace with a directory path, wildcard, or a
# value built from the current directory contents.
EXPECTED_FILES = frozenset(
    {
        "README.md",
        "4-broker-detailed-comparison-ko.md",
        "broker-api-changes-20260919-ko.md",
        "broker-api-changes-20260924-ko.md",
        "broker-api-changes-20261003-ko.md",
        "dbsec-openapi-structure-and-functional-spec-ko.md",
        "dbsec-openapi-tr-field-spec-ko.md",
        "dbsec-openapi-tr-field-spec.json",
        "sor-routing-delta-briefing-20260904-ko.md",
        "alpha-vantage-api-spec-ko.md",
        "finnhub-api-spec-ko.md",
        "kis-domestic-bond-daily-chart-api-spec-ko.md",
        "kis-open-trading-api-original-structure-and-functional-spec-ko.md",
        "kis-open-trading-api-original-structure-and-functional-spec.md",
        "kiwoom-rest-api-structure-and-functional-spec-ko.md",
        "kiwoom-rest-api-structure-and-functional-spec.md",
        "kiwoom-rest-api.xlsx",
        "kiwoom-vs-kis-detailed-capability-comparison-ko.md",
        "kiwoom-vs-kis-detailed-capability-comparison.md",
        "ls-sec-openapi-full-catalog-ko.md",
        "ls-sec-openapi-structure-and-functional-spec-ko.md",
        "ls-sec-openapi-tr-field-spec-ko.md",
        "ls-sec-openapi-tr-field-spec.json",
        "toss-internal-web-api-reusable-structures-ko.md",
        "toss-open-api-structure-and-functional-spec-ko.md",
        "toss-vs-kiwoom-ls-kis-comparison-ko.md",
        "toss_asyncapi.json",
        "toss_openapi.json",
    }
)

CLASSIFIED_FILES = {
    "### Toss": (
        "toss-open-api-structure-and-functional-spec-ko.md",
        "toss_asyncapi.json",
        "toss_openapi.json",
    ),
    "### Kiwoom": (
        "kiwoom-rest-api-structure-and-functional-spec-ko.md",
        "kiwoom-rest-api.xlsx",
        "kiwoom-rest-api-structure-and-functional-spec.md",
    ),
    "### LS증권": (
        "ls-sec-openapi-structure-and-functional-spec-ko.md",
        "ls-sec-openapi-full-catalog-ko.md",
        "ls-sec-openapi-tr-field-spec-ko.md",
        "ls-sec-openapi-tr-field-spec.json",
    ),
    "### KIS": (
        "kis-domestic-bond-daily-chart-api-spec-ko.md",
        "kis-open-trading-api-original-structure-and-functional-spec-ko.md",
        "kis-open-trading-api-original-structure-and-functional-spec.md",
    ),
    "### DB증권": (
        "dbsec-openapi-structure-and-functional-spec-ko.md",
        "dbsec-openapi-tr-field-spec-ko.md",
        "dbsec-openapi-tr-field-spec.json",
    ),
    "## 비교 문서": (
        "4-broker-detailed-comparison-ko.md",
        "broker-api-changes-20260919-ko.md",
        "broker-api-changes-20260924-ko.md",
        "broker-api-changes-20261003-ko.md",
        "sor-routing-delta-briefing-20260904-ko.md",
        "toss-vs-kiwoom-ls-kis-comparison-ko.md",
        "kiwoom-vs-kis-detailed-capability-comparison-ko.md",
        "kiwoom-vs-kis-detailed-capability-comparison.md",
    ),
    "## 브로커 외 표면": (
        "alpha-vantage-api-spec-ko.md",
        "finnhub-api-spec-ko.md",
        "toss-internal-web-api-reusable-structures-ko.md",
    ),
}

TOSS_PORTAL = "https://developers.tossinvest.com/docs"
TOSS_SPEC = "https://openapi.tossinvest.com/openapi-docs/latest/openapi.json"
TOSS_ASYNC_SPEC = "https://openapi.tossinvest.com/openapi-docs/latest/asyncapi.json"
KIWOOM_PORTAL = "https://openapi.kiwoom.com/guide/apiguide?dummyVal=0"
LS_PORTAL = "https://openapi.ls-sec.co.kr/apiservice"
KIS_PORTAL = "https://apiportal.koreainvestment.com/apiservice-summary"
DBSEC_PORTAL = "https://openapi.dbsec.co.kr/apiservice"
KIS_BOND_SAMPLE = (
    "https://github.com/koreainvestment/open-trading-api/blob/main/"
    "examples_user/domestic_bond/domestic_bond_functions.py"
)

ROW_CONTRACTS = {
    "alpha-vantage-api-spec-ko.md": (
        (
            "https://www.alphavantage.co/documentation/",
            "https://www.alphavantage.co/support/",
        ),
        "2026-09-01",
    ),
    "toss-open-api-structure-and-functional-spec-ko.md": ((TOSS_PORTAL,), "2026-10-03"),
    "toss_asyncapi.json": ((TOSS_ASYNC_SPEC,), "2026-10-03"),
    "toss_openapi.json": ((TOSS_SPEC,), "2026-10-03"),
    "kiwoom-rest-api-structure-and-functional-spec-ko.md": (
        (KIWOOM_PORTAL,),
        "2026-10-03",
    ),
    "kiwoom-rest-api.xlsx": ((KIWOOM_PORTAL,), "2026-09-19"),
    "kiwoom-rest-api-structure-and-functional-spec.md": (
        (KIWOOM_PORTAL,),
        "2026-10-03",
    ),
    "ls-sec-openapi-structure-and-functional-spec-ko.md": ((LS_PORTAL,), "2026-10-03"),
    "ls-sec-openapi-full-catalog-ko.md": ((LS_PORTAL,), "2026-10-03"),
    "ls-sec-openapi-tr-field-spec-ko.md": ((LS_PORTAL,), "2026-10-03"),
    "ls-sec-openapi-tr-field-spec.json": ((LS_PORTAL,), "2026-10-03"),
    "kis-domestic-bond-daily-chart-api-spec-ko.md": (
        (KIS_PORTAL, KIS_BOND_SAMPLE),
        "2026-09-02",
    ),
    "kis-open-trading-api-original-structure-and-functional-spec-ko.md": (
        (KIS_PORTAL,),
        "2026-10-03",
    ),
    "kis-open-trading-api-original-structure-and-functional-spec.md": (
        (KIS_PORTAL,),
        "2026-10-03",
    ),
    "4-broker-detailed-comparison-ko.md": (
        (TOSS_PORTAL, KIWOOM_PORTAL, LS_PORTAL, KIS_PORTAL),
        "2026-09-04",
    ),
    "broker-api-changes-20260919-ko.md": (
        (TOSS_PORTAL, KIWOOM_PORTAL, LS_PORTAL, KIS_PORTAL),
        "2026-09-19",
    ),
    "broker-api-changes-20260924-ko.md": (
        (TOSS_PORTAL, KIWOOM_PORTAL, LS_PORTAL, KIS_PORTAL),
        "2026-09-24",
    ),
    "broker-api-changes-20261003-ko.md": (
        (TOSS_PORTAL, KIWOOM_PORTAL, LS_PORTAL, KIS_PORTAL),
        "2026-10-03",
    ),
    "dbsec-openapi-structure-and-functional-spec-ko.md": (
        (DBSEC_PORTAL,),
        "2026-09-24",
    ),
    "dbsec-openapi-tr-field-spec-ko.md": ((DBSEC_PORTAL,), "2026-09-24"),
    "dbsec-openapi-tr-field-spec.json": ((DBSEC_PORTAL,), "2026-09-24"),
    "sor-routing-delta-briefing-20260904-ko.md": (
        (TOSS_PORTAL, KIWOOM_PORTAL, LS_PORTAL, KIS_PORTAL),
        "2026-09-04",
    ),
    "toss-vs-kiwoom-ls-kis-comparison-ko.md": (
        (TOSS_PORTAL, KIWOOM_PORTAL, LS_PORTAL, KIS_PORTAL),
        "2026-09-19",
    ),
    "kiwoom-vs-kis-detailed-capability-comparison-ko.md": (
        (KIWOOM_PORTAL, KIS_PORTAL),
        "2026-09-19",
    ),
    "kiwoom-vs-kis-detailed-capability-comparison.md": (
        (KIWOOM_PORTAL, KIS_PORTAL),
        "2026-09-19",
    ),
    "finnhub-api-spec-ko.md": (
        ("https://finnhub.io/static/swagger.json",),
        "2026-08-19",
    ),
    "toss-internal-web-api-reusable-structures-ko.md": (
        ("https://github.com/JungHoonGhae/tossinvest-cli",),
        "2026-06-04",
    ),
}

FROZEN_PAIRS = (
    (
        "kis-open-trading-api-original-structure-and-functional-spec-ko.md",
        "kis-open-trading-api-original-structure-and-functional-spec.md",
    ),
    (
        "kiwoom-rest-api-structure-and-functional-spec-ko.md",
        "kiwoom-rest-api-structure-and-functional-spec.md",
    ),
    (
        "kiwoom-vs-kis-detailed-capability-comparison-ko.md",
        "kiwoom-vs-kis-detailed-capability-comparison.md",
    ),
)



SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from _mtd_common.spec_index import (  # noqa: E402
    ContractError,
    require,
    section_body,
    verify_fixed_files as _verify_fixed_files,
    verify_frozen_pairs as _verify_frozen_pairs,
    verify_index_rows as _verify_index_rows,
    verify_local_links as _verify_local_links,
    verify_toss_snapshot as _verify_toss_snapshot,
)

PORTALS = (
    ("Toss", TOSS_PORTAL, "2026-10-03"),
    ("Kiwoom", KIWOOM_PORTAL, "2026-10-03"),
    ("LS증권", LS_PORTAL, "2026-10-03"),
    ("KIS", KIS_PORTAL, "2026-10-03"),
    ("DB증권", DBSEC_PORTAL, "2026-09-24"),
)


def verify_fixed_files() -> None:
    _verify_fixed_files(BROKER_ROOT, EXPECTED_FILES, CLASSIFIED_FILES, ROW_CONTRACTS)


def verify_index_rows(index: str) -> None:
    _verify_index_rows(index, CLASSIFIED_FILES, ROW_CONTRACTS, PORTALS)


def verify_frozen_pairs() -> None:
    _verify_frozen_pairs(BROKER_ROOT, FROZEN_PAIRS)


def verify_local_links() -> None:
    # Shared implementation walks BROKER_ROOT.glob("*.md").
    _verify_local_links(BROKER_ROOT)


def verify_toss_snapshot(index: str) -> None:
    _verify_toss_snapshot(
        BROKER_ROOT,
        index,
        expected_version="1.2.19",
        expected_path_count=33,
        expected_schema_count=90,
        expected_sha256="7588debd863ac074e9e408185413ab573c3d45e9221e8cedaeec7c54ee295f03",
        source_urls=(
            "https://openapi.tossinvest.com/openapi-docs/overview.md",
            "https://openapi.tossinvest.com/openapi-docs/latest/api-reference/README.md",
            TOSS_SPEC,
            "https://openapi.tossinvest.com/openapi-docs/latest/asyncapi.json",
        ),
    )


def check() -> None:
    verify_fixed_files()
    index = INDEX_PATH.read_text(encoding="utf-8-sig")
    verify_index_rows(index)
    verify_frozen_pairs()
    verify_local_links()
    verify_toss_snapshot(index)
    counts = ", ".join(
        f"{heading.lstrip('# ')} {len(files)}"
        for heading, files in CLASSIFIED_FILES.items()
    )
    print(f"broker API 명세 인덱스 통과: {len(EXPECTED_FILES)} files ({counts})")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check", action="store_true", help="고정 허용목록과 인덱스를 검증"
    )
    args = parser.parse_args()
    if not args.check:
        parser.error("--check가 필요합니다")
    try:
        check()
    except (ContractError, OSError, json.JSONDecodeError) as exc:
        print(f"broker API 명세 인덱스 실패: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
