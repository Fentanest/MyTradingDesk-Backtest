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
MAX_AGE_SECONDS = 86400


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
        return c.encode({'total': total, 'ids': ids})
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


def entry_for(day: str, venue: str, catalog: dict, sources: dict, failures: dict, root: Path) -> dict:
    v = catalog['venues'][venue]
    year = day[:4]
    row = dict(venue=venue, date=day, state='unverified', windows=[], reason='outside_evidence', proof=None)
    for failure in failures.values():
        if (failure.get('kind') == 'semantic' and failure.get('axis', 'date') == 'date'
                and failure['venue'] == venue and failure['start'] <= day <= failure['end']):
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
            closed |= day[4:] == '1231'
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
        monitor = v['notice_review']
        if not monitor['complete'] or not monitor['start'] <= day <= monitor['end']:
            return dict(row, reason='notice_coverage_missing')
        dependencies += monitor['sources']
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
    bad_clocks = {id for id, f in failures.items() if f.get('kind') == 'semantic'
                  and f.get('axis') == 'schedule' and f['venue'] == venue and f['start'] <= day <= f['end']}
    if bad_clocks and state.endswith('open'):
        windows, reason = [], 'schedule_source_review_pending'
        dependencies = [s for s in dependencies if s not in bad_clocks]
    dependencies = sorted(set(dependencies))
    if any(s not in sources for s in dependencies):
        return dict(row, reason='source_missing')
    freshness = dependencies if venue == 'krx' else catalog['freshness_sources']['nxt'] + (annual['sources'][:2] if annual else [])
    freshness = [s for s in freshness if s not in bad_clocks and not (failures.get(s, {}).get('kind') == 'semantic'
                 and not failures[s]['start'] <= day <= failures[s]['end'])]
    verified = min(sources[s]['verified_at'] for s in freshness)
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


def decision(generation: dict, venue: str, day: str, now: datetime) -> dict:
    """Called only after validate; freshness is checked at read time by C2/W1."""
    row = next((e for e in generation['entries'] if e['venue'] == venue and e['date'] == day), None)
    if not row or not row['proof']:
        return {'date_admissible': False, 'schedule_admissible': False, 'reason': row['reason'] if row else 'outside_evidence'}
    verified = datetime.fromisoformat(row['proof']['last_verified_at'])
    historical = day < verified.astimezone(c.KST).strftime('%Y%m%d')
    if not historical and (now < verified or (now-verified).total_seconds() > MAX_AGE_SECONDS):
        return {'date_admissible': False, 'schedule_admissible': False, 'reason': 'stale'}
    return {'date_admissible': True, 'schedule_admissible': bool(row['windows']) or row['state'].endswith('closed'),
            'reason': row['reason']}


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
        attempts[id] = {'last_attempt': at, 'last_success': at, 'state': 'verified'}

    def fail(id, error, venue, start, end):
        kind = 'transient' if transient(error) else 'semantic'
        attempts[id] = {'last_attempt': at, 'last_success': sources.get(id, {}).get('verified_at'),
                        'state': kind, 'error': type(error).__name__}
        if kind == 'semantic':
            if failures.get(id, {}).get('reason') != 'raw_integrity':
                failures[id] = dict(kind=kind, venue=venue, start=start, end=end, reason=type(error).__name__,
                                    axis='schedule' if specs.get(id, {}).get('scope', {}).get('kind') == 'time_rule' else 'date')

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
        if set(notices) != expected:
            # Preserve all new public responses, but never interpret a new title.
            for raw in notices.values():
                c.save_raw(root, public_bytes(raw))
            raise ValueError('NXT notice inventory changed')
        for id, raw in notices.items():
            try:
                accept(id, raw)
            except Exception as error:
                affected = [n['date'] for n in catalog['venues']['nxt']['notices'] if id in n['sources']]
                start = min(affected) if affected else now.astimezone(c.KST).strftime('%Y%m%d')
                end = max(affected) if affected else max(catalog['venues']['nxt']['annual'])+'1231'
                fail(id, error, 'nxt', start, end)
        failures.pop('nxt-notices', None)
    except Exception as error:
        last_complete = min(prior['sources'][s]['verified_at'] for s in catalog['freshness_sources']['nxt'])
        fail('nxt-notices', error, 'nxt', datetime.fromisoformat(last_complete).astimezone(c.KST).strftime('%Y%m%d'), max(catalog['venues']['nxt']['annual'])+'1231')
    for id in catalog['refresh_sources']:
        try:
            spec = specs[id]
            raw = fetch(spec['url'], spec['request']['body'] if spec['request']['method']=='POST' else None)
            accept(id, raw)
        except Exception as error:
            spec = specs[id]
            fail(id, error, spec['scope']['venue'], spec['scope'].get('start', '20250101'), spec['scope'].get('end', '20271231'))
    changed = sources != prior['sources'] or failures != prior['failures'] or catalog != prior['catalog']
    result = build(root, contract, catalog, sources, failures, at) if changed else prior
    if changed:
        validate(result, root, contract)
        c.atomic(path, c.encode(result))
    status = dict(last_attempt=at, generation_sha256=result['generation_sha256'], sources=attempts,
                  last_success=at if attempts and all(a['state']=='verified' for a in attempts.values()) else None)
    c.atomic(root/'official-calendar-status.json', c.encode(status))
    return result


def safe_refresh(root: Path, contract: Path) -> None:
    try:
        refresh(root, contract)
    except Exception as error:
        # Never include transport bodies, tokens, or exception text in logs.
        print('공식 달력 갱신 실패: '+type(error).__name__, flush=True)
