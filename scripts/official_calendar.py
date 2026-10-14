"""C1 official schedules, independent of transaction walks and broker credentials.

Only reviewed source semantics and strictly parsed annual rows are admitted.
The wire contract is contracts/official-calendar-v1.md; legacy readers are not
changed here. Raw helpers belong to nxt_calendar. No operational installation.
"""
from __future__ import annotations

import copy
from datetime import datetime, timedelta, timezone
from html import unescape
from http.cookiejar import CookieJar
import json
import os
from pathlib import Path
import re
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode, urlsplit
from urllib.request import build_opener, HTTPCookieProcessor, HTTPRedirectHandler, Request

import nxt_calendar as c
import krx_calendar as k

NXT = 'https://www.nextrade.co.kr'
REFRESH_SECONDS = 1800
STALE_AFTER_SECONDS = 86400  # Display only; never expires supported coverage.


def public_bytes(raw: bytes) -> bytes:
    """Exclude transport/session material before any persistence or hashing."""
    if not raw.lstrip().startswith((b'<', b'\xef\xbb\xbf<')):
        return raw
    text = raw.decode('utf-8-sig')
    text = re.sub(r'<script\b[^>]*>.*?</script>', '', text, flags=re.I | re.S)
    text = re.sub(r'<(?:input|meta)\b[^>]*(?:csrf|token)[^>]*>', '', text, flags=re.I)
    return re.sub(r';jsessionid=[A-Za-z0-9.]+', '', text).encode()


def plain(text: str) -> str:
    return re.sub(r'\s+', ' ', unescape(re.sub(r'<[^>]*>', ' ', text))).strip()


def notice_body(raw: bytes) -> dict:
    text = raw.decode()
    title = re.search(r'<h2 class="tit[^>]*>(.*?)</h2>', text, re.S)
    body = re.search(r'<div class="board-bx" id="conDiv">(.*?)<!-- E : 관리자', text, re.S)
    if not title or not body:
        raise ValueError('NXT notice body missing')
    return {'title': plain(title[1]), 'text': plain(body[1]),
            'images': re.findall(r'<img[^>]*src="([^"]+)"', body[1]),
            'attachments': [list(x) for x in re.findall(r"gfn_fileDown\('([^']+)','([^']+)'", text)]}


def notice_page(raw: bytes) -> tuple[int, list[str]]:
    text = raw.decode()
    total = re.search(r'총\s*<strong>(\d+)</strong>건', text)
    ids = re.findall(r'data-nttNo="(\d+)"', text)
    if not total or not ids or len(ids) != len(set(ids)):
        raise ValueError('NXT notice page schema')
    return int(total[1]), ids


def list_titles(raw: bytes) -> dict[str, str]:
    titles = {}
    for id, body in re.findall(r'<a\b[^>]*data-nttNo="(\d+)"[^>]*>(.*?)</a>', raw.decode(), re.S):
        title = re.search(r'<strong[^>]*class="tit"[^>]*>(.*?)</strong>', body, re.S)
        if not title:
            raise ValueError('NXT list title missing')
        titles[id] = plain(title[1])
    return titles


def kasi_year(raw: bytes, year: str, publication: bool = False) -> dict:
    text = raw.decode()
    if not re.search(r'name="search_year"[^>]*value="'+year+'"', text):
        raise ValueError('KASI requested year mismatch')
    if publication:
        if year+'년 월력요항' not in text or not re.search(r'https://(?:www\.)?gwanbo.go.kr/', text):
            raise ValueError('annual almanac not published')
        return {'year': year, 'published': True}
    tables = [t for t in re.findall(r'<table\b.*?</table>', text, re.S)
              if '대체공휴일' in t and '기독탄신일' in t]
    if len(tables) != 1:
        raise ValueError('KASI holiday table missing/ambiguous')
    days = []
    for cell in re.findall(r'<td[^>]*>(.*?)</td>', tables[0], re.S):
        cell = plain(cell)
        if re.match(r'\*\s*\d+월', cell):
            if '국경일이지만 공휴일 아님' not in plain(text):
                raise ValueError('KASI unexplained non-holiday marker')
            continue
        matches = re.findall(r'(\d+)월\s*(\d+)일', cell)
        values = [c.valid_date(f'{year}{int(m):02}{int(d):02}') for m, d in matches]
        if '~' in cell and len(values) == 2:
            if values[0] > values[1]:
                raise ValueError('inverted holiday interval')
            days.extend(dates(*values))
        else:
            days.extend(values)
    result = sorted(set(days))
    if year+'0101' not in result or year+'1225' not in result or not 15 <= len(result) <= 40:
        raise ValueError('KASI annual holiday coverage incomplete')
    return {'year': year, 'holidays': result}


