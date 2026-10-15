#!/usr/bin/env python3
"""N1 offline cutover publisher: verified ledger + raw walk + both live readers.

No transport is constructed here. Health JSON must be captured from each
running reader after deployment; a revision claim without healthy capabilities
cannot advance C. A candidate alone cannot authorize cutover before Rust's
v2 projection is on disk. Rewrites are atomic; partial/unknown history is refused.
N14-A: legacy candidates may omit only the derived basis field. Reconstruct it
in memory before full raw replay comparison; rewriting saved evidence or
accepting a supplied wrong basis was rejected. No reader restart is needed
to run this host-side publisher repair.
"""
import argparse
from datetime import datetime, timezone
import official_calendar as official
import json
from pathlib import Path
import nxt_calendar as calendar


def retained_prelaunch_weekend(old, new, generation):
    """A preserved pure rule outside NXT's validated lifetime is not lost authority."""
    if (old.get('market'),old.get('venue'),old.get('state'),old.get('source')) != (
            'kr','nxt','confirmed_closed','calendar-rule:weekend'):
        return False
    if (set(old)-{'market','venue','date','state','source','basis','proof','boundary_overrides','holiday_observation'}
            or old.get('basis','confirmed')!='confirmed'
            or old.get('boundary_overrides') is not None or old.get('holiday_observation') is not None):
        return False
    try:
        day=calendar.valid_date(old['date'])
        launch=calendar.valid_date(generation['catalog']['venues']['nxt']['launch'])
        if day>=launch or datetime.strptime(day,'%Y%m%d').weekday()<5:
            return False
        # Missing coverage is never the exemption: require the validated
        # official entry to explicitly identify this day as not launched.
        if not new or (new['state'],new['reason'],new['windows'],new['proof']) != ('unverified','not_launched',[],None):
            return False
        proof=old['proof']
        if len(proof['source_refs'])!=1:
            return False
        material=proof['source_refs'][0];parts=material.split('|')
        if len(parts)!=8 or parts[:5]!=['calendar-rule:weekend','v1','kr','nxt','Asia/Seoul'] or parts[7]!=day:
            return False
        start,end=map(calendar.valid_date,parts[5:7])
        if not start<=day<=end:
            return False
        # Existing Rust CalendarProof serialization, not a new proof authority.
        expected=dict(proof_id='',kind='calendar_rule_confirmed_weekend',provider_record_refs=[],
                      raw_response_refs=[],request_hashes=[],response_hashes=[],end_proofs=[],
                      source_refs=[material],source_row_hashes=[calendar.digest(material.encode())])
        expected['proof_id']=calendar.digest(json.dumps(expected,ensure_ascii=False,separators=(',',':')).encode())
        return proof==expected
    except (KeyError,TypeError,ValueError,AttributeError):
        return False


