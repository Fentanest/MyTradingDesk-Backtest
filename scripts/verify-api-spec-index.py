#!/usr/bin/env python3
"""Verify the broker-api index against a fixed API evidence-file contract.

Track 3 keeps ``docs/broker-apis`` as a curated evidence set. The expected
files and classifications are hard-coded: deriving the allowlist from a glob
was rejected because a stray file would then approve itself. Context-service
routes are deliberately excluded and checked by ``verify-context-api-index.py``.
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


class ContractError(RuntimeError):
    """A checked-in API index contract is missing or inconsistent."""


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ContractError(message)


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


def verify_fixed_files() -> None:
    actual_files = frozenset(
        path.name for path in BROKER_ROOT.iterdir() if path.is_file()
    )
    missing = sorted(EXPECTED_FILES - actual_files)
    unexpected = sorted(actual_files - EXPECTED_FILES)
    require(not missing, f"broker-apis 허용목록 파일 누락: {missing}")
    require(not unexpected, f"broker-apis 허용목록 밖 파일: {unexpected}")

    classified = [name for names in CLASSIFIED_FILES.values() for name in names]
    require(
        len(classified) == len(set(classified)), "분류 허용목록에 중복 파일이 있습니다"
    )
    require(
        set(classified) == EXPECTED_FILES - {"README.md"},
        "분류 허용목록과 파일 허용목록이 일치하지 않습니다",
    )
    require(
        set(ROW_CONTRACTS) == set(classified),
        "행 계약과 분류 허용목록이 일치하지 않습니다",
    )


def verify_index_rows(index: str) -> None:
    for heading, filenames in CLASSIFIED_FILES.items():
        section = section_body(index, heading)
        for filename in filenames:
            link = f"[`{filename}`](./{filename})"
            require(link in section, f"{heading} 분류에 파일 링크 누락: {filename}")
            row = next((line for line in section.splitlines() if link in line), "")
            require(row.startswith("|"), f"인덱스 표 행이 아닙니다: {filename}")
            urls, compared_at = ROW_CONTRACTS[filename]
            for url in urls:
                require(url in row, f"{filename} 원본 URL 누락: {url}")
            require(compared_at in row, f"{filename} 최종 대조일 누락: {compared_at}")

    for broker, url in (
        ("Toss", TOSS_PORTAL),
        ("Kiwoom", KIWOOM_PORTAL),
        ("LS증권", LS_PORTAL),
        ("KIS", KIS_PORTAL),
        ("DB증권", DBSEC_PORTAL),
    ):
        require(broker in index and url in index, f"브로커 원본 포털 누락: {broker}")
    portal_table = section_body(index, "## 브로커 원본 포털")
    for broker in ("Toss", "Kiwoom", "LS증권", "KIS", "DB증권"):
        row = next(
            (line for line in portal_table.splitlines() if line.startswith(f"| {broker} |")),
            "",
        )
        require(
            ("2026-10-03" if broker != "DB증권" else "2026-09-24") in row,
            f"브로커 최종 대조일 누락: {broker}",
        )


def verify_frozen_pairs() -> None:
    for korean_name, english_name in FROZEN_PAIRS:
        korean = (BROKER_ROOT / korean_name).read_text(encoding="utf-8-sig")
        english = (BROKER_ROOT / english_name).read_text(encoding="utf-8-sig")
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
        content = (BROKER_ROOT / filename).read_text(encoding="utf-8-sig")
        require(
            canonical in "\n".join(content.splitlines()[:12]),
            f"비교 정본 배너 누락: {filename}",
        )


def verify_local_links() -> None:
    for document_path in BROKER_ROOT.glob("*.md"):
        document = document_path.read_text(encoding="utf-8-sig")
        for target in re.findall(r"\]\(\./([^\s)#]+)(?:#[^)]+)?\)", document):
            require(
                (BROKER_ROOT / target).is_file(),
                f"깨진 broker-apis 상호링크: {document_path.name} -> {target}",
            )


def verify_toss_snapshot(index: str) -> None:
    snapshot_path = BROKER_ROOT / "toss_openapi.json"
    raw = snapshot_path.read_bytes()
    snapshot = json.loads(raw)
    require(snapshot.get("openapi") == "3.1.0", "Toss snapshot OpenAPI 버전 불일치")
    require(
        snapshot.get("info", {}).get("version") == "1.2.19", "Toss snapshot 버전 불일치"
    )
    require(len(snapshot.get("paths", {})) == 33, "Toss snapshot 경로 수 불일치")
    require(
        len(snapshot.get("components", {}).get("schemas", {})) == 90,
        "Toss snapshot schema 수 불일치",
    )
    digest = hashlib.sha256(raw).hexdigest()
    require(
        digest == "7588debd863ac074e9e408185413ab573c3d45e9221e8cedaeec7c54ee295f03",
        f"Toss snapshot SHA-256 불일치: {digest}",
    )
    for source_url in (
        "https://openapi.tossinvest.com/openapi-docs/overview.md",
        "https://openapi.tossinvest.com/openapi-docs/latest/api-reference/README.md",
        TOSS_SPEC,
        "https://openapi.tossinvest.com/openapi-docs/latest/asyncapi.json",
    ):
        require(source_url in index, f"Toss LLM 원본 포인터 흡수 누락: {source_url}")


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