def semantic(raw: bytes, parser: str) -> bytes:
    if parser.startswith('kasi_'):
        kind, year = parser.split(':')
        return c.encode(kasi_year(raw, year, kind == 'kasi_publication'))
    if parser == 'nxt_notice':
        return c.encode(notice_body(raw))
    if parser == 'nxt_list':
        total, ids = notice_page(raw)
        return c.encode({'total': total, 'ids': ids, 'titles': list_titles(raw)})
    if parser == 'krx_rule':
        text = raw.decode()
        # Full law including effective appendix; history/navigation is monitored
        # separately by complete source bytes when reviewing a new edition.
        if '<p class="title">' not in text or 'layerViewW' not in text:
            raise ValueError('KRX law/history missing')
        return plain(text).encode()
    if parser == 'html':
        return plain(raw.decode()).encode()
    return raw


class Transport:
    """Public GET/read-only POST only. No credentials, redirects or token logs."""
    def __init__(self):
        class NoRedirect(HTTPRedirectHandler):
            def redirect_request(self, *args):
                raise ValueError('official redirect refused')
        self.opener = build_opener(HTTPCookieProcessor(CookieJar()), NoRedirect())

    def __call__(self, url: str, form: dict | None = None) -> bytes:
        host = urlsplit(url).hostname
        if host not in {'www.nextrade.co.kr', 'open.krx.co.kr', 'rule.krx.co.kr',
                        'data.krx.co.kr', 'astro.kasi.re.kr', 'www.kasi.re.kr', 'www.law.go.kr'}:
            raise ValueError('nonofficial endpoint')
        headers = {'User-Agent': 'Mozilla/5.0'}
        if url == k.RULE_URL:
            page = self('https://rule.krx.co.kr/out/index.do').decode()
            token = re.search(r'<meta[^>]*name="_csrf"[^>]*content="([^"]+)', page)
            if not token:
                raise ValueError('KRX public form unavailable')
            form = {**form, '_csrf': token[1]}
        if host == 'data.krx.co.kr':
            headers.update({'Referer': 'https://data.krx.co.kr/contents/MDC/COMS/board/MDCCOMS010_S1.cmd?boardId=MDCINFO004',
                            'X-Requested-With': 'XMLHttpRequest'})
        data = None if form is None else urlencode(form).encode()
        with self.opener.open(Request(url, data, headers), timeout=20) as response:
            raw = response.read(8_000_001)
        if len(raw) > 8_000_000:
            raise ValueError('official response size cap')
        return raw


def source_record(root: Path, spec: dict, raw: bytes, at: str) -> dict:
    raw = public_bytes(raw)
    result = {key: spec[key] for key in ('id', 'url', 'request', 'scope', 'parser')}
    result.update(raw_sha256=c.save_raw(root, raw),
                  request_sha256=c.digest(c.encode(spec['request'])),
                  semantic_sha256=c.digest(semantic(raw, spec['parser'])), collected_at=at)
    return result


def bootstrap(root: Path, contract: Path) -> dict:
    package = contract.parent / 'fixtures/official-calendar'
    catalog = json.loads((package / 'catalog.json').read_bytes())
    manifest = json.loads((package / 'source-manifest.json').read_bytes())
    path = root / 'official-calendar.json'
    if path.exists():
        previous = json.loads(path.read_bytes())
        identity = previous['generation_sha256']
        body = {key: value for key, value in previous.items() if key != 'generation_sha256'}
        if c.digest(c.encode(body)) != identity:
            raise ValueError('official generation integrity failure')
        failures = copy.deepcopy(previous['failures'])
        for id, source in previous['sources'].items():
            try:
                c.read_raw(root, source['raw_sha256'])
            except (OSError, RuntimeError):
                scope = source['scope']
                failures[id] = dict(kind='semantic', venue=scope['venue'],
                                    start=scope.get('start', '20250101'),
                                    end=scope.get('end', '99991231'), reason='raw_integrity',
                                    scopes=source_scopes(previous['catalog'], id),
                                    axis='schedule' if scope.get('kind') == 'time_rule' else 'date')
        if failures != previous['failures']:
            previous = build(root, contract, previous['catalog'], previous['sources'], failures,
                             datetime.now(timezone.utc).isoformat())
            validate(previous, root, contract)
            c.atomic(path, c.encode(previous))
        else:
            validate(previous, root, contract)
        return previous
    sources = {}
    for spec in manifest['assets']:
        raw = (package / spec['path']).read_bytes()
        if c.digest(raw) != spec['sha256']:
            raise ValueError('packaged official source hash mismatch')
        sources[spec['id']] = source_record(root, spec, raw, spec['collected_at'])
        sources[spec['id']]['verified_at'] = spec['verified_at']
    assembled_at = max([catalog['reviewed_at']] + [s['verified_at'] for s in sources.values()])
    return build(root, contract, catalog, sources, {}, assembled_at)


