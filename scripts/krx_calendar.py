"""KRX Article 5 inputs for the existing N1 raw/manifest projection owner.

Reviewed rule editions are immutable; a downloaded replacement is never an
automatic legal review. Annual official holidays supply exceptional/year-end
closures, including shifted December dates: guessing them from weekdays was
rejected. The verified board endpoint is only a title monitor (including
derivatives), not a complete equity notice feed or authority for clock times.
Request hashes identify method/URL/form with ephemeral OTP/CSRF omitted; they
are semantic query identities, not hashes of captured wire requests.
"""
from __future__ import annotations

from datetime import datetime, timezone
from html import unescape
from http.cookiejar import CookieJar
import json
from pathlib import Path
import re
from urllib.parse import urlencode
from urllib.request import build_opener, HTTPCookieProcessor, HTTPRedirectHandler, Request

import nxt_calendar as c

OTP_URL = "https://open.krx.co.kr/contents/COM/GenerateOTP.jspx"
HOLIDAY_URL = "https://open.krx.co.kr/contents/OPN/99/OPN99000001.jspx"
RULE_URL = "https://rule.krx.co.kr/out/regulation/regulationViewPop.do"
BOARD_URL = "https://data.krx.co.kr/contents/MDC/COMS/board/MDCCOMS010_S1D1.cmd"
OTP_FORM = {"name": "form", "bld": "MKD/01/0110/01100305/mkd01100305_01"}
BOARD_FORM = {"curPage": "1", "pageSize": "20", "mktId": "ALL", "condTp": "1",
              "titleContn": "매매거래시간", "boardId": "MDCINFO004"}


def holiday_form(year: str) -> dict:
    if not re.fullmatch(r"20\d{2}", year):
        raise ValueError("invalid KRX holiday year")
    return {"search_bas_yy": year, "gridTp": "KRX",
            "pagePath": "/contents/MKD/01/0110/01100305/MKD01100305.jsp"}


def request_identity(url: str, form: dict) -> dict:
    return {"method": "POST", "url": url,
            "body": {k: v for k, v in form.items() if k not in ("code", "_csrf")}}


def capture(root: Path, url: str, form: dict, raw: bytes, origin: str) -> dict:
    request = request_identity(url, form)
    record = {"schema_version": 1, "source": "krx", "request": request,
              "request_hash": c.digest(c.encode(request)), "response_hash": c.save_raw(root, raw),
              "collected_at": datetime.now(timezone.utc).isoformat(), "origin": origin,
              "request_hash_scope": "semantic_query_without_otp_csrf"}
    record["manifest_id"] = c.digest(c.encode(record))
    c.atomic(root / "calendar-proofs" / (record["manifest_id"] + ".json"), c.encode(record), immutable=True)
    # Include the manifest in the same hash-verified source chain as the raw.
    record["manifest_hash"] = c.save_raw(root, c.encode(record))
    return record


def replay(root: Path, record: dict, url: str, form: dict) -> bytes:
    content = json.loads(c.read_raw(root, record["manifest_hash"]))
    identity = content.pop("manifest_id")
    if identity != c.digest(c.encode(content)) or identity != record["manifest_id"]:
        raise RuntimeError("KRX manifest identity mismatch")
    request = request_identity(url, form)
    if content["request"] != request or content["request_hash"] != c.digest(c.encode(request)):
        raise RuntimeError("KRX request identity mismatch")
    if content["response_hash"] != record["response_hash"]:
        raise RuntimeError("KRX response identity mismatch")
    return c.read_raw(root, content["response_hash"])


def holidays(raw: bytes, year: str) -> dict[str, str]:
    rows = json.loads(raw).get("block1")
    if not isinstance(rows, list) or not rows or len(rows) > 100:
        raise ValueError("KRX holiday schema missing/empty")
    result = {}
    for row in rows:
        day = datetime.strptime(row["calnd_dd"], "%Y-%m-%d")
        key = c.valid_date(day.strftime("%Y%m%d"))
        if (key[:4] != year or day.weekday() >= 5 or key in result
                or row.get("calnd_dd_dy") != row["calnd_dd"]
                or row.get("dy_tp_cd") != ("MON", "TUE", "WED", "THU", "FRI")[day.weekday()]
                or not isinstance(row.get("holdy_nm"), str) or not row["holdy_nm"].strip()):
            raise ValueError("invalid/duplicate KRX holiday row")
        result[key] = row["holdy_nm"]
    if year + "0101" not in result and datetime(int(year), 1, 1).weekday() < 5:
        raise ValueError("KRX annual holiday coverage incomplete")
    if sum(name == "연말휴장일" for name in result.values()) != 1:
        raise ValueError("KRX year-end closure missing")
    return result