def official_transition_check(root, generation):
    """Refuse loss before any binding/backup write; evidence grade is not direction.

    Check every previously accepted domestic coordinate, including official rule
    rows on a repeated migration. Native readers independently replay the inputs;
    this conservative guard does not claim to validate legacy raw observations.
    """
    ledger=json.loads((root/'shared/market-calendar/market-ledger.json').read_bytes())
    rows={(e['venue'],e['date']):e for e in generation['entries']}
    failures=[]
    classified=[]
    checked=0
    seen=set()
    now=datetime.now(timezone.utc)
    for old in ledger['entries']:
        if old['market']!='kr':
            continue
        state=old['state']
        accepted=state in ('confirmed_open','confirmed_closed') or (
            state in ('rule_projected_open','rule_projected_closed') and old.get('proof',{}).get('official'))
        if not accepted:
            continue
        checked+=1
        key=(old['venue'],old['date'])
        new=rows.get(key)
        reason=None
        if key in seen:
            reason='duplicate_accepted_coordinate'
        elif retained_prelaunch_weekend(old,new,generation):
            classified.append(dict(venue=key[0],date=key[1],reason='retained_prelaunch_derived_weekend',
                                   launch=generation['catalog']['venues']['nxt']['launch'],
                                   source=old['source'],proof_id=old['proof']['proof_id']))
        elif not official.decision(generation,*key,now)['date_admissible']:
            reason='date_unavailable'
        elif state.endswith('open') != new['state'].endswith('open'):
            reason='date_direction_conflict'
        else:
            previous_windows=(old.get('boundary_overrides') or {}).get('windows',[])
            previous_windows=previous_windows or (old.get('proof',{}).get('official') or {}).get('entry',{}).get('windows',[])
            # Only preserve clocks the prior consumer actually had, not a new
            # minute-clock prerequisite on every historical date-only row.
            for window in previous_windows:
                if not any(all(w.get(k)==window.get(k) for k in ('window_code','start','end')) for w in new['windows']):
                    reason='previous_schedule_unavailable_or_changed'
                    break
        seen.add(key)
        if reason:
            failures.append(dict(venue=key[0],date=key[1],reason=reason))
    result=dict(checked=checked,losses=len(failures),differences=failures,
                protected_checked=checked-len(classified),baseline_classification_count=len(classified),
                baseline_classifications=classified,
                start=min((d for _,d in seen),default=None),end=max((d for _,d in seen),default=None))
    if failures:
        raise RuntimeError('official transition refused: '+json.dumps(result,sort_keys=True))
    return result