def dates(start: str, end: str):
    date = datetime.strptime(c.valid_date(start), '%Y%m%d')
    last = datetime.strptime(c.valid_date(end), '%Y%m%d')
    while date <= last:
        yield date.strftime('%Y%m%d')
        date += timedelta(days=1)


def pending(venue: str, start: str, end: str, axis: str, reason: str) -> dict:
    return dict(venue=venue, start=start, end=end, axis=axis, reason=reason)


def affects(failure: dict, venue: str, day: str, axis: str) -> bool:
    return (failure.get('kind') == 'semantic' and failure['venue'] == venue
            and any(s['axis'] == axis and s['start'] <= day <= s['end']
                    for s in failure.get('scopes', [failure])))


def source_scopes(catalog: dict, id: str) -> list[dict]:
    """Only actual dependencies revoke dates/windows; inventories are monitors."""
    scopes = []
    for v in catalog['venues'].values():
        for year, annual in v['annual'].items():
            if id in annual['sources']:
                scopes.append(dict(start=year+'0101', end=year+'1231', axis='date'))
        for group, key, axis in [('rules', 'date_sources', 'date'), ('schedules', 'sources', 'schedule')]:
            for rule in v[group]:
                if id in rule[key]:
                    scopes.append(dict(start=rule['start'], end=rule['end'], axis=axis))
        for notice in v['notices']:
            if id in notice['sources']:
                scopes.append(dict(start=notice['date'], end=notice['date'], axis='date'))
    return scopes


def nxt_year_end(year: str, annual: dict, notices: list[dict]) -> str:
    # Both preserved editions, Article 4(4): Dec 31, or the preceding trading
    # day when Dec 31 is a public holiday or Saturday. Sunday is a holiday.
    day = datetime.strptime(year+'1231', '%Y%m%d')
    closed = set(annual['holidays']) | {n['date'] for n in notices if n['state'].endswith('closed')}
    while day.weekday() >= 5 or day.strftime('%Y%m%d') in closed:
        # An explicit Dec 31 year-end closure is the result, not a reason to
        # move it again. Other explicit closures still affect the prior day.
        if day.strftime('%m%d') == '1231' and day.weekday() < 5 and year+'1231' not in annual['holidays']:
            break
        day -= timedelta(days=1)
    return day.strftime('%Y%m%d')


