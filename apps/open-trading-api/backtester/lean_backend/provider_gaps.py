"""BADROW v2 RO state, bound to one async execution; never alters candle data."""
import copy
import hashlib
import json
import math
import re
from contextvars import ContextVar
from datetime import UTC, date, datetime, timedelta
from zoneinfo import ZoneInfo

from pydantic_core import to_json

from .equity_data import execution_order_window, us_minute_admitted
from .schemas import INTERVAL_ALIASES, VALID_INTERVALS

current = ContextVar('provider_gap_input', default=None)
STATES = {'detected_unhandled', 'approved_excluded', 'resolved_by_provider'}
PERIODS = {'D', 'W', 'M', 'Y'}
US_MINUTE_PERIODS = {period for period in VALID_INTERVALS if period.endswith('m')}


def minute_period(market, period):
    return period == '1m' or market == 'us' and period in US_MINUTE_PERIODS


def compact(value):
    return to_json(value)  # Rust/serde float spelling, including exponent notation


def digest(value):
    return isinstance(value, str) and len(value) == 64 and all(c in '0123456789abcdef' for c in value)


def _safe_id(value):
    return isinstance(value, str) and value not in {'.', '..'} and re.fullmatch(r'[A-Za-z0-9._-]{1,64}', value) is not None


def _rfc3339(value):
    if not isinstance(value, str) or not re.fullmatch(r'[0-9]{4}-[0-9]{2}-[0-9]{2}[Tt ][0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]+)?(?:[Zz]|[+-][0-9]{2}:[0-9]{2})', value):
        raise ValueError('invalid refetch instant')
    # chrono accepts RFC3339 leap seconds; Python datetime needs 59 to check
    # the remaining date/offset fields. This validator does not alter storage.
    parsed = value[:17] + ('59' if value[17:19]=='60' else value[17:19]) + value[19:]
    datetime.fromisoformat(parsed.replace('t', 'T').replace('z', 'Z'))


def bucket(day, period):
    return (f'{day.isocalendar().year:04}-W{day.isocalendar().week:02}' if period == 'W' else
            day.strftime({'D': '%Y-%m-%d', 'M': '%Y-%m', 'Y': '%Y'}[period]))