def titles(raw: bytes) -> list[dict]:
    rows = json.loads(raw)["output"]["OutBlock_1"]
    if not isinstance(rows, list) or not rows or len(rows) > 20:
        raise ValueError("KRX title monitor schema missing/empty")
    seen = set()
    for row in rows:
        if any(not isinstance(row.get(k), str) or not row[k] for k in ("TITLE", "REG_DT", "BBS_SEQ", "MKT_NM")):
            raise ValueError("invalid KRX title monitor row")
        if row["BBS_SEQ"] in seen or row.get("CUR_PAGE") != "1" or int(row["TOTAL_COUNT"]) < len(rows):
            raise ValueError("KRX title monitor count/identity mismatch")
        datetime.strptime(row["REG_DT"], "%Y-%m-%d")
        seen.add(row["BBS_SEQ"])
    return [{k: row[k] for k in ("TITLE", "REG_DT", "BBS_SEQ", "MKT_NM")} for row in rows]


def article_five(raw: bytes) -> str:
    text = raw.decode("utf-8")
    match = re.search(r'<strong>제5조\(휴장\)</strong>(.*?)<strong>제6조', text, re.S)
    if not match:
        raise ValueError("KRX Article 5 body missing")
    text = re.sub(r"\s+", "", unescape(re.sub(r"<[^>]*>", "", match[1])))
    if any(term not in text for term in ("공휴일", "근로자의날", "토요일", "경제사정", "시장관리상")):
        raise ValueError("KRX Article 5 clauses changed")
    return text


def project(day: str, evidence: dict, root: Path):
    krx = evidence.get("krx", {})
    year = day[:4]
    annual = krx.get("official_holidays", {}).get(year)
    monitor = krx.get("notice_monitor")
    if not annual or not monitor or annual.get("error") or monitor.get("error"):
        return "unverified", [], None
    rules = [r for r in krx.get("rule_versions", []) if r["effective_start"] <= day
             and (r.get("effective_end") is None or day <= r["effective_end"])]
    if not rules:
        return "unverified", [], None
    if len(rules) != 1:
        raise RuntimeError("conflicting KRX effective regulations")
    rule = rules[0]
    if rule.get("url") != RULE_URL or rule.get("article") != 5:
        raise RuntimeError("KRX Article 5 source identity missing")
    hashes = []
    for edition in rule["editions"]:
        if edition["effective_start"] > day:
            return "unverified", [], None
        raw = replay(root, edition, RULE_URL, {"bookid": edition["bookid"], "noformyn": "N"})
        if c.digest(article_five(raw).encode()) != edition["article_text_hash"]:
            raise RuntimeError("KRX unreviewed Article 5 text")
        hashes.extend([edition["response_hash"], edition["manifest_hash"]])
    if {r["bookid"] for r in rule["editions"]} != {"330002296", "210223407"}:
        raise RuntimeError("KRX market rule edition missing")
    listed = holidays(replay(root, annual, HOLIDAY_URL, holiday_form(year)), year)
    titles(replay(root, monitor, BOARD_URL, BOARD_FORM))
    hashes += [annual["response_hash"], annual["manifest_hash"], monitor["response_hash"], monitor["manifest_hash"]]
    date = datetime.strptime(day, "%Y%m%d").replace(tzinfo=c.KST)
    closed = bool(date.weekday() >= 5 or day[4:] == "0501"
                  or evidence.get("holidays", {}).get(day) or day in listed)
    # Annual raw, not an inferred preceding weekday, identifies shifted year-end.
    notices = [n for n in krx.get("notices", []) if n["date"] == day]
    if len(notices) > 1:
        raise RuntimeError("conflicting KRX notices")
    windows = None
    if notices:
        notice = notices[0]
        if notice["kind"] not in ("closed", "boundary") or not notice.get("response_hashes"):
            raise RuntimeError("invalid KRX notice")
        for h in notice["response_hashes"]:
            c.read_raw(root, h)
        hashes += notice["response_hashes"]
        if notice["kind"] == "boundary":
            if closed or not notice.get("windows"):
                raise RuntimeError("KRX rule/boundary notice conflict")
            windows = notice["windows"]
        closed = closed or notice["kind"] == "closed"
    return "rule_projected_closed" if closed else "rule_projected_open", sorted(set(hashes)), windows