def entry_for(day: str, venue: str, catalog: dict, sources: dict, failures: dict, root: Path) -> dict:
    v = catalog['venues'][venue]
    year = day[:4]
    row = dict(venue=venue, date=day, state='unverified', windows=[], reason='outside_evidence', proof=None)
    for failure in failures.values():
        if affects(failure, venue, day, 'date'):
            return dict(row, reason='source_review_pending')
    dependencies = []
    state, windows, kind = 'unverified', [], 'official_schedule_v1'
    if venue == 'nxt' and day < v['launch']:
        return dict(row, reason='not_launched')
    annual = v['annual'].get(year)
    rule = next((r for r in v['rules'] if r['start'] <= day <= r['end']), None)
    notices = [n for n in v['notices'] if n['date'] == day]
    if annual:
        dependencies += annual['sources']
        if venue == 'krx':
            listed = k.holidays(c.read_raw(root, sources[annual['sources'][0]]['raw_sha256']), year)
            if day in listed:
                state, kind = 'confirmed_closed', 'official_explicit_v1'
            elif rule:
                dependencies += rule['date_sources']
                state = 'rule_projected_closed' if datetime.strptime(day, '%Y%m%d').weekday() >= 5 else 'rule_projected_open'
        elif rule:
            dependencies += rule['date_sources']
            # Independent statutory dates; no KRX annual import.
            closed = day in annual['holidays'] or datetime.strptime(day, '%Y%m%d').weekday() >= 5
            closed |= rule['labor_day'] and day[4:] == '0501'
            year_end = nxt_year_end(year, annual, v['notices'])
            closed |= day == year_end
            if day == year_end and day[4:] != '1231':
                dependencies += [s for n in v['notices'] if year_end < n['date'] <= year+'1231'
                                 for s in n['sources']]
            state = 'rule_projected_closed' if closed else 'rule_projected_open'
    if notices:
        dependencies += [s for n in notices for s in n['sources']]
        values = {(n['state'], c.encode(n['windows'])) for n in notices}
        if len(values) != 1 or (state.endswith('closed') and notices[0]['state'] == 'confirmed_open'):
            return dict(row, reason='official_conflict')
        state, windows, kind = notices[0]['state'], notices[0]['windows'], 'official_explicit_v1'
    if state == 'unverified':
        return row
    if kind == 'official_schedule_v1':
        # No ordinary clock until that exact effective edition is available.
        clock = next((r for r in v['schedules'] if r['start'] <= day <= r['end']), None)
        if state.endswith('open') and clock:
            dependencies += clock['sources']
            windows = clock['windows']
    reason = 'published_schedule'
    for block in catalog['review_pending']:
        if block['venue'] == venue and block['start'] <= day <= block['end']:
            if block['axis'] == 'date':
                return dict(row, reason=block['reason'])
            if state.endswith('open'):
                windows, reason = [], block['reason']
    # Known changed source revokes its dependent range, unlike a network outage.
    bad_clocks = {id for id, f in failures.items() if affects(f, venue, day, 'schedule')}
    if bad_clocks and state.endswith('open'):
        windows, reason = [], 'schedule_source_review_pending'
        dependencies = [s for s in dependencies if s not in bad_clocks]
    dependencies = sorted(set(dependencies))
    if any(s not in sources for s in dependencies):
        return dict(row, reason='source_missing')
    verified = min(sources[s]['verified_at'] for s in dependencies)
    proof = dict(kind=kind, evidence_scope='published_schedule', venue=venue, date=day,
                 year=year, source_ids=dependencies, last_verified_at=verified,
                 rule_edition=None if not rule else rule['id'],
                 schedule_revision=c.digest(c.encode(windows)))
    row.update(state=state, windows=windows, reason=reason, proof=proof)
    proof['proof_sha256'] = c.digest(c.encode(row))
    return row


def coverage(entries: list[dict]) -> dict:
    result = {}
    for venue in ('krx', 'nxt'):
        axes = {}
        for axis in ('date', 'schedule'):
            chosen = [e['date'] for e in entries if e['venue'] == venue and e['state'] != 'unverified'
                      and (axis == 'date' or e['windows'] or e['state'].endswith('closed'))]
            ranges = []
            for day in chosen:
                if ranges and (datetime.strptime(ranges[-1]['end'], '%Y%m%d') + timedelta(days=1)).strftime('%Y%m%d') == day:
                    ranges[-1]['end'] = day
                else:
                    ranges.append({'start': day, 'end': day})
            axes[axis] = ranges
        result[venue] = axes
    return result


def build(root: Path, contract: Path, catalog: dict, sources: dict, failures: dict, at: str) -> dict:
    for source in sources.values():
        source.setdefault('verified_at', source['collected_at'])
    entries = []
    for venue, v in catalog['venues'].items():
        years = sorted(v['annual'])
        for year in years:
            for day in dates(year+'0101', year+'1231'):
                entries.append(entry_for(day, venue, catalog, sources, failures, root))
    entries.sort(key=lambda e: (e['venue'], e['date']))
    result = dict(schema_version=1, timezone='Asia/Seoul', producer_revision=os.environ.get('IMAGE_REVISION', 'source-checkout'),
                  contract_sha256=c.digest(contract.read_bytes()),
                  schedule_contract_sha256=c.digest((contract.parent/'domestic-session-contract.json').read_bytes()),
                  schema_sha256=c.digest((contract.parent/'official-calendar-v1.schema.json').read_bytes()),
                  catalog_sha256=c.digest(c.encode(catalog)), catalog=catalog,
                  generated_at=at, sources=sources, failures=failures,
                  coverage=coverage(entries), review_pending=catalog['review_pending'], entries=entries)
    result['generation_sha256'] = c.digest(c.encode(result))
    return result