class GapInput:
    def __init__(self, root, request):
        self.root, self.request = root, request
        self.start, self.end = date.fromisoformat(request.start_date), date.fromisoformat(request.end_date)
        self.signal_count = 0
        self.excluded_periods = {}
        raw = b''
        try:
            raw = (root / 'shared/provider-bad-rows/state.json').read_bytes()
            self.state = json.loads(raw, parse_constant=lambda _: (_ for _ in ()).throw(ValueError('nonfinite')))
            doc = self.state
            if (set(doc) != {'schema_version', 'revision', 'approval_revision', 'seed_migration', 'items', 'events', 'recheck_progress'}
                    or doc['schema_version'] != 2 or doc['revision'] < 1 or doc['approval_revision'] < 0
                    or doc['seed_migration']['version'] != 1 or not digest(doc['seed_migration']['seed_sha256'])):
                raise ValueError('unsupported state')
            marker = root / 'shared/provider-bad-rows/migration.json'
            if marker.exists() and json.loads(marker.read_bytes()) != doc['seed_migration']:
                raise ValueError('migration mismatch')
            progress = doc['recheck_progress']
            if progress is not None and (set(progress) != set('last_tick_at last_attempt_at last_completed_at last_failure_at last_failure'.split()) or (progress['last_failure_at'] is None) != (progress['last_failure'] is None)):
                raise ValueError('invalid recheck progress')
            for identity, item in doc['items'].items():
                self._validate_item(identity, item)
            for n, event in enumerate(doc['events'], 1):
                if set(event) != set('sequence item_id kind at actor ledger_request_id reason item'.split()) or event['kind'] not in set('seed_migrated auto_detected observation_changed observation_superseded conflict_detected operator_approved operator_unapproved normal_stored resolved_by_provider refetch_queued refetch_started refetch_finished'.split()) or event['actor'] not in {'seed_migration','collector','operator','recheck_service'}:
                    raise ValueError('invalid event')
                if event['sequence'] != n or event['item_id'] not in doc['items'] or event['item']['id'] != event['item_id']:
                    raise ValueError('history mismatch')
            doc = self.state
            determinate = True
        except (OSError, ValueError, KeyError, TypeError, AttributeError):
            # A missing/unreadable gap state never rejects the run; the summary is
            # indeterminate and reports no gap.
            self.state, doc, determinate = {'items': {}}, {'revision': 0, 'approval_revision': 0}, False
        self.summary = dict(schema_version=1, revision=doc['revision'], approval_revision=doc['approval_revision'],
                            checked_at=datetime.now(UTC).isoformat(), snapshot_sha256=hashlib.sha256(raw).hexdigest(),
                            determinate=determinate, unhandled_count=0, approved_excluded_count=0, warmup_count=0, items=[])

    def _validate_item(self, identity, item):
        if (set(item) != set('id revision observation_revision observation conflicting_observations status decision first_detected_at last_seen_at seen_count last_checked_at next_check_at refetch correction resolution'.split())
                or item['id'] != identity or not digest(identity) or item['revision'] < 1 or item['observation_revision'] < 1 or item['status'] not in STATES):
            raise ValueError('invalid item')
        o = item['observation']
        for value in [o, *item['conflicting_observations']]:
            if set(value) != set('market venue session symbol period provider tr_id price_basis date timestamp raw_row row_hash_version raw_row_sha256 response_sha256 raw_response_ref provider_document_id row_index source_evidence violation_kinds problem_fields parsed_ohlcv'.split()):
                raise ValueError('invalid observation')
            minute = minute_period(value['market'], value['period'])
            if (value['period'] not in PERIODS and not minute
                    or value['row_hash_version'] not in {'kis-raw-row-strings-v1', 'provider-json-row-v1'}):
                raise ValueError('unsupported observation')
            if (value['market'], value['provider']) not in {('kr', 'kis'), ('us', 'ls')} or (value['market']=='kr' and value['venue'] not in {'krx','nxt','unified'}) or (value['market']=='us' and value['venue']!='us'):
                raise ValueError('invalid provider')
            if value['row_hash_version'] == 'kis-raw-row-strings-v1' and not all(isinstance(v, str) for v in value['raw_row'].values()):
                raise ValueError('invalid raw strings')
            if hashlib.sha256(compact(_sorted(value['raw_row']))).hexdigest() != value['raw_row_sha256']:
                raise ValueError('row hash mismatch')
            for name in ('raw_row_sha256', 'response_sha256', 'provider_document_id'):
                if not digest(value[name]):
                    raise ValueError('invalid hash')
            if value['raw_response_ref'] != f"candle-ingestion/provider-raw/{value['response_sha256']}.json":
                raise ValueError('invalid raw path')
            source = value['source_evidence']
            if set(source) - set('run_id request_id coordinate_index page_index raw_response_ref response_sha256 provider_document_id'.split()) or not (digest(source.get('run_id')) or isinstance(source.get('request_id'), str) and source['request_id']):
                raise ValueError('invalid source')
            if set(value['parsed_ohlcv']) != {'open','high','low','close','volume'} or not value['violation_kinds'] or any(v is not None and (not isinstance(v,(int,float)) or not math.isfinite(v)) for v in value['parsed_ohlcv'].values()):
                raise ValueError('invalid observation fields')
            for name in ('raw_response_ref', 'response_sha256', 'provider_document_id'):
                if value['source_evidence'][name] != value[name]:
                    raise ValueError('source binding mismatch')
            if value['timestamp'] is not None and not minute and int(datetime.fromisoformat(value['date']).replace(tzinfo=UTC).timestamp()) != value['timestamp']:
                raise ValueError('date mismatch')
            label = f"label:{value['date']}:{value['timestamp']}" if value['date'] is not None and value['timestamp'] is not None else f"unknown:{value['response_sha256']}:{'Some('+str(value['row_index'])+')' if value['row_index'] is not None else 'None'}"
            if hashlib.sha256(compact([value[k] for k in ('market', 'venue', 'session', 'symbol', 'period', 'provider', 'tr_id', 'price_basis')] + [label])).hexdigest() != identity:
                raise ValueError('identity mismatch')
        if item['status'] == 'approved_excluded':
            d = item['decision']
            if not d or set(d) != set('raw_row_sha256 raw_row_sha256s observation_revision reason actor ledger_request_id at'.split()) or d['raw_row_sha256'] != o['raw_row_sha256'] or not d['reason'].strip() or not d['ledger_request_id'] or d['actor'] not in {'seed_migration','collector','operator','recheck_service'} or d['observation_revision'] != item['observation_revision'] or set(d['raw_row_sha256s']) != {v['raw_row_sha256'] for v in [o, *item['conflicting_observations']]}:
                raise ValueError('approval mismatch')
        r = item['refetch']
        if r is not None:
            if set(r) != set('observation_revision request_id state queued_at started_at last_attempt_at completed_at next_retry_at result'.split()) or type(r['observation_revision']) is not int or not 0 < r['observation_revision'] < 2**64 or r['observation_revision'] > item['observation_revision'] or r['state'] not in {'queued', 'running', 'completed', 'failed', 'deferred', 'unconfirmed'}:
                raise ValueError('invalid refetch')
            if r['result'] is not None and r['result']['outcome'] not in {'still_invalid', 'normal_stored_wal_pending', 'normal_stored_finality_pending', 'resolved_by_provider', 'row_absent', 'range_not_reached', 'provider_retention_expired', 'blocked', 'failed'}:
                raise ValueError('invalid result')
        if r and r['result'] and r['observation_revision'] < item['observation_revision']:
            frame = next((event['item'] for event in reversed(self.state['events']) if event['item_id']==identity and event['item']['observation_revision']==r['observation_revision'] and event['item']['refetch']==r), None)
            if frame is None:
                raise ValueError('refetch history missing')
            self._validate_item(identity, frame)
        _evidence(item)
        if item['status'] == 'resolved_by_provider' and (not item['resolution'] or not item['correction'] or item['correction']['state'] != 'eligible_settled'):
            raise ValueError('invalid resolution')

    def observe_prepared(self, market, symbol, period, bars, selected, *, minutes=1):
        minute = minute_period(market, period)
        if period not in PERIODS and not minute:
            return
        first = selected[0][0].time if selected else None
        first_ts = None
        if first is not None and minute:
            zone = ZoneInfo("America/New_York" if market == "us" else "Asia/Seoul")
            first_ts = int(first.replace(tzinfo=zone).timestamp())
            if market == "us":
                first_ts -= minutes * 60  # canonical US minutes are start labelled
        data_start = min(first.date(), self.start) if first is not None else self.start
        self.observe(market, symbol, period, bars, data_start, prepared=True, first_ts=first_ts)

    def observe(self, market, symbol, period, bars, data_start, *, prepared=False, first_ts=None):
        # A proof/hash/label mismatch is a diagnostic limit, not a run failure.
        try:
            return self._observe(market, symbol, period, bars, data_start, prepared, first_ts)
        except (OSError, ValueError, KeyError, TypeError):
            self.summary['determinate'] = False
            return set()

    def _observe(self, market, symbol, period, bars, data_start, prepared, first_ts):
        minute = minute_period(market, period)
        if period not in PERIODS and not minute:
            return set()
        chronological_us = market == 'us' and minute
        venue, session = ('us', 'regular') if market == 'us' else (market, {'krx': 'J', 'nxt': 'NX', 'unified': 'UN'}[market])
        if minute and not chronological_us:
            session = self.request.session or session
        zone = ZoneInfo('America/New_York' if market == 'us' else 'Asia/Seoul')
        key = lambda bar: str(int(bar.time.replace(tzinfo=zone).timestamp())) if minute else bucket(bar.time.date(), period)
        present = {key(bar) for bar in bars}
        found = {}
        for item in self.state['items'].values():
            o = item['observation']
            if (o['venue'], o['symbol'], o['period']) != (venue, symbol, period) or (not chronological_us and o['session'] != session):
                continue
            if o['timestamp'] is None:
                raise ValueError('provider_gap_state_unavailable: unknown label')
            wall = datetime.fromtimestamp(o['timestamp'], zone if minute else UTC)
            if chronological_us and not us_minute_admitted(o['timestamp'], int(period[:-1]), execution_order_window.get() == 'daytime'):
                continue
            day = wall.date()
            visible_day = day
            if chronological_us:
                visible_day = datetime.fromtimestamp(o['timestamp'] + int(period[:-1]) * 60, zone).date()
            elif prepared and not minute:
                from .historical_store import period_label_bounds
                visible_day = period_label_bounds(day, period)[1]
            if not data_start <= day or not visible_day <= self.end:
                continue
            if first_ts is not None and day < self.start and o["timestamp"] < first_ts:
                continue
            label = str(o['timestamp']) if minute else bucket(day, period)
            if label in present:
                continue
            if item['status'] == 'resolved_by_provider':
                raise ValueError('provider_gap_state_unavailable: resolved row absent')
            for observation in [o, *item['conflicting_observations']]:
                raw = (self.root / observation['raw_response_ref']).read_bytes()
                if hashlib.sha256(raw).hexdigest() != observation['response_sha256'] or not _contains(json.loads(raw), observation['raw_row']):
                    raise ValueError('provider_gap_state_unavailable: raw proof mismatch')
            gap = found.setdefault(label, dict(market=o['market'], venue=venue, session=o['session'], symbol=symbol,
                period=period, bucket=label, timestamp=o['timestamp'], status='approved_excluded', violation_kinds=[],
                item_ids=[], raw_row_sha256s=[], observation_revisions=[], warmup=visible_day < self.start))
            if item['status'] == 'detected_unhandled':
                gap['status'] = item['status']
            gap['item_ids'].append(item['id'])
            gap['observation_revisions'].append(item['observation_revision'])
            gap['violation_kinds'] = sorted(set(gap['violation_kinds'] + o['violation_kinds']))
            gap['raw_row_sha256s'] = sorted(set(gap['raw_row_sha256s'] + [v['raw_row_sha256'] for v in [o, *item['conflicting_observations']]]))
        keys = lambda g: tuple(g[k] for k in ('market', 'venue', 'session', 'symbol', 'period', 'bucket'))
        existing = {keys(g) for g in self.summary['items']}
        self.summary['items'].extend(g for g in found.values() if keys(g) not in existing)
        for field, status in [('unhandled_count', 'detected_unhandled'), ('approved_excluded_count', 'approved_excluded')]:
            self.summary[field] = sum(not g['warmup'] and g['status'] == status for g in self.summary['items'])
        self.summary['warmup_count'] = sum(g['warmup'] for g in self.summary['items'])
        return set(found)

    def final_bars(self, symbol, bars, interval, *, derived_daily=True):
        period = {'1w': 'W', '1mo': 'M', '1y': 'Y'}.get(interval) if derived_daily else None
        bad = {bucket(date.fromisoformat(g['bucket']), period) for g in self.summary['items']
               if period and g['symbol'] == symbol and g['period'] == 'D'}
        self.excluded_periods[symbol] = (period, bad)
        bars = [b for b in bars if not period or bucket(b.time.date(), period) not in bad]
        self.signal_count += sum(self.start <= b.time.date() <= self.end for b in bars)
        return bars

    async def explained(self, store, market, symbol, period, missing, *, require_expected=False):
        # The existing core calendar endpoint replays retained evidence. No
        # weekday inference or holiday table is introduced in the LEAN reader.
        minute = minute_period(market, period)
        # Match the Native calendar's approved grids for a full explanation.
        if not missing or (period != 'D' and (not minute or period not in {'1m', '3m', '5m', '15m', '30m'})):
            return False
        import httpx
        gaps = {g['bucket'] for g in self.summary['items'] if (g['venue'], g['symbol'], g['period']) == (market, symbol, period)}
        has_expected = False
        async with httpx.AsyncClient(timeout=store.timeout, transport=store.transport) as client:
            for day in sorted(missing):
                try:
                    response = await client.get(f'{store.core_engine_url}/api/market-calendar', params=dict(
                        market='us' if market == 'us' else 'kr', venue='regular' if market == 'us' else market, date=day.isoformat()))
                    response.raise_for_status()
                    calendar = response.json()
                    state = calendar['state']
                    official = calendar.get('official_schedule')
                    if not calendar.get('proof') or (official is not None and not official.get('date_admissible')):
                        return False
                    if state == 'confirmed_closed' or (state == 'rule_projected_closed' and official and official.get('date_admissible')):
                        continue
                    if state != 'confirmed_open' and not (state == 'rule_projected_open' and official and official.get('date_admissible')):
                        return False
                    if minute:
                        windows = calendar['proof'].get('official', {}).get('entry', {}).get('resolved_windows')
                        if not windows:
                            return False  # no authoritative minute boundaries available
                        zone = ZoneInfo('America/New_York' if market == 'us' else 'Asia/Seoul')
                        midnight = datetime.combine(day, datetime.min.time(), zone)
                        expected = set()
                        step = int(period[:-1]) * 60
                        for window in windows:
                            if window['emission'] == 'None':
                                continue
                            if market == 'us' and not (window['code'] in {'premarket', 'regular', 'after'} or execution_order_window.get() == 'daytime' and window['code'].startswith('daytime')):
                                continue
                            a, b = (int((midnight + timedelta(seconds=window[k])).timestamp()) for k in ('start', 'end'))
                            expected.update(str(t) for t in range(a//step*step, (b-1)//step*step+1, step) if market != 'us' or (
                                us_minute_admitted(t, int(period[:-1]), execution_order_window.get() == 'daytime')
                                and datetime.fromtimestamp(t + step, zone).date() <= self.end))
                        if not expected or not expected <= gaps:
                            return False
                    elif day.isoformat() not in gaps:
                        derived, excluded = self.excluded_periods.get(symbol, (None, set()))
                        if not derived or bucket(day, derived) not in excluded:
                            return False
                    has_expected = True
                except (httpx.HTTPError, ValueError, KeyError, TypeError):
                    return False
        return has_expected or not require_expected

    async def require_signal(self, store):
        if self.signal_count:
            return
        days = {self.start + timedelta(days=n) for n in range((self.end-self.start).days+1)}
        market = getattr(self.request, 'market', None)
        if market is None:
            market = 'us' if any(not s.isdigit() for s in self.request.symbols) else 'kr'
        market = 'us' if market == 'us' else 'krx'
        interval = INTERVAL_ALIASES.get(self.request.interval, self.request.interval)
        period = (interval if market == 'us' else '1m') if interval in US_MINUTE_PERIODS else 'D'
        if all([await self.explained(store, market, symbol, period, days, require_expected=True) for symbol in self.request.symbols]):
            raise ValueError(f"요청 구간 전체가 공급자 오류 빈칸: {self.summary['unhandled_count'] + self.summary['approved_excluded_count']}개 /backtest/provider-bad-rows")
        raise ValueError('historical_data_unavailable: no eligible signal bars in requested window')

    def result(self):
        return copy.deepcopy(self.summary)


