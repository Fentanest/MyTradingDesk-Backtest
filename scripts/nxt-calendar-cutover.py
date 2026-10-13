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
import json
from pathlib import Path
import nxt_calendar as calendar


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--data-root',type=Path,required=True)
    parser.add_argument('--rust-readiness',type=Path,required=True)
    parser.add_argument('--go-readiness',type=Path,required=True)
    parser.add_argument('--watermark',required=True)
    parser.add_argument('--contract',type=Path,required=True)
    parser.add_argument('--write',action='store_true')
    args=parser.parse_args()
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
    calendar.verify_projection(result,ledger,args.watermark)
    for e in result['entries']:
        for h in e['proof']['source_row_hashes']:calendar.read_raw(root,h)
    rust=json.loads(args.rust_readiness.read_bytes())
    go=json.loads(args.go_readiness.read_bytes())
    if rust.get('status') not in ['ok','healthy','ready'] or go.get('status') not in ['ok','healthy','ready']:
        raise RuntimeError('service readiness is not healthy')
    payload=calendar.cutover_payload(result,manifests[-1],rust['calendar_reader'],go['calendar_reader'],args.watermark)
    if args.write:
        calendar.atomic(args.data_root/'shared/market-calendar/nxt-cutover.json',calendar.encode(payload))
    print(json.dumps({'written':args.write,**payload},ensure_ascii=False))

if __name__=='__main__':main()