def validate(generation: dict, root: Path, contract: Path) -> None:
    doc = copy.deepcopy(generation)
    identity = doc.pop('generation_sha256')
    if identity != c.digest(c.encode(doc)) or doc['schema_version'] != 1:
        raise ValueError('official generation hash/schema mismatch')
    package = contract.parent/'fixtures/official-calendar'
    approved = json.loads((package/'catalog.json').read_bytes())
    # Runtime can update only KRX annual sources and extend the requested years.
    known = copy.deepcopy(doc['catalog'])
    for venue in ('krx', 'nxt'):
        known['venues'][venue]['annual'] = approved['venues'][venue]['annual']
    if known != approved:
        raise ValueError('unreviewed official catalog')
    specs = {s['id']: s for s in json.loads((package/'source-manifest.json').read_bytes())['assets']}
    for id, source in doc['sources'].items():
        if id != source['id']:
            raise ValueError('official source key mismatch')
        raw_quarantined = doc['failures'].get(id, {}).get('reason') == 'raw_integrity'
        if raw_quarantined:
            failure, scope = doc['failures'][id], source['scope']
            if (failure.get('kind'), failure.get('venue'), failure.get('start'), failure.get('end')) != (
                    'semantic', scope['venue'], scope.get('start', '20250101'), scope.get('end', '99991231')):
                raise ValueError('raw quarantine scope mismatch')
            if failure.get('axis') != ('schedule' if scope.get('kind') == 'time_rule' else 'date'):
                raise ValueError('raw quarantine axis mismatch')
            if failure.get('scopes') != source_scopes(doc['catalog'], id):
                raise ValueError('raw quarantine dependency mismatch')
        if id.startswith('krx-annual-'):
            year = id.removeprefix('krx-annual-')
            if (source['request'] != k.request_identity(k.HOLIDAY_URL, k.holiday_form(year))
                    or source['url'] != k.HOLIDAY_URL or source['parser'] != 'bytes'
                    or source['scope'] != dict(venue='krx', start=year+'0101', end=year+'1231')):
                raise ValueError('annual request/year mismatch')
            if not raw_quarantined:
                k.holidays(c.read_raw(root, source['raw_sha256']), year)
        elif id.startswith(('kasi-annual-', 'kasi-publication-')):
            year = id[-4:]
            spec = kasi_spec(year, 'publication' in id)
            if any(source[key] != spec[key] for key in ('id', 'url', 'request', 'scope', 'parser')):
                raise ValueError('KASI request identity mismatch')
        elif id not in specs or any(source[key] != specs[id][key] for key in ('request', 'scope', 'parser', 'semantic_sha256')):
            raise ValueError('unreviewed official source')
        if raw_quarantined:
            continue  # Entries in this source's scope must rebuild as unknown.
        raw = c.read_raw(root, source['raw_sha256'])
        if c.digest(semantic(raw, source['parser'])) != source['semantic_sha256'] or c.digest(c.encode(source['request'])) != source['request_sha256']:
            raise ValueError('official source identity mismatch')
    for year, annual in doc['catalog']['venues']['krx']['annual'].items():
        if annual != {'sources': ['krx-annual-'+year]}:
            raise ValueError('KRX annual source binding')
    for year, annual in doc['catalog']['venues']['nxt']['annual'].items():
        if annual == approved['venues']['nxt']['annual'].get(year):
            continue
        ids = ['kasi-annual-'+year, 'kasi-publication-'+year] + holiday_laws(year)
        if annual['sources'] != ids:
            raise ValueError('NXT annual source binding')
        if any(doc['failures'].get(id, {}).get('reason') == 'raw_integrity' for id in ids):
            continue
        parsed = kasi_year(c.read_raw(root, doc['sources'][ids[0]]['raw_sha256']), year)
        kasi_year(c.read_raw(root, doc['sources'][ids[1]]['raw_sha256']), year, True)
        if annual['holidays'] != parsed['holidays']:
            raise ValueError('NXT annual extraction mismatch')
    rebuilt = build(root, contract, doc['catalog'], doc['sources'], doc['failures'], doc['generated_at'])
    rebuilt['producer_revision'] = doc['producer_revision']
    rebuilt.pop('generation_sha256')
    if rebuilt != doc:
        raise ValueError('official contract/entry/coverage mismatch')