def _sorted(value):
    if isinstance(value, dict):
        return {k: _sorted(v) for k, v in sorted(value.items())}
    return [_sorted(v) for v in value] if isinstance(value, list) else value


def _contains(page, row):
    return page == row or (isinstance(page, dict) and any(_contains(v, row) for v in page.values())) or (isinstance(page, list) and any(_contains(v, row) for v in page))


def _evidence(item):
    o = item['observation']
    for field in ('first_detected_at', 'last_seen_at', 'last_checked_at', 'next_check_at'):
        if item[field] is not None and datetime.fromisoformat(item[field]).tzinfo is None:
            raise ValueError('invalid instant')
    c = item['correction']
    if c is not None:
        if (set(c) != set('state selected_provider_timestamp selection_proof_id normal_row_content_sha256 row_proof_id response_sha256 wal_transaction_id wal_receipt_sha256 stored_at settled_at finality finality_proof_id'.split())
                or c['state'] not in {'wal_pending', 'finality_pending', 'eligible_settled'} or c['finality'] not in {'pending', 'confirmed', 'not_required'} or c['selected_provider_timestamp'] != o['timestamp']):
            raise ValueError('invalid correction')
        if any(not digest(c[k]) for k in ('selection_proof_id', 'normal_row_content_sha256', 'row_proof_id', 'response_sha256')) or (c['finality']=='confirmed') != digest(c['finality_proof_id']) or (c['finality']!='confirmed' and c['finality_proof_id'] is not None):
            raise ValueError('invalid correction proof')
        if c['state']=='wal_pending' and (c['wal_receipt_sha256'] is not None or c['settled_at'] is not None):
            raise ValueError('pending receipt')
        if c['state']!='wal_pending' and (not digest(c['wal_receipt_sha256']) or c['settled_at'] is None or (c['state']=='eligible_settled') == (c['finality']=='pending')):
            raise ValueError('invalid settlement')
    resolution = item['resolution']
    if resolution is not None and (set(resolution) != {'resolved_at', 'observation_revision', 'raw_row_sha256s', 'correction'} or resolution['observation_revision'] != item['observation_revision'] or resolution['correction'] != c or item['status'] != 'resolved_by_provider'):
        raise ValueError('invalid resolution')
    r = item['refetch']
    if r:
        if not _safe_id(r['request_id']):
            raise ValueError('invalid refetch request')
        _rfc3339(r['queued_at'])  # required string, unlike the four nullable instants
        for name in ('started_at','last_attempt_at','completed_at','next_retry_at'):
            if r[name] is not None:
                _rfc3339(r[name])
        pending = r['state'] in {'queued','running'}
        if (pending and (r['completed_at'] is not None or r['result'] is not None)
                or not pending and (r['completed_at'] is None or r['result'] is None)
                or r['state']=='running' and (r['started_at'] is None or r['last_attempt_at'] is None)):
            raise ValueError('invalid refetch state')
    if r and r['result']:
        result = r['result']
        allowed = {'completed': {'still_invalid','normal_stored_wal_pending','normal_stored_finality_pending','resolved_by_provider'}, 'failed': {'failed'}, 'deferred': {'blocked'}, 'unconfirmed': {'row_absent','range_not_reached','provider_retention_expired'}}
        if result['outcome'] not in allowed[r['state']] or r['state'] in {'failed','deferred'} and result['reason'] is None:
            raise ValueError('invalid outcome state')
        reference = result['result_ref']
        if reference is not None and (set(reference) != {'request_id','artifact_sha256'} or reference['request_id'] != r['request_id'] or not digest(reference['artifact_sha256'])):
            raise ValueError('invalid result reference')
        if any(result[name] is not None and not digest(result[name]) for name in ('response_sha256','provider_document_id')):
            raise ValueError('invalid refetch evidence')
        if r['state'] in {'completed','unconfirmed'} and (reference is None or not digest(result['response_sha256']) or not digest(result['provider_document_id'])):
            raise ValueError('missing result evidence')
        if set(result) != {'outcome', 'reason', 'result_ref', 'response_sha256', 'provider_document_id'} or result['reason'] not in {None, 'window_closed', 'target_removed', 'date_unknown', 'pending_settlement', 'price_basis_conflict', 'storage_unavailable', 'provider_unavailable', 'credential_rejected', 'budget_exhausted', 'provider_no_data', 'unexplained_response'}:
            raise ValueError('invalid result fields')
        if r['observation_revision'] < item['observation_revision']:
            return  # preserved historical metadata never controls current gap eligibility
        required = {'normal_stored_wal_pending':'wal_pending', 'normal_stored_finality_pending':'finality_pending', 'resolved_by_provider':'eligible_settled'}.get(result['outcome'])
        if result['outcome']=='resolved_by_provider' and item['status']!='resolved_by_provider':
            raise ValueError('refetch resolution missing')
        if required and (not c or c['state'] != required):
            raise ValueError('result correction mismatch')