def projection_records(day: str, evidence: dict) -> list[dict]:
    """Request metadata for a date that project() has already validated."""
    krx = evidence["krx"]
    rule = next(r for r in krx["rule_versions"] if r["effective_start"] <= day
                and (r.get("effective_end") is None or day <= r["effective_end"]))
    return rule["editions"] + [krx["official_holidays"][day[:4]], krx["notice_monitor"]]


class Transport:
    """Only the three verified read-only endpoints; redirects are refused."""
    def __init__(self):
        class NoRedirect(HTTPRedirectHandler):
            def redirect_request(self, req, fp, code, msg, headers, newurl):
                raise ValueError("KRX redirect refused")
        self.opener = build_opener(HTTPCookieProcessor(CookieJar()), NoRedirect())

    def __call__(self, url: str, form: dict) -> bytes:
        if url not in (OTP_URL, HOLIDAY_URL, BOARD_URL):
            raise ValueError("unverified KRX endpoint")
        headers = {"User-Agent": "Mozilla/5.0"}
        if url == BOARD_URL:
            headers.update({"Referer": "https://data.krx.co.kr/contents/MDC/COMS/board/MDCCOMS010_S1.cmd?boardId=MDCINFO004",
                            "X-Requested-With": "XMLHttpRequest"})
        with self.opener.open(Request(url, urlencode(form).encode(), headers), timeout=30) as response:
            raw = response.read(2_000_001)
            if len(raw) > 2_000_000:
                raise ValueError("KRX raw size cap")
            return raw


def refresh(root: Path, evidence: dict, fetch=None) -> dict:
    """Nightly read-only collection; a failed source revokes its affected dates."""
    fetch = fetch or Transport()
    krx = evidence.get("krx", {})
    if not krx.get("catalog_revision"):
        return evidence
    for year in sorted(krx.get("official_holidays", {})):
        try:
            otp_raw = fetch(OTP_URL, OTP_FORM)
            token = otp_raw.decode("ascii").strip()
            # The same verified endpoint returns 216 bytes for a fresh cookie
            # and 172 on subsequent requests. Its token length is not a schema.
            if not re.fullmatch(r"[A-Za-z0-9+/=]{128,512}", token):
                raise ValueError("invalid KRX OTP")
            form = {**holiday_form(year), "code": token}
            raw = fetch(HOLIDAY_URL, form)
            record = capture(root, HOLIDAY_URL, form, raw, "http")
            holidays(raw, year)
            krx["official_holidays"][year] = record
        except Exception as error:
            # Legacy projection still refuses errors; retain the last-good
            # immutable response and request binding for recovery/replay.
            krx["official_holidays"][year] = {**krx["official_holidays"][year], "error": type(error).__name__}
            print(f"KRX {year} 휴장일 원천 실패 — 해당 연도 unverified: {type(error).__name__}", flush=True)
    try:
        raw = fetch(BOARD_URL, BOARD_FORM)
        record = capture(root, BOARD_URL, BOARD_FORM, raw, "http")
        current = titles(raw)
        previous = krx.get("notice_monitor", {})
        prior_titles = titles(replay(root, previous, BOARD_URL, BOARD_FORM)) if previous.get("manifest_hash") else []
        changed = [row for row in current if row not in prior_titles]
        if changed:
            alert = {"kind": "krx_trading_time_notice_review_required", "titles": changed,
                     "response_hash": record["response_hash"], "automatic_boundary_overrides": False}
            c.atomic(root / "rule-mismatches" / (c.digest(c.encode(alert)) + ".json"), c.encode(alert), immutable=True)
            print("KRX 매매거래시간 공지 제목 변경 — 본문·시각 수기 검토 필요", flush=True)
        krx["notice_monitor"] = record
    except Exception as error:
        krx["notice_monitor"] = {**krx.get("notice_monitor", {}), "error": type(error).__name__}
        print(f"KRX 공지 원천 실패 — KRX unverified: {type(error).__name__}", flush=True)
    evidence["krx"] = krx
    c.atomic(root / "calendar-evidence.json", c.encode(evidence))
    return evidence


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--contract", type=Path, required=True)
    args = parser.parse_args()
    refresh(args.root, c.projection_evidence(args.root, args.contract))
    result = c.refresh_rule_projection(args.root, args.contract)
    print(json.dumps({"horizon": result["horizon"] if result else None}))