def decision(generation: dict, venue: str, day: str, now: datetime, status: dict | None = None) -> dict:
    """Called after validate; age/refresh health describe, never expire, evidence."""
    row = next((e for e in generation['entries'] if e['venue'] == venue and e['date'] == day), None)
    failures = {id: f for id, f in generation['failures'].items() if f['venue'] == venue}
    if status and status.get('generation_sha256') == generation['generation_sha256']:
        failures.update({id: a for id, a in status['sources'].items()
                         if a.get('venue') == venue and a['state'] != 'verified'})
    health = dict(as_of=None, age_seconds=None, stale=False, degraded=bool(failures), failures=failures)
    if not row or not row['proof']:
        return dict(health, date_admissible=False, schedule_admissible=False, reason=row['reason'] if row else 'outside_evidence')
    verified = datetime.fromisoformat(row['proof']['last_verified_at'])
    age = int((now-verified).total_seconds())
    health.update(as_of=verified.isoformat(), age_seconds=age, stale=age > STALE_AFTER_SECONDS,
                  degraded=bool(failures) or age > STALE_AFTER_SECONDS)
    if now < verified:
        return dict(health, date_admissible=False, schedule_admissible=False, reason='verification_in_future')
    return dict(health, date_admissible=True,
                schedule_admissible=bool(row['windows']) or row['state'].endswith('closed'), reason=row['reason'])


def transient(error: Exception) -> bool:
    return ((isinstance(error, HTTPError) and (error.code >= 500 or error.code == 429))
            or isinstance(error, (TimeoutError, ConnectionError))
            or (isinstance(error, URLError) and not isinstance(error, HTTPError)))


def collect_notices(fetch, root: Path | None = None) -> dict[str, bytes]:
    def get(url):
        raw = public_bytes(fetch(url))
        if root is not None:
            c.save_raw(root, raw)
        return raw
    result, seen, total = {}, [], None
    for page in range(1, 101):
        raw = get(NXT+'/menu/notice/menuList.do?pageIndex='+str(page))
        count, ids = notice_page(raw)
        if total is not None and total != count or set(seen).intersection(ids):
            raise ValueError('NXT notice pagination changed')
        total = count
        result['nxt-list-'+str(page)] = raw
        seen += ids
        if len(seen) == total:
            break
        if len(seen) > total:
            raise ValueError('NXT notice total mismatch')
    else:
        raise ValueError('NXT notice page cap')
    again = get(NXT+'/menu/notice/menuList.do?pageIndex=1')
    if notice_page(again) != notice_page(result['nxt-list-1']):
        raise ValueError('NXT notice first page changed')
    for no in seen:
        raw = get(NXT+'/menu/notice/view.do?scBbsKndCode=notice&scNttCl=general&scNttNo='+no)
        result['nxt-notice-'+no] = raw
        for file_no, seq in notice_body(raw)['attachments']:
            result['nxt-file-'+file_no+'-'+seq] = get(NXT+'/comm/file/download.do?fileNo='+file_no+'&fileSn='+seq)
    return result


def kasi_spec(year: str, publication: bool) -> dict:
    if not re.fullmatch(r'20\d{2}', year):
        raise ValueError('KASI year invalid')
    url = 'https://astro.kasi.re.kr/kor/life/post/'+('almanac' if publication else 'calendarData')+'?search_year='+year
    return dict(id=('kasi-publication-' if publication else 'kasi-annual-')+year, url=url,
                request=dict(method='GET', url=url, body={}),
                scope=dict(venue='nxt', start=year+'0101', end=year+'1231'),
                parser=('kasi_publication:' if publication else 'kasi_annual:')+year)


def holiday_laws(year: str) -> list[str]:
    return ['law2023-body.html'] if year < '2026' else ['law2023-body.html', 'law-body.html'] if year == '2026' else ['law-body.html']


def notice_change_scopes(text: str, start: str, end: str) -> list[dict]:
    """Detect calendar relevance, never interpret new notice clocks as authority.

    Only full explicit dates narrow the review range. A relevant change without
    an unambiguous date keeps the retained forward horizon pending with a reason.
    """
    text = re.sub(r'\(20\d{2}\.\d{2}\.\d{2}\)\(\d{2}:\d{2}\)$', '', text)
    if not re.search(r'휴장|매매거래시간|거래\s*시간|시장\s*운영|업무규정|업무규정시행세칙', text):
        return []
    axis = 'date' if re.search(r'휴장|시장\s*운영|업무규정', text) else 'schedule'
    found = re.findall(r'(20\d{2})[.년/-]\s*(\d{1,2})[.월/-]\s*(\d{1,2})(?:일|\b)', text)
    try:
        days = sorted({c.valid_date(f'{y}{int(m):02}{int(d):02}') for y, m, d in found})
    except ValueError:
        days = []
    # Ranges/effective amendments cannot be reduced to isolated start dates.
    if days and not re.search(r'부터|까지|시행|개정|[~∼]', text):
        return [dict(start=d, end=d, axis=axis, reason='related_notice_date_pending') for d in days]
    years = re.findall(r'(20\d{2})년', text)
    if not days and years:
        start, end = min(years)+'0101', max(years)+'1231'
    return [dict(start=min(days) if days else start, end=end, axis=axis,
                 reason='related_change_effective_range_unresolved')]