def official_payload(root, contract, rust, go, transition_diagnostics=None):
    generation=json.loads((root/'nxt-archiver/official-calendar.json').read_bytes())
    official.validate(generation, root/'nxt-archiver', contract)
    revision=rust.get('reader_revision')
    hashes={'candle_slot_contract_sha256':calendar.digest(contract.read_bytes()),
            'schedule_contract_sha256':calendar.digest((contract.parent/'domestic-session-contract.json').read_bytes()),
            'official_schema_sha256':calendar.digest((contract.parent/'official-calendar-v1.schema.json').read_bytes())}
    for reader in (rust, go):
        if reader.get('status')!='healthy' or not revision or revision in ('unversioned','source-checkout') or reader.get('reader_revision')!=revision:
            raise RuntimeError('both current official readers must be healthy')
        if reader.get('market_ledger_read_versions') != [1,2,3] or reader.get('market_ledger_write_version') != 3 or reader.get('provider_cache_read_versions') != [1,2]:
            raise RuntimeError('official ledger/schema capability missing')
        if any(reader.get(k)!=v for k,v in hashes.items()):
            raise RuntimeError('official reader contract mismatch')
        inputs=reader.get('official_calendar',{})
        if inputs.get('status') not in ('ready','binding_required') or inputs.get('generation_sha256')!=generation['generation_sha256']:
            raise RuntimeError('official input generation not verified by reader')
    if generation['producer_revision']!=revision:
        raise RuntimeError('official producer revision mismatch')
    transition=official_transition_check(root,generation)
    if transition_diagnostics is not None:
        transition_diagnostics.update(transition)
    return dict(schema_version=4, mode='official', verified_at=datetime.now(timezone.utc).isoformat(),
                producer_revision=revision, reader_revisions=dict(rust=revision,go=revision), **hashes)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--data-root',type=Path,required=True)
    parser.add_argument('--rust-readiness',type=Path,required=True)
    parser.add_argument('--go-readiness',type=Path,required=True)
    parser.add_argument('--mode',choices=('legacy','official'),default='legacy')
    parser.add_argument('--watermark')
    parser.add_argument('--rollback-binding',type=Path)
    parser.add_argument('--contract',type=Path,required=True)
    parser.add_argument('--write',action='store_true')
    args=parser.parse_args()
    rust=json.loads(args.rust_readiness.read_bytes())
    go=json.loads(args.go_readiness.read_bytes())
    destination=args.data_root/'shared/market-calendar/nxt-cutover.json'
    if args.mode=='official':
        if args.watermark or args.rollback_binding:
            raise RuntimeError('official mode does not use a watermark or legacy rollback')
        if rust.get('status') not in ('ok','healthy','ready') or go.get('status') not in ('ok','healthy','ready'):
            raise RuntimeError('service readiness is not healthy')
        transition={}
        payload=official_payload(args.data_root,args.contract,rust['calendar_reader'],go['calendar_reader'],transition)
        if args.write:
            if destination.exists():
                old=destination.read_bytes()
                calendar.atomic(destination.with_name('nxt-cutover.backup-'+calendar.digest(old)+'.json'),old,immutable=True)
            ledger=destination.with_name('market-ledger.json')
            if ledger.exists():
                old=ledger.read_bytes()
                calendar.atomic(ledger.with_name('market-ledger.backup-'+calendar.digest(old)+'.json'),old,immutable=True)
            calendar.atomic(destination,calendar.encode(payload))
        print(json.dumps({'written':args.write,**payload,'transition_check':transition},ensure_ascii=False))
        return
    if not args.watermark:
        raise RuntimeError('legacy mode requires --watermark')
    root=args.data_root/'nxt-archiver'
    result=json.loads((root/'calendar-candidate.json').read_bytes())
    manifests=[]
    for walk_id in result['walk_ids']:
        if len(walk_id)!=64 or any(c not in '0123456789abcdef' for c in walk_id):raise ValueError('invalid walk id')
        manifest=json.loads((root/'calendar-proofs'/f'{walk_id}.json').read_bytes())
        calendar.replay(root,manifest)
        manifests.append(manifest)
    if len(manifests) != 1:
        raise RuntimeError('cutover requires one complete replayable history walk')
    evidence=json.loads((root/'calendar-evidence.json').read_bytes())
    reconstructed=calendar.candidate(root,manifests[0],evidence,args.contract,persist=False)
    # Old archivers remain valid during reader rollout: normalize only absent
    # basis, preserving every other field and any explicitly supplied value.
    result = {**result, 'entries': [
        {**entry, 'basis': entry['basis'] if 'basis' in entry else calendar.calendar_basis(entry['state'])}
        for entry in result['entries']]}
    if result != reconstructed:
        raise RuntimeError('candidate differs from raw evidence replay')
    ledger=json.loads((args.data_root/'shared/market-calendar/market-ledger.json').read_bytes())
    if ledger.get('schema_version')==3:
        if any(e.get('proof',{}).get('official') or e.get('source','').startswith('official:') for e in ledger['entries']):
            raise RuntimeError('restore the preserved legacy ledger before legacy rollback')
        ledger={**ledger,'schema_version':2}
    calendar.verify_projection(result,ledger,args.watermark)
    for e in result['entries']:
        for h in e['proof']['source_row_hashes']:calendar.read_raw(root,h)
    rust=json.loads(args.rust_readiness.read_bytes())
    go=json.loads(args.go_readiness.read_bytes())
    if rust.get('status') not in ['ok','healthy','ready'] or go.get('status') not in ['ok','healthy','ready']:
        raise RuntimeError('service readiness is not healthy')
    readers=[]
    for reader in (rust['calendar_reader'],go['calendar_reader']):
        if reader.get('market_ledger_read_versions')==[1,2,3]:
            reader={**reader,'market_ledger_read_versions':[1,2]}
        readers.append(reader)
    payload=calendar.cutover_payload(result,manifests[-1],*readers,args.watermark)
    if args.rollback_binding:
        previous=json.loads(args.rollback_binding.read_bytes())
        if previous.get('schema_version')!=3 or any(previous.get(k)!=payload[k] for k in ('watermark','walk_ids','candle_slot_contract_sha256','reader_revisions')):
            raise RuntimeError('rollback binding differs from current verified legacy inputs')
        payload=previous
    if args.write:
        calendar.atomic(args.data_root/'shared/market-calendar/nxt-cutover.json',calendar.encode(payload))
    print(json.dumps({'written':args.write,**payload},ensure_ascii=False))

if __name__=='__main__':main()