def refresh(root: Path, contract: Path, fetch=None, now: datetime | None = None) -> dict:
    """Failure metadata is separate; pure network failure leaves generation intact."""
    now = now or datetime.now(timezone.utc)
    at = now.isoformat()
    prior = bootstrap(root, contract)
    # Publish the verified offline bootstrap before any possible HTTP/walk failure.
    path = root/'official-calendar.json'
    if not path.exists():
        c.atomic(path, c.encode(prior))
    fetch = fetch or Transport()
    catalog, sources = copy.deepcopy(prior['catalog']), copy.deepcopy(prior['sources'])
    failures = copy.deepcopy(prior['failures'])
    attempts = {}
    specs = {s['id']: s for s in json.loads((contract.parent/'fixtures/official-calendar/source-manifest.json').read_bytes())['assets']}

    def accept(id, raw):
        spec = specs[id]
        record = source_record(root, spec, raw, at)
        if not id.startswith(('krx-annual-', 'kasi-annual-', 'kasi-publication-')) and record['semantic_sha256'] != spec['semantic_sha256']:
            raise ValueError('reviewed source semantics changed')
        record['verified_at'] = at
        sources[id] = record
        failures.pop(id, None)
        attempts[id] = {'last_attempt': at, 'last_success': at, 'state': 'verified', 'venue': spec['scope']['venue']}

    def fail(id, error, venue, start, end, scopes=None, raw=None):
        kind = 'transient' if transient(error) else 'semantic'
        attempts[id] = {'last_attempt': at, 'last_success': sources.get(id, {}).get('verified_at'),
                        'state': kind, 'error': type(error).__name__, 'venue': venue}
        if kind == 'semantic':
            if scopes is None:
                scopes = source_scopes(catalog, id)
                if id.startswith(('krx-annual-', 'nxt-annual-')):
                    scopes = [dict(start=start, end=end, axis='date')]
            if not scopes and failures.get(id, {}).get('kind') == 'semantic':
                scopes = failures[id]['scopes']  # An unreadable monitor cannot clear a known change.
            if failures.get(id, {}).get('reason') != 'raw_integrity':
                failures[id] = dict(kind=kind if scopes else 'monitor', venue=venue,
                                    start=start, end=end, scopes=scopes, reason=type(error).__name__,
                                    axis='date')
                if raw is not None:
                    failures[id]['candidate_raw_sha256'] = c.save_raw(root, public_bytes(raw))

    years = sorted(set(catalog['venues']['krx']['annual']) | {str(now.astimezone(c.KST).year), str(now.astimezone(c.KST).year+1)})
    for year in years:
        id = 'krx-annual-'+year
        specs.setdefault(id, dict(id=id, url=k.HOLIDAY_URL, request=k.request_identity(k.HOLIDAY_URL, k.holiday_form(year)),
                                 scope=dict(venue='krx', start=year+'0101', end=year+'1231'), parser='bytes'))
        try:
            token = fetch(k.OTP_URL, k.OTP_FORM).decode('ascii').strip()
            if not re.fullmatch(r'[A-Za-z0-9+/=]{128,512}', token):
                raise ValueError('invalid public OTP')
            raw = fetch(k.HOLIDAY_URL, {**k.holiday_form(year), 'code': token})
            c.save_raw(root, public_bytes(raw))
            k.holidays(raw, year)
            accept(id, raw)
            catalog['venues']['krx']['annual'][year] = {'sources': [id]}
        except Exception as error:
            fail(id, error, 'krx', year+'0101', year+'1231')
    for year in sorted(set(catalog['venues']['nxt']['annual']) | {str(now.astimezone(c.KST).year), str(now.astimezone(c.KST).year+1)}):
        try:
            collected = []
            for publication in (False, True):
                spec = kasi_spec(year, publication)
                specs[spec['id']] = spec
                raw = public_bytes(fetch(spec['url']))
                c.save_raw(root, raw)
                parsed = kasi_year(raw, year, publication)
                collected.append((spec['id'], raw, parsed))
            for id, raw, _ in collected:
                accept(id, raw)
            catalog['venues']['nxt']['annual'][year] = {'sources': [x[0] for x in collected]+holiday_laws(year),
                                                     'holidays': collected[0][2]['holidays']}
            failures.pop('nxt-annual-'+year, None)
        except Exception as error:
            fail('nxt-annual-'+year, error, 'nxt', year+'0101', year+'1231')
    try:
        notices = collect_notices(fetch, root)
        expected = {s for s in specs if s.startswith(('nxt-list-', 'nxt-notice-', 'nxt-file-'))}
        start = now.astimezone(c.KST).strftime('%Y%m%d')
        end = max(catalog['venues']['nxt']['annual'])+'1231'
        for id in expected - set(notices):
            fail(id, ValueError('listed source missing'), 'nxt', start, end)
        for id, raw in notices.items():
            if id not in specs:
                scopes = notice_change_scopes(notice_body(raw)['title']+' '+notice_body(raw)['text'], start, end) if id.startswith('nxt-notice-') else []
                fail(id, ValueError('new notice requires relevance/source review'), 'nxt', start, end, scopes, raw)
                continue
            try:
                accept(id, raw)
            except Exception as error:
                scopes = source_scopes(catalog, id)
                if not scopes and id.startswith('nxt-notice-'):
                    body = notice_body(raw)
                    scopes = notice_change_scopes(body['title']+' '+body['text'], start, end)
                fail(id, error, 'nxt', start, end, scopes, raw)
        failures.pop('nxt-notices', None)
    except Exception as error:
        fail('nxt-notices', error, 'nxt', now.astimezone(c.KST).strftime('%Y%m%d'), max(catalog['venues']['nxt']['annual'])+'1231', [])
    for id in catalog['refresh_sources']:
        raw = None
        try:
            spec = specs[id]
            raw = fetch(spec['url'], spec['request']['body'] if spec['request']['method']=='POST' else None)
            accept(id, raw)
        except Exception as error:
            spec = specs[id]
            scopes = source_scopes(catalog, id)
            start = now.astimezone(c.KST).strftime('%Y%m%d')
            end = max(catalog['venues'][spec['scope']['venue']]['annual'])+'1231'
            if raw is not None and id.startswith('krx-monitor-'):
                try:
                    old = json.loads(c.read_raw(root, sources[id]['raw_sha256']))['output']['OutBlock_1']
                    known = {(r['BBS_SEQ'], r['TITLE']) for r in old}
                    for row in json.loads(raw)['output']['OutBlock_1']:
                        title = row['TITLE']
                        if (row['BBS_SEQ'], title) not in known and re.search(r'유가증권|코스닥|증권시장|연초 개장|주식시장', title):
                            scopes += notice_change_scopes(title, start, end)
                except (ValueError, KeyError, TypeError):
                    pass  # Unreadable auxiliary inventory is not lost base evidence.
            if raw is not None and id.startswith('nxt-reg-list-'):
                try:
                    old = list_titles(c.read_raw(root, sources[id]['raw_sha256']))
                    for no, title in list_titles(raw).items():
                        if old.get(no) != title:
                            scopes += notice_change_scopes(title, start, end)
                except (ValueError, UnicodeError):
                    pass
            fail(id, error, spec['scope']['venue'], start, end, scopes, raw)
    changed = sources != prior['sources'] or failures != prior['failures'] or catalog != prior['catalog']
    result = build(root, contract, catalog, sources, failures, at) if changed else prior
    if changed:
        validate(result, root, contract)
        c.atomic(path, c.encode(result))
    old_status_path = root/'official-calendar-status.json'
    old_status = json.loads(old_status_path.read_bytes()) if old_status_path.exists() else {}
    status = dict(last_attempt=at, generation_sha256=result['generation_sha256'], sources=attempts,
                  last_success=at if attempts and all(a['state']=='verified' for a in attempts.values()) else old_status.get('last_success'))
    c.atomic(root/'official-calendar-status.json', c.encode(status))
    return result


def safe_refresh(root: Path, contract: Path) -> None:
    try:
        refresh(root, contract)
    except Exception as error:
        # Never include transport bodies, tokens, or exception text in logs.
        print('공식 달력 갱신 실패: '+type(error).__name__, flush=True)
